//! Sidebar item operations and their dialogs: New Request, New Folder,
//! Clone, Copy/Paste, Rename, Info, Delete and Rename Collection. The file
//! system work lives in `crate::fsops`; this module only wires it to the UI.
use super::*;
use crate::{
    fsops::{self, RequestKind, Target},
    sidebar::Command,
};

/// A display name with its file system name, as in Bruno's item dialogs.
/// The file name follows the display name until the user edits it.
pub(super) struct NameForm {
    name: String,
    filename: String,
    editing: bool,
    show_filesystem: bool,
    focus: bool,
    touched: bool,
    /// New Folder validates the directory name with Bruno's folder rules.
    new_folder: bool,
}

impl NameForm {
    fn new(name: &str, filename: &str) -> Self {
        Self {
            name: name.to_owned(),
            filename: filename.to_owned(),
            editing: false,
            show_filesystem: false,
            focus: true,
            touched: false,
            new_folder: false,
        }
    }

    fn new_folder() -> Self {
        Self {
            new_folder: true,
            ..Self::new("", "")
        }
    }

    fn errors(&self, directory: bool, top_level: bool) -> (Option<String>, Option<String>) {
        let file = if self.new_folder {
            fsops::new_folder_error(&self.filename, top_level)
        } else {
            fsops::filename_error(&self.filename, directory, top_level)
        };
        (fsops::display_name_error(&self.name), file)
    }

    /// Draw the fields. Returns true when Enter was pressed in a field.
    fn show(
        &mut self,
        ui: &mut Ui,
        label: &str,
        hint: &str,
        directory: bool,
        top_level: bool,
        extension: Option<&str>,
    ) -> bool {
        let (name_error, file_error) = self.errors(directory, top_level);
        ui.label(RichText::new(label).strong());
        let input = ui.add(
            TextEdit::singleline(&mut self.name)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut self.focus) {
            input.request_focus();
        }
        if input.changed() && !self.editing {
            self.filename = fsops::sanitize_name(&self.name);
        }
        let mut enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if self.touched {
            if let Some(error) = &name_error {
                ui.colored_label(red(), error);
            }
        }
        if self.show_filesystem {
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let kind = if directory { "Folder Name" } else { "File Name" };
                ui.label(RichText::new(kind).strong());
                ui.label(RichText::new("(on filesystem)").color(muted()).size(12.))
                    .on_hover_text(if directory {
                        "You can choose to save the folder as a different name on your file system versus what is displayed in the app."
                    } else {
                        "Bruno saves each request as a file in your collection's folder. You can choose a file name different from your request's name or one compatible with filesystem rules."
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.editing {
                        if flat(ui, "Reset").on_hover_text("Follow the name").clicked() {
                            self.editing = false;
                            self.filename = fsops::sanitize_name(&self.name);
                        }
                    } else if flat(ui, "Edit").clicked() {
                        self.editing = true;
                    }
                });
            });
            let suffix = extension.map(|e| format!(".{e}")).unwrap_or_default();
            if self.editing {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - if suffix.is_empty() { 0. } else { 40. };
                    let input = ui.add(
                        TextEdit::singleline(&mut self.filename)
                            .hint_text(kind_hint(directory))
                            .desired_width(width),
                    );
                    enter |= input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if !suffix.is_empty() {
                        ui.label(RichText::new(&suffix).color(muted()));
                    }
                });
            } else {
                let shown = if self.filename.is_empty() {
                    String::new()
                } else {
                    format!("{}{suffix}", self.filename)
                };
                ui.label(RichText::new(shown).monospace().color(muted()));
            }
            if self.touched {
                if let Some(error) = &file_error {
                    ui.colored_label(red(), error);
                }
            }
        } else if self.touched {
            // The file name follows the display name, so its error is the
            // name's error until the user shows the file system name.
            if let (None, Some(error)) = (&name_error, &file_error) {
                ui.colored_label(red(), error);
            }
        }
        enter
    }

    /// Mark the form as submitted. True when it has no errors.
    fn submit(&mut self, directory: bool, top_level: bool) -> bool {
        self.touched = true;
        let (a, b) = self.errors(directory, top_level);
        a.is_none() && b.is_none()
    }
}

fn kind_hint(directory: bool) -> &'static str {
    if directory {
        "Folder Name"
    } else {
        "File Name"
    }
}

#[derive(Default)]
pub(super) struct CurlForm {
    command: String,
    graphql: bool,
    invalid: bool,
    detect: crate::curl::Detect,
}

impl CurlForm {
    fn new(command: String) -> Self {
        let graphql = crate::curl::detect_graphql(&command).unwrap_or(false);
        Self {
            command,
            graphql,
            invalid: false,
            detect: crate::curl::Detect::default(),
        }
    }
}

pub(super) enum Dialog {
    NewRequest {
        dir: PathBuf,
        form: NameForm,
        kind: RequestKind,
        method: String,
        url: String,
        /// The From cURL type, its command, its HTTP / GraphQL choice and
        /// whether Create found the command invalid.
        curl: Option<CurlForm>,
    },
    NewFolder {
        parent: PathBuf,
        form: NameForm,
    },
    Rename {
        path: PathBuf,
        directory: bool,
        name: String,
        filename: String,
        form: NameForm,
    },
    Clone {
        path: PathBuf,
        directory: bool,
        form: NameForm,
    },
    RenameCollection {
        name: String,
        touched: bool,
        focus: bool,
    },
    Info {
        directory: bool,
        name: String,
        filename: String,
        path: PathBuf,
    },
    Delete {
        path: PathBuf,
        directory: bool,
        name: String,
    },
}

fn type_label(directory: bool) -> &'static str {
    if directory {
        "Folder"
    } else {
        "Request"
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

/// The "Options" menu at the bottom left of the name dialogs.
fn options(ui: &mut Ui, form: &mut NameForm) {
    let button = ui.add(Button::new(RichText::new("Options ▾").color(accent())).frame(false));
    Popup::menu(&button).show(|ui| {
        let label = if form.show_filesystem {
            "Hide Filesystem Name"
        } else {
            "Show Filesystem Name"
        };
        if ui.button(label).clicked() {
            form.show_filesystem = !form.show_filesystem;
        }
    });
}

/// Footer with Options on the left and Cancel / `confirm` on the right.
/// Returns (cancel, confirm).
fn footer(ui: &mut Ui, form: Option<&mut NameForm>, confirm: &str) -> (bool, bool) {
    let mut result = (false, false);
    ui.add_space(14.);
    ui.horizontal(|ui| {
        if let Some(form) = form {
            options(ui, form);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            result.1 = primary_button(ui, confirm);
            result.0 = ui.button("Cancel").clicked();
        });
    });
    result
}

impl App {
    pub(super) fn title_of(&self, path: &Path) -> String {
        self.c
            .sidebar
            .tree
            .rows
            .iter()
            .find(|row| row.path == path)
            .map(|row| row.title.clone())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
    }

    /// An item's display name in the open collection at `root`, parked or
    /// active.
    pub(super) fn item_title(&mut self, root: &Path, path: &Path) -> String {
        if self.c.root.as_deref() == Some(root) {
            return self.title_of(path);
        }
        match self.collection_index(root) {
            Some(i) if self.collections[i].parked.is_some() => {
                self.with_parked(i, |app| app.title_of(path))
            }
            _ => path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }

    /// Display names of the items directly inside `dir`.
    fn sibling_titles(&self, dir: &Path) -> Vec<String> {
        self.c
            .sidebar
            .tree
            .rows
            .iter()
            .filter(|row| row.path.parent() == Some(dir))
            .map(|row| row.title.clone())
            .collect()
    }

    pub(super) fn rescan(&mut self, ctx: &egui::Context) {
        if let Some(root) = self.c.root.clone() {
            self.scan(ctx, root);
        }
        if let Some(git) = &mut self.c.git {
            git.refresh();
        }
    }

    pub(super) fn new_request_dialog(&mut self, dir: PathBuf) {
        // The collection's presets choose the type and pre-fill the URL.
        let (kind, url) = self
            .c
            .root
            .as_deref()
            .map(crate::collconfig::new_request_preset)
            .unwrap_or_default();
        let kind = match kind.as_str() {
            "graphql" => RequestKind::Graphql,
            "grpc" => RequestKind::Grpc,
            "ws" => RequestKind::WebSocket,
            _ => RequestKind::Http,
        };
        self.dialog = Some(Dialog::NewRequest {
            dir,
            form: NameForm::new("", ""),
            kind,
            method: "GET".into(),
            url,
            curl: None,
        });
    }

    pub(super) fn clone_dialog(&mut self, path: PathBuf, directory: bool) {
        let parent = path.parent().map(Path::to_owned).unwrap_or_default();
        let name = fsops::next_copy_name(&self.title_of(&path), &self.sibling_titles(&parent));
        let filename = fsops::sanitize_name(&name);
        self.dialog = Some(Dialog::Clone {
            path,
            directory,
            form: NameForm::new(&name, &filename),
        });
    }

    pub(super) fn root_command(&mut self, ctx: &egui::Context, command: Command) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        match command {
            Command::NewRequest => self.new_request_dialog(root),
            Command::NewFolder => {
                self.dialog = Some(Dialog::NewFolder {
                    parent: root,
                    form: NameForm::new_folder(),
                })
            }
            Command::Run => self.run_collection(ctx),
            Command::Git => self.show_git(),
            Command::Paste => self.paste(ctx, root),
            Command::Rename => {
                self.dialog = Some(Dialog::RenameCollection {
                    name: self.c.sidebar.tree.title.clone(),
                    touched: false,
                    focus: true,
                })
            }
            Command::Reveal => self.reveal(&root),
            Command::OpenInTerminal => self.open_in_terminal(&root),
            Command::Settings => self.c.page = Page::Overview,
            Command::Collapse => self.c.sidebar.collapse_all(),
            Command::Share => self.open_share(),
            Command::GenerateDocs => self.open_docs(),
            Command::Clone => self.clone_collection_dialog(),
            Command::Copy
            | Command::Info
            | Command::Delete
            | Command::GenerateCode
            | Command::CreateExample
            | Command::Ignore => {}
            Command::Remove => self.request_remove(vec![root]),
            Command::MoveToWorkspace => self.request_move(root),
            Command::CreateMockServer => self.create_mock_for(root),
            Command::OpenApiSync => self.open_openapi_sync(),
        }
    }

    pub(super) fn item_command(
        &mut self,
        ctx: &egui::Context,
        command: Command,
        path: PathBuf,
        directory: bool,
    ) {
        if self.c.root.is_none() {
            return;
        }
        let parent = path.parent().map(Path::to_owned).unwrap_or_default();
        match command {
            Command::NewRequest if directory => self.new_request_dialog(path),
            Command::NewFolder if directory => {
                self.dialog = Some(Dialog::NewFolder {
                    parent: path,
                    form: NameForm::new_folder(),
                })
            }
            Command::NewRequest | Command::NewFolder => {}
            Command::Clone => {
                // One click, like Bruno's sidebar: the next free "copy" name.
                let name =
                    fsops::next_copy_name(&self.title_of(&path), &self.sibling_titles(&parent));
                self.copy_into(ctx, &path, &parent, &name, Target::Unique, "cloned!");
            }
            Command::Copy => {
                self.toasts
                    .success(format!("{} copied", type_label(directory)));
                // Also on the system clipboard, so that Cmd/Ctrl+V always
                // reaches the sidebar as a paste event.
                ctx.copy_text(path.display().to_string());
                self.clipboard = Some(path);
            }
            Command::Paste => self.paste(ctx, if directory { path } else { parent }),
            Command::Rename => {
                let name = self.title_of(&path);
                let filename = if directory {
                    path.file_name()
                } else {
                    path.file_stem()
                }
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
                // The raw name, so that an unchanged form compares equal.
                let form = NameForm::new(&name, &filename);
                self.dialog = Some(Dialog::Rename {
                    path,
                    directory,
                    name,
                    filename,
                    form,
                });
            }
            Command::Reveal => self.reveal(&path),
            Command::OpenInTerminal => self.open_in_terminal(&path),
            Command::Info => {
                self.dialog = Some(Dialog::Info {
                    directory,
                    name: self.title_of(&path),
                    filename: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    path,
                })
            }
            Command::Delete => {
                self.dialog = Some(Dialog::Delete {
                    name: self.title_of(&path),
                    path,
                    directory,
                })
            }
            Command::GenerateCode if !directory => self.generate_code_for(ctx, &path),
            Command::GenerateCode => {}
            Command::CreateExample if !directory => self.create_example_dialog(ctx, path),
            Command::CreateExample => {}
            Command::Run if directory => self.run_folder(ctx, Some(&path)),
            Command::Run => self.run_item(ctx, path),
            Command::Ignore if directory => self.ignore_dialog(path),
            Command::Ignore => {}
            Command::Settings if directory => self.open_folder_settings(path, None),
            Command::Git
            | Command::Settings
            | Command::Collapse
            | Command::Share
            | Command::GenerateDocs
            | Command::Remove
            | Command::MoveToWorkspace
            | Command::CreateMockServer
            | Command::OpenApiSync => {}
        }
    }

    fn reveal(&mut self, path: &Path) {
        if fsops::reveal(path).is_err() {
            self.toasts.error("Error opening the folder");
        }
    }

    fn paste(&mut self, ctx: &egui::Context, dir: PathBuf) {
        let Some(source) = self.clipboard.clone() else {
            return;
        };
        if !source.exists() {
            self.clipboard = None;
            self.toasts.error("No item in clipboard");
            return;
        }
        let name = fsops::next_copy_name(&self.title_of(&source), &self.sibling_titles(&dir));
        let pasted = self.copy_into(ctx, &source, &dir, &name, Target::Unique, "");
        if pasted {
            self.toasts.success("Item pasted successfully");
        }
    }

    /// Copy `source` into `dir`, then refresh, reveal and open the copy.
    /// `cloned` is the success toast suffix ("cloned!"), empty for none.
    fn copy_into(
        &mut self,
        ctx: &egui::Context,
        source: &Path,
        dir: &Path,
        name: &str,
        target: Target,
        cloned: &str,
    ) -> bool {
        let Some(root) = self.c.root.clone() else {
            return false;
        };
        let directory = source.is_dir();
        // Like Bruno, a clone copies the open tab's unsaved edits.
        let draft = if cloned.is_empty() || directory {
            None
        } else {
            match self.draft_text(source) {
                Ok(draft) => draft,
                Err(error) => {
                    self.toasts.error(format!(
                        "An error occurred while cloning the request: {error:#}"
                    ));
                    return false;
                }
            }
        };
        let result = match draft.as_deref() {
            Some(draft) => fsops::copy_item_with(&root, source, dir, name, target, Some(draft)),
            None => fsops::copy_item(&root, source, dir, name, target),
        };
        match result {
            Ok(path) => {
                if !cloned.is_empty() {
                    self.toasts
                        .success(format!("{} {cloned}", type_label(directory)));
                }
                self.c.sidebar.reveal(&path);
                self.rescan(ctx);
                // Bruno's OPEN_REQUEST task: a preview tab (preview ?? true).
                if !directory {
                    self.open_preview(ctx, &path);
                }
                true
            }
            Err(error) => {
                let message = if cloned.is_empty() {
                    "An error occurred while pasting the item".to_owned()
                } else {
                    format!(
                        "An error occurred while cloning the {}",
                        type_label(directory).to_lowercase()
                    )
                };
                self.toasts.error(format!("{message}: {error:#}"));
                false
            }
        }
    }

    /// The file text of a request tab's unsaved edits, if `path` is open in a
    /// tab with changes.
    fn draft_text(&self, path: &Path) -> Result<Option<String>> {
        let Some(tab) = self
            .c
            .tabs
            .iter()
            .find(|tab| tab.dirty && tab.path() == Some(path))
        else {
            return Ok(None);
        };
        let Some((_, doc)) = &tab.file else {
            return Ok(None);
        };
        let mut doc = doc.clone();
        doc.request = Self::prepared(tab);
        Ok(Some(doc.render()?))
    }

    /// Point open tabs at the item's new location after a rename.
    fn retarget(&mut self, old: &Path, new: &Path) {
        self.retarget_examples(old, new);
        let moved = |path: &Path| -> Option<PathBuf> {
            let rest = path.strip_prefix(old).ok()?;
            Some(if rest.as_os_str().is_empty() {
                new.to_owned()
            } else {
                new.join(rest)
            })
        };
        let mut failed = None;
        for tab in &mut self.c.tabs {
            let Some((path, doc)) = &tab.file else {
                continue;
            };
            let Some(target) = moved(path) else { continue };
            match Document::open(&target) {
                Ok(doc_new) => {
                    if tab.dirty {
                        if tab.request.name == doc.request.name {
                            tab.request.name.clone_from(&doc_new.request.name);
                        }
                    } else {
                        tab.request = doc_new.request.clone();
                        crate::query::on_open(&mut tab.request);
                    }
                    tab.file = Some((target, doc_new));
                }
                Err(error) => failed = Some(format!("{} — {error:#}", target.display())),
            }
        }
        if let Some(path) = self.c.ws.doc.path.as_deref().and_then(moved) {
            self.c.ws.doc.path = Some(path);
        }
        if let Some(path) = self.c.grpc.doc.path.as_deref().and_then(moved) {
            self.c.grpc.doc.path = Some(path);
        }
        if let Some(path) = self.clipboard.as_deref().and_then(moved) {
            self.clipboard = Some(path);
        }
        for path in &mut self.closed_tabs {
            if let Some(target) = moved(path) {
                *path = target;
            }
        }
        if let Some(error) = failed {
            self.error = Some(error);
        }
    }

    /// Close tabs of a deleted item without asking: their files are gone.
    pub(super) fn forget(&mut self, deleted: &Path) {
        self.forget_examples(deleted);
        let ids: Vec<u64> = self
            .c
            .tabs
            .iter()
            .filter(|tab| tab.path().is_some_and(|p| p.starts_with(deleted)))
            .map(|tab| tab.id)
            .collect();
        if !ids.is_empty() {
            self.close_now(&ids, false);
        }
        if self
            .c
            .ws
            .doc
            .path
            .as_deref()
            .is_some_and(|p| p.starts_with(deleted))
        {
            self.c.ws = Default::default();
            if self.c.page == Page::WebSocket {
                self.c.page = Page::Overview;
            }
        }
        if self
            .c
            .grpc
            .doc
            .path
            .as_deref()
            .is_some_and(|p| p.starts_with(deleted))
        {
            self.c.grpc = Default::default();
            if self.c.page == Page::Grpc {
                self.c.page = Page::Overview;
            }
        }
        if self
            .clipboard
            .as_deref()
            .is_some_and(|p| p.starts_with(deleted))
        {
            self.clipboard = None;
        }
        self.closed_tabs.retain(|p| !p.starts_with(deleted));
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let root = self.c.root.clone().unwrap_or_default();
        let extension = fsops::Format::of(&root).extension();
        let modal = Modal::new(Id::new("item-dialog")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.spacing_mut().item_spacing.y = 6.;
            match &mut dialog {
                Dialog::NewRequest {
                    dir,
                    form,
                    kind,
                    method,
                    url,
                    curl,
                } => {
                    title(ui, "New Request");
                    ui.label(RichText::new("Type").strong());
                    ui.horizontal(|ui| {
                        let from_curl = curl.is_some();
                        if ui.radio(!from_curl && *kind == RequestKind::Http, "HTTP").clicked() {
                            *kind = RequestKind::Http;
                            *curl = None;
                        }
                        if ui
                            .radio(!from_curl && *kind == RequestKind::Graphql, "GraphQL")
                            .clicked()
                        {
                            *kind = RequestKind::Graphql;
                            *curl = None;
                        }
                        if ui
                            .radio(!from_curl && *kind == RequestKind::Grpc, "gRPC")
                            .clicked()
                        {
                            *kind = RequestKind::Grpc;
                            *curl = None;
                        }
                        if ui
                            .radio(!from_curl && *kind == RequestKind::WebSocket, "WebSocket")
                            .clicked()
                        {
                            *kind = RequestKind::WebSocket;
                            *curl = None;
                        }
                        if ui.radio(from_curl, "From cURL").clicked() && !from_curl {
                            *curl = Some(CurlForm::default());
                        }
                    });
                    ui.add_space(6.);
                    let top = *dir == root;
                    let mut enter = form.show(
                        ui,
                        "Request Name",
                        "Request Name",
                        false,
                        top,
                        Some(extension),
                    );
                    ui.add_space(6.);
                    if let Some(form_curl) = curl.as_mut() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("cURL Command").strong());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ComboBox::from_id_salt("new-request-curl-type")
                                    .width(96.)
                                    .selected_text(if form_curl.graphql { "GraphQL" } else { "HTTP" })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut form_curl.graphql, false, "HTTP");
                                        ui.selectable_value(&mut form_curl.graphql, true, "GraphQL");
                                    });
                            });
                        });
                        let text = ui.add(
                            TextEdit::multiline(&mut form_curl.command)
                                .code_editor()
                                .hint_text("Enter cURL request here..")
                                .desired_rows(6)
                                .desired_width(f32::INFINITY),
                        );
                        if text.changed() {
                            form_curl.invalid = false;
                            form_curl.detect.changed(ui.ctx());
                        }
                        // Detected once typing rests, so a long command
                        // never parses on each key.
                        if form_curl.detect.due(ui.ctx()) {
                            if let Some(graphql) = crate::curl::detect_graphql(&form_curl.command) {
                                form_curl.graphql = graphql;
                            }
                        }
                        if form_curl.invalid {
                            ui.colored_label(red(), crate::curl::invalid_message(&form_curl.command));
                        }
                    } else {
                        ui.label(RichText::new("URL").strong());
                        ui.horizontal(|ui| {
                            if *kind == RequestKind::Http {
                                let picker = ui.add(
                                    Button::new(
                                        RichText::new(method.as_str()).color(method_color(method)),
                                    )
                                    .min_size(vec2(72., 0.)),
                                );
                                Popup::menu(&picker).show(|ui| {
                                    for m in crate::editor::METHODS {
                                        ui.selectable_value(
                                            method,
                                            m.to_string(),
                                            RichText::new(m).color(method_color(m)),
                                        );
                                    }
                                });
                            }
                            let url_id = ui.id().with("new-request-url");
                            // Bruno's handlePaste: a cURL command switches to
                            // From cURL with the command in its box.
                            if ui.memory(|m| m.has_focus(url_id)) {
                                let pasted = ui.input_mut(|i| {
                                    let at = i.events.iter().position(|e| {
                                        matches!(e, egui::Event::Paste(t) if crate::curl::is_curl(t))
                                    })?;
                                    match i.events.remove(at) {
                                        egui::Event::Paste(text) => Some(text),
                                        _ => None,
                                    }
                                });
                                if let Some(text) = pasted {
                                    *curl = Some(CurlForm::new(text));
                                }
                            }
                            let input = ui.add(
                                TextEdit::singleline(url)
                                    .id(url_id)
                                    .hint_text("Request URL")
                                    .desired_width(f32::INFINITY),
                            );
                            enter |= input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        });
                    }
                    let (cancel, create) = footer(ui, Some(form), "Create");
                    if cancel {
                        keep = false;
                    } else if (create || (enter && curl.is_none())) && form.submit(false, top) {
                        let created = match curl.as_mut() {
                            Some(form_curl) => {
                                match crate::curl::request_from_curl(&form_curl.command, form_curl.graphql) {
                                    Some(mut request) => {
                                        request.name = form.name.trim().to_owned();
                                        if request.auth_type == "none" {
                                            request.auth_type = "inherit".into();
                                        }
                                        Some(fsops::create_request_from(
                                            &root,
                                            dir,
                                            &form.filename,
                                            request,
                                        ))
                                    }
                                    None => {
                                        form_curl.invalid = true;
                                        None
                                    }
                                }
                            }
                            None => Some(fsops::create_request(
                                &root,
                                dir,
                                &form.name,
                                &form.filename,
                                *kind,
                                method,
                                url.trim(),
                            )),
                        };
                        match created {
                            Some(Ok(path)) => {
                                self.toasts.success("New request created!");
                                self.c.sidebar.reveal(&path);
                                self.rescan(ctx);
                                // Bruno's OPEN_REQUEST task: a preview tab.
                                self.open_preview(ctx, &path);
                                keep = false;
                            }
                            Some(Err(error)) => self.toasts.error(format!("{error:#}")),
                            None => {}
                        }
                    }
                }
                Dialog::NewFolder { parent, form } => {
                    title(ui, "New Folder");
                    let top = *parent == root;
                    let enter = form.show(ui, "Folder Name", "", true, top, None);
                    let (cancel, create) = footer(ui, Some(form), "Create");
                    if cancel {
                        keep = false;
                    } else if (create || enter) && form.submit(true, top) {
                        match fsops::create_folder(&root, parent, &form.name, &form.filename) {
                            Ok(path) => {
                                self.toasts.success("New folder created!");
                                self.c.sidebar.expand(parent);
                                self.c.sidebar.reveal(&path);
                                self.rescan(ctx);
                                keep = false;
                            }
                            Err(error) => self.toasts.error(format!("{error:#}")),
                        }
                    }
                }
                Dialog::Rename {
                    path,
                    directory,
                    name,
                    filename,
                    form,
                } => {
                    let label = type_label(*directory);
                    title(ui, &format!("Rename {label}"));
                    let top = path.parent() == Some(root.as_path());
                    let enter = form.show(
                        ui,
                        &format!("{label} Name"),
                        "",
                        *directory,
                        top,
                        (!*directory).then_some(extension),
                    );
                    let (cancel, rename) = footer(ui, Some(form), "Rename");
                    if cancel {
                        keep = false;
                    } else if (rename || enter) && form.submit(*directory, top) {
                        let unchanged_file = form.filename.trim() == filename.as_str();
                        if form.name == *name && unchanged_file {
                            keep = false;
                        } else {
                            let new_file = (!unchanged_file).then_some(form.filename.as_str());
                            match fsops::rename_item(&root, path, &form.name, new_file) {
                                Ok(target) => {
                                    self.toasts.success("Item renamed successfully");
                                    self.retarget(path, &target);
                                    self.rescan(ctx);
                                    keep = false;
                                }
                                Err(error) => self.toasts.error(format!("{error:#}")),
                            }
                        }
                    }
                }
                Dialog::Clone {
                    path,
                    directory,
                    form,
                } => {
                    let label = type_label(*directory);
                    title(ui, &format!("Clone {label}"));
                    let parent = path.parent().map(Path::to_owned).unwrap_or_default();
                    let top = parent == root;
                    let enter = form.show(
                        ui,
                        &format!("{label} Name"),
                        "Enter Item name",
                        *directory,
                        top,
                        (!*directory).then_some(extension),
                    );
                    let (cancel, clone) = footer(ui, Some(form), "Clone");
                    if cancel {
                        keep = false;
                    } else if (clone || enter) && form.submit(*directory, top) {
                        let (path, name, filename) =
                            (path.clone(), form.name.clone(), form.filename.clone());
                        keep = !self.copy_into(
                            ctx,
                            &path,
                            &parent,
                            &name,
                            Target::Exact(&filename),
                            "cloned!",
                        );
                    }
                }
                Dialog::RenameCollection {
                    name,
                    touched,
                    focus,
                } => {
                    title(ui, "Rename Collection");
                    ui.label(RichText::new("Name").strong());
                    let input = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        input.request_focus();
                    }
                    let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if *touched && name.is_empty() {
                        ui.colored_label(red(), "name is required");
                    }
                    let (cancel, rename) = footer(ui, None, "Rename");
                    if cancel {
                        keep = false;
                    } else if rename || enter {
                        *touched = true;
                        if !name.is_empty() {
                            match fsops::rename_collection(&root, name) {
                                Ok(()) => {
                                    // Bruno's updateRecentCollectionName.
                                    if crate::workspaces::rename_recent(
                                        &mut self.prefs.recent_collections,
                                        &root,
                                        name,
                                    ) {
                                        let _ = self.prefs.save();
                                    }
                                    self.toasts.success("Collection renamed!");
                                    self.rescan(ctx);
                                    keep = false;
                                }
                                Err(error) => self.toasts.error(format!("{error:#}")),
                            }
                        }
                    }
                }
                Dialog::Info {
                    directory,
                    name,
                    filename,
                    path,
                } => {
                    // Bruno's CollectionItemInfo: no footer, the header's
                    // close button.
                    ui.horizontal(|ui| {
                        title(ui, "Info");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if Icon::X.button(ui, "Close").clicked() {
                                keep = false;
                            }
                        });
                    });
                    Grid::new("item-info")
                        .num_columns(2)
                        .spacing(vec2(16., 8.))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{} Name", type_label(*directory)))
                                    .color(muted()),
                            );
                            ui.add(Label::new(format!(": {name}")).truncate())
                                .on_hover_text(name.as_str());
                            ui.end_row();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(kind_hint(*directory)).color(muted()));
                                ui.label(RichText::new("(on filesystem)").color(muted()).size(11.));
                                ui.label(RichText::new("ⓘ").color(muted()).size(11.))
                                    .on_hover_text(if *directory {
                                        "The name of the folder on your filesystem."
                                    } else {
                                        "Bruno saves each request as a file in your collection's folder."
                                    });
                            });
                            ui.add(Label::new(format!(": {filename}")).truncate())
                                .on_hover_text(format!("{filename}\n{}", path.display()));
                            ui.end_row();
                        });
                }
                Dialog::Delete {
                    path,
                    directory,
                    name,
                } => {
                    title(ui, &format!("Delete {}", type_label(*directory)));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label("Are you sure you want to delete ");
                        ui.label(RichText::new(name.as_str()).strong());
                        ui.label("?");
                    });
                    ui.add_space(14.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if danger_button(ui, "Delete") {
                                self.delete_in_background(ctx, &root, path, name);
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                }
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    /// Delete a sidebar item off the UI thread; [`App::item_deleted`]
    /// takes the outcome.
    pub(super) fn delete_in_background(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        path: &Path,
        name: &str,
    ) {
        self.delete_all_in_background(
            ctx,
            vec![(root.to_owned(), path.to_owned(), name.to_owned())],
        );
    }

    /// Delete sidebar items one after the other off the UI thread (one
    /// at a time, so that renumbering a shared folder never races). The
    /// job counts as a sidebar job until its last item's answer, so quit
    /// waits for the renumbering to finish.
    pub(super) fn delete_all_in_background(
        &mut self,
        ctx: &egui::Context,
        items: Vec<(PathBuf, PathBuf, String)>,
    ) {
        if items.is_empty() {
            return;
        }
        self.side_state.jobs += 1;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.runtime.spawn_blocking(move || {
            // Each collection's ignore list is read once for the job.
            let mut ignores: HashMap<PathBuf, Vec<String>> = HashMap::new();
            let count = items.len();
            for (n, (root, path, name)) in items.into_iter().enumerate() {
                let ignore = ignores
                    .entry(root.clone())
                    .or_insert_with(|| crate::collconfig::ignore_list(&root));
                let result =
                    fsops::delete_item_with(&root, &path, ignore).map_err(|e| format!("{e:#}"));
                // Renumbering can fail after the item is gone.
                let gone = std::fs::symlink_metadata(&path).is_err();
                let _ = tx.send(Event::ItemDeleted(Box::new(ItemDeleted {
                    root,
                    path,
                    name,
                    gone,
                    result,
                    last: n + 1 == count,
                })));
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn item_deleted(&mut self, ctx: &egui::Context, deleted: ItemDeleted) {
        if deleted.last {
            self.side_state.jobs = self.side_state.jobs.saturating_sub(1);
        }
        // Routed to its collection's state, parked or active.
        if deleted.gone && self.c.root.as_deref() == Some(deleted.root.as_path()) {
            self.forget(&deleted.path);
            self.rescan(ctx);
        }
        if let Err(error) = deleted.result {
            // Bruno's DeleteCollectionItems (one item or several) shows
            // the error's message alone, the item's name only without one.
            if error.trim().is_empty() {
                self.toasts
                    .error(format!("Error deleting {}", deleted.name));
            } else {
                self.toasts.error(error);
            }
        }
    }
}

/// A sidebar item's delete, done off the UI thread.
pub(super) struct ItemDeleted {
    pub(super) root: PathBuf,
    path: PathBuf,
    name: String,
    /// The item is no longer on disk (also when renumbering failed).
    gone: bool,
    result: std::result::Result<(), String>,
    /// The job's last item: the job is done.
    last: bool,
}
