//! Collection-scoped source control using the system Git executable.
//!
//! Retain one panel per open collection. Call [GitPanel::refresh] when the
//! collection changes externally and [GitPanel::show] in the active tab.
#![forbid(unsafe_code)]

mod git;
mod status;
mod ui;
pub use git::clone::Found;
pub use ui::{set_colors, CloneDialog, CloneEvent, Colors};

/// Whether Git ignores `file`, a path in the repository holding `dir`:
/// None outside a repository or without Git (B20's warning before a
/// secret is written in plain text).
pub fn ignored(dir: &Path, file: &Path) -> Option<bool> {
    Repo::open(dir).ok()?.ignores(file)
}

#[cfg(test)]
#[path = "../tests/git/mod.rs"]
mod tests;

use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
    time::Duration,
};

use git::{diff::Row, Action, Conflict, Repo, Result};
use status::{File, Status};
use ui::visual::Visual;

struct Job {
    switching: bool,
    label: &'static str,
    result: mpsc::Receiver<Report>,
}

/// Bruno's toast after a stash-and-switch whose switch failed.
fn stash_kept_text(target: &Action) -> String {
    let name = match target {
        Action::Track { remote, .. } => remote.as_str(),
        Action::Switch { name, .. } => name.as_str(),
        _ => "",
    };
    format!("Your changes are saved in the stash \"Before switching to {name}\". Pop it to get them back.")
}

struct Report {
    init_root: Option<PathBuf>,
    review: Option<Result<Vec<git::ReviewedFile>>>,
    unmerged: Option<String>,
    status: Result<Arc<Status>>,
    notice: Option<Result<&'static str>>,
    selection: Option<File>,
    preview: Result<Vec<Row>>,
    visual: Option<Visual>,
    committed: bool,
    switched: bool,
    conflict: Option<Arc<Conflict>>,
    resolved: bool,
    stashed: bool,
    /// Bruno's toast after a stash-and-switch that stashed but did not
    /// switch, naming the stash.
    stash_kept: Option<String>,
}

impl Report {
    fn work(
        root: &Path,
        action: Action,
        previous: Option<Arc<Status>>,
        selected: Option<File>,
    ) -> Self {
        let repo = Repo::open(root);
        let mut notice = None;
        let mut committed = false;
        let mut switched = false;
        let mut resolved = false;
        let mut stashed = false;
        let mut review = None;
        let mut unmerged = None;
        let mut stash_kept = None;
        let mut selection = selected;
        let status = repo.as_ref().map_err(|e| *e).and_then(|repo| {
            match &action {
                Action::Refresh => {}
                Action::Init(expected) => {
                    notice = Some(repo.init(expected));
                }
                Action::Preview(file) => {
                    selection = Some(file.clone());
                    return previous.clone().ok_or("Refresh to load changes.");
                }
                Action::Review(files) => {
                    let previous = previous.clone().ok_or("Refresh to load changes.")?;
                    review = Some(repo.status().and_then(|current| {
                        if !current.same_head(&previous) || current.files != previous.files {
                            return Err(git::STALE);
                        }
                        repo.review(&previous, files)
                    }));
                    return Ok(previous);
                }
                _ => {
                    let result = repo.change(previous.as_deref().ok_or("Refresh first.")?, &action);
                    committed = result.is_ok() && matches!(action, Action::Commit(_));
                    switched = action.writes_worktree() && result.is_ok();
                    resolved = result.is_ok() && matches!(action, Action::Resolve(..));
                    stashed = result.is_ok() && matches!(action, Action::Stash(_));
                    if let Action::Toggle(file) = &action {
                        selection = Some(file.clone());
                    }
                    if let Action::DeleteBranch { name, force: false } = &action {
                        if result == Err(git::UNMERGED) {
                            unmerged = Some(name.clone());
                        }
                    }
                    if let (Action::StashAndSwitch(target), Err(git::STASH_KEPT)) =
                        (&action, result)
                    {
                        stash_kept = Some(stash_kept_text(target));
                    }
                    notice = Some(result);
                }
            }
            repo.status().map(Arc::new)
        });

        // A stopped merge, pop or rebase can leave new files and conflicts.
        // A validation failure alone should not close the host's tabs.
        if action.writes_worktree() && !switched {
            switched = match (previous.as_deref(), status.as_deref()) {
                (Some(before), Ok(after)) => {
                    !before.same_head(after)
                        || before.progress != after.progress
                        || before.files != after.files
                        || before.conflict_versions != after.conflict_versions
                }
                _ => true,
            };
        }
        selection = selection.and_then(|old| {
            let files = &status.as_ref().ok()?.files;
            files
                .iter()
                .find(|f| f.path == old.path && f.area == old.area)
                .or_else(|| files.iter().find(|f| f.path == old.path))
                .cloned()
        });
        let mut conflict = None;
        let visual = match (&repo, &selection) {
            // Diff the sections here, once, rather than on every frame.
            (Ok(repo), Some(file)) => repo.visual(file).map(Visual::new),
            _ => None,
        };
        let preview = match (&repo, &selection) {
            (Ok(repo), Some(file)) if file.area == status::Area::Conflict => status
                .as_ref()
                .map_err(|e| *e)
                .and_then(|s| repo.conflict(s, file))
                .map(|snapshot| {
                    conflict = Some(Arc::new(snapshot));
                    Vec::new()
                }),
            (Ok(repo), Some(file)) => repo.diff(file).map(|diff| git::diff::rows(&diff)),
            _ => Ok(Vec::new()),
        };
        let init_root = match (&repo, &status) {
            (Ok(repo), Err(reason)) if *reason == git::NO_REPO && repo.can_init() => {
                bruno_files::paths::canonical(root).ok()
            }
            _ => None,
        };
        Self {
            init_root,
            review,
            unmerged,
            status,
            notice,
            selection,
            visual: visual.filter(|_| preview.is_ok()),
            preview,
            committed,
            switched,
            conflict,
            resolved,
            stashed,
            stash_kept,
        }
    }
}

/// An asynchronous Git view scoped to a single collection directory.
/// A pending confirmation, Bruno's ConfirmModal: title, body, the confirm
/// button's label and colour. It lapses when the status it was asked
/// against changes.
struct Confirm {
    title: Option<String>,
    message: String,
    label: &'static str,
    danger: bool,
    /// A second choice left of Cancel (Bruno's `footerLeft`), which runs
    /// `action` in its other form.
    alternative: Option<&'static str>,
    action: Action,
    status: Arc<Status>,
}

/// The detail pane's "Visual" / "Text" switch for request files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DiffView {
    #[default]
    Visual,
    Text,
}

pub struct GitPanel {
    init_root: Option<PathBuf>,
    manager: Option<ui::Manager>,
    root: PathBuf,
    status: Option<Arc<Status>>,
    selection: Option<File>,
    preview: Result<Vec<Row>>,
    visual: Option<Visual>,
    diff_view: DiffView,
    /// Visual diff sections the user folded or opened, by title.
    folded: std::collections::HashMap<&'static str, bool>,
    notice: Option<Result<&'static str>>,
    /// The notice's text when it needs a name: the stash a stopped
    /// stash-and-switch left (with `notice` [`git::STASH_KEPT`]).
    detail: Option<String>,
    /// The window's focus last frame, to refresh when it comes back.
    focused: Option<bool>,
    /// Focus came back while a dialog was open; refresh once it closes.
    focus_refresh: bool,
    job: Option<Job>,
    refresh_pending: bool,
    message: String,
    branch_name: String,
    stash_message: String,
    conflict: Option<Arc<Conflict>>,
    editing: Option<(Arc<Conflict>, String)>,
    confirm: Option<Confirm>,
    pub has_drafts: bool,
    switched: bool,
    /// The Access tokens dialog, while open.
    tokens: Option<ui::Tokens>,
    /// Saves and removals still running after their dialog was closed.
    token_jobs: Vec<ui::TokenJob>,
    /// The hosts a token was saved for here (the host app keeps them in
    /// its preferences; never a token).
    token_hosts: Vec<String>,
    token_hosts_changed: bool,
    credential_env: git::credentials::Env,
    toasts: Vec<String>,
}

impl GitPanel {
    /// Start discovering the collection's repository in the background.
    pub fn new(root: PathBuf) -> Self {
        let mut panel = Self {
            init_root: None,
            manager: None,
            root,
            status: None,
            selection: None,
            preview: Ok(Vec::new()),
            visual: None,
            diff_view: DiffView::default(),
            folded: Default::default(),
            notice: None,
            detail: None,
            focused: None,
            focus_refresh: false,
            job: None,
            refresh_pending: false,
            message: String::new(),
            branch_name: String::new(),
            stash_message: String::new(),
            conflict: None,
            editing: None,
            confirm: None,
            has_drafts: false,
            switched: false,
            tokens: None,
            token_jobs: Vec::new(),
            token_hosts: Vec::new(),
            token_hosts_changed: false,
            credential_env: Default::default(),
            toasts: Vec::new(),
        };
        panel.refresh();
        panel
    }

    /// Coalesce refresh requests received while a command is in flight.
    pub fn refresh(&mut self) {
        if self.job.is_some() {
            self.refresh_pending = true;
        } else {
            self.start(Action::Refresh);
        }
    }

    /// True while a command may change files on disk, including conflict resolution.
    pub fn switching(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.switching)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn dialog_open(&self) -> bool {
        self.editing.is_some()
            || self.confirm.is_some()
            || self.manager.is_some()
            || self.tokens.is_some()
    }

    /// The hosts the host app keeps for the Access tokens dialog (from its
    /// preferences). The dialog asks the Git credential helper about
    /// these and the repository's HTTPS remote hosts.
    pub fn set_token_hosts(&mut self, hosts: &[String]) {
        if !self.token_hosts_changed && self.token_hosts != hosts {
            self.token_hosts = hosts.to_vec();
        }
    }

    /// The new host list once a token was saved or removed, for the host
    /// app to keep in its preferences.
    pub fn take_token_hosts(&mut self) -> Option<Vec<String>> {
        std::mem::take(&mut self.token_hosts_changed).then(|| self.token_hosts.clone())
    }

    /// Success toasts ("Saved the token for {host}") for the host's toast
    /// stack.
    pub fn take_toasts(&mut self) -> Vec<String> {
        std::mem::take(&mut self.toasts)
    }

    /// Run the credential helper with Git config only from `home` (tests:
    /// never the user's own config or credential store).
    #[doc(hidden)]
    pub fn isolate_credentials(&mut self, home: &Path) {
        self.credential_env = git::credentials::Env::isolated(home);
    }

    fn open_tokens(&mut self, status: &Status) {
        let mut hosts = self.token_hosts.clone();
        hosts.extend(
            status
                .remotes
                .iter()
                .filter_map(|remote| git::credentials::https_host(remote.url.as_deref()?)),
        );
        hosts.sort();
        hosts.dedup();
        self.tokens = Some(ui::Tokens::open(&self.credential_env, &self.root, hosts));
    }

    pub fn editing_conflict(&self) -> bool {
        self.editing.is_some()
    }

    /// Returns true once after a possible worktree write, including a stopped pull/pop.
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        // Bruno re-reads the repository when the window regains focus, as
        // files change in terminals and editors too.
        // A refresh under an open confirmation would make it lapse, so one
        // that comes while a dialog is open waits until it closes.
        let focused = ui.input(|i| i.focused);
        if self.focused == Some(false) && focused {
            self.focus_refresh = true;
        }
        if self.focus_refresh && !self.dialog_open() {
            self.focus_refresh = false;
            self.refresh();
        }
        self.focused = Some(focused);
        self.poll();
        let action = self.render(ui);
        if let Some(action) = self.dialogs(ui, action) {
            self.start(action);
        }
        if self.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        std::mem::take(&mut self.switched)
    }

    fn start(&mut self, action: Action) {
        if self.job.is_some() {
            return;
        }
        self.notice = None;
        let root = self.root.clone();
        let status = self.status.clone();
        let selected = self.selection.clone();
        let label = action.label();
        let switching = action.writes_worktree();
        if switching && self.has_drafts {
            self.notice = Some(Err(
                "Save or discard unsaved request or collection edits before changing files.",
            ));
            return;
        }
        let (sender, result) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("bruno-git".into())
            .spawn(move || {
                let report = Report::work(&root, action, status, selected);
                let _ = sender.send(report);
            });
        if worker.is_ok() {
            self.job = Some(Job {
                label,
                result,
                switching,
            });
        } else {
            self.notice = Some(Err("Could not start a Git worker."));
        }
    }

    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.result.try_recv() {
            Ok(report) => {
                self.init_root = report.init_root;
                if let Some(ui::Manager::Init(path)) = &self.manager {
                    if self.init_root.as_ref() != Some(path) {
                        self.manager = None;
                    }
                }
                if report.committed {
                    self.message.clear();
                }
                if report.switched {
                    self.manager = None;
                    self.switched = true;
                    self.branch_name.clear();
                }
                if report.resolved {
                    self.editing = None;
                }
                if report.stashed {
                    self.stash_message.clear();
                }
                self.conflict = report.conflict;
                if self.selection != report.selection || report.visual != self.visual {
                    self.folded.clear();
                }
                self.selection = report.selection;
                self.preview = report.preview;
                self.visual = report.visual;
                self.notice = report.notice;
                self.detail = report.stash_kept;
                self.status = match report.status {
                    Ok(status) => {
                        // A saved or externally edited URL invalidates the draft for that remote.
                        if let Some(previous) = &self.status {
                            match &self.manager {
                                Some(ui::Manager::Remotes { .. })
                                    if previous.remotes != status.remotes =>
                                {
                                    self.manager = Some(ui::Manager::remotes(&status));
                                }
                                Some(ui::Manager::Track { .. })
                                    if previous.branches != status.branches =>
                                {
                                    self.manager = Some(ui::Manager::Branches);
                                }
                                _ => {}
                            }
                        }
                        Some(status)
                    }
                    Err(e) => {
                        if !matches!(self.manager, Some(ui::Manager::Init(_))) {
                            self.manager = None;
                        }
                        if self.notice.is_none() && self.init_root.is_none() {
                            self.notice = Some(Err(e));
                        }
                        None
                    }
                };
                if let Some(status) = self.status.clone() {
                    match report.review {
                        Some(Ok(files)) => {
                            self.confirm = Some(ui::discard_confirm(files, status.clone()))
                        }
                        Some(Err(e)) => self.notice = Some(Err(e)),
                        None => {}
                    }
                    if let Some(name) = report.unmerged {
                        self.notice = None;
                        self.confirm = Some(ui::force_delete_confirm(name, status));
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.status = None;
                self.notice = Some(Err("Git worker stopped. Refresh to retry."));
            }
        }
        self.job = None;
        if std::mem::take(&mut self.refresh_pending) {
            let notice = self.notice;
            self.refresh();
            self.notice = notice;
        }
    }
}
