//! Drawing Bruno's Variables sidebar: the header with its close button,
//! the "Used in request" / "All variables" tabs, one collapsible section
//! per scope with a Name / Value table, the value editors and the object
//! view.
use super::{
    cell_text, copy_text, count_rows, infer_data_type, AddScope, AddTarget, Kind, Owner, Row,
    Section,
};
use crate::theme::*;
use eframe::egui::{self, *};
use std::collections::{HashMap, HashSet};

pub const DEFAULT_WIDTH: f32 = 420.;
pub const MIN_WIDTH: f32 = 340.;
pub const MAX_WIDTH: f32 = 720.;

/// Bruno's two views.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum View {
    #[default]
    Used,
    All,
}

/// A value being edited in place.
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    pub section: String,
    pub name: String,
    pub text: String,
    pub data_type: String,
    initial: (String, String),
    focus: bool,
}

/// The value typed for an undefined variable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Define {
    pub text: String,
    /// The type chosen; otherwise inferred from the text.
    pub data_type: Option<String>,
    pub scope: Option<AddScope>,
}

/// The sidebar's own state, kept while it is closed.
#[derive(Default)]
pub struct Panel {
    pub open: bool,
    pub view: View,
    /// Collapsed sections per view, for the request or folder in view
    /// (Bruno resets them when that changes).
    collapsed: (String, HashSet<String>, HashSet<String>),
    /// Name column width as a fraction of the table, per section.
    widths: HashMap<String, f32>,
    /// Revealed secrets, for the environments in use (reset when they
    /// change).
    reveals: (String, HashSet<String>),
    /// The object row shown whole: its section key and name.
    pub object: Option<(String, String)>,
    pub editing: Option<Editing>,
    pub define: HashMap<String, Define>,
    /// The copy button last pressed, and when.
    copied: Option<(String, f64)>,
    /// A value editor of the sidebar had the keyboard last frame.
    focused: bool,
}

/// What the sidebar asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Close,
    /// Save a value where the row's variable is defined.
    Save {
        kind: Kind,
        owner: Owner,
        name: String,
        text: String,
        data_type: String,
    },
    /// Clear a value (a runtime variable is removed).
    Clear {
        kind: Kind,
        owner: Owner,
        name: String,
    },
    /// Define an undefined variable in a scope.
    Define {
        name: String,
        text: String,
        scope: AddScope,
        data_type: String,
    },
    /// Open where a section's variables are defined.
    Open(Kind, Owner),
}

/// What one frame of the sidebar shows.
pub struct Contents<'a> {
    pub all: &'a [Section],
    /// The used sections, when a request is in view.
    pub used: Option<&'a [Section]>,
    /// The request or folder in view, for the collapsed sections.
    pub context: String,
    /// The environments in use, for the revealed secrets.
    pub environments: String,
    /// Where "Add to" can put an undefined variable, in the sidebar's order.
    pub targets: &'a [AddTarget],
}

/// Bruno's `SCOPE_ICONS`.
pub fn paint_scope_icon(ui: &Ui, kind: Kind, center: Pos2, size: f32, color: Color32) {
    match kind {
        Kind::Undefined => paint_glyph(ui, Glyph::AlertCircle, center, size, color),
        Kind::Runtime => paint_glyph(ui, Glyph::Bolt, center, size, color),
        Kind::Request => Icon::Send.paint(ui, center, size, color),
        Kind::Folder => Icon::Folder.paint(ui, center, size, color),
        Kind::Environment => paint_glyph(ui, Glyph::Database, center, size, color),
        Kind::Collection => Icon::Box.paint(ui, center, size, color),
        Kind::Global => Icon::World.paint(ui, center, size, color),
        Kind::ProcessEnv => Icon::Terminal.paint(ui, center, size, color),
    }
}

fn reveal_key(section: &Section, name: &str) -> String {
    format!("{}:{:?}:{name}", section.key, section.owner)
}

impl Panel {
    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Whether the sidebar is taking typed keys, so the app's shortcuts
    /// hold back.
    pub fn typing(&self) -> bool {
        self.open && (self.editing.is_some() || self.focused)
    }

    fn collapsed(&mut self, context: &str, view: View) -> &mut HashSet<String> {
        if self.collapsed.0 != context {
            self.collapsed = (context.to_owned(), HashSet::new(), HashSet::new());
        }
        match view {
            View::Used => &mut self.collapsed.1,
            View::All => &mut self.collapsed.2,
        }
    }

    fn revealed(&mut self, environments: &str) -> &mut HashSet<String> {
        if self.reveals.0 != environments {
            self.reveals = (environments.to_owned(), HashSet::new());
        }
        &mut self.reveals.1
    }

    /// Start editing a row's value, as a click on an editable cell does.
    pub fn edit(&mut self, section: &Section, row: &Row) {
        let data_type = row.data_type.clone();
        self.editing = Some(Editing {
            section: section.key.clone(),
            name: row.name.clone(),
            text: row.raw.clone(),
            data_type: data_type.clone(),
            initial: (row.raw.clone(), data_type),
            focus: true,
        });
    }

    /// Draw the sidebar's contents; return what it asks for.
    pub fn show(&mut self, ui: &mut Ui, contents: &Contents<'_>) -> Vec<Action> {
        self.focused = false;
        let mut actions = Vec::new();
        let view = if contents.used.is_some() {
            self.view
        } else {
            View::All
        };
        // Header.
        ui.horizontal(|ui| {
            ui.set_min_height(32.);
            ui.label(RichText::new("Variables").font(bold(13.)).color(ink()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = Icon::X.button(ui, "Close");
                if close.clicked() {
                    actions.push(Action::Close);
                }
            });
        });
        rule(ui, ui.min_rect());
        ui.add_space(4.);
        // Tabs.
        let sections: &[Section] = match (view, contents.used) {
            (View::Used, Some(used)) => used,
            _ => contents.all,
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.;
            if let Some(used) = contents.used {
                let tab = tab_marked(
                    ui,
                    "Used in request",
                    view == View::Used,
                    Mark::Count(count_rows(used)),
                );
                if tab.clicked() && self.view != View::Used {
                    self.view = View::Used;
                    self.object = None;
                }
            }
            let tab = tab_marked(
                ui,
                "All variables",
                view == View::All,
                Mark::Count(count_rows(contents.all)),
            );
            if tab.clicked() && view != View::All {
                self.view = View::All;
                self.object = None;
            }
        });
        ui.add_space(6.);
        // The object view covers the list while its row is still there.
        if let Some((key, name)) = self.object.clone() {
            let found = sections.iter().find(|s| s.key == key).and_then(|s| {
                let row = s.rows.iter().find(|r| r.name == name)?;
                Some((s, row))
            });
            let revealed = found.is_some_and(|(s, r)| {
                !r.secret
                    || self
                        .revealed(&contents.environments)
                        .contains(&reveal_key(s, &r.name))
            });
            match found {
                Some((section, row)) if row.is_object() && revealed => {
                    if self.object_view(ui, section, row) {
                        self.object = None;
                    }
                    return actions;
                }
                _ => self.object = None,
            }
        }
        if sections.is_empty() {
            ui.add_space(24.);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(match view {
                        View::Used => "This request does not use any variables",
                        View::All => "No variables available",
                    })
                    .color(muted()),
                );
            });
            return actions;
        }
        ScrollArea::vertical()
            .id_salt(("variables-sidebar", view == View::Used))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for section in sections {
                    ui.push_id(&section.key, |ui| {
                        self.section(ui, section, view, contents, &mut actions);
                    });
                }
            });
        actions
    }

    fn section(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        view: View,
        contents: &Contents<'_>,
        actions: &mut Vec<Action>,
    ) {
        let expanded = !self
            .collapsed(&contents.context, view)
            .contains(&section.key);
        let title = section.title();
        let danger = section.kind == Kind::Undefined;
        let (rect, header) =
            ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
        if header.hovered() {
            ui.painter().rect_filled(rect, 4, lift());
        }
        let color = if danger { red() } else { ink() };
        paint_scope_icon(
            ui,
            section.kind,
            rect.left_center() + vec2(10., 0.),
            14.,
            color,
        );
        let font = FontId::proportional(12.5);
        let galley = ui
            .painter()
            .layout_no_wrap(title.to_owned(), font.clone(), color);
        let title_rect = Rect::from_min_size(
            rect.left_center() + vec2(22., -galley.size().y / 2.),
            galley.size(),
        );
        let mut toggled = header.clicked();
        if section.kind.navigable() {
            let link = ui
                .interact(title_rect, ui.id().with("title"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("Open {title}"));
            if link.hovered() {
                ui.painter().hline(
                    title_rect.x_range(),
                    title_rect.bottom(),
                    Stroke::new(1_f32, color),
                );
            }
            if link.clicked() {
                toggled = false;
                actions.push(Action::Open(section.kind, section.owner.clone()));
            }
        }
        ui.painter().galley(title_rect.min, galley, color);
        let mut x = title_rect.right() + 8.;
        let count = ui.painter().text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            section.rows.len().to_string(),
            FontId::proportional(11.),
            muted(),
        );
        x = count.right() + 8.;
        if let Some(pill) = &section.pill {
            let tint = env_color(pill.color.as_deref());
            let text_color = tint.unwrap_or(muted());
            let galley = ui.painter().layout_no_wrap(
                pill.label.clone(),
                FontId::proportional(11.),
                text_color,
            );
            let width = galley.size().x.min(140.) + 12.;
            let pill_rect = Rect::from_min_size(pos2(x, rect.center().y - 9.), vec2(width, 18.));
            ui.painter().rect_filled(
                pill_rect,
                9,
                tint.map_or(lift(), |c| c.gamma_multiply(0.15)),
            );
            ui.painter_at(pill_rect.shrink2(vec2(6., 0.))).galley(
                pos2(
                    pill_rect.left() + 6.,
                    pill_rect.center().y - galley.size().y / 2.,
                ),
                galley,
                text_color,
            );
        }
        let chevron = rect.right_center() - vec2(12., 0.);
        let chevron_hit = ui
            .interact(
                Rect::from_center_size(chevron, vec2(20., 20.)),
                ui.id().with("chevron"),
                Sense::click(),
            )
            .on_hover_text(format!(
                "{} {title}",
                if expanded { "Collapse" } else { "Expand" }
            ));
        if chevron_hit.clicked() {
            toggled = true;
        }
        if expanded {
            Icon::ChevronDown.paint(ui, chevron, 12., muted());
        } else {
            Icon::ChevronRight.paint(ui, chevron, 12., muted());
        }
        header.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, title));
        if toggled {
            let set = self.collapsed(&contents.context, view);
            if !set.remove(&section.key) {
                set.insert(section.key.clone());
            }
        }
        if expanded {
            self.table(ui, section, contents, actions);
        }
        ui.add_space(6.);
    }

    fn table(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        contents: &Contents<'_>,
        actions: &mut Vec<Action>,
    ) {
        let width = ui.available_width();
        let fraction = *self.widths.get(&section.key).unwrap_or(&0.4);
        let name_width = (width * fraction).clamp(60., width - 120.);
        // Column header with a draggable border.
        let (head, _) = ui.allocate_exact_size(vec2(width, 22.), Sense::hover());
        ui.painter().text(
            head.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            "Name",
            FontId::proportional(11.),
            muted(),
        );
        ui.painter().text(
            pos2(head.left() + name_width + 8., head.center().y),
            Align2::LEFT_CENTER,
            "Value",
            FontId::proportional(11.),
            muted(),
        );
        let border = Rect::from_center_size(
            pos2(head.left() + name_width, head.center().y),
            vec2(6., head.height()),
        );
        let drag = ui
            .interact(border, ui.id().with("resize"), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeColumn);
        ui.painter().vline(
            head.left() + name_width,
            head.y_range(),
            Stroke::new(1_f32, if drag.hovered() { accent() } else { edge() }),
        );
        if drag.dragged() {
            let next = ((name_width + drag.drag_delta().x) / width).clamp(0.15, 0.8);
            self.widths.insert(section.key.clone(), next);
        }
        rule(ui, head);
        for row in &section.rows {
            ui.push_id(&row.name, |ui| {
                self.row(ui, section, row, name_width, contents, actions);
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        row: &Row,
        name_width: f32,
        contents: &Contents<'_>,
        actions: &mut Vec<Action>,
    ) {
        let width = ui.available_width();
        let top = ui.cursor().top();
        let editing = self
            .editing
            .as_ref()
            .is_some_and(|e| e.section == section.key && e.name == row.name);
        ui.horizontal(|ui| {
            ui.set_min_height(26.);
            let (name_rect, name) = ui.allocate_exact_size(vec2(name_width, 26.), Sense::hover());
            ui.painter_at(name_rect.shrink2(vec2(8., 0.))).text(
                name_rect.left_center() + vec2(8., 0.),
                Align2::LEFT_CENTER,
                &row.name,
                FontId::monospace(12.),
                ink(),
            );
            name.on_hover_text(&row.name);
            ui.add_space(4.);
            let value_width = width - name_width - 8.;
            if section.kind == Kind::Undefined {
                self.define_cell(ui, row, value_width, contents, actions);
            } else if editing {
                self.edit_cell(ui, section, row, value_width, actions);
            } else {
                self.value_cell(ui, section, row, value_width, contents, actions);
            }
        });
        let bottom = ui.cursor().top();
        ui.painter().hline(
            ui.min_rect().x_range(),
            bottom - 1.,
            Stroke::new(1_f32, edge().gamma_multiply(0.6)),
        );
        let _ = top;
    }

    fn value_cell(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        row: &Row,
        width: f32,
        contents: &Contents<'_>,
        actions: &mut Vec<Action>,
    ) {
        let key = reveal_key(section, &row.name);
        let revealed = self.revealed(&contents.environments).contains(&key);
        let masked = row.secret && !revealed;
        let editable = section.editable() && !row.read_only && !row.no_value;
        let mut buttons = 1; // copy
        if row.is_object() && !masked {
            buttons += 1;
        }
        if row.secret {
            buttons += 1;
        }
        if editable {
            buttons += 1;
        }
        let actions_width = buttons as f32 * 24.;
        let text_width = (width - actions_width).max(40.);
        let text = if row.no_value && !masked {
            String::new()
        } else {
            cell_text(row, masked)
        };
        let first_line = text.lines().next().unwrap_or_default().to_owned();
        let (rect, cell) = ui.allocate_exact_size(
            vec2(text_width, 26.),
            if editable {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if editable && cell.hovered() {
            ui.painter().rect_filled(rect, 3, lift());
        }
        ui.painter_at(rect.shrink2(vec2(4., 0.))).text(
            rect.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            &first_line,
            FontId::monospace(12.),
            if masked { muted() } else { ink() },
        );
        if editable {
            cell.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, format!("Edit {}", row.name))
            });
            if cell.clicked() {
                self.edit(section, row);
            }
        } else if !masked && !first_line.is_empty() {
            cell.on_hover_text(&text);
        }
        if row.is_object() && !masked && glyph_button(ui, Glyph::ArrowsDiagonal, "Expand").clicked()
        {
            self.object = Some((section.key.clone(), row.name.clone()));
        }
        if row.secret {
            let tip = if revealed { "Hide value" } else { "Show value" };
            let (r, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(r, 4, edge());
            }
            paint_eye(
                ui,
                r.center(),
                14.,
                if response.hovered() { ink() } else { muted() },
                !revealed,
            );
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
            if response.on_hover_text(tip).clicked() {
                let set = self.revealed(&contents.environments);
                if !set.remove(&key) {
                    set.insert(key.clone());
                }
            }
        }
        let now = ui.input(|i| i.time);
        let copied = self
            .copied
            .as_ref()
            .is_some_and(|(k, at)| *k == key && now - at < 1.2);
        if glyph_button(
            ui,
            if copied {
                Glyph::CircleCheck
            } else {
                Glyph::Copy
            },
            "Copy value",
        )
        .clicked()
        {
            ui.ctx().copy_text(copy_text(row));
            self.copied = Some((key.clone(), now));
        }
        if copied {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        if editable && Icon::X.button(ui, "Clear value").clicked() {
            actions.push(Action::Clear {
                kind: section.kind,
                owner: section.owner.clone(),
                name: row.name.clone(),
            });
        }
    }

    fn edit_cell(
        &mut self,
        ui: &mut Ui,
        section: &Section,
        row: &Row,
        width: f32,
        actions: &mut Vec<Action>,
    ) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let id = ui.id().with("value-editor");
        let output = TextEdit::multiline(&mut editing.text)
            .id(id)
            .font(FontId::monospace(12.))
            .desired_rows(1)
            .desired_width(width - 90.)
            .show(ui);
        let response = output.response;
        if std::mem::take(&mut editing.focus) {
            response.request_focus();
            let end = editing.text.chars().count();
            let mut state = output.state;
            state
                .cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(end))));
            state.store(ui.ctx(), id);
        }
        let mut kind = editing.data_type.clone();
        ComboBox::from_id_salt(ui.id().with("type"))
            .width(70.)
            .selected_text(&kind)
            .show_ui(ui, |ui| {
                for name in bruno_files::DATA_TYPES {
                    ui.selectable_value(&mut kind, (*name).to_owned(), name.to_string());
                }
            });
        if kind != editing.data_type {
            editing.data_type = kind;
            editing.focus = true;
        }
        // The editor gives up its focus on Esc in the same pass, so a lost
        // focus with Esc down is a cancel, not a commit.
        let escape = (response.has_focus() || response.lost_focus())
            && ui.input(|i| i.key_pressed(Key::Escape));
        let save =
            response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        // A click elsewhere commits, as Bruno's useOnClickOutside does; a
        // click on the type menu does not.
        let menu_open = egui::Popup::is_any_open(ui.ctx());
        let outside = ui.input(|i| i.pointer.any_pressed())
            && !response.hovered()
            && !menu_open
            && !editing.focus;
        if escape {
            self.editing = None;
            return;
        }
        if save || outside || (response.lost_focus() && !menu_open && !editing.focus) {
            let editing = self.editing.take().expect("editing");
            if (editing.text.clone(), editing.data_type.clone()) != editing.initial {
                actions.push(Action::Save {
                    kind: section.kind,
                    owner: section.owner.clone(),
                    name: row.name.clone(),
                    text: editing.text,
                    data_type: editing.data_type,
                });
            }
        }
    }

    fn define_cell(
        &mut self,
        ui: &mut Ui,
        row: &Row,
        width: f32,
        contents: &Contents<'_>,
        actions: &mut Vec<Action>,
    ) {
        let define = self.define.entry(row.name.clone()).or_default();
        let id = ui.id().with("define");
        let response = ui.add(
            TextEdit::singleline(&mut define.text)
                .id(id)
                .hint_text("Value")
                .font(FontId::monospace(12.))
                .desired_width(width - 110.),
        );
        let inferred = infer_data_type(&define.text).to_owned();
        let mut kind = define.data_type.clone().unwrap_or(inferred);
        let before = kind.clone();
        ComboBox::from_id_salt(ui.id().with("define-type"))
            .width(60.)
            .selected_text(&kind)
            .show_ui(ui, |ui| {
                for name in bruno_files::DATA_TYPES {
                    ui.selectable_value(&mut kind, (*name).to_owned(), name.to_string());
                }
            });
        if kind != before {
            define.data_type = Some(kind.clone());
        }
        let chosen = define
            .scope
            .and_then(|s| contents.targets.iter().find(|t| t.scope == s))
            .filter(|t| t.enabled)
            .or_else(|| contents.targets.iter().find(|t| t.enabled))
            .cloned();
        let tip = chosen
            .as_ref()
            .map_or("Choose where to add it".to_owned(), |t| {
                format!("Add to {}", t.label)
            });
        let (r, trigger) = ui.allocate_exact_size(vec2(34., 22.), Sense::click());
        if trigger.hovered() {
            ui.painter().rect_filled(r, 4, edge());
        }
        if let Some(target) = &chosen {
            paint_scope_icon(
                ui,
                target.scope.kind(),
                r.center() - vec2(6., 0.),
                13.,
                muted(),
            );
        }
        Icon::ChevronDown.paint(ui, r.center() + vec2(9., 0.), 10., muted());
        trigger.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &tip));
        let trigger = trigger.on_hover_text(&tip);
        let mut picked = None;
        Popup::menu(&trigger).width(240.).show(|ui| {
            ui.label(RichText::new("Add to").size(11.).color(muted()));
            for target in contents.targets {
                let selected = chosen.as_ref().is_some_and(|c| c.scope == target.scope);
                let item =
                    ui.add_enabled(target.enabled, Button::selectable(selected, &target.label));
                if item.clicked() {
                    picked = Some(target.scope);
                }
            }
        });
        if let Some(scope) = picked {
            define.scope = Some(scope);
            response.request_focus();
        }
        let focused = response.has_focus();
        if focused && ui.input(|i| i.key_pressed(Key::Escape)) {
            define.text.clear();
            define.data_type = None;
            response.surrender_focus();
            return;
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let save =
            response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        let ready = !define.text.trim().is_empty();
        self.focused |= focused;
        if (enter || save) && ready {
            if let Some(target) = chosen {
                let define = self.define.remove(&row.name).unwrap_or_default();
                actions.push(Action::Define {
                    name: row.name.clone(),
                    text: define.text,
                    scope: target.scope,
                    data_type: kind,
                });
            }
        }
    }

    /// Bruno's ObjectView; true when Back is pressed.
    fn object_view(&mut self, ui: &mut Ui, section: &Section, row: &Row) -> bool {
        let mut back = false;
        ui.horizontal(|ui| {
            if glyph_button(ui, Glyph::ChevronLeft, "Back").clicked() {
                back = true;
            }
            let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
            paint_scope_icon(ui, section.kind, r.center(), 14., ink());
            ui.label(RichText::new(section.title()).size(12.));
            if let Some(pill) = &section.pill {
                ui.label(
                    RichText::new(&pill.label)
                        .size(11.)
                        .color(env_color(pill.color.as_deref()).unwrap_or(muted())),
                );
            }
            Icon::ChevronRight.paint(ui, ui.cursor().left_center() + vec2(6., 0.), 11., muted());
            ui.add_space(14.);
            ui.label(RichText::new(&row.name).monospace().size(12.));
        });
        ui.add_space(6.);
        let text = copy_text(row);
        let key = format!("object:{}:{}", section.key, row.name);
        let now = ui.input(|i| i.time);
        let copied = self
            .copied
            .as_ref()
            .is_some_and(|(k, at)| *k == key && now - at < 1.2);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if glyph_button(
                    ui,
                    if copied {
                        Glyph::CircleCheck
                    } else {
                        Glyph::Copy
                    },
                    "Copy value",
                )
                .clicked()
                {
                    ui.ctx().copy_text(text.clone());
                    self.copied = Some((key.clone(), now));
                }
            });
        });
        ScrollArea::vertical()
            .id_salt("variables-object-view")
            .show(ui, |ui| {
                crate::codeedit::view(ui, &text, crate::codeedit::Mode::Json)
            });
        back
    }
}
