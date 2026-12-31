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
        let Some(root) = &self.c.root else {
            // Bruno's start page when no collection is active (B14b).
            if self.c.collection_section != GlobalEnvironments {
                self.start_page(ui);
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.;
                for (section, title) in [
                    (Overview, "Overview"),
                    (GlobalEnvironments, "Global Environments"),
                ] {
                    let selected = (section == GlobalEnvironments)
                        == (self.c.collection_section == GlobalEnvironments);
                    if tab(ui, title, selected).clicked() {
                        self.c.collection_section = section;
                    }
                }
            });
            ui.add_space(12.);
            self.with_space(Space::Global, |app| app.environments(ui));
            return;
        };

        let root = root.clone();
        let scope = self
            .c
            .settings
            .scope()
            .unwrap_or(&self.c.sidebar.tree.scope);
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
            .c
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
                if tab_marked(ui, title, section == self.c.collection_section, mark).clicked() {
                    self.c.collection_section = section;
                }
            }
            // Bruno's DocsAction: Edit the documentation from the Overview.
            if self.c.collection_section == Overview && !self.c.settings.editing_docs() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let response = ui.add(
                        Button::new(RichText::new("Edit").color(muted()))
                            .frame(false)
                            .min_size(vec2(0., 26.)),
                    );
                    if response.on_hover_text("Edit documentation").clicked() {
                        edit_docs = true;
                    }
                    let pencil = ui.cursor().right_center() + vec2(-6., 0.);
                    paint_glyph(ui, Glyph::Pencil, pencil, 13., muted());
                    ui.add_space(16.);
                });
            }
        });
        if edit_docs {
            self.c.settings.edit_docs(&root);
        }
        ui.add_space(12.);
        match self.c.collection_section {
            Auth => {
                if self.c.settings.dirty() {
                    ui.colored_label(
                        accent(),
                        "Save or discard the collection draft before editing authentication.",
                    );
                } else {
                    self.collection_auth_ui(ui);
                }
                return;
            }
            Headers | Vars | Script | Tests => {
                if self.c.collection_auth.dirty() {
                    ui.colored_label(
                        accent(),
                        "Save or discard authentication changes in Auth first.",
                    );
                    return;
                }
                self.settings_known(ui.ctx(), root.join("collection.bru"), &[]);
                if self.c.collection_section == Vars {
                    let environment = self.active_environment_fields(ui.ctx());
                    let warned = self.sensitive_used(
                        ui.ctx(),
                        &crate::sensitive_scan::Target::Collection,
                        environment,
                        None,
                    );
                    self.c.settings.warned = warned.into_iter().collect();
                }
                if self.c.settings.panel(ui, &root, self.c.collection_section) {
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
        let mut open_share = false;
        let mut open_docs = false;
        let mut open_invalid = None;
        let version = self
            .c
            .config_page
            .config(&root)
            .map(|config| config.version.clone());
        let global_count = self.global.files.len();
        let editing = self.c.settings.editing_docs();
        let mut saved = false;
        if let Some(message) = &self.c.sidebar.tree.scope_error {
            ui.colored_label(red(), message);
        }
        let mut area = ScrollArea::vertical().id_salt(("collection", self.c.collection_section));
        // "See here" (B23): the offset found in the frame before.
        if let Some(offset) = self.overlay.not_loaded_offset.take() {
            area = area.vertical_scroll_offset(offset);
        }
        area.show(ui, |ui| {
            let origin = ui.min_rect().top();
            let left = (ui.available_width() * 0.37).max(240.);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left);
                    let tree = &self.c.sidebar.tree;
                    let loading = self.c.loading.clone();
                    heading(ui, Icon::Box, &tree.title);
                    info(ui, Icon::Folder, blue(), "Location", |ui| {
                        ui.weak(root.display().to_string());
                    });
                    let row = info(ui, Icon::Key, palette().warning, "Version", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            match version.as_deref() {
                                Some(version) if !version.is_empty() => {
                                    ui.add(
                                        Label::new(RichText::new(version).color(muted()))
                                            .truncate(),
                                    )
                                    .on_hover_text(version);
                                }
                                _ => {
                                    ui.label(RichText::new("Not Set").italics().color(muted()));
                                }
                            }
                            if ui.link("change").clicked() {
                                open_version = true;
                            }
                        });
                    });
                    if ui
                        .interact(row, ui.id().with("version-row"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        open_version = true;
                    }
                    info(ui, Icon::World, green(), "Environments", |ui| {
                        let count = tree.environments.len();
                        if ui.link(plural(count, "collection environment")).clicked() {
                            self.c.collection_section = Environments;
                        }
                        if ui
                            .link(plural(global_count, "global environment"))
                            .clicked()
                        {
                            self.c.collection_section = GlobalEnvironments;
                        }
                        if ui.link("Manage .env files").clicked() {
                            manage = true;
                        }
                    });
                    info(ui, Icon::Send, palette().purple, "Requests", |ui| {
                        let count = tree.rows.iter().filter(|r| !r.directory).count();
                        // Bruno's " · N invalid" (B23); while the first
                        // check reads the files, how far it is (B24).
                        let invalid = tree.invalid.len();
                        // Bruno's areItemsLoading is false with nothing to load.
                        let loading = loading.as_ref().filter(|(_, total)| *total > 0);
                        let text = if let Some((done, total)) = loading {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(100));
                            let done = done.load(std::sync::atomic::Ordering::Relaxed).min(*total);
                            format!("{done} out of {total} requests in the collection loaded")
                        } else if invalid > 0 {
                            format!(
                                "{} in collection · {invalid} invalid",
                                plural(count, "request")
                            )
                        } else {
                            format!("{} in collection", plural(count, "request"))
                        };
                        ui.weak(text);
                    });
                    // Bruno's Share and Documentation rows (B20).
                    let share = info(ui, Icon::World, blue(), "Share", |ui| {
                        if ui.link("Share Collection").clicked() {
                            open_share = true;
                        }
                    });
                    if ui
                        .interact(share, ui.id().with("share-row"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        open_share = true;
                    }
                    let docs = info(ui, Icon::Terminal, green(), "Documentation", |ui| {
                        if ui.link("Generate Docs").clicked() {
                            open_docs = true;
                        }
                    });
                    if ui
                        .interact(docs, ui.id().with("docs-row"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        open_docs = true;
                    }
                    // Bruno's Overview/Migration (B22).
                    self.migration_section(ui);
                    let (open, card) = not_loaded(ui, &self.c.sidebar.tree, &root);
                    open_invalid = open;
                    // Scrolled to the top once, in the next frame (an
                    // inner scroll area, the docs', would take a
                    // scroll_to_me).
                    if std::mem::take(&mut self.overlay.scroll_to_not_loaded) {
                        if let Some(card) = card {
                            self.overlay.not_loaded_offset = Some(card.top() - origin);
                            ui.ctx().request_repaint();
                        }
                    }
                });
                ui.add_space(20.);
                ui.vertical(|ui| {
                    if editing {
                        saved = self.c.settings.docs(ui, &root);
                        return;
                    }
                    heading(ui, Icon::Terminal, "Documentation");
                    let docs = &self.c.sidebar.tree.scope.docs;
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
            self.c.settings.edit_docs(&root);
        }
        if saved {
            self.settings_saved(ui.ctx(), &root);
        }
        if open_version {
            self.open_version_dialog();
        }
        if open_share {
            self.open_share();
        }
        if open_docs {
            self.open_docs();
        }
        if let Some(path) = open_invalid {
            self.open(ui.ctx(), &path);
        }
        let title = self.c.sidebar.tree.title.clone();
        self.version_dialog(ui.ctx(), &root, &title);
        if manage {
            self.manage_env();
        }
    }

    fn settings_saved(&mut self, ctx: &egui::Context, root: &Path) {
        self.c.collection_auth.scanned(root);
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
    icon.paint(ui, rect.center(), 19., ink());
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

/// Bruno's RequestsNotLoaded card (B23): the request files that failed
/// to load, by path relative to the collection and size; a click on a
/// row asks to open that file. Shown only when there are any; with the
/// card's rect.
fn not_loaded(ui: &mut Ui, tree: &Tree, root: &Path) -> (Option<PathBuf>, Option<Rect>) {
    if tree.invalid.is_empty() {
        return (None, None);
    }
    let mut open = None;
    ui.add_space(12.);
    let card = Frame::new()
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(6)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            Frame::new()
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let rect = ui.allocate_space(vec2(16., 16.)).1;
                        Icon::AlertTriangle.paint(ui, rect.center(), 15., palette().warning);
                        ui.label(RichText::new("Following requests were not loaded").strong());
                    });
                });
            ui.separator();
            let width = ui.available_width();
            let row = |ui: &mut Ui, path: RichText, size: RichText| {
                let (rect, response) = ui.allocate_exact_size(vec2(width, 26.), Sense::click());
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect.shrink2(vec2(12., 0.)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                child.add_sized(
                    vec2((rect.width() - 24.) * 0.75, 20.),
                    Label::new(path).truncate().selectable(false),
                );
                child.add(Label::new(size).selectable(false));
                response
            };
            row(
                ui,
                RichText::new("Pathname").strong(),
                RichText::new("Size").strong(),
            );
            for file in &tree.invalid {
                let relative = file
                    .path
                    .strip_prefix(root)
                    .map(|p| {
                        p.components()
                            .map(|c| c.as_os_str().to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("/")
                    })
                    .unwrap_or_else(|_| file.path.display().to_string());
                let response = row(
                    ui,
                    RichText::new(relative),
                    RichText::new(crate::workspace::size_label(file.size)),
                );
                if response.hovered() {
                    ui.painter()
                        .rect_filled(response.rect, 0, lift().gamma_multiply(0.6));
                }
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    open = Some(file.path.clone());
                }
            }
        });
    (open, Some(card.response.rect))
}

fn documentation(ui: &mut Ui, docs: &str) {
    crate::markdown::view(ui, docs);
}
