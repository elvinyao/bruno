use super::{env_space::Space, *};
mod config_page;
mod environments;
mod settings;
pub(super) use config_page::Page as ConfigPage;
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
    /// Proto files and import paths for gRPC requests.
    Protobuf,
    /// Presets, proxy, client certificates and HTTP versions.
    Settings,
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

        let root = root.clone();
        let scope = self.settings.scope().unwrap_or(&self.sidebar.tree.scope);
        let count = |rows: &[bruno_files::Field]| rows.iter().filter(|f| f.enabled).count();
        let marks = [
            Mark::None,
            mark_count(count(&scope.headers)),
            mark_count(count(&scope.vars) + count(&scope.post_vars)),
            dot(!matches!(scope.auth_type.as_str(), "" | "none" | "inherit")),
            dot(!scope.pre_script.trim().is_empty() || !scope.post_script.trim().is_empty()),
            dot(!scope.tests.trim().is_empty()),
        ];
        let settings_dot = dot(self.settings_indicators(&root).any());
        let protobuf_dot = dot(self
            .config_page
            .config(&root)
            .is_some_and(|config| !config.protobuf.proto_files.is_empty()));
        let mut edit_docs = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            for (i, (section, title)) in [
                (Overview, "Overview"),
                (Headers, "Headers"),
                (Vars, "Vars"),
                (Auth, "Auth"),
                (Script, "Script"),
                (Tests, "Tests"),
                (Protobuf, "Protobuf"),
                (Settings, "Settings"),
                (Environments, "Environments"),
                (GlobalEnvironments, "Global Environments"),
            ]
            .into_iter()
            .enumerate()
            {
                let mark = match section {
                    Settings => settings_dot,
                    Protobuf => protobuf_dot,
                    _ => marks.get(i).copied().unwrap_or(Mark::None),
                };
                if tab_marked(ui, title, section == self.collection_section, mark).clicked() {
                    self.collection_section = section;
                }
            }
            // Bruno's DocsAction: Edit the documentation from the Overview.
            if self.collection_section == Overview && !self.settings.editing_docs() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let response = ui.add(
                        Button::new(RichText::new("Edit").color(MUTED))
                            .frame(false)
                            .min_size(vec2(0., 26.)),
                    );
                    if response.on_hover_text("Edit documentation").clicked() {
                        edit_docs = true;
                    }
                    let pencil = ui.cursor().right_center() + vec2(-6., 0.);
                    paint_glyph(ui, Glyph::Pencil, pencil, 13., MUTED);
                    ui.add_space(16.);
                });
            }
        });
        if edit_docs {
            self.settings.edit_docs(&root);
        }
        ui.add_space(12.);
        match self.collection_section {
            Auth => {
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
            Headers | Vars | Script | Tests => {
                if self.collection_auth.dirty() {
                    ui.colored_label(
                        ACCENT,
                        "Save or discard authentication changes in Auth first.",
                    );
                    return;
                }
                self.settings_known(ui.ctx(), root.join("collection.bru"), &[]);
                if self.settings.panel(ui, &root, self.collection_section) {
                    self.settings_saved(ui.ctx(), &root);
                }
                return;
            }
            Settings => {
                self.settings_tab(ui, &root);
                return;
            }
            Protobuf => {
                self.protobuf_tab(ui, &root);
                return;
            }
            Environments => {
                self.environments(ui);
                return;
            }
            GlobalEnvironments => {
                self.with_space(Space::Global, |app| app.environments(ui));
                return;
            }
            Overview => {}
        }
        let mut manage = false;
        let mut open_version = false;
        let version = self
            .config_page
            .config(&root)
            .map(|config| config.version.clone());
        let global_count = self.global.files.len();
        let editing = self.settings.editing_docs();
        let mut saved = false;
        if let Some(message) = &self.sidebar.tree.scope_error {
            ui.colored_label(RED, message);
        }
        ScrollArea::vertical()
            .id_salt(("collection", self.collection_section))
            .show(ui, |ui| {
                let left = (ui.available_width() * 0.37).max(240.);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left);
                        let tree = &self.sidebar.tree;
                        heading(ui, Icon::Box, &tree.title);
                        info(ui, Icon::Folder, BLUE, "Location", |ui| {
                            ui.weak(root.display().to_string());
                        });
                        let row = info(
                            ui,
                            Icon::Key,
                            Color32::from_rgb(196, 120, 30),
                            "Version",
                            |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    match version.as_deref() {
                                        Some(version) if !version.is_empty() => {
                                            ui.add(
                                                Label::new(RichText::new(version).color(MUTED))
                                                    .truncate(),
                                            )
                                            .on_hover_text(version);
                                        }
                                        _ => {
                                            ui.label(
                                                RichText::new("Not Set").italics().color(MUTED),
                                            );
                                        }
                                    }
                                    if ui.link("change").clicked() {
                                        open_version = true;
                                    }
                                });
                            },
                        );
                        if ui
                            .interact(row, ui.id().with("version-row"), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            open_version = true;
                        }
                        info(ui, Icon::World, GREEN, "Environments", |ui| {
                            let count = tree.environments.len();
                            if ui.link(plural(count, "collection environment")).clicked() {
                                self.collection_section = Environments;
                            }
                            if ui
                                .link(plural(global_count, "global environment"))
                                .clicked()
                            {
                                self.collection_section = GlobalEnvironments;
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
                                ui.weak(format!("{} in collection", plural(count, "request")));
                            },
                        );
                    });
                    ui.add_space(20.);
                    ui.vertical(|ui| {
                        if editing {
                            saved = self.settings.docs(ui, &root);
                            return;
                        }
                        heading(ui, Icon::Terminal, "Documentation");
                        let docs = &self.sidebar.tree.scope.docs;
                        let area = ui.available_rect_before_wrap();
                        if docs.trim().is_empty() {
                            documentation(ui, DOCS_PLACEHOLDER);
                        } else {
                            documentation(ui, docs);
                        }
                        // A double click on the preview starts editing, as in Bruno.
                        let double = ui.input(|i| {
                            i.pointer.button_double_clicked(PointerButton::Primary)
                                && i.pointer.interact_pos().is_some_and(|p| area.contains(p))
                        });
                        if double {
                            edit_docs = true;
                        }
                    });
                });
            });
        if edit_docs {
            self.settings.edit_docs(&root);
        }
        if saved {
            self.settings_saved(ui.ctx(), &root);
        }
        if open_version {
            self.open_version_dialog();
        }
        let title = self.sidebar.tree.title.clone();
        self.version_dialog(ui.ctx(), &root, &title);
        if manage {
            self.manage_env();
        }
    }

    fn settings_saved(&mut self, ctx: &egui::Context, root: &Path) {
        self.collection_auth.scanned(root);
        if let Err(err) = self.reset_session() {
            self.error = Some(err.to_string());
        }
        self.after_save(ctx, Ok(()));
    }
}

const DOCS_PLACEHOLDER: &str = "Welcome to your collection documentation! This space is designed to help you document your API collection effectively.

## Overview
Use this section to provide a high-level overview of your collection. You can describe:
- The purpose of these API endpoints
- Key features and functionalities
- Target audience or users

## Best Practices
- Keep documentation up to date
- Include request/response examples
- Document error scenarios
- Add relevant links and references

## Markdown Support
This documentation supports Markdown formatting! You can use:
- **Bold** and *italic* text
- `code blocks` and syntax highlighting
- Tables and lists
- [Links](https://usebruno.com)
- And more!
";

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

fn mark_count(n: usize) -> Mark {
    if n > 0 {
        Mark::Count(n)
    } else {
        Mark::None
    }
}

fn dot(on: bool) -> Mark {
    if on {
        Mark::Dot
    } else {
        Mark::None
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

fn heading(ui: &mut Ui, icon: Icon, title: &str) {
    ui.horizontal(|ui| heading_inline(ui, icon, title));
    ui.add_space(14.);
}

fn heading_inline(ui: &mut Ui, icon: Icon, title: &str) {
    let rect = ui.allocate_space(vec2(21., 22.)).1;
    icon.paint(ui, rect.center(), 19., INK);
    ui.add(Label::new(RichText::new(title).font(bold(17.))).truncate())
        .on_hover_text(title);
}

/// An Overview row; returns its area.
fn info(
    ui: &mut Ui,
    icon: Icon,
    color: Color32,
    label: &str,
    content: impl FnOnce(&mut Ui),
) -> Rect {
    let rect = ui
        .horizontal_top(|ui| {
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
        })
        .response
        .rect;
    ui.add_space(16.);
    rect
}

fn documentation(ui: &mut Ui, docs: &str) {
    crate::markdown::view(ui, docs);
}
