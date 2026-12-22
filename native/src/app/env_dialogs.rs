//! Environment modals: Create, Copy, Delete and the unsaved changes
//! warning shown before leaving an edited environment.
use super::{env_space::Space, *};
use crate::envmodel;
use bruno_files::EnvironmentDocument;
use std::collections::BTreeMap;

pub(super) enum EnvDialog {
    Create {
        name: String,
        touched: bool,
        focus: bool,
    },
    Copy {
        source: String,
        name: String,
        touched: bool,
        focus: bool,
    },
    Delete {
        files: Vec<String>,
    },
    /// Bruno's ConfirmSwitchEnv.
    ConfirmSwitch,
    /// Bruno's DeleteDotEnvFile.
    DeleteDotEnv {
        name: String,
    },
}

impl EnvDialog {
    pub(super) fn create() -> Self {
        Self::Create {
            name: String::new(),
            touched: false,
            focus: true,
        }
    }

    pub(super) fn copy(source: &str) -> Self {
        Self::Copy {
            source: source.to_owned(),
            name: format!("{} - Copy", envmodel::stem(source)),
            touched: false,
            focus: true,
        }
    }
}

fn primary_button(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(bg()).strong())
            .fill(accent())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

fn danger_button(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(bg()).strong())
            .fill(red())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.).strong());
    ui.add_space(4.);
}

/// Cancel and `confirm` at the bottom right; returns (cancel, confirm).
fn buttons(ui: &mut Ui, confirm: &str, danger: bool) -> (bool, bool) {
    let mut result = (false, false);
    ui.add_space(14.);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            result.1 = if danger {
                danger_button(ui, confirm)
            } else {
                primary_button(ui, confirm)
            };
            result.0 = ui.button("Cancel").clicked();
        });
    });
    result
}

fn name_input(ui: &mut Ui, label: &str, name: &mut String, focus: &mut bool) -> bool {
    ui.label(RichText::new(label).strong());
    let input = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
    if std::mem::take(focus) {
        input.request_focus();
    }
    input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Every environment's parent name, by environment name.
pub(super) fn parents(root: &Path, files: &[String]) -> BTreeMap<String, Option<String>> {
    files
        .iter()
        .filter_map(|file| {
            let doc = EnvironmentDocument::open(root, file).ok()?;
            Some((
                envmodel::stem(file).to_owned(),
                doc.parent_name().map(str::to_owned),
            ))
        })
        .collect()
}

impl App {
    pub(super) fn environment_format(&self) -> &'static str {
        if self.env_space == Space::Global {
            // Global environments are YAML only.
            return "yml";
        }
        match &self.c.root {
            Some(root) if is_yaml_collection(root) => "yml",
            _ => "bru",
        }
    }

    /// A new file was written: list it and show it unless a draft is open.
    pub(super) fn environment_added(&mut self, file: String) {
        self.c.monitor.invalidate_pending();
        self.global.rescan();
        let files = &mut self.c.sidebar.tree.environments;
        crate::envmodel::insert_file(files, &file);
        if self.c.env_editor.can_browse() && !self.c.dotenv_pane.dirty() {
            self.c.dotenv_pane.close();
            self.c.viewed_environment = Some(file);
            self.c.env_editor.refresh();
        }
    }

    /// Create an empty environment in the collection's format.
    pub(super) fn create_environment(&mut self, name: &str, toast: &str) -> bool {
        let Some(root) = self.env_root() else {
            return false;
        };
        let file = format!("{name}.{}", self.environment_format());
        if self.env_space == Space::Global {
            if let Err(error) = crate::globalenv::ensure(&root) {
                self.toasts
                    .error("An error occurred while creating the environment");
                self.error = Some(error.to_string());
                return false;
            }
        }
        match EnvironmentDocument::create(&root, &file, Vec::new()) {
            Ok(_) => {
                self.toasts.success(toast);
                self.environment_added(file);
                true
            }
            Err(error) => {
                self.toasts
                    .error("An error occurred while creating the environment");
                self.error = Some(error.to_string());
                false
            }
        }
    }

    fn copy_environment(&mut self, source: &str, name: &str) -> bool {
        let Some(root) = self.env_root() else {
            return false;
        };
        let ext = Path::new(source)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bru");
        let file = format!("{name}.{ext}");
        match EnvironmentDocument::open(&root, source).and_then(|doc| doc.duplicate(&file)) {
            Ok(_) => {
                self.toasts.success(if self.env_space == Space::Global {
                    "Environment created!"
                } else {
                    "Environment created in collection"
                });
                self.environment_added(file);
                true
            }
            Err(error) => {
                // Bruno's wording.
                self.toasts
                    .error("An error occurred while created the environment");
                self.error = Some(error.to_string());
                false
            }
        }
    }

    /// Delete children before the environments they extend.
    fn delete_environments(&mut self, ctx: &egui::Context, files: &[String]) {
        let Some(root) = self.env_root() else {
            return;
        };
        let parents = parents(&root, &self.c.sidebar.tree.environments);
        let mut deleted = 0;
        for file in envmodel::deletion_order(files, &parents) {
            let name = envmodel::stem(&file).to_owned();
            match EnvironmentDocument::open(&root, &file).and_then(|doc| doc.delete()) {
                Ok(()) => {
                    deleted += 1;
                    self.c.sidebar.tree.environments.retain(|f| *f != file);
                    self.c.env_list.selection.clear();
                    self.c.env_colors.remove(&file);
                    if self.c.env_editor.viewing() == Some(file.as_str()) {
                        self.c.env_editor = Default::default();
                    }
                    if self.c.viewed_environment.as_ref() == Some(&file) {
                        self.c.viewed_environment = None;
                    }
                    if self.active_environment().as_ref() == Some(&file) {
                        let previous = self.c.selection.clone();
                        match self.env_space {
                            Space::Collection => self.c.selection.environment = None,
                            Space::Global => self.set_global_active(None),
                        }
                        self.apply_selection(previous);
                    }
                }
                Err(error) => self
                    .toasts
                    .error(format!("Failed to delete \"{name}\": {error}")),
            }
        }
        if deleted > 0 {
            let noun = if deleted == 1 {
                "environment"
            } else {
                "environments"
            };
            self.toasts.success(format!("{deleted} {noun} deleted"));
            self.c.monitor.invalidate_pending();
            self.global.rescan();
            self.after_save(ctx, Ok(()));
        }
    }

    /// Show `file` in the details pane, or warn about the open draft.
    pub(super) fn open_environment(&mut self, file: &str) {
        if self.c.env_editor.viewing() == Some(file) && self.c.dotenv_pane.doc.is_none() {
            return;
        }
        if self.c.env_editor.dirty() || self.c.dotenv_pane.dirty() {
            self.open_env_dialog(EnvDialog::ConfirmSwitch);
        } else {
            self.c.dotenv_pane.close();
            self.c.viewed_environment = Some(file.to_owned());
        }
    }

    /// Show `dialog` for the environments of the current space.
    pub(super) fn open_env_dialog(&mut self, dialog: EnvDialog) {
        self.c.env_dialog = Some(dialog);
        self.c.env_dialog_space = self.env_space;
    }

    pub(super) fn env_dialogs(&mut self, ctx: &egui::Context) {
        if self.c.env_dialog.is_some() {
            self.with_space(self.c.env_dialog_space, |app| app.env_dialog(ctx));
        }
    }

    fn env_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.c.env_dialog.take() else {
            return;
        };
        let mut keep = true;
        let global = self.env_space == Space::Global;
        let files = self.c.sidebar.tree.environments.clone();
        let active = self.active_environment();
        let modal = Modal::new(Id::new("env-dialog")).show(ctx, |ui| {
            ui.set_width(420.);
            ui.spacing_mut().item_spacing.y = 6.;
            match &mut dialog {
                EnvDialog::Create {
                    name,
                    touched,
                    focus,
                } => {
                    title(
                        ui,
                        if global {
                            "Create Global Environment"
                        } else {
                            "Create Environment"
                        },
                    );
                    let enter = name_input(ui, "Environment Name", name, focus);
                    let error = envmodel::rename_error(name, &files, None);
                    if *touched || !name.is_empty() {
                        if let Some(error) = &error {
                            ui.colored_label(red(), error);
                        }
                    }
                    let (cancel, create) = buttons(ui, "Create", false);
                    if cancel {
                        keep = false;
                    } else if create || enter {
                        *touched = true;
                        if error.is_none() {
                            let name = name.clone();
                            let toast = if global {
                                "Global environment created!"
                            } else {
                                "Environment created in collection"
                            };
                            if self.create_environment(&name, toast) {
                                self.c.page = Page::Overview;
                                self.c.collection_section = if global {
                                    collection::Section::GlobalEnvironments
                                } else {
                                    collection::Section::Environments
                                };
                                keep = false;
                            }
                        }
                    }
                }
                EnvDialog::Copy {
                    source,
                    name,
                    touched,
                    focus,
                } => {
                    title(ui, "Copy Environment");
                    let enter = name_input(ui, "New Environment Name", name, focus);
                    let error = envmodel::copy_name_error(name)
                        .or_else(|| envmodel::name_error(name, &files, None));
                    if *touched {
                        if let Some(error) = &error {
                            ui.colored_label(red(), error);
                        }
                    }
                    let (cancel, copy) = buttons(ui, "Copy", false);
                    if cancel {
                        keep = false;
                    } else if copy || enter {
                        *touched = true;
                        if error.is_none() {
                            let (source, name) = (source.clone(), name.clone());
                            keep = !self.copy_environment(&source, &name);
                        }
                    }
                }
                EnvDialog::Delete { files } => {
                    let single = files.len() == 1;
                    if single {
                        title(ui, "Delete environment?");
                        ui.label(if global {
                            format!(
                                "This permanently deletes {} from this workspace. This cannot be undone.",
                                envmodel::stem(&files[0])
                            )
                        } else {
                            format!(
                                "This permanently deletes {} and its file from disk. This cannot be undone.",
                                envmodel::stem(&files[0])
                            )
                        });
                    } else {
                        title(ui, &format!("Delete {} environments?", files.len()));
                        ui.label(if global {
                            "This permanently deletes the environments from this workspace. This cannot be undone."
                        } else {
                            "This permanently deletes the environment files from disk. This cannot be undone."
                        });
                    }
                    if let Some(active) = active.as_ref().filter(|a| files.contains(a)) {
                        ui.add_space(6.);
                        Frame::new()
                            .fill(palette().warning_bg)
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                                    Icon::AlertTriangle.paint(ui, r.center(), 15., accent());
                                    ui.label(RichText::new(envmodel::stem(active)).strong());
                                    let scope = if global { "workspace" } else { "collection" };
                                    ui.label(format!("is your active environment. Deleting it leaves the {scope} with no environment selected."));
                                });
                            });
                    }
                    let label = if single {
                        "Delete".to_owned()
                    } else {
                        format!("Delete ({})", files.len())
                    };
                    let (cancel, delete) = buttons(ui, &label, true);
                    if cancel {
                        keep = false;
                    } else if delete {
                        let files = files.clone();
                        self.delete_environments(ctx, &files);
                        keep = false;
                    }
                }
                EnvDialog::ConfirmSwitch => {
                    title(ui, "Unsaved changes");
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
                        Icon::AlertTriangle.paint(ui, r.center(), 17., accent());
                        ui.label(RichText::new("Hold on..").strong());
                    });
                    ui.label("You have unsaved changes in this environment.");
                    ui.add_space(14.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            keep = false;
                        }
                    });
                }
                EnvDialog::DeleteDotEnv { name } => {
                    title(ui, &format!("Delete {name} File"));
                    ui.label(format!("Are you sure you want to delete {name} file?"));
                    let (cancel, delete) = buttons(ui, "Delete", true);
                    if cancel {
                        keep = false;
                    } else if delete {
                        let name = name.clone();
                        self.delete_dotenv(&name);
                        keep = false;
                    }
                }
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if keep && self.c.env_dialog.is_none() {
            self.c.env_dialog = Some(dialog);
        }
    }
}

/// The environments list's own state.
#[derive(Default)]
pub(super) struct EnvList {
    pub(super) search: String,
    pub(super) collapsed: bool,
    pub(super) selection: envmodel::Selection,
    /// File, new name, focus request and error.
    pub(super) renaming: Option<(String, String, bool, Option<String>)>,
    /// Name, focus request and error of the inline create row.
    pub(super) creating: Option<(String, bool, Option<String>)>,
    /// The search text that "Create" was refused for, and why.
    pub(super) search_error: Option<(String, String)>,
    /// Shortcuts act on the list after a click on it.
    pub(super) focused: bool,
}
