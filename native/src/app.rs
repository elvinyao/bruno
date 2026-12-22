mod auth_editor;
#[cfg(test)]
mod b6b_qa_tests;
#[cfg(test)]
mod b9_qa_tests;
mod chrome;
mod collection;
mod dotenv_pane;
mod env_dialogs;
mod env_editor;
mod env_io;
mod env_space;
mod env_table;
mod environment;
mod folder;
mod items;
mod preferences;
mod snapshot;
mod tab_close;
mod tools;
use crate::{
    editor::{self, Section},
    engine::{self, Engine},
    graphql::{Panel as GraphqlPanel, Schema},
    response::{Reply, Viewer},
    runner::Runner,
    sidebar::{Action, Sidebar},
    sse::Stream,
    theme::*,
    workspace::{Preferences, Selection, Tree},
};
use anyhow::{Context, Result};
use bruno_files::{Document, Request};
use bruno_git::GitPanel;
use eframe::egui::{self, *};
pub(crate) use snapshot::Snapshot;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};
use tokio::{runtime::Runtime, task::JoinHandle};

struct Tab {
    id: u64,
    file: Option<(PathBuf, Document)>,
    request: Request,
    uploads: crate::uploads::Uploads,
    dirty: bool,
    section: Section,
    pane: editor::Pane,
    graphql: GraphqlPanel,
    oauth: crate::oauth2::Panel,
    viewer: Viewer,
    stream: Stream,
    reply: Option<Result<Reply>>,
    running: Option<(u64, JoinHandle<()>)>,
    /// The running send's timeline record, kept for a cancel.
    recording: Option<crate::response::timeline::Recorder>,
    sent_at: Option<std::time::Instant>,
    /// When auto save last saw this tab edited.
    edited_at: Option<std::time::Instant>,
}

impl Drop for Tab {
    fn drop(&mut self) {
        if let Some((_, task)) = self.running.take() {
            task.abort();
        }
    }
}

impl Tab {
    fn new(id: u64) -> Self {
        Self {
            id,
            file: None,
            uploads: Default::default(),
            request: Request {
                name: "Untitled".into(),
                ..Default::default()
            },
            dirty: false,
            section: Section::Params,
            pane: Default::default(),
            graphql: GraphqlPanel::default(),
            oauth: Default::default(),
            viewer: Viewer::default(),
            stream: Stream::default(),
            reply: None,
            running: None,
            recording: None,
            sent_at: None,
            edited_at: None,
        }
    }
    fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(|(p, _)| p.as_path())
    }
    fn empty(&self) -> bool {
        !self.dirty && self.file.is_none() && self.running.is_none() && self.reply.is_none()
    }
    fn render_reply(&mut self, ui: &mut Ui, stacked: bool) -> Option<ReplyAction> {
        ui.set_min_height(ui.available_height());
        ui.set_min_width(ui.available_width());
        if self.stream.show(ui, self.running.is_some()) {
            return None;
        }
        if self.running.is_some() {
            return crate::response::sending(ui, self.sent_at).then_some(ReplyAction::Cancel);
        }
        let path = self.file.as_ref().map(|(p, _)| p.as_path());
        match &self.reply {
            // Bruno keeps the pane for a timeline without a response.
            None if self.viewer.has_timeline() => {
                let host = crate::response::Host { path, stacked };
                return self
                    .viewer
                    .show_failure(ui, None, host)
                    .map(ReplyAction::Viewer);
            }
            None => {
                let area = ui.available_rect_before_wrap();
                let center = area.center();
                Icon::Send.paint(
                    ui,
                    center - vec2(0., area.height().min(480.) * 0.22),
                    area.height().min(550.) * 0.26,
                    edge(),
                );
                for (i, (label, action)) in [
                    ("Send Request", "sendRequest"),
                    ("New Request", "newRequest"),
                    ("Edit Environments", "editEnvironment"),
                ]
                .iter()
                .enumerate()
                {
                    let p = center
                        + vec2(
                            0.,
                            area.height().min(470.) * 0.025
                                + i as f32 * area.height().min(500.) * 0.07,
                        );
                    ui.painter().text(
                        p - vec2(8., 0.),
                        Align2::RIGHT_CENTER,
                        label,
                        FontId::proportional(13.),
                        ink(),
                    );
                    ui.painter().text(
                        p + vec2(8., 0.),
                        Align2::LEFT_CENTER,
                        crate::prefs::keymap::shortcut_text(action),
                        FontId::proportional(13.),
                        ink(),
                    );
                }
            }
            Some(Err(e)) => {
                let host = crate::response::Host { path, stacked };
                let error = format!("{e:#}");
                return self
                    .viewer
                    .show_failure(ui, Some(&error), host)
                    .map(ReplyAction::Viewer);
            }
            Some(Ok(reply)) => {
                let host = crate::response::Host { path, stacked };
                return self.viewer.show(ui, reply, host).map(ReplyAction::Viewer);
            }
        }
        None
    }
}

/// What the response pane asks the app to do.
enum ReplyAction {
    Cancel,
    Viewer(crate::response::Action),
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Page {
    #[default]
    Overview,
    Requests,
    WebSocket,
    Grpc,
    Git,
    /// The open folder's Folder Settings.
    Folder,
    /// The collection's Runner tab.
    Runner,
    /// The Preferences tab.
    Preferences,
}

pub(crate) enum FileAction {
    Open(PathBuf),
    Save(PathBuf),
}

enum Opened {
    Request(Box<Document>),
    WebSocket(Box<crate::ws::Document>),
    Grpc(Box<crate::grpc::Document>),
}

impl Opened {
    fn read(path: &Path) -> Result<Self> {
        match Document::open(path) {
            Ok(doc) => Ok(Self::Request(Box::new(doc))),
            Err(bruno_files::Error::WebSocket) => {
                Ok(Self::WebSocket(Box::new(crate::ws::Document::open(path)?)))
            }
            Err(bruno_files::Error::Grpc) => {
                Ok(Self::Grpc(Box::new(crate::grpc::Document::open(path)?)))
            }
            Err(e) => Err(e.into()),
        }
    }
}

enum Event {
    Files(u64, std::io::Result<environment::Files>),
    Scan(u64, PathBuf, Result<Tree>, Option<Box<snapshot::Loaded>>),
    Opened(PathBuf, Result<Opened>),
    SocketSaved(Result<Box<crate::ws::Document>>),
    GrpcSaved(Result<Box<crate::grpc::Document>>),
    Saved(u64, Result<Box<Document>>),
    Response(u64, u64, Result<Reply>, Box<crate::response::Outcome>),
    Schema(u64, u64, String, Result<Schema>),
    /// What the editor reads from the files around a request (or the
    /// collection, for an unsaved tab), read off the UI thread.
    Surroundings(SurroundingsKey, Surroundings),
}

/// The request path (empty for an unsaved tab) and the selected environment.
type SurroundingsKey = (PathBuf, Option<String>);

/// What the request editor shows from files around the request.
#[derive(Clone, Default)]
struct Surroundings {
    /// An inheriting request resolves to some authentication.
    auth: bool,
    /// Variables that whole `{{reference}}` values resolve against.
    variables: std::sync::Arc<crate::vartype::Resolvable>,
    /// Variables with their scopes, for the editors.
    known: std::sync::Arc<crate::codeedit::Known>,
}

enum Confirm {
    Quit,
    /// Close these request tabs; some have unsaved changes.
    CloseTabs(Vec<u64>),
    Switch(PathBuf),
}

pub struct App {
    logo: TextureHandle,
    hide_sidebar: bool,
    stacked: bool,
    collection_section: collection::Section,
    /// The Settings tab's section, remembered per collection.
    settings_section: crate::collconfig::SettingsSection,
    settings: collection::Editor,
    config_page: collection::ConfigPage,
    collection_auth: auth_editor::Editor,
    /// The open Folder Settings tab.
    folder: Option<folder::FolderPage>,
    /// The Folder Settings tab last shown for each folder.
    folder_tabs: HashMap<PathBuf, crate::folderconfig::FolderTab>,
    env_editor: env_editor::Editor,
    viewed_environment: Option<String>,
    env_list: env_dialogs::EnvList,
    env_dialog: Option<env_dialogs::EnvDialog>,
    /// The environments `env_dialog` acts on.
    env_dialog_space: env_space::Space,
    /// The environments the shared settings code acts on right now.
    env_space: env_space::Space,
    global: env_space::GlobalEnvs,
    env_io: Option<env_io::EnvIo>,
    dotenv_pane: dotenv_pane::Pane,
    /// The environment selector's tab.
    selector_tab: env_space::Space,
    /// Saved environment colors by file name.
    env_colors: HashMap<String, String>,
    /// Success and failure toasts of the next environment selection.
    env_toast: Option<(String, String)>,
    /// The environment selector's search.
    env_search: String,
    system_key: String,
    monitor: environment::Monitor,
    manager: Option<crate::dotenv::Manager>,
    runtime: Runtime,
    engine: Engine,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    sequence: u64,
    tabs: Vec<Tab>,
    active: usize,
    root: Option<PathBuf>,
    prefs: Preferences,
    selection: Selection,
    sidebar: Sidebar,
    git: Option<GitPanel>,
    other_git: Option<GitPanel>,
    page: Page,
    ws: crate::ws::Workspace,
    grpc: crate::grpc::Workspace,
    /// The open collection's runner, made when first used.
    runner: Option<Runner>,
    /// The runners of collections opened before, most recent last.
    runners: Vec<(PathBuf, Runner)>,
    /// Whether the Runner tab is open.
    runner_tab: bool,
    network: Option<crate::network::Editor>,
    /// Bruno's "Clone Git Repository" dialog, while open.
    git_clone: Option<bruno_git::CloneDialog>,
    scan: Option<u64>,
    file_pending: bool,
    error: Option<String>,
    confirm: Option<Confirm>,
    quitting: bool,
    toasts: crate::toast::Toasts,
    dialog: Option<items::Dialog>,
    /// New Request › From cURL.
    curl: crate::curl::Dialog,
    /// The sidebar item last copied with Copy, pasted by Paste.
    clipboard: Option<PathBuf>,
    /// Files of recently closed request tabs, most recent last.
    closed_tabs: Vec<PathBuf>,
    /// Inherited auth and resolvable variables per request, read at most
    /// every few seconds for the Auth tab indicator and Vars warnings.
    surroundings: HashMap<SurroundingsKey, (std::time::Instant, Surroundings)>,
    /// Requests whose surroundings are being read in the background.
    surroundings_pending: HashSet<SurroundingsKey>,
    /// The editors' variables and the fingerprint they were built for.
    known: (u64, std::sync::Arc<crate::codeedit::Known>),
    preferences: crate::prefs::Page,
    /// Whether the Preferences tab is open.
    prefs_tab: bool,
    applied: preferences::Applied,
    /// The Generate Code modal, while open.
    generate: Option<crate::codegen::Dialog>,
    /// Generate Code's language and interpolation choice.
    codegen_prefs: crate::codegen::Prefs,
    /// The Import, Share, Export to Postman and Generate Docs dialogs (B12).
    transfer: crate::transfer::ui::Transfer,
    /// The Cookies manager, while open.
    /// The open Cookies manager and the session client it edits, taken
    /// once when it opens rather than locked out of the engine every frame.
    cookies: Option<(crate::cookies::Manager, bruno_http::Client)>,
    devtools: crate::devtools::Panel,
}

/// Bruno's "Switch to tab N" actions, by position.
const SWITCH_TO_TAB: [&str; 8] = [
    "switchToTab1",
    "switchToTab2",
    "switchToTab3",
    "switchToTab4",
    "switchToTab5",
    "switchToTab6",
    "switchToTab7",
    "switchToTab8",
];

impl App {
    pub fn new(ctx: &egui::Context) -> Result<Self> {
        crate::theme::set_sensitive_hint(crate::sensitive::icon);
        crate::devtools::mark_start();
        crate::response::timeline::set_sink(crate::devtools::requests);
        let (tx, rx) = mpsc::channel();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let mut app = Self {
            logo: ctx.load_texture(
                "Bruno",
                ColorImage::from_rgba_unmultiplied([64, 64], LOGO),
                TextureOptions::LINEAR,
            ),
            hide_sidebar: false,
            stacked: false,
            collection_section: Default::default(),
            settings_section: Default::default(),
            settings: Default::default(),
            config_page: Default::default(),
            collection_auth: Default::default(),
            folder: None,
            folder_tabs: HashMap::new(),
            env_editor: Default::default(),
            viewed_environment: None,
            env_list: Default::default(),
            env_dialog: None,
            env_dialog_space: Default::default(),
            env_space: Default::default(),
            global: Default::default(),
            env_io: None,
            dotenv_pane: Default::default(),
            selector_tab: Default::default(),
            env_colors: HashMap::new(),
            env_toast: None,
            env_search: String::new(),
            system_key: String::new(),
            monitor: Default::default(),
            manager: None,
            runtime,
            engine: Engine::new()?,
            tx,
            rx,
            sequence: 1,
            tabs: vec![Tab::new(1)],
            active: 0,
            root: None,
            prefs: Preferences::load(),
            selection: Selection::default(),
            sidebar: Sidebar::default(),
            git: None,
            other_git: None,
            page: Page::Requests,
            ws: Default::default(),
            grpc: Default::default(),
            runner: None,
            runners: Vec::new(),
            runner_tab: false,
            network: None,
            git_clone: None,
            scan: None,
            file_pending: false,
            error: None,
            confirm: None,
            curl: Default::default(),
            quitting: false,
            toasts: Default::default(),
            dialog: None,
            clipboard: None,
            closed_tabs: Vec::new(),
            surroundings: HashMap::new(),
            surroundings_pending: HashSet::new(),
            known: Default::default(),
            preferences: Default::default(),
            prefs_tab: false,
            applied: Default::default(),
            generate: None,
            codegen_prefs: Default::default(),
            transfer: Default::default(),
            cookies: None,
            devtools: Default::default(),
        };
        if let Some(path) = std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .map(|path| path.canonicalize().unwrap_or(path))
            .or_else(|| app.prefs.last.clone())
        {
            if path.is_file() {
                let root = path
                    .ancestors()
                    .skip(1)
                    .find(|p| p.join("bruno.json").is_file() || is_yaml_collection(p))
                    .or_else(|| path.parent());
                if let Some(root) = root {
                    app.scan_with_tabs(ctx, root.to_owned(), Some(path));
                }
            } else {
                app.scan(ctx, path);
            }
        }
        Ok(app)
    }
    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn scan(&mut self, ctx: &egui::Context, path: PathBuf) {
        let snapshot = (self.root.as_ref() != Some(&path))
            .then(|| self.prefs.tabs.get(&path).cloned())
            .flatten();
        self.start_scan(ctx, path, snapshot, None);
    }
    fn scan_with_tabs(&mut self, ctx: &egui::Context, path: PathBuf, requested: Option<PathBuf>) {
        let snapshot = self.prefs.tabs.get(&path).cloned().unwrap_or_default();
        self.start_scan(ctx, path, Some(snapshot), requested);
    }
    fn start_scan(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        snapshot: Option<Snapshot>,
        requested: Option<PathBuf>,
    ) {
        let id = self.next();
        self.scan = Some(id);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let root = path.canonicalize().unwrap_or(path);
            let result = Tree::scan(&root);
            let tabs = snapshot.and_then(|snapshot| {
                let tree = result.as_ref().ok()?;
                Some(Box::new(snapshot.load(&root, tree, requested)))
            });
            let _ = tx.send(Event::Scan(id, root, result, tabs));
            ctx.request_repaint();
        });
    }
    fn store(&mut self) {
        if let Some(root) = &self.root {
            self.prefs.last = Some(root.clone());
            self.prefs.selections.insert(
                root.clone(),
                Selection {
                    modules: false,
                    ..self.selection.clone()
                },
            );
            if let Err(e) = self.prefs.save() {
                self.error = Some(format!("Could not save preferences: {e}"));
            }
        }
    }
    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Files(id, result) => self.files_changed(id, result),
                Event::Scan(id, path, result, tabs) if self.scan == Some(id) => {
                    self.scan = None;
                    match result {
                        Ok(tree) => {
                            self.collection_auth.scanned(&path);
                            self.settings.scanned(&path);
                            self.config_page.scanned(&path);
                            if let Some(folder) = &mut self.folder {
                                folder.scanned();
                                if !folder.dir.is_dir() && !folder.dirty() {
                                    self.folder = None;
                                    if self.page == Page::Folder {
                                        self.page = Page::Overview;
                                    }
                                }
                            }
                            if self.root.as_ref() != Some(&path) {
                                if let Err(e) = self.reset_session() {
                                    self.error = Some(e.to_string());
                                    continue;
                                }
                                if self.root.is_some() || self.has_drafts() {
                                    self.clear_tabs();
                                }
                                self.sidebar = Sidebar::default();
                                self.selection = match self.prefs.selections.get(&path) {
                                    Some(selection) => selection.clone(),
                                    // First open: the presets' Default Environment.
                                    None => crate::workspace::Selection {
                                        environment: crate::collconfig::default_environment(
                                            &path,
                                            &tree.environments,
                                        ),
                                        ..Default::default()
                                    },
                                };
                                self.switch_runner(&path);
                                self.root = Some(path);
                                self.git = None;
                                self.other_git = None;
                                if self.page == Page::Git {
                                    self.page = Page::Overview;
                                }
                                self.collection_section = Default::default();
                                self.settings_section = Default::default();
                                if self.tabs.len() == 1
                                    && self.tabs[0].empty()
                                    && self.page == Page::Requests
                                {
                                    self.page = Page::Overview;
                                }
                                self.monitor = Default::default();
                                self.store();
                            }
                            self.monitor.last = None;
                            self.sidebar.replace(tree);
                            if let Some(runner) = &mut self.runner {
                                runner.refresh(&self.sidebar.tree);
                            }
                            if let Some(tabs) = tabs {
                                self.restore_tabs(*tabs);
                            }
                        }
                        Err(e) => self.error = Some(format!("{e:#}")),
                    }
                }
                Event::Opened(path, result) => {
                    self.file_pending = false;
                    match result {
                        Ok(Opened::Request(doc)) => {
                            self.page = Page::Requests;
                            self.open_document(path, *doc);
                        }
                        Ok(Opened::WebSocket(doc)) => {
                            self.page = Page::WebSocket;
                            self.ws.open(doc);
                        }
                        Ok(Opened::Grpc(doc)) => {
                            self.page = Page::Grpc;
                            self.grpc.open(*doc);
                        }
                        Err(error) => self.error = Some(format!("{} — {error:#}", path.display())),
                    }
                }
                Event::SocketSaved(result) => {
                    let saved = result.map(|doc| self.ws.doc = *doc);
                    self.after_save(ctx, saved);
                }
                Event::GrpcSaved(result) => {
                    let saved = result.map(|doc| self.grpc.doc = *doc);
                    self.after_save(ctx, saved);
                }
                Event::Saved(id, result) => {
                    let saved = result.map(|doc| {
                        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
                            tab.request.name.clone_from(&doc.request.name);
                            tab.file = Some((doc.path().to_owned(), *doc));
                            tab.dirty = false;
                        }
                    });
                    self.after_save(ctx, saved);
                }
                Event::Surroundings(key, value) => {
                    self.surroundings_pending.remove(&key);
                    if self.surroundings.len() > 256 {
                        self.surroundings.clear();
                    }
                    self.surroundings
                        .insert(key, (std::time::Instant::now(), value));
                }
                Event::Schema(tab_id, job, url, result) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| {
                        tab.id == tab_id && tab.running.as_ref().is_some_and(|(id, _)| *id == job)
                    }) {
                        tab.running = None;
                        if tab.request.url == url {
                            tab.graphql.loaded(result);
                        } else {
                            tab.graphql.dropped();
                        }
                    }
                }
                Event::Response(tab_id, job, result, outcome) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| {
                        tab.id == tab_id && tab.running.as_ref().is_some_and(|(id, _)| *id == job)
                    }) {
                        match &result {
                            Ok(reply) => tab.viewer.on_reply(reply),
                            // A failed request leaves nothing of the last
                            // response in the viewer.
                            Err(_) => tab.viewer.clear(),
                        }
                        tab.viewer.on_outcome(&outcome);
                        tab.recording = None;
                        tab.reply = Some(result);
                        tab.stream = Stream::default();
                        tab.running = None;
                    }
                }
                _ => {}
            }
        }
    }
    fn after_save(&mut self, ctx: &egui::Context, saved: Result<()>) {
        self.file_pending = false;
        if let Err(error) = saved {
            self.error = Some(format!("Save failed — {error:#}"));
            return;
        }
        if let Some(root) = self.root.clone() {
            self.scan(ctx, root);
        }
        if let Some(git) = &mut self.git {
            git.refresh();
        }
    }

    fn protocol_file(&mut self, ctx: &egui::Context, action: FileAction) {
        let path = match action {
            FileAction::Open(path) => return self.open(ctx, &path),
            FileAction::Save(path) => path,
        };
        let ctx = ctx.clone();
        let tx = self.tx.clone();
        self.file_pending = true;
        let finish = move |event| {
            let _ = tx.send(event);
            ctx.request_repaint();
        };
        if self.page == Page::WebSocket {
            let mut doc = self.ws.doc.clone();
            self.runtime.spawn_blocking(move || {
                finish(Event::SocketSaved(doc.save(&path).map(|_| Box::new(doc))));
            });
        } else {
            let mut doc = self.grpc.doc.clone();
            self.runtime.spawn_blocking(move || {
                finish(Event::GrpcSaved(doc.save(&path).map(|_| Box::new(doc))));
            });
        }
    }

    fn has_drafts(&self) -> bool {
        self.manager
            .as_ref()
            .is_some_and(crate::dotenv::Manager::dirty)
            || self.settings.dirty()
            || self.config_page.dirty()
            || self.collection_auth.dirty()
            || self.folder.as_ref().is_some_and(folder::FolderPage::dirty)
            || self.env_editor.dirty()
            || self.dotenv_pane.dirty()
            || self.global.dirty()
            || self.ws.is_dirty()
            || self.grpc.dirty()
            || self.tabs.iter().any(|tab| tab.dirty)
    }

    fn clear_tabs(&mut self) {
        self.settings = Default::default();
        self.collection_auth = Default::default();
        self.folder = None;
        self.folder_tabs.clear();
        if self.page == Page::Folder {
            self.page = Page::Overview;
        }
        self.env_editor = Default::default();
        self.viewed_environment = None;
        self.env_list = Default::default();
        self.env_dialog = None;
        self.env_io = None;
        self.dotenv_pane = Default::default();
        self.env_colors.clear();
        self.env_toast = None;
        self.env_search.clear();
        self.system_key.clear();
        self.ws = Default::default();
        self.grpc = Default::default();
        self.tabs.clear();
        self.closed_tabs.clear();
        self.clipboard = None;
        self.dialog = None;
        self.new_tab();
    }

    // A different dotenv may identify another account on the same host.
    fn reset_session(&mut self) -> Result<()> {
        self.engine = Engine::new()?;
        // An open Cookies manager moves to the new session's jar.
        if let Some((_, client)) = &mut self.cookies {
            *client = self.engine.cookie_client();
        }
        self.collection_auth.reset_session();
        // A run keeps going with the engine it started with, as Bruno's
        // runner does; only switching collections cancels it.
        self.ws.reset_session();
        self.grpc.reset_call();
        for tab in &mut self.tabs {
            if let Some((_, task)) = tab.running.take() {
                task.abort();
            }
            tab.reply = None;
            tab.stream = Stream::default();
            tab.graphql = GraphqlPanel::default();
            tab.oauth = Default::default();
            tab.viewer = Viewer::default();
        }
        Ok(())
    }
    fn new_tab(&mut self) {
        let id = self.next();
        self.tabs.push(Tab::new(id));
        self.active = self.tabs.len() - 1;
        self.page = Page::Requests;
    }
    /// A new unsaved tab holding `request` (New Request › From cURL).
    fn new_tab_with(&mut self, request: Request) {
        let id = self.next();
        let mut tab = Tab::new(id);
        tab.section = if request.body_type == "graphql" {
            Section::Body
        } else {
            Section::Params
        };
        tab.request = request;
        tab.dirty = true;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.page = Page::Requests;
    }
    fn open(&mut self, ctx: &egui::Context, path: &Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        if self.ws.doc.path.as_ref() == Some(&path) {
            self.page = Page::WebSocket;
            return;
        }
        if self.grpc.doc.path.as_ref() == Some(&path) {
            self.page = Page::Grpc;
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t.path() == Some(&path)) {
            self.page = Page::Requests;
            self.active = i;
            return;
        }
        self.file_pending = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let result = Opened::read(&path);
            let _ = tx.send(Event::Opened(path, result));
            ctx.request_repaint();
        });
    }
    fn open_document(&mut self, path: PathBuf, doc: Document) {
        if !self.tabs[self.active].empty() {
            self.new_tab();
        }
        let tab = &mut self.tabs[self.active];
        tab.request = doc.request.clone();
        tab.uploads = Default::default();
        crate::query::on_open(&mut tab.request);
        if tab.request.body_type != "none" {
            tab.section = Section::Body;
        }
        tab.file = Some((path, doc));
    }
    /// The tab's request as it is written to disk.
    fn prepared(tab: &Tab) -> Request {
        let mut request = tab.request.clone();
        // Keep inactive editor drafts in memory. Only serialize the active mode.
        if matches!(
            request.body_type.as_str(),
            "none" | "formUrlEncoded" | "multipartForm" | "file" | "graphql"
        ) {
            request.body.clear();
        }
        if request.body_type != "multipartForm" {
            request.multipart.clear();
        }
        if request.body_type != "file" {
            request.binary.clear();
        }
        if request.body_type != "graphql" {
            request.graphql = Default::default();
        }
        if request.body_type != "formUrlEncoded" {
            request.form.clear();
        }
        request
    }

    /// Ask where to save an untitled request. None when cancelled.
    fn untitled_path(&self) -> Result<Option<PathBuf>> {
        let extension = if self.root.as_deref().is_some_and(is_yaml_collection) {
            "yml"
        } else {
            "bru"
        };
        let mut dialog = rfd::FileDialog::new()
            .set_file_name(format!("request.{extension}"))
            .add_filter("Bruno", &[extension]);
        if let Some(root) = &self.root {
            dialog = dialog.set_directory(root);
        }
        let Some(mut path) = dialog.save_file() else {
            return Ok(None);
        };
        path.set_extension(extension);
        let parent = path.parent().context("No parent folder")?.canonicalize()?;
        if self
            .root
            .as_ref()
            .is_some_and(|root| !parent.starts_with(root))
        {
            anyhow::bail!("Choose a path inside the active collection")
        }
        Ok(Some(
            parent.join(path.file_name().context("Missing file name")?),
        ))
    }

    fn save(&mut self, ctx: &egui::Context) -> Result<()> {
        let tab = &self.tabs[self.active];
        let id = tab.id;
        let mut request = Self::prepared(tab);
        let (path, existing) = if let Some((path, doc)) = &tab.file {
            (path.clone(), Some(doc.clone()))
        } else {
            let Some(path) = self.untitled_path()? else {
                return Ok(());
            };
            request.name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (path, None)
        };
        self.file_pending = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let result = if let Some(mut doc) = existing {
                doc.request = request;
                doc.save().map(|()| doc).map_err(Into::into)
            } else {
                engine::create(&path, &request)
            };
            let _ = tx.send(Event::Saved(id, result.map(Box::new)));
            ctx.request_repaint();
        });
        Ok(())
    }
    fn send(&mut self, ctx: &egui::Context, resend: bool, introspect: bool) {
        let job = self.next();
        let tab = &mut self.tabs[self.active];
        if let Some((_, handle)) = tab.running.take() {
            handle.abort();
            // Bruno keeps a cancelled send in the timeline as
            // REQUEST_CANCELLED.
            if let Some(recorder) = tab.recording.take() {
                tab.viewer.on_outcome(&recorder.cancelled());
            }
            if !resend {
                tab.stream.stop();
                return;
            }
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let mut engine = self.engine.clone();
        tab.stream = Stream::default();
        tab.reply = None;
        tab.sent_at = Some(std::time::Instant::now());
        engine.on_sse = Some(tab.stream.observer(ctx.clone()));
        engine.uploads = tab.uploads.clone();
        let req = tab.request.clone();
        let path = tab.path().map(Path::to_owned);
        let selection = self.selection.clone();
        let root = self.root.clone();
        let id = tab.id;
        let recorder = crate::response::timeline::Recorder::default();
        if !introspect {
            engine.trace = Some(recorder.clone());
            tab.recording = Some(recorder.clone());
        }
        let handle = self.runtime.spawn(async move {
            let event = if introspect {
                let url = req.url.clone();
                let result = engine.introspect(req, root, path, selection).await;
                Event::Schema(id, job, url, result)
            } else {
                let result = engine.send(req, root, path, selection).await;
                let outcome = match &result {
                    Ok(reply) => recorder.finish(Ok(reply), None),
                    Err(error) => recorder.finish(
                        Err(&format!("{error:#}")),
                        crate::engine::pre_request_error(error).as_deref(),
                    ),
                };
                Event::Response(id, job, result, Box::new(outcome))
            };
            let _ = tx.send(event);
            ctx.request_repaint();
        });
        tab.running = Some((job, handle));
    }
    fn perform(&mut self, ctx: &egui::Context, action: Confirm) {
        match action {
            Confirm::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Confirm::CloseTabs(ids) => self.close_now(&ids, true),
            Confirm::Switch(path) => self.scan(ctx, path.canonicalize().unwrap_or(path)),
        }
    }
    fn confirm(&mut self, ctx: &egui::Context, action: Confirm) {
        let dirty = match &action {
            Confirm::CloseTabs(ids) => self
                .tabs
                .iter()
                .any(|tab| tab.dirty && ids.contains(&tab.id)),
            _ => self.has_drafts() || self.git.as_ref().is_some_and(GitPanel::editing_conflict),
        };
        if dirty {
            self.confirm = Some(action)
        } else {
            self.perform(ctx, action)
        }
    }
    /// Close request tabs, asking first when any has unsaved changes.
    fn close_tabs(&mut self, ctx: &egui::Context, ids: Vec<u64>) {
        if !ids.is_empty() {
            self.confirm(ctx, Confirm::CloseTabs(ids));
        }
    }

    /// Close request tabs without asking. If the active tab closes, the last
    /// remaining tab becomes active, like Bruno.
    fn close_now(&mut self, ids: &[u64], remember: bool) {
        let closed: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| ids.contains(&tab.id))
            .map(|(i, _)| i)
            .collect();
        if remember {
            let paths: Vec<PathBuf> = closed
                .iter()
                .filter_map(|&i| self.tabs[i].path().map(Path::to_owned))
                .collect();
            tab_close::remember_closed(&mut self.closed_tabs, paths.iter().map(PathBuf::as_path));
        }
        let active = tab_close::active_after_close(self.tabs.len(), self.active, &closed);
        self.tabs.retain(|tab| !ids.contains(&tab.id));
        match active {
            Some(active) => self.active = active,
            None => self.new_tab(),
        }
    }

    /// Reopen the most recently closed request tab whose file still exists.
    fn reopen_closed(&mut self, ctx: &egui::Context) {
        while let Some(path) = self.closed_tabs.pop() {
            if path.is_file() {
                self.open(ctx, &path);
                return;
            }
        }
    }

    /// Save a request tab synchronously. Ok(false) when the user cancelled
    /// choosing a path for an untitled request.
    fn save_now(&mut self, id: u64) -> Result<bool> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(true);
        };
        let tab = &self.tabs[index];
        let mut request = Self::prepared(tab);
        let doc = if let Some((_, doc)) = &tab.file {
            let mut doc = doc.clone();
            doc.request = request;
            doc.save()?;
            doc
        } else {
            let Some(path) = self.untitled_path()? else {
                return Ok(false);
            };
            request.name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            engine::create(&path, &request)?
        };
        let tab = &mut self.tabs[index];
        tab.request.name.clone_from(&doc.request.name);
        tab.file = Some((doc.path().to_owned(), doc));
        tab.dirty = false;
        Ok(true)
    }

    /// Discard a request tab's unsaved changes.
    fn revert(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        match &tab.file {
            Some((_, doc)) => {
                tab.request = doc.request.clone();
                crate::query::on_open(&mut tab.request);
            }
            None => {
                tab.request = Request {
                    name: "Untitled".into(),
                    ..Default::default()
                }
            }
        }
        tab.uploads = Default::default();
        tab.dirty = false;
    }

    fn choose(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new().set_title("Open Bruno collection");
        let location = &self.prefs.app.general.default_location;
        if !location.is_empty() && Path::new(location).is_dir() {
            dialog = dialog.set_directory(location);
        }
        if let Some(path) = dialog.pick_folder() {
            self.confirm(ctx, Confirm::Switch(path));
        }
    }
    fn side(&mut self, ui: &mut Ui) {
        let current = match self.page {
            Page::WebSocket => self.ws.doc.path.as_deref(),
            Page::Grpc => self.grpc.doc.path.as_deref(),
            Page::Requests => self.tabs[self.active].path(),
            _ => None,
        };
        self.sidebar.can_paste = self.clipboard.is_some();
        match self.sidebar.draw(ui, self.root.as_deref(), current) {
            Some(Action::Open(path)) => self.open(ui.ctx(), &path),
            Some(Action::Root(command)) => self.root_command(ui.ctx(), command),
            Some(Action::Item(command, path, directory)) => {
                self.item_command(ui.ctx(), command, path, directory)
            }
            Some(Action::New) => self.new_tab(),
            Some(Action::Refresh) => {
                if let Some(root) = &self.root {
                    self.scan(ui.ctx(), root.clone());
                }
            }
            Some(Action::Choose) => self.choose(ui.ctx()),
            Some(Action::Import) => self.transfer.open_import(),
            None => {}
        }
    }
    fn content(&mut self, ui: &mut Ui) {
        if self.page == Page::Preferences {
            if self.prefs_tab {
                self.preferences_page(ui);
            } else {
                self.page = Page::Requests;
            }
            return;
        }
        if self.page == Page::Overview {
            self.overview(ui);
            return;
        }
        if self.page == Page::Folder {
            self.folder_settings(ui);
            return;
        }
        if self.page == Page::Runner {
            let loading = self.scan.is_some();
            match &mut self.runner {
                Some(runner) => {
                    runner.show(ui, &self.runtime, &self.engine, &self.selection, loading)
                }
                None => self.page = Page::Overview,
            }
            return;
        }
        if self.page == Page::WebSocket {
            let path = self.ws.doc.path.clone();
            let vars = self.ws.doc.variables();
            self.protocol_known(ui.ctx(), path, &vars);
            self.ws
                .show(ui, &self.runtime, self.root.as_deref(), &self.selection);
            if let Some(action) = self.ws.file_action.take() {
                self.protocol_file(ui.ctx(), action);
            }
            return;
        }
        if self.page == Page::Grpc {
            let path = self.grpc.doc.path.clone();
            let vars = self.grpc.doc.variables();
            self.protocol_known(ui.ctx(), path, &vars);
            self.grpc
                .show(ui, &self.runtime, self.root.as_deref(), &self.selection);
            if let Some(action) = self.grpc.file_action.take() {
                self.protocol_file(ui.ctx(), action);
            }
            if std::mem::take(&mut self.grpc.open_protobuf_settings) && self.root.is_some() {
                self.page = Page::Overview;
                self.collection_section = collection::Section::Protobuf;
            }
            return;
        }
        if self.page == Page::Git {
            self.git_scope(ui);
            let dirty = self.has_drafts();
            if let Some(git) = &mut self.git {
                git.has_drafts = dirty;
                if git.show(ui) {
                    self.remember_tabs();
                    self.selection.modules = false;
                    self.monitor = Default::default();
                    self.clear_tabs();
                    self.page = Page::Git;
                    if let Err(error) = self.reset_session() {
                        self.error = Some(error.to_string());
                    }
                    if let Some(root) = self.root.clone() {
                        self.scan_with_tabs(ui.ctx(), root, None);
                    }
                }
            }
            return;
        }

        let context = self.editor_context(ui.ctx());
        let tab = &mut self.tabs[self.active];
        let mut save = false;
        let mut generate = false;
        let mut reply_action = None;
        let stacked = self.stacked;
        let send = ui
            .push_id(tab.id, |ui| {
                let was_graphql = tab.request.body_type == "graphql";
                let bar =
                    editor::request_bar(ui, &mut tab.request, tab.running.is_some(), tab.dirty);
                let (edited, send) = (bar.edited, bar.send);
                save = bar.save;
                generate = bar.generate;
                if !was_graphql && tab.request.body_type == "graphql" {
                    tab.section = Section::Body;
                }
                tab.dirty |= edited;
                ui.add_space(10.);
                let height = ui.available_height();
                let width = ui.available_width();
                if stacked || width < 730. {
                    TopBottomPanel::bottom("response-panel")
                        .resizable(true)
                        .default_height(height * 0.46)
                        .height_range(118.0..=(height - 127.).max(118.))
                        .frame(Frame::new().fill(bg()).inner_margin(6))
                        .show_inside(ui, |ui| reply_action = tab.render_reply(ui, stacked));
                } else {
                    SidePanel::right("response-side")
                        .resizable(true)
                        .default_width(width * 0.54)
                        .width_range(320.0..=(width - 335.))
                        .frame(Frame::new().fill(bg()).inner_margin(Margin {
                            left: 16,
                            ..Default::default()
                        }))
                        .show_inside(ui, |ui| reply_action = tab.render_reply(ui, stacked));
                }
                CentralPanel::default()
                    .frame(Frame::new().inner_margin(Margin {
                        right: 22,
                        ..Default::default()
                    }))
                    .show_inside(ui, |ui| {
                        let mut oauth = crate::oauth2::Controls {
                            panel: &mut tab.oauth,
                            runtime: &self.runtime,
                            engine: &self.engine,
                            root: self.root.as_deref(),
                            path: tab.file.as_ref().map(|(path, _)| path.as_path()),
                            selection: &self.selection,
                        };
                        let changed = editor::editor(
                            ui,
                            &mut tab.request,
                            &mut tab.section,
                            &mut tab.pane,
                            &context,
                            &mut tab.uploads,
                            &mut oauth,
                            &mut tab.graphql,
                            tab.running.is_some(),
                        );
                        if changed && matches!(tab.section, Section::Vars | Section::Auth) {
                            tab.oauth = Default::default();
                        }
                        tab.dirty |= changed;
                    });
                send
            })
            .inner;
        let introspect = tab.graphql.take_fetch();
        match reply_action {
            // Cancel stops a running request; with none running (it ended
            // this frame) it must not start a new one.
            Some(ReplyAction::Cancel) => {
                if self.tabs[self.active].running.is_some() {
                    self.send(ui.ctx(), false, false);
                }
            }
            Some(ReplyAction::Viewer(action)) => self.reply_action(action),
            None => {}
        }
        if save {
            if let Err(err) = self.save(ui.ctx()) {
                self.error = Some(format!("{err:#}"));
            }
        } else if send || introspect {
            self.send(ui.ctx(), false, introspect);
        }
        if generate {
            self.generate_code_active(ui.ctx());
        }
    }
    /// The collection facts the active request editor shows: tag
    /// suggestions, folder tags, the file format and inherited auth.
    fn editor_context(&mut self, ctx: &egui::Context) -> editor::Context {
        let tab = &self.tabs[self.active];
        let path = tab.path().map(Path::to_path_buf);
        let tree = &self.sidebar.tree;
        let mut context = editor::Context {
            all_tags: tree.all_tags(),
            inherited_tags: path
                .as_deref()
                .map(|path| tree.inherited_tags(path))
                .unwrap_or_default(),
            bru: path
                .as_deref()
                .is_none_or(|path| path.extension().is_some_and(|ext| ext == "bru")),
            inherited_auth: false,
            variables: Default::default(),
        };
        let inherits = tab.request.auth_type == "inherit";
        let request_vars: Vec<bruno_files::Field> = tab.request.vars.clone();
        // The editors colour variables on every section, so the files
        // around the request are read for each.
        if let Some(known) = self.surroundings_of(ctx, path) {
            context.inherited_auth = inherits && known.auth;
            context.variables = known.variables;
            self.hand_known(ctx, known.known, &request_vars);
        } else {
            self.hand_known(ctx, Default::default(), &request_vars);
        }
        context
    }
    /// The variables and inherited auth around `path` (a request file, or
    /// `folder.bru` / `collection.bru` of a settings page; `None` for an
    /// unsaved tab), read at most every few seconds.
    fn surroundings_of(
        &mut self,
        ctx: &egui::Context,
        path: Option<PathBuf>,
    ) -> Option<Surroundings> {
        let key = (
            path.clone().unwrap_or_default(),
            self.selection.environment.clone(),
        );
        let known = self.surroundings.get(&key).cloned();
        // Folder, collection and environment files are read on a worker
        // thread; the last answer stands until a fresh one arrives.
        let stale = known
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_secs(3));
        if stale && !self.surroundings_pending.contains(&key) {
            if let Some(root) = self.root.clone() {
                self.surroundings_pending.insert(key.clone());
                let selection = self.selection.clone();
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                self.runtime.spawn_blocking(move || {
                    let scopes = match &path {
                        Some(path) => {
                            bruno_files::read_inheritance(&root, path).unwrap_or_default()
                        }
                        None => bruno_files::read_collection(&root).into_iter().collect(),
                    };
                    let (variables, known) = selection.editor_surroundings(&root, &scopes);
                    let value = Surroundings {
                        auth: editor::inherited_auth(&scopes),
                        variables: variables.into(),
                        known: known.into(),
                    };
                    let _ = tx.send(Event::Surroundings(key, value));
                    ctx.request_repaint();
                });
            }
        }
        known.map(|(_, known)| known)
    }
    /// Hand the editors of a folder's or the collection's settings the
    /// variables in scope there: the files around `file` (`folder.bru` or
    /// `collection.bru`; only its directory counts), a folder's own
    /// variables as edited (`own`), then the runtime ones.
    pub(super) fn settings_known(
        &mut self,
        ctx: &egui::Context,
        file: PathBuf,
        own: &[bruno_files::Field],
    ) {
        let base = self
            .surroundings_of(ctx, Some(file))
            .map(|s| s.known)
            .unwrap_or_default();
        self.hand_known_at(ctx, base, crate::codeedit::Scope::Folder, own);
    }
    /// Hand the WebSocket or gRPC page's editors the variables in scope:
    /// those around its file, then its own, then the runtime ones.
    fn protocol_known(
        &mut self,
        ctx: &egui::Context,
        path: Option<PathBuf>,
        own: &[bruno_files::Field],
    ) {
        let base = self
            .surroundings_of(ctx, path)
            .map(|s| s.known)
            .unwrap_or_default();
        self.hand_known(ctx, base, own);
    }
    /// Hand the editors of this pass the variables in scope: those around
    /// the request, then its own, then the runtime ones scripts set.
    fn hand_known(
        &mut self,
        ctx: &egui::Context,
        base: std::sync::Arc<crate::codeedit::Known>,
        request: &[bruno_files::Field],
    ) {
        self.hand_known_at(ctx, base, crate::codeedit::Scope::Request, request);
    }
    fn hand_known_at(
        &mut self,
        ctx: &egui::Context,
        base: std::sync::Arc<crate::codeedit::Known>,
        scope: crate::codeedit::Scope,
        own: &[bruno_files::Field],
    ) {
        use crate::codeedit::Scope;
        use std::hash::{Hash, Hasher};
        let runtime = self.engine.runtime_vars();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (std::sync::Arc::as_ptr(&base) as usize).hash(&mut hasher);
        scope.hash(&mut hasher);
        for field in own.iter().filter(|f| f.enabled) {
            (&field.name, &field.value).hash(&mut hasher);
        }
        runtime.hash(&mut hasher);
        let key = hasher.finish();
        if self.known.0 != key {
            let mut known = (*base).clone();
            known.add_fields(scope, own);
            known.add(
                Scope::Runtime,
                runtime
                    .iter()
                    .filter(|(name, _)| !name.starts_with("process.env."))
                    .map(|(name, value)| (name.as_str(), value.as_str())),
            );
            self.known = (key, std::sync::Arc::new(known));
        }
        crate::codeedit::set_known(ctx, self.known.1.clone());
    }
    fn reply_action(&mut self, action: crate::response::Action) {
        use crate::response::Action;
        match action {
            Action::Clear => {
                let tab = &mut self.tabs[self.active];
                tab.reply = None;
                tab.stream = Stream::default();
                tab.viewer.clear();
            }
            Action::ToggleLayout => self.stacked = !self.stacked,
            Action::Toast(kind, text) => self.toasts.push(kind, text),
            Action::OpenPreferences => self.open_preferences(crate::prefs::Tab::General),
        }
    }
    /// The app's keybindings, read from Preferences > Keybindings.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use crate::prefs::keymap::consume;
        let fired = |action: &str| ctx.input_mut(|i| consume(i, action));
        if fired("openPreferences") {
            self.open_preferences(crate::prefs::Tab::General);
        } else if fired("closeBruno") {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if fired("zoomIn") {
            self.zoom(Some(10));
        } else if fired("zoomOut") {
            self.zoom(Some(-10));
        } else if fired("resetZoom") {
            self.zoom(None);
        } else if fired("collapseSidebar") {
            self.hide_sidebar = !self.hide_sidebar;
        } else if fired("reopenLastClosedTab") {
            self.reopen_closed(ctx);
        } else if fired("closeAllTabs") {
            if self.page == Page::Requests {
                let ids = self.tabs.iter().map(|tab| tab.id).collect();
                self.close_tabs(ctx, ids);
            }
        } else if fired("openCollection") {
            self.choose(ctx);
        } else if fired("importCollection") {
            self.transfer.open_import();
        } else if fired("editEnvironment") {
            if self.root.is_some() {
                self.page = Page::Overview;
                self.collection_section = collection::Section::Environments;
            }
        } else if fired("newRequest") {
            // On a focused sidebar folder, Bruno creates the request there.
            match self.sidebar.focused(ctx) {
                Some((path, true)) if self.root.is_some() => self.new_request_dialog(path),
                _ => self.new_tab(),
            }
        } else if fired("saveAllTabs") {
            self.save_all_tabs();
        } else if let Some(position) = (1..=8).find(|&n| fired(SWITCH_TO_TAB[n - 1])) {
            self.switch_to_tab(position - 1);
        } else if fired("switchToLastTab") {
            self.switch_to_tab(self.tabs.len().saturating_sub(1));
        } else if fired("switchToPreviousTab") {
            self.cycle_tab(-1);
        } else if fired("switchToNextTab") {
            self.cycle_tab(1);
        } else if self.page == Page::Preferences {
            if fired("closeTab") {
                self.close_preferences();
            }
        } else if self.page == Page::Folder {
            if fired("closeTab") {
                self.close_folder_settings();
            }
        } else if self.page == Page::Runner {
            if fired("closeTab") {
                self.close_runner_tab();
            }
        } else if self.page == Page::Requests {
            if fired("save") && self.tabs[self.active].dirty {
                if let Err(e) = self.save(ctx) {
                    self.error = Some(format!("{e:#}"));
                }
            } else if fired("sendRequest") {
                self.send(ctx, self.tabs[self.active].stream.started(), false);
            } else if fired("closeTab") {
                self.close_tabs(ctx, vec![self.tabs[self.active].id]);
            } else if fired("changeLayout") {
                self.stacked = !self.stacked;
            } else if fired("moveTabLeft") {
                self.move_tab(-1);
            } else if fired("moveTabRight") {
                self.move_tab(1);
            }
        }
    }

    /// Bruno's Switch to Tab at Position: the n-th request tab.
    fn switch_to_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
            self.page = Page::Requests;
        }
    }

    /// Bruno's Previous / Next Tab, wrapping around.
    fn cycle_tab(&mut self, step: isize) {
        let count = self.tabs.len() as isize;
        if count > 1 {
            self.active = (self.active as isize + step).rem_euclid(count) as usize;
            self.page = Page::Requests;
        }
    }

    /// Bruno's Move Tab Left / Right.
    fn move_tab(&mut self, step: isize) {
        let target = self.active as isize + step;
        if target >= 0 && (target as usize) < self.tabs.len() {
            self.tabs.swap(self.active, target as usize);
            self.active = target as usize;
        }
    }

    /// Bruno's Save All Tabs: every request tab with changes and a file.
    fn save_all_tabs(&mut self) {
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| tab.dirty && tab.file.is_some())
            .map(|tab| tab.id)
            .collect();
        for id in ids {
            if let Err(error) = self.save_now(id) {
                self.error = Some(format!("{error:#}"));
            }
        }
    }
}

fn is_yaml_collection(path: &Path) -> bool {
    path.join("opencollection.yml").is_file() || path.join("opencollection.yaml").is_file()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_preferences(ctx);
        self.receive(ctx);
        self.check_files(ctx);
        self.sync_global(ctx);
        self.toasts.show(ctx);
        let switching = self.git.as_ref().is_some_and(GitPanel::switching);
        let git_dialog = self.git.as_ref().is_some_and(GitPanel::dialog_open);
        if (self.file_pending || switching) && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && !self.file_pending
            && !switching
            && (self.has_drafts() || self.git.as_ref().is_some_and(GitPanel::editing_conflict))
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Quit);
        }
        if !switching
            && !git_dialog
            && self.manager.is_none()
            && !self.runner.as_ref().is_some_and(Runner::dialog_open)
            && self.network.is_none()
            && self.git_clone.is_none()
            && self.confirm.is_none()
            && self.dialog.is_none()
            && !self.curl.open
            && self.env_dialog.is_none()
            && self.env_io.is_none()
            && !self.file_pending
            && self.scan.is_none()
            && !self.tool_open()
            && !(self.page == Page::Preferences && self.preferences.recording())
        {
            self.shortcuts(ctx);
        }
        self.open_requested_preferences(ctx);
        self.auto_save(ctx);
        if (self.file_pending || self.scan.is_some()) && self.confirm.is_none() {
            CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
            });
            return;
        }
        TopBottomPanel::bottom("status")
            .frame(Frame::new().fill(rail()))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!switching, |ui| self.footer(ui));
            });
        self.devtools.show(ctx);
        TopBottomPanel::top("toolbar")
            .frame(Frame::new().fill(rail()))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!switching, |ui| self.toolbar(ui));
            });
        if let Some(error) = &self.error {
            let mut dismiss = false;
            TopBottomPanel::bottom("error").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    dismiss = ui.button("Dismiss").clicked();
                    ui.colored_label(red(), error);
                });
            });
            if dismiss {
                self.error = None;
            }
        }
        if self.file_pending {
            return;
        }
        if !self.hide_sidebar && self.page != Page::Git {
            SidePanel::left("files")
                .resizable(true)
                .default_width(249.)
                .width_range(208.0..=380.0)
                .frame(Frame::new().fill(rail()))
                .show(ctx, |ui| self.side(ui));
        }
        if self.file_pending {
            return;
        }
        let previous = self.selection.clone();
        CentralPanel::default()
            .frame(Frame::new().fill(bg()))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.add_enabled_ui(!switching, |ui| {
                    self.collection_bar(ui);
                    self.strip(ui);
                });
                self.apply_selection(previous);
                ui.spacing_mut().item_spacing.y = 6.;
                Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| self.content(ui));
            });
        if let Some(manager) = &mut self.manager {
            let previous = self.selection.clone();
            if manager.show(ctx, &mut self.selection) {
                self.manager = None;
                self.monitor.last = None;
            }
            self.apply_selection(previous);
        }
        if self.confirm.is_none() {
            if let Some(runner) = self.runner.as_mut().filter(|r| r.dialog_open()) {
                let loading = self.scan.is_some();
                let outcome =
                    runner.show_dialog(ctx, &self.runtime, &self.engine, &self.selection, loading);
                if outcome == crate::runner::ModalOutcome::ShowRunner {
                    self.runner_tab = true;
                    self.page = Page::Runner;
                }
            }
        }
        self.git_clone_dialog(ctx);
        if let Some(saved) = self.network.as_mut().and_then(|editor| editor.show(ctx)) {
            self.network = None;
            if saved {
                if let Err(error) = self.reset_session() {
                    self.error = Some(error.to_string());
                }
            }
        }
        if let Some(request) = self.curl.show(ctx) {
            self.new_tab_with(request);
            self.toasts.success("New request created!");
        }
        if self.confirm.is_none() {
            self.dialogs(ctx);
            self.env_dialogs(ctx);
            self.env_io(ctx);
            self.tool_dialogs(ctx);
        }
        if matches!(self.confirm, Some(Confirm::CloseTabs(_))) {
            self.unsaved_dialog(ctx);
        } else if self.confirm.is_some() {
            let dialog = Modal::new(Id::new("discard")).show(ctx, |ui| {
                ui.heading("Discard unsaved changes?");
                ui.label("Your edits will be lost.");
                ui.horizontal(|ui| {
                    if ui.button("Keep editing").clicked() {
                        self.confirm = None;
                    }
                    if ui.button("Discard").clicked() {
                        if let Some(action) = self.confirm.take() {
                            self.perform(ctx, action);
                        }
                    }
                });
            });
            if dialog.should_close() {
                self.confirm = None;
            }
        }
        if self.scan.is_none() && !self.file_pending {
            self.remember_tabs();
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Files written for "Open in browser" / "Open in default app".
        for tab in &mut self.tabs {
            tab.viewer.clear();
        }
        crate::response::remove_temp_files();
    }
}
