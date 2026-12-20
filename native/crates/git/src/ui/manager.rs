use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use egui::{
    vec2, Align, Button, Layout, Modal, Rect, RichText, ScrollArea, TextBuffer, TextEdit, Ui,
};

use super::{caption, pane, GitPanel, Status, ACCENT, GREEN, MUTED, ON_ACCENT, RED};
use crate::git::{clean_url, valid_remote, Action, RemoteEdit};

pub(crate) enum Manager {
    Missing,
    Init(PathBuf),
    Branches,
    Track {
        remote: String,
        local: String,
    },
    Remotes {
        name: String,
        url: String,
        edits: BTreeMap<String, String>,
    },
}

impl Manager {
    pub fn remotes(status: &Status) -> Self {
        Self::Remotes {
            name: if status.remotes.is_empty() {
                "origin".into()
            } else {
                String::new()
            },
            url: String::new(),
            edits: BTreeMap::new(),
        }
    }
}

fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(ON_ACCENT()).strong())
        .fill(ACCENT())
        .min_size(vec2(64., 26.))
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(7.);
    ui.label(RichText::new(title).size(11.).strong().color(MUTED()));
}

pub(super) fn initialize(ui: &mut Ui, content: Rect, path: &Path, ready: bool) -> bool {
    let mut area = pane(ui, content, "init");
    area.add_space((content.height() * 0.5 - 76.).max(0.));
    area.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 10.;
        let (icon, _) = ui.allocate_exact_size(vec2(30., 32.), egui::Sense::hover());
        let a = icon.min + vec2(6., 5.);
        let b = a + vec2(0., 22.);
        let c = a + vec2(17., 3.);
        let stroke = egui::Stroke::new(2_f32, MUTED());
        ui.painter().line_segment([a, b], stroke);
        ui.painter().line_segment([c, b - vec2(0., 6.)], stroke);
        for p in [a, b, c] {
            ui.painter().circle(p, 3.5, super::BG(), stroke);
        }
        ui.strong("This folder is not in a Git repository");
        caption(ui, &path.to_string_lossy());
        let init = ui
            .add_enabled(ready, primary("Initialize repository"))
            .clicked();
        caption(
            ui,
            "Creates a repository on branch main. Add a remote afterwards from the ••• menu.",
        );
        init
    })
    .inner
}

impl GitPanel {
    pub(super) fn management_dialog(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut view = self.manager.take()?;
        let mut action = None;
        let mut close = false;
        let mut next = None;
        let size = ui.ctx().screen_rect().size();
        let ready = self.job.is_none();
        let id = ui.make_persistent_id(("git-manager", &self.root, std::mem::discriminant(&view)));
        let result = Modal::new(id).show(ui.ctx(), |ui| {
            ui.set_width((size.x - 44.).clamp(220., 560.));
            ui.spacing_mut().item_spacing = vec2(8., 7.);
            ui.spacing_mut().button_padding = vec2(8., 4.);
            let title = match &view {
                Manager::Missing => "Git Not Found",
                Manager::Branches => "Branches",
                Manager::Remotes { .. } => "Remotes",
                Manager::Track { .. } => "Check out remote branch",
                Manager::Init(_) => "Initialize repository",
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(17.).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add(Button::new("×").frame(false))
                        .on_hover_text("Close")
                        .clicked();
                });
            });
            ui.separator();
            ui.add_enabled_ui(ready, |ui| {
                if matches!(view, Manager::Missing) {
                    let (platform, suffix) = match std::env::consts::OS {
                        "windows" => ("Windows", "win"),
                        "macos" => ("macOS", "mac"),
                        "linux" => ("Linux", "linux"),
                        _ => ("your OS", ""),
                    };
                    ui.label("Install Git and make sure the git command is available on PATH.");
                    ui.hyperlink_to(
                        format!("Download Git for {platform}"),
                        format!("https://git-scm.com/download/{suffix}"),
                    );
                    if ui.button("Check again").clicked() {
                        action = Some(Action::Refresh);
                        close = true;
                    }
                    return;
                }
                if let Manager::Init(path) = &view {
                    ui.label("Create a Git repository on branch main in this folder?");
                    caption(ui, &path.to_string_lossy());
                    if ui.add(primary("Initialize repository")).clicked() {
                        action = Some(Action::Init(path.clone()));
                        close = true;
                    }
                    return;
                }
                let Some(status) = self.status.as_deref() else {
                    close = true;
                    return;
                };
                ScrollArea::vertical()
                    .max_height(size.y * 0.64)
                    .show(ui, |ui| match &mut view {
                        Manager::Branches => {
                            action = branch_list(
                                ui,
                                status,
                                &mut self.branch_name,
                                self.has_drafts,
                                &mut next,
                            );
                        }
                        Manager::Track { remote, local } => {
                            action = tracking_choice(ui, status, remote, local);
                        }
                        Manager::Remotes { name, url, edits } => {
                            action = remote_list(ui, status, name, url, edits);
                        }
                        Manager::Missing | Manager::Init(_) => unreachable!(),
                    });
            });
            if matches!(view, Manager::Missing) {
                return;
            }
            if let Some(job) = &self.job {
                caption(ui, job.label);
            } else if let Some(notice) = self.notice {
                match notice {
                    Ok(text) => ui.colored_label(GREEN(), text),
                    Err(text) => ui.colored_label(RED(), text),
                };
            }
        });
        if !close && !result.should_close() {
            self.manager = Some(next.unwrap_or(view));
        }
        action
    }
}

fn branch_list(
    ui: &mut Ui,
    status: &Status,
    branch_name: &mut String,
    has_drafts: bool,
    next: &mut Option<Manager>,
) -> Option<Action> {
    let mut action = None;
    let guard = if has_drafts {
        Some("Save edited requests before switching branches.")
    } else if status.can_stash_and_switch() {
        ui.colored_label(
            ACCENT(),
            "Switching branches will prompt you to stash local changes.",
        );
        None
    } else {
        status.switch_guard()
    };
    if let Some(reason) = guard {
        ui.colored_label(ACCENT(), reason);
    }
    ui.label("New branch from the current HEAD");
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(branch_name)
                .desired_width((ui.available_width() - 158.).max(70.))
                .hint_text("feature/my-change"),
        );
        let name = branch_name.trim();
        let create = guard.is_none()
            && status.oid != "(initial)"
            && !name.is_empty()
            && !status.branches.exists(name);
        if ui
            .add_enabled(create, primary("Create and switch"))
            .clicked()
        {
            action = Some(Action::Switch {
                name: name.into(),
                create: true,
            });
        }
    });
    section(ui, "LOCAL");
    for branch in &status.branches.local {
        let current = branch.name == status.branch;
        ui.horizontal(|ui| {
            ui.colored_label(GREEN(), if current { "✓" } else { "   " });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !current {
                    let allow_delete =
                        status.prefix.is_empty() && !status.operation && status.conflicts == 0;
                    if ui
                        .add_enabled(
                            allow_delete,
                            Button::new(RichText::new("Delete").color(RED())).frame(false),
                        )
                        .on_hover_text("Delete branch")
                        .clicked()
                    {
                        action = Some(Action::DeleteBranch {
                            name: branch.name.clone(),
                            force: false,
                        });
                    }
                    if ui
                        .add_enabled(guard.is_none(), Button::new("Switch").frame(false))
                        .clicked()
                    {
                        action = Some(Action::Switch {
                            name: branch.name.clone(),
                            create: false,
                        });
                    }
                }
                if !branch.upstream.is_empty() && ui.available_width() > 180. {
                    let upstream = branch
                        .upstream
                        .strip_prefix("refs/remotes/")
                        .unwrap_or(&branch.upstream);
                    let track = branch
                        .tracking
                        .replace("ahead ", "↑ ")
                        .replace("behind ", "↓ ")
                        .replace(", ", "  ");
                    ui.add_sized(
                        [ui.available_width() * 0.48, 20.],
                        egui::Label::new(
                            RichText::new(format!("{upstream}  {track}"))
                                .size(11.)
                                .color(MUTED()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(upstream);
                }
                branch_label(ui, &branch.name, current);
            });
        });
    }

    ui.horizontal(|ui| {
        section(ui, "REMOTE");
        if ui
            .add_enabled(
                !status.remotes.is_empty() && status.prefix.is_empty(),
                Button::new("Fetch").frame(false),
            )
            .clicked()
        {
            action = Some(Action::Fetch);
        }
    });
    if status.branches.remote.is_empty() {
        caption(ui, "No remote branches");
    }
    for branch in &status.branches.remote {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 26.),
            Layout::right_to_left(Align::Center),
            |ui| {
                if ui
                    .add_enabled(guard.is_none(), Button::new("Check out").frame(false))
                    .clicked()
                {
                    let remote = &branch.name;
                    let matches = status.branches.tracking(remote);
                    let default = remote.split_once('/').map_or("", |(_, local)| local);
                    let local = match matches.as_slice() {
                        [only] => Some(*only),
                        [] if !status.branches.exists(default) => Some(default),
                        _ => None,
                    };
                    if let Some(local) = local {
                        action = Some(Action::Track {
                            remote: remote.clone(),
                            local: local.into(),
                        });
                    } else {
                        *next = Some(Manager::Track {
                            remote: remote.clone(),
                            local: String::new(),
                        });
                    }
                }
                branch_label(ui, &branch.name, false);
            },
        );
    }
    action
}

fn tracking_choice(
    ui: &mut Ui,
    status: &Status,
    remote: &str,
    local: &mut String,
) -> Option<Action> {
    let mut action = None;
    ui.strong(remote);
    let matches = status.branches.tracking(remote);
    if matches.is_empty() {
        ui.label("Local branch name already in use. Choose a new name.");
        ui.text_edit_singleline(local);
    } else {
        ui.label("Choose a local branch tracking this remote branch");
        for name in &matches {
            ui.selectable_value(local, (*name).to_owned(), *name);
        }
    }
    let name = local.trim();
    let allowed = if matches.is_empty() {
        !name.is_empty() && !status.branches.exists(name)
    } else {
        matches.contains(&name)
    };
    if ui
        .add_enabled(
            allowed,
            primary(if matches.is_empty() {
                "Create and switch"
            } else {
                "Switch"
            }),
        )
        .clicked()
    {
        action = Some(Action::Track {
            remote: remote.to_owned(),
            local: name.into(),
        });
    }
    action
}

fn remote_list(
    ui: &mut Ui,
    status: &Status,
    name: &mut String,
    url: &mut String,
    edits: &mut BTreeMap<String, String>,
) -> Option<Action> {
    let mut action = None;
    let can_edit = status.prefix.is_empty() && !status.operation && status.conflicts == 0;
    if !can_edit {
        ui.colored_label(
            ACCENT(),
            "Manage remotes at the repository root after active operations finish.",
        );
    }
    for remote in &status.remotes {
        ui.strong(&remote.name);
        let original = remote.url.as_deref().unwrap_or_default();
        let draft = edits
            .entry(remote.name.clone())
            .or_insert_with(|| original.to_owned());
        ui.horizontal(|ui| {
            url_field(
                ui,
                draft,
                "URL hidden · enter a clean replacement",
                148.,
                can_edit && remote.editable,
            );
            let save = can_edit && remote.editable && clean_url(draft) && draft != original;
            if ui
                .add_enabled(save, Button::new("Save").frame(false))
                .clicked()
            {
                action = Some(Action::Remote(RemoteEdit::Set(
                    remote.name.clone(),
                    draft.clone(),
                )));
            }
            if ui
                .add_enabled(
                    can_edit && remote.removable,
                    Button::new(RichText::new("Remove").color(RED())).frame(false),
                )
                .clicked()
            {
                action = Some(Action::Remote(RemoteEdit::Remove(remote.name.clone())));
            }
        });
    }
    section(ui, "ADD A REMOTE");
    ui.add_enabled_ui(can_edit, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(name)
                    .desired_width(85.)
                    .hint_text("Name"),
            );
            url_field(
                ui,
                url,
                "https://github.com/team/collection.git or git@github.com:team/collection.git",
                90.,
                true,
            );
            let enabled = valid_remote(name)
                && clean_url(url)
                && !status.remotes.iter().any(|r| &r.name == name);
            if ui.add_enabled(enabled, primary("Add")).clicked() {
                action = Some(Action::Remote(RemoteEdit::Add(name.clone(), url.clone())));
            }
        });
    });
    ui.weak("Use a clean HTTPS, Git SSH or absolute local URL. Authentication uses your Git helper or SSH agent.");
    action
}

fn branch_label(ui: &mut Ui, name: &str, current: bool) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 24.),
        Layout::left_to_right(Align::Center),
        |ui| {
            let title = if current {
                RichText::new(name).strong()
            } else {
                RichText::new(name)
            };
            ui.add(egui::Label::new(title).truncate())
                .on_hover_text(name);
        },
    );
}

// Refuse embedded credentials before the pasted value enters egui's undo buffer.
struct UrlInput<'a>(&'a mut String);

impl TextBuffer for UrlInput<'_> {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<UrlInput<'static>>()
    }
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.0
    }
    fn insert_text(&mut self, text: &str, index: usize) -> usize {
        let mut value = self.0.clone();
        let n = value.insert_text(text, index);
        let address = value.strip_prefix("ssh://").unwrap_or(&value);
        if address
            .strip_prefix("git@")
            .unwrap_or(address)
            .contains('@')
            || value.contains(['?', '#', '%'])
            || value.chars().any(char::is_control)
        {
            return 0;
        }
        *self.0 = value;
        n
    }
    fn delete_char_range(&mut self, range: std::ops::Range<usize>) {
        self.0.delete_char_range(range);
    }
}

fn url_field(ui: &mut Ui, value: &mut String, hint: &str, reserve: f32, enabled: bool) {
    ui.add_enabled(
        enabled,
        TextEdit::singleline(&mut UrlInput(value))
            .desired_width((ui.available_width() - reserve).max(72.))
            .hint_text(hint),
    );
}
