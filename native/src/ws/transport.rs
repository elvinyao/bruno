use super::document::{Payload, Request};
use crate::workspace::Selection;
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use bruno_files::{Field, Scope};
use bruno_http::{interpolate, CancellationToken};
use eframe::egui;
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::mpsc, time::timeout};
use tokio_tungstenite::{
    client_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        handshake::client::Request as Handshake,
        http::{HeaderName, HeaderValue},
        protocol::WebSocketConfig,
        Message,
    },
};
use url::Url;

const MAX_FRAME: usize = 4 * 1024 * 1024;
const MAX_PREVIEW: usize = 8192;
pub(super) const HISTORY_SIZE: usize = 256;
type Variables = BTreeMap<String, String>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum State {
    Connecting,
    Connected,
    Closing,
    Closed,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Direction {
    In,
    Out,
    Info,
    Error,
}

pub(super) struct Event {
    pub elapsed: Duration,
    pub direction: Direction,
    pub label: String,
    pub text: String,
}

#[derive(Clone)]
pub(super) struct History {
    pub state: State,
    pub events: VecDeque<Arc<Event>>,
    pub removed: usize,
}

impl History {
    fn push(&mut self, event: Event) {
        if self.events.len() == HISTORY_SIZE {
            self.events.pop_front();
            self.removed += 1;
        }
        self.events.push_back(Arc::new(event));
    }
}

#[derive(Clone)]
struct Log {
    history: Arc<Mutex<History>>,
    start: Instant,
    ctx: egui::Context,
}

impl Log {
    fn record(&self, direction: Direction, label: String, text: String) {
        self.history.lock().unwrap().push(Event {
            elapsed: self.start.elapsed(),
            direction,
            label,
            text,
        });
        self.ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn info(&self, text: &str) {
        self.record(Direction::Info, String::new(), preview(text));
    }

    fn error(&self, text: &str) {
        self.record(Direction::Error, String::new(), preview(text));
    }

    fn message(&self, direction: Direction, message: &Message) {
        let (kind, data) = match message {
            Message::Text(text) => ("Text", preview(text)),
            Message::Binary(bytes) => {
                let size = bytes.len().min(MAX_PREVIEW / 4 * 3);
                let mut encoded = STANDARD.encode(&bytes[..size]);
                if size < bytes.len() {
                    encoded.push('…');
                }
                ("Binary · Base64", encoded)
            }
            _ => return,
        };
        self.record(direction, format!("{kind} · {} B", message.len()), data);
    }

    fn set_state(&self, state: State) {
        let mut history = self.history.lock().unwrap();
        if history.state != State::Closing || state == State::Closed {
            history.state = state;
        }
        drop(history);
        self.ctx.request_repaint();
    }
}

fn preview(text: &str) -> String {
    if text.len() <= MAX_PREVIEW {
        return text.to_owned();
    }
    let mut end = MAX_PREVIEW;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

pub(super) struct Session {
    log: Log,
    outgoing: mpsc::Sender<Payload>,
    cancel: CancellationToken,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Session {
    pub fn start(
        rt: &Runtime,
        ctx: &egui::Context,
        request: &Request,
        root: Option<&Path>,
        path: Option<&Path>,
        selection: &Selection,
    ) -> Self {
        let log = Log {
            history: Arc::new(Mutex::new(History {
                state: State::Connecting,
                events: VecDeque::new(),
                removed: 0,
            })),
            start: Instant::now(),
            ctx: ctx.clone(),
        };
        let cancel = CancellationToken::new();
        let (outgoing, receiver) = mpsc::channel(8);
        let session = Self {
            log: log.clone(),
            outgoing,
            cancel: cancel.clone(),
        };
        let setup = Setup {
            url: request.url.clone(),
            request: Scope {
                headers: request.headers.clone(),
                vars: request.vars.clone(),
                auth_type: request.auth_type.clone(),
                auth: request.auth.clone(),
                pre_script: request.pre_script.clone(),
                ..Default::default()
            },
            root: root.map(Path::to_owned),
            path: path.map(Path::to_owned),
            selection: selection.clone(),
        };
        rt.spawn(async move {
            let result = run(setup, receiver, &log, &cancel).await;
            if let Err(e) = result {
                log.error(&format!("{e:#}"));
            }
            log.set_state(State::Closed);
        });
        session
    }

    pub fn disconnect(&self) {
        let mut history = self.log.history.lock().unwrap();
        if history.state != State::Closed {
            history.state = State::Closing;
            self.cancel.cancel();
        }
    }

    pub fn snapshot(&self) -> History {
        self.log.history.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        let mut history = self.log.history.lock().unwrap();
        history.events.clear();
        history.removed = 0;
    }

    pub fn send(&self, payload: &Payload) -> Result<()> {
        ensure!(
            self.log.history.lock().unwrap().state == State::Connected,
            "Connect before sending"
        );
        ensure!(
            payload.data.len() <= MAX_FRAME * 2,
            "Message input exceeds 8 MiB"
        );
        self.outgoing
            .try_send(payload.clone())
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => anyhow::anyhow!("Send queue full"),
                mpsc::error::TrySendError::Closed(_) => anyhow::anyhow!("Socket closed"),
            })
    }
}

struct Setup {
    url: String,
    request: Scope,
    root: Option<PathBuf>,
    path: Option<PathBuf>,
    selection: Selection,
}

fn pairs(fields: &[Field]) -> impl Iterator<Item = (String, String)> + '_ {
    fields
        .iter()
        .filter(|f| f.enabled)
        .map(|f| (f.name.clone(), f.value.clone()))
}

fn overlay(headers: &mut Vec<(String, String)>, layer: &[Field]) {
    headers.retain(|(name, _)| !layer.iter().any(|f| f.name.eq_ignore_ascii_case(name)));
    headers.extend(pairs(layer));
}

fn reserved(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "sec-websocket-version"
            | "sec-websocket-key"
            | "sec-websocket-extensions"
            | "connection"
            | "upgrade"
            | "host"
            | "transfer-encoding"
            | "content-length"
    )
}

pub(super) fn supported_auth(mode: &str) -> bool {
    matches!(
        mode,
        "none" | "inherit" | "basic" | "bearer" | "apikey" | "apiKey"
    )
}

// Apply the selected credential last, replacing any same-name header or
// query parameter. Do not include interpolated credential values in errors.
fn authorize(
    scope: &Scope,
    vars: &Variables,
    url: &mut Url,
) -> Result<Option<(HeaderName, HeaderValue)>> {
    let field = |key: &str| -> Result<String> {
        let mut fields = scope.auth.iter().filter(|f| f.enabled && f.name == key);
        let raw = fields.next().map(|f| f.value.as_str()).unwrap_or_default();
        ensure!(
            fields.next().is_none(),
            "Duplicate WebSocket auth field {key}"
        );
        let value = interpolate(raw, vars);
        ensure!(
            !value.contains("{{"),
            "Unresolved variable in WebSocket auth field {key}"
        );
        Ok(value)
    };
    let (name, value) = match scope.auth_type.as_str() {
        "none" | "inherit" => return Ok(None),
        "basic" => {
            let username = field("username")?;
            let password = field("password")?;
            ensure!(
                !username.contains(':') && (!username.is_empty() || !password.is_empty()),
                "Invalid WebSocket Basic credentials"
            );
            let encoded = STANDARD.encode(format!("{username}:{password}"));
            (http::header::AUTHORIZATION, format!("Basic {encoded}"))
        }
        "bearer" => {
            let token = field("token")?;
            ensure!(!token.trim().is_empty(), "Missing WebSocket Bearer token");
            (http::header::AUTHORIZATION, format!("Bearer {token}"))
        }
        "apikey" | "apiKey" => {
            let name = field("key")?;
            let value = field("value")?;
            ensure!(
                !name.trim().is_empty() && !value.is_empty(),
                "Missing WebSocket API key name or value"
            );
            match field("placement")?.as_str() {
                "query" | "queryparams" => {
                    if url.query_pairs().any(|(key, _)| key == name) {
                        let original = url.clone();
                        url.query_pairs_mut()
                            .clear()
                            .extend_pairs(original.query_pairs().filter(|(key, _)| key != &name));
                    }
                    url.query_pairs_mut().append_pair(&name, &value);
                    return Ok(None);
                }
                "" | "header" | "headers" => {
                    let key = HeaderName::from_bytes(name.as_bytes())
                        .context("Invalid WebSocket API key header")?;
                    ensure!(
                        !reserved(&key) && key != "sec-websocket-protocol",
                        "Reserved WebSocket API key header"
                    );
                    (key, value)
                }
                _ => bail!("Unsupported WebSocket API key placement"),
            }
        }
        other => bail!("Unsupported WebSocket authorization: {other}"),
    };
    let mut value =
        HeaderValue::from_str(&value).context("Invalid WebSocket authorization header")?;
    value.set_sensitive(true);
    Ok(Some((name, value)))
}

impl Setup {
    fn load_scopes(&self) -> Result<(bruno_script::State, Vec<Scope>)> {
        let mut state = bruno_script::State {
            url: self.url.clone(),
            method: "GET".into(),
            ..Default::default()
        };
        let mut scopes = Vec::new();
        if let Some(root) = self.root.as_deref() {
            state.scopes.collection_name =
                root.file_name().map(|s| s.to_string_lossy().into_owned());
            if let Some(name) = self.selection.environment.as_deref() {
                ensure!(
                    Path::new(&name).file_name() == Some(name.as_ref()),
                    "Invalid environment name"
                );
                state.scopes.env_name = Path::new(&name)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned());
                state.env.extend(pairs(&bruno_files::read_environment(
                    &root.join("environments").join(name),
                )?));
            }
            let filename = self.selection.dotenv.as_deref().unwrap_or(".env");
            if self.selection.dotenv.is_some() || root.join(filename).try_exists()? {
                for (name, value) in pairs(&bruno_files::read_active_dotenv(root, filename)?) {
                    state.vars.insert(format!("process.env.{name}"), value);
                }
            }
            scopes = match self.path.as_deref() {
                Some(path) => bruno_files::read_inheritance(root, path)?,
                None => vec![bruno_files::read_collection(root)?],
            };
            let collection = [
                "collection.bru",
                "opencollection.yml",
                "opencollection.yaml",
            ]
            .iter()
            .any(|name| root.join(name).is_file());
            for (index, scope) in scopes.iter().enumerate() {
                if index == 0 && collection {
                    state.scopes.collection.extend(pairs(&scope.vars));
                } else {
                    state.scopes.folder.extend(pairs(&scope.vars));
                }
                overlay(&mut state.headers, &scope.headers);
            }
        }
        state.scopes.request.extend(pairs(&self.request.vars));
        overlay(&mut state.headers, &self.request.headers);
        Ok((state, scopes))
    }

    fn prepare(
        self,
        log: &Log,
        cancel: &CancellationToken,
    ) -> Result<(Handshake, Variables, bruno_http::Client)> {
        let (mut state, scopes) = self.load_scopes()?;
        let client = crate::network::interactive(self.root.as_deref(), &state.vars)?;
        ensure!(!cancel.is_cancelled(), "Connection cancelled");
        let auth = if self.request.auth_type == "inherit" {
            scopes
                .iter()
                .rev()
                .find(|s| !matches!(s.auth_type.as_str(), "" | "inherit"))
                .unwrap_or(&self.request)
        } else {
            &self.request
        };
        ensure!(
            supported_auth(&auth.auth_type),
            "Unsupported WebSocket authorization: {}",
            auth.auth_type
        );
        if self.request.auth_type == "inherit" {
            let mode = if auth.auth_type == "inherit" {
                "none"
            } else {
                &auth.auth_type
            };
            log.info(&format!("Inherited auth · {mode}"));
        }
        let modules = self.root.as_deref().filter(|_| self.selection.modules);
        let phases = scopes
            .iter()
            .map(|scope| ("Inherited", scope))
            .chain([("Request", &self.request)]);
        for (phase, scope) in phases {
            if scope.pre_script.trim().is_empty() {
                continue;
            }
            ensure!(!cancel.is_cancelled(), "Connection cancelled");
            let report = bruno_script::run_with_modules(&mut state, &scope.pre_script, modules)
                .map_err(|_| {
                    // Thrown values and console output may contain credentials.
                    anyhow::anyhow!("{phase} pre-request script failed. Connection cancelled.")
                })?;
            ensure!(!cancel.is_cancelled(), "Connection cancelled");
            log.info(&format!(
                "{phase} pre-request script · {} passed · {} failed",
                report.passed(),
                report.failed()
            ));
        }
        ensure!(
            state.method.eq_ignore_ascii_case("GET") && state.body.is_empty(),
            "WebSocket handshake requires GET with no body"
        );
        // Same precedence as bru.interpolate and the HTTP engine.
        let mut vars = state.scopes.global_env;
        vars.extend(state.scopes.collection);
        vars.extend(state.env);
        vars.extend(state.scopes.folder);
        vars.extend(state.scopes.request);
        vars.extend(state.vars);
        let mut url = resolve_url(&state.url, &vars)?;
        let credential = authorize(auth, &vars, &mut url)?;
        let mut request = url.as_str().into_client_request()?;
        let mut protocols = Vec::new();
        for (name, value) in state.headers {
            let key = HeaderName::from_bytes(interpolate(&name, &vars).trim().as_bytes())
                .context("Invalid header name")?;
            let value = interpolate(&value, &vars);
            match key.as_str() {
                "sec-websocket-protocol" => protocols.push(value),
                "sec-websocket-version" if value == "13" => (),
                _ if reserved(&key) => bail!("The WebSocket client manages {key}"),
                _ => {
                    request.headers_mut().append(
                        key,
                        HeaderValue::from_str(&value).context("Invalid header value")?,
                    );
                }
            }
        }
        if !protocols.is_empty() {
            request.headers_mut().insert(
                "sec-websocket-protocol",
                HeaderValue::from_str(&protocols.join(", "))?,
            );
        }
        if let Some((name, value)) = credential {
            request.headers_mut().insert(name, value);
        }
        Ok((request, vars, client))
    }
}

fn resolve_url(template: &str, vars: &Variables) -> Result<Url> {
    let (base, query) = template
        .trim()
        .split_once('?')
        .map_or((template.trim(), None), |(b, q)| (b, Some(q)));
    let mut resolved = interpolate(base, vars);
    if let Some(query) = query {
        resolved.push('?');
        let mut rest = query;
        while let Some((literal, tail)) = rest.split_once("{{") {
            let Some((key, after)) = tail.split_once("}}") else {
                break;
            };
            resolved.push_str(literal);
            if let Some(value) = vars.get(key.trim()) {
                let value = interpolate(value, vars);
                resolved.extend(url::form_urlencoded::byte_serialize(value.as_bytes()));
            } else {
                bail!("Unresolved variable in WebSocket URL");
            }
            rest = after;
        }
        resolved.push_str(rest);
    }
    ensure!(
        !resolved.contains("{{"),
        "Unresolved variable in WebSocket URL"
    );
    let url = Url::parse(&resolved).context("Invalid WebSocket URL")?;
    ensure!(
        matches!(url.scheme(), "ws" | "wss") && url.host().is_some(),
        "Use ws:// or wss:// with a host"
    );
    ensure!(
        url.username().is_empty() && url.password().is_none() && url.fragment().is_none(),
        "Remove user information and fragments from the URL"
    );
    Ok(url)
}

fn encode(payload: Payload, vars: &Variables) -> Result<Message> {
    let text = interpolate(&payload.data, vars);
    let message = match payload.kind.as_str() {
        "binary" => {
            let compact: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            Message::binary(
                STANDARD
                    .decode(compact)
                    .context("Enter Base64 for binary messages")?,
            )
        }
        "text" | "json" | "xml" => Message::text(text),
        _ => bail!("Select a supported message type"),
    };
    ensure!(message.len() <= MAX_FRAME, "Message exceeds 4 MiB");
    Ok(message)
}

async fn run(
    setup: Setup,
    mut outgoing: mpsc::Receiver<Payload>,
    log: &Log,
    cancel: &CancellationToken,
) -> Result<()> {
    let connect = async {
        let log = log.clone();
        // Dropping a blocking task's JoinHandle does not cancel its work.
        // Stop between script phases on cancellation or handshake timeout.
        let preparing = cancel.child_token();
        let _guard = preparing.clone().drop_guard();
        let (request, vars, client) =
            tokio::task::spawn_blocking(move || setup.prepare(&log, &preparing)).await??;
        let config = WebSocketConfig::default()
            .max_frame_size(Some(MAX_FRAME))
            .max_message_size(Some(MAX_FRAME));
        let url = Url::parse(&request.uri().to_string())?;
        let stream = client.socket(&url, bruno_http::Protocol::Http1).await?;
        let (socket, _) = client_async_with_config(request, stream, Some(config)).await?;
        Ok::<_, anyhow::Error>((socket, vars))
    };
    let (mut socket, vars) = tokio::select! {
        biased;
        _ = cancel.cancelled() => { log.info("Connection cancelled"); return Ok(()); }
        result = timeout(Duration::from_secs(20),connect) => result.context("Handshake timed out")??,
    };
    log.info("Connected · HTTP 101");
    log.set_state(State::Connected);

    // The outer cancellation also interrupts a stalled write or pong flush.
    let exchange = async {
        loop {
            tokio::select! {
                incoming = socket.next() => match incoming.transpose()? {
                    Some(Message::Close(frame)) => {
                        let _ = timeout(Duration::from_millis(500),socket.flush()).await;
                        let detail = frame.map(|f| f.to_string()).unwrap_or_default();
                        log.info(&format!("Peer closed {detail}"));
                        return Ok(());
                    }
                    Some(Message::Ping(_)) => socket.flush().await?,
                    Some(message) => log.message(Direction::In,&message),
                    None => { log.info("Disconnected"); return Ok(()); }
                },
                next = outgoing.recv() => {
                    let Some(payload) = next else { return Ok(()); };
                    match encode(payload,&vars) {
                        Ok(message) => {
                            socket.send(message.clone()).await?;
                            log.message(Direction::Out,&message);
                        }
                        Err(e) => log.error(&format!("{e:#}")),
                    }
                }
            }
        }
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = timeout(Duration::from_millis(500),socket.close(None)).await;
            log.info("Disconnected");
            Ok(())
        }
        result = exchange => result,
    }
}
