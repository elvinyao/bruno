//! The details pane of the collection's Environments settings: the header
//! with color, inheritance, Save All, Rename, Copy and Delete, the
//! Variables and Secrets tabs with search, and the variables table.
use crate::{
    envmodel::{self, Sort},
    theme::*,
    toast::Toasts,
};
use bruno_files::{EnvironmentDocument, Field};
use eframe::egui::{self, *};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Tab {
    #[default]
    Variables,
    Secrets,
}

/// What the details pane asks the settings page to do.
#[derive(Debug, PartialEq)]
pub(super) enum Request {
    /// Start creating an environment in the list.
    Create,
    Copy(String),
    Delete(Vec<String>),
    /// View another environment, such as an inherited row's source.
    Open(String),
    /// Open the import modal.
    Import,
}

#[derive(Default)]
pub(super) struct Outcome {
    /// A file was written; the session may need a reset.
    pub wrote: bool,
    pub renamed: Option<(String, String)>,
    pub color: Option<(String, Option<String>)>,
    pub request: Option<Request>,
}

#[derive(Default)]
pub(super) struct Editor {
    root: PathBuf,
    filename: Option<String>,
    pub(super) doc: Option<EnvironmentDocument>,
    candidates: Vec<String>,
    parents: BTreeMap<String, Option<String>>,
    error: Option<String>,
    /// Changes the widget ids of the rows after a removal or reload.
    pub(super) revision: u64,
    renaming: Option<String>,
    rename_error: Option<String>,
    rename_focus: bool,
    pub(super) tab: Tab,
    search_open: bool,
    search_focus: bool,
    pub(super) search: String,
    /// Rows edited during a search stay visible until the query changes.
    pub(super) pinned: (String, HashSet<usize>),
    sorts: HashMap<(String, Tab), Sort>,
    /// The order taken when a sort was chosen; later rows are appended.
    pub(super) sort_order: Option<(Sort, Vec<usize>)>,
    /// Name and value column widths as fractions, per tab.
    pub(super) widths: HashMap<Tab, [f32; 2]>,
    /// Inherited and own sections folded.
    pub(super) collapsed: [bool; 2],
    pub(super) blank: Field,
    custom: (String, u8),
    /// Rows a sensitive field sends while they are plain, and the scope
    /// the table belongs to (`environment` or `global`), set by the app
    /// before each frame (B20).
    pub(super) sensitive: (HashSet<String>, &'static str),
}

impl Editor {
    pub(super) fn can_browse(&self) -> bool {
        !self.dirty()
    }

    /// Reread from disk on the next frame unless there is a draft.
    pub(super) fn refresh(&mut self) {
        if self.can_browse() {
            self.filename = None;
            self.doc = None;
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(EnvironmentDocument::is_dirty)
    }

    pub(super) fn viewing(&self) -> Option<&str> {
        self.filename.as_deref()
    }

    fn load(&mut self, selected: &Option<String>) {
        self.error = None;
        self.renaming = None;
        self.rename_error = None;
        self.filename.clone_from(selected);
        self.pinned = Default::default();
        self.sort_order = None;
        self.blank = Field::default();
        self.revision += 1;
        self.doc =
            selected
                .as_ref()
                .and_then(|name| match EnvironmentDocument::open(&self.root, name) {
                    Ok(doc) => Some(doc),
                    Err(err) => {
                        self.error = Some(err.to_string());
                        None
                    }
                });
        self.custom = envmodel::custom_color(self.doc.as_ref().and_then(|d| d.color()));
        self.refresh_candidates();
    }

    fn refresh_candidates(&mut self) {
        self.candidates.clear();
        self.parents.clear();
        if let Some(doc) = &self.doc {
            match doc
                .parent_candidates()
                .and_then(|names| Ok((names, doc.sibling_parents()?)))
            {
                Ok((names, parents)) => {
                    self.candidates = names;
                    self.parents = parents;
                }
                Err(err) => self.error = Some(err.to_string()),
            }
        }
    }

    /// Why `file` cannot be renamed now: the open draft inherits from it,
    /// and the rename would rewrite that draft's file under it.
    pub(super) fn rename_blocker(&self, root: &Path, file: &str) -> Option<String> {
        let doc = self.doc.as_ref().filter(|doc| doc.is_dirty())?;
        let viewing = self.filename.as_deref()?;
        let same_format = Path::new(viewing).extension() == Path::new(file).extension();
        (self.root == root
            && viewing != file
            && same_format
            && doc.parent_name() == Some(envmodel::stem(file)))
        .then(|| {
            format!(
                "Save or discard the changes to {} before renaming the environment it inherits from",
                envmodel::stem(viewing)
            )
        })
    }

    /// Rename `file` to `name`, keeping the draft when it is the open one.
    /// Returns the new file name and the children whose `extends` still
    /// names the old environment.
    pub(super) fn rename(
        &mut self,
        root: &Path,
        file: &str,
        name: &str,
    ) -> anyhow::Result<(String, Vec<String>)> {
        if let Some(blocker) = self.rename_blocker(root, file) {
            anyhow::bail!(blocker);
        }
        let ext = Path::new(file)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bru");
        let target = format!("{name}.{ext}");
        if self.filename.as_deref() == Some(file) && self.root == root {
            if let Some(doc) = &mut self.doc {
                let failed = doc.rename(name)?;
                self.filename = Some(target.clone());
                self.refresh_candidates();
                return Ok((target, failed));
            }
        }
        let failed = EnvironmentDocument::open(root, file)?.rename(name)?;
        if self.can_browse() {
            self.refresh();
        } else {
            // A child's parent name changed on disk.
            self.refresh_candidates();
        }
        Ok((target, failed))
    }

    /// The table's Save: check names, then write the whole file.
    pub(super) fn save(&mut self, toasts: &mut Toasts) -> bool {
        let Some(doc) = &mut self.doc else {
            return false;
        };
        if !doc.is_dirty() {
            toasts.error("No changes to save");
            return false;
        }
        if doc
            .variables()
            .any(|f| envmodel::variable_name_error(&f.name).is_some())
        {
            toasts.error("Please fix validation errors before saving");
            return false;
        }
        match doc.save() {
            Ok(()) => {
                toasts.success("Changes saved successfully");
                self.error = None;
                self.revision += 1;
                self.refresh_candidates();
                true
            }
            Err(err) => {
                toasts.error("An error occurred while saving the changes");
                self.error = Some(err.to_string());
                false
            }
        }
    }

    /// Discard the draft and show the saved file.
    pub(super) fn reset(&mut self) {
        let file = self.filename.clone();
        self.load(&file);
    }

    fn sort_key(&self) -> (String, Tab) {
        (self.filename.clone().unwrap_or_default(), self.tab)
    }

    pub(super) fn sort(&self) -> Sort {
        self.sorts
            .get(&self.sort_key())
            .copied()
            .unwrap_or_default()
    }

    pub(super) fn cycle_sort(&mut self) {
        let next = self.sort().next();
        self.sorts.insert(self.sort_key(), next);
        self.sort_order = None;
    }

    /// Call beside the collection environment list. `viewed` is the file
    /// shown; `files` every environment file of the collection.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        viewed: &Option<String>,
        files: &[String],
        colors: &HashMap<String, String>,
        toasts: &mut Toasts,
    ) -> Outcome {
        if self.root != root {
            *self = Self {
                root: root.to_owned(),
                ..Default::default()
            };
        }
        if !self.dirty() && self.filename != *viewed {
            self.load(viewed);
        }
        let mut outcome = Outcome::default();
        if self.filename.is_none() || self.doc.is_none() {
            if files.is_empty() {
                empty_state(ui, &mut outcome);
            }
            if let Some(error) = &self.error {
                ui.colored_label(red(), error);
            }
            return outcome;
        }
        self.header(ui, files, colors, toasts, &mut outcome);
        if let Some(doc) = &self.doc {
            let name = doc.name().to_owned();
            if let Some(warning) =
                envmodel::inheritance_warning(&name, doc.parent_name(), &self.parents)
            {
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                    Icon::AlertTriangle.paint(ui, rect.center(), 15., accent());
                    ui.label(RichText::new(warning).color(accent()));
                });
            }
        }
        ui.add_space(8.);
        self.tabs(ui);
        ui.add_space(6.);
        if super::env_table::show(self, ui, &mut outcome) {
            outcome.wrote |= self.save(toasts);
        }
        if ui.input_mut(|i| crate::prefs::keymap::consume(i, "save")) {
            outcome.wrote |= self.save(toasts);
        }
        if let Some(message) = &self.error {
            ui.colored_label(red(), message);
        }
        outcome
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        files: &[String],
        colors: &HashMap<String, String>,
        toasts: &mut Toasts,
        outcome: &mut Outcome,
    ) {
        let Some(file) = self.filename.clone() else {
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if let Some(text) = &mut self.renaming {
                let input = ui.add(
                    TextEdit::singleline(text)
                        .font(bold(15.))
                        .desired_width(220.),
                );
                if std::mem::take(&mut self.rename_focus) {
                    input.request_focus();
                }
                if input.changed() {
                    self.rename_error = None;
                }
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let escape = ui.input(|i| i.key_pressed(Key::Escape));
                let save = Icon::Check.button(ui, "Save").clicked() || enter;
                let cancel = Icon::X.button(ui, "Cancel").clicked() || escape;
                if cancel {
                    self.renaming = None;
                    self.rename_error = None;
                } else if save {
                    let name = text.clone();
                    self.finish_rename(&file, &name, files, toasts, outcome);
                } else if input.lost_focus() {
                    if text.trim().is_empty() {
                        self.renaming = None;
                    } else {
                        self.rename_error = envmodel::rename_error(text, files, Some(&file));
                    }
                }
            } else {
                let title = envmodel::stem(&file).to_owned();
                ui.add(Label::new(RichText::new(&title).font(bold(17.))).truncate())
                    .on_hover_text(&file);
                ui.add_space(2.);
                self.color_picker(ui, &file, toasts, outcome);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let clean = !self.dirty();
                ui.add_enabled_ui(clean, |ui| {
                    if Icon::Refresh.button(ui, "Reload from disk").clicked() {
                        self.reset();
                    }
                });
                if Icon::Trash.button(ui, "Delete").clicked() {
                    outcome.request = Some(Request::Delete(vec![file.clone()]));
                }
                if glyph_button(ui, Glyph::Copy, "Copy").clicked() {
                    outcome.request = Some(Request::Copy(file.clone()));
                }
                if glyph_button(ui, Glyph::Pencil, "Rename").clicked() {
                    self.renaming = Some(envmodel::stem(&file).to_owned());
                    self.rename_error = None;
                    self.rename_focus = true;
                }
                if Icon::DeviceFloppy.button(ui, "Save All").clicked() {
                    outcome.wrote |= self.save(toasts);
                }
                self.inherits_from(ui, colors, toasts, outcome);
            });
        });
        if let (Some(error), Some(_)) = (&self.rename_error, &self.renaming) {
            ui.colored_label(red(), error);
        }
    }

    fn finish_rename(
        &mut self,
        file: &str,
        name: &str,
        files: &[String],
        toasts: &mut Toasts,
        outcome: &mut Outcome,
    ) {
        if let Some(error) = envmodel::rename_error(name, files, Some(file)) {
            self.rename_error = Some(error);
            return;
        }
        if name == envmodel::stem(file) {
            self.renaming = None;
            return;
        }
        let root = self.root.clone();
        match self.rename(&root, file, name) {
            Ok((target, failed)) => {
                rename_toast(toasts, &failed);
                self.renaming = None;
                self.rename_error = None;
                outcome.renamed = Some((file.to_owned(), target));
                outcome.wrote = true;
            }
            Err(err) => {
                toasts.error("An error occurred while renaming the environment");
                self.rename_error = Some(format!("{err:#}"));
            }
        }
    }

    /// Bruno's ColorPicker: no color, six presets and a custom slider. The
    /// color is written at once.
    fn color_picker(
        &mut self,
        ui: &mut Ui,
        file: &str,
        toasts: &mut Toasts,
        outcome: &mut Outcome,
    ) {
        let Some(doc) = &mut self.doc else {
            return;
        };
        let current = doc.color().map(str::to_owned);
        let (rect, trigger) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
        if trigger.hovered() {
            ui.painter().rect_filled(rect, 4, edge());
        }
        match env_color(current.as_deref()) {
            Some(color) => color_dot(ui, rect.center(), 8., Some(color)),
            None => paint_glyph(ui, Glyph::Brush, rect.center(), 14., muted()),
        }
        trigger.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Change color"));
        let trigger = trigger.on_hover_text("Change color");
        let mut choice: Option<Option<String>> = None;
        let custom = &mut self.custom;
        Popup::menu(&trigger)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.spacing_mut().item_spacing = vec2(6., 8.);
                ui.horizontal(|ui| {
                    let (r, ban) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
                    let size = if ban.hovered() { 20. } else { 18. };
                    paint_glyph(ui, Glyph::Ban, r.center(), size, ink());
                    if ban.on_hover_text("No color").clicked() {
                        choice = Some(None);
                    }
                    for preset in envmodel::PRESET_COLORS {
                        let (r, swatch) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
                        let r = if swatch.hovered() { r.expand(1.) } else { r };
                        let color = env_color(Some(preset)).unwrap_or(muted());
                        ui.painter().rect_filled(r, 4, color);
                        if current.as_deref() == Some(preset) {
                            ui.painter().rect_stroke(
                                r,
                                4,
                                Stroke::new(2_f32, ink()),
                                StrokeKind::Inside,
                            );
                        }
                        if swatch.on_hover_text(preset).clicked() {
                            choice = Some(Some(preset.to_owned()));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let (r, dot) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
                    let color = env_color(Some(&custom.0)).unwrap_or(muted());
                    ui.painter().circle_filled(r.center(), 10., color);
                    if dot.on_hover_text("Custom color").clicked() {
                        choice = Some(Some(custom.0.clone()));
                    }
                    if let Some(released) = color_range(ui, custom) {
                        choice = Some(Some(released));
                    }
                });
            });
        if let Some(color) = choice.filter(|c| *c != current) {
            match doc.save_color(color.as_deref()) {
                Ok(()) => outcome.color = Some((file.to_owned(), color)),
                Err(err) => toasts.error(format!("Could not change the color: {err}")),
            }
        }
    }

    /// Bruno's InheritsFrom: an icon, or a pill once a parent is set. The
    /// choice is written at once.
    fn inherits_from(
        &mut self,
        ui: &mut Ui,
        colors: &HashMap<String, String>,
        toasts: &mut Toasts,
        outcome: &mut Outcome,
    ) {
        let Some(doc) = &mut self.doc else {
            return;
        };
        let parent = doc.parent_name().map(str::to_owned);
        if self.candidates.is_empty() && parent.is_none() {
            return;
        }
        let ext = doc
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bru")
            .to_owned();
        let trigger = match &parent {
            Some(name) => pill(ui, name),
            None => glyph_button(ui, Glyph::Tree, "Inherit variables from"),
        };
        let mut choice: Option<Option<String>> = None;
        let candidates = &self.candidates;
        Popup::menu(&trigger).width(200.).show(|ui| {
            ui.weak("Inherit variables from");
            let row = |ui: &mut Ui, label: &str, color: Option<Color32>, selected: bool| {
                let response = ui.add(
                    Button::selectable(selected, format!("     {label}"))
                        .min_size(vec2(ui.available_width(), 24.)),
                );
                color_dot(ui, response.rect.left_center() + vec2(12., 0.), 8., color);
                response.clicked()
            };
            if row(ui, "No Environment", None, parent.is_none()) {
                choice = Some(None);
            }
            for name in candidates {
                let color = env_color(colors.get(&format!("{name}.{ext}")).map(String::as_str));
                if row(ui, name, color, parent.as_deref() == Some(name.as_str())) {
                    choice = Some(Some(name.clone()));
                }
            }
        });
        if let Some(choice) = choice.filter(|c| *c != parent) {
            match doc.save_parent(choice.as_deref()) {
                Ok(()) => {
                    toasts.success(match &choice {
                        Some(name) => format!("Inheriting variables from {name}"),
                        None => "Stopped inheriting variables".into(),
                    });
                    outcome.wrote = true;
                    self.refresh_candidates();
                }
                Err(err) => {
                    toasts.error("An error occurred while saving the inherited environment");
                    self.error = Some(err.to_string());
                }
            }
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let Some(doc) = &self.doc else {
            return;
        };
        let inherited: Vec<bool> = doc
            .inherited_variables()
            .map(|rows| rows.map(|r| r.secret).collect())
            .unwrap_or_default();
        let own = doc
            .variables()
            .filter(|f| f.enabled && !f.name.trim().is_empty())
            .count();
        let counts = [
            own + inherited.iter().filter(|s| !**s).count(),
            doc.active_secret_names().len() + inherited.iter().filter(|s| **s).count(),
        ];
        let dirty = [doc.is_dirty(), false];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            for (i, (tab, label)) in [(Tab::Variables, "Variables"), (Tab::Secrets, "Secrets")]
                .into_iter()
                .enumerate()
            {
                let response = crate::theme::tab(ui, label, self.tab == tab);
                if counts[i] > 0 {
                    let at = response.rect.right_top() + vec2(2., 3.);
                    let text = ui.painter().text(
                        at,
                        Align2::LEFT_TOP,
                        counts[i].to_string(),
                        bold(10.),
                        if dirty[i] { accent() } else { muted() },
                    );
                    ui.add_space(text.width());
                }
                if response.clicked() && self.tab != tab {
                    self.tab = tab;
                    self.sort_order = None;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.search_open {
                    if !self.search.is_empty() && Icon::X.button(ui, "Clear search").clicked() {
                        self.search.clear();
                    }
                    let hint = match self.tab {
                        Tab::Variables => "Search variables...",
                        Tab::Secrets => "Search secrets...",
                    };
                    let input = ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text(hint)
                            .desired_width(180.),
                    );
                    if std::mem::take(&mut self.search_focus) {
                        input.request_focus();
                    }
                    if input.lost_focus() && self.search.is_empty() {
                        self.search_open = false;
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(16., 20.), Sense::hover());
                    Icon::Search.paint(ui, r.center(), 14., muted());
                } else if Icon::Search.button(ui, "Search").clicked() {
                    self.search_open = true;
                    self.search_focus = true;
                }
            });
        });
    }
}

/// The toast after a rename that moved the file. Children that still name
/// the old environment are listed, since they now inherit nothing.
pub(super) fn rename_toast(toasts: &mut Toasts, failed: &[String]) {
    if failed.is_empty() {
        toasts.success("Environment renamed!");
    } else {
        toasts.error(format!(
            "Environment renamed, but {} still inherits from the old name",
            failed.join(", ")
        ));
    }
}

fn empty_state(ui: &mut Ui, outcome: &mut Outcome) {
    ui.add_space(48.);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(48., 48.), Sense::hover());
        paint_glyph(ui, Glyph::Database, rect.center(), 40., muted());
        ui.add_space(8.);
        ui.label(RichText::new("No Environments").font(bold(15.)));
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let width = 300.;
            ui.add_space((ui.available_width() - width).max(0.) / 2.);
            ui.spacing_mut().item_spacing.x = 8.;
            if ui
                .add_sized([146., 30.], Button::new("Create Environment"))
                .clicked()
            {
                outcome.request = Some(Request::Create);
            }
            if ui
                .add_sized([146., 30.], Button::new("Import Environment"))
                .clicked()
            {
                outcome.request = Some(Request::Import);
            }
        });
    });
}

/// The "Inherits from: name" pill.
fn pill(ui: &mut Ui, name: &str) -> Response {
    let text = ui.painter().layout_no_wrap(
        format!("Inherits from: {name}"),
        FontId::proportional(12.),
        ink(),
    );
    let width = text.size().x.min(220.) + 44.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
    ui.painter()
        .rect_filled(rect, 12, if response.hovered() { edge() } else { lift() });
    paint_glyph(
        ui,
        Glyph::Tree,
        rect.left_center() + vec2(13., 0.),
        13.,
        muted(),
    );
    ui.painter_at(rect.shrink2(vec2(18., 0.))).galley(
        rect.left_center() + vec2(24., -text.size().y / 2.),
        text,
        ink(),
    );
    Icon::ChevronDown.paint(ui, rect.right_center() - vec2(11., 0.), 11., muted());
    response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Inherit variables from"));
    response
}

/// The custom color slider over Bruno's gradient. Returns the color when
/// the drag ends, which is when Bruno saves it.
fn color_range(ui: &mut Ui, custom: &mut (String, u8)) -> Option<String> {
    let (rect, response) = ui.allocate_exact_size(vec2(160., 20.), Sense::click_and_drag());
    let bar = rect.shrink2(vec2(6., 6.));
    let mut mesh = egui::Mesh::default();
    let stops = envmodel::COLOR_RANGE.len();
    for (i, stop) in envmodel::COLOR_RANGE.iter().enumerate() {
        let x = bar.left() + bar.width() * i as f32 / (stops - 1) as f32;
        let color = env_color(Some(stop)).unwrap_or(muted());
        mesh.colored_vertex(pos2(x, bar.top()), color);
        mesh.colored_vertex(pos2(x, bar.bottom()), color);
        if i > 0 {
            let base = (i as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 2, base + 3);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    if let Some(pos) = response.interact_pointer_pos() {
        let t = ((pos.x - bar.left()) / bar.width()).clamp(0., 1.);
        let position = (t * 100.).round() as u8;
        if position != custom.1 || response.clicked() {
            custom.1 = position;
            custom.0 = envmodel::interpolate(position);
        }
    }
    let x = bar.left() + bar.width() * f32::from(custom.1) / 100.;
    let knob = pos2(x, bar.center().y);
    ui.painter().circle_filled(knob, 7., Color32::WHITE);
    ui.painter()
        .circle_stroke(knob, 7., Stroke::new(1.5_f32, ink()));
    ui.painter()
        .circle_filled(knob, 4., env_color(Some(&custom.0)).unwrap_or(muted()));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Custom color"));
    (response.drag_stopped() || response.clicked()).then(|| custom.0.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: &str) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }

    fn editor(root: &Path, file: &str) -> Editor {
        let mut editor = Editor {
            root: root.into(),
            ..Default::default()
        };
        editor.load(&Some(file.into()));
        editor
    }

    #[test]
    fn save_checks_names_and_reset_discards_the_draft() {
        let root = tempfile::tempdir().unwrap();
        EnvironmentDocument::create(root.path(), "dev.bru", vec![field("host", "a")]).unwrap();
        let mut editor = editor(root.path(), "dev.bru");
        let mut toasts = Toasts::default();
        assert!(!editor.save(&mut toasts));
        editor.doc.as_mut().unwrap().push(field("bad name", "1"));
        assert!(!editor.save(&mut toasts));
        assert!(editor.dirty());
        let doc = editor.doc.as_mut().unwrap();
        let (_, row) = doc.variables_mut().nth(1).unwrap();
        row.name = "good".into();
        assert!(editor.save(&mut toasts));
        assert!(!editor.dirty());
        editor.doc.as_mut().unwrap().push(field("temp", "1"));
        editor.reset();
        assert!(!editor.dirty());
        assert_eq!(editor.doc.as_ref().unwrap().variables().count(), 2);
    }

    #[test]
    fn renaming_the_open_environment_keeps_its_draft() {
        let root = tempfile::tempdir().unwrap();
        EnvironmentDocument::create(root.path(), "dev.yml", vec![field("host", "a")]).unwrap();
        EnvironmentDocument::create(root.path(), "qa.yml", vec![]).unwrap();
        let mut editor = editor(root.path(), "dev.yml");
        editor.doc.as_mut().unwrap().push(field("draft", "1"));
        let (target, failed) = editor.rename(root.path(), "dev.yml", "local").unwrap();
        assert_eq!(target, "local.yml");
        assert!(failed.is_empty());
        assert_eq!(editor.viewing(), Some("local.yml"));
        assert!(editor.dirty());
        // Another environment is renamed on disk only.
        assert_eq!(
            editor.rename(root.path(), "qa.yml", "test").unwrap().0,
            "test.yml"
        );
        assert!(root.path().join("environments/test.yml").exists());
        assert!(editor.dirty());
    }

    #[test]
    fn details_render_inherited_sections_secrets_and_search() {
        let root = tempfile::tempdir().unwrap();
        let envs = root.path().join("environments");
        std::fs::create_dir(&envs).unwrap();
        std::fs::write(
            envs.join("base.bru"),
            "vars {\n  host: a\n  port: 1\n}\nvars:secret [\n  token\n]\ncolor: #CE4F3B\n",
        )
        .unwrap();
        std::fs::write(
            envs.join("dev.bru"),
            "extends: base\nvars {\n  host: b\n  ~off: c\n}\n",
        )
        .unwrap();
        let files = vec!["base.bru".to_owned(), "dev.bru".to_owned()];
        let colors = HashMap::from([("base.bru".to_owned(), "#CE4F3B".to_owned())]);
        let mut editor = Editor::default();
        let mut toasts = Toasts::default();
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let viewed = Some("dev.bru".to_owned());
        let mut frame = |editor: &mut Editor| {
            let mut outcome = Outcome::default();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    outcome = editor.show(ui, root.path(), &viewed, &files, &colors, &mut toasts);
                });
            });
            outcome
        };
        for tab in [Tab::Variables, Tab::Secrets] {
            editor.tab = tab;
            for search in ["", "host", "zzz"] {
                editor.search = search.into();
                for _ in 0..2 {
                    let outcome = frame(&mut editor);
                    assert!(!outcome.wrote && outcome.request.is_none());
                }
            }
        }
        editor.collapsed = [true, true];
        frame(&mut editor);
        assert_eq!(editor.viewing(), Some("dev.bru"));
        assert!(!editor.dirty());
    }

    #[test]
    fn sort_choice_is_kept_per_environment_and_tab() {
        let mut editor = Editor {
            filename: Some("dev.bru".into()),
            ..Default::default()
        };
        editor.cycle_sort();
        assert_eq!(editor.sort(), Sort::Asc);
        editor.tab = Tab::Secrets;
        assert_eq!(editor.sort(), Sort::Default);
        editor.tab = Tab::Variables;
        editor.filename = Some("qa.bru".into());
        assert_eq!(editor.sort(), Sort::Default);
    }
}
