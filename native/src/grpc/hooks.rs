use super::{
    document::{Request, Row},
    Event,
};
use anyhow::{bail, Context, Result};
use bruno_http::interpolate;
use bruno_script::{Report, State};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{mpsc::Sender, Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use tonic::{metadata::MetadataMap, Status};

const START: &str = "grpc:before-call-start";
const SEND: &str = "grpc:before-message-send";
const RECEIVE: &str = "grpc:after-message-receive";
const END: &str = "grpc:after-call-end";

type Vars = BTreeMap<String, String>;

// Persist only explicit script writes between gRPC requests. The workspace
// replaces this session on collection/environment changes.
#[derive(Default, Clone)]
pub(super) struct Session(Arc<Mutex<Changes>>);

#[derive(Default)]
struct Changes {
    runtime: Vars,
    environment: BTreeMap<String, Option<String>>,
    collection: BTreeMap<String, Option<String>>,
    global: BTreeMap<String, Option<String>>,
}

impl Changes {
    fn apply(&self, state: &mut State) {
        state.vars.extend(self.runtime.clone());
        for (patch, scope) in [
            (&self.environment, &mut state.env),
            (&self.collection, &mut state.scopes.collection),
            (&self.global, &mut state.scopes.global_env),
        ] {
            for (name, value) in patch {
                if let Some(value) = value {
                    scope.insert(name.clone(), value.clone());
                } else {
                    scope.remove(name);
                }
            }
        }
    }

    fn commit(&mut self, state: &State, report: &Report) {
        for (keys, scope, patch) in [
            (&report.changed_env, &state.env, &mut self.environment),
            (
                &report.changed_collection,
                &state.scopes.collection,
                &mut self.collection,
            ),
            (
                &report.changed_global_env,
                &state.scopes.global_env,
                &mut self.global,
            ),
        ] {
            for key in keys {
                patch.insert(key.clone(), scope.get(key).cloned());
            }
        }
        for key in &report.changed_vars {
            if key.starts_with("process.env.") {
                continue;
            }
            if let Some(value) = state.vars.get(key) {
                self.runtime.insert(key.clone(), value.clone());
            } else {
                self.runtime.remove(key);
            }
        }
    }
}

fn pairs(metadata: &MetadataMap) -> Vec<(String, String)> {
    metadata
        .clone()
        .into_headers()
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect()
}

/// `url.searchParams.set(key, value)`; a URL that does not parse is left
/// as it is, as Bruno does.
pub(super) fn with_query(url: &str, key: &str, value: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_owned();
    };
    crate::query::search_params_set(&mut parsed, key, value);
    parsed.to_string()
}

fn timestamped(data: Value) -> Value {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    json!({"data":data,"timestamp":timestamp})
}

/// What an OAuth 2.0 call needs besides the request: the session's
/// tokens, the collection and environment they are keyed by, and the
/// network settings token requests use.
#[derive(Clone)]
pub(super) struct OAuth {
    pub tokens: crate::oauth2::Tokens,
    pub root: Option<std::path::PathBuf>,
    pub selection: crate::workspace::Selection,
    pub network: Option<bruno_http::Network>,
}

pub(super) struct Hooks {
    session: Session,
    events: Sender<Event>,
    state: State,
    pub modules: Option<std::path::PathBuf>,
    pub oauth: Option<OAuth>,
    sent: Vec<Value>,
    received: Vec<Value>,
    trailers: Vec<(String, String)>,
    status_text: String,
    started: Instant,
    output_bytes: usize,
    history_bytes: usize,
}

impl Hooks {
    pub fn new(mut state: State, session: Session, events: Sender<Event>) -> Self {
        session
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .apply(&mut state);
        Self {
            session,
            events,
            state,
            modules: None,
            oauth: None,
            sent: vec![],
            received: vec![],
            trailers: vec![],
            status_text: String::new(),
            started: Instant::now(),
            output_bytes: 0,
            history_bytes: 0,
        }
    }

    pub fn vars(&self) -> Vars {
        let s = &self.state;
        [
            &s.scopes.global_env,
            &s.scopes.collection,
            &s.env,
            &s.scopes.folder,
            &s.scopes.request,
            &s.vars,
        ]
        .into_iter()
        .flat_map(|scope| scope.clone())
        .collect()
    }

    pub async fn begin(&mut self, request: &mut Request) -> Result<()> {
        self.prepare(request, true).await
    }

    pub async fn prepare(&mut self, request: &mut Request, run_scripts: bool) -> Result<()> {
        // Inline authorization is supplied by the request's metadata.
        let oauth = (request.auth == "oauth2").then(|| request.auth_fields.clone());
        let mut auth = if request.auth == "inline" || oauth.is_some() {
            bruno_http::Auth::None
        } else {
            crate::engine::auth(&request.auth, &request.auth_fields)?
        };
        self.state.headers = request
            .metadata
            .iter()
            .filter(|row| !row.disabled)
            .map(|row| (row.name.clone(), row.value.clone()))
            .collect();
        if run_scripts {
            self.run(request, START, None).await?;
        }
        let vars = self.vars();
        request.url = interpolate(&request.url, &vars);
        for (name, value) in &mut self.state.headers {
            *name = interpolate(name, &vars);
            *value = interpolate(value, &vars);
        }
        request.metadata = self
            .state
            .headers
            .iter()
            .map(|(name, value)| Row {
                name: name.clone(),
                value: value.clone(),
                ..Default::default()
            })
            .collect();
        if let Some(fields) = oauth {
            let context = self
                .oauth
                .clone()
                .context("OAuth 2.0 needs the request opened from a collection")?;
            auth = match crate::oauth2::protocol_auth(
                &context.tokens,
                &fields,
                &vars,
                context.root.as_deref(),
                &context.selection,
                context.network,
            )
            .await?
            {
                // Bruno's placeOAuth2Token: a header, or the URL's query.
                bruno_http::Auth::ApiKey {
                    name,
                    value,
                    location: bruno_http::ApiKeyLocation::Query,
                } => {
                    request.url = with_query(&request.url, &name, &value);
                    bruno_http::Auth::None
                }
                bruno_http::Auth::ApiKey {
                    name,
                    value,
                    location,
                } => bruno_http::Auth::ApiKey {
                    name: name.to_ascii_lowercase(),
                    value,
                    location,
                },
                other => other,
            };
        }
        super::collection::authorize(&mut request.metadata, auth, &vars)
    }

    pub async fn sending(&mut self, request: &Request, data: Value) -> Result<()> {
        if request.scripts.is_empty() {
            return Ok(());
        }
        let message = timestamped(data);
        let bytes = serde_json::to_vec(&message)?.len();
        if self.history_bytes + bytes > 8 * 1024 * 1024 || self.sent.len() >= 2000 {
            let reason = "Scripted upload history exceeded 8 MiB or 2000 messages";
            let _ = self.events.send(Event::Script {
                passed: 0,
                failed: 0,
                error: true,
                text: reason.into(),
                phase: SEND,
                message: Some(self.sent.len()),
                tests: vec![],
                error_text: Some(reason.into()),
            });
            bail!(reason);
        }
        self.run(request, SEND, Some(&message)).await?;
        self.history_bytes += bytes;
        self.sent.push(message);
        Ok(())
    }

    pub fn headers(&mut self, headers: &MetadataMap) {
        self.state.response_headers = pairs(headers);
    }

    pub fn trailers(&mut self, trailers: &MetadataMap) {
        self.trailers = pairs(trailers);
    }

    pub async fn received(&mut self, request: &Request, data: Value) {
        self.received.push(timestamped(data));
        // A failed receive hook is reported but cannot suppress subsequent replies.
        let _ = self.run(request, RECEIVE, None).await;
    }

    pub async fn end(&mut self, request: &Request, result: &Result<()>) {
        self.state.elapsed_ms = self.started.elapsed().as_millis().max(1) as u64;
        match result {
            Ok(()) => {
                self.state.status = 0;
                self.status_text = "OK".into();
            }
            Err(err) => {
                if let Some(status) = err.downcast_ref::<Status>() {
                    self.state.status = status.code() as u16;
                    self.status_text = status.message().into();
                    self.trailers(status.metadata());
                } else {
                    self.state.status = tonic::Code::Unknown as u16;
                    self.status_text = err.to_string();
                }
            }
        }
        for phase in [END, "tests"] {
            let _ = self.run(request, phase, None).await;
        }
    }

    async fn run(&mut self, request: &Request, phase: &str, message: Option<&Value>) -> Result<()> {
        let Some(source) = request.scripts.get(phase) else {
            return Ok(());
        };
        let result = self.evaluate(request, phase, message, source).await;
        let mut text = String::new();
        let mut passed = 0;
        let mut failed = 0;
        if let Ok(report) = &result {
            passed = report.passed();
            failed = report.failed();
            crate::devtools::script_logs(&report.logs, &report.levels);
            for log in &report.logs {
                text.push_str(&format!("  {log}\n"));
            }
            for test in &report.tests {
                let marker = if test.passed { "PASS" } else { "FAIL" };
                text.push_str(&format!("  {marker}  {}\n", test.name));
                if let Some(msg) = &test.error {
                    text.push_str(&format!("    {msg}\n"));
                }
            }
        }
        let error = match &result {
            Ok(_) if !self.state.response.is_empty() => Some(self.state.response.clone()),
            Err(e) => Some(format!("{e:#}")),
            _ => None,
        };
        let message_number = match phase {
            SEND => format!("Message {}: ", self.sent.len() + 1),
            RECEIVE => format!("Message {}: ", self.received.len()),
            _ => String::new(),
        };
        // Bruno's `messageIndex`: the message a per-message hook ran for.
        let message = match phase {
            SEND => Some(self.sent.len()),
            RECEIVE => Some(self.received.len().saturating_sub(1)),
            _ => None,
        };
        let tests = result
            .as_ref()
            .map(|report| report.tests.clone())
            .unwrap_or_default();
        let phase_key = super::response::phase_key(phase);
        if let Some(msg) = &error {
            text.push_str(&format!("  ERROR  {message_number}{msg}\n"));
        }
        if self.output_bytes < 1024 * 1024 {
            self.output_bytes += text.len();
            if self.output_bytes >= 1024 * 1024 {
                text = "Script detail limit reached (1 MiB)".into();
            }
        } else {
            text.clear();
        }
        let _ = self.events.send(Event::Script {
            passed,
            failed,
            error_text: error.as_ref().map(|e| format!("{message_number}{e}")),
            error: error.is_some(),
            text: format!("{message_number}{phase}    {passed} passed    {failed} failed\n{text}"),
            phase: phase_key,
            message,
            tests,
        });
        if let Some(message) = error {
            bail!("{phase}: {message}");
        }
        Ok(())
    }

    async fn evaluate(
        &mut self,
        request: &Request,
        phase: &str,
        message: Option<&Value>,
        source: &str,
    ) -> Result<Report> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Snapshot<'a> {
            phase: &'a str,
            complete: bool,
            request: Value,
            message: Option<&'a Value>,
            sent: &'a [Value],
            received: &'a [Value],
            trailers: &'a [(String, String)],
            status: u16,
            duration: u64,
            status_text: &'a str,
        }
        let call = Snapshot {
            phase,
            complete: matches!(phase, END | "tests"),
            request: json!({
                "url": request.url,
                "method": request.method,
                "name": request.name,
                "methodType": request.kind,
                "protoPath": request.proto,
                "authMode": if request.auth.is_empty() { "none" } else { &request.auth }
            }),
            message,
            sent: &self.sent,
            received: &self.received,
            trailers: &self.trailers,
            status_text: &self.status_text,
            status: self.state.status,
            duration: self.state.elapsed_ms,
        };
        // A server may finish while an upload hook is still pending. Keep
        // the last committed state available for the final hooks in that case.
        let mut state = self.state.clone();
        state.body = serde_json::to_string(&call)?;
        state.response.clear();
        // Catch ordinary JS exceptions inside the run. Like Bruno, retain
        // already registered tests and variable writes even on a thrown hook.
        let prefix = include_str!("hooks.js");
        let script = format!(
            r#"{prefix}
try {{
  await (async () => {{
{source}
  }})();
}} catch (e) {{
  reportHookError(String(e?.message ?? e) || 'Script threw');
}}"#
        );
        let modules = self.modules.clone();
        let (state, report) = tokio::task::spawn_blocking(move || {
            let report = bruno_script::run_logged(&mut state, &script, modules.as_deref());
            (state, report)
        })
        .await
        .context("QuickJS worker")?;
        self.state = state;
        self.state.body = String::new();
        let report = report.map_err(|failure| {
            // Bruno's console is live, so lines before the failure show.
            crate::devtools::script_logs(&failure.logs, &failure.levels);
            failure.error
        })?;
        self.session
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .commit(&self.state, &report);
        Ok(report)
    }
}

#[cfg(test)]
mod tests;
