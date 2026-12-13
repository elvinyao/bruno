//! Inline editor for the collection's Environments section.
use crate::theme::{bold, primary, Icon, ACCENT, RED};
use bruno_files::{EnvironmentDocument, Field};
use eframe::egui::{self, Grid, ScrollArea, TextEdit, Ui};
use std::path::{Path, PathBuf};

#[derive(Default, PartialEq, Eq)]
enum Action {
    #[default]
    Edit,
    New,
    Duplicate,
    ConfirmDelete,
}

#[derive(Default)]
pub(super) struct Editor {
    root: PathBuf,
    filename: Option<String>,
    doc: Option<EnvironmentDocument>,
    action: Action,
    candidates: Vec<String>,
    new_name: String,
    extension: &'static str,
    confirm_discard: bool,
    error: Option<String>,
    revision: u64,
}

impl Editor {
    pub(super) fn can_browse(&self) -> bool {
        !self.dirty() && self.action == Action::Edit
    }

    pub(super) fn refresh(&mut self) {
        if self.can_browse() {
            *self = Self::default();
        }
    }

    pub(super) fn dirty(&self) -> bool {
        !self.new_name.is_empty() || self.doc.as_ref().is_some_and(EnvironmentDocument::is_dirty)
    }

    fn load(&mut self, selected: &Option<String>) {
        self.action = Action::Edit;
        self.error = None;
        self.confirm_discard = false;
        self.filename.clone_from(selected);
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
        self.refresh_candidates();
    }

    fn refresh_candidates(&mut self) {
        self.candidates.clear();
        if let Some(doc) = &self.doc {
            match doc.parent_candidates() {
                Ok(names) => self.candidates = names,
                Err(err) => self.error = Some(err.to_string()),
            }
        }
        self.revision += 1;
    }

    fn create(&mut self, selected: &mut Option<String>) -> bool {
        let name = format!("{}.{}", self.new_name.trim(), self.extension);
        let result = match self.action {
            Action::Duplicate => {
                let Some(doc) = &self.doc else { return false };
                doc.duplicate(&name)
            }
            Action::New => EnvironmentDocument::create(&self.root, &name, Vec::new()),
            _ => return false,
        };
        match result {
            Ok(doc) => {
                self.doc = Some(doc);
                self.filename = Some(name.clone());
                *selected = Some(name);
                self.new_name.clear();
                self.action = Action::Edit;
                self.error = None;
                self.refresh_candidates();
                true
            }
            Err(err) => {
                self.error = Some(err.to_string());
                false
            }
        }
    }

    fn request_delete(&mut self) {
        let Some(doc) = &self.doc else { return };
        match doc.dependents() {
            Ok(children) if children.is_empty() => {
                self.error = None;
                self.action = Action::ConfirmDelete;
            }
            Ok(children) => {
                self.error = Some(format!(
                    "Inherited by {}. Change their parent before deleting.",
                    children.join(", ")
                ))
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    fn confirm_delete(&mut self, selected: &mut Option<String>) -> bool {
        if self.action != Action::ConfirmDelete || self.filename != *selected || self.dirty() {
            return false;
        }
        self.action = Action::Edit;
        let Some(doc) = &self.doc else { return false };
        match doc.delete() {
            Ok(()) => {
                *selected = None;
                self.load(selected);
                true
            }
            Err(err) => {
                self.error = Some(err.to_string());
                false
            }
        }
    }

    /// Call below the collection environment picker. Returns true on a disk
    /// write. Creation also selects the new filename, including the extension.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        selected: &mut Option<String>,
        yaml: bool,
    ) -> bool {
        if self.root != root {
            *self = Self {
                root: root.to_owned(),
                ..Default::default()
            };
        }
        if matches!(self.action, Action::Edit | Action::ConfirmDelete)
            && !self.dirty()
            && self.filename != *selected
        {
            self.load(selected);
        }
        let mut wrote = false;
        ui.add_space(8.);
        if self.action == Action::ConfirmDelete {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Permanently delete {}?",
                    self.filename.as_deref().unwrap_or_default()
                ));
                if ui.button("Cancel").clicked() {
                    self.action = Action::Edit;
                }
                if ui
                    .button(egui::RichText::new("Delete environment").color(RED))
                    .clicked()
                {
                    wrote = self.confirm_delete(selected);
                }
            });
        } else if matches!(self.action, Action::New | Action::Duplicate) {
            ui.horizontal_wrapped(|ui| {
                let duplicate = self.action == Action::Duplicate;
                if duplicate {
                    ui.label(format!(
                        "Duplicate {}",
                        self.filename.as_deref().unwrap_or_default()
                    ));
                }
                ui.add(
                    TextEdit::singleline(&mut self.new_name)
                        .desired_width(180.)
                        .hint_text("Environment name"),
                );
                if duplicate {
                    ui.weak(format!(".{}", self.extension));
                } else {
                    egui::ComboBox::from_id_salt("env-extension")
                        .selected_text(format!(".{}", self.extension))
                        .width(70.)
                        .show_ui(ui, |ui| {
                            for ext in ["bru", "yml", "yaml"] {
                                ui.selectable_value(&mut self.extension, ext, format!(".{ext}"));
                            }
                        });
                }
                ui.add_enabled_ui(!self.new_name.trim().is_empty(), |ui| {
                    if primary(ui, if duplicate { "Duplicate" } else { "Create" }).clicked() {
                        wrote = self.create(selected);
                    }
                });
                if ui.button("Cancel").clicked() {
                    self.new_name.clear();
                    self.action = Action::Edit;
                    self.error = None;
                }
            });
        } else {
            let dirty = self.dirty();
            ui.horizontal_wrapped(|ui| {
                if let Some(name) = &self.filename {
                    let title = Path::new(name)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy();
                    ui.label(egui::RichText::new(title).font(bold(17.)))
                        .on_hover_text(name);
                    if dirty {
                        ui.colored_label(ACCENT, "Unsaved");
                    }
                }
                if ui
                    .add_enabled(!dirty, egui::Button::new("New environment"))
                    .clicked()
                {
                    self.action = Action::New;
                    self.extension = if yaml { "yml" } else { "bru" };
                }
                if let Some(doc) = &self.doc {
                    if ui
                        .add_enabled(!dirty, egui::Button::new("Duplicate"))
                        .clicked()
                    {
                        self.action = Action::Duplicate;
                        self.new_name =
                            format!("{} Copy", doc.path().file_stem().unwrap().to_string_lossy());
                        self.extension = match doc.path().extension().and_then(|s| s.to_str()) {
                            Some("yaml") => "yaml",
                            Some("yml") => "yml",
                            _ => "bru",
                        };
                    }
                    if ui
                        .add_enabled(
                            !dirty,
                            egui::Button::new(egui::RichText::new("Delete").color(RED))
                                .frame(false),
                        )
                        .clicked()
                    {
                        self.request_delete();
                    }
                }
                if self.filename.is_some() && Icon::Refresh.button(ui, "Reload from disk").clicked()
                {
                    if dirty {
                        self.confirm_discard = true;
                    } else {
                        self.load(selected);
                    }
                }
            });
            if self.action != Action::Edit {
                ui.ctx().request_repaint();
                return false;
            }
            if dirty && self.filename != *selected {
                ui.colored_label(
                    ACCENT,
                    "Save or discard this draft to edit the selected environment.",
                );
            }
            if self.confirm_discard {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Discard unsaved changes?");
                    if ui.button("Discard and reload").clicked() {
                        self.load(selected);
                    }
                    if ui.button("Keep editing").clicked() {
                        self.confirm_discard = false;
                    }
                });
            }
            if let Some(doc) = &mut self.doc {
                if let Some(choice) = parent_picker(ui, doc, &self.candidates) {
                    self.error = doc
                        .set_parent(choice.as_deref())
                        .err()
                        .map(|err| err.to_string());
                }
                if !doc.secret_names().is_empty() {
                    ui.weak(format!(
                        "Secrets (read-only) · {}",
                        doc.secret_names().join(", ")
                    ));
                }
                ui.add_space(4.);
                ui.push_id((&self.filename, self.revision), |ui| {
                    if let Some(index) = variables(ui, doc, selected) {
                        doc.remove(index);
                        self.revision += 1;
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Add variable").clicked() {
                        doc.push(Field::default());
                    }
                    ui.add_enabled_ui(doc.is_dirty(), |ui| {
                        if primary(ui, "Save").clicked()
                            || (doc.is_dirty()
                                && ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)
                                }))
                        {
                            match doc.save() {
                                Ok(()) => {
                                    self.confirm_discard = false;
                                    self.error = None;
                                    wrote = true;
                                }
                                Err(err) => self.error = Some(err.to_string()),
                            }
                        }
                    });
                });
                if wrote {
                    self.refresh_candidates();
                }
            }
        }
        if let Some(message) = &self.error {
            ui.colored_label(RED, message);
        }
        wrote
    }
}

fn parent_picker(
    ui: &mut Ui,
    doc: &EnvironmentDocument,
    names: &[String],
) -> Option<Option<String>> {
    let mut choice = doc.parent_name().map(str::to_owned);
    if names.is_empty() && choice.is_none() {
        return None;
    }
    ui.horizontal(|ui| {
        ui.weak("Inherits from");
        egui::ComboBox::from_id_salt("env-parent")
            .selected_text(choice.as_deref().unwrap_or("No Environment"))
            .width(174.)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut choice, None, "No Environment");
                for name in names {
                    ui.selectable_value(&mut choice, Some(name.clone()), name);
                }
            });
    });
    (choice.as_deref() != doc.parent_name()).then_some(choice)
}

fn variables(
    ui: &mut Ui,
    doc: &mut EnvironmentDocument,
    selected: &mut Option<String>,
) -> Option<usize> {
    let mut remove = None;
    let mut inheritance_error = None;
    let width = (ui.available_width() - 168.).max(360.);
    ScrollArea::horizontal()
        .id_salt("env-scroll")
        .show(ui, |ui| {
            Grid::new("environment-variables")
                .striped(true)
                .spacing([8., 6.])
                .show(ui, |ui| {
                    ui.weak("On");
                    for (label, fraction) in
                        [("Name", 0.25), ("Value", 0.45), ("Description", 0.30)]
                    {
                        ui.vertical(|ui| {
                            ui.set_width(width * fraction);
                            ui.weak(label);
                        });
                    }
                    ui.weak("Source");
                    ui.end_row();
                    for (index, field) in doc.variables_mut() {
                        ui.add(egui::Checkbox::without_text(&mut field.enabled))
                            .on_hover_text("Enable variable");
                        ui.add(TextEdit::singleline(&mut field.name).desired_width(width * 0.25));
                        cell(ui, &mut field.value, width * 0.45);
                        cell(ui, &mut field.description, width * 0.30);
                        ui.weak("Local");
                        if Icon::Trash.button(ui, "Remove variable").clicked() {
                            remove = Some(index);
                        }
                        ui.end_row();
                    }
                    let can_navigate = !doc.is_dirty();
                    let inherited = match doc.inherited_variables() {
                        Ok(rows) => rows,
                        Err(err) => {
                            inheritance_error = Some(err.to_string());
                            return;
                        }
                    };
                    for row in inherited {
                        ui.add_enabled(false, egui::Checkbox::without_text(&mut true));
                        inherited_cell(ui, &row.field.name, width * 0.25);
                        let value = if row.secret {
                            "••••••"
                        } else {
                            &row.field.value
                        };
                        inherited_cell(ui, value, width * 0.45);
                        inherited_cell(ui, &row.field.description, width * 0.30);
                        if ui
                            .add_enabled(can_navigate, egui::Link::new(&row.source))
                            .on_hover_text(format!("Inherited from {}", row.source))
                            .clicked()
                        {
                            let ext = doc.path().extension().unwrap().to_string_lossy();
                            *selected = Some(format!("{}.{ext}", row.source));
                        }
                        ui.end_row();
                    }
                });
        });
    if let Some(error) = inheritance_error {
        ui.colored_label(RED, error);
    }
    remove
}

fn inherited_cell(ui: &mut Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 22.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add_space(3.);
            ui.add(egui::Label::new(egui::RichText::new(text).weak()).truncate())
                .on_hover_text(text);
        },
    );
}

fn cell(ui: &mut Ui, text: &mut String, width: f32) {
    let edit = if text.contains('\n') {
        TextEdit::multiline(text).desired_rows(2)
    } else {
        TextEdit::singleline(text)
    };
    ui.add(edit.desired_width(width));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_and_confirmed_delete_notify_and_update_selection() {
        let root = tempfile::tempdir().unwrap();
        let original = EnvironmentDocument::create(root.path(), "dev.yaml", vec![]).unwrap();
        let mut selected = Some("dev.yaml".into());
        let mut editor = Editor {
            root: root.path().into(),
            ..Default::default()
        };
        editor.load(&selected);
        editor.action = Action::Duplicate;
        editor.extension = "yaml";
        editor.new_name = "clone".into();
        assert!(editor.create(&mut selected));
        assert_eq!(selected.as_deref(), Some("clone.yaml"));
        assert!(!editor.dirty());
        let copy = editor.doc.as_ref().unwrap().path().to_owned();
        assert!(!editor.confirm_delete(&mut selected));
        editor.request_delete();
        assert!(copy.exists());
        assert!(editor.confirm_delete(&mut selected));
        assert!(!copy.exists());
        assert!(original.path().exists());
        assert!(selected.is_none());
    }

    #[test]
    fn refresh_preserves_parent_draft_and_confirmation_rechecks_snapshot() {
        let root = tempfile::tempdir().unwrap();
        EnvironmentDocument::create(root.path(), "base.bru", vec![]).unwrap();
        let dev = EnvironmentDocument::create(root.path(), "dev.bru", vec![]).unwrap();
        let mut selected = Some("dev.bru".into());
        let mut editor = Editor {
            root: root.path().into(),
            ..Default::default()
        };
        editor.load(&selected);
        editor
            .doc
            .as_mut()
            .unwrap()
            .set_parent(Some("base"))
            .unwrap();
        editor.refresh();
        assert!(editor.dirty());
        editor.request_delete();
        assert!(!editor.confirm_delete(&mut selected));
        editor.load(&selected);
        editor.request_delete();
        std::fs::write(dev.path(), "vars {\n  changed: yes\n}\n").unwrap();
        assert!(!editor.confirm_delete(&mut selected));
        assert!(editor.error.is_some());
        assert_eq!(selected.as_deref(), Some("dev.bru"));
        assert!(dev.path().exists());
    }
}
