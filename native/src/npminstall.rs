//! B15c: Bruno's Install packages step after a Postman import
//! (PostmanPackageReport and `utils/install-packages.js`). The dialog
//! shows the command; `npm install` runs only when the user presses
//! Install, in the collection's folder, as `node <npm-cli.js> install
//! --save …` like Bruno (never through a shell).
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Bruno's DEFAULT_TIMEOUT_MS.
pub const TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Bruno's DEFAULT_MAX_OUTPUT_BYTES: only the end of the output is kept.
pub const MAX_OUTPUT: usize = 1024 * 1024;
pub const NPM_NOT_FOUND: &str = "npm was not found on your PATH. Install Node.js/npm, then try again or run the command manually.";
const NODE_SHIM_ENV_KEYS: [&str; 2] = ["NVM_BIN", "FNM_MULTISHELL_PATH"];

/// `isValidNpmPackageName`: names from collection scripts must pass it
/// before they reach a command.
pub fn valid_name(name: &str) -> bool {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        // JS's `\w` and `/i` are ASCII-only, so the classes are spelled
        // out and the pattern runs without Unicode.
        regex::Regex::new(r"(?-u)^(?:@[a-zA-Z0-9][a-zA-Z0-9_.-]*/)?[a-zA-Z0-9][a-zA-Z0-9_.-]*$")
            .expect("a valid pattern")
    })
    .is_match(name)
}

/// A Postman import's package report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub needs_install: Vec<String>,
    pub unsupported: Vec<String>,
    pub dev_mode: Vec<String>,
}

impl Report {
    pub fn from_value(value: &Value) -> Self {
        let list = |key: &str| -> Vec<String> {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            // Only names that are safe in a command are kept.
            needs_install: list("needsInstall")
                .into_iter()
                .filter(|n| valid_name(n))
                .collect(),
            unsupported: list("unsupported"),
            dev_mode: list("devMode"),
        }
    }

    /// Libraries that need Developer Mode alone (the native app has no
    /// Developer Mode switch, so this is shown whenever it applies).
    pub fn needs_dev_mode_only(&self) -> bool {
        self.needs_install.is_empty() && !self.dev_mode.is_empty()
    }

    /// Whether the dialog has anything to show (`hasActionable`).
    pub fn actionable(&self) -> bool {
        !self.needs_install.is_empty() || !self.unsupported.is_empty() || self.needs_dev_mode_only()
    }

    /// The manual command.
    pub fn command(&self) -> String {
        if self.needs_install.is_empty() {
            String::new()
        } else {
            format!("npm install --save {}", self.needs_install.join(" "))
        }
    }
}

/// `package` / `packages`.
pub fn packages(count: usize) -> String {
    if count == 1 {
        format!("{count} package")
    } else {
        format!("{count} packages")
    }
}

/// `renderPackageExamples` as plain text: "`a` and `b`", "`a`, `b` and 3 more".
pub fn examples(names: &[String]) -> String {
    let shown = &names[..names.len().min(3)];
    let rest = names.len() - shown.len();
    let mut out = String::new();
    for (i, name) in shown.iter().enumerate() {
        if i > 0 {
            out.push_str(if i == shown.len() - 1 && rest == 0 {
                " and "
            } else {
                ", "
            });
        }
        out.push('`');
        out.push_str(name);
        out.push('`');
        if i == shown.len() - 1 && rest > 0 {
            out.push_str(&format!(" and {rest} more"));
        }
    }
    out
}

/// How npm is started: Node and npm's own CLI script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub node: PathBuf,
    pub cli: PathBuf,
}

/// `resolveNodeExecutable`: Node in a version manager's folder, else on
/// PATH (`path` and `shims` stand for the environment).
pub fn resolve_node(path: Option<&str>, shims: &[Option<String>]) -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    for dir in shims.iter().flatten() {
        let candidate = Path::new(dir).join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    // Relative PATH entries (and empty ones, which mean the current
    // folder) are skipped, so a folder's own `node` is never picked.
    std::env::split_paths(path.unwrap_or(""))
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|c| c.exists())
}

/// `resolveNpmCli`: npm-cli.js next to Node.
pub fn resolve_cli(node: &Path) -> Option<PathBuf> {
    let dir = node.parent()?;
    [
        dir.join("node_modules/npm/bin/npm-cli.js"),
        dir.join("../lib/node_modules/npm/bin/npm-cli.js"),
    ]
    .into_iter()
    .find(|c| c.exists())
}

/// How long the login shell may take to report its environment.
pub const SHELL_ENV_TIMEOUT: Duration = Duration::from_secs(10);

/// What the user's login shell sets (Bruno's `initializeShellEnv`, which
/// reads it with shell-env): PATH and the Node version managers' folders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellEnv {
    pub path: String,
    pub shims: [Option<String>; 2],
}

/// Ask `shell` (an absolute path to a program, normally `$SHELL`) for
/// its login environment: `shell -l -c 'printf …'`, a fixed script with
/// nothing from the user in it, killed after `timeout`. An app started
/// from the Finder (or a desktop launcher) otherwise lacks the PATH that
/// finds Node installed by Homebrew, nvm or fnm.
pub fn shell_env(shell: Option<&str>, timeout: Duration) -> Option<ShellEnv> {
    let shell = Path::new(shell.filter(|s| !s.is_empty())?);
    if !shell.is_absolute() || !shell.is_file() {
        return None;
    }
    let out = crate::mounts::command_output(
        shell,
        &[
            "-l",
            "-c",
            r#"printf '%s\0%s\0%s\0' "$PATH" "$NVM_BIN" "$FNM_MULTISHELL_PATH""#,
        ],
        timeout,
    )?;
    // Profiles may print their own lines first: the last three fields are
    // the answer.
    let fields: Vec<&str> = out.split('\0').collect();
    let [.., path, nvm, fnm, end] = fields.as_slice() else {
        return None;
    };
    if !end.is_empty() && !end.chars().all(char::is_whitespace) {
        return None;
    }
    let path = path.rsplit('\n').next().unwrap_or(path);
    let some = |v: &str| (!v.is_empty()).then(|| v.to_owned());
    Some(ShellEnv {
        path: path.to_owned(),
        shims: [some(nvm), some(fnm)],
    })
}

/// The login shell's environment, read once (Bruno's waitForShellEnv
/// caches it too); none on Windows, as in Bruno, and none in tests.
fn login_env() -> Option<&'static ShellEnv> {
    static ENV: std::sync::OnceLock<Option<ShellEnv>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        if cfg!(windows) || cfg!(test) {
            None
        } else {
            shell_env(std::env::var("SHELL").ok().as_deref(), SHELL_ENV_TIMEOUT)
        }
    })
    .as_ref()
}

/// PATH as Bruno has it after initializeShellEnv: the login shell's PATH
/// before this process's.
pub fn merged_path(shell: Option<&ShellEnv>, process: Option<&str>) -> Option<String> {
    match (
        shell.map(|s| s.path.as_str()).filter(|p| !p.is_empty()),
        process,
    ) {
        (Some(shell), Some(own)) if !own.is_empty() => Some(format!(
            "{shell}{}{own}",
            if cfg!(windows) { ';' } else { ':' }
        )),
        (Some(shell), _) => Some(shell.to_owned()),
        (None, own) => own.map(str::to_owned),
    }
}

fn effective_path() -> Option<String> {
    merged_path(login_env(), std::env::var("PATH").ok().as_deref())
}

/// `resolveNpmInvocation` from this process's environment (with the
/// login shell's, as above).
pub fn resolve() -> Option<Invocation> {
    let path = effective_path();
    let login = login_env();
    let shims: Vec<Option<String>> = NODE_SHIM_ENV_KEYS
        .iter()
        .enumerate()
        .map(|(i, k)| {
            std::env::var(k)
                .ok()
                .or_else(|| login.and_then(|l| l.shims[i].clone()))
        })
        .collect();
    let node = resolve_node(path.as_deref(), &shims)?;
    let cli = resolve_cli(&node)?;
    Some(Invocation { node, cli })
}

/// What an install did (`runNpmInstall`'s result).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub success: bool,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub installed: Vec<String>,
    /// NPM_NOT_FOUND, TIMEOUT, SPAWN_FAILED, SPAWN_ERROR or CANCELLED
    /// (the native app's Cancel button; Bruno has none).
    pub error_code: Option<&'static str>,
}

impl Outcome {
    /// `getInstallFailureMessage`.
    pub fn failure_message(&self) -> String {
        match self.error_code {
            Some("NPM_NOT_FOUND") => "npm was not found on your PATH. Install Node.js/npm, then retry or run the command manually.".into(),
            Some("TIMEOUT") => "npm install timed out. Try running the command manually in a terminal.".into(),
            Some("SPAWN_FAILED" | "SPAWN_ERROR") => "Could not start npm install. Try running the command manually.".into(),
            Some("CANCELLED") => "npm install was cancelled. Install again or run the command manually.".into(),
            _ => format!("npm install failed (exit code {}). Try the manual command above.", self.exit_code),
        }
    }

    /// The end of the log shown under a failure (the last 1200 characters).
    pub fn log_tail(&self) -> String {
        let log = if self.stderr.is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        let count = log.chars().count();
        log.chars().skip(count.saturating_sub(1200)).collect()
    }
}

fn keep_tail(mut text: Vec<u8>, cap: usize) -> String {
    if text.len() > cap {
        text.drain(..text.len() - cap);
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// `runNpmInstall`: `node <cli> install --save <packages>` in `dir`, with
/// Node's folder first on PATH. Never fails: problems come back in the
/// outcome. Every package must be a valid npm name. (The app uses
/// [`run_with`], which can be cancelled.)
#[cfg(test)]
pub fn run(
    invocation: Option<&Invocation>,
    dir: &Path,
    names: &[String],
    timeout: Duration,
    max_output: usize,
) -> Outcome {
    run_with(
        invocation,
        dir,
        names,
        timeout,
        max_output,
        &AtomicBool::new(false),
    )
}

/// Start npm in a process group of its own, so a timeout or Cancel ends
/// npm and everything it started (Bruno kills only npm itself).
fn own_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW (as windowsHide) | CREATE_NEW_PROCESS_GROUP.
        command.creation_flags(0x0800_0000 | 0x0000_0200);
    }
    #[cfg(not(any(unix, windows)))]
    let _ = command;
}

/// End npm and everything in its group. On Windows, without a job-object
/// API among the app's crates, the tree is ended with the system's
/// `taskkill /T /F` (no shell); a process that left the tree survives.
fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        if let Ok(pid) = libc::pid_t::try_from(child.id()) {
            // SAFETY: killpg only sends a signal; the group is npm's own,
            // made by process_group(0) at spawn, and npm has not been
            // reaped yet, so its id (the group's) cannot have been reused.
            unsafe {
                libc::killpg(pid, libc::SIGKILL);
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let _ = Command::new(system.join("System32").join("taskkill.exe"))
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Make a pipe's reads return at once when nothing is waiting, so its
/// reader thread can stop when asked.
#[cfg(unix)]
fn set_nonblocking(stream: &impl std::os::fd::AsRawFd) -> bool {
    let fd = stream.as_raw_fd();
    // SAFETY: fcntl on a pipe this process owns; only O_NONBLOCK is added
    // to its flags.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
    }
}

#[cfg(not(unix))]
fn set_nonblocking<T>(_: &T) -> bool {
    false
}

/// Read a stream to its end on a thread of its own, keeping the last
/// `max_output` bytes. When `stop` is set the thread returns what it has
/// (at once on Unix; on Windows a read in progress is not interrupted).
fn reader<R: Read + Send + 'static>(
    stream: Option<R>,
    polling: bool,
    max_output: usize,
    stop: Arc<AtomicBool>,
) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut kept: Vec<u8> = Vec::new();
        if let Some(mut stream) = stream {
            let mut chunk = [0u8; 8192];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        kept.extend_from_slice(&chunk[..n]);
                        if kept.len() > 2 * max_output {
                            kept.drain(..kept.len() - max_output);
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) if polling && e.kind() == std::io::ErrorKind::WouldBlock => {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
        }
        let _ = tx.send(keep_tail(kept, max_output));
    });
    rx
}

/// [`run`], ended early (with CANCELLED) when `cancel` is set.
pub fn run_with(
    invocation: Option<&Invocation>,
    dir: &Path,
    names: &[String],
    timeout: Duration,
    max_output: usize,
    cancel: &AtomicBool,
) -> Outcome {
    let mut installed: Vec<String> = Vec::new();
    for name in names {
        if !installed.contains(name) {
            installed.push(name.clone());
        }
    }
    let failed = |code: &'static str, stderr: String| Outcome {
        success: false,
        exit_code: -1,
        stdout: String::new(),
        stderr,
        installed: installed.clone(),
        error_code: Some(code),
    };
    if installed.is_empty() || !installed.iter().all(|n| valid_name(n)) {
        return failed("SPAWN_FAILED", "Invalid package name".into());
    }
    if !dir.is_dir() {
        return failed(
            "SPAWN_FAILED",
            format!("Collection path does not exist: {}", dir.display()),
        );
    }
    let Some(invocation) = invocation else {
        return failed("NPM_NOT_FOUND", NPM_NOT_FOUND.into());
    };
    if cancel.load(Ordering::Relaxed) {
        return failed("CANCELLED", String::new());
    }
    let node_dir = invocation
        .node
        .parent()
        .map(Path::to_owned)
        .unwrap_or_default();
    let mut paths = vec![node_dir];
    if let Some(existing) = effective_path() {
        paths.extend(std::env::split_paths(&existing));
    }
    let mut command = Command::new(&invocation.node);
    command
        .arg(&invocation.cli)
        .args(["install", "--save"])
        .args(&installed)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Ok(joined) = std::env::join_paths(paths) {
        command.env("PATH", joined);
    }
    own_group(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return failed("NPM_NOT_FOUND", NPM_NOT_FOUND.into())
        }
        Err(e) => return failed("SPAWN_ERROR", e.to_string()),
    };
    // Each stream is read on its own thread, told to stop once npm has
    // ended and its grace has passed, so none is left behind.
    let stop = Arc::new(AtomicBool::new(false));
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let polls = (
        stdout.as_ref().is_some_and(set_nonblocking),
        stderr.as_ref().is_some_and(set_nonblocking),
    );
    let out = reader(stdout, polls.0, max_output, stop.clone());
    let err = reader(stderr, polls.1, max_output, stop.clone());
    let start = Instant::now();
    let (status, why) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (Some(status), None),
            Ok(None) if cancel.load(Ordering::Relaxed) => {
                kill_tree(&mut child);
                break (None, Some("CANCELLED"));
            }
            Ok(None) if start.elapsed() >= timeout => {
                kill_tree(&mut child);
                break (None, Some("TIMEOUT"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                kill_tree(&mut child);
                break (None, Some("SPAWN_ERROR"));
            }
        }
    };
    let grace = if status.is_some() {
        Duration::from_secs(30)
    } else {
        Duration::from_millis(500)
    };
    let deadline = Instant::now() + grace;
    let take = |rx: &std::sync::mpsc::Receiver<String>| {
        let left = deadline.saturating_duration_since(Instant::now());
        rx.recv_timeout(left).ok().or_else(|| {
            stop.store(true, Ordering::Relaxed);
            rx.recv_timeout(Duration::from_millis(200)).ok()
        })
    };
    let stdout = take(&out).unwrap_or_default();
    let stderr = take(&err).unwrap_or_default();
    stop.store(true, Ordering::Relaxed);
    match (status, why) {
        (Some(status), _) => Outcome {
            success: status.success(),
            exit_code: status.code().unwrap_or(-1),
            stdout,
            stderr,
            installed,
            error_code: None,
        },
        (None, Some("TIMEOUT")) => Outcome {
            success: false,
            exit_code: -1,
            stdout,
            stderr: format!(
                "{stderr}\nnpm install timed out after {}s.",
                timeout.as_secs_f64().round() as u64
            ),
            installed,
            error_code: Some("TIMEOUT"),
        },
        (None, why) => Outcome {
            success: false,
            exit_code: -1,
            stdout,
            stderr,
            installed,
            error_code: Some(why.unwrap_or("SPAWN_ERROR")),
        },
    }
}
