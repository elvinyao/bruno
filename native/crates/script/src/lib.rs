//! Run one Bruno pre-request, post-response or test script per call.
//!
//! Each call has a fresh QuickJS heap. Local modules require an explicit root.
//! No filesystem, process or network APIs are exposed to scripts.
//! Provide only data the script may read. Scripts can change the outgoing
//! request and write to logs. The in-process limits are cooperative, not an
//! OS isolation boundary. Call from a worker thread in a desktop application.
//!
//! ```
//! use bruno_script::{run, State};
//! let mut state = State { status: 200, response: r#"{"id":7}"#.into(), ..State::default() };
//! let report = run(&mut state, r#"
//!     bru.setVar("id", res("id"));
//!     test("success", () => expect(res.status).to.equal(200));
//! "#)?;
//! assert_eq!(report.passed(), 1);
//! assert_eq!(state.vars["id"], "7");
//! # Ok::<(), bruno_script::Error>(())
//! ```

mod builtins;
mod modules;

use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Runtime};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(1);
/// How long reading back a failed script's console may take.
const CONSOLE_GRACE: Duration = Duration::from_millis(250);
const HEAP_BYTES: usize = 64 * 1024 * 1024;
const STACK_BYTES: usize = 512 * 1024;
const SCRIPT_BYTES: usize = 256 * 1024;
const STATE_BYTES: usize = 8 * 1024 * 1024;

/// The file name QuickJS gives the user's script in stack frames.
const SCRIPT_FILE: &str = "eval_script:";
/// The engine's own scripts as stack frames name them (`at f (runtime.js:…)`),
/// so their frames are not taken for the user's.
const INTERNAL_FILES: &[&str] = &[
    "(runtime.js:",
    "(expect.js:",
    "(builtin-modules.js:",
    "(crypto.js:",
    "(url.js:",
    "(lodash.js:",
    "(modules.js:",
];

/// Evaluate one of the engine's own scripts under its file name.
pub(crate) fn eval_named<'js, V: rquickjs::FromJs<'js>>(
    ctx: &Ctx<'js>,
    source: &str,
    name: &str,
) -> rquickjs::Result<V> {
    let mut options = rquickjs::context::EvalOptions::default();
    options.filename = Some(name.into());
    ctx.eval_with_options(source, options)
}

/// Data explicitly shared with one script. Supply the response after HTTP I/O.
/// Strings stay strings across runs. Other variable values become JSON text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct State {
    pub method: String,
    pub url: String,
    pub body: String,
    pub headers: Vec<(String, String)>,
    pub vars: BTreeMap<String, String>,
    pub env: BTreeMap<String, String>,
    pub scopes: Scopes,
    pub status: u16,
    pub elapsed_ms: u64,
    pub response: String,
    pub response_headers: Vec<(String, String)>,
    /// Header names this request's scripts removed (`req.deleteHeader`,
    /// `req.headerList.remove`, …), kept across its scripts, as Bruno's
    /// `req.__headersToDelete`: a default header of that name is not sent.
    pub deleted_headers: Vec<String>,
}

/// Optional metadata and separate variable scopes supplied by the caller.
/// Request and folder are read-only. The runtime does not infer scopes from
/// flattened variables or access the process environment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Scopes {
    pub global_env: BTreeMap<String, String>,
    pub collection: BTreeMap<String, String>,
    pub folder: BTreeMap<String, String>,
    pub request: BTreeMap<String, String>,
    /// `(scope, name)` of collection, folder and request variables whose
    /// value is the JSON text of a typed (`@number`, `@boolean`, `@object`)
    /// variable. Scripts read these as numbers, booleans and objects.
    pub typed: std::collections::BTreeSet<(String, String)>,
    pub env_name: Option<String>,
    pub global_env_name: Option<String>,
    pub collection_name: Option<String>,
}

/// Results in test registration order, including failed assertions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Report {
    pub logs: Vec<String>,
    /// Each line of `logs`: its console method (`log`, `info`, `warn`,
    /// `error`, `debug`) and when it was written, in milliseconds since
    /// the Unix epoch.
    #[serde(default)]
    pub levels: Vec<(String, u64)>,
    pub tests: Vec<TestResult>,
    /// Explicit writes only, so callers can share runtime values across
    /// requests without retaining variables read from a particular file.
    pub changed_vars: Vec<String>,
    pub changed_env: Vec<String>,
    pub changed_global_env: Vec<String>,
    pub changed_collection: Vec<String>,
    /// Names the script read (`bru.getVar`, `bru.getEnvVar`,
    /// `bru.getProcessEnv`, …) or interpolated but that no scope holds, in
    /// order of first use, as Bruno's unresolved-variables notice lists them.
    #[serde(default)]
    pub unresolved: Vec<String>,
    /// The script called `bru.runner.skipRequest()`: a collection run does
    /// not send this request.
    #[serde(default)]
    pub skip_request: bool,
    /// The script called `bru.runner.stopExecution()`: a collection run
    /// ends once this request is done.
    #[serde(default)]
    pub stop_execution: bool,
}

impl Report {
    pub fn passed(&self) -> usize {
        self.tests.iter().filter(|test| test.passed).count()
    }

    pub fn failed(&self) -> usize {
        self.tests.len() - self.passed()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    pub error: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Timeout,
    Limit(&'static str),
    Script(String),
    /// The script threw an `Error`: its `message`, and the engine's whole
    /// report with the name and stack.
    Thrown {
        message: String,
        report: String,
        /// The error's `name` (`TypeError`, …), as Bruno's error type.
        name: String,
    },
    Engine(String),
}

impl Error {
    /// What the script threw, as JavaScript's `error.message` reads it;
    /// other failures give their whole text.
    pub fn message(&self) -> String {
        match self {
            Self::Thrown { message, .. } => message.clone(),
            other => other.to_string(),
        }
    }
}

impl Error {
    /// Where a thrown error happened in the script: its 1-based line and
    /// column, from the first stack frame in the user's script (as Bruno's
    /// parseStackTrace takes the first frame in the script's file), so an
    /// error a `bru` helper throws points at the user's call.
    pub fn location(&self) -> Option<(u32, u32)> {
        self.frames()?.iter().find_map(|frame| {
            let at = frame.find(SCRIPT_FILE)? + SCRIPT_FILE.len();
            let mut parts = frame[at..].split(|c: char| !c.is_ascii_digit());
            let line = parts.next()?.parse().ok()?;
            let column = parts.next().and_then(|c| c.parse().ok()).unwrap_or(0);
            Some((line, column))
        })
    }

    /// The thrown error's stack frames (`at f (eval_script:4:3)`), one per
    /// line, without the engine's own (runtime.js and other built-in
    /// files), or None when there are none.
    pub fn frames(&self) -> Option<Vec<String>> {
        let Self::Thrown { report, .. } = self else {
            return None;
        };
        let frames: Vec<String> = report
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("at "))
            .filter(|line| !INTERNAL_FILES.iter().any(|file| line.contains(file)))
            .map(str::to_owned)
            .collect();
        (!frames.is_empty()).then_some(frames)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => f.write_str("script timed out"),
            Self::Limit(reason) => f.write_str(reason),
            Self::Script(message) | Self::Engine(message) => f.write_str(message),
            Self::Thrown { report, .. } => f.write_str(report),
        }
    }
}

impl std::error::Error for Error {}

/// A failed run: what went wrong, and the console lines the script wrote
/// before it did (each with its level and time, as in [`Report`]).
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    /// Boxed: a failed run is rare, and the report stays small.
    pub error: Box<Error>,
    pub logs: Vec<String>,
    pub levels: Vec<(String, u64)>,
    /// What the script asked of the collection runner before it failed.
    pub skip_request: bool,
    pub stop_execution: bool,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self {
            error: Box::new(error),
            logs: Vec::new(),
            levels: Vec::new(),
            skip_request: false,
            stop_execution: false,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for Failure {}

/// The console lines a failed script left, read back from the engine.
#[derive(Default, Deserialize)]
struct Console {
    logs: Vec<String>,
    levels: Vec<(String, u64)>,
    #[serde(default)]
    skip_request: bool,
    #[serde(default)]
    stop_execution: bool,
}

impl From<rquickjs::Error> for Error {
    fn from(error: rquickjs::Error) -> Self {
        Self::Engine(error.to_string())
    }
}

// Only these fields may be written back. Deserialize the entire result before
// mutating any caller data, even when the script fails during serialization.
#[derive(Deserialize)]
struct Output {
    method: String,
    url: String,
    body: String,
    headers: Vec<(String, String)>,
    #[serde(default)]
    deleted_headers: Vec<String>,
    vars: BTreeMap<String, String>,
    env: BTreeMap<String, String>,
    global_env: BTreeMap<String, String>,
    collection: BTreeMap<String, String>,
    response: String,
    report: Report,
}

#[derive(Default)]
struct Input(Vec<u8>);

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > STATE_BYTES - self.0.len() {
            return Err(io::Error::other("state too large"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Executes a script synchronously, draining local promise jobs (including
/// async tests). Use the same state across phases. On Err nothing is committed.
/// A failed test is a report entry and does not prevent other tests or writes.
///
/// Limits per call: 256 KiB source, 8 MiB serialized input, 64 MiB QuickJS heap,
/// 16 MiB serialized output, 512 KiB JS stack, one second of wall time checked
/// at engine interrupts and job boundaries. Heap and stack exhaustion surface
/// as JavaScript errors. Up to 1,000 log lines and 1,000 tests are recorded.
pub fn run(state: &mut State, script: &str) -> Result<Report, Error> {
    run_with_modules(state, script, None)
}

/// Opt into CommonJS imports from a user-selected collection for this run.
pub fn run_with_modules(
    state: &mut State,
    script: &str,
    root: Option<&std::path::Path>,
) -> Result<Report, Error> {
    run_logged(state, script, root).map_err(|failure| *failure.error)
}

/// As [`run_with_modules`], keeping on failure the console lines written
/// before it, so they can still be shown as Bruno's live console shows them.
pub fn run_logged(
    state: &mut State,
    script: &str,
    root: Option<&std::path::Path>,
) -> Result<Report, Failure> {
    if script.len() > SCRIPT_BYTES {
        return Err(Error::Limit("script exceeds 256 KiB").into());
    }
    if script.trim().is_empty() {
        return Ok(Report::default());
    }
    let mut input = Input::default();
    serde_json::to_writer(&mut input, state).map_err(|_| Error::Limit("state exceeds 8 MiB"))?;

    let runtime = Runtime::new().map_err(Error::from)?;
    runtime.set_memory_limit(HEAP_BYTES);
    runtime.set_max_stack_size(STACK_BYTES);
    let deadline = Instant::now() + TIMEOUT;
    // Reading back the console of a script that ran out of time gets a
    // short time of its own, still bounded if the script hooked `toJSON`.
    let draining = Arc::new(AtomicBool::new(false));
    let drained = draining.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let end = if drained.load(Ordering::Relaxed) {
            deadline + CONSOLE_GRACE
        } else {
            deadline
        };
        Instant::now() >= end
    })));

    // A rejected promise may gain a handler later in the same turn.
    let unhandled = Arc::new(AtomicIsize::new(0));
    let count = unhandled.clone();
    runtime.set_host_promise_rejection_tracker(Some(Box::new(move |_, _, _, handled| {
        count.fetch_add(if handled { -1 } else { 1 }, Ordering::Relaxed);
    })));

    let context = Context::full(&runtime).map_err(Error::from)?;
    let mut console = Console::default();
    let result = context.with(|ctx| {
        let mut read_console = None;
        let result = execute(&ctx, input.0, script, deadline, root, &mut read_console)
            .catch(&ctx)
            .map_err(|err| match err {
                CaughtError::Error(rquickjs::Error::WouldBlock) => {
                    Error::Script("script promise did not settle".into())
                }
                CaughtError::Value(value) => {
                    let message = value
                        .as_string()
                        .and_then(|s| s.to_string().ok())
                        .or_else(|| value.as_object()?.get::<_, String>("message").ok())
                        .unwrap_or_else(|| format!("script threw a {} value", value.type_of()));
                    Error::Script(message)
                }
                CaughtError::Exception(exception) => Error::Thrown {
                    message: exception.message().unwrap_or_default(),
                    report: exception.to_string(),
                    name: exception
                        .get::<_, String>("name")
                        .ok()
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "Error".into()),
                },
                _ => Error::Script(err.to_string()),
            });
        let timed_out = Instant::now() >= deadline;
        let failed = result.is_err() || timed_out || unhandled.load(Ordering::Relaxed) > 0;
        if let (true, Some(read)) = (failed, read_console) {
            draining.store(true, Ordering::Relaxed);
            console = read
                .call::<_, String>(())
                .ok()
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default();
        }
        (result, timed_out)
    });
    let (result, timed_out) = result;
    let fail = move |error: Error| Failure {
        error: Box::new(error),
        logs: console.logs,
        levels: console.levels,
        skip_request: console.skip_request,
        stop_execution: console.stop_execution,
    };
    if timed_out {
        return Err(fail(Error::Timeout));
    }
    let json = match result {
        Ok(json) => json,
        Err(error) => return Err(fail(error)),
    };
    if unhandled.load(Ordering::Relaxed) > 0 {
        return Err(fail(Error::Script("unhandled promise rejection".into())));
    }
    if json.len() > STATE_BYTES * 2 {
        return Err(Error::Limit("script output exceeds 16 MiB").into());
    }
    let output: Output = serde_json::from_str(&json)
        .map_err(|e| Error::Engine(format!("invalid script output: {e}")))?;
    state.method = output.method;
    state.url = output.url;
    state.body = output.body;
    state.headers = output.headers;
    state.deleted_headers = output.deleted_headers;
    state.vars = output.vars;
    state.env = output.env;
    state.scopes.global_env = output.global_env;
    state.scopes.collection = output.collection;
    state.response = output.response;
    Ok(output.report)
}

fn execute<'js>(
    ctx: &Ctx<'js>,
    input: Vec<u8>,
    script: &str,
    deadline: Instant,
    root: Option<&std::path::Path>,
    read_console: &mut Option<Function<'js>>,
) -> rquickjs::Result<String> {
    builtins::install(ctx)?;
    let install: Function = eval_named(ctx, include_str!("runtime.js"), "runtime.js")?;
    let expect: Function = eval_named(ctx, include_str!("expect.js"), "expect.js")?;
    // State is data, never interpolated into executable source. Only the host
    // retains the closures which serialize the updated state and test report,
    // or the console lines alone when the script fails.
    let closures: rquickjs::Array = install.call((ctx.json_parse(input)?, expect))?;
    let finish: Function = closures.get(0)?;
    *read_console = Some(closures.get(1)?);
    modules::install(ctx, root)?;
    let main = ctx.eval_promise(script)?;
    // A script may leave async tests outstanding after its own promise resolves.
    while ctx.execute_pending_job() {
        if Instant::now() >= deadline {
            return Err(rquickjs::Error::WouldBlock);
        }
    }
    main.result::<()>().ok_or(rquickjs::Error::WouldBlock)??;
    finish.call(())
}
