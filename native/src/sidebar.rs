use crate::{
    theme::*,
    workspace::{Row, Tree},
};
use eframe::egui::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Sidebar {
    pub tree: Tree,
    closed: HashSet<PathBuf>,
    collapsed: bool,
    filter: String,
    searching: bool,
    focus: bool,
    indices: Vec<usize>,
}

pub enum Action {
    Open(PathBuf),
    Refresh,
    New,
    Choose,
}

impl Sidebar {
    pub fn replace(&mut self, tree: Tree) {
        self.tree = tree;
        self.refilter()
    }
    fn refilter(&mut self) {
        self.indices = self.tree.visible(&self.filter, &self.closed);
    }
    pub fn search(&mut self) {
        self.searching = true;
        self.focus = true;
    }
    fn clear_search(&mut self) {
        self.searching = false;
        self.filter.clear();
        self.refilter();
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        root: Option<&Path>,
        active: Option<&Path>,
    ) -> Option<Action> {
        let mut action = None;
        ui.spacing_mut().item_spacing = vec2(2., 0.);
        let bar = ui.horizontal(|ui| {
            ui.set_height(29.);
            ui.add_space(11.);
            let pos = ui.allocate_space(vec2(15., 15.)).1.center();
            Icon::Box.paint(ui, pos, 15., MUTED);
            ui.add_space(5.);
            ui.label(RichText::new("Collections").font(bold(12.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(5.);
                let more = Icon::Dots.button(ui, "Collection actions");
                Popup::menu(&more).show(|ui| {
                    if ui.button("Open collection…").clicked() {
                        action = Some(Action::Choose);
                    }
                    if root.is_some() && ui.button("Refresh").clicked() {
                        action = Some(Action::Refresh);
                    }
                });
                if Icon::FolderPlus.button(ui, "Open collection").clicked() {
                    action = Some(Action::Choose);
                }
                if Icon::Plus.button(ui, "New request").clicked() {
                    action = Some(Action::New);
                }
                if Icon::Search.button(ui, "Search requests").clicked() {
                    if self.searching {
                        self.clear_search()
                    } else {
                        self.search()
                    }
                }
            });
        });
        rule(ui, bar.response.rect);
        ui.add_space(8.);
        let Some(root) = root else {
            ui.vertical_centered(|ui| {
                if ui.button("Open collection").clicked() {
                    action = Some(Action::Choose);
                }
            });
            return action;
        };
        if self.searching {
            ui.horizontal(|ui| {
                ui.add_space(8.);
                let input = ui.add(
                    TextEdit::singleline(&mut self.filter)
                        .desired_width(ui.available_width() - 40.)
                        .hint_text("Search requests"),
                );
                if std::mem::take(&mut self.focus) {
                    input.request_focus();
                }
                if input.changed() {
                    self.refilter();
                }
                if Icon::X.button(ui, "Close search").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.clear_search();
                }
            });
            ui.add_space(6.);
        }
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
        if r.clicked() {
            self.collapsed = !self.collapsed;
        }
        if r.hovered() {
            ui.painter().rect_filled(rect, 0, EDGE);
        }
        let p = rect.left_center();
        let arrow = if self.collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        arrow.paint(ui, p + vec2(16., 0.), 14., MUTED);
        ui.painter_at(rect).text(
            p + vec2(28., 0.),
            Align2::LEFT_CENTER,
            &self.tree.title,
            FontId::proportional(13.),
            INK,
        );
        r.on_hover_text(root.display().to_string());
        if self.collapsed && self.filter.is_empty() {
            return action;
        }
        let mut toggle = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 25., self.indices.len(), |ui, range| {
                for idx in range {
                    let row = &self.tree.rows[self.indices[idx]];
                    if tree_row(
                        ui,
                        row,
                        self.closed.contains(&row.path),
                        active == Some(&row.path),
                        !self.filter.is_empty(),
                    )
                    .clicked()
                    {
                        if row.directory {
                            toggle = Some(row.path.clone())
                        } else {
                            action = Some(Action::Open(row.path.clone()))
                        }
                    }
                }
            });
        if let Some(path) = toggle {
            if !self.closed.remove(&path) {
                self.closed.insert(path);
            }
            self.refilter();
        }
        action
    }
}

fn tree_row(ui: &mut Ui, row: &Row, closed: bool, active: bool, filtered: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 25.), Sense::click());
    let painter = ui.painter_at(rect);
    if active || r.hovered() {
        painter.rect_filled(
            rect,
            0,
            if active {
                Color32::from_gray(234)
            } else {
                LIFT
            },
        );
    }
    let depth = if filtered { 0 } else { row.depth.min(8) };
    for level in 0..=depth {
        painter.vline(
            rect.left() + 18. + level as f32 * 16.,
            rect.y_range(),
            Stroke::new(1_f32, EDGE),
        );
    }
    let p = rect.left_center() + vec2(30. + depth as f32 * 16., 0.);
    let offset = if row.directory {
        let arrow = if closed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        arrow.paint(ui, p, 13., MUTED);
        Icon::Folder.paint(ui, p + vec2(17., 0.), 15., MUTED);
        30.
    } else {
        let method = match row.method.as_str() {
            "DELETE" => "DEL",
            "OPTIONS" => "OPT",
            "PATCH" => "PATCH",
            other => other,
        };
        painter.text(
            p,
            Align2::LEFT_CENTER,
            method,
            FontId::proportional(10.5),
            method_color(&row.method),
        );
        if method.len() > 4 {
            43.
        } else {
            35.
        }
    };
    painter.text(
        p + vec2(offset, 0.),
        Align2::LEFT_CENTER,
        &row.title,
        FontId::proportional(13.),
        INK,
    );
    r.on_hover_text(row.path.to_string_lossy())
}
