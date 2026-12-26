use super::*;
use bruno_files::{BinaryFile, MultipartField};
use eframe::egui::{TextEdit, Ui};
use std::collections::HashSet;

impl Uploads {
    pub fn editor(&mut self, ui: &mut Ui, req: &mut Request, root: Option<&Path>) -> bool {
        ui.weak("Choose files to allow uploads in this tab. Reopening a request requires choosing them again.");
        let changed = if req.body_type == "file" {
            self.binary(ui, &mut req.binary, root)
        } else {
            self.multipart(ui, &mut req.multipart, root)
        };
        if changed {
            let mut used: HashSet<_> = req.binary.iter().map(|f| &f.file_path).collect();
            for field in &req.multipart {
                if let MultipartValue::Files(paths) = &field.value {
                    used.extend(paths);
                }
            }
            self.files.retain(|key, _| used.contains(key));
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::theme::red(), error);
        }
        changed
    }

    fn choose(&mut self, picked: &Path, root: Option<&Path>) -> Option<String> {
        match self.selected(picked, root) {
            Ok(key) => {
                self.error = None;
                Some(key)
            }
            Err(e) => {
                self.error = Some(e.to_string());
                None
            }
        }
    }

    fn path(&mut self, ui: &mut Ui, path: &mut String, root: Option<&Path>) -> bool {
        let mut changed = ui
            .add(
                TextEdit::singleline(path)
                    .hint_text("File path")
                    .desired_width(270.),
            )
            .changed();
        let id = ui.id().with("uploads-choose-file");
        if ui.button("Choose…").clicked() {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ui.ctx(), id, move || dialog.pick_file());
        }
        if let Some(key) = crate::picker::answer::<std::path::PathBuf>(ui.ctx(), id)
            .and_then(|p| self.choose(&p, root))
        {
            changed |= key != *path;
            *path = key;
        }
        if self.files.contains_key(path) {
            if ui
                .small_button("Revoke")
                .on_hover_text("Stop allowing this file in this tab")
                .clicked()
            {
                self.files.remove(path);
            }
        } else {
            ui.weak("Not authorized");
        }
        changed
    }

    fn binary(&mut self, ui: &mut Ui, rows: &mut Vec<BinaryFile>, root: Option<&Path>) -> bool {
        let mut changed = false;
        let mut selected = None;
        let mut remove = None;
        for (i, file) in rows.iter_mut().enumerate() {
            ui.push_id(("binary", i), |ui| {
                ui.horizontal(|ui| {
                    if ui.radio(file.selected, "Send").clicked() {
                        selected = Some(i);
                    }
                    changed |= self.path(ui, &mut file.file_path, root);
                    changed |= content_type(ui, &mut file.content_type);
                    if remove_button(ui) {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(index) = selected {
            for (i, row) in rows.iter_mut().enumerate() {
                changed |= row.selected != (i == index);
                row.selected = i == index;
            }
        }
        if let Some(index) = remove {
            rows.remove(index);
            changed = true;
        }
        if ui.button("+  Add file").clicked() {
            rows.push(BinaryFile {
                file_path: String::new(),
                selected: !rows.iter().any(|row| row.selected),
                content_type: String::new(),
            });
            changed = true;
        }
        changed
    }

    fn multipart(
        &mut self,
        ui: &mut Ui,
        rows: &mut Vec<MultipartField>,
        root: Option<&Path>,
    ) -> bool {
        let mut changed = false;
        let mut remove = None;
        for (i, field) in rows.iter_mut().enumerate() {
            ui.push_id(("multipart", i), |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    let kind = match field.value {
                        MultipartValue::Text(_) => "Text",
                        MultipartValue::Files(_) => "Files",
                    };
                    changed |= ui.checkbox(&mut field.enabled, kind).changed();
                    changed |= ui
                        .add(
                            TextEdit::singleline(&mut field.name)
                                .hint_text("Field name")
                                .desired_width(200.),
                        )
                        .changed();
                    changed |= content_type(ui, &mut field.content_type);
                    if remove_button(ui) {
                        remove = Some(i);
                    }
                });
                changed |= match &mut field.value {
                    MultipartValue::Text(value) => ui
                        .add(
                            TextEdit::multiline(value)
                                .desired_rows(1)
                                .desired_width(500.)
                                .hint_text("Value or {{variable}}"),
                        )
                        .changed(),
                    MultipartValue::Files(paths) => self.paths(ui, paths, root),
                };
            });
        }
        if let Some(index) = remove {
            rows.remove(index);
            changed = true;
        }
        ui.separator();
        ui.horizontal(|ui| {
            for (label, value) in [
                ("+  Text", MultipartValue::Text(String::new())),
                ("+  Files", MultipartValue::Files(vec![])),
            ] {
                if ui.button(label).clicked() {
                    rows.push(MultipartField {
                        name: String::new(),
                        enabled: true,
                        content_type: String::new(),
                        value,
                    });
                    changed = true;
                }
            }
        });
        changed
    }

    fn paths(&mut self, ui: &mut Ui, paths: &mut Vec<String>, root: Option<&Path>) -> bool {
        let mut changed = false;
        let mut remove = None;
        for (i, path) in paths.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                changed |= self.path(ui, path, root);
                if remove_button(ui) {
                    remove = Some(i);
                }
            });
        }
        if let Some(index) = remove {
            paths.remove(index);
            changed = true;
        }
        let id = ui.id().with("uploads-choose-files");
        if ui.button("Choose files…").clicked() {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ui.ctx(), id, move || dialog.pick_files());
        }
        for path in
            crate::picker::answer::<Vec<std::path::PathBuf>>(ui.ctx(), id).unwrap_or_default()
        {
            if let Some(key) = self.choose(&path, root) {
                if !paths.contains(&key) {
                    paths.push(key);
                    changed = true;
                }
            }
        }
        changed
    }
}

fn content_type(ui: &mut Ui, value: &mut String) -> bool {
    ui.add(
        TextEdit::singleline(value)
            .hint_text("Content-Type (auto)")
            .desired_width(188.),
    )
    .changed()
}

fn remove_button(ui: &mut Ui) -> bool {
    ui.small_button("×").on_hover_text("Remove row").clicked()
}
