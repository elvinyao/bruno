//! Bruno's "Clone Git Repository": list a remote's branches, clone it with
//! progress, and find the Bruno collections inside.
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use super::{clean_url, Repo, MISSING};

/// Bruno's REMOTE_BRANCH_LISTING_TIMEOUT_MS.
const LISTING_TIMEOUT: Duration = Duration::from_secs(10);
/// Bruno's MAX_FOLDERS for a repository scan.
const MAX_FOLDERS: usize = 50_000;

/// Repository URLs the clone form accepts: clean HTTPS, Git SSH and absolute
/// local paths. A URL that carries a user name with a password or token is
/// refused, so a secret never reaches Git's arguments or the screen.
pub fn valid_url(url: &str) -> bool {
    clean_url(url.trim())
}

/// The folder name Git gives a clone: the last path part without `.git`.
pub fn repo_name(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches(['/', '\\']);
    let last = url.rsplit(['/', '\\', ':']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_owned())
}

/// Bruno's `toSshRepositoryUrl`: the scp-style SSH address of an HTTP(S)
/// repository URL, such as `git@github.com:team/api.git`.
pub fn to_ssh_url(url: &str) -> Option<String> {
    // `new URL()`: the WHATWG parser, which percent-encodes the path,
    // resolves dot segments, reads a backslash as a slash and refuses an
    // invalid port.
    let parsed = url::Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let path = parsed.path().trim_matches('/');
    if path.is_empty() {
        return None;
    }
    let path = if path.ends_with(".git") {
        path.to_owned()
    } else {
        format!("{path}.git")
    };
    Some(format!("git@{host}:{path}"))
}

/// Bruno's `getMissingHttpsCredentialsReason`: the reason Git gave after
/// `could not read Username|Password for '…': `, such as `terminal prompts
/// disabled`.
pub fn missing_credentials_reason(error: &str) -> Option<String> {
    // /could not read (?:Username|Password) for '[^']*': ([^\n]+)/i, which
    // may span lines inside the quotes and keeps looking after a near miss.
    let lower = error.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = [
        "could not read username for '",
        "could not read password for '",
    ]
    .iter()
    .filter_map(|needle| Some(from + lower[from..].find(needle)? + needle.len()))
    .min()
    {
        from = at;
        let Some(close) = error[at..].find('\'').map(|close| at + close) else {
            continue;
        };
        let reason = error[close + 1..].strip_prefix(": ").unwrap_or_default();
        // A Windows line ending is not part of the reason shown.
        let reason = reason[..reason.find('\n').unwrap_or(reason.len())].trim_end_matches('\r');
        if !reason.is_empty() {
            return Some(reason.to_owned());
        }
    }
    None
}

/// Bruno's `listSshPrivateKeys`: the names in `~/.ssh` that have both a
/// key file and its `.pub`, with only `[A-Za-z0-9_.@-]` in the name,
/// sorted.
pub fn ssh_keys(ssh_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(ssh_dir) else {
        return Vec::new();
    };
    let files: std::collections::BTreeSet<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    files
        .iter()
        .filter_map(|name| name.strip_suffix(".pub"))
        .filter(|name| {
            files.contains(*name)
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '-'))
        })
        .map(str::to_owned)
        .collect()
}

/// The user's `~/.ssh`, or none where Bruno offers no SSH fallback
/// (Windows) or no home is known.
pub fn ssh_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join(".ssh"))
}

/// Bruno's `buildSshCommandForKey`: ssh with only that key, the path
/// quoted for the shell Git runs it through.
pub fn ssh_command_for_key(ssh_dir: &Path, key: &str) -> Result<String, String> {
    if !ssh_keys(ssh_dir).iter().any(|k| k == key) {
        return Err(format!(
            "SSH key \"{key}\" was not found in {}",
            ssh_dir.display()
        ));
    }
    let path = ssh_dir.join(key).to_string_lossy().replace('\\', "/");
    Ok(format!(
        "ssh -i '{}' -o IdentitiesOnly=yes",
        path.replace('\'', "'\\''")
    ))
}

/// Whether `command` is one [ssh_command_for_key] writes (Bruno's
/// `ssh -i '<key>' -o IdentitiesOnly=yes`), so network commands may add the
/// app's no-prompt options to it.
pub fn is_key_command(command: &str) -> bool {
    command
        .strip_prefix("ssh -i '")
        .and_then(|rest| rest.strip_suffix("' -o IdentitiesOnly=yes"))
        .is_some_and(|path| !path.is_empty() && !path.replace("'\\''", "").contains('\''))
}

/// What the clone dialog needs to offer an SSH clone after an HTTPS clone
/// failed for want of credentials (Bruno's `handleCloneFailure`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshOffer {
    pub reason: String,
    pub raw: String,
    pub keys: Vec<String>,
    pub url: String,
}

/// The SSH offer for a clone of `url` that failed with `error`, when the
/// error is a missing HTTPS credential and `~/.ssh` holds a key.
pub fn ssh_offer(url: &str, error: &str, ssh_dir: Option<&Path>) -> Option<SshOffer> {
    let ssh_url = to_ssh_url(url)?;
    let reason = missing_credentials_reason(error)?;
    let keys = ssh_keys(ssh_dir?);
    (!keys.is_empty()).then(|| SshOffer {
        reason,
        raw: error.to_owned(),
        keys,
        url: ssh_url,
    })
}

/// Bruno's `parseRemoteBranches`: branch names from `git ls-remote --symref`
/// output and the default branch HEAD points at.
pub fn parse_branches(output: &str) -> (Vec<String>, Option<String>) {
    let mut branches = Vec::new();
    let mut default = None;
    for line in output.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("ref:") {
            let rest = rest.trim_start();
            if let Some(name) = rest
                .strip_prefix("refs/heads/")
                .and_then(|r| r.strip_suffix("HEAD"))
                .map(str::trim_end)
                .filter(|n| !n.is_empty())
            {
                default = Some(name.to_owned());
            }
            continue;
        }
        if let Some((_, reference)) = line.split_once(char::is_whitespace) {
            if let Some(name) = reference.trim().strip_prefix("refs/heads/") {
                branches.push(name.to_owned());
            }
        }
    }
    (branches, default)
}

/// A fresh empty folder to run `ls-remote` in, so no surrounding
/// repository's configuration or hooks apply.
fn scratch() -> std::io::Result<(tempfile::TempDir, Repo)> {
    let dir = tempfile::Builder::new().prefix("bruno-git-").tempdir()?;
    let repo = Repo {
        root: dir.path().to_owned(),
        index: None,
    };
    Ok((dir, repo))
}

/// A network command with Bruno's ssh options unless the user set their own.
fn network_command(repo: &Repo, args: &[&str]) -> std::process::Command {
    let mut cmd = repo.command(args);
    repo.ssh(&mut cmd);
    cmd
}

/// The branches of the repository at `url`, and its default branch.
pub fn list_branches(url: &str) -> Result<(Vec<String>, Option<String>), &'static str> {
    let url = url.trim();
    if !valid_url(url) {
        return Err("Please enter a valid git repository URL");
    }
    let (dir, repo) = scratch().map_err(|_| "Branches could not be listed.")?;
    let mut cmd = network_command(
        &repo,
        &["ls-remote", "--symref", "--", url, "HEAD", "refs/heads/*"],
    );
    // Never look above the empty folder for a repository.
    if let Some(parent) = dir.path().parent() {
        cmd.env("GIT_CEILING_DIRECTORIES", parent);
    }
    let mut child = cmd.stdout(Stdio::piped()).spawn().map_err(|_| MISSING)?;
    let mut stdout = child.stdout.take().ok_or(MISSING)?;
    let reader = thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stdout.read_to_end(&mut text);
        text
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                let text = reader.join().unwrap_or_default();
                if !exit.success() {
                    return Err("Branches could not be listed.");
                }
                return Ok(parse_branches(&String::from_utf8_lossy(&text)));
            }
            Ok(None) if start.elapsed() < LISTING_TIMEOUT => {
                thread::sleep(Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Branches could not be listed.");
            }
        }
    }
}

/// The last progress line Git printed, such as "Receiving objects:  45% (9/20)".
pub type Progress = Arc<Mutex<String>>;

/// Set to stop a running clone; the clone kills Git and removes the
/// half-made folder.
pub type Cancel = Arc<AtomicBool>;

/// How long a clone may go without any word from Git or the server.
pub const STALL: Duration = Duration::from_secs(60);

pub const CANCELLED: &str = "Cloning was cancelled.";

/// Clone `url` into `target` (which must not exist yet), on `branch` or the
/// remote's default. Progress lines go to `progress`; an error is Git's own
/// "fatal:" text, which never holds a secret because [valid_url] refuses
/// credentials.
#[cfg(test)]
pub fn clone(url: &str, target: &Path, branch: &str, progress: &Progress) -> Result<(), String> {
    clone_with(url, target, branch, progress, &Cancel::default(), STALL)
}

/// [clone] that stops when `cancel` is set, or when Git prints nothing and
/// transfers under 1 KB/s for `stall`.
pub fn clone_with(
    url: &str,
    target: &Path,
    branch: &str,
    progress: &Progress,
    cancel: &Cancel,
    stall: Duration,
) -> Result<(), String> {
    clone_with_key(url, target, branch, None, progress, cancel, stall)
}

/// [clone_with], over SSH with one key of `~/.ssh` when `key` names one
/// (Bruno's SSH fallback). The key's command is kept in the clone's own
/// `core.sshCommand`, as Bruno does, so later fetches use it too.
pub fn clone_with_key(
    url: &str,
    target: &Path,
    branch: &str,
    key: Option<(&Path, &str)>,
    progress: &Progress,
    cancel: &Cancel,
    stall: Duration,
) -> Result<(), String> {
    let url = url.trim();
    if !valid_url(url) {
        return Err("Please enter a valid git repository URL".into());
    }
    if target.exists() {
        return Err(format!(
            "destination path '{}' already exists",
            target.display()
        ));
    }
    let parent = target
        .parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| "The location does not exist.".to_owned())?;
    let repo = Repo {
        root: parent.to_owned(),
        index: None,
    };
    let target_text = target.to_string_lossy();
    let low_speed_time = format!("http.lowSpeedTime={}", stall.as_secs().max(1));
    // A clone reads no credential helper from the folder it runs in
    // (only the user's config and the new repository's, which holds
    // nothing yet), and never lets a helper ask.
    let mut args = vec![
        "-c",
        "credential.interactive=false",
        "-c",
        "http.lowSpeedLimit=1000",
        "-c",
        &low_speed_time,
        "clone",
        "--progress",
        "--no-recurse-submodules",
    ];
    if !branch.is_empty() {
        if branch.starts_with('-') {
            return Err("Invalid branch name.".into());
        }
        args.extend(["--branch", branch]);
    }
    let key_command = key
        .map(|(dir, name)| ssh_command_for_key(dir, name))
        .transpose()?;
    let key_config = key_command
        .as_ref()
        .map(|command| format!("core.sshCommand={command}"));
    if let Some(config) = &key_config {
        args.extend(["--config", config]);
    }
    args.extend(["--", url, &target_text]);
    let mut cmd = network_command(&repo, &args);
    if let Some(command) = &key_command {
        // Bruno's command, without prompts and with known hosts checked
        // like every other network command here.
        cmd.env(
            "GIT_SSH_COMMAND",
            format!("{command} {}", super::SSH_HARDENING),
        );
    }
    // Its own process group, so a cancel stops Git's transport helpers too.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| MISSING.to_owned())?;
    let stderr = child.stderr.take().ok_or_else(|| MISSING.to_owned())?;
    let heard = Arc::new(Mutex::new(Instant::now()));
    let (done, finished) = mpsc::channel();
    {
        let (progress, heard) = (progress.clone(), heard.clone());
        thread::spawn(move || {
            let _ = done.send(read_progress(stderr, &progress, &heard));
        });
    }
    let stopped = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(_) => break Err("Git stopped unexpectedly.".to_owned()),
        }
        if cancel.load(Ordering::SeqCst) {
            break Err(CANCELLED.to_owned());
        }
        let quiet = heard.lock().map(|at| at.elapsed()).unwrap_or_default();
        if quiet >= stall {
            break Err(format!(
                "Cloning stopped: the server sent nothing for {} seconds.",
                stall.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(50));
    };
    let status = match stopped {
        Ok(status) => status,
        Err(reason) => {
            kill_tree(&mut child);
            remove_partial(target);
            return Err(reason);
        }
    };
    // Git's helpers have exited with it; wait briefly for the last lines.
    let errors = finished
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_default();
    if status.success() {
        Ok(())
    } else if errors.trim().is_empty() {
        Err("Cloning failed. Check the URL, the branch and Git authentication.".into())
    } else {
        Err(errors.trim().to_owned())
    }
}

/// Git's stderr: progress lines go to `progress`, error lines are returned.
/// Every byte counts as word from Git for the stall timer.
fn read_progress(mut stderr: impl Read, progress: &Progress, heard: &Mutex<Instant>) -> String {
    let mut errors = String::new();
    let mut buffer = [0u8; 4096];
    let mut line = Vec::new();
    // Git ends progress updates with '\r' and other lines with '\n'.
    while let Ok(n) = stderr.read(&mut buffer) {
        if n == 0 {
            break;
        }
        if let Ok(mut at) = heard.lock() {
            *at = Instant::now();
        }
        for &byte in &buffer[..n] {
            if byte == b'\r' || byte == b'\n' {
                let text = String::from_utf8_lossy(&line).trim().to_owned();
                line.clear();
                if text.is_empty() {
                    continue;
                }
                if text.starts_with("fatal:") || text.starts_with("error:") || !errors.is_empty() {
                    if errors.len() < 2048 {
                        errors.push_str(&text);
                        errors.push('\n');
                    }
                } else if let Ok(mut shown) = progress.lock() {
                    *shown = text;
                }
            } else if line.len() < 1024 {
                line.push(byte);
            }
        }
    }
    errors
}

/// Stop Git and the helpers it started (git-remote-https, ssh), which
/// would otherwise hold the connection until the network gives up.
pub(super) fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id().to_string();
    let mut killer = if cfg!(windows) {
        let mut cmd = std::process::Command::new("taskkill");
        cmd.args(["/T", "/F", "/PID", &pid]);
        cmd
    } else {
        let mut cmd = std::process::Command::new("kill");
        cmd.args(["-KILL", "--", &format!("-{pid}")]);
        cmd
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        killer.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let _ = killer
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

/// Remove what a stopped clone left at `target`, which did not exist before
/// it started: Git's own clean-up does not run when it is killed.
fn remove_partial(target: &Path) {
    let empty = std::fs::read_dir(target).is_ok_and(|mut d| d.next().is_none());
    if empty || target.join(".git").is_dir() {
        let _ = std::fs::remove_dir_all(target);
    }
}

/// A Bruno collection found in a cloned repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub name: String,
}

/// The collection's display name from its bruno.json or opencollection.yml,
/// or None when the file cannot be read as one.
fn collection_name(dir: &Path) -> Option<Option<String>> {
    if let Ok(text) = std::fs::read_to_string(dir.join("opencollection.yml")) {
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).ok()?;
        if !value.is_mapping() {
            return None;
        }
        let name = value
            .get("info")
            .and_then(|info| info.get("name"))
            .and_then(|name| name.as_str())
            .map(str::to_owned);
        return Some(name);
    }
    if dir.join("opencollection.yml").exists() {
        return None;
    }
    let text = std::fs::read_to_string(dir.join("bruno.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    if !value.is_object() {
        return None;
    }
    Some(
        value
            .get("name")
            .and_then(|n| n.as_str())
            .map(str::to_owned),
    )
}

/// Bruno's scan of a cloned repository: folders holding opencollection.yml
/// or bruno.json, sorted by path, and the paths of those that could not be
/// read (Bruno's skipped paths). Links are not followed and found
/// collections are not searched further.
pub fn scan(root: &Path) -> std::io::Result<(Vec<Found>, Vec<PathBuf>)> {
    if !std::fs::metadata(root)?.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    let mut found = Vec::new();
    let mut skipped = Vec::new();
    let mut queue = vec![root.to_owned()];
    let mut seen = 0;
    while let Some(dir) = queue.pop() {
        seen += 1;
        if seen > MAX_FOLDERS {
            break;
        }
        if dir.join("opencollection.yml").is_file() || dir.join("bruno.json").is_file() {
            match collection_name(&dir) {
                Some(name) => found.push(Found {
                    name: name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
                        dir.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    }),
                    path: dir,
                }),
                None => skipped.push(dir),
            }
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if matches!(name.to_str(), Some(".git" | "node_modules")) {
                continue;
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                queue.push(entry.path());
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    skipped.sort();
    Ok((found, skipped))
}
