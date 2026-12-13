//! Inline editor for the collection's Environments section.
use crate::theme::{primary, Icon, ACCENT, RED};
use bruno_files::{EnvironmentDocument, Field};
use eframe::egui::{self, Grid, ScrollArea, TextEdit, Ui};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Editor {
    root: PathBuf,
    filename: Option<String>,
    doc: Option<EnvironmentDocument>,
    creating: bool,
    new_name: String,
    extension: &'static str,
    confirm_discard: bool,
    error: Option<String>,
    revision: u64,
}

impl Editor {
    pub(super) fn refresh(&mut self) {
        if !self.dirty() && !self.creating {
            *self = Self::default();
        }
    }

    pub(super) fn dirty(&self) -> bool {
        !self.new_name.is_empty() || self.doc.as_ref().is_some_and(EnvironmentDocument::is_dirty)
    }

    fn load(&mut self, selected: &Option<String>) {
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
        self.revision += 1;
    }

    fn create(&mut self, selected: &mut Option<String>) -> bool {
        let name = format!("{}.{}", self.new_name.trim(), self.extension);
        match EnvironmentDocument::create(&self.root, &name, Vec::new()) {
            Ok(doc) => {
                self.doc = Some(doc);
                self.filename = Some(name.clone());
                *selected = Some(name);
                self.new_name.clear();
                self.creating = false;
                self.error = None;
                self.revision += 1;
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
        if !self.creating && !self.dirty() && self.filename != *selected {
            self.load(selected);
        }
        let mut wrote = false;
        ui.add_space(8.);
        if self.creating {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.new_name)
                        .desired_width(180.)
                        .hint_text("Environment name"),
                );
                egui::ComboBox::from_id_salt("env-extension")
                    .selected_text(format!(".{}", self.extension))
                    .width(70.)
                    .show_ui(ui, |ui| {
                        for ext in ["bru", "yml", "yaml"] {
                            ui.selectable_value(&mut self.extension, ext, format!(".{ext}"));
                        }
                    });
                ui.add_enabled_ui(!self.new_name.trim().is_empty(), |ui| {
                    if primary(ui, "Create").clicked() {
                        wrote = self.create(selected);
                    }
                });
                if ui.button("Cancel").clicked() {
                    self.new_name.clear();
                    self.creating = false;
                    self.error = None;
                }
            });
        } else {
            let dirty = self.dirty();
            ui.horizontal_wrapped(|ui| {
                if let Some(name) = &self.filename {
                    ui.strong(name);
                    if dirty {
                        ui.colored_label(ACCENT, "Unsaved");
                    }
                }
                if ui
                    .add_enabled(!dirty, egui::Button::new("New environment"))
                    .clicked()
                {
                    self.creating = true;
                    self.extension = if yaml { "yml" } else { "bru" };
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
                if let Some(parent) = doc.parent_name() {
                    ui.weak(format!("Extends {parent} · Local variables only"));
                }
                if !doc.secret_names().is_empty() {
                    ui.weak(format!(
                        "Secrets (read-only) · {}",
                        doc.secret_names().join(", ")
                    ));
                }
                ui.add_space(4.);
                ui.push_id((&self.filename, self.revision), |ui| {
                    if let Some(index) = variables(ui, doc) {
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
            }
        }
        if let Some(message) = &self.error {
            ui.colored_label(RED, message);
        }
        wrote
    }
}

fn variables(ui: &mut Ui, doc: &mut EnvironmentDocument) -> Option<usize> {
    let mut remove = None;
    let width = (ui.available_width() - 130.).max(410.);
    ScrollArea::horizontal()
        .id_salt("env-scroll")
        .show(ui, |ui| {
            Grid::new("environment-variables")
                .striped(true)
                .spacing([8., 6.])
                .show(ui, |ui| {
                    for label in ["On", "Name", "Value", "Description", ""] {
                        ui.weak(label);
                    }
                    ui.end_row();
                    for (index, field) in doc.variables_mut() {
                        ui.checkbox(&mut field.enabled, "")
                            .on_hover_text("Enable variable");
                        ui.add(TextEdit::singleline(&mut field.name).desired_width(width * 0.25));
                        cell(ui, &mut field.value, width * 0.45);
                        cell(ui, &mut field.description, width * 0.30);
                        if Icon::Trash.button(ui, "Remove variable").clicked() {
                            remove = Some(index);
                        }
                        ui.end_row();
                    }
                });
        });
    remove
}

fn cell(ui: &mut Ui, text: &mut String, width: f32) {
    let edit = if text.contains('\n') {
        TextEdit::multiline(text).desired_rows(2)
    } else {
        TextEdit::singleline(text)
    };
    ui.add(edit.desired_width(width));
}
