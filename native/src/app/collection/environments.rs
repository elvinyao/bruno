use super::*;

// The file open for editing is independent of the one used to send requests.
fn viewed_file<'a>(
    files: &'a [String],
    viewed: Option<&String>,
    active: Option<&String>,
) -> Option<&'a String> {
    [viewed, active]
        .into_iter()
        .flatten()
        .find_map(|name| files.iter().find(|file| *file == name))
        .or_else(|| files.first())
}

fn environment_row(
    ui: &mut Ui,
    name: &str,
    viewed: &mut Option<String>,
    active: &mut Option<String>,
    can_browse: bool,
) {
    ui.horizontal(|ui| {
        let width = ui.available_width() - 52.;
        let (rect, response) = ui.allocate_exact_size(vec2(width, 28.), Sense::click());
        let selected = viewed.as_deref() == Some(name);
        if selected || response.hovered() {
            ui.painter()
                .rect_filled(rect, 4, if selected { LIFT } else { RAIL });
        }
        ui.painter_at(rect).text(
            rect.left_center() + vec2(7., 0.),
            Align2::LEFT_CENTER,
            name,
            if selected {
                bold(13.)
            } else {
                FontId::proportional(13.)
            },
            INK,
        );
        if can_browse {
            if response.on_hover_text(name).clicked() {
                *viewed = Some(name.to_owned());
            }
        } else {
            response.on_hover_text("Finish editing to view another environment.");
        }
        if active.as_deref() == Some(name) {
            let (rect, response) = ui.allocate_exact_size(vec2(32., 22.), Sense::hover());
            Icon::Check.paint(ui, rect.center(), 16., GREEN);
            response.on_hover_text("Active environment");
        } else if ui
            .link("Use")
            .on_hover_text("Activate environment")
            .clicked()
        {
            *active = Some(name.to_owned());
        }
    });
}

impl App {
    pub(super) fn environments(&mut self, ui: &mut Ui) {
        let Some(root) = &self.root else { return };
        let previous = self.selection.clone();
        let tree = &self.sidebar.tree;
        let workspace = self.workspace_root().map(Path::to_owned);
        let can_browse = self.env_editor.can_browse();
        let viewed = &mut self.viewed_environment;
        if can_browse {
            *viewed = viewed_file(
                &tree.environments,
                viewed.as_ref(),
                previous.environment.as_ref(),
            )
            .cloned();
        }
        let active = &mut self.selection.environment;
        let mut manage = false;
        let mut saved = false;
        let mut deleted = None;
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() * 0.24).clamp(164., 228.);
            ui.vertical(|ui| {
                ui.set_width(width);
                ScrollArea::vertical().id_salt("env-list").show(ui, |ui| {
                    section(ui, "COLLECTION ENVIRONMENTS");
                    if tree.environments.is_empty() {
                        ui.weak("No environments yet");
                    }
                    for name in &tree.environments {
                        environment_row(ui, name, viewed, active, can_browse);
                    }
                    if active.is_some() && ui.link("Deactivate environment").clicked() {
                        *active = None;
                    }
                    ui.add_space(14.);
                    ui.separator();
                    section(ui, ".ENV FILES");
                    for name in &tree.dotenv {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(width - 56.);
                                ui.add(Label::new(name).truncate()).on_hover_text(name);
                            });
                            if self.selection.dotenv.as_deref().unwrap_or(".env") == name {
                                ui.colored_label(GREEN, "In use");
                            } else if ui.link("Use").clicked() {
                                self.selection.dotenv = (name != ".env").then(|| name.clone());
                            }
                        });
                    }
                    manage = ui.link("Manage .env files").clicked();
                    if let Some(dir) = &workspace {
                        ui.add_space(14.);
                        ui.separator();
                        section(ui, "WORKSPACE");
                        if ui.link("Edit workspace .env").on_hover_text(dir.display().to_string()).clicked() {
                            match crate::dotenv::Manager::workspace(root) {
                                Ok(manager) => self.manager = Some(manager),
                                Err(err) => self.error = Some(err.to_string()),
                            }
                        }
                    }
                });
            });
            ui.separator();
            ui.add_space(6.);
            ui.vertical(|ui| {
                ScrollArea::vertical().id_salt("env-details").show(ui, |ui| {
                    let before = viewed.clone();
                    saved = self.env_editor.show(ui, root, viewed, is_yaml_collection(root));
                    if saved && viewed.is_none() {
                        deleted = before;
                    }
                    ui.add_space(20.);
                    ui.separator();
                    ui.add_space(8.);
                    heading(ui, Icon::Terminal, "System variables");
                    ui.weak("Share names with this collection. Collection and workspace .env values take precedence.");
                    system_variables(ui, &mut self.system_key, &mut self.selection.system_keys);
                });
            });
        });
        if saved {
            // Keep the new file selected even if a poll that started before
            // the write completes before the collection rescan.
            self.monitor.invalidate_pending();
            let files = &mut self.sidebar.tree.environments;
            if let Some(name) = deleted {
                files.retain(|file| file != &name);
                if active.as_ref() == Some(&name) {
                    *active = None;
                }
            } else if let Some(name) = viewed.as_ref() {
                if let Err(index) = files.binary_search(name) {
                    files.insert(index, name.clone());
                }
            }
            // Saving a different environment should keep the active session,
            // unless it was a parent of the current one.
            if let (Some(active), Some(file)) = (active, viewed) {
                if self.monitor.uses_environment(active, file) {
                    self.monitor = Default::default();
                    if let Err(error) = self.reset_session() {
                        self.error = Some(error.to_string());
                    }
                }
            }
            self.after_save(ui.ctx(), Ok(()));
        }
        self.apply_selection(previous);
        if manage {
            self.manage_env();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsing_another_environment_keeps_the_active_choice() {
        let files = vec!["Local.bru".to_string(), "QA.bru".to_string()];
        let active = Some(&files[0]);
        let viewed = Some(&files[1]);
        assert_eq!(viewed_file(&files, viewed, active), viewed);
        assert_eq!(viewed_file(&files[..1], viewed, active), active);
        assert_eq!(viewed_file(&files, None, viewed), viewed);
        assert_eq!(viewed_file(&[], viewed, active), None);
    }
}
