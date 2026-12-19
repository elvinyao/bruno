mod collection;
mod document;
mod editor;
mod hooks;
use crate::app::FileAction;
pub(crate) use document::Document;
mod wire;

use crate::{
    theme::{self, accent, green, red},
    workspace::Selection,
};
use anyhow::Result;
use collection::Collection;
use document::Row;
use eframe::egui::{self, Button, ComboBox, Key, ScrollArea, TextEdit, Ui};
use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, task::JoinHandle};
use wire::Method;

enum Event {
    Methods(Result<Vec<Method>>),
    Output(String),
    Script {
        passed: usize,
        failed: usize,
        error: bool,
        text: String,
    },
    Finished(Result<()>, Duration),
}

struct Job {
    task: JoinHandle<()>,
    events: mpsc::Receiver<Event>,
    input: Option<tokio::sync::mpsc::Sender<String>>,
    started: Instant,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
struct Response {
    passed: usize,
    failed_tests: usize,
    script_errors: usize,
    text: String,
    lines: Vec<std::ops::Range<usize>>,
    status: String,
    failed: bool,
}

impl Response {
    // Index only the newly delivered chunk. Bound each row so even a
    // single large bytes field stays cheap to lay out while scrolling.
    fn append(&mut self, text: &str) {
        let base = self.text.len();
        let mut start = base;
        self.text.push_str(text);
        self.text.push('\n');
        for (offset, ch) in text.char_indices() {
            let pos = base + offset;
            if ch == '\n' {
                self.lines.push(start..pos);
                start = pos + 1;
            } else if pos - start >= 1024 {
                self.lines.push(start..pos);
                start = pos;
            }
        }
        self.lines.push(start..self.text.len() - 1);
    }

    fn finish(&mut self, result: Result<()>, elapsed: Duration) {
        self.failed = result.is_err();
        let label = match result {
            Ok(()) => "0 OK".to_owned(),
            Err(e) => {
                if let Some(status) = e.downcast_ref::<tonic::Status>() {
                    self.append(status.message());
                    self.append(&wire::display_metadata("Trailers", status.metadata()));
                    format!("{} {:?}", status.code() as i32, status.code())
                } else {
                    self.append(&format!("{e:#}"));
                    "Call failed".into()
                }
            }
        };
        self.status = format!("{label}    {} ms", elapsed.as_millis());
    }

    fn show(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.strong("Response");
            ui.colored_label(if self.failed { red() } else { green() }, &self.status);
            if !self.text.is_empty() && ui.button("Copy").clicked() {
                ui.ctx().copy_text(self.text.clone());
            }
        });
        if self.passed + self.failed_tests + self.script_errors > 0 {
            let color = if self.failed_tests + self.script_errors > 0 {
                red()
            } else {
                green()
            };
            ui.colored_label(
                color,
                format!(
                    "Tests    {} passed    {} failed    {} script errors",
                    self.passed, self.failed_tests, self.script_errors
                ),
            );
        }
        ui.separator();
        let height = ui.text_style_height(&egui::TextStyle::Monospace);
        ScrollArea::both()
            .id_salt("grpc-replies")
            .stick_to_bottom(true)
            .show_rows(ui, height, self.lines.len(), |ui, rows| {
                for range in &self.lines[rows] {
                    let line = &self.text[range.clone()];
                    ui.add(
                        egui::Label::new(egui::RichText::new(line).monospace())
                            .selectable(true)
                            .extend(),
                    );
                }
            });
    }
}

pub struct Workspace {
    session: hooks::Session,
    pub(crate) doc: Document,
    pub(crate) file_action: Option<FileAction>,
    /// Set when the user asks for the collection's Protobuf settings.
    pub(crate) open_protobuf_settings: bool,
    include: String,
    methods: Vec<Method>,
    auto_load: bool,
    selected: usize,
    tab: editor::Tab,
    script_phase: usize,
    job: Option<Job>,
    response: Response,
    error: String,
    /// The collection's proto files (stored path, name, exists), read from
    /// bruno.json once each time the Collection menu opens.
    collection_protos: Option<Vec<(String, String, bool)>>,
    /// Enter was pressed in the URL field this frame: run, as Bruno's
    /// single-line editor does.
    url_enter: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            doc: Document::new(),
            session: Default::default(),
            file_action: None,
            open_protobuf_settings: false,
            include: String::new(),
            methods: Vec::new(),
            auto_load: false,
            url_enter: false,
            selected: 0,
            tab: editor::Tab::Messages,
            script_phase: 0,
            job: None,
            response: Response::default(),
            error: String::new(),
            collection_protos: None,
        }
    }
}

impl Workspace {
    /// Bruno's proto file picker: the collection's proto files, and a way
    /// to its Protobuf settings.
    fn collection_protos(&mut self, ui: &mut Ui, root: &Path) {
        let menu = ui.menu_button("Collection", |ui| {
            ui.set_min_width(220.);
            ui.weak("Collection proto files");
            let protos = self.collection_protos.get_or_insert_with(|| {
                crate::collconfig::read(root)
                    .map(|config| config.protobuf.proto_files)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|path| {
                        let exists = crate::collconfig::proto_file_exists(root, &path);
                        let name = crate::collconfig::resolved_name(root, &path);
                        (path, name, exists)
                    })
                    .collect()
            });
            if protos.is_empty() {
                ui.weak("No proto files added");
            }
            for (path, name, exists) in protos.iter() {
                let exists = *exists;
                let name = name.clone();
                let label = if exists {
                    egui::RichText::new(name)
                } else {
                    egui::RichText::new(format!("{name}  !")).color(crate::theme::red())
                };
                let selected = self.doc.request.proto == *path;
                let response = ui
                    .selectable_label(selected, label)
                    .on_hover_text(if exists {
                        path.clone()
                    } else {
                        format!("{path} — Proto file not found")
                    });
                if response.clicked() {
                    if exists {
                        self.doc.request.proto.clone_from(path);
                        self.methods.clear();
                        self.auto_load = true;
                    } else {
                        self.error = "Proto file not found".into();
                    }
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Protobuf settings").clicked() {
                self.open_protobuf_settings = true;
                ui.close();
            }
        });
        if menu.inner.is_none() {
            self.collection_protos = None;
        }
    }

    pub fn dirty(&self) -> bool {
        self.doc.dirty()
    }

    pub fn reset_call(&mut self) {
        self.session = Default::default();
        self.job = None;
        self.response = Response::default();
    }

    fn can_replace(&self) -> bool {
        !self.dirty()
            || rfd::MessageDialog::new()
                .set_title("Unsaved gRPC request")
                .set_description("Discard changes to the current gRPC request?")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
    }

    pub fn open(&mut self, doc: Document) {
        if self.can_replace() {
            *self = Self {
                session: self.session.clone(),
                auto_load: !doc.request.proto.is_empty(),
                doc,
                ..Default::default()
            };
        }
    }

    fn save(&mut self, root: Option<&Path>) -> Result<()> {
        let path = if let Some(path) = &self.doc.path {
            path.clone()
        } else {
            let yaml = root.is_some_and(|dir| {
                dir.join("opencollection.yml").exists() || dir.join("opencollection.yaml").exists()
            });
            let suffix = if yaml { "yml" } else { "bru" };
            let dialog =
                request_dialog(root).set_file_name(format!("{}.{suffix}", self.doc.request.name));
            let Some(mut path) = dialog.save_file() else {
                return Ok(());
            };
            if path.extension().is_none() {
                path.set_extension(suffix);
            }
            path
        };
        self.file_action = Some(FileAction::Save(path));
        self.error.clear();
        Ok(())
    }

    fn load(&mut self, rt: &Runtime, collection: Collection) {
        let proto = self.doc.request.proto.clone();
        let include = self.include.clone();
        let (tx, events) = mpsc::channel();
        let task = rt.spawn_blocking(move || {
            let _ = tx.send(Event::Methods(collection.compile(&proto, &include)));
        });
        self.job = Some(Job {
            task,
            events,
            input: None,
            started: Instant::now(),
        });
        self.methods.clear();
        self.error.clear();
    }

    fn reflect(&mut self, rt: &Runtime, collection: Collection) {
        let mut request = self.doc.request.clone();
        let (tx, events) = mpsc::channel();
        let session = self.session.clone();
        let task = rt.spawn(async move {
            let lookup = async {
                let (mut request, state, client) = tokio::task::spawn_blocking(move || {
                    let state = collection.resolve(&mut request)?;
                    let client =
                        crate::network::interactive(collection.root.as_deref(), &state.vars)?;
                    Ok::<_, anyhow::Error>((request, state, client))
                })
                .await??;
                let mut hooks = hooks::Hooks::new(state, session, tx.clone());
                hooks.prepare(&mut request, false).await?;
                wire::reflection::discover(&request, client).await
            };
            let result = tokio::time::timeout(Duration::from_secs(30), lookup)
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Server reflection timed out")));
            let _ = tx.send(Event::Methods(result));
        });
        self.job = Some(Job {
            task,
            events,
            input: None,
            started: Instant::now(),
        });
        self.methods.clear();
        self.error.clear();
    }

    fn method(&self) -> Option<&Method> {
        self.methods
            .iter()
            .find(|m| m.path == self.doc.request.method)
    }

    fn start(&mut self, rt: &Runtime, collection: Collection, method: Method) {
        let (tx, events) = mpsc::channel();
        let (input, rx) = tokio::sync::mpsc::channel(8);
        let streaming = method.descriptor.is_client_streaming();
        if !streaming {
            // This is the only producer and the channel is still empty.
            let _ = input.try_send(self.doc.message(self.selected));
        }
        let mut request = self.doc.request.clone();
        let session = self.session.clone();
        let started = Instant::now();
        let task = rt.spawn(async move {
            let run = async {
                let modules = collection
                    .root
                    .clone()
                    .filter(|_| collection.selection.modules);
                let (request, state, client) = tokio::task::spawn_blocking(move || {
                    let state = collection.resolve(&mut request)?;
                    let client =
                        crate::network::interactive(collection.root.as_deref(), &state.vars)?;
                    Ok::<_, anyhow::Error>((request, state, client))
                })
                .await??;
                let mut hooks = hooks::Hooks::new(state, session, tx.clone());
                hooks.modules = modules;
                wire::execute(method, request, rx, hooks, client, |text| {
                    let _ = tx.send(Event::Output(text));
                })
                .await
            };
            let result = tokio::time::timeout(Duration::from_secs(300), run)
                .await
                .unwrap_or_else(|_| {
                    Err(tonic::Status::deadline_exceeded("5 min call timeout").into())
                });
            let _ = tx.send(Event::Finished(result, started.elapsed()));
        });
        self.job = Some(Job {
            task,
            events,
            input: streaming.then_some(input),
            started,
        });
        self.error.clear();
        self.response = Response {
            status: if streaming { "Streaming" } else { "Sending" }.into(),
            ..Default::default()
        };
    }

    fn poll(&mut self, ui: &Ui) {
        let Some(job) = &self.job else {
            return;
        };
        ui.ctx().request_repaint_after(Duration::from_millis(40));
        loop {
            match job.events.try_recv() {
                Ok(Event::Methods(result)) => {
                    match result {
                        Ok(methods) => self.methods = methods,
                        Err(e) => self.error = format!("{e:#}"),
                    }
                    break;
                }
                Ok(Event::Output(text)) => {
                    self.response.append(&text);
                }
                Ok(Event::Script {
                    passed,
                    failed,
                    error,
                    text,
                }) => {
                    self.response.passed += passed;
                    self.response.failed_tests += failed;
                    self.response.script_errors += usize::from(error);
                    self.response.append(&text);
                }
                Ok(Event::Finished(result, elapsed)) => {
                    self.response.finish(result, elapsed);
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = "gRPC worker stopped".into();
                    break;
                }
            }
        }
        self.job = None;
    }

    fn controls(&mut self, ui: &mut Ui, rt: &Runtime, root: Option<&Path>, selection: &Selection) {
        let idle = self.job.is_none();
        ui.horizontal_wrapped(|ui| {
            ui.strong("gRPC");
            if ui.add_enabled(idle, Button::new("New")).clicked() && self.can_replace() {
                *self = Self {
                    session: self.session.clone(),
                    ..Default::default()
                };
            }
            if ui.add_enabled(idle, Button::new("Open…")).clicked() {
                if let Some(path) = request_dialog(root).pick_file() {
                    self.file_action = Some(FileAction::Open(path));
                }
            }
            ui.add(TextEdit::singleline(&mut self.doc.request.name).desired_width(150.));
            if ui.add_enabled(idle, Button::new("Save")).clicked() || (idle && shortcut(ui, Key::S))
            {
                if let Err(e) = self.save(root) {
                    self.error = format!("{e:#}");
                }
            }
            if self.dirty() {
                ui.colored_label(accent(), "Edited");
            }
            if let Some(path) = &self.doc.path {
                ui.add(egui::Label::new(path.to_string_lossy()).truncate())
                    .on_hover_text(path.display().to_string());
            }
        });
        let collection = Collection {
            root: root
                .filter(|dir| self.doc.path.as_ref().is_none_or(|p| p.starts_with(dir)))
                .map(Path::to_owned),
            path: self.doc.path.clone(),
            selection: selection.clone(),
        };
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Proto…").clicked() {
                    let mut dialog =
                        rfd::FileDialog::new().add_filter("Protocol Buffers", &["proto"]);
                    let base = collection
                        .root
                        .as_deref()
                        .or_else(|| self.doc.path.as_deref().and_then(Path::parent));
                    if let Some(dir) = base {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(path) = dialog.pick_file() {
                        let path = path.canonicalize().unwrap_or(path);
                        let file = base
                            .and_then(|dir| path.strip_prefix(dir).ok())
                            .unwrap_or(&path);
                        self.doc.request.proto = file.to_string_lossy().into_owned();
                        self.auto_load = true;
                    }
                }
                if let Some(root) = collection.root.clone() {
                    self.collection_protos(ui, &root);
                }
                let width = (ui.available_width() - 185.).max(100.) * 0.5;
                let proto = ui.add(
                    TextEdit::singleline(&mut self.doc.request.proto)
                        .desired_width(width)
                        .hint_text("Collection proto files"),
                );
                let include = ui.add(
                    TextEdit::singleline(&mut self.include)
                        .desired_width(width)
                        .hint_text("Extra import folder"),
                );
                if proto.changed() || include.changed() {
                    self.methods.clear();
                }
                if idle && (ui.button("Load").clicked() || self.auto_load) {
                    self.auto_load = false;
                    self.load(rt, collection.clone());
                } else if idle
                    && ui
                        .button("Reflect")
                        .on_hover_text("Load RPC methods from the server using request metadata")
                        .clicked()
                {
                    self.reflect(rt, collection.clone());
                }
            });
            ui.horizontal(|ui| {
                let req = &mut self.doc.request;
                let width = (ui.available_width() - 145.) * 0.5;
                let url = crate::codeedit::var_field(
                    ui,
                    crate::codeedit::VarText::new(&mut req.url)
                        .id(ui.id().with("grpc-url"))
                        .hint("grpc://host:port"),
                    width,
                );
                self.url_enter = url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ComboBox::from_id_salt("grpc-method")
                    .width(width)
                    .truncate()
                    .selected_text(if req.method.is_empty() {
                        "Select method"
                    } else {
                        &req.method
                    })
                    .show_ui(ui, |ui| {
                        for method in &self.methods {
                            if ui
                                .selectable_label(method.path == req.method, &method.path)
                                .clicked()
                            {
                                req.method.clone_from(&method.path);
                                req.kind = method.kind().into();
                            }
                        }
                    });
                if let Some(method) = self.method() {
                    ui.colored_label(accent(), method.kind());
                } else if !self.methods.is_empty() {
                    ui.weak("Choose method");
                }
            });
        });
        self.actions(ui, rt, collection);
        self.url_enter = false;
    }

    fn actions(&mut self, ui: &mut Ui, rt: &Runtime, collection: Collection) {
        ui.horizontal_wrapped(|ui| {
            if let Some(job) = &mut self.job {
                ui.spinner();
                if let Some(input) = &job.input {
                    if theme::primary(ui, "Send").clicked() || shortcut(ui, Key::Enter) {
                        if let Err(e) = input.try_send(self.doc.message(self.selected)) {
                            self.error = e.to_string();
                        }
                    }
                    if ui.button("End stream").clicked() {
                        job.input = None;
                    }
                }
                if ui.button("Cancel").clicked() {
                    if !self.methods.is_empty() {
                        self.response.finish(
                            Err(tonic::Status::cancelled("Cancelled").into()),
                            job.started.elapsed(),
                        );
                    }
                    self.job = None;
                }
            } else if let Some(method) = self.method().cloned() {
                let button = if method.descriptor.is_client_streaming() {
                    "Connect"
                } else {
                    "Send"
                };
                let enter = std::mem::take(&mut self.url_enter);
                if theme::primary(ui, button).clicked() || shortcut(ui, Key::Enter) || enter {
                    self.start(rt, collection, method.clone());
                }
                ui.weak(format!(
                    "{} → {}",
                    method.descriptor.input().full_name(),
                    method.descriptor.output().full_name()
                ));
            } else {
                ui.weak("Load a proto file or use Reflect to choose a method.");
            }
            let request = &self.doc.request;
            if !request.scripts.is_empty() {
                ui.weak(format!("{} script phases", request.scripts.len()))
                    .on_hover_text(
                        request
                            .scripts
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
            }
        });
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        rt: &Runtime,
        root: Option<&Path>,
        selection: &Selection,
    ) {
        self.poll(ui);
        self.controls(ui, rt, root, selection);
        if !self.error.is_empty() {
            ui.horizontal(|ui| {
                if ui.button("Dismiss").clicked() {
                    self.error.clear();
                }
                ui.colored_label(red(), &self.error);
            });
        }
        ui.separator();
        ui.columns(2, |columns| {
            let left = &mut columns[0];
            // Per-document ids, so masked fields and editors of one file do
            // not carry their state over to the next.
            let key = self.doc.path.clone();
            left.push_id(("grpc-doc", key), |ui| self.edit_request(ui));
            self.response.show(&mut columns[1]);
        });
    }
}

/// The Save or Send Request keybinding.
fn shortcut(ui: &Ui, key: Key) -> bool {
    let action = if key == Key::S { "save" } else { "sendRequest" };
    ui.input_mut(|input| crate::prefs::keymap::consume(input, action))
}

fn request_dialog(root: Option<&Path>) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().add_filter("Bruno gRPC", &["bru", "yml", "yaml"]);
    if let Some(dir) = root {
        dialog.set_directory(dir)
    } else {
        dialog
    }
}

fn edit_metadata(ui: &mut Ui, rows: &mut Vec<Row>) {
    ui.horizontal(|ui| {
        if ui.button("+ Metadata").clicked() {
            rows.push(Row::default());
        }
        ui.weak("Use base64 for -bin values");
    });
    ScrollArea::vertical()
        .id_salt("grpc-metadata")
        .show(ui, |ui| {
            let mut remove = None;
            for (index, row) in rows.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let mut enabled = !row.disabled;
                    ui.checkbox(&mut enabled, "");
                    row.disabled = !enabled;
                    let width = ui.available_width() - 68.;
                    crate::codeedit::var_field(
                        ui,
                        crate::codeedit::VarText::new(&mut row.name)
                            .id(ui.id().with(("grpc-metadata-name", index)))
                            .hint("Name"),
                        width * 0.4,
                    );
                    crate::codeedit::var_field(
                        ui,
                        crate::codeedit::VarText::new(&mut row.value)
                            .id(ui.id().with(("grpc-metadata-value", index)))
                            .hint("Value"),
                        width * 0.6,
                    );
                    if ui.button("×").clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                rows.remove(index);
            }
        });
}

fn edit_messages(ui: &mut Ui, rows: &mut Vec<Row>, selected: &mut usize) {
    ui.horizontal_wrapped(|ui| {
        for i in 0..rows.len() {
            ui.selectable_value(selected, i, (i + 1).to_string());
        }
        if ui.button("+ Message").clicked() {
            *selected = rows.len();
            rows.push(Row::message(*selected + 1));
        }
        if !rows.is_empty() && ui.button("Remove").clicked() {
            rows.remove(*selected);
            *selected = (*selected).min(rows.len().saturating_sub(1));
        }
    });
    if let Some(row) = rows.get_mut(*selected) {
        ui.add(TextEdit::singleline(&mut row.name).desired_width(f32::INFINITY));
        ScrollArea::vertical()
            .id_salt(("grpc-message", *selected))
            .show(ui, |ui| {
                ui.push_id(("grpc-body", *selected), |ui| {
                    crate::codeedit::code(ui, &mut row.value, "", crate::codeedit::Mode::Json);
                });
            });
    } else {
        ui.weak("Empty message  {}");
    }
}

#[test]
fn workspace_renders_request_tabs_and_large_unicode_response() -> Result<()> {
    let ctx = egui::Context::default();
    let rt = Runtime::new()?;
    let mut workspace = Workspace::default();
    workspace.doc.request.metadata.push(Row::default());
    workspace.response.append(&"界".repeat(3000));
    workspace.response.finish(
        Err(tonic::Status::invalid_argument("bad input").into()),
        Duration::ZERO,
    );
    assert!(workspace.response.status.starts_with("3 InvalidArgument"));
    workspace.doc.request.set_auth("basic");
    workspace
        .doc
        .request
        .add_script("grpc:before-call-start", "console.log('demo');");
    for (tab, _) in editor::TABS {
        workspace.tab = tab;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(670., 540.),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                workspace.show(ui, &rt, None, &Selection::default());
                assert!(ui.min_rect().is_finite());
            });
        });
        assert!(!output.shapes.is_empty());
    }
    Ok(())
}
