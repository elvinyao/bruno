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
    /// Counts the session's events from 0.
    pub seq: u64,
    /// When it arrived, for the new-message highlight and its time.
    pub at: Instant,
    pub time: std::time::SystemTime,
    /// The message's bytes (at most the preview size), for the hexdump.
    pub raw: Option<Arc<[u8]>>,
}

#[derive(Clone)]
pub(super) struct History {
    pub state: State,
    /// The next event's sequence number.
    pub next: u64,
    pub events: VecDeque<Arc<Event>>,
    pub removed: usize,
    /// The handshake response's headers, in arrival order.
    pub headers: Vec<(String, String)>,
    /// The close code the peer sent, when it closed the connection.
    pub close_code: Option<u16>,
}

/// Bruno's `wsStatusCodePhraseMap`.
pub(super) fn close_phrase(code: u16) -> Option<&'static str> {
    Some(match code {
        1000 => "NORMAL_CLOSURE",
        1001 => "GOING_AWAY",
        1002 => "PROTOCOL_ERROR",
        1003 => "UNSUPPORTED_DATA",
        1004 => "RESERVED",
        1005 => "NO_STATUS_RECEIVED",
        1006 => "ABNORMAL_CLOSURE",
        1007 => "INVALID_FRAME_PAYLOAD_DATA",
        1008 => "POLICY_VIOLATION",
        1009 => "MESSAGE_TOO_BIG",
        1010 => "MANDATORY_EXTENSION",
        1011 => "INTERNAL_ERROR",
        1012 => "SERVICE_RESTART",
        1013 => "TRY_AGAIN_LATER",
        1014 => "BAD_GATEWAY",
        1015 => "TLS_HANDSHAKE",
        _ => return None,
    })
}

/// A setting typed in milliseconds, as Bruno reads it with `Number()`:
/// blank is 0, text that is not a number is `None`.
pub(super) fn millis(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
        .map(|n| n as u64)
}

/// The handshake timeout and keep-alive ping interval of a request, as
/// Bruno's ws client applies them: an unset timeout is ws-client's
/// default of 30 s (`timeout = 30000`), one that is not a number falls back
/// to 30 s too, and 0 turns either off.
pub(super) fn connection_settings(request: &Request) -> (Option<Duration>, Option<Duration>) {
    let timeout = match &request.timeout {
        None => 30_000,
        Some(text) => millis(text).unwrap_or(30_000),
    };
    let keep_alive = request.keep_alive.as_deref().and_then(millis).unwrap_or(0);
    let some = |ms: u64| (ms > 0).then(|| Duration::from_millis(ms));
    (some(timeout), some(keep_alive))
}

impl History {
    fn push(&mut self, mut event: Event) {
        event.seq = self.next;
        self.next += 1;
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
        self.record_raw(direction, label, text, None);
    }

    fn record_raw(
        &self,
        direction: Direction,
        label: String,
        text: String,
        raw: Option<Arc<[u8]>>,
    ) {
        self.history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Event {
                elapsed: self.start.elapsed(),
                direction,
                label,
                text,
                seq: 0,
                at: Instant::now(),
                time: std::time::SystemTime::now(),
                raw,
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
        let (kind, data, raw) = match message {
            Message::Text(text) => {
                let raw: Arc<[u8]> = Arc::from(&text.as_bytes()[..text.len().min(MAX_PREVIEW)]);
                ("Text", preview(text), raw)
            }
            Message::Binary(bytes) => {
                let size = bytes.len().min(MAX_PREVIEW / 4 * 3);
                let mut encoded = STANDARD.encode(&bytes[..size]);
                if size < bytes.len() {
                    encoded.push('…');
                }
                ("Binary · Base64", encoded, Arc::from(&bytes[..size]))
            }
            _ => return,
        };
        self.record_raw(
            direction,
            format!("{kind} · {} B", message.len()),
            data,
            Some(raw),
        );
    }

    fn set_state(&self, state: State) {
        let mut history = self
            .history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    #[cfg(test)]
    pub fn start(
        rt: &Runtime,
        ctx: &egui::Context,
        request: &Request,
        root: Option<&Path>,
        path: Option<&Path>,
        selection: &Selection,
    ) -> Self {
        Self::start_with(rt, ctx, None, request, root, path, selection)
    }

    /// Connect with the session's OAuth 2.0 tokens, for OAuth 2.0 requests.
    pub fn start_with(
        rt: &Runtime,
        ctx: &egui::Context,
        tokens: Option<crate::oauth2::Tokens>,
        request: &Request,
        root: Option<&Path>,
        path: Option<&Path>,
        selection: &Selection,
    ) -> Self {
        let log = Log {
            history: Arc::new(Mutex::new(History {
                state: State::Connecting,
                next: 0,
                events: VecDeque::new(),
                removed: 0,
                headers: Vec::new(),
                close_code: None,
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
        let (handshake, keep_alive) = connection_settings(request);
        let setup = Setup {
            handshake,
            keep_alive,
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
            tokens,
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
        let mut history = self
            .log
            .history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if history.state != State::Closed {
            history.state = State::Closing;
            self.cancel.cancel();
        }
    }

    pub fn snapshot(&self) -> History {
        self.log
            .history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn clear(&self) {
        let mut history = self
            .log
            .history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        history.events.clear();
        history.removed = 0;
    }

    pub fn send(&self, payload: &Payload) -> Result<()> {
        ensure!(
            self.log
                .history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .state
                == State::Connected,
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
    handshake: Option<Duration>,
    keep_alive: Option<Duration>,
    url: String,
    request: Scope,
    root: Option<PathBuf>,
    path: Option<PathBuf>,
    selection: Selection,
    tokens: Option<crate::oauth2::Tokens>,
}

/// An OAuth 2.0 handshake's token, fetched once the scripts have run.
struct OAuthPending {
    tokens: crate::oauth2::Tokens,
    fields: Vec<Field>,
    root: Option<PathBuf>,
    selection: Selection,
}

fn pairs(fields: &[Field]) -> impl Iterator<Item = (String, String)> + '_ {
    fields
        .iter()
        .filter(|f| f.enabled)
        .map(|f| (f.name.clone(), f.value.clone()))
}

/// Like Bruno's mergeHeaders, only enabled rows replace inherited ones.
fn overlay(headers: &mut Vec<(String, String)>, layer: &[Field]) {
    headers.retain(|(name, _)| {
        !layer
            .iter()
            .any(|f| f.enabled && f.name.eq_ignore_ascii_case(name))
    });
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
        "none" | "inherit" | "basic" | "bearer" | "apikey" | "apiKey" | "oauth2"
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
        // The token is placed once fetched (`place_token`).
        "none" | "inherit" | "oauth2" => return Ok(None),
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

/// The request's URL with its variables filled in, as Bruno's URL bar
/// interpolates it (`getAllVariables`, no scripts run). `None` when the
/// collection or environment does not read.
pub fn interpolated_url(
    request: &Request,
    root: Option<&Path>,
    path: Option<&Path>,
    selection: &Selection,
) -> Option<String> {
    let setup = Setup {
        handshake: None,
        keep_alive: None,
        url: request.url.clone(),
        request: Scope {
            vars: request.vars.clone(),
            ..Default::default()
        },
        root: root.map(Path::to_owned),
        path: path.map(Path::to_owned),
        selection: selection.clone(),
        tokens: None,
    };
    let (state, _) = setup.load_scopes().ok()?;
    let mut vars = state.scopes.global_env;
    vars.extend(state.scopes.collection);
    vars.extend(state.env);
    vars.extend(state.scopes.folder);
    vars.extend(state.scopes.request);
    vars.extend(state.vars);
    Some(interpolate(request.url.trim(), &vars))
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
            self.selection.load_environment(root, &mut state)?;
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
    ) -> Result<(
        Handshake,
        Variables,
        bruno_http::Client,
        Option<OAuthPending>,
    )> {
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
            let report = bruno_script::run_logged(&mut state, &scope.pre_script, modules).map_err(
                |failure| {
                    // Bruno's console is live, so lines before the throw
                    // still reach Devtools. The thrown value stays out of the
                    // connection error, which only names the phase.
                    crate::devtools::script_logs(&failure.logs, &failure.levels);
                    anyhow::anyhow!("{phase} pre-request script failed. Connection cancelled.")
                },
            )?;
            ensure!(!cancel.is_cancelled(), "Connection cancelled");
            crate::devtools::script_logs(&report.logs, &report.levels);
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
        let oauth = if auth.auth_type == "oauth2" {
            Some(OAuthPending {
                tokens: self
                    .tokens
                    .clone()
                    .context("OAuth 2.0 needs the request opened from a collection")?,
                fields: auth.auth.clone(),
                root: self.root.clone(),
                selection: self.selection.clone(),
            })
        } else {
            None
        };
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
        Ok((request, vars, client, oauth))
    }
}

/// Bruno's OAuth 2.0 placement on a handshake: `Authorization:
/// {prefix} {token}`, or the token as a query parameter.
async fn place_token(
    request: &mut Handshake,
    oauth: OAuthPending,
    vars: &Variables,
    network: bruno_http::Network,
) -> Result<()> {
    let auth = crate::oauth2::protocol_auth(
        &oauth.tokens,
        &oauth.fields,
        vars,
        oauth.root.as_deref(),
        &oauth.selection,
        Some(network),
    )
    .await?;
    match auth {
        bruno_http::Auth::ApiKey {
            name,
            value,
            location: bruno_http::ApiKeyLocation::Query,
        } => {
            let mut url = Url::parse(&request.uri().to_string())?;
            crate::query::search_params_set(&mut url, &name, &value);
            *request.uri_mut() = url.as_str().parse()?;
        }
        bruno_http::Auth::ApiKey { name, value, .. } => {
            let key = HeaderName::from_bytes(name.as_bytes())
                .context("Invalid WebSocket authorization header")?;
            let mut value =
                HeaderValue::from_str(&value).context("Invalid WebSocket authorization header")?;
            value.set_sensitive(true);
            request.headers_mut().insert(key, value);
        }
        _ => bail!("Unsupported OAuth 2.0 token placement"),
    }
    Ok(())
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
    let handshake = setup.handshake;
    let keep_alive = setup.keep_alive;
    let connect = async {
        let log = log.clone();
        // Dropping a blocking task's JoinHandle does not cancel its work.
        // Stop between script phases on cancellation or handshake timeout.
        let preparing = cancel.child_token();
        let _guard = preparing.clone().drop_guard();
        let (mut request, vars, client, oauth) =
            tokio::task::spawn_blocking(move || setup.prepare(&log, &preparing)).await??;
        if let Some(oauth) = oauth {
            place_token(&mut request, oauth, &vars, client.network().clone()).await?;
        }
        let config = WebSocketConfig::default()
            .max_frame_size(Some(MAX_FRAME))
            .max_message_size(Some(MAX_FRAME));
        let url = Url::parse(&request.uri().to_string())?;
        let stream = client.socket(&url, bruno_http::Protocol::WebSocket).await?;
        let (socket, response) = client_async_with_config(request, stream, Some(config)).await?;
        Ok::<_, anyhow::Error>((socket, vars, response))
    };
    let limited = async {
        match handshake {
            Some(limit) => timeout(limit, connect)
                .await
                .context("Handshake timed out")?,
            None => connect.await,
        }
    };
    let (mut socket, vars, response) = tokio::select! {
        biased;
        _ = cancel.cancelled() => { log.info("Connection cancelled"); return Ok(()); }
        result = limited => result?,
    };
    log.history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    log.info("Connected · HTTP 101");
    log.set_state(State::Connected);

    // The outer cancellation also interrupts a stalled write or pong flush.
    let exchange = async {
        let mut pings = keep_alive.map(|every| {
            let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker
        });
        loop {
            let ping = async {
                match &mut pings {
                    Some(ticker) => {
                        ticker.tick().await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = ping => socket.send(Message::Ping(Vec::new().into())).await?,
                incoming = socket.next() => match incoming.transpose()? {
                    Some(Message::Close(frame)) => {
                        let _ = timeout(Duration::from_millis(500),socket.flush()).await;
                        let code = frame.as_ref().map_or(1005, |f| u16::from(f.code));
                        log.history.lock().unwrap_or_else(std::sync::PoisonError::into_inner).close_code = Some(code);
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
