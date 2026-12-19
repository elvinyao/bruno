//! Collection-scoped source control using the system Git executable.
//!
//! Retain one panel per open collection. Call [GitPanel::refresh] when the
//! collection changes externally and [GitPanel::show] in the active tab.
#![forbid(unsafe_code)]

mod git;
mod status;
mod ui;
pub use ui::{set_colors, Colors};

#[cfg(test)]
#[path = "../tests/git/mod.rs"]
mod tests;

use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
    time::Duration,
};

use git::{Action, Conflict, Repo, Result};
use status::{File, Status};

struct Job {
    switching: bool,
    label: &'static str,
    result: mpsc::Receiver<Report>,
}

struct Report {
    init_root: Option<PathBuf>,
    reviewed: Option<git::ReviewedFile>,
    status: Result<Arc<Status>>,
    notice: Option<Result<&'static str>>,
    selection: Option<File>,
    preview: Result<Vec<String>>,
    committed: bool,
    switched: bool,
    conflict: Option<Arc<Conflict>>,
    resolved: bool,
    stashed: bool,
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
                _ => {
                    let result = repo.change(previous.as_deref().ok_or("Refresh first.")?, &action);
                    committed = result.is_ok() && matches!(action, Action::Commit(_));
                    switched = action.writes_worktree() && result.is_ok();
                    resolved = result.is_ok() && matches!(action, Action::Resolve(..));
                    stashed = result.is_ok() && matches!(action, Action::Stash(_));
                    if let Action::Toggle(file) = &action {
                        selection = Some(file.clone());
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
        let reviewed = match (&repo, &selection) {
            (Ok(repo), Some(file)) if file.area == status::Area::Working => {
                repo.reviewed_file(file).ok()
            }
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
            (Ok(repo), Some(file)) => repo.diff(file).map(|diff| {
                diff.lines()
                    .map(|line| {
                        if line.len() > 4096 {
                            let mut short: String = line.chars().take(1024).collect();
                            short.push_str(" …");
                            short
                        } else {
                            line.to_owned()
                        }
                    })
                    .collect()
            }),
            _ => Ok(Vec::new()),
        };
        let init_root = match (&repo, &status) {
            (Ok(repo), Err(reason)) if *reason == git::NO_REPO && repo.can_init() => {
                root.canonicalize().ok()
            }
            _ => None,
        };
        Self {
            init_root,
            reviewed: reviewed.filter(|_| preview.is_ok()),
            status,
            notice,
            selection,
            preview,
            committed,
            switched,
            conflict,
            resolved,
            stashed,
        }
    }
}

/// An asynchronous Git view scoped to a single collection directory.
pub struct GitPanel {
    init_root: Option<PathBuf>,
    manager: Option<ui::Manager>,
    reviewed: Option<git::ReviewedFile>,
    root: PathBuf,
    status: Option<Arc<Status>>,
    selection: Option<File>,
    preview: Result<Vec<String>>,
    notice: Option<Result<&'static str>>,
    job: Option<Job>,
    refresh_pending: bool,
    message: String,
    branch_name: String,
    stash_message: String,
    conflict: Option<Arc<Conflict>>,
    editing: Option<(Arc<Conflict>, String)>,
    confirm: Option<(String, Action, Arc<Status>)>,
    pub has_drafts: bool,
    switched: bool,
}

impl GitPanel {
    /// Start discovering the collection's repository in the background.
    pub fn new(root: PathBuf) -> Self {
        let mut panel = Self {
            reviewed: None,
            init_root: None,
            manager: None,
            root,
            status: None,
            selection: None,
            preview: Ok(Vec::new()),
            notice: None,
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
        self.editing.is_some() || self.confirm.is_some() || self.manager.is_some()
    }

    pub fn editing_conflict(&self) -> bool {
        self.editing.is_some()
    }

    /// Returns true once after a possible worktree write, including a stopped pull/pop.
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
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
                self.reviewed = report.reviewed;
                self.selection = report.selection;
                self.preview = report.preview;
                self.notice = report.notice;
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
