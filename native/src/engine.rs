use crate::graphql::{self, Schema};
use crate::response::{Body, Reply, ScriptKind, TestResults, TestRow};
use crate::workspace::Selection;
use anyhow::{bail, Context, Result};
use bruno_files::{Document, Field, Request};
use bruno_http::{BodyKind, Client};
use bruno_script::State;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Engine {
    pub uploads: crate::uploads::Uploads,
    client: Arc<Mutex<crate::network::Session>>,
    pub on_sse: Option<bruno_http::StreamObserver>,
    session: Arc<Mutex<Variables>>,
    tokens: crate::oauth2::Tokens,
    /// Records the next send for the response pane's timeline.
    pub trace: Option<crate::response::timeline::Recorder>,
    /// Whether this send asks for `{{?prompt}}` values first, or has them.
    pub prompts: crate::prompts::Prompts,
    /// Set for a collection run: what `bru.runner` asked of it.
    pub run: Option<RunControl>,
}

/// What scripts asked of the collection run sending a request, through
/// `bru.runner`. Outside a run these calls change nothing, as in Bruno.
#[derive(Clone, Default)]
pub struct RunControl {
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl RunControl {
    /// `bru.runner.stopExecution()` ran since [`RunControl::take_stop`].
    pub fn take_stop(&self) -> bool {
        self.stop.swap(false, std::sync::atomic::Ordering::SeqCst)
    }
    fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A pre-request script called `bru.runner.skipRequest()` in a run: the
/// request was not sent. Its pre-request test rows stay for the results.
#[derive(Debug)]
pub struct RequestSkipped {
    pub pre_tests: Vec<TestRow>,
}

impl std::fmt::Display for RequestSkipped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Request has been skipped from pre-request script")
    }
}

impl std::error::Error for RequestSkipped {}

#[derive(Clone, Default)]
struct Variables {
    runtime: BTreeMap<String, String>,
    environment: BTreeMap<String, Option<String>>,
    collection: BTreeMap<String, Option<String>>,
    global: BTreeMap<String, Option<String>>,
}

impl Variables {
    fn apply(&self, state: &mut State) {
        state.vars.extend(self.runtime.clone());
        for (changes, scope) in [
            (&self.environment, &mut state.env),
            (&self.collection, &mut state.scopes.collection),
            (&self.global, &mut state.scopes.global_env),
        ] {
            for (name, value) in changes {
                if let Some(value) = value {
                    scope.insert(name.clone(), value.clone());
                } else {
                    scope.remove(name);
                }
            }
        }
    }

    // Merge only the keys this execution touched. Other tabs may have
    // completed requests while this one was in flight.
    fn commit(&mut self, log: &Log, state: &State) {
        for name in &log.changed_vars {
            if name.starts_with("process.env.") {
                continue;
            }
            if let Some(value) = state.vars.get(name) {
                self.runtime.insert(name.clone(), value.clone());
            } else {
                self.runtime.remove(name);
            }
        }
        for (names, target, values) in [
            (&log.changed_env, &mut self.environment, &state.env),
            (
                &log.changed_global,
                &mut self.global,
                &state.scopes.global_env,
            ),
            (
                &log.changed_collection,
                &mut self.collection,
                &state.scopes.collection,
            ),
        ] {
            for name in names {
                target.insert(name.clone(), values.get(name).cloned());
            }
        }
    }
}

/// A run's variables and the session's they started from.
pub struct RunVars {
    app: Arc<Mutex<Variables>>,
    run: Arc<Mutex<Variables>>,
    seed: Variables,
}

impl RunVars {
    /// Give the session every variable the run set or removed, leaving the
    /// rest as other requests may have changed them meanwhile.
    pub fn write_back(self) {
        let run = self
            .run
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut app = self
            .app
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        fn merge<V: Clone + PartialEq>(
            seed: &BTreeMap<String, V>,
            run: &BTreeMap<String, V>,
            app: &mut BTreeMap<String, V>,
        ) {
            for name in seed.keys().chain(run.keys()) {
                match (seed.get(name), run.get(name)) {
                    (before, Some(after)) if before != Some(after) => {
                        app.insert(name.clone(), after.clone());
                    }
                    (Some(_), None) => {
                        app.remove(name);
                    }
                    _ => {}
                }
            }
        }
        merge(&self.seed.runtime, &run.runtime, &mut app.runtime);
        merge(
            &self.seed.environment,
            &run.environment,
            &mut app.environment,
        );
        merge(&self.seed.collection, &run.collection, &mut app.collection);
        merge(&self.seed.global, &run.global, &mut app.global);
    }
}

#[derive(Default)]
struct Log {
    modules: Option<PathBuf>,
    text: String,
    failed: bool,
    changed_vars: Vec<String>,
    changed_env: Vec<String>,
    changed_global: Vec<String>,
    changed_collection: Vec<String>,
    results: TestResults,
    logs: Vec<String>,
    errors: Vec<String>,
    /// The first post-response and tests script errors, for the runner.
    script_errors: Vec<(ScriptKind, String)>,
    /// Names scripts read or interpolated but could not find.
    unresolved: Vec<String>,
    /// `bru.runner.skipRequest()` and `stopExecution()` were called.
    skip: bool,
    stop: bool,
    /// The request file, relative to the collection (`/`-separated), for
    /// the errors card's source.
    file: Option<String>,
    /// Where the request's own scripts threw, by script kind.
    contexts: Arc<Mutex<Vec<(&'static str, crate::response::timeline::ErrorContext)>>>,
}

/// Bruno's `formatErrorWithContextV2` for a script of this app's engine:
/// the script's own lines (as its editor numbers them), three either side
/// of the one that threw, and its stack frames named after `file`.
pub(crate) fn error_context(
    error: &bruno_script::Error,
    script: &str,
    file: &str,
) -> Option<crate::response::timeline::ErrorContext> {
    let bruno_script::Error::Thrown { name, .. } = error else {
        return None;
    };
    let (line, _) = error.location()?;
    let lines: Vec<&str> = script
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    if line == 0 || line as usize > lines.len() {
        return None;
    }
    let first = line.saturating_sub(3).max(1);
    let last = (line + 3).min(lines.len() as u32);
    let stack = error.frames().map(|frames| {
        frames
            .iter()
            .map(|frame| format!("    {}", frame.replace("eval_script:", &format!("{file}:"))))
            .collect::<Vec<_>>()
            .join("\n")
    });
    Some(crate::response::timeline::ErrorContext {
        file: file.to_owned(),
        line,
        lines: (first..=last)
            .map(|n| (n, lines[n as usize - 1].to_owned(), n == line))
            .collect(),
        error_type: name.clone(),
        stack,
    })
}

/// The request file as the errors card names it: relative to the
/// collection (`/`-separated); a file outside it by its name alone, so no
/// absolute path reaches the card or the clipboard.
fn script_file_label(root: Option<&Path>, path: &Path) -> String {
    match root.and_then(|root| path.strip_prefix(root).ok()) {
        Some(relative) => relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        None => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// The phase of a script that failed; the context of its error.
#[derive(Debug)]
pub struct ScriptFailed(pub String);

impl std::fmt::Display for ScriptFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} script", self.0)
    }
}

/// What a failed script threw, as JavaScript's `error.message` reads it.
fn script_message(error: &anyhow::Error) -> String {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<bruno_script::Error>())
        .map_or_else(|| error.to_string(), bruno_script::Error::message)
}

impl Log {
    fn run(&mut self, state: &mut State, script: &str, phase: &str) -> Result<()> {
        if script.trim().is_empty() {
            return Ok(());
        }
        let mut report = match bruno_script::run_logged(state, script, self.modules.as_deref()) {
            Ok(report) => report,
            Err(failure) => {
                // Bruno's console is live, so lines before the throw show.
                crate::devtools::script_logs(&failure.logs, &failure.levels);
                let kind = match phase {
                    "Pre-request" => Some("pre-request"),
                    "Post-response" => Some("post-response"),
                    "Tests" => Some("test"),
                    _ => None,
                };
                if let (Some(kind), Some(file)) = (kind, &self.file) {
                    if let Some(context) = error_context(&failure.error, script, file) {
                        let mut contexts = self
                            .contexts
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if !contexts.iter().any(|(k, _)| *k == kind) {
                            contexts.push((kind, context));
                        }
                    }
                }
                // Bruno keeps a failed script's partial results, so a stop
                // asked before the throw still ends the run (a pre-request
                // error ends the request before the runner looks).
                self.stop |= failure.stop_execution;
                return Err(
                    anyhow::Error::new(*failure.error).context(ScriptFailed(phase.to_owned()))
                );
            }
        };
        for name in std::mem::take(&mut report.unresolved) {
            if !self.unresolved.contains(&name) {
                self.unresolved.push(name);
            }
        }
        self.failed |= report.failed() > 0;
        self.skip |= report.skip_request;
        self.stop |= report.stop_execution;
        writeln!(
            self.text,
            "{phase}    {} passed    {} failed",
            report.passed(),
            report.failed()
        )?;
        self.changed_vars.extend(report.changed_vars);
        self.changed_env.extend(report.changed_env);
        self.changed_global.extend(report.changed_global_env);
        self.changed_collection.extend(report.changed_collection);
        crate::devtools::script_logs(&report.logs, &report.levels);
        for line in report.logs {
            writeln!(self.text, "{line}")?;
            self.logs.push(line);
        }
        for test in report.tests {
            let status = if test.passed { "PASS" } else { "FAIL" };
            writeln!(
                self.text,
                "{status}  {}  {}",
                test.name,
                test.error.as_deref().unwrap_or_default()
            )?;
            self.results.push(
                phase,
                TestRow {
                    name: test.name,
                    passed: test.passed,
                    error: test.error,
                },
            );
        }
        Ok(())
    }
    /// Bruno's runner lists one error row per script kind: its combined
    /// post-response or tests script stops at the first throw.
    fn script_error(&mut self, phase: &str, error: &anyhow::Error) {
        let kind = match phase {
            "Inherited post-response" | "Post-response" | "Post Response variables" => {
                ScriptKind::PostResponse
            }
            "Inherited tests" | "Tests" => ScriptKind::Tests,
            _ => return,
        };
        if self.script_errors.iter().any(|(known, _)| *known == kind) {
            return;
        }
        // The script's own message, without the phase this engine adds.
        self.script_errors.push((kind, script_message(error)));
    }
    fn fail(&mut self, error: impl std::fmt::Display) {
        self.failed = true;
        let message = format!("{error:#}");
        let _ = writeln!(self.text, "{message}");
        self.errors.push(message);
    }
}

fn variables(state: &State) -> BTreeMap<String, String> {
    let scopes = &state.scopes;
    [
        &scopes.global_env,
        &scopes.collection,
        &state.env,
        &scopes.folder,
        &scopes.request,
        &state.vars,
    ]
    .into_iter()
    .flat_map(|values| values.iter())
    .map(|(k, v)| (k.clone(), v.clone()))
    .collect()
}

/// Load enabled variables into one read-only scope, converting typed values
/// as Bruno does at request time and recording which ones are typed.
fn load_vars(state: &mut State, scope: &str, fields: &[Field]) {
    let values = match scope {
        "collection" => &mut state.scopes.collection,
        "folder" => &mut state.scopes.folder,
        _ => &mut state.scopes.request,
    };
    let typed = &mut state.scopes.typed;
    for field in fields
        .iter()
        .filter(|x| x.enabled && !x.name.trim().is_empty())
    {
        let key = (scope.to_owned(), field.name.clone());
        match crate::vartype::runtime_text(&field.value, &field.data_type) {
            Some(text) => {
                values.insert(field.name.clone(), text);
                typed.insert(key);
            }
            None => {
                values.insert(field.name.clone(), field.value.clone());
                typed.remove(&key);
            }
        }
    }
}

fn pairs(fields: &[Field]) -> Vec<(String, String)> {
    fields
        .iter()
        .filter(|x| x.enabled && !x.name.trim().is_empty())
        .map(|x| (x.name.clone(), x.value.clone()))
        .collect()
}

impl Engine {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: Arc::new(Mutex::new(crate::network::Session::new()?)),
            on_sse: None,
            uploads: Default::default(),
            session: Default::default(),
            tokens: Default::default(),
            trace: None,
            prompts: Default::default(),
            run: None,
        })
    }

    /// An engine for a collection run, as Bruno's runner: it shares this
    /// session's cookies and OAuth tokens and starts from its variables.
    /// [`RunVars::write_back`] hands what the run changed back.
    pub fn for_run(&self) -> (Self, RunVars) {
        let seed = self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let run = Arc::new(Mutex::new(seed.clone()));
        let engine = Self {
            client: self.client.clone(),
            on_sse: None,
            uploads: Default::default(),
            session: run.clone(),
            tokens: self.tokens.clone(),
            trace: None,
            prompts: Default::default(),
            run: Some(RunControl::default()),
        };
        let vars = RunVars {
            app: self.session.clone(),
            run,
            seed,
        };
        (engine, vars)
    }

    /// Whether the session keeps a downloaded PAC script.
    #[cfg(test)]
    pub fn pac_cached(&self) -> bool {
        self.client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pac_cached()
    }

    /// Use `client` as this engine's session (tests).
    #[cfg(test)]
    pub fn set_client_for_test(&self, client: bruno_http::Client) {
        *self
            .client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            crate::network::Session::with_client(client);
    }

    /// Preferences > Proxy > PAC "Refetch".
    pub fn refresh_pac(&self) -> bool {
        self.client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear_pac()
    }

    /// A client of this session, for reading and editing its cookies.
    pub fn cookie_client(&self) -> bruno_http::Client {
        self.client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cookie_client()
    }

    /// The runtime variables scripts have set in this session.
    pub fn runtime_vars(&self) -> BTreeMap<String, String> {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .runtime
            .clone()
    }

    /// Set a runtime variable of this session, as Bruno's
    /// `appSetRuntimeVariable` does from the Variables sidebar.
    pub fn set_runtime_var(&self, name: &str, value: String) {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .runtime
            .insert(name.to_owned(), value);
    }

    /// Remove a runtime variable of this session (`deleteRuntimeVariable`).
    pub fn remove_runtime_var(&self, name: &str) {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .runtime
            .remove(name);
    }

    /// A runtime variable of this session, for tests.
    #[cfg(test)]
    pub fn runtime_var(&self, name: &str) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .runtime
            .get(name)
            .cloned()
    }

    // Schema discovery shares the active session and inherited auth. It
    // must not execute a request's mutation scripts, tests or assertions.
    pub async fn introspect(
        &self,
        req: Request,
        root: Option<PathBuf>,
        path: Option<PathBuf>,
        selection: Selection,
    ) -> Result<Schema> {
        let session = self.session.clone();
        let tokens = self.tokens.clone();
        let cache = self.client.clone();
        let (client, wire, oauth) = tokio::task::spawn_blocking(move || {
            let mut state = State {
                url: req.url.clone(),
                ..Default::default()
            };
            let mut wire = transport(&req);
            let (scopes, dotenv) = load_scopes(
                root.as_deref(),
                path.as_deref(),
                &selection,
                &req,
                &mut state,
            )?;
            session
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .apply(&mut state);
            wire.vars = variables(&state);
            let oauth = resolve_auth(
                &tokens,
                &req,
                &scopes,
                &mut wire,
                root.as_deref(),
                &selection,
            )?;
            wire.url = request_url(&req, &state.url, &wire.vars);
            wire.headers = state.headers;
            // Bruno's introspection request sets Accept itself and goes
            // through the same Axios instance: the runtime defaults are
            // added, with no request settings (so nothing is omitted).
            wire.headers
                .retain(|(name, _)| !name.eq_ignore_ascii_case("Accept"));
            wire.headers
                .push(("Accept".into(), "application/json".into()));
            let version = collection_http_version(root.as_deref(), true);
            crate::default_headers::apply(
                &mut wire.headers,
                &[],
                &[],
                version == bruno_http::HttpVersion::Http2,
            );
            wire.method = "POST".into();
            wire.body_kind = BodyKind::Json;
            wire.body = serde_json::json!({"query": graphql::INTROSPECTION}).to_string();
            let (client, _) =
                crate::network::client(&cache, root.as_deref(), &dotenv, Some(version))?;
            Ok::<_, anyhow::Error>((client, wire, oauth))
        })
        .await??;
        let response = execute(client, wire, oauth).await?;
        if response.truncated {
            bail!("GraphQL schema exceeded the response size limit");
        }
        tokio::task::spawn_blocking(move || Schema::parse(response.status, &response.body)).await?
    }

    /// Whether `other` is a clone of this engine (the same session).
    pub fn same(&self, other: &Engine) -> bool {
        Arc::ptr_eq(&self.session, &other.session) && Arc::ptr_eq(&self.client, &other.client)
    }

    /// The OAuth 2.0 tokens of this session, shared with gRPC and
    /// WebSocket requests.
    pub fn oauth_tokens(&self) -> crate::oauth2::Tokens {
        self.tokens.clone()
    }

    /// Resolve the same scope and session variables as Send, without running scripts.
    pub fn review_oauth(
        &self,
        req: &Request,
        root: Option<&Path>,
        path: Option<&Path>,
        selection: Selection,
    ) -> Result<crate::oauth2::Account> {
        let mut state = State::default();
        let (scopes, dotenv) = load_scopes(root, path, &selection, req, &mut state)?;
        let (kind, fields) = effective_auth(req, &scopes);
        if kind != "oauth2" {
            bail!("No OAuth 2.0 settings in this request or its parent scopes");
        }
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .apply(&mut state);
        let (client, _) = crate::network::client(&self.client, root, &dotenv, None)?;
        let vars = variables(&state);
        let mut account = self.tokens.account(fields, &vars, root, &selection)?;
        if req.auth_type == "oauth2" {
            account = account.with_params(&req.oauth2_params, &vars);
        }
        Ok(account.with_network(client.network().clone()))
    }

    pub async fn send(
        &self,
        req: Request,
        root: Option<PathBuf>,
        path: Option<PathBuf>,
        selection: Selection,
    ) -> Result<Reply> {
        let session = self.session.clone();
        let uploads = self.uploads.clone();
        let tokens = self.tokens.clone();
        let cache = self.client.clone();
        let prompts = self.prompts.clone();
        let run = self.run.clone();
        let contexts: Arc<Mutex<Vec<_>>> = Default::default();
        let hand_contexts = |trace: &Option<crate::response::timeline::Recorder>| {
            if let Some(trace) = trace {
                let found = std::mem::take(
                    &mut *contexts
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                );
                for (kind, context) in found {
                    trace.error_context(kind, context);
                }
            }
        };
        let contexts_in = contexts.clone();
        let prepared = tokio::task::spawn_blocking(move || {
            let contexts = contexts_in;
            let mut state = State {
                url: req.url.clone(),
                method: req.method.clone(),
                body: if req.body_type == "graphql" {
                    graphql::script_body(&req.graphql)
                } else if matches!(
                    req.body_type.as_str(),
                    "none" | "formUrlEncoded" | "multipartForm" | "file"
                ) {
                    String::new()
                } else {
                    req.body.clone()
                },
                ..Default::default()
            };
            let mut log = Log {
                modules: root.clone().filter(|_| selection.modules),
                file: path
                    .as_deref()
                    .map(|path| script_file_label(root.as_deref(), path)),
                contexts: contexts.clone(),
                ..Log::default()
            };
            let mut wire = transport(&req);
            let (scopes, dotenv) = load_scopes(
                root.as_deref(),
                path.as_deref(),
                &selection,
                &req,
                &mut state,
            )?;
            session
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .apply(&mut state);
            // Bruno asks for {{?prompt}} values before anything runs.
            if prompts == crate::prompts::Prompts::Ask {
                let scoped = &state.scopes;
                let headers = scopes
                    .iter()
                    .flat_map(|scope| &scope.headers)
                    .chain(&req.headers)
                    .filter(|h| h.enabled);
                let asked = crate::prompts::for_request(
                    &req,
                    [
                        &scoped.global_env,
                        &scoped.collection,
                        &state.env,
                        &scoped.folder,
                        &scoped.request,
                        &state.vars,
                    ],
                    headers,
                    effective_auth(&req, &scopes).1,
                );
                if !asked.is_empty() {
                    return Err(crate::prompts::NeedPrompts(asked).into());
                }
            }
            let prompt_vars = crate::prompts::variables(&prompts);
            for scope in &scopes {
                log.run(&mut state, &scope.pre_script, "Inherited pre-request")?;
            }
            log.run(&mut state, &req.pre_script, "Pre-request")?;
            if let Some(run) = &run {
                // Bruno's runner skips before it looks at a stop, and the
                // next request starts with no stop asked.
                if log.skip {
                    session
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .commit(&log, &state);
                    return Err(RequestSkipped {
                        pre_tests: std::mem::take(&mut log.results.pre),
                    }
                    .into());
                }
                if log.stop {
                    run.stop();
                }
            }
            wire.method = state.method.clone();
            wire.body = state.body.clone();
            wire.headers = state.headers.clone();
            wire.vars = variables(&state);
            wire.vars.extend(prompt_vars);
            wire.url = request_url(&req, &state.url, &wire.vars);
            // Bruno's runtime defaults (User-Agent, Accept, …) unless the
            // request set them or omits them; a GraphQL subscription's
            // WebSocket handshake keeps its own.
            let ws = wire
                .url
                .trim_start()
                .get(..3)
                .is_some_and(|s| s.eq_ignore_ascii_case("ws:"))
                || wire
                    .url
                    .trim_start()
                    .get(..4)
                    .is_some_and(|s| s.eq_ignore_ascii_case("wss:"));
            if !ws {
                let http2 = collection_http_version(root.as_deref(), req.body_type == "graphql")
                    == bruno_http::HttpVersion::Http2;
                let own_encoding = wire
                    .headers
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case("Accept-Encoding"));
                crate::default_headers::apply(
                    &mut wire.headers,
                    &req.settings.omit_headers,
                    &state.deleted_headers,
                    http2,
                );
                // Bruno signs AWS SigV4 in an Axios interceptor, before the
                // HTTP adapter adds Accept-Encoding: leave the default to
                // the HTTP client, which adds it after signing.
                if !own_encoding && effective_auth(&req, &scopes).0 == "awsv4" {
                    wire.headers
                        .retain(|(n, _)| !n.eq_ignore_ascii_case("Accept-Encoding"));
                }
            }
            let oauth = resolve_auth(
                &tokens,
                &req,
                &scopes,
                &mut wire,
                root.as_deref(),
                &selection,
            )?;
            // Bruno's interpolation reports what it could not resolve: the
            // URL (path parameters before encoding), headers, GraphQL query
            // and variables, then the rest.
            let graphql_text = (req.body_type == "graphql").then(|| wire.body.clone());
            let scanned_url = if req.settings.encode_url {
                substitute_path(&state.url, &req.path_params, None)
            } else {
                wire.url.clone()
            };
            wire.body_kind = match req.body_type.as_str() {
                "graphql" => {
                    let kind = graphql::prepare(&mut wire)?;
                    state.body.clone_from(&wire.body);
                    kind
                }
                "json" => BodyKind::Json,
                "none" | "" | "text" => BodyKind::Text,
                "formUrlEncoded" => BodyKind::Form(pairs(&req.form)),
                "multipartForm" | "file" => uploads.body(&req)?,
                "xml" | "sparql" => {
                    if !wire
                        .headers
                        .iter()
                        .any(|(k, _)| k.eq_ignore_ascii_case("Content-Type"))
                    {
                        let mime = if req.body_type == "xml" {
                            "application/xml"
                        } else {
                            "application/sparql-query"
                        };
                        wire.headers.push(("Content-Type".into(), mime.into()));
                    }
                    BodyKind::Text
                }
                other => bail!("Unsupported request body format: {other}"),
            };
            let graphql = req.body_type == "graphql";
            let scripts = response_scripts(req, scopes, root.as_deref())?;
            let version = collection_http_version(root.as_deref(), graphql);
            let (client, warnings) =
                crate::network::client(&cache, root.as_deref(), &dotenv, Some(version))?;
            for warning in warnings {
                writeln!(log.text, "Warning: {warning}")?;
            }
            let mut unresolved = log.unresolved.clone();
            for name in wire.unresolved_variables_with(&scanned_url, graphql_text.as_deref()) {
                if !unresolved.contains(&name) {
                    unresolved.push(name);
                }
            }
            Ok::<_, anyhow::Error>(((client, wire, oauth, unresolved), state, log, scripts))
        })
        .await?;
        hand_contexts(&self.trace);
        let (outgoing, mut state, mut log, scripts) = prepared?;
        let (client, mut wire, mut oauth, unresolved) = outgoing;
        wire.on_sse.clone_from(&self.on_sse);
        if let Some(trace) = &self.trace {
            trace.set_unresolved(unresolved);
            wire.trace = Some(trace.http.clone());
            oauth = oauth.map(|account| account.with_trace(trace.clone()));
        }
        let url = wire.url.clone();
        let response = execute(client, wire, oauth).await?;
        let (reply, log, state) = tokio::task::spawn_blocking(move || {
            if response.truncated {
                log.fail("Response truncated at 16 MiB. Scripts and tests skipped.");
            } else if !scripts.is_empty() {
                state.status = response.status;
                state.elapsed_ms = response.elapsed.as_millis() as u64;
                state.response_headers = response.headers.clone();
                state.response = String::from_utf8_lossy(&response.body).into_owned();
                state.url = response.final_url;
                for (script, phase) in scripts {
                    if let Err(error) = log.run(&mut state, &script, phase) {
                        log.script_error(phase, &error);
                        log.fail(error);
                    }
                }
            }
            let reply = Reply {
                status: response.status,
                elapsed: response.elapsed,
                headers: response.headers,
                view: Arc::new(Body::new(&response.body)),
                raw: Arc::from(response.body),
                failed: log.failed,
                reason: response.reason,
                url,
                results: std::mem::take(&mut log.results),
                logs: std::mem::take(&mut log.logs),
                errors: std::mem::take(&mut log.errors),
                script_errors: std::mem::take(&mut log.script_errors),
            };
            (reply, log, state)
        })
        .await?;
        if let Some(trace) = &self.trace {
            // Post-response and test scripts report what they read, too.
            trace.add_unresolved(&log.unresolved);
        }
        hand_contexts(&self.trace);
        if let (true, Some(run)) = (log.stop, &self.run) {
            run.stop();
        }
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .commit(&log, &state);
        Ok(reply)
    }
}

fn transport(req: &Request) -> bruno_http::Request {
    bruno_http::Request {
        encode_url: req.settings.encode_url,
        timeout: std::time::Duration::from_millis(
            req.settings
                .timeout_ms
                .unwrap_or_else(crate::network::inherited_timeout_ms),
        ),
        max_redirects: if req.settings.follow_redirects {
            req.settings.max_redirects
        } else {
            0
        },
        forward_authorization: req.settings.forward_authorization,
        ..Default::default()
    }
}

type Script = (String, &'static str);

/// The collection's HTTP or GraphQL HTTP version (Settings > HTTP /
/// GraphQL); Inherit, or no collection, takes Bruno's default.
fn collection_http_version(root: Option<&Path>, graphql: bool) -> bruno_http::HttpVersion {
    root.and_then(|root| crate::collconfig::read(root).ok())
        .map_or_else(crate::network::inherited_http_version, |config| {
            config.version_for(graphql)
        })
}

fn response_scripts(
    req: Request,
    scopes: Vec<bruno_files::Scope>,
    root: Option<&Path>,
) -> Result<Vec<Script>> {
    let mut sequential = false;
    if let Some(config) = root.map(|r| r.join("bruno.json")).filter(|p| p.is_file()) {
        let settings: serde_json::Value =
            serde_json::from_reader(std::fs::File::open(config)?).context("Invalid bruno.json")?;
        sequential = settings["scripts"]["flow"] == "sequential";
    }
    let variables: Vec<_> = scopes
        .iter()
        .flat_map(|scope| pairs(&scope.post_vars))
        .chain(pairs(&req.post_vars))
        .collect();
    let mut post = Vec::new();
    let mut tests = Vec::new();
    for scope in scopes {
        post.push((scope.post_script, "Inherited post-response"));
        tests.push((scope.tests, "Inherited tests"));
    }
    post.push((req.post_script, "Post-response"));
    tests.push((req.tests, "Tests"));
    if !sequential {
        post.reverse();
        tests.reverse();
    }
    if !variables.is_empty() {
        let data = serde_json::to_string(&variables)?;
        let runner = include_str!("post_vars.js");
        post.insert(
            0,
            (
                format!("{runner}\nsetResponseVariables({data});"),
                "Post Response variables",
            ),
        );
    }
    let assertions = pairs(&req.assertions);
    if !assertions.is_empty() {
        let data = serde_json::to_string(&assertions)?;
        let runner = include_str!("assertions.js");
        post.push((format!("{runner}\ncheckAssertions({data});"), "Assertions"));
    }
    post.extend(tests);
    post.retain(|(script, _)| !script.trim().is_empty());
    Ok(post)
}

pub fn create(path: &Path, req: &Request) -> Result<Document> {
    Ok(Document::create(path, req.clone())?)
}

fn resolve_auth(
    tokens: &crate::oauth2::Tokens,
    req: &Request,
    scopes: &[bruno_files::Scope],
    wire: &mut bruno_http::Request,
    root: Option<&Path>,
    selection: &Selection,
) -> Result<Option<crate::oauth2::Account>> {
    let (kind, fields) = effective_auth(req, scopes);
    if kind == "oauth2" {
        let account = tokens.account(fields, &wire.vars, root, selection)?;
        // Only the request's own OAuth 2.0 carries its Additional Parameters.
        let account = if req.auth_type == "oauth2" {
            account.with_params(&req.oauth2_params, &wire.vars)
        } else {
            account
        };
        return Ok(Some(account));
    }
    wire.auth = if kind == "oauth1" {
        bruno_http::Auth::OAuth1(bruno_http::OAuth1::new(pairs(fields), root))
    } else {
        auth(kind, fields)?
    };
    Ok(None)
}

/// The message of the pre-request script error that stopped a send, for
/// the response pane's errors card; other failures give `None`.
pub fn pre_request_error(error: &anyhow::Error) -> Option<String> {
    let phase = error.downcast_ref::<ScriptFailed>()?;
    if !phase.0.to_ascii_lowercase().ends_with("pre-request") {
        return None;
    }
    Some(script_message(error))
}

// Only a dispatched request can trigger token I/O. Keep it in the same
// cancellable future and timeout budget as the authenticated HTTP request.
pub(crate) async fn execute(
    client: Client,
    mut wire: bruno_http::Request,
    oauth: Option<crate::oauth2::Account>,
) -> Result<bruno_http::Response> {
    let websocket = matches!(wire.body_kind, BodyKind::Graphql(_))
        && matches!(wire.resolved_url()?.scheme(), "ws" | "wss");
    if !websocket && oauth.is_none() {
        return Ok(client.execute(wire).await?);
    }
    let cancel = wire.cancel.clone();
    let timeout = wire.timeout;
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(bruno_http::Error::Cancelled.into()),
        _ = tokio::time::sleep(timeout), if !timeout.is_zero() => Err(bruno_http::Error::Timeout.into()),
        result = async {
            if let Some(account) = oauth {
                wire.auth = account.with_network(client.network().clone()).placement().await?;
            }
            if websocket {
                return graphql::subscribe(client,wire).await;
            }
            Ok(client.execute(wire).await?)
        } => result,
    }
}

pub(crate) fn auth(kind: &str, fields: &[Field]) -> Result<bruno_http::Auth> {
    use bruno_http::{ApiKeyLocation, Auth};
    let value = |name: &str| {
        fields
            .iter()
            .find(|f| f.enabled && f.name == name)
            .map(|f| f.value.clone())
            .unwrap_or_default()
    };
    Ok(match kind {
        "" | "none" | "inherit" => Auth::None,
        "basic" => Auth::Basic {
            username: value("username"),
            password: value("password"),
        },
        "bearer" => Auth::Bearer(value("token")),
        "apikey" | "apiKey" => Auth::ApiKey {
            name: value("key"),
            value: value("value"),
            location: match value("placement").as_str() {
                "queryparams" | "query" => ApiKeyLocation::Query,
                "header" | "headers" | "" => ApiKeyLocation::Header,
                _ => bail!("Unsupported API key placement"),
            },
        },
        "digest" => Auth::Digest {
            username: value("username"),
            password: value("password"),
        },
        "ntlm" => Auth::Ntlm {
            username: value("username"),
            password: value("password"),
            domain: value("domain"),
        },
        "wsse" => Auth::Wsse {
            username: value("username"),
            password: value("password"),
        },
        "awsv4" => Auth::AwsV4(bruno_http::AwsV4 {
            access_key_id: value("accessKeyId"),
            secret_access_key: value("secretAccessKey"),
            session_token: value("sessionToken"),
            service: value("service"),
            region: value("region"),
            profile_name: value("profileName"),
        }),
        "akamai-edgegrid" => Auth::EdgeGrid(bruno_http::EdgeGrid {
            access_token: value("accessToken"),
            client_token: value("clientToken"),
            client_secret: value("clientSecret"),
            base_url: value("baseURL"),
            nonce: value("nonce"),
            timestamp: value("timestamp"),
            headers_to_sign: value("headersToSign"),
            max_body_size: value("maxBodySize"),
        }),
        _ => bail!("Unsupported authorization: {kind}"),
    })
}

/// Like Bruno's mergeHeaders, only enabled rows replace an inherited header.
fn overlay_headers(base: &mut Vec<(String, String)>, fields: &[Field]) {
    base.retain(|(name, _)| {
        !fields
            .iter()
            .any(|f| f.enabled && f.name.eq_ignore_ascii_case(name))
    });
    base.extend(pairs(fields));
}

fn effective_auth<'a>(
    req: &'a Request,
    scopes: &'a [bruno_files::Scope],
) -> (&'a str, &'a [Field]) {
    inherited_auth(req, scopes, false)
}

/// The auth a request set to inherit takes from the deepest scope that sets
/// one; still `inherit` when none does. Sending stops at a folder set to
/// `none` (Bruno's mergeAuth); `skip_none` passes over it as the app's
/// `resolveInheritedAuth` does for Generate Code, where a collection set to
/// `none` then gives `none` all the same.
pub(crate) fn inherited_auth<'a>(
    req: &'a Request,
    scopes: &'a [bruno_files::Scope],
    skip_none: bool,
) -> (&'a str, &'a [Field]) {
    if req.auth_type == "inherit" {
        if let Some(scope) = scopes.iter().rev().find(|s| match s.auth_type.as_str() {
            "" | "inherit" => false,
            "none" => !skip_none,
            _ => true,
        }) {
            return (&scope.auth_type, &scope.auth);
        }
    }
    (&req.auth_type, &req.auth)
}

fn load_scopes(
    root: Option<&Path>,
    path: Option<&Path>,
    selection: &Selection,
    req: &Request,
    state: &mut State,
) -> Result<(Vec<bruno_files::Scope>, BTreeMap<String, String>)> {
    let mut scopes = Vec::new();
    let mut collection_layer = false;
    let mut local = BTreeMap::new();
    if let Some(root) = root {
        state.scopes.collection_name = root.file_name().map(|n| n.to_string_lossy().into_owned());
        collection_layer = [
            "collection.bru",
            "opencollection.yml",
            "opencollection.yaml",
        ]
        .iter()
        .any(|name| root.join(name).is_file());
        if let Some(path) = path {
            scopes = bruno_files::read_inheritance(root, path)?;
        } else {
            scopes.push(bruno_files::read_collection(root)?);
        }
        selection.load_environment(root, state)?;
        local.clone_from(&state.vars);
    } else {
        selection.load_global(state)?;
    }
    for (index, scope) in scopes.iter().enumerate() {
        overlay_headers(&mut state.headers, &scope.headers);
        if index == 0 && collection_layer {
            load_vars(state, "collection", &scope.vars);
        } else {
            load_vars(state, "folder", &scope.vars);
        }
    }
    overlay_headers(&mut state.headers, &req.headers);
    load_vars(state, "request", &req.vars);
    if !req.settings.encode_url {
        state.url = substitute_path(&state.url, &req.path_params, None);
    }
    Ok((scopes, local))
}

fn request_url(req: &Request, url: &str, vars: &BTreeMap<String, String>) -> String {
    // Delay encoding until pre-request scripts have supplied the variables.
    if req.settings.encode_url {
        substitute_path(url, &req.path_params, Some(vars))
    } else {
        url.to_owned()
    }
}

fn substitute_path(url: &str, fields: &[Field], vars: Option<&BTreeMap<String, String>>) -> String {
    if fields.is_empty() {
        return url.to_owned();
    }
    let (base, tail) =
        url.split_at(bruno_http::find_outside_prompts(url, &['?', '#']).unwrap_or(url.len()));
    let mut output = String::with_capacity(url.len());
    for (index, segment) in base.split('/').enumerate() {
        if index != 0 {
            output.push('/');
        }
        let param = segment.strip_prefix(':').and_then(|name| {
            // Rows are named as the URL's pathname spells the segment, so a
            // non-ASCII name is matched in its encoded form too.
            let encoded = crate::query::pathname_segment(name);
            fields.iter().find(|field| {
                field.enabled
                    && !name.is_empty()
                    && (field.name == name || encoded.as_deref() == Some(field.name.as_str()))
            })
        });
        match (param, vars) {
            (Some(field), Some(vars)) => output.push_str(&bruno_http::encode_component(
                &bruno_http::interpolate(&field.value, vars),
            )),
            (Some(field), None) => output.push_str(&field.value),
            _ => output.push_str(segment),
        }
    }
    output.push_str(tail);
    output
}

#[cfg(test)]
mod oauth1_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// Whether a test, assertion or script test of this name passed.
    fn passed(reply: &Reply, name: &str) -> bool {
        let r = &reply.results;
        [&r.pre, &r.post, &r.tests, &r.assertions]
            .into_iter()
            .flatten()
            .any(|row| row.name == name && row.passed)
    }

    #[test]
    fn b15_encoded_path_rows_fill_raw_segments() {
        // Rows named from the pathname (`%E5…`) fill the raw `:名前`.
        let fields = [Field {
            name: "%E5%90%8D%E5%89%8D".into(),
            value: "v".into(),
            enabled: true,
            ..Default::default()
        }];
        assert_eq!(substitute_path("/日本/:名前", &fields, None), "/日本/v");
        let raw = [Field {
            name: "名前".into(),
            ..fields[0].clone()
        }];
        assert_eq!(substitute_path("/:名前?x", &raw, None), "/v?x");
    }

    #[test]
    fn global_environment_yields_to_every_other_layer() {
        let mut state = State::default();
        for (k, v) in [("host", "global"), ("only", "global"), ("folder", "global")] {
            state.scopes.global_env.insert(k.into(), v.into());
        }
        state
            .scopes
            .collection
            .insert("folder".into(), "collection".into());
        state.env.insert("host".into(), "env".into());
        let vars = variables(&state);
        assert_eq!(vars["host"], "env");
        assert_eq!(vars["only"], "global");
        assert_eq!(vars["folder"], "collection");
    }

    #[test]
    fn folder_settings_apply_between_collection_and_request() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let inner = root.join("a/b");
        fs::create_dir_all(&inner)?;
        fs::write(
            root.join("collection.bru"),
            "headers {\n  X: c\n  Y: c\n}\n\nvars:pre-request {\n  v: c\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: t\n}\n\ntests {\n  // ct\n}\n",
        )?;
        fs::write(
            root.join("a/folder.bru"),
            "meta {\n  name: A\n}\n\nheaders {\n  X: a\n}\n\nvars:pre-request {\n  v: a\n}\n\nauth {\n  mode: inherit\n}\n\ntests {\n  // at\n}\n",
        )?;
        fs::write(
            inner.join("folder.yml"),
            "info:\n  name: B\n  type: folder\nrequest:\n  headers:\n    - name: Z\n      value: b\n  auth:\n    type: basic\n    username: u\n    password: p\n",
        )?;
        let req = Request {
            auth_type: "inherit".into(),
            headers: vec![Field {
                name: "Y".into(),
                value: "r".into(),
                ..Field::default()
            }],
            tests: "// rt".into(),
            ..Request::default()
        };
        let mut state = State::default();
        let (scopes, _) = load_scopes(
            Some(root),
            Some(&inner.join("req.bru")),
            &Selection::default(),
            &req,
            &mut state,
        )?;
        let header = |name: &str| {
            state
                .headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(header("X"), Some("a"));
        assert_eq!(header("Y"), Some("r"));
        assert_eq!(header("Z"), Some("b"));
        assert_eq!(state.scopes.collection["v"], "c");
        assert_eq!(state.scopes.folder["v"], "a");
        assert_eq!(effective_auth(&req, &scopes).0, "basic");
        let scripts = response_scripts(req, scopes, Some(root))?;
        let order: Vec<_> = scripts.iter().map(|(s, _)| s.trim()).collect();
        assert_eq!(order, ["// rt", "// at", "// ct"]);
        Ok(())
    }

    #[test]
    fn typed_variables_convert_at_request_time() {
        let mut state = State::default();
        let row = |name: &str, value: &str, kind: &str| Field {
            name: name.into(),
            value: value.into(),
            data_type: kind.into(),
            ..Field::default()
        };
        load_vars(
            &mut state,
            "request",
            &[
                row("port", " 0x1F ", "number"),
                row("flag", "yes", "boolean"),
                row("body", "{ \"a\": [1, 2] }", "object"),
                row("plain", "42", ""),
            ],
        );
        let request = &state.scopes.request;
        assert_eq!(request["port"], "31");
        assert_eq!(request["flag"], "yes");
        assert_eq!(request["body"], "{\"a\":[1,2]}");
        assert_eq!(request["plain"], "42");
        let typed: Vec<_> = state.scopes.typed.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(typed, ["body", "port"]);
    }

    #[test]
    fn commonjs_loads_collection_helpers_and_pure_js_packages_only_when_enabled() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("project");
        fs::create_dir_all(root.join("lib"))?;
        fs::write(root.join("lib/value.json"), r#"{"n": 42}"#)?;
        fs::write(
            root.join("lib/math.js"),
            "exports.value = require('./value.json').n;",
        )?;
        let package = root.join("node_modules/@team/sample");
        fs::create_dir_all(&package)?;
        fs::write(package.join("package.json"), r#"{"main":"./entry.cjs"}"#)?;
        fs::write(package.join("entry.cjs"), "module.exports = n => n*2;")?;
        fs::write(tmp.path().join("outside.js"), "module.exports = 1;")?;
        let mut state = State::default();
        let source = "const math = require('./lib/math'); bru.setVar('result',require('@team/sample')(math.value));";
        assert!(bruno_script::run(&mut state, source).is_err());
        let mut log = Log {
            modules: Some(root.clone()),
            ..Log::default()
        };
        log.run(&mut state, source, "Pre-request")?;
        assert_eq!(state.vars["result"], "84");
        for script in [
            "require('../outside')",
            "require('./lib/../../outside')",
            "require('fs')",
        ] {
            assert!(log.run(&mut state, script, "Pre-request").is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.path().join("outside.js"), root.join("link.js"))?;
            assert!(log
                .run(&mut state, "require('./link')", "Pre-request")
                .is_err());
        }
        Ok(())
    }

    #[test]
    fn advanced_assertions_run_against_response_and_variables() -> Result<()> {
        let mut state = State {
            response: r#"{"items":["bruno"],"ok":true}"#.into(),
            status: 201,
            ..Default::default()
        };
        state.vars.insert("lower".into(), "200".into());
        let cases = [
            ("res.status", "in [200, 201]"),
            ("res.status", "notIn 404,500"),
            ("res.status", "between {{lower}},299"),
            ("res.body.items", "length 1"),
            ("res.getBody().items[0]", "startsWith bru"),
            ("res.body.items[0]", "endsWith no"),
            ("res.body.items[0]", "matches /^bru/"),
            ("res.body.items[0]", "notMatches ^abc"),
            ("res.body.ok", "isTruthy"),
            ("!res.body.ok", "isFalsy"),
            ("res.body", "isJson"),
            ("res.getStatus()", "201"),
        ];
        let script = format!(
            "{}\ncheckAssertions({});",
            include_str!("assertions.js"),
            serde_json::to_string(&cases)?
        );
        let mut log = Log::default();
        log.run(&mut state, &script, "Assertions")?;
        assert!(!log.failed, "{}", log.text);
        assert_eq!(log.text.matches("PASS  ").count(), cases.len());
        Ok(())
    }

    #[test]
    fn invalid_response_variable_reports_its_name_and_preserves_valid_values() -> Result<()> {
        let mut state = State {
            response: r#"{"name":"ping"}"#.into(),
            ..Default::default()
        };
        state.env.insert("prefix".into(), "qa".into());
        let req = Request {
            post_vars: vec![
                Field {
                    name: "broken".into(),
                    value: "res.body.".into(),
                    ..Default::default()
                },
                Field {
                    name: "result".into(),
                    value: "prefix + '-' + res.body.name".into(),
                    ..Default::default()
                },
                Field {
                    name: "ignored".into(),
                    value: "invalid(".into(),
                    enabled: false,
                    ..Default::default()
                },
            ],
            post_script: "bru.setVar('after', bru.getVar('result'));".into(),
            ..Default::default()
        };
        let mut log = Log::default();
        for (script, phase) in response_scripts(req, vec![], None)? {
            log.run(&mut state, &script, phase)?;
        }
        assert!(log.failed);
        assert!(
            log.text.contains("FAIL  Post Response variable broken"),
            "{}",
            log.text
        );
        assert!(!log.text.contains("ignored"));
        assert_eq!(state.vars["after"], "qa-ping");
        Ok(())
    }

    #[test]
    fn inherited_scripts_finish_before_assertions_and_tests() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let request = Request {
            post_script: "bru.setVar('order', 'request');".into(),
            tests: "test('timing', () => expect(res.getResponseTime()).to.be.at.least(900));"
                .into(),
            assertions: vec![
                Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: "res.status".into(),
                    value: "eq 200".into(),
                    enabled: true,
                },
                Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: "res.body.id".into(),
                    value: "eq 7".into(),
                    enabled: true,
                },
                Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: "res.status".into(),
                    value: "eq 500".into(),
                    enabled: false,
                },
            ],
            ..Default::default()
        };
        let scope = bruno_files::Scope {
            post_script: "bru.setVar('order', 'collection');".into(),
            tests: "test('order', () => expect(bru.getVar('order')).to.equal('collection'));"
                .into(),
            ..Default::default()
        };
        let scripts = response_scripts(request.clone(), vec![scope.clone()], Some(dir.path()))?;
        let mut state = State {
            status: 200,
            elapsed_ms: 1000,
            response: r#"{"id":7}"#.into(),
            ..Default::default()
        };
        let mut log = Log::default();
        for (script, phase) in &scripts {
            log.run(&mut state, script, phase)?;
        }
        assert!(!log.failed, "{}", log.text);
        assert_eq!(log.text.matches("PASS  ").count(), 4);
        state.status = 400;
        log.run(&mut state, &scripts[2].0, "Assertions")?;
        assert!(log.failed);
        fs::write(
            dir.path().join("bruno.json"),
            r#"{"scripts":{"flow":"sequential"}}"#,
        )?;
        let scripts = response_scripts(request, vec![scope], Some(dir.path()))?;
        assert_eq!(scripts[0].1, "Inherited post-response");
        assert_eq!(scripts[3].1, "Inherited tests");
        Ok(())
    }

    #[test]
    fn create_and_edit_form_in_both_formats() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for format in ["bru", "yml"] {
            let path = dir.path().join(format!("form.{format}"));
            let field = Field {
                data_type: String::new(),
                description: String::new(),
                name: "tag".into(),
                value: "one".into(),
                enabled: true,
            };
            let request = Request {
                name: "Form".into(),
                url: "{{base}}/form".into(),
                method: "POST".into(),
                body_type: "formUrlEncoded".into(),
                form: vec![field.clone(), field],
                ..Default::default()
            };
            let mut file = create(&path, &request)?;
            file.request.form[1].value = "two".into();
            file.save()?;
            assert_eq!(Document::open(&path)?.request, file.request);
            assert!(create(&path, &request).is_err());
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_refused_send_reads_as_econnrefused() -> Result<()> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}/", listener.local_addr()?);
        drop(listener);
        let engine = Engine::new()?;
        let req = Request {
            url,
            ..Default::default()
        };
        let Err(error) = engine.send(req, None, None, Selection::default()).await else {
            bail!("the send should fail");
        };
        let text = format!("{error:#}");
        assert_eq!(
            crate::response::timeline::failure_code(&text),
            Some("ECONNREFUSED"),
            "{text}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_traced_send_feeds_the_timeline_alerts_and_unresolved_hint() -> Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}/items", listener.local_addr()?);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut lines = BufReader::new(&mut socket).lines();
            let mut head = Vec::new();
            while let Some(line) = lines.next_line().await? {
                if line.is_empty() {
                    break;
                }
                head.push(line);
            }
            socket
                .write_all(
                    b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                )
                .await?;
            Ok::<_, anyhow::Error>(head)
        });
        let recorder = crate::response::timeline::Recorder::default();
        let mut engine = Engine::new()?;
        engine.trace = Some(recorder.clone());
        let req = Request {
            url: url.clone(),
            headers: vec![Field {
                name: "X-Token".into(),
                value: "{{token}}".into(),
                enabled: true,
                ..Default::default()
            }],
            post_script: "throw new Error('after');".into(),
            ..Default::default()
        };
        let reply = engine.send(req, None, None, Selection::default()).await?;
        let head = server.await??;
        assert!(
            head.iter().any(|line| line == "x-token: {{token}}"),
            "{head:?}"
        );
        let outcome = recorder.finish(Ok(&reply), None);
        assert_eq!(outcome.unresolved, ["token"]);
        assert_eq!(outcome.exchanges.len(), 1);
        let entry = &outcome.exchanges[0];
        assert_eq!(
            (entry.method.as_str(), entry.url.as_str()),
            ("GET", url.as_str())
        );
        assert_eq!(entry.response.as_ref().map(|r| r.status), Some(201));
        assert!(entry
            .network
            .iter()
            .any(|line| line.message == format!("GET {url}")));
        assert_eq!(outcome.errors.len(), 1);
        assert_eq!(outcome.errors[0].title, "Post-Response Script Error");
        assert!(
            outcome.errors[0].message.contains("after"),
            "{:?}",
            outcome.errors
        );

        // A pre-request script that throws stops the send before anything
        // is sent: no entry, and the error card names the script.
        let recorder = crate::response::timeline::Recorder::default();
        engine.trace = Some(recorder.clone());
        let req = Request {
            url,
            pre_script: "throw new Error('before');".into(),
            ..Default::default()
        };
        let Err(error) = engine.send(req, None, None, Selection::default()).await else {
            bail!("the pre-request script should stop the send");
        };
        let message = pre_request_error(&error).context("a pre-request error")?;
        assert!(message.contains("before"), "{message}");
        let outcome = recorder.finish(Err(&format!("{error:#}")), Some(&message));
        assert!(outcome.exchanges.is_empty());
        assert_eq!(outcome.errors[0].title, "Pre-Request Script Error");
        assert!(pre_request_error(&anyhow::anyhow!("connection refused")).is_none());
        Ok(())
    }

    #[tokio::test]
    async fn event_stream_is_live_before_close_and_scripts_get_the_original_body() -> Result<()> {
        use std::time::Duration;
        use tokio::sync::oneshot;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}/events", listener.local_addr()?);
        let (release, wait) = oneshot::channel();
        let (seen, mut events) = tokio::sync::mpsc::unbounded_channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut lines = BufReader::new(&mut socket).lines();
            while lines
                .next_line()
                .await?
                .is_some_and(|line| !line.is_empty())
            {}
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nConnection: close\r\n\r\ndata: Hello\n\n").await?;
            wait.await?;
            socket.write_all(b"data: from\n\ndata: SSE\n\n").await?;
            Ok::<_, anyhow::Error>(())
        });
        let mut engine = Engine::new()?;
        engine.on_sse = Some(Arc::new(move |status, bytes| {
            let _ = seen.send((status, bytes.to_vec()));
        }));
        let req = Request {
            url,
            post_script: "bru.setVar('sseBody', res.getBody());".into(),
            tests: r#"test("raw body", () => {
                expect(res.headers["content-type"]).to.include("text/event-stream");
                expect(bru.getVar("sseBody")).to.equal("data: Hello\n\ndata: from\n\ndata: SSE\n\n");
            });"#.into(),
            ..Default::default()
        };
        let client =
            tokio::spawn(async move { engine.send(req, None, None, Selection::default()).await });
        let mut partial = Vec::new();
        while !partial.ends_with(b"\n\n") {
            let (status, bytes) = tokio::time::timeout(Duration::from_secs(3), events.recv())
                .await?
                .context("stream closed prematurely")?;
            assert_eq!(status, 200);
            partial.extend_from_slice(&bytes);
        }
        assert_eq!(partial, b"data: Hello\n\n");
        assert!(!client.is_finished());
        release.send(()).unwrap();
        server.await??;
        let response = client.await??;
        assert!(!response.failed, "{:?}", response.errors);
        assert!(passed(&response, "raw body"), "{:?}", response.results);
        Ok(())
    }

    #[tokio::test]
    async fn encoded_path_and_inherited_query_key_follow_environment_and_scripts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("api");
        fs::create_dir(&root)?;
        fs::write(
            dir.path().join("workspace.yml"),
            "info: {name: Demo, type: workspace}\ncollections: [{path: api}]",
        )?;
        fs::write(dir.path().join(".env"), "ITEM=group/1\nAPI_KEY=workspace")?;
        fs::write(root.join(".env"), "API_KEY=default")?;
        fs::write(root.join(".env.qa"), "API_KEY=A+B/C=")?;
        fs::write(
            root.join("opencollection.yml"),
            r#"opencollection: "1.0.0"
info:
  name: Demo
"#,
        )?;
        let field = |name: &str, value: &str| Field {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        };
        let mut auth = bruno_files::CollectionAuth::open(&root)?;
        auth.request_mut().auth_type = "apikey".into();
        auth.request_mut().auth = vec![
            field("key", "api_key"),
            field("value", "{{process.env.API_KEY}}"),
            field("placement", "query"),
        ];
        auth.save()?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let host = listener.local_addr()?;
        let mut env = bruno_files::EnvironmentDocument::create(&root, "qa.yml", vec![])?;
        env.push(field("host", &host.to_string()));
        env.save()?;
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut lines = BufReader::new(&mut socket).lines();
            let first = lines.next_line().await?.unwrap();
            while lines
                .next_line()
                .await?
                .is_some_and(|line| !line.is_empty())
            {}
            socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await?;
            Ok::<_, anyhow::Error>(first)
        });
        let mut request = Request {
            url: "{{host}}/items/:id?q=hello world".into(),
            auth_type: "inherit".into(),
            path_params: vec![Field {
                name: "id".into(),
                value: "{{id}}".into(),
                ..Default::default()
            }],
            pre_script: r#"bru.setVar("id",bru.getProcessEnv("ITEM"));"#.into(),
            ..Default::default()
        };
        request.settings.encode_url = true;
        let selection = Selection {
            environment: Some("qa.yml".into()),
            dotenv: Some(".env.qa".into()),
            // The active workspace, whose .env a run reads (B14b).
            workspace: Some(dir.path().to_owned()),
            ..Default::default()
        };
        let reply = Engine::new()?
            .send(request, Some(root), None, selection)
            .await?;
        assert_eq!(reply.status, 204);
        assert_eq!(
            server.await??,
            "GET /items/group%2F1?q=hello+world&api_key=A%2BB%2FC%3D HTTP/1.1"
        );
        Ok(())
    }

    #[tokio::test]
    async fn collection_to_wire_and_back() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        fs::create_dir(root.join("environments"))?;
        fs::write(
            root.join("environments/Local.bru"),
            format!("vars {{\n  base: http://{}\n}}\n", listener.local_addr()?),
        )?;
        fs::write(root.join(".env"), "USER=default\nOTHER=hidden\n")?;
        fs::write(root.join(".env.alice"), "USER=alice\n")?;
        fs::write(
            root.join("collection.bru"),
            "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{process.env.USER}}\n}\n",
        )?;
        let mut settings = bruno_files::CollectionSettings::open(root)?;
        let scope = settings.scope_mut();
        let field = |name: &str, value: &str| Field {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        };
        scope.headers.push(field("X-Project", "{{project}}"));
        scope.vars.push(field("project", "demo"));
        scope.pre_script = "req.setHeader('X-Inherited', 'yes');".into();
        scope
            .post_vars
            .push(field("fromCollection", "res.body.name"));
        scope.post_vars.push(field("override", "'wrong'"));
        scope.post_script = "bru.setVar('after', bru.getVar('fromCollection'));".into();
        scope.tests =
            "test('inherited', () => expect(bru.getVar('override')).to.equal('pong'));".into();
        settings.save()?;
        let file = root.join("ping.bru");
        let request = Request {
            name: "ping".into(),
            post_vars: vec![field("override", "res('name')")],
            url: "{{base}}/ping?a=1".into(),
            auth_type: "inherit".into(),
            pre_script:
                r#"bru.setVar("phase","prepared"); req.setHeader("X-Phase",bru.getVar("phase"));"#
                    .into(),
            post_script: r#"bru.setVar("value",res.getBody().name);"#.into(),
            tests: r#"test("response", () => {
  expect(res.status).to.equal(200);
  expect(bru.getVar("value")).to.equal("pong");
  expect(bru.getVar("process.env.OTHER")).to.be.undefined;
});"#
                .into(),
            ..Default::default()
        };
        let mut doc = create(&file, &request)?;
        crate::query::on_open(&mut doc.request);
        doc.request.params[0].value = "42".into();
        crate::query::from_table(&mut doc.request);
        doc.save()?;
        let doc = Document::open(&file)?;
        async fn receive(listener: &TcpListener) -> Result<String> {
            let (mut socket, _) = listener.accept().await?;
            let mut lines = BufReader::new(&mut socket).lines();
            let mut received = String::new();
            while let Some(line) = lines.next_line().await? {
                if line.is_empty() {
                    break;
                }
                writeln!(received, "{line}")?;
            }
            let body = r#"{"name":"pong"}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()
            );
            socket.write_all(reply.as_bytes()).await?;
            Ok::<_, anyhow::Error>(received)
        }
        let server = tokio::spawn(async move {
            Ok::<_, anyhow::Error>((receive(&listener).await?, receive(&listener).await?))
        });
        let selection = Selection {
            environment: Some("Local.bru".into()),
            dotenv: Some(".env.alice".into()),
            ..Default::default()
        };
        let engine = Engine::new()?;
        let reply = engine
            .send(
                doc.request.clone(),
                Some(root.into()),
                Some(file.clone()),
                selection.clone(),
            )
            .await?;
        fs::remove_file(root.join(".env.alice"))?;
        let mut second = doc.request;
        second.headers.push(field("X-Previous", "{{after}}"));
        let missing = engine
            .send(second, Some(root.into()), Some(file), selection)
            .await?;
        let (received, after_removal) = server.await??;
        assert!(!missing.failed, "{:?}", missing.errors);
        assert!(
            after_removal.contains("Bearer {{process.env.USER}}"),
            "{after_removal}"
        );
        assert!(
            received.starts_with("GET /ping?a=42 HTTP/1.1\n"),
            "{received}"
        );
        assert!(
            received
                .to_lowercase()
                .contains("authorization: bearer alice"),
            "{received}"
        );
        assert!(received.to_lowercase().contains("x-phase: prepared"));
        assert!(
            received.to_lowercase().contains("x-project: demo"),
            "{received}"
        );
        assert!(received.to_lowercase().contains("x-inherited: yes"));
        assert!(after_removal.to_lowercase().contains("x-previous: pong"));
        assert!(passed(&reply, "inherited"), "{:?}", reply.results);
        assert!(!reply.failed, "{:?}", reply.errors);
        assert!(passed(&reply, "response"), "{:?}", reply.results);
        let mut next = State::default();
        engine
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .apply(&mut next);
        assert_eq!(next.vars["value"], "pong");
        assert!(!next.vars.contains_key("process.env.USER"));
        Ok(())
    }

    #[test]
    fn console_lines_before_a_throw_reach_devtools() {
        let marker = format!(
            "before-throw-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let mut state = State::default();
        let mut log = Log::default();
        let script = format!("console.warn('{marker}'); throw new Error('boom');");
        let error = log.run(&mut state, &script, "Pre-request").unwrap_err();
        assert_eq!(script_message(&error), "boom");
        let store = crate::devtools::store();
        let line = store.logs.iter().find(|e| e.text == marker).unwrap();
        assert_eq!(line.level, crate::devtools::Level::Warn);
    }
}

#[cfg(test)]
#[path = "engine/b5_qa_tests.rs"]
mod b5_qa_tests;

#[cfg(test)]
#[path = "engine/b6b_qa_tests.rs"]
mod b6b_qa_tests;

#[cfg(test)]
#[path = "engine/b21_qa_tests.rs"]
mod b21_qa_tests;

#[cfg(test)]
#[path = "engine/b8_tests.rs"]
mod b8_tests;

#[cfg(test)]
#[path = "engine/b8_qa_tests.rs"]
mod b8_qa_tests;

#[cfg(test)]
#[path = "engine/b9_qa_tests.rs"]
mod b9_qa_tests;

#[cfg(test)]
#[path = "engine/b21b_tests.rs"]
mod b21b_tests;

#[cfg(test)]
#[path = "engine/b21p2_qa_tests.rs"]
mod b21p2_qa_tests;
