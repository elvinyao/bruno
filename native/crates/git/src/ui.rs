use egui::{
    vec2, Align, Align2, Button, Color32, FontId, Label, Layout, Rect, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Ui, UiBuilder,
};

use crate::{
    git::{
        diff::{Row, RowKind},
        Action,
    },
    status::{Area, File, Status},
    DiffView, GitPanel,
};

mod clone;
mod controls;
mod manager;
mod tokens;
pub(crate) mod visual;
pub use clone::{CloneDialog, CloneEvent};
pub(super) use controls::{discard_confirm, force_delete_confirm};
#[cfg(test)]
pub(crate) use controls::{stash_scope_hint, stash_switch_confirm};
pub(super) use manager::Manager;
#[cfg(test)]
pub(crate) use tokens::token_id;
pub(super) use tokens::{Pending as TokenJob, Tokens};

/// The colours the Git panel paints with: the host app's theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub bg: Color32,
    pub sidebar: Color32,
    pub line: Color32,
    pub muted: Color32,
    pub ink: Color32,
    pub accent: Color32,
    /// Text on primary buttons.
    pub on_accent: Color32,
    pub green: Color32,
    pub red: Color32,
    pub blue: Color32,
}

impl Colors {
    /// Bruno's Light theme, as the host app paints it before preferences
    /// are read.
    pub const LIGHT: Self = Self {
        bg: Color32::from_rgb(255, 255, 255),
        sidebar: Color32::from_rgb(248, 248, 248),
        line: Color32::from_rgb(229, 229, 229),
        muted: Color32::from_rgb(131, 131, 131),
        ink: Color32::from_rgb(52, 52, 52),
        accent: Color32::from_rgb(211, 127, 23),
        on_accent: Color32::from_rgb(255, 255, 255),
        green: Color32::from_rgb(46, 138, 84),
        red: Color32::from_rgb(206, 79, 59),
        blue: Color32::from_rgb(52, 106, 178),
    };
}

thread_local! {
    static COLORS: std::cell::Cell<Colors> = const { std::cell::Cell::new(Colors::LIGHT) };
}

/// Paints the Git panel on this thread with `colors` from now on.
pub fn set_colors(colors: Colors) {
    COLORS.with(|c| c.set(colors));
}

fn colors() -> Colors {
    COLORS.with(std::cell::Cell::get)
}

macro_rules! color {
    ($($name:ident => $field:ident),*) => { $( #[allow(non_snake_case)] fn $name() -> Color32 { colors().$field } )* };
}
color!(BG => bg, SIDEBAR => sidebar, LINE => line, MUTED => muted, INK => ink, ACCENT => accent, ON_ACCENT => on_accent, GREEN => green, RED => red);

/// `color` over the panel background at `alpha`.
fn tint(color: Color32, alpha: f32) -> Color32 {
    BG().lerp_to_gamma(color, alpha)
}

fn pane(ui: &mut Ui, rect: Rect, id: &str) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

fn caption(ui: &mut Ui, label: &str) {
    ui.add(Label::new(RichText::new(label).size(12.).color(MUTED())).truncate())
        .on_hover_text(label);
}

impl GitPanel {
    pub(super) fn render(&mut self, ui: &mut Ui) -> Option<Action> {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        if rect.width() < 80. || rect.height() < 60. {
            return None;
        }
        let mut body = ui.new_child(
            UiBuilder::new()
                .id_salt(("git", &self.root))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        body.visuals_mut().override_text_color = Some(INK());
        body.visuals_mut().selection.bg_fill = tint(colors().blue, 0.12);
        body.painter().rect_filled(rect, 0, BG());
        let busy = self.job.is_some();
        let status = self.status.clone();
        let mut action = None;
        let mut bar = rect;
        bar.max.y = rect.top() + 46.;
        let mut header = pane(&mut body, bar.shrink2(vec2(12., 8.)), "toolbar");
        header.horizontal_centered(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if let Some(status) = &status {
                    self.branch_menu(ui, status);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(status) = &status {
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.menu_button("•••", |ui| {
                            if ui.button("Remotes…").clicked() {
                                self.manager = Some(Manager::remotes(status));
                                self.notice = None;
                                ui.close();
                            }
                            if ui.button("Access tokens…").clicked() {
                                self.open_tokens(status);
                                ui.close();
                            }
                        })
                        .response
                        .on_hover_text("More Git actions");
                    });
                }
                if ui.add_enabled(!busy, Button::new("Refresh")).clicked() {
                    action = Some(Action::Refresh);
                }
                if let Some(status) = &status {
                    let available = if status.prefix.is_empty() {
                        !status.remotes.is_empty()
                    } else {
                        status.upstream.is_some()
                    };
                    if ui
                        .add_enabled(!busy && available, Button::new("Fetch").frame(false))
                        .clicked()
                    {
                        action = Some(Action::Fetch);
                    }
                    if bar.width() > 510. {
                        let counts = status
                            .divergence
                            .as_deref()
                            .unwrap_or(if status.upstream.is_some() {
                                "gone"
                            } else {
                                "+0 -0"
                            })
                            .replace('+', "↑ ")
                            .replace('-', "↓ ");
                        let remote = status.upstream.as_deref().unwrap_or("no upstream");
                        let tip = match &status.upstream {
                            Some(upstream) => format!("Tracking {upstream}"),
                            None => "No upstream branch".to_owned(),
                        };
                        let text = format!("{counts}    {remote}");
                        ui.add(Label::new(RichText::new(text).size(12.).color(MUTED())).truncate())
                            .on_hover_text(tip);
                    }
                }
            });
        });
        let mut footer = rect;
        footer.min.y = rect.bottom() - 30.;
        let mut foot = pane(&mut body, footer.shrink2(vec2(12., 4.)), "feedback");
        foot.horizontal_centered(|ui| {
            if let Some(job) = &self.job {
                ui.add(egui::Spinner::new().size(13.).color(ACCENT()));
                caption(ui, job.label);
            } else if let Some(notice) = self.notice {
                let (color, text) = match notice {
                    Ok(text) => (GREEN(), text),
                    Err(crate::git::STASH_KEPT) => (
                        RED(),
                        self.detail.as_deref().unwrap_or(crate::git::STASH_KEPT),
                    ),
                    Err(text) => (RED(), text),
                };
                if notice.is_err()
                    && ui
                        .add(Button::new(RichText::new("×").color(RED())).frame(false))
                        .on_hover_text("Close")
                        .clicked()
                {
                    self.notice = None;
                }
                ui.add(Label::new(RichText::new(text).color(color)).truncate())
                    .on_hover_text(text);
            } else {
                caption(ui, &self.root.to_string_lossy());
            }
        });
        for y in [bar.bottom(), footer.top()] {
            body.painter()
                .hline(rect.x_range(), y, Stroke::new(1_f32, LINE()));
        }
        let content = Rect::from_min_max(bar.left_bottom() + vec2(0., 1.), footer.right_top());
        if content.height() < 50. {
            return action;
        }
        let Some(status) = &status else {
            if let Some(path) = &self.init_root {
                if manager::initialize(&mut body, content, path, !busy) {
                    self.manager = Some(Manager::Init(path.clone()));
                }
                return action;
            }
            if !busy && self.notice == Some(Err(crate::git::MISSING)) {
                let mut area = pane(&mut body, content, "missing-git");
                area.add_space((content.height() * 0.5 - 38.).max(0.));
                area.vertical_centered(|ui| {
                    ui.label(
                        "Git was not found on this computer. Install Git, then restart Bruno.",
                    );
                    ui.add_space(8.);
                    if ui.button("How to install Git").clicked() {
                        self.manager = Some(Manager::Missing);
                    }
                });
                return action;
            }
            if busy {
                body.painter().text(
                    content.center(),
                    Align2::CENTER_CENTER,
                    "Reading the repository…",
                    FontId::proportional(15.),
                    MUTED(),
                );
            } else {
                // Bruno's error banner keeps a "Retry" below it.
                let mut area = pane(&mut body, content.shrink(16.), "retry");
                if let Some(Err(reason)) = self.notice {
                    area.colored_label(RED(), reason);
                } else {
                    area.label(RichText::new("Git unavailable").color(MUTED()));
                }
                if area.add(Button::new("Retry").frame(false)).clicked() {
                    self.notice = None;
                    action = Some(Action::Refresh);
                }
            }
            return action;
        };
        let compact = content.width() < 620.;
        let show_list = !compact || self.selection.is_none();
        let mut preview = content;
        if show_list {
            let mut sidebar = content;
            if !compact {
                sidebar.max.x = sidebar.left() + (content.width() * 0.32).clamp(260., 380.);
                preview.min.x = sidebar.right() + 1.;
                body.painter().vline(
                    sidebar.right(),
                    sidebar.y_range(),
                    Stroke::new(1_f32, LINE()),
                );
            }
            body.painter().rect_filled(sidebar, 0, SIDEBAR());
            let mut left = pane(&mut body, sidebar.shrink(12.), "sidebar");
            if let Some(cmd) = self.changes(&mut left, status) {
                action = Some(cmd);
            }
        }
        if !compact || !show_list {
            let mut right = pane(&mut body, preview.shrink(12.), "preview");
            if let Some(cmd) = self.diff_pane(&mut right, compact, !busy) {
                action = Some(cmd);
            }
        }
        action
    }

    fn branch_menu(&mut self, ui: &mut Ui, status: &Status) {
        let name = if status.branch == "(detached)" {
            format!("Detached · {}", &status.oid[..status.oid.len().min(8)])
        } else {
            status.branch.clone()
        };
        let mut short: String = name
            .chars()
            .take(if ui.available_width() < 420. { 10 } else { 18 })
            .collect();
        if short != name {
            short.push('…');
        }
        let (icon, _) = ui.allocate_exact_size(vec2(13., 18.), Sense::hover());
        let stroke = Stroke::new(1.4_f32, ACCENT());
        let a = icon.min + vec2(3., 3.);
        let b = a + vec2(0., 12.);
        let c = a + vec2(8., 2.);
        ui.painter().line_segment([a, b], stroke);
        ui.painter().line_segment([c, b - vec2(0., 3.)], stroke);
        for center in [a, b, c] {
            ui.painter().circle(center, 2., BG(), stroke);
        }
        if ui
            .add(Button::new(short).frame(false))
            .on_hover_text(format!("Branches · {name}"))
            .clicked()
        {
            self.manager = Some(Manager::Branches);
            self.notice = None;
        }
    }

    fn changes(&mut self, ui: &mut Ui, status: &Status) -> Option<Action> {
        let ready = self.job.is_none();
        let title = self.root.file_name().unwrap_or_default().to_string_lossy();
        ui.add(Label::new(RichText::new(title).strong()).truncate());
        let mut action = self.actions(ui, status);
        ui.add_space(4.);
        let guard = status.commit_guard();
        let staged = status
            .files
            .iter()
            .filter(|f| f.area == Area::Staged)
            .count();
        // Bruno disables the box while an operation or a conflict blocks
        // committing, and shows why in place of the hint.
        let blocked = if status.operation {
            Some(match &status.progress {
                Some(op) if op.rebase => "Finish the rebase with the button above",
                Some(_) => "Finish the merge with the button above",
                None => "Finish the active Git operation first.",
            })
        } else if status.conflicts > 0 {
            Some("Resolve all conflicts before committing")
        } else {
            None
        };
        let can_commit = ready && guard.is_none() && !self.message.trim().is_empty();
        let message_id = ui.make_persistent_id(("commit-message", &self.root));
        let shortcut = can_commit
            && ui.memory(|m| m.has_focus(message_id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        ScrollArea::vertical()
            .id_salt("commit-message")
            .max_height(80.)
            .show(ui, |ui| {
                ui.add_enabled(
                    ready && blocked.is_none(),
                    TextEdit::multiline(&mut self.message)
                        .id(message_id)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .hint_text(blocked.unwrap_or("Commit message (Ctrl/Cmd+Enter to commit)"))
                        .char_limit(8192),
                );
            });
        let label = if staged > 0 {
            format!(
                "Commit {staged} staged file{}",
                if staged == 1 { "" } else { "s" }
            )
        } else {
            "Commit".to_owned()
        };
        let button = Button::new(RichText::new(label).strong().color(BG()))
            .fill(if can_commit { ACCENT() } else { MUTED() })
            .min_size(vec2(ui.available_width(), 27.));
        if ui.add_enabled(can_commit, button).clicked() || shortcut {
            action = Some(Action::Commit(self.message.clone()));
        }
        if status.outside > 0 {
            ui.colored_label(
                ACCENT(),
                format!("{} staged outside this collection", status.outside),
            );
        }
        ui.add_space(4.);
        ui.separator();
        if status.files.is_empty() {
            ui.add_space(10.);
            caption(
                ui,
                if status.prefix.is_empty() {
                    "No changes"
                } else {
                    "No changes in this folder"
                },
            );
            return action;
        }
        let discardable = ready && !self.has_drafts;
        let selected = self.selection.as_ref();
        let mut start = 0;
        let groups = [Area::Conflict, Area::Staged, Area::Working].map(|area| {
            let end = status.files.partition_point(|f| f.area <= area);
            let group = (area, &status.files[start..end]);
            start = end;
            group
        });
        let rows =
            status.files.len() + groups.iter().filter(|(_, files)| !files.is_empty()).count();
        ui.spacing_mut().item_spacing.y = 1.;
        ScrollArea::vertical()
            .id_salt("changes")
            .show_rows(ui, 26., rows, |ui, visible| {
                let mut offset = 0;
                for (area, files) in groups {
                    if files.is_empty() {
                        continue;
                    }
                    if visible.contains(&offset) {
                        if let Some(cmd) = section_header(ui, area, files, ready, discardable) {
                            action = Some(cmd);
                        }
                    }
                    offset += 1;
                    let from = visible.start.saturating_sub(offset).min(files.len());
                    let to = visible.end.saturating_sub(offset).min(files.len());
                    for file in &files[from..to] {
                        if let Some(cmd) =
                            file_row(ui, file, selected == Some(file), ready, discardable)
                        {
                            action = Some(cmd);
                        }
                    }
                    offset += files.len();
                }
            });
        action
    }

    fn diff_pane(&mut self, ui: &mut Ui, compact: bool, ready: bool) -> Option<Action> {
        let mut action = None;
        let Some(file) = &self.selection else {
            ui.painter().text(
                ui.max_rect().center(),
                Align2::CENTER_CENTER,
                "Select a file to see its changes.",
                FontId::proportional(14.),
                MUTED(),
            );
            return None;
        };
        let mut back = false;
        let visual = self.visual.is_some() && self.conflict.is_none();
        ui.horizontal(|ui| {
            if compact && ui.add_enabled(ready, Button::new("Back")).clicked() {
                back = true;
            }
            if let Some(label) = toggle_label(file) {
                if ui.add_enabled(ready, Button::new(label)).clicked() {
                    action = Some(Action::Toggle(file.clone()));
                }
            }
            if visual {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (view, label) in [(DiffView::Text, "Text"), (DiffView::Visual, "Visual")] {
                        if ui.selectable_label(self.diff_view == view, label).clicked() {
                            self.diff_view = view;
                        }
                    }
                    ui.add(Label::new(RichText::new(&file.path).strong()).truncate())
                        .on_hover_text(&file.path);
                });
            } else {
                ui.add(Label::new(RichText::new(&file.path).strong()).truncate())
                    .on_hover_text(&file.path);
            }
        });
        ui.add_space(6.);
        ui.separator();
        if back {
            self.selection = None;
            self.conflict = None;
            self.preview = Ok(Vec::new());
            self.visual = None;
            return None;
        }
        if let Some(conflict) = self.conflict.clone() {
            return self.resolution(ui, conflict);
        }
        if visual && self.diff_view == DiffView::Visual {
            let labels = if file.area == Area::Staged {
                ("HEAD", "Staged")
            } else {
                ("Staged or HEAD", "Working tree")
            };
            let id = (&file.path, file.area.label(), "visual");
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Some(diff) = &self.visual {
                        visual::show(ui, diff, labels, &mut self.folded);
                    }
                    ui.add_space(6.);
                    caption(
                        ui,
                        "Scripts, tests, variables and docs are compared in the Text view.",
                    );
                });
            return action;
        }
        match &self.preview {
            Err(reason) => {
                ui.colored_label(RED(), *reason);
            }
            Ok(rows) if rows.is_empty() => caption(ui, "No text changes"),
            Ok(rows) => text_diff(ui, rows, (&file.path, file.area.label())),
        }
        action
    }
}

/// Bruno's TextDiff: every line of the file, with a +/- gutter and the
/// added and removed lines tinted.
fn text_diff(ui: &mut Ui, rows: &[Row], id: impl std::hash::Hash) {
    ui.spacing_mut().item_spacing.y = 0.;
    ScrollArea::both()
        .id_salt(id)
        .auto_shrink([false, false])
        .show_rows(ui, 20., rows.len(), |ui, range| {
            for row in &rows[range] {
                let (gutter, fg, bg) = match row.kind {
                    RowKind::Added => ("+", GREEN(), tint(GREEN(), 0.15)),
                    RowKind::Removed => ("-", RED(), tint(RED(), 0.15)),
                    RowKind::Same => (" ", INK(), BG()),
                    RowKind::Note => (" ", MUTED(), BG()),
                };
                let galley =
                    ui.painter()
                        .layout_no_wrap(row.text.clone(), FontId::monospace(12.5), fg);
                let width = ui.available_width().max(galley.size().x + 34.);
                let (rect, _) = ui.allocate_exact_size(vec2(width, 20.), Sense::hover());
                ui.painter().rect_filled(rect, 0, bg);
                ui.painter().text(
                    rect.left_center() + vec2(8., 0.),
                    Align2::LEFT_CENTER,
                    gutter,
                    FontId::monospace(12.5),
                    MUTED(),
                );
                ui.painter().galley(
                    rect.left_center() + vec2(26., -galley.size().y / 2.),
                    galley,
                    fg,
                );
            }
        });
}

#[derive(Clone, Copy)]
enum Glyph {
    Plus,
    Minus,
    Undo,
    Trash,
}

/// A small icon button at `rect`, as Bruno's ActionIcon with a tooltip.
fn icon(ui: &mut Ui, rect: Rect, id: egui::Id, glyph: Glyph, label: &str, enabled: bool) -> bool {
    let response = ui
        .interact(
            rect,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .on_hover_text(label);
    let color = if !enabled {
        LINE()
    } else if response.hovered() {
        ACCENT()
    } else {
        MUTED()
    };
    let stroke = Stroke::new(1.5_f32, color);
    let c = rect.center();
    match glyph {
        Glyph::Plus | Glyph::Minus => {
            ui.painter().hline(c.x - 5. ..=c.x + 5., c.y, stroke);
            if matches!(glyph, Glyph::Plus) {
                ui.painter().vline(c.x, c.y - 5. ..=c.y + 5., stroke);
            }
        }
        Glyph::Trash => {
            // A bin: lid with its handle, then the body.
            ui.painter().hline(c.x - 5. ..=c.x + 5., c.y - 3.5, stroke);
            ui.painter().hline(c.x - 1.5..=c.x + 1.5, c.y - 5.5, stroke);
            let body = [
                c + vec2(-3.8, -3.5),
                c + vec2(-3., 5.),
                c + vec2(3., 5.),
                c + vec2(3.8, -3.5),
            ];
            ui.painter().add(egui::Shape::line(body.to_vec(), stroke));
        }
        Glyph::Undo => {
            // An arc turning back to the left, with its arrow head.
            let points: Vec<_> = (0..=10)
                .map(|i| {
                    let a = std::f32::consts::PI * (1. - i as f32 / 10.);
                    c + vec2(1. + 4.5 * a.cos(), 2. - 4.5 * a.sin())
                })
                .collect();
            let start = points[0];
            ui.painter().add(egui::Shape::line(points, stroke));
            ui.painter()
                .line_segment([start, start + vec2(-2.5, -2.5)], stroke);
            ui.painter()
                .line_segment([start, start + vec2(2.5, -2.5)], stroke);
        }
    }
    enabled && response.clicked()
}

/// The section title and count with Bruno's header actions: "Unstage all"
/// on staged changes, "Discard all changes" and "Stage all" on changes.
fn section_header(
    ui: &mut Ui,
    area: Area,
    files: &[File],
    ready: bool,
    discardable: bool,
) -> Option<Action> {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        format!("{}   {}", area.label(), files.len()),
        FontId::proportional(12.),
        MUTED(),
    );
    let slot = |n: f32| {
        Rect::from_center_size(
            rect.right_center() - vec2(13. + 26. * n, 0.),
            vec2(23., 22.),
        )
    };
    let id = response.id;
    match area {
        Area::Staged => icon(
            ui,
            slot(0.),
            id.with("unstage-all"),
            Glyph::Minus,
            "Unstage all",
            ready,
        )
        .then(|| Action::Bulk(files.to_vec(), false)),
        Area::Working => {
            let stage = icon(
                ui,
                slot(0.),
                id.with("stage-all"),
                Glyph::Plus,
                "Stage all",
                ready,
            );
            let discard = icon(
                ui,
                slot(1.),
                id.with("discard-all"),
                Glyph::Undo,
                "Discard all changes",
                discardable,
            );
            if stage {
                Some(Action::Bulk(files.to_vec(), true))
            } else if discard {
                Some(Action::Review(files.to_vec()))
            } else {
                None
            }
        }
        Area::Conflict => None,
    }
}

fn toggle_label(file: &File) -> Option<&'static str> {
    match file.area {
        Area::Working => Some("Stage"),
        Area::Staged => Some("Unstage"),
        Area::Conflict => None,
    }
}

/// Bruno's STATUS_LABELS, for the status letter's tooltip.
fn status_label(file: &File) -> &'static str {
    match (file.area, file.kind) {
        (Area::Conflict, _) => "Conflict",
        (_, 'A') => "Added",
        (_, 'D') => "Deleted",
        (_, 'R') => "Renamed",
        (_, '?') => "Untracked",
        _ => "Modified",
    }
}

fn file_row(
    ui: &mut Ui,
    file: &File,
    selected: bool,
    ready: bool,
    discardable: bool,
) -> Option<Action> {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    let color = match file.kind {
        '?' | 'A' => GREEN(),
        'D' | 'U' => RED(),
        _ => ACCENT(),
    };
    if selected || response.hovered() {
        let fill = if selected {
            tint(ACCENT(), 0.14)
        } else {
            LINE()
        };
        ui.painter().rect_filled(rect, 4, fill);
    }
    let code = Rect::from_center_size(rect.left_center() + vec2(11., 0.), vec2(16., 18.));
    if file.area == Area::Conflict {
        // Bruno marks conflicts with a warning triangle.
        let c = code.center();
        ui.painter().add(egui::Shape::convex_polygon(
            vec![c + vec2(0., -6.), c + vec2(6., 5.), c + vec2(-6., 5.)],
            Color32::TRANSPARENT,
            Stroke::new(1.5_f32, color),
        ));
        ui.painter()
            .vline(c.x, c.y - 2. ..=c.y + 1.5, Stroke::new(1.5_f32, color));
    } else {
        ui.painter().text(
            code.center(),
            Align2::CENTER_CENTER,
            if file.kind == '?' { 'U' } else { file.kind },
            FontId::monospace(13.),
            color,
        );
    }
    ui.interact(code, response.id.with("code"), Sense::hover())
        .on_hover_text(status_label(file));
    let buttons = match file.area {
        Area::Working => 2.,
        Area::Staged => 1.,
        Area::Conflict => 0.,
    };
    let clip = Rect::from_min_max(
        rect.min + vec2(26., 0.),
        rect.max - vec2(26. * buttons + 2., 0.),
    )
    .intersect(ui.clip_rect());
    let display = file.path.replace(['\n', '\r', '\t'], " ");
    ui.painter().with_clip_rect(clip).text(
        clip.left_center(),
        Align2::LEFT_CENTER,
        display,
        FontId::proportional(13.),
        INK(),
    );
    let slot = |n: f32| {
        Rect::from_center_size(
            rect.right_center() - vec2(13. + 26. * n, 0.),
            vec2(23., 22.),
        )
    };
    match file.area {
        Area::Working => {
            if icon(
                ui,
                slot(0.),
                response.id.with("toggle"),
                Glyph::Plus,
                "Stage",
                ready,
            ) {
                return Some(Action::Toggle(file.clone()));
            }
            if icon(
                ui,
                slot(1.),
                response.id.with("discard"),
                Glyph::Undo,
                "Discard changes",
                discardable,
            ) {
                return Some(Action::Review(vec![file.clone()]));
            }
        }
        Area::Staged => {
            if icon(
                ui,
                slot(0.),
                response.id.with("toggle"),
                Glyph::Minus,
                "Unstage",
                ready,
            ) {
                return Some(Action::Toggle(file.clone()));
            }
        }
        Area::Conflict => {}
    }
    if ready && response.on_hover_text(&file.path).clicked() {
        return Some(Action::Preview(file.clone()));
    }
    None
}
