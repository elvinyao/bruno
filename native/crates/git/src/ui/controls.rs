use std::sync::Arc;

use egui::{Button, Modal, ScrollArea, TextEdit, Ui};

use super::{caption, GitPanel, Status, RED};
use crate::{
    git::{Action, Choice, Conflict, RemoteEdit, ReviewedFile, StashOp},
    Confirm,
};

impl GitPanel {
    pub(super) fn actions(&mut self, ui: &mut Ui, status: &Status) -> Option<Action> {
        let mut action = None;
        let ready = self.job.is_none();
        ui.add_enabled_ui(ready, |ui| {
            if let Some(op) = &status.progress {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(if op.rebase { "Rebase" } else { "Merge" });
                    if ui
                        .add_enabled(status.conflicts == 0, Button::new("Continue"))
                        .clicked()
                    {
                        action = Some(Action::Finish { abort: false });
                    }
                    if ui.button("Abort…").clicked() {
                        action = Some(Action::Finish { abort: true });
                    }
                });
                if !status.prefix.is_empty() {
                    ui.label("Finish at the repository root.");
                }
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.menu_button("Pull", |ui| {
                    if !status.prefix.is_empty() {
                        ui.label("Open the repository root for branch sync.");
                    } else if status.upstream.is_none() {
                        ui.label("Push or set an upstream first.");
                    } else {
                        for (rebase, label) in [(false, "Pull (merge)"), (true, "Pull (rebase)")] {
                            if ui.button(label).clicked() {
                                action = Some(Action::Pull { rebase });
                                ui.close();
                            }
                        }
                    }
                });
                if ui
                    .add_enabled(status.prefix.is_empty(), Button::new("Push…"))
                    .on_disabled_hover_text("Open the repository root to push a branch.")
                    .clicked()
                {
                    action = Some(Action::Push);
                }
                ui.menu_button(format!("Stash ({})", status.stashes.len()), |ui| {
                    ui.set_width(270.);
                    ui.add(
                        TextEdit::singleline(&mut self.stash_message)
                            .desired_width(f32::INFINITY)
                            .hint_text("Stash message (optional)")
                            .char_limit(256),
                    );
                    // Bruno's StashList hint for a collection below the
                    // repository root.
                    if let Some(hint) = stash_scope_hint(status) {
                        caption(ui, hint);
                    }
                    if ui
                        .add_enabled(
                            !status.files.is_empty() && status.outside == 0,
                            Button::new("Stash changes + untracked"),
                        )
                        .clicked()
                    {
                        action = Some(Action::Stash(self.stash_message.clone()));
                        ui.close();
                    }
                    if !status.stashes.is_empty() {
                        ui.separator();
                        ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                            for entry in &status.stashes {
                                caption(ui, &format!("#{}  {}", entry.index, entry.subject));
                                ui.horizontal(|ui| {
                                    for (label, tip, op) in [
                                        ("Apply", "Apply (keep stash)", StashOp::Apply),
                                        ("Pop…", "Pop (apply and remove)", StashOp::Pop),
                                        ("Drop…", "Drop", StashOp::Drop),
                                    ] {
                                        if ui.button(label).on_hover_text(tip).clicked() {
                                            action = Some(Action::Saved(entry.clone(), op));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                        });
                    }
                });
            });
        });
        action
    }

    pub(super) fn resolution(&mut self, ui: &mut Ui, conflict: Arc<Conflict>) -> Option<Action> {
        let mut action = None;
        let rebase = self
            .status
            .as_ref()
            .and_then(|s| s.progress.as_ref())
            .is_some_and(|op| op.rebase);
        if rebase {
            ui.label("Rebase · Current is upstream. Incoming is the commit being replayed.");
        }
        let binary = conflict.binary();
        let ready = self.job.is_none();
        ui.horizontal_wrapped(|ui| {
            for (label, data, choice) in [
                ("Current", &conflict.current, Choice::Current),
                ("Incoming", &conflict.incoming, Choice::Incoming),
            ] {
                let text = if data.is_some() {
                    format!("Use {label}…")
                } else {
                    format!("{label} · Delete…")
                };
                if ui.add_enabled(ready, Button::new(text)).clicked() {
                    action = Some(Action::Resolve(conflict.clone(), choice));
                }
            }
            if ui
                .add_enabled(ready && !binary, Button::new("Edit & stage…"))
                .clicked()
            {
                let text = String::from_utf8_lossy(conflict.working.as_deref().unwrap_or_default())
                    .replace("\r\n", "\n");
                self.editing = Some((conflict.clone(), text));
                self.notice = None;
            }
        });
        let height = (ui.available_height() / 2. - 32.).max(48.);
        for (label, data) in [
            ("Current", &conflict.current),
            ("Incoming", &conflict.incoming),
        ] {
            ui.separator();
            ui.strong(label);
            match data {
                None => {
                    ui.label("Deleted");
                }
                Some(bytes) if binary => {
                    ui.label(format!("Binary · {} bytes", bytes.len()));
                }
                Some(bytes) => {
                    ScrollArea::both()
                        .max_height(height)
                        .id_salt((&conflict.file.path, label))
                        .show(ui, |ui| {
                            let text = std::str::from_utf8(bytes).unwrap_or_default();
                            let end = text
                                .char_indices()
                                .nth(16384)
                                .map_or(text.len(), |(i, _)| i);
                            ui.monospace(&text[..end]);
                            if end < text.len() {
                                ui.weak("Preview truncated");
                            }
                        });
                }
            }
        }
        action
    }

    pub(crate) fn dialogs(&mut self, ui: &mut Ui, action: Option<Action>) -> Option<Action> {
        if self.poll_token_jobs() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.tokens.is_some() {
            self.tokens_dialog(ui);
            return None;
        }
        let id = ui.make_persistent_id(("git-dialog", &self.root));
        if let Some((snapshot, text)) = &mut self.editing {
            let mut save = None;
            let mut cancel = false;
            let ready = self.job.is_none();
            let size = ui.ctx().screen_rect().size();
            Modal::new(id.with(&snapshot.file.path)).show(ui.ctx(), |ui| {
                ui.set_width((size.x * 0.78).min(800.));
                ui.strong(format!("Resolve · {}", snapshot.file.path));
                ScrollArea::vertical()
                    .max_height(size.y * 0.55)
                    .show(ui, |ui| {
                        ui.add_enabled(
                            ready,
                            TextEdit::multiline(text)
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .desired_rows(12),
                        );
                    });
                if let Some(Err(error)) = self.notice {
                    ui.colored_label(RED(), error);
                }
                ui.add_enabled_ui(ready, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Save & stage").clicked() {
                            save = Some(Action::Resolve(
                                snapshot.clone(),
                                Choice::Edited(text.clone()),
                            ));
                        }
                        cancel = ui.button("Discard edit").clicked();
                    });
                });
            });
            if cancel {
                self.editing = None;
            }
            return save;
        }
        if let Some(confirm) = &self.confirm {
            let mut accept = false;
            let mut alternative = false;
            let mut cancel = false;
            let result = Modal::new(id).show(ui.ctx(), |ui| {
                ui.set_max_width(360.);
                if let Some(title) = &confirm.title {
                    ui.label(egui::RichText::new(title).size(16.).strong());
                    ui.add_space(4.);
                }
                ui.label(&confirm.message);
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if let Some(label) = confirm.alternative {
                        alternative = ui
                            .add_enabled(self.job.is_none(), Button::new(label).frame(false))
                            .clicked();
                    }
                    cancel = ui.button("Cancel").clicked();
                    let mut button = Button::new(if confirm.danger {
                        egui::RichText::new(confirm.label)
                            .color(super::ON_ACCENT())
                            .strong()
                    } else {
                        egui::RichText::new(confirm.label)
                    });
                    if confirm.danger {
                        button = button.fill(RED());
                    }
                    accept = ui.add_enabled(self.job.is_none(), button).clicked();
                });
            });
            if accept || alternative {
                if self
                    .status
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(&confirm.status, s))
                {
                    return self.confirm.take().map(|c| match c.action {
                        // "Switch anyway": the same switch without the stash.
                        Action::StashAndSwitch(target) if alternative => {
                            Action::SwitchAnyway(target)
                        }
                        action => action,
                    });
                }
                self.notice = Some(Err("Status changed. Review the operation again."));
                cancel = true;
            }
            if cancel || result.should_close() {
                self.confirm = None;
            }
            return None;
        }
        let action = if self.manager.is_some() {
            self.management_dialog(ui)?
        } else {
            action?
        };
        let status = self.status.as_ref();
        // Bruno's titled confirmations, with its danger button labels.
        let titled = match &action {
            Action::DeleteBranch { name, force: false } => Some((
                format!("Delete {name}?"),
                "The local branch is deleted. The remote branch, if any, stays.".to_owned(),
                "Delete",
            )),
            Action::Finish { abort: true } => {
                let operation = match status.and_then(|s| s.progress.as_ref()) {
                    Some(op) if op.rebase => "rebase",
                    _ => "merge",
                };
                Some((
                    format!("Abort the {operation}?"),
                    format!("The repository goes back to how it was before the {operation} started. Conflict resolutions made so far are lost."),
                    "Abort",
                ))
            }
            Action::Saved(entry, StashOp::Drop) => Some((
                "Drop stash?".to_owned(),
                format!("“{}” is deleted for good.", entry.subject),
                "Drop",
            )),
            _ => None,
        };
        let status_arc = status?.clone();
        let special = match action {
            Action::Discard(files) => Some(discard_confirm(files, status_arc.clone())),
            Action::DeleteBranch { name, force: true } => {
                Some(force_delete_confirm(name, status_arc.clone()))
            }
            action => match titled {
                Some((title, message, label)) => Some(Confirm {
                    title: Some(title),
                    message,
                    label,
                    danger: true,
                    alternative: None,
                    action,
                    status: status_arc.clone(),
                }),
                None => {
                    return self.plain_confirm(ui, action);
                }
            },
        };
        self.confirm = special;
        ui.ctx().request_repaint();
        None
    }

    fn plain_confirm(&mut self, ui: &mut Ui, action: Action) -> Option<Action> {
        let status = self.status.as_ref();
        let message = match &action {
            Action::Switch { name, create: true } => {
                format!("Create {name} from HEAD and switch to it?")
            }
            Action::Switch {
                name,
                create: false,
            } => format!("Switch to local branch {name}?"),
            Action::Track { remote, local } => {
                format!("Check out {remote} using local branch {local}?")
            }
            Action::Remote(RemoteEdit::Remove(name)) => {
                format!("Remove {name} and its local remote-tracking references?")
            }
            Action::Remote(RemoteEdit::Set(name, url)) => {
                format!("Replace the URL for {name} with {url}?")
            }
            Action::Remote(RemoteEdit::Add(name, url)) => format!("Add remote {name} at {url}?"),
            Action::Push => {
                let s = status?;
                format!(
                    "Push branch {} to {}?",
                    s.branch,
                    s.upstream
                        .as_deref()
                        .unwrap_or("origin or the sole remote and set upstream")
                )
            }
            Action::Pull { rebase: true } => "Rebase local commits onto upstream?".into(),
            Action::Finish { abort: false } => {
                "Continue with all staged repository changes?".into()
            }
            Action::Saved(entry, StashOp::Pop) => {
                format!("Apply stash #{} and drop it on success?", entry.index)
            }
            Action::Resolve(snapshot, choice) => {
                let side = if matches!(choice, Choice::Current) {
                    "Current"
                } else {
                    "Incoming"
                };
                format!("Replace {} with {side} and stage, discarding manual edits? A missing side deletes the file.", snapshot.file.path)
            }
            _ => return Some(action),
        };
        let status = status?;
        // Bruno offers the stash only when a tracked file changed; untracked
        // files alone are carried over by switching at once, unasked.
        let switch = matches!(action, Action::Switch { .. } | Action::Track { .. });
        if switch && status.can_stash_and_switch() && !status.has_tracked_changes() {
            return Some(Action::SwitchAnyway(Box::new(action)));
        }
        self.confirm = Some(if switch && status.can_stash_and_switch() {
            stash_switch_confirm(action, status.clone())
        } else {
            Confirm {
                title: None,
                message,
                label: "Confirm",
                danger: false,
                alternative: None,
                action,
                status: status.clone(),
            }
        });
        ui.ctx().request_repaint();
        None
    }
}

/// Bruno's StashList line for a collection in a subfolder of the
/// repository: stashing saves only that folder, and is refused while
/// changes outside it are staged.
pub(crate) fn stash_scope_hint(status: &Status) -> Option<&'static str> {
    if status.prefix.is_empty() {
        None
    } else if status.outside > 0 {
        Some("Unstage changes outside this folder to stash here.")
    } else {
        Some("Stash saves this folder. Apply and Pop affect the whole repository.")
    }
}

/// The confirmation Bruno's BranchesModal shows when a switch would
/// carry uncommitted changes: stash them first (the default), or
/// "Switch anyway" without stashing.
pub(crate) fn stash_switch_confirm(target: Action, status: Arc<Status>) -> Confirm {
    let name = match &target {
        Action::Switch { name, .. } => name.clone(),
        Action::Track { remote, .. } => remote.clone(),
        _ => String::new(),
    };
    Confirm {
        title: Some("You have uncommitted changes".into()),
        message: format!("Stash them first so they can be popped back later? Switching anyway carries them over, or fails if they clash with {name}."),
        label: "Stash and switch",
        danger: false,
        alternative: Some("Switch anyway"),
        action: Action::StashAndSwitch(Box::new(target)),
        status,
    }
}

/// Bruno's "Discard changes?" confirmation.
pub(crate) fn discard_confirm(files: Vec<ReviewedFile>, status: Arc<Status>) -> Confirm {
    // Submodules are listed but left alone, so they are not counted.
    let n = files.iter().filter(|f| !f.is_submodule()).count();
    Confirm {
        title: Some("Discard changes?".into()),
        message: format!(
            "Discard changes to {n} file{}? Untracked files are deleted. This cannot be undone.",
            if n == 1 { "" } else { "s" }
        ),
        label: "Discard",
        danger: true,
        alternative: None,
        action: Action::Discard(files),
        status,
    }
}

/// Bruno's second prompt after `git branch -d` refuses an unmerged branch.
pub(crate) fn force_delete_confirm(name: String, status: Arc<Status>) -> Confirm {
    Confirm {
        title: Some(format!("{name} is not merged")),
        message: "Its commits are not on any other branch. Deleting it may lose them.".into(),
        label: "Delete anyway",
        danger: true,
        alternative: None,
        action: Action::DeleteBranch { name, force: true },
        status,
    }
}
