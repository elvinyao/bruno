use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, LazyLock, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};

use crate::status::{Area, File, Status, INVALID};

mod branches;
pub mod clone;
pub mod credentials;
pub mod diff;
mod discard;
mod operations;
mod remotes;
mod resolve;
pub use branches::{Branches, UNMERGED};
pub use discard::ReviewedFile;
#[cfg(test)]
pub(crate) use discard::SUBMODULE;
pub use operations::{Stash, StashOp};
pub use remotes::{clean_url, valid_remote, Remote, RemoteEdit};
pub use resolve::{Choice, Conflict, Operation};

pub type Result<T> = std::result::Result<T, &'static str>;

const FAILED: &str = "Git failed. Check the repository and its permissions.";
pub(crate) const STALE: &str = "The repository changed. Review the updated files and retry.";
/// A stash-and-switch whose stash was made but whose switch stopped; the
/// panel names the stash in its notice (Bruno's toast).
pub const STASH_KEPT: &str =
    "Changes stashed. Branch switch stopped. Check the worktree and stash list.";
/// Bruno's NETWORK_TIMEOUT_MS for a fetch, pull or push.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(300);
pub(crate) const MISSING: &str = "Install Git and make sure it is on PATH.";
pub(crate) const NO_REPO: &str = "Open a collection inside a Git working tree.";
const MAX_DIFF: u64 = 512 * 1024;
/// Git's ssh for network commands when the user has not chosen one.
const SSH: &str = "ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=30";
/// The options [SSH] adds, also added to the command the SSH fallback wrote
/// into a clone's core.sshCommand.
const SSH_HARDENING: &str = "-o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=30";

/// Where a network command's ssh settings come from.
enum OwnSsh {
    /// GIT_SSH_COMMAND or GIT_SSH (with GIT_SSH_VARIANT) from the environment.
    Env(Vec<(&'static str, std::ffi::OsString)>),
    /// The repository's core.sshCommand.
    Config(String),
    /// Nothing of the user's: Bruno's [SSH].
    None,
}

#[cfg(test)]
thread_local! {
    /// Git's environment for the commands a test runs on its own thread
    /// (an isolated HOME and Git config).
    pub(crate) static TEST_ENV: std::cell::RefCell<credentials::Env> = Default::default();
}

// Coordinate writes from different open collections. Git's own locks still
// arbitrate with other processes. Never take this lock on the rendering thread.
type WriteLocks = HashMap<PathBuf, Weak<Mutex<()>>>;
static WRITES: LazyLock<Mutex<WriteLocks>> = LazyLock::new(Mutex::default);

fn worktree_lock(dir: &Path) -> Result<Arc<Mutex<()>>> {
    let mut locks = WRITES.lock().map_err(|_| FAILED)?;
    locks.retain(|_, lock| lock.strong_count() != 0);
    if let Some(lock) = locks.get(dir).and_then(Weak::upgrade) {
        return Ok(lock);
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(dir.into(), Arc::downgrade(&lock));
    Ok(lock)
}

#[derive(Debug)]
pub enum Action {
    Refresh,
    Preview(File),
    Toggle(File),
    /// Stage (true) or unstage (false) every listed file at once.
    Bulk(Vec<File>, bool),
    /// Read the working versions of files before asking to discard them.
    Review(Vec<File>),
    Discard(Vec<ReviewedFile>),
    Commit(String),
    Switch {
        name: String,
        create: bool,
    },
    Track {
        remote: String,
        local: String,
    },
    StashAndSwitch(Box<Action>),
    /// Bruno's "Switch anyway": switch with the uncommitted changes left
    /// in place. Git carries them over, or refuses when they clash.
    SwitchAnyway(Box<Action>),
    DeleteBranch {
        name: String,
        force: bool,
    },
    Remote(RemoteEdit),
    Init(PathBuf),
    Fetch,
    Pull {
        rebase: bool,
    },
    Push,
    Stash(String),
    Saved(Stash, StashOp),
    Resolve(std::sync::Arc<Conflict>, Choice),
    Finish {
        abort: bool,
    },
}

impl Action {
    pub fn writes_worktree(&self) -> bool {
        matches!(
            self,
            Self::Switch { .. }
                | Self::Track { .. }
                | Self::StashAndSwitch(_)
                | Self::SwitchAnyway(_)
                | Self::Discard(_)
                | Self::Pull { .. }
                | Self::Stash(_)
                | Self::Saved(_, StashOp::Apply | StashOp::Pop)
                | Self::Resolve(..)
                | Self::Finish { .. }
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Refresh => "Refreshing",
            Self::Preview(_) => "Reading diff",
            Self::Toggle(file) if file.area == Area::Staged => "Unstaging",
            Self::Toggle(_) | Self::Bulk(_, true) => "Staging",
            Self::Bulk(_, false) => "Unstaging",
            Self::Review(_) => "Reading changes",
            Self::Discard(_) => "Discarding changes",
            Self::Commit(_) => "Committing",
            Self::Switch { .. } | Self::Track { .. } | Self::SwitchAnyway(_) => "Switching branch",
            Self::StashAndSwitch(_) => "Stashing and switching",
            Self::DeleteBranch { .. } => "Deleting branch",
            Self::Remote(_) => "Updating remotes",
            Self::Init(_) => "Initializing repository",
            Self::Fetch => "Fetching",
            Self::Pull { .. } => "Pulling",
            Self::Push => "Pushing",
            Self::Stash(_) => "Stashing",
            Self::Saved(..) => "Updating stash",
            Self::Resolve(..) => "Resolving",
            Self::Finish { abort: false } => "Continuing",
            Self::Finish { abort: true } => "Aborting",
        }
    }
}

pub struct Repo {
    root: PathBuf,
    index: Option<PathBuf>,
}

impl Repo {
    pub fn open(root: &Path) -> Result<Self> {
        let root = bruno_files::paths::canonical(root).map_err(|_| NO_REPO)?;
        Ok(Self { root, index: None })
    }

    pub(crate) fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("git");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                cmd.env_remove(key);
            }
        }
        if let Some(index) = &self.index {
            cmd.env("GIT_INDEX_FILE", index);
        }
        #[cfg(test)]
        TEST_ENV.with(|env| env.borrow().apply(&mut cmd));
        cmd.current_dir(&self.root)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_EDITOR", "true")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .args([
                "--no-pager",
                "-c",
                "color.ui=false",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args);
        cmd
    }

    fn read(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = self
            .command(args)
            .stdout(Stdio::piped())
            .output()
            .map_err(|_| MISSING)?;
        if !output.status.success() {
            return Err(FAILED);
        }
        Ok(output.stdout)
    }

    fn line(&self, args: &[&str]) -> Result<String> {
        let mut text = String::from_utf8(self.read(args)?).map_err(|_| INVALID)?;
        if text.ends_with('\n') {
            text.pop();
        }
        Ok(text)
    }

    /// Like [Repo::run], keeping Git's error text (LC_ALL=C, so English)
    /// for callers that tell failures apart. Shown only where the caller
    /// knows it holds no secret (branch names and local paths).
    fn run_with_error(&self, args: &[&str]) -> std::result::Result<(), String> {
        let output = self
            .command(args)
            .stderr(Stdio::piped())
            .output()
            .map_err(|_| MISSING.to_owned())?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    }

    fn run(&self, args: &[&str]) -> Result<()> {
        if self.command(args).status().map_err(|_| MISSING)?.success() {
            Ok(())
        } else {
            Err(FAILED)
        }
    }

    /// `git check-ignore`: Some(true) when Git ignores `path`, Some(false)
    /// when it would track it, None outside a repository or without Git.
    pub fn ignores(&self, path: &Path) -> Option<bool> {
        // check-ignore takes no pathspec magic, literal included: give it
        // the path relative to the repository folder, `./` first so a name
        // starting with `:` is no magic either.
        let canonical = bruno_files::paths::canonical(path.parent()?).ok()?;
        let relative = canonical.join(path.file_name()?);
        let relative = relative.strip_prefix(&self.root).ok()?;
        let status = self
            .command(&["check-ignore", "-q", "--"])
            .env_remove("GIT_LITERAL_PATHSPECS")
            .arg(Path::new(".").join(relative))
            .status()
            .ok()?;
        match status.code() {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        }
    }

    pub fn status(&self) -> Result<Status> {
        let git_dir = self
            .line(&["rev-parse", "--absolute-git-dir"])
            .map_err(|e| if e == FAILED { NO_REPO } else { e })?;
        let mut status = Status {
            git_dir: git_dir.into(),
            prefix: self.line(&["rev-parse", "--show-prefix"])?,
            ..Status::default()
        };
        // REBASE_HEAD can survive a successful --continue. Only the rebase
        // state directories indicate that the operation is still active.
        status.operation = [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
            "BISECT_START",
        ]
        .iter()
        .any(|name| status.git_dir.join(name).try_exists().unwrap_or(true));
        status.progress = Operation::read(&status.git_dir)?;

        // Avoid enumerating untracked files in sibling collections.
        status.tracked(&self.read(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "-uno",
            "--no-renames",
            "--ignore-submodules=none",
        ])?)?;
        status.untracked(&self.read(&[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ])?)?;
        status.branches = self.branches()?;
        status.remotes = self.remotes()?;
        for file in status.files.iter().take_while(|f| f.area == Area::Conflict) {
            let stamp = self
                .check_file(file)
                .ok()
                .and_then(|_| fs::symlink_metadata(self.root.join(&file.path)).ok())
                .and_then(|m| Some((m.len(), m.modified().ok()?)));
            status.conflict_versions.push(stamp);
        }
        status.stashes = self.stashes()?;
        Ok(status)
    }

    pub fn change(&self, previous: &Status, action: &Action) -> Result<&'static str> {
        let lock = worktree_lock(&previous.git_dir)?;
        let _guard = lock.lock().map_err(|_| FAILED)?;
        let current = self.status()?;
        if !current.same_head(previous) || previous.progress != current.progress {
            return Err(STALE);
        }
        if matches!(
            action,
            Action::Switch { .. }
                | Action::Track { .. }
                | Action::StashAndSwitch(_)
                | Action::SwitchAnyway(_)
                | Action::DeleteBranch { .. }
                | Action::Remote(_)
                | Action::Fetch
                | Action::Push
                | Action::Pull { .. }
        ) && (previous.branches != current.branches
            || previous.remotes != current.remotes
            || previous.upstream != current.upstream)
        {
            return Err(STALE);
        }
        match action {
            Action::Pull { rebase } => self.pull(previous, &current, *rebase),
            Action::Push => self.push(previous, &current),
            Action::Stash(message) => self.stash(previous, &current, message),
            Action::Saved(entry, op) => self.saved(&current, entry, *op),
            Action::Resolve(conflict, choice) => self.resolve(&current, conflict, choice),
            Action::Finish { abort } => self.finish(previous, &current, *abort),
            Action::Discard(reviewed) => self.discard(&current, reviewed),
            Action::Bulk(files, stage) => self.bulk(&current, files, *stage),
            Action::Toggle(file) => {
                if file.area == Area::Conflict || !current.files.contains(file) {
                    return Err(STALE);
                }
                self.check_file(file)?;
                if file.area == Area::Staged {
                    // The path-only form changes only the index, including on unborn branches.
                    self.run(&["reset", "-q", "--", &file.path])?;
                    Ok("Unstaged")
                } else {
                    self.run(&["add", "-A", "--", &file.path])?;
                    Ok("Staged")
                }
            }
            Action::Commit(message) => self.commit(previous, &current, message),
            Action::Switch { .. } | Action::Track { .. } => self.switch(&current, action, None),
            Action::StashAndSwitch(target) => self.switch(&current, target, Some(previous)),
            Action::SwitchAnyway(target) => self.switch_anyway(previous, &current, target),
            Action::DeleteBranch { name, force } => self.delete_branch(&current, name, *force),
            Action::Remote(edit) => self.edit_remote(&current, edit),
            Action::Fetch => self.fetch_branches(&current),
            _ => Err(FAILED),
        }
    }

    fn commit(&self, previous: &Status, current: &Status, message: &str) -> Result<&'static str> {
        let message = message.trim();
        if message.is_empty() || message.contains('\0') {
            return Err("Enter a commit message.");
        }
        if let Some(reason) = current.commit_guard() {
            return Err(reason);
        }

        // Inspect and commit the same immutable input. Concurrent git adds to
        // the real index cannot slip into the commit between these two steps.
        let mut index = tempfile::Builder::new()
            .prefix("bruno-index-")
            .tempfile_in(&current.git_dir)
            .map_err(|_| FAILED)?;
        let mut source = fs::File::open(current.git_dir.join("index")).map_err(|_| FAILED)?;
        io::copy(&mut source, &mut index).map_err(|_| FAILED)?;
        let index = index.into_temp_path();
        let snapshot = Self {
            root: self.root.clone(),
            index: Some(index.to_path_buf()),
        };
        let checked = snapshot.status()?;
        if let Some(reason) = checked.commit_guard() {
            return Err(reason);
        }
        if !previous.same_head(&checked) || !previous.same_staging(&checked) {
            return Err(STALE);
        }
        // Standard Git commit runs configured hooks and signing. Pass the
        // message through stdin so it never appears in process listings.
        let mut child = snapshot
            .command(&["commit", "--quiet", "--file=-"])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| MISSING)?;
        let input = child
            .stdin
            .take()
            .ok_or(FAILED)?
            .write_all(message.as_bytes());
        let status = child.wait().map_err(|_| FAILED)?;
        if input.is_err() || !status.success() {
            return Err("Commit failed. Check Git identity, hooks and signing settings.");
        }
        Ok("Committed")
    }

    fn fetch(&self, status: &Status) -> Result<&'static str> {
        let (remote, source, target) = self.tracking(status)?;
        self.network(&[
            "fetch",
            "--quiet",
            "--no-prune",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--refmap=",
            "--",
            &remote,
            &format!("{source}:{target}"),
        ])?;
        Ok("Fetched upstream")
    }

    fn tracking(&self, status: &Status) -> Result<(String, String, String)> {
        // Restrict updates to the tracking ref, even with broad fetch refspecs.
        let mapping = self.line(&[
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)%00%(upstream)",
            &format!("refs/heads/{}", status.branch),
        ])?;
        let fields: Vec<_> = mapping.split('\0').collect();
        let [remote, source, target] = fields.as_slice() else {
            return Err(STALE);
        };
        if remote.is_empty()
            || !source.starts_with("refs/heads/")
            || !target.starts_with("refs/remotes/")
        {
            return Err("Configure a remote tracking branch first.");
        }
        Ok((remote.to_string(), source.to_string(), target.to_string()))
    }

    /// Bruno's ssh options for a network command (no prompts, known hosts
    /// only, a connect timeout), unless the user chose their own ssh with
    /// GIT_SSH_COMMAND, GIT_SSH or core.sshCommand, which are kept. The key
    /// command the SSH fallback wrote into a clone's core.sshCommand gets the
    /// same options, so a later fetch, pull or push never waits on a prompt.
    fn ssh(&self, cmd: &mut Command) {
        match self.own_ssh() {
            OwnSsh::Env(own) => {
                for (key, value) in own {
                    cmd.env(key, value);
                }
            }
            OwnSsh::Config(command) if clone::is_key_command(&command) => {
                cmd.env("GIT_SSH_COMMAND", format!("{command} {SSH_HARDENING}"));
            }
            OwnSsh::Config(_) => {}
            OwnSsh::None => {
                cmd.env("GIT_SSH_COMMAND", SSH);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn test_ssh(&self, cmd: &mut Command) {
        self.ssh(cmd)
    }

    /// The user's own ssh settings: their environment variables, or
    /// core.sshCommand.
    fn own_ssh(&self) -> OwnSsh {
        let vars: Vec<_> = ["GIT_SSH_COMMAND", "GIT_SSH", "GIT_SSH_VARIANT"]
            .into_iter()
            .filter_map(|key| Some((key, std::env::var_os(key).filter(|v| !v.is_empty())?)))
            .collect();
        if vars.iter().any(|(key, _)| *key != "GIT_SSH_VARIANT") {
            return OwnSsh::Env(vars);
        }
        self.line(&["config", "--get", "core.sshCommand"])
            .ok()
            .filter(|command| !command.trim().is_empty())
            .map_or(OwnSsh::None, |command| {
                OwnSsh::Config(command.trim().to_owned())
            })
    }

    /// A fetch, pull or push: stopped with its helpers after
    /// [NETWORK_TIMEOUT].
    pub(crate) fn network(&self, args: &[&str]) -> Result<()> {
        // Every network command here names its remote right after `--`.
        if let Some(remote) = args.iter().skip_while(|a| **a != "--").nth(1) {
            credentials::guard(self, remote)?;
        }
        // Only the user's own credential helpers, never one the
        // repository's config names (D43).
        let helpers = credentials::helpers_for(self)?;
        // Never let a helper ask (Git 2.46 and later).
        let mut full = vec!["-c", "credential.interactive=false"];
        full.extend(helpers.args.iter().map(String::as_str));
        full.extend_from_slice(args);
        let mut cmd = self.command(&full);
        self.ssh(&mut cmd);
        cmd.envs(helpers.env);
        // Its own process group, so a timeout stops Git's transport and
        // credential helpers too.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let mut child = cmd.spawn().map_err(|_| MISSING)?;
        let start = Instant::now();
        loop {
            let exit = match child.try_wait() {
                Ok(exit) => exit,
                Err(_) => {
                    clone::kill_tree(&mut child);
                    return Err(FAILED);
                }
            };
            if let Some(exit) = exit {
                return if exit.success() {
                    Ok(())
                } else {
                    Err("Sync failed. Check upstream, connectivity and Git authentication.")
                };
            }
            if start.elapsed() > NETWORK_TIMEOUT {
                clone::kill_tree(&mut child);
                return Err("Sync timed out. Refresh and verify upstream before retrying.");
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn check_file(&self, file: &File) -> Result<()> {
        let mut path = self.root.clone();
        let mut parts = file.path.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Ok(meta) if parts.peek().is_some() && meta.is_dir() => {}
                Ok(meta) if parts.peek().is_none() && (meta.is_file() || meta.is_symlink()) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound && file.kind != '?' => break,
                _ => return Err("Only individual files are supported."),
            }
        }
        Ok(())
    }

    pub fn diff(&self, file: &File) -> Result<String> {
        self.check_file(file)?;
        let new = file.kind == '?';
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--relative",
            // Whole files, as Bruno's text view compares the full old and new text.
            "--unified=1000000",
        ];
        if new {
            args.extend(["--no-index", "--", "/dev/null"]);
        } else {
            if file.area == Area::Staged {
                args.push("--cached");
            }
            args.push("--");
        }
        args.push(&file.path);
        let mut child = self
            .command(&args)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| MISSING)?;
        let mut bytes = Vec::new();
        let result = child
            .stdout
            .take()
            .ok_or(FAILED)?
            .take(MAX_DIFF + 1)
            .read_to_end(&mut bytes);
        let clipped = bytes.len() as u64 > MAX_DIFF;
        if clipped {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|_| FAILED)?;
        result.map_err(|_| FAILED)?;
        if !clipped && !(status.success() || new && status.code() == Some(1)) {
            return Err("Could not read diff. Refresh and retry.");
        }
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if clipped {
            text.push_str("\n… Preview limited to 512 KiB.");
        }
        Ok(text)
    }
}
