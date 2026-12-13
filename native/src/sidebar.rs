use crate::{
    theme::*,
    workspace::{Row, Selection, Tree},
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
    filter: String,
    indices: Vec<usize>,
}

pub enum Action {
    Open(PathBuf),
    Refresh,
    New,
}

fn choice(ui: &mut Ui, label: &str, values: &[String], value: &mut Option<String>, default: &str) {
    let valid = value.as_ref().is_none_or(|s| values.contains(s));
    ui.label(
        RichText::new(label)
            .size(12.)
            .color(if valid { MUTED } else { RED }),
    );
    let selected = value.as_deref().unwrap_or(default);
    ComboBox::from_id_salt(label)
        .width(ui.available_width())
        .selected_text(selected)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, default);
            for name in values {
                ui.selectable_value(value, Some(name.clone()), name);
            }
        });
    if !valid {
        ui.colored_label(RED, "File missing");
    }
}

impl Sidebar {
    pub fn replace(&mut self, tree: Tree) {
        self.tree = tree;
        self.refilter()
    }
    fn refilter(&mut self) {
        self.indices = self.tree.visible(&self.filter, &self.closed);
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        selection: &mut Selection,
        active: Option<&Path>,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            section(ui, "COLLECTION");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("+").on_hover_text("New request").clicked() {
                    action = Some(Action::New);
                }
                if ui.small_button("Refresh").clicked() {
                    action = Some(Action::Refresh);
                }
            });
        });
        let title = root.file_name().unwrap_or_default().to_string_lossy();
        ui.add(Label::new(RichText::new(title).strong().size(16.)).truncate())
            .on_hover_text(root.display().to_string());
        ui.add_space(4.);
        if ui
            .add(
                TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter requests")
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.refilter();
        }
        ui.add_space(4.);
        let height = (ui.available_height() - 198.).max(80.);
        let mut toggle = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical()
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, 28., self.indices.len(), |ui, range| {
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
                                toggle = Some(row.path.clone());
                            } else {
                                action = Some(Action::Open(row.path.clone()));
                            }
                        }
                    }
                });
        });
        if let Some(path) = toggle {
            if !self.closed.remove(&path) {
                self.closed.insert(path);
            }
            self.refilter();
        }
        ui.separator();
        choice(
            ui,
            "Environment",
            &self.tree.environments,
            &mut selection.environment,
            "None",
        );
        choice(
            ui,
            "Dotenv",
            &self.tree.dotenv,
            &mut selection.dotenv,
            "Default (.env)",
        );
        ui.checkbox(&mut selection.modules, "Collection modules")
            .on_hover_text("Allow scripts to import JS, CommonJS and JSON inside this collection, including its node_modules, for this session.");
        action
    }
}

fn tree_row(ui: &mut Ui, row: &Row, closed: bool, active: bool, filtered: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    let painter = ui.painter_at(rect);
    if active || r.hovered() {
        painter.rect_filled(
            rect,
            4,
            if active {
                Color32::from_rgb(64, 48, 37)
            } else {
                LIFT
            },
        );
    }
    let indent = if filtered {
        0.
    } else {
        row.depth.min(8) as f32 * 12.
    };
    let p = rect.left_center() + vec2(12. + indent, 0.);
    if row.directory {
        let points = if closed {
            vec![p + vec2(-2., -4.), p + vec2(2., 0.), p + vec2(-2., 4.)]
        } else {
            vec![p + vec2(-4., -2.), p + vec2(0., 2.), p + vec2(4., -2.)]
        };
        painter.add(Shape::line(points, Stroke::new(1.5_f32, MUTED)));
    } else {
        painter.circle_stroke(
            p,
            3.,
            Stroke::new(1.4_f32, if active { ACCENT } else { GREEN }),
        );
    }
    let label = if row.directory {
        row.name.as_str()
    } else {
        row.name.rsplit_once('.').map_or(&*row.name, |(n, _)| n)
    };
    painter.text(
        p + vec2(13., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        if active { ACCENT } else { INK },
    );
    r.on_hover_text(row.path.to_string_lossy())
}
