use std::sync::Arc;

use egui::{Button, Modal, ScrollArea, TextEdit, Ui};

use super::{caption, GitPanel, Status, RED};
use crate::git::{Action, Choice, Conflict, RemoteEdit, StashOp};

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
                        for (rebase, label) in
                            [(false, "Pull with merge"), (true, "Pull with rebase")]
                        {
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
                            .hint_text("Optional stash message")
                            .char_limit(256),
                    );
                    if ui
                        .add_enabled(
                            !status.files.is_empty(),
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
                                    for (label, op) in [
                                        ("Apply", StashOp::Apply),
                                        ("Pop…", StashOp::Pop),
                                        ("Drop…", StashOp::Drop),
                                    ] {
                                        if ui.button(label).clicked() {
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
        if let Some((message, command, previous)) = &self.confirm {
            let label = if matches!(command, Action::StashAndSwitch(_)) {
                "Stash and switch"
            } else {
                "Confirm"
            };
            let mut accept = false;
            let mut cancel = false;
            let result = Modal::new(id).show(ui.ctx(), |ui| {
                ui.set_max_width(340.);
                ui.label(message);
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancel").clicked();
                    accept = ui
                        .add_enabled(self.job.is_none(), Button::new(label))
                        .clicked();
                });
            });
            if accept {
                if self
                    .status
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(previous, s))
                {
                    return self.confirm.take().map(|(_, cmd, _)| cmd);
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
        let message = match &action {
            Action::Switch { name, create: true } => {
                format!("Create {name} from HEAD and switch to it?")
            }
            Action::Switch {
                name,
                create: false,
            } => format!("Switch to local branch {name}?"),
            Action::DeleteBranch(name) => format!("Delete the merged local branch {name}?"),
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
            Action::Discard(reviewed) => {
                let path = &reviewed.file.path;
                if reviewed.file.kind == '?' {
                    format!("Permanently delete the untracked file {path}?")
                } else {
                    format!(
                        "Discard unstaged changes to {path}? Git will restore the staged version."
                    )
                }
            }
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
            Action::Finish { abort: true } => {
                "Abort this operation and discard its resolutions?".into()
            }
            Action::Finish { abort: false } => {
                "Continue with all staged repository changes?".into()
            }
            Action::Saved(entry, StashOp::Drop) => {
                format!("Drop stash #{} permanently? {}", entry.index, entry.subject)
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
        let (message, action) = if matches!(action, Action::Switch { .. } | Action::Track { .. })
            && status.can_stash_and_switch()
        {
            (format!("{message} Git will first stash staged, unstaged and untracked files. Use Pop to restore them later."), Action::StashAndSwitch(Box::new(action)))
        } else {
            (message, action)
        };
        self.confirm = Some((message, action, status.clone()));
        ui.ctx().request_repaint();
        None
    }
}
