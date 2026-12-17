use super::{env_space::Space, *};
mod environments;
mod settings;
pub(super) use settings::Editor;

#[derive(Default, Clone, Copy, Hash, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Section {
    #[default]
    Overview,
    Headers,
    Vars,
    Auth,
    Script,
    Tests,
    Environments,
    /// The workspace's global environments.
    GlobalEnvironments,
}

impl App {
    pub(super) fn overview(&mut self, ui: &mut Ui) {
        use self::Section::*;
        let Some(root) = &self.root else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.;
                for (section, title) in [
                    (Overview, "Overview"),
                    (GlobalEnvironments, "Global Environments"),
                ] {
                    let selected = (section == GlobalEnvironments)
                        == (self.collection_section == GlobalEnvironments);
                    if tab(ui, title, selected).clicked() {
                        self.collection_section = section;
                    }
                }
            });
            ui.add_space(12.);
            if self.collection_section == GlobalEnvironments {
                self.with_space(Space::Global, |app| app.environments(ui));
                return;
            }
            ui.heading("My Workspace");
            if ui.button("Open collection…").clicked() {
                self.choose(ui.ctx());
            }
            if ui.link("New request").clicked() {
                self.new_tab();
            }
            return;
        };

        let scope = self.settings.scope().unwrap_or(&self.sidebar.tree.scope);
        let count = |rows: &[bruno_files::Field]| rows.iter().filter(|f| f.enabled).count();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            for (section, title) in [
                (Overview, "Overview"),
                (Headers, "Headers"),
                (Vars, "Vars"),
                (Auth, "Auth"),
                (Script, "Script"),
                (Tests, "Tests"),
                (Environments, "Environments"),
                (GlobalEnvironments, "Global Environments"),
            ] {
                let n = match section {
                    Headers => count(&scope.headers),
                    Vars => count(&scope.vars) + count(&scope.post_vars),
                    _ => 0,
                };
                let label = if n > 0 {
                    format!("{title}  {n}")
                } else {
                    title.to_owned()
                };
                if tab(ui, &label, section == self.collection_section).clicked() {
                    self.collection_section = section;
                }
            }
        });
        ui.add_space(12.);
        if self.collection_section == Auth {
            if self.settings.dirty() {
                ui.colored_label(
                    ACCENT,
                    "Save or discard the collection draft before editing authentication.",
                );
            } else {
                self.collection_auth_ui(ui);
            }
            return;
        }
        if !matches!(
            self.collection_section,
            Overview | Environments | GlobalEnvironments
        ) || (self.collection_section == Overview && self.settings.editing_docs)
        {
            if self.collection_auth.dirty() {
                ui.colored_label(
                    ACCENT,
                    "Save or discard authentication changes in Auth first.",
                );
            } else if self.settings.show(ui, root, self.collection_section) {
                self.collection_auth.scanned(root);
                if let Err(err) = self.reset_session() {
                    self.error = Some(err.to_string());
                }
                self.after_save(ui.ctx(), Ok(()));
            }
            return;
        }
        if self.collection_section == Environments {
            self.environments(ui);
            return;
        }
        if self.collection_section == GlobalEnvironments {
            self.with_space(Space::Global, |app| app.environments(ui));
            return;
        }
        let tree = &self.sidebar.tree;
        let scope = &tree.scope;
        let mut manage = false;
        if let Some(message) = &tree.scope_error {
            ui.colored_label(RED, message);
        }
        ScrollArea::vertical()
            .id_salt(("collection", self.collection_section))
            .show(ui, |ui| {
                let left = (ui.available_width() * 0.37).max(240.);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left);
                        heading(ui, Icon::Box, &tree.title);
                        info(ui, Icon::Folder, BLUE, "Location", |ui| {
                            ui.weak(root.display().to_string());
                        });
                        info(ui, Icon::World, GREEN, "Environments", |ui| {
                            let count = tree.environments.len();
                            if ui
                                .link(format!("{count} collection environments"))
                                .clicked()
                            {
                                self.collection_section = Environments;
                            }
                            if ui.link("Manage .env files").clicked() {
                                manage = true;
                            }
                        });
                        info(
                            ui,
                            Icon::Send,
                            Color32::from_rgb(140, 69, 180),
                            "Requests",
                            |ui| {
                                let count = tree.rows.iter().filter(|r| !r.directory).count();
                                let noun = if count == 1 { "request" } else { "requests" };
                                ui.weak(format!("{count} {noun} in collection"));
                            },
                        );
                        info(ui, Icon::ShieldCheck, ACCENT, "Auth", |ui| {
                            ui.weak(auth_label(scope));
                        });
                    });
                    ui.add_space(20.);
                    ui.vertical(|ui| {
                        heading(ui, Icon::Terminal, "Documentation");
                        if ui.link("Edit documentation").clicked() {
                            self.settings.editing_docs = true;
                        }
                        if scope.docs.trim().is_empty() {
                            ui.weak("No collection documentation yet.");
                        } else {
                            documentation(ui, &scope.docs);
                        }
                    });
                });
            });
        if manage {
            self.manage_env();
        }
    }
}

fn system_variables(ui: &mut Ui, input: &mut String, keys: &mut Vec<String>) {
    ui.horizontal(|ui| {
        let edit = ui.add(TextEdit::singleline(input).hint_text("Variable name"));
        let name = input.trim();
        let valid = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && !keys.iter().any(|key| key == name);
        if ui.add_enabled(valid, Button::new("Add")).clicked()
            || (valid && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            keys.push(name.to_owned());
            input.clear();
        }
    });
    keys.retain(|key| {
        ui.horizontal(|ui| {
            ui.monospace(format!("{{{{process.env.{key}}}}}"));
            if std::env::var_os(key).is_none() {
                ui.weak("Not set");
            }
            !ui.link("Remove").clicked()
        })
        .inner
    });
}

fn auth_label(scope: &bruno_files::Scope) -> &str {
    match scope.auth_type.as_str() {
        "" | "none" | "inherit" => "No Auth",
        "basic" => "Basic Auth",
        "bearer" => "Bearer Token",
        kind => kind,
    }
}

fn heading(ui: &mut Ui, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        let rect = ui.allocate_space(vec2(21., 22.)).1;
        icon.paint(ui, rect.center(), 19., INK);
        ui.add(Label::new(RichText::new(title).font(bold(17.))).truncate())
            .on_hover_text(title);
    });
    ui.add_space(14.);
}

fn info(ui: &mut Ui, icon: Icon, color: Color32, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        let rect = ui.allocate_space(vec2(46., 46.)).1;
        ui.painter()
            .rect_filled(rect, 8, color.gamma_multiply(0.07));
        ui.painter().rect_stroke(
            rect,
            8,
            Stroke::new(1_f32, color.gamma_multiply(0.12)),
            StrokeKind::Inside,
        );
        icon.paint(ui, rect.center(), 20., color);
        ui.add_space(9.);
        ui.vertical(|ui| {
            ui.label(RichText::new(label).font(bold(13.)));
            content(ui);
        });
    });
    ui.add_space(16.);
}

fn documentation(ui: &mut Ui, docs: &str) {
    crate::markdown::view(ui, docs);
}
