mod cache;
mod collection;
mod document;
pub(crate) use document::{auth_keys as editor_auth_keys, bru_to_yml};
mod editor;
mod hooks;
pub(crate) mod picked;
pub(crate) mod pickers;
mod response;
mod sample;
use crate::app::FileAction;
pub(crate) use document::Document;
mod wire;

use crate::{
    theme::{self, accent, red, Icon},
    toast::{self, Kind as Toast},
    workspace::Selection,
};
use anyhow::Result;
use collection::Collection;
use document::Row;
use eframe::egui::{self, Button, Id, Key, ScrollArea, TextEdit, Ui};
use response::Response;
use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, task::JoinHandle};
use wire::Method;

/// Bruno's `REFLECTION_DEBOUNCE_MS`: reflect this long after the URL
/// stops changing.
const REFLECTION_DEBOUNCE: Duration = Duration::from_millis(3000);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Proto,
    Reflection,
}

enum Event {
    /// Loaded methods, where from, and the cache key to keep them under
    /// (for reflection, the interpolated URL, as Bruno keys its cache).
    Methods(Result<Vec<Method>>, Source, Option<String>),
    /// Methods restored from the cache: shown without a toast.
    Cached(Vec<Method>, Source),
    Output(wire::Output),
    Script {
        passed: usize,
        failed: usize,
        error: bool,
        text: String,
        /// The hook phase, the 0-based message it ran for, and its tests.
        phase: &'static str,
        message: Option<usize>,
        tests: Vec<bruno_script::TestResult>,
        /// The script's error, for the errors card.
        error_text: Option<String>,
    },
    Finished(Result<()>, Duration),
    Grpcurl(Result<String>),
}

/// What a background job does, so each part of the UI reacts only to its
/// own kind (a grpcurl build is neither a call to cancel nor a load).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum JobKind {
    /// Loading methods: the refresh icon spins.
    Load,
    /// A call: Cancel, Send and End stream apply.
    Call,
    /// Building the grpcurl command.
    Grpcurl,
}

struct Job {
    task: JoinHandle<()>,
    events: mpsc::Receiver<Event>,
    input: Option<tokio::sync::mpsc::Sender<String>>,
    started: Instant,
    kind: JobKind,
}

/// The methods the cache keeps for `key` that still hold the saved
/// `method` (read on a worker thread).
fn cached(key: Option<&str>, method: &str) -> Option<Vec<Method>> {
    cache::restore(&cache::dir()?, key?, method)
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct Workspace {
    session: hooks::Session,
    /// The collection's engine, for OAuth 2.0 (set by the app each frame).
    pub(crate) engine: Option<crate::engine::Engine>,
    oauth: crate::oauth2::Panel,
    pub(crate) doc: Document,
    pub(crate) file_action: Option<FileAction>,
    /// The sidebar's "Run" (B19): start the call once a method is known.
    pub(crate) run: bool,
    /// What waits for "Discard changes to the current gRPC request?": a
    /// new request (None) or this document.
    discard: Option<Option<Box<Document>>>,
    /// Set when the user asks for the collection's Protobuf settings.
    pub(crate) open_protobuf_settings: bool,
    methods: Vec<Method>,
    /// Methods come from server reflection, not a proto file (Bruno's
    /// Mode switch). A request with no proto file uses reflection.
    reflection: bool,
    auto_load: bool,
    tab: editor::Tab,
    script_phase: usize,
    /// The Docs tab shows its editor rather than the preview.
    docs_editing: bool,
    job: Option<Job>,
    response: Response,
    error: String,
    picker: pickers::State,
    /// Reflect once the URL has been still this long.
    reflect_at: Option<Instant>,
    /// The environment the methods were loaded under.
    environment: Option<Option<String>>,
    /// The message the prettify shortcut formats.
    focused_message: usize,
    /// The generated grpcurl command, while its dialog is open.
    grpcurl: Option<String>,
    /// Enter was pressed in the URL field this frame: run, as Bruno's
    /// single-line editor does.
    url_enter: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            doc: Document::new(),
            session: Default::default(),
            engine: None,
            oauth: Default::default(),
            file_action: None,
            run: false,
            discard: None,
            open_protobuf_settings: false,
            methods: Vec::new(),
            reflection: true,
            auto_load: false,
            url_enter: false,
            tab: editor::Tab::Messages,
            script_phase: 0,
            docs_editing: false,
            job: None,
            response: Response::default(),
            error: String::new(),
            picker: Default::default(),
            reflect_at: None,
            environment: None,
            focused_message: 0,
            grpcurl: None,
        }
    }
}

impl Workspace {
    pub fn dirty(&self) -> bool {
        self.doc.dirty()
    }

    pub fn reset_call(&mut self) {
        self.session = Default::default();
        self.job = None;
        self.response = self.response.carry(Response::default());
    }

    /// Replace the page with `doc` (or a new request), once unsaved
    /// changes are discarded: with edits, the page asks first.
    fn replace(&mut self, doc: Option<Document>) {
        if self.dirty() {
            self.discard = Some(doc.map(Box::new));
            return;
        }
        let Some(doc) = doc else {
            *self = Self {
                session: self.session.clone(),
                ..Default::default()
            };
            return;
        };
        let proto = !doc.request.proto.is_empty();
        *self = Self {
            session: self.session.clone(),
            auto_load: proto || !doc.request.url.trim().is_empty(),
            reflection: !proto,
            doc,
            ..Default::default()
        };
    }

    pub fn open(&mut self, doc: Document) {
        self.replace(Some(doc));
    }

    /// Whether "Discard changes to the current gRPC request?" is up.
    pub fn discard_open(&self) -> bool {
        self.discard.is_some()
    }

    fn discard_dialog(&mut self, ctx: &egui::Context) {
        if self.discard.is_none() {
            return;
        }
        let mut choice = None;
        let modal = egui::Modal::new(Id::new("grpc-discard")).show(ctx, |ui| {
            ui.heading("Unsaved gRPC request");
            ui.label("Discard changes to the current gRPC request?");
            ui.horizontal(|ui| {
                if ui.button("Keep editing").clicked() {
                    choice = Some(false);
                }
                if ui.button("Discard").clicked() {
                    choice = Some(true);
                }
            });
        });
        if modal.should_close() {
            choice.get_or_insert(false);
        }
        match choice {
            Some(true) => {
                if let Some(doc) = self.discard.take() {
                    // Dropping the edits first, so the replace goes ahead.
                    self.doc = Document::new();
                    self.replace(doc.map(|d| *d));
                }
            }
            Some(false) => self.discard = None,
            None => {}
        }
    }

    /// Save to the request's file, or ask where (off the UI thread; the
    /// answer arrives in [`Self::picked`]).
    fn save(&mut self, ctx: &egui::Context, root: Option<&Path>) -> Result<()> {
        let Some(path) = &self.doc.path else {
            let yaml = root.is_some_and(|dir| {
                dir.join("opencollection.yml").exists() || dir.join("opencollection.yaml").exists()
            });
            let suffix = if yaml { "yml" } else { "bru" };
            let dialog =
                request_dialog(root).set_file_name(format!("{}.{suffix}", self.doc.request.name));
            // Through the picker's save_file, which tests answer.
            let save = crate::picker::save_file(ctx, dialog);
            crate::picker::open(ctx, Id::new("grpc-save-request"), move || {
                let mut path = save()?;
                if path.extension().is_none() {
                    path.set_extension(suffix);
                }
                Some(FileAction::Save(path))
            });
            return Ok(());
        };
        self.file_action = Some(FileAction::Save(path.clone()));
        self.error.clear();
        Ok(())
    }

    /// Save as the page's Save does (Remove Collection's transient Save).
    pub fn request_save(&mut self, ctx: &egui::Context, root: Option<&Path>) {
        if let Err(error) = self.save(ctx, root) {
            self.error = format!("{error:#}");
        }
    }

    /// The Save and Open… dialogs' answers.
    fn picked(&mut self, ctx: &egui::Context) {
        for id in ["grpc-save-request", "grpc-open-request"] {
            if let Some(action) = crate::picker::answer::<FileAction>(ctx, Id::new(id)) {
                self.file_action = Some(action);
                self.error.clear();
            }
        }
    }

    fn spawn_job(&mut self, task: JoinHandle<()>, events: mpsc::Receiver<Event>, kind: JobKind) {
        self.job = Some(Job {
            task,
            events,
            input: None,
            started: Instant::now(),
            kind,
        });
    }

    /// The running job is of this kind.
    fn job_is(&self, kind: JobKind) -> bool {
        self.job.as_ref().is_some_and(|job| job.kind == kind)
    }

    /// Load the methods of the proto file; unless `refresh`, from the
    /// cache when it holds them (read off the UI thread).
    fn load(&mut self, rt: &Runtime, collection: Collection, refresh: bool) {
        let key = cache::key(
            false,
            "",
            &self.doc.request.proto,
            collection.root.as_deref(),
        );
        let proto = self.doc.request.proto.clone();
        let method = self.doc.request.method.clone();
        let (tx, events) = mpsc::channel();
        let task = rt.spawn_blocking(move || {
            if !refresh {
                if let Some(methods) = cached(key.as_deref(), &method) {
                    let _ = tx.send(Event::Cached(methods, Source::Proto));
                    return;
                }
            }
            let _ = tx.send(Event::Methods(
                collection.compile(&proto, ""),
                Source::Proto,
                key,
            ));
        });
        self.spawn_job(task, events, JobKind::Load);
        self.error.clear();
    }

    /// Load the methods by server reflection; unless `refresh`, from the
    /// cache kept for the interpolated URL (each environment has its own).
    fn reflect(&mut self, rt: &Runtime, collection: Collection, refresh: bool) {
        let mut request = self.doc.request.clone();
        let method = request.method.clone();
        let (tx, events) = mpsc::channel();
        let session = self.session.clone();
        let task = rt.spawn(async move {
            let lookup = async {
                let oauth_collection = collection.clone();
                let (mut request, state, client) = tokio::task::spawn_blocking(move || {
                    let state = collection.resolve(&mut request)?;
                    let client =
                        crate::network::interactive(collection.root.as_deref(), &state.vars)?;
                    Ok::<_, anyhow::Error>((request, state, client))
                })
                .await??;
                let mut hooks = hooks::Hooks::new(state, session, tx.clone());
                hooks.oauth = oauth_collection.oauth(Some(client.network().clone()));
                let url = bruno_http::interpolate(&request.url, &hooks.vars());
                let key = cache::key(true, &url, "", None);
                if !refresh {
                    let (key, method) = (key.clone(), method.clone());
                    let found =
                        tokio::task::spawn_blocking(move || cached(key.as_deref(), &method))
                            .await?;
                    if found.is_some() {
                        return Ok(found);
                    }
                }
                hooks.prepare(&mut request, false).await?;
                let methods = wire::reflection::discover(&request, client).await?;
                let _ = tx.send(Event::Methods(Ok(methods), Source::Reflection, key));
                Ok(None)
            };
            match tokio::time::timeout(Duration::from_secs(30), lookup).await {
                Ok(Ok(Some(methods))) => {
                    let _ = tx.send(Event::Cached(methods, Source::Reflection));
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => {
                    let _ = tx.send(Event::Methods(Err(e), Source::Reflection, None));
                }
                Err(_) => {
                    let _ = tx.send(Event::Methods(
                        Err(anyhow::anyhow!("Server reflection timed out")),
                        Source::Reflection,
                        None,
                    ));
                }
            }
        });
        self.spawn_job(task, events, JobKind::Load);
        self.error.clear();
    }

    /// Bruno's `generateGrpcurlCommand`: the request resolved as for a
    /// call, without running its scripts.
    fn grpcurl(&mut self, rt: &Runtime, collection: Collection) {
        let request = &self.doc.request;
        if request.url.trim().is_empty() {
            self.toast_later(Toast::Error, "Please enter a valid gRPC server URL");
            return;
        }
        if request.method.is_empty() {
            self.toast_later(Toast::Error, "Please select a gRPC method");
            return;
        }
        let mut request = request.clone();
        let proto = (!self.reflection && !request.proto.trim().is_empty()).then(|| {
            collection
                .root
                .as_deref()
                .or_else(|| collection.path.as_deref().and_then(Path::parent))
                .unwrap_or(Path::new("."))
                .join(request.proto.trim())
        });
        let streaming = self.method().map_or(
            matches!(request.kind.as_str(), "client-streaming" | "bidi-streaming"),
            |m| m.descriptor.is_client_streaming(),
        );
        let (tx, events) = mpsc::channel();
        let session = self.session.clone();
        let task = rt.spawn(async move {
            let build = async {
                let oauth_collection = collection.clone();
                let (mut request, state) = tokio::task::spawn_blocking(move || {
                    let state = collection.resolve(&mut request)?;
                    Ok::<_, anyhow::Error>((request, state))
                })
                .await??;
                let mut hooks = hooks::Hooks::new(state, session, tx.clone());
                hooks.oauth = oauth_collection.oauth(None);
                hooks.prepare(&mut request, false).await?;
                let vars = hooks.vars();
                let headers: Vec<(String, String)> = request
                    .metadata
                    .iter()
                    .filter(|row| !row.disabled)
                    .map(|row| (row.name.clone(), row.value.clone()))
                    .collect();
                let messages: Vec<String> = request
                    .messages
                    .iter()
                    .map(|row| bruno_http::interpolate(&row.value, &vars))
                    .collect();
                let proto = proto.map(|p| bruno_files::paths::canonical(&p).unwrap_or(p));
                Ok(sample::grpcurl(&sample::Curl {
                    url: &request.url,
                    method: &request.method,
                    client_streaming: streaming,
                    headers: &headers,
                    messages: &messages,
                    proto: proto.as_deref(),
                }))
            };
            let _ = tx.send(Event::Grpcurl(build.await));
        });
        self.spawn_job(task, events, JobKind::Grpcurl);
    }

    /// Queue a toast; it shows on the next frame.
    fn toast_later(&mut self, kind: Toast, text: impl Into<String>) {
        self.picker.toasts.push((kind, text.into()));
    }

    fn method(&self) -> Option<&Method> {
        self.methods
            .iter()
            .find(|m| m.path == self.doc.request.method)
    }

    /// The method kind: the loaded method's, else the saved one.
    fn kind(&self) -> &str {
        match self.method() {
            Some(method) => method.kind(),
            None => &self.doc.request.kind,
        }
    }

    fn client_streaming(&self) -> bool {
        matches!(self.kind(), "client-streaming" | "bidi-streaming")
    }

    fn start(&mut self, rt: &Runtime, collection: Collection, method: Method) {
        let (tx, events) = mpsc::channel();
        let (input, rx) = tokio::sync::mpsc::channel(8);
        let streaming = method.descriptor.is_client_streaming();
        let server_streaming = method.descriptor.is_server_streaming();
        let kind = method.kind().to_owned();
        if !streaming {
            // This is the only producer and the channel is still empty.
            let _ = input.try_send(self.doc.message(0));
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
                let oauth_collection = collection.clone();
                let (request, state, client) = tokio::task::spawn_blocking(move || {
                    let state = collection.resolve(&mut request)?;
                    let client =
                        crate::network::interactive(collection.root.as_deref(), &state.vars)?;
                    Ok::<_, anyhow::Error>((request, state, client))
                })
                .await??;
                let mut hooks = hooks::Hooks::new(state, session, tx.clone());
                hooks.modules = modules;
                hooks.oauth = oauth_collection.oauth(Some(client.network().clone()));
                wire::execute(method, request, rx, hooks, client, |output| {
                    let _ = tx.send(Event::Output(output));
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
            kind: JobKind::Call,
        });
        self.error.clear();
        let next = Response::started(server_streaming || streaming);
        self.response = self.response.carry(next);
        let mut blocks = vec![crate::response::events::Block::Pairs(
            "Metadata".into(),
            self.doc
                .request
                .metadata
                .iter()
                .filter(|h| !h.disabled && !h.name.is_empty())
                .map(|h| (h.name.clone(), h.value.clone()))
                .collect(),
            String::new(),
        )];
        if !streaming {
            blocks.push(crate::response::events::Block::Text(
                "Message".into(),
                self.doc.message(0),
            ));
        }
        blocks.insert(
            0,
            crate::response::events::Block::Line(format!(
                "{} {}",
                self.doc.request.url, self.doc.request.method
            )),
        );
        self.response.timeline.push(
            crate::response::events::Event::new(crate::response::events::Kind::Request, blocks)
                .badge(kind),
        );
    }

    fn methods_loaded(
        &mut self,
        ctx: &egui::Context,
        result: Result<Vec<Method>>,
        source: Source,
        key: Option<String>,
    ) {
        match result {
            Ok(methods) => {
                if let (Some(key), Some(dir)) = (key, cache::dir()) {
                    let kept = methods.clone();
                    std::thread::spawn(move || {
                        let _ = cache::save(&dir, &key, &kept);
                    });
                }
                let from = match source {
                    Source::Proto => "proto file",
                    Source::Reflection => "reflection",
                };
                toast::post(
                    ctx,
                    Toast::Success,
                    format!("Loaded {} gRPC methods from {from}", methods.len()),
                );
                // Bruno's `reconcileSelectedMethod`: a saved method the
                // new list lacks is cleared (an empty list keeps it).
                if !methods.is_empty() && !methods.iter().any(|m| m.path == self.doc.request.method)
                {
                    self.doc.request.method.clear();
                    self.doc.request.kind.clear();
                }
                self.methods = methods;
                self.reflection = source == Source::Reflection;
            }
            Err(e) => {
                let text = match source {
                    Source::Proto => "Failed to load gRPC methods".to_owned(),
                    Source::Reflection => format!("Failed to load gRPC methods: {e:#}"),
                };
                toast::post(ctx, Toast::Error, text);
                self.methods.clear();
                self.error = format!("{e:#}");
            }
        }
    }

    fn poll(&mut self, ui: &Ui) {
        for (kind, text) in self.picker.toasts.drain(..) {
            toast::post(ui.ctx(), kind, text);
        }
        let Some(job) = &self.job else {
            return;
        };
        ui.ctx().request_repaint_after(Duration::from_millis(40));
        loop {
            match job.events.try_recv() {
                Ok(Event::Methods(result, source, key)) => {
                    self.methods_loaded(ui.ctx(), result, source, key);
                    break;
                }
                Ok(Event::Cached(methods, source)) => {
                    self.methods_cached(methods, source);
                    break;
                }
                Ok(Event::Grpcurl(result)) => {
                    match result {
                        Ok(command) => self.grpcurl = Some(command),
                        Err(e) => toast::post(ui.ctx(), Toast::Error, format!("{e:#}")),
                    }
                    break;
                }
                Ok(Event::Output(output)) => self.response.output(output),
                Ok(Event::Script {
                    passed,
                    failed,
                    error,
                    text,
                    phase,
                    message,
                    tests,
                    error_text,
                }) => {
                    if let Some(error_text) = &error_text {
                        self.response.script_error(phase, error_text);
                    }
                    self.response.add_tests(phase, message, tests);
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

    /// Cancel the running call, as Bruno's Cancel and method switch do.
    fn cancel(&mut self, ctx: &egui::Context) {
        if let Some(job) = self.job.take() {
            if job.kind == JobKind::Call {
                self.response.finish(
                    Err(tonic::Status::cancelled("Cancelled").into()),
                    job.started.elapsed(),
                );
                toast::post(ctx, Toast::Success, "gRPC connection cancelled");
            }
        }
    }

    /// Methods restored from the cache, shown as Bruno shows a cached
    /// list: no toast, the mode set from where they came.
    fn methods_cached(&mut self, methods: Vec<Method>, source: Source) {
        self.methods = methods;
        self.reflection = source == Source::Reflection;
    }

    fn collection(&self, root: Option<&Path>, selection: &Selection) -> Collection {
        Collection {
            root: root
                .filter(|dir| self.doc.path.as_ref().is_none_or(|p| p.starts_with(dir)))
                .map(Path::to_owned),
            path: self.doc.path.clone(),
            selection: selection.clone(),
            tokens: self
                .engine
                .as_ref()
                .map(crate::engine::Engine::oauth_tokens),
        }
    }

    /// Load methods the way Bruno does on open and on an environment
    /// switch: from the proto file, else by reflection, from the cache
    /// when it holds them.
    fn reload(&mut self, rt: &Runtime, collection: Collection) {
        if !self.doc.request.proto.trim().is_empty() {
            self.reflection = false;
            self.load(rt, collection, false);
        } else if !self.doc.request.url.trim().is_empty() {
            self.reflection = true;
            self.reflect(rt, collection, false);
        }
    }

    fn controls(&mut self, ui: &mut Ui, rt: &Runtime, root: Option<&Path>, selection: &Selection) {
        let idle = self.job.is_none();
        self.picked(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(idle, Button::new("New")).clicked() {
                self.replace(None);
            }
            if ui.add_enabled(idle, Button::new("Open…")).clicked() {
                let dialog = request_dialog(root);
                crate::picker::open(ui.ctx(), Id::new("grpc-open-request"), move || {
                    dialog.pick_file().map(FileAction::Open)
                });
            }
            ui.add(TextEdit::singleline(&mut self.doc.request.name).desired_width(150.));
            if ui.add_enabled(idle, Button::new("Save")).clicked() || (idle && shortcut(ui, Key::S))
            {
                if let Err(e) = self.save(ui.ctx(), root) {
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
        let collection = self.collection(root, selection);
        self.protobuf_picked(ui.ctx(), rt, &collection);
        let environment = Some(selection.environment.clone());
        if self.environment.is_none() {
            self.environment = environment;
        } else if self.environment != environment && idle {
            // Bruno reloads the methods when the environment changes.
            self.environment = environment;
            self.methods.clear();
            self.reload(rt, collection.clone());
        }
        if idle && std::mem::take(&mut self.auto_load) {
            self.reload(rt, collection.clone());
        }
        if idle && self.reflect_at.is_some_and(|at| Instant::now() >= at) {
            self.reflect_at = None;
            if self.reflection && self.doc.request.proto.is_empty() {
                self.reflect(rt, collection.clone(), false);
            }
        }
        if let Some(at) = self.reflect_at {
            ui.ctx()
                .request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
        ui.horizontal(|ui| {
            ui.strong("gRPC");
            let width = (ui.available_width() - 330.).max(140.);
            let url = ui
                .add_enabled_ui(idle, |ui| {
                    crate::codeedit::var_field(
                        ui,
                        crate::codeedit::VarText::new(&mut self.doc.request.url)
                            .id(ui.id().with("grpc-url"))
                            .hint("grpc://host:port"),
                        width,
                    )
                })
                .inner;
            self.url_enter = url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if url.changed()
                && self.reflection
                && self.doc.request.proto.is_empty()
                && !self.doc.request.url.trim().is_empty()
            {
                self.reflect_at = Some(Instant::now() + REFLECTION_DEBOUNCE);
            }
            ui.add_enabled_ui(idle, |ui| self.proto_picker(ui, rt, &collection));
            let loading = self.job_is(JobKind::Load);
            if loading {
                ui.spinner();
            } else {
                let tip = if self.reflection {
                    "Refresh server reflection"
                } else {
                    "Refresh proto file methods"
                };
                if ui
                    .add_enabled_ui(idle, |ui| Icon::Refresh.button(ui, tip))
                    .inner
                    .clicked()
                {
                    if self.reflection {
                        self.reflect(rt, collection.clone(), true);
                    } else if self.doc.request.proto.trim().is_empty() {
                        toast::post(ui.ctx(), Toast::Error, "No proto file selected");
                    } else {
                        self.load(rt, collection.clone(), true);
                    }
                }
            }
            if let Some(path) = self.method_picker(ui) {
                if self.job_is(JobKind::Call) {
                    self.cancel(ui.ctx());
                }
                let kind = self
                    .methods
                    .iter()
                    .find(|m| m.path == path)
                    .map_or("", Method::kind)
                    .to_owned();
                self.doc.request.method = path;
                self.doc.request.kind = kind;
            }
            if ui
                .add_enabled_ui(idle, |ui| {
                    Icon::Terminal.button(ui, "Generate grpcurl command")
                })
                .inner
                .clicked()
            {
                self.grpcurl(rt, collection.clone());
            }
        });
        self.actions(ui, rt, collection);
        self.url_enter = false;
    }

    fn actions(&mut self, ui: &mut Ui, rt: &Runtime, collection: Collection) {
        ui.horizontal_wrapped(|ui| {
            let calling = self.job_is(JobKind::Call);
            if calling {
                ui.spinner();
                let job = self.job.as_mut().unwrap();
                if let Some(input) = &job.input {
                    if theme::primary(ui, "Send").clicked() || shortcut(ui, Key::Enter) {
                        let index = self
                            .focused_message
                            .min(self.doc.request.messages.len().saturating_sub(1));
                        let message = self.doc.message(index);
                        match input.try_send(message.clone()) {
                            Ok(()) => {
                                self.response
                                    .timeline
                                    .push(crate::response::events::Event::new(
                                        crate::response::events::Kind::Message,
                                        vec![crate::response::events::Block::Text(
                                            "Message".into(),
                                            message,
                                        )],
                                    ))
                            }
                            Err(e) => self.error = e.to_string(),
                        }
                    }
                    if Icon::Check.button(ui, "End stream").clicked() {
                        job.input = None;
                        self.response.stream_ended();
                        toast::post(ui.ctx(), Toast::Success, "gRPC stream ended");
                    }
                }
                if Icon::X.button(ui, "Cancel").clicked() {
                    self.cancel(ui.ctx());
                }
            } else if let Some(method) = self.method().cloned() {
                let button = if method.descriptor.is_client_streaming() {
                    "Connect"
                } else {
                    "Send"
                };
                let enter = std::mem::take(&mut self.url_enter);
                let run = std::mem::take(&mut self.run);
                let idle = self.job.is_none();
                if idle
                    && (theme::primary(ui, button).clicked()
                        || shortcut(ui, Key::Enter)
                        || enter
                        || run)
                {
                    self.start(rt, collection, method.clone());
                }
                ui.weak(format!(
                    "{} → {}",
                    method.descriptor.input().full_name(),
                    method.descriptor.output().full_name()
                ));
            } else {
                ui.weak("Load a proto file or use server reflection to choose a method.");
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
        self.discard_dialog(ui.ctx());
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
        // Per-document ids, so masked fields and editors of one file do
        // not carry their state over to the next.
        let key = self.doc.path.clone();
        let clear = if self.response.vertical {
            let height = ui.available_height();
            let clear = egui::TopBottomPanel::bottom("grpc-response")
                .resizable(true)
                .default_height(height * 0.5)
                .height_range(120.0..=(height - 120.).max(120.))
                .show_inside(ui, |ui| self.response.show(ui))
                .inner;
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show_inside(ui, |ui| {
                    ui.push_id(("grpc-doc", key), |ui| {
                        self.edit_request(ui, rt, root, selection)
                    });
                });
            clear
        } else {
            let mut clear = false;
            ui.columns(2, |columns| {
                let left = &mut columns[0];
                left.push_id(("grpc-doc", key), |ui| {
                    self.edit_request(ui, rt, root, selection)
                });
                clear = self.response.show(&mut columns[1]);
            });
            clear
        };
        if clear {
            self.response = self.response.carry(Response::default());
        }
        self.grpcurl_dialog(ui.ctx());
    }

    /// Bruno's `GrpcurlModal`.
    fn grpcurl_dialog(&mut self, ctx: &egui::Context) {
        let Some(command) = &self.grpcurl else {
            return;
        };
        let mut open = true;
        egui::Window::new("Generate gRPCurl Command")
            .open(&mut open)
            .collapsible(false)
            .default_size([560., 260.])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(command.clone());
                            toast::post(ui.ctx(), Toast::Success, "Command copied to clipboard");
                        }
                    });
                });
                ScrollArea::both().show(ui, |ui| {
                    crate::codeedit::view(ui, command, crate::codeedit::Mode::Plain);
                });
            });
        if !open {
            self.grpcurl = None;
        }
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

#[test]
fn workspace_renders_request_tabs_and_large_unicode_response() -> Result<()> {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let rt = Runtime::new()?;
    let mut workspace = Workspace::default();
    workspace.doc.request.metadata.push(Row::default());
    workspace.response = Response::started(false);
    workspace.response.output(wire::Output::Message(
        1,
        format!("\"{}\"", "界".repeat(3000)),
    ));
    workspace.response.append(&"界".repeat(3000));
    workspace.response.finish(
        Err(tonic::Status::invalid_argument("bad input").into()),
        Duration::ZERO,
    );
    assert_eq!(
        response::status_label(workspace.response.status.as_ref().unwrap()),
        "3 Invalid Argument"
    );
    workspace.doc.request.set_auth("basic");
    workspace
        .doc
        .request
        .add_script("grpc:before-call-start", "console.log('demo');");
    for (tab, _) in editor::TABS {
        for response_tab in [
            response::Tab::Response,
            response::Tab::Metadata,
            response::Tab::Trailers,
            response::Tab::Tests,
        ] {
            workspace.tab = tab;
            workspace.response.tab = response_tab;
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
    }
    Ok(())
}

#[cfg(test)]
mod b13_qa_tests;
#[cfg(test)]
mod b13_tests;
#[cfg(test)]
mod b13b_tests;
#[cfg(test)]
mod b15_qa_tests;
#[cfg(test)]
mod b15_tests;
#[cfg(test)]
mod b15d_qa_tests;
#[cfg(test)]
mod b15d_tests;
#[cfg(test)]
mod b21_qa_tests;
#[cfg(test)]
mod b21_tests;
#[cfg(test)]
mod cache_qa_tests;
#[cfg(test)]
mod fix1_tests;

#[cfg(test)]
impl Workspace {
    pub(crate) fn poll_for_test(&mut self, ui: &Ui) {
        self.poll(ui);
    }
}

/// The name and URL a gRPC request file reads back with.
#[cfg(test)]
pub(crate) fn open_document_for_tests(path: &std::path::Path) -> (String, String) {
    let doc = document::Document::open(path).unwrap();
    (doc.request.name.clone(), doc.request.url.clone())
}

/// A new request file at `path` (New Request › gRPC).
pub(crate) fn create_request_file(
    path: &std::path::Path,
    name: &str,
    url: &str,
) -> anyhow::Result<()> {
    document::Document::create_file(path, name, url)
}
