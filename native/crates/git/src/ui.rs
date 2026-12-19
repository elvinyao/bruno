use egui::{
    vec2, Align, Align2, Button, Color32, FontId, Label, Layout, Rect, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Ui, UiBuilder,
};

use crate::{
    git::Action,
    status::{Area, File, Status},
    GitPanel,
};

mod controls;
mod manager;
pub(super) use manager::Manager;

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
                        caption(ui, &format!("{counts}    {remote}"));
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
                    Err(text) => (RED(), text),
                };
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
            let text = if busy {
                "Reading repository…"
            } else {
                "Git unavailable"
            };
            body.painter().text(
                content.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(15.),
                MUTED(),
            );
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
        ScrollArea::vertical()
            .id_salt("commit-message")
            .max_height(80.)
            .show(ui, |ui| {
                ui.add_enabled(
                    ready,
                    TextEdit::multiline(&mut self.message)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .hint_text("Commit message")
                        .char_limit(8192),
                );
            });
        let guard = status.commit_guard();
        let can_commit = ready && guard.is_none() && !self.message.trim().is_empty();
        let button = Button::new(RichText::new("Commit staged").strong().color(BG()))
            .fill(if can_commit { ACCENT() } else { MUTED() })
            .min_size(vec2(ui.available_width(), 27.));
        if ui.add_enabled(can_commit, button).clicked() {
            action = Some(Action::Commit(self.message.clone()));
        }
        if status.outside > 0 {
            ui.colored_label(
                ACCENT(),
                format!("{} staged outside this collection", status.outside),
            );
        }
        if status.operation || status.conflicts > 0 {
            ui.colored_label(RED(), guard.unwrap_or_default());
        }
        ui.add_space(4.);
        ui.separator();
        if status.files.is_empty() {
            ui.add_space(10.);
            caption(ui, "No collection changes");
            return action;
        }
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
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                        ui.painter().text(
                            rect.left_center(),
                            Align2::LEFT_CENTER,
                            format!("{}   {}", area.label(), files.len()),
                            FontId::proportional(12.),
                            MUTED(),
                        );
                    }
                    offset += 1;
                    let from = visible.start.saturating_sub(offset).min(files.len());
                    let to = visible.end.saturating_sub(offset).min(files.len());
                    for file in &files[from..to] {
                        if let Some(cmd) = file_row(ui, file, selected == Some(file), ready) {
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
                "Select a file to inspect changes",
                FontId::proportional(14.),
                MUTED(),
            );
            return None;
        };
        let mut back = false;
        ui.horizontal(|ui| {
            if compact && ui.add_enabled(ready, Button::new("Back")).clicked() {
                back = true;
            }
            if let Some(label) = toggle_label(file) {
                if ui.add_enabled(ready, Button::new(label)).clicked() {
                    action = Some(Action::Toggle(file.clone()));
                }
            }
            if let Some(reviewed) = &self.reviewed {
                if ui
                    .add_enabled(ready && !self.has_drafts, Button::new("Discard…"))
                    .on_disabled_hover_text("Save or discard editor drafts first.")
                    .clicked()
                {
                    action = Some(Action::Discard(reviewed.clone()));
                }
            }
            caption(ui, file.area.label());
            ui.add(Label::new(RichText::new(&file.path).strong()).truncate())
                .on_hover_text(&file.path);
        });
        ui.add_space(6.);
        ui.separator();
        if back {
            self.selection = None;
            self.conflict = None;
            self.preview = Ok(Vec::new());
            return None;
        }
        if let Some(conflict) = self.conflict.clone() {
            return self.resolution(ui, conflict);
        }
        match &self.preview {
            Err(reason) => {
                ui.colored_label(RED(), *reason);
            }
            Ok(lines) if lines.is_empty() => caption(ui, "No text changes"),
            Ok(lines) => {
                ui.spacing_mut().item_spacing.y = 0.;
                ScrollArea::both()
                    .id_salt((&file.path, file.area.label()))
                    .auto_shrink([false, false])
                    .show_rows(ui, 20., lines.len(), |ui, range| {
                        for line in &lines[range] {
                            let (fg, bg) = if line.starts_with("+++")
                                || line.starts_with("---")
                                || line.starts_with("diff ")
                                || line.starts_with("index ")
                            {
                                (MUTED(), BG())
                            } else if line.starts_with('+') {
                                (GREEN(), tint(GREEN(), 0.12))
                            } else if line.starts_with('-') {
                                (RED(), tint(RED(), 0.1))
                            } else if line.starts_with("@@") {
                                (colors().blue, tint(colors().blue, 0.1))
                            } else {
                                (INK(), BG())
                            };
                            let galley = ui.painter().layout_no_wrap(
                                line.clone(),
                                FontId::monospace(12.5),
                                fg,
                            );
                            let width = ui.available_width().max(galley.size().x + 18.);
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(width, 20.), Sense::hover());
                            ui.painter().rect_filled(rect, 0, bg);
                            ui.painter().galley(
                                rect.left_center() + vec2(8., -galley.size().y / 2.),
                                galley,
                                fg,
                            );
                        }
                    });
            }
        }
        action
    }
}

fn toggle_label(file: &File) -> Option<&'static str> {
    match file.area {
        Area::Working => Some("Stage"),
        Area::Staged => Some("Unstage"),
        Area::Conflict => None,
    }
}

fn file_row(ui: &mut Ui, file: &File, selected: bool, ready: bool) -> Option<Action> {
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
    ui.painter().text(
        rect.left_center() + vec2(7., 0.),
        Align2::LEFT_CENTER,
        file.kind,
        FontId::monospace(13.),
        color,
    );
    let clip = rect.shrink2(vec2(26., 0.)).intersect(ui.clip_rect());
    let display = file.path.replace(['\n', '\r', '\t'], " ");
    ui.painter().with_clip_rect(clip).text(
        clip.left_center(),
        Align2::LEFT_CENTER,
        display,
        FontId::proportional(13.),
        INK(),
    );
    if let Some(label) = toggle_label(file) {
        let button = Rect::from_center_size(rect.right_center() - vec2(13., 0.), vec2(23., 22.));
        let toggle = ui
            .interact(button, response.id.with("toggle"), Sense::click())
            .on_hover_text(label);
        let center = button.center();
        let stroke = Stroke::new(1.5_f32, if toggle.hovered() { ACCENT() } else { MUTED() });
        ui.painter()
            .hline(center.x - 5. ..=center.x + 5., center.y, stroke);
        if file.area == Area::Working {
            ui.painter()
                .vline(center.x, center.y - 5. ..=center.y + 5., stroke);
        }
        if ready && toggle.clicked() {
            return Some(Action::Toggle(file.clone()));
        }
    }
    if ready && response.on_hover_text(&file.path).clicked() {
        return Some(Action::Preview(file.clone()));
    }
    None
}
