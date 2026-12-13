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
use std::{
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
    graphql: GraphqlPanel,
    oauth: crate::oauth2::Panel,
    viewer: Viewer,
    stream: Stream,
    reply: Option<Result<Reply>>,
    running: Option<(u64, JoinHandle<()>)>,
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
            graphql: GraphqlPanel::default(),
            oauth: Default::default(),
            viewer: Viewer::default(),
            stream: Stream::default(),
            reply: None,
            running: None,
        }
    }
    fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(|(p, _)| p.as_path())
    }
    fn empty(&self) -> bool {
        !self.dirty && self.file.is_none() && self.running.is_none() && self.reply.is_none()
    }
    fn render_reply(&mut self, ui: &mut Ui) {
        ui.set_min_height(ui.available_height());
        if self.stream.show(ui, self.running.is_some()) {
            return;
        }
        if self.running.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Sending request…");
            });
            return;
        }
        match &self.reply {
            None => {
                ui.add_space(4.);
                section(ui, "RESPONSE");
                ui.add_space(ui.available_height() * 0.28);
                ui.vertical_centered(|ui| {
                    ui.colored_label(MUTED, "Send a request to view its response");
                    ui.weak(if cfg!(target_os = "macos") {
                        "Cmd + Enter"
                    } else {
                        "Ctrl + Enter"
                    });
                });
            }
            Some(Err(e)) => {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.colored_label(RED, format!("{e:#}"));
                });
            }
            Some(Ok(reply)) => self.viewer.show(ui, reply),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Requests,
    WebSocket,
    Grpc,
    Git,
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
    Scan(u64, PathBuf, Result<Tree>),
    Opened(PathBuf, Result<Opened>),
    SocketSaved(Result<Box<crate::ws::Document>>),
    GrpcSaved(Result<Box<crate::grpc::Document>>),
    Saved(u64, Result<Box<Document>>),
    Runner(Runner),
    Response(u64, u64, Result<Reply>),
    Schema(u64, u64, String, Result<Schema>),
}

enum Confirm {
    Quit,
    Close(usize),
    Switch(PathBuf),
}

pub struct App {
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
    page: Page,
    ws: crate::ws::Workspace,
    grpc: crate::grpc::Workspace,
    runner: Option<Runner>,
    network: Option<crate::network::Editor>,
    scan: Option<u64>,
    file_pending: bool,
    error: Option<String>,
    confirm: Option<Confirm>,
    quitting: bool,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let mut app = Self {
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
            page: Page::Requests,
            ws: Default::default(),
            grpc: Default::default(),
            runner: None,
            network: None,
            scan: None,
            file_pending: false,
            error: None,
            confirm: None,
            quitting: false,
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
                    app.scan(ctx, root.to_owned());
                }
                app.open(ctx, &path);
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
        let id = self.next();
        self.scan = Some(id);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let root = path.canonicalize().unwrap_or(path);
            let result = Tree::scan(&root);
            let _ = tx.send(Event::Scan(id, root, result));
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
                Event::Scan(id, path, result) if self.scan == Some(id) => {
                    self.scan = None;
                    match result {
                        Ok(tree) => {
                            if self.root.as_ref() != Some(&path) {
                                if let Err(e) = self.reset_session() {
                                    self.error = Some(e.to_string());
                                    continue;
                                }
                                if self.root.is_some() || self.has_drafts() {
                                    self.clear_tabs();
                                }
                                self.sidebar = Sidebar::default();
                                self.selection = self
                                    .prefs
                                    .selections
                                    .get(&path)
                                    .cloned()
                                    .unwrap_or_default();
                                self.root = Some(path);
                                self.git = None;

                                self.store();
                            }
                            self.sidebar.replace(tree);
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
                Event::Runner(runner) => {
                    self.file_pending = false;
                    self.runner = Some(runner);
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
                Event::Schema(tab_id, job, url, result) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| {
                        tab.id == tab_id && tab.running.as_ref().is_some_and(|(id, _)| *id == job)
                    }) {
                        tab.running = None;
                        if tab.request.url == url {
                            tab.graphql.loaded(result);
                        }
                    }
                }
                Event::Response(tab_id, job, result) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| {
                        tab.id == tab_id && tab.running.as_ref().is_some_and(|(id, _)| *id == job)
                    }) {
                        tab.reply = Some(result);
                        tab.stream = Stream::default();
                        tab.viewer = Viewer::default();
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
        self.ws.is_dirty() || self.grpc.dirty() || self.tabs.iter().any(|tab| tab.dirty)
    }

    fn clear_tabs(&mut self) {
        self.ws = Default::default();
        self.grpc = Default::default();
        self.tabs.clear();
        self.new_tab();
    }

    // A different dotenv may identify another account on the same host.
    fn reset_session(&mut self) -> Result<()> {
        self.engine = Engine::new()?;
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
    fn save(&mut self, ctx: &egui::Context) -> Result<()> {
        let tab = &self.tabs[self.active];
        let id = tab.id;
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
        let (path, existing) = if let Some((path, doc)) = &tab.file {
            (path.clone(), Some(doc.clone()))
        } else {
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
                return Ok(());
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
            request.name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            (
                parent.join(path.file_name().context("Missing file name")?),
                None,
            )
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
        engine.on_sse = Some(tab.stream.observer(ctx.clone()));
        engine.uploads = tab.uploads.clone();
        let req = tab.request.clone();
        let path = tab.path().map(Path::to_owned);
        let selection = self.selection.clone();
        let root = self.root.clone();
        let id = tab.id;
        let handle = self.runtime.spawn(async move {
            let event = if introspect {
                let url = req.url.clone();
                let result = engine.introspect(req, root, path, selection).await;
                Event::Schema(id, job, url, result)
            } else {
                let result = engine.send(req, root, path, selection).await;
                Event::Response(id, job, result)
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
            Confirm::Close(index) => {
                self.tabs.remove(index);
                if self.tabs.is_empty() {
                    self.new_tab();
                } else if index < self.active || self.active >= self.tabs.len() {
                    self.active -= 1;
                }
            }
            Confirm::Switch(path) => self.scan(ctx, path),
        }
    }
    fn confirm(&mut self, ctx: &egui::Context, action: Confirm) {
        let dirty = match action {
            Confirm::Close(i) => self.tabs[i].dirty,
            _ => self.has_drafts(),
        };
        if dirty {
            self.confirm = Some(action)
        } else {
            self.perform(ctx, action)
        }
    }
    fn choose(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open Bruno collection")
            .pick_folder()
        {
            self.confirm(ctx, Confirm::Switch(path));
        }
    }
    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            mark(ui);
            ui.label(RichText::new("Bruno").size(19.).strong());
            ui.add_space(16.);
            if ui.button("Open collection").clicked() {
                self.choose(ui.ctx());
            }
            if ui.button("+  New").clicked() {
                self.new_tab();
            }
            if self.scan.is_some() {
                ui.spinner();
            }
            ui.separator();
            for (page, label) in [
                (Page::Requests, "Requests"),
                (Page::WebSocket, "WebSocket"),
                (Page::Grpc, "gRPC"),
            ] {
                if tab(ui, label, self.page == page).clicked() {
                    self.page = page;
                }
            }
            if let Some(root) = &self.root {
                if ui.button("Runner").clicked() {
                    self.file_pending = true;
                    let mut runner = Runner::new(root, &self.sidebar.tree, &self.selection);
                    let tx = self.tx.clone();
                    let ctx = ui.ctx().clone();
                    self.runtime.spawn_blocking(move || {
                        runner.check_protocols();
                        let _ = tx.send(Event::Runner(runner));
                        ctx.request_repaint();
                    });
                }
                if tab(ui, "Git", self.page == Page::Git).clicked() && self.page != Page::Git {
                    self.page = Page::Git;
                    if let Some(panel) = &mut self.git {
                        panel.refresh();
                    } else {
                        self.git = Some(GitPanel::new(root.clone()));
                    }
                }
            }
            if ui.button("Network").clicked() {
                match crate::network::Editor::new(self.root.as_deref()) {
                    Ok(editor) => self.network = Some(editor),
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let tab = &self.tabs[self.active];
                if self.page == Page::Requests {
                    if ui.add_enabled(tab.dirty, Button::new("Save")).clicked() {
                        if let Err(e) = self.save(ui.ctx()) {
                            self.error = Some(format!("{e:#}"));
                        }
                    } else if tab.dirty {
                        ui.colored_label(ACCENT, "Edited");
                    }
                }
            });
        });
    }
    fn side(&mut self, ui: &mut Ui) {
        let Some(root) = self.root.as_ref() else {
            section(ui, "COLLECTIONS");
            ui.add_space(10.);
            ui.colored_label(
                MUTED,
                "Open a Bruno folder to browse its requests and environments.",
            );
            if ui.button("Choose folder…").clicked() {
                self.choose(ui.ctx());
            }
            return;
        };
        let previous = self.selection.clone();
        let current = match self.page {
            Page::WebSocket => self.ws.doc.path.as_deref(),
            Page::Grpc => self.grpc.doc.path.as_deref(),
            _ => self.tabs[self.active].path(),
        };
        let action = self.sidebar.draw(ui, root, &mut self.selection, current);
        match action {
            Some(Action::Open(path)) => self.open(ui.ctx(), &path),
            Some(Action::Refresh) => self.scan(ui.ctx(), root.clone()),
            Some(Action::New) => self.new_tab(),
            None => {}
        }
        if self.selection != previous {
            match self.reset_session() {
                Ok(()) => self.store(),
                Err(error) => {
                    self.selection = previous;
                    self.error = Some(error.to_string());
                }
            }
        }
    }
    fn strip(&mut self, ui: &mut Ui) {
        let mut close = None;
        ScrollArea::horizontal().id_salt("strip").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, t) in self.tabs.iter().enumerate() {
                    ui.push_id(t.id, |ui| {
                        let title = format!(
                            "{}  {}{}",
                            t.request.method,
                            t.request.name,
                            if t.dirty { "  •" } else { "" }
                        );
                        let r = tab(ui, &title, self.active == i);
                        if r.clicked() {
                            self.active = i;
                        }
                        if r.middle_clicked()
                            || ui
                                .small_button("×")
                                .on_hover_text("Close request")
                                .clicked()
                        {
                            close = Some(i);
                        }
                    });
                    ui.separator();
                }
            });
        });
        if let Some(i) = close {
            self.confirm(ui.ctx(), Confirm::Close(i));
        }
    }
    fn content(&mut self, ui: &mut Ui) {
        if self.page == Page::WebSocket {
            self.ws
                .show(ui, &self.runtime, self.root.as_deref(), &self.selection);
            if let Some(action) = self.ws.file_action.take() {
                self.protocol_file(ui.ctx(), action);
            }
            return;
        }
        if self.page == Page::Grpc {
            self.grpc
                .show(ui, &self.runtime, self.root.as_deref(), &self.selection);
            if let Some(action) = self.grpc.file_action.take() {
                self.protocol_file(ui.ctx(), action);
            }
            return;
        }
        if self.page == Page::Git {
            let dirty = self.has_drafts();
            if let Some(git) = &mut self.git {
                git.has_drafts = dirty;
                if git.show(ui) {
                    self.selection.modules = false;
                    self.clear_tabs();
                    self.page = Page::Git;
                    if let Err(error) = self.reset_session() {
                        self.error = Some(error.to_string());
                    }
                    if let Some(root) = self.root.clone() {
                        self.scan(ui.ctx(), root);
                    }
                }
            }
            return;
        }
        self.strip(ui);
        ui.add_space(5.);
        let tab = &mut self.tabs[self.active];
        let send = ui
            .push_id(tab.id, |ui| {
                let was_graphql = tab.request.body_type == "graphql";
                let (edited, send) =
                    editor::request_bar(ui, &mut tab.request, tab.running.is_some());
                if !was_graphql && tab.request.body_type == "graphql" {
                    tab.section = Section::Body;
                }
                tab.dirty |= edited;
                ui.add_space(4.);
                let height = ui.available_height();
                TopBottomPanel::bottom("response-panel")
                    .resizable(true)
                    .default_height(height * 0.46)
                    .height_range(118.0..=(height - 127.).max(118.))
                    .frame(Frame::new().fill(BG).inner_margin(6))
                    .show_inside(ui, |ui| tab.render_reply(ui));
                CentralPanel::default()
                    .frame(Frame::new())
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
        if send || introspect {
            self.send(ui.ctx(), false, introspect);
        }
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if pressed(Key::O) {
            self.choose(ctx);
        } else if pressed(Key::N) {
            self.new_tab();
        } else if self.page == Page::Requests {
            if pressed(Key::S) && self.tabs[self.active].dirty {
                if let Err(e) = self.save(ctx) {
                    self.error = Some(format!("{e:#}"));
                }
            } else if pressed(Key::Enter) {
                self.send(ctx, self.tabs[self.active].stream.started(), false);
            } else if pressed(Key::W) {
                self.confirm(ctx, Confirm::Close(self.active));
            }
        }
    }
}

fn is_yaml_collection(path: &Path) -> bool {
    path.join("opencollection.yml").is_file() || path.join("opencollection.yaml").is_file()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        if self.file_pending && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && !self.file_pending
            && self.has_drafts()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Quit);
        }
        let switching = self.git.as_ref().is_some_and(GitPanel::switching);
        if !switching
            && self.runner.is_none()
            && self.network.is_none()
            && self.confirm.is_none()
            && !self.file_pending
            && self.scan.is_none()
        {
            self.shortcuts(ctx);
        }
        if (self.file_pending || self.scan.is_some()) && self.confirm.is_none() {
            CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
            });
            return;
        }
        TopBottomPanel::top("toolbar")
            .frame(Frame::new().fill(RAIL).inner_margin(10))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!switching, |ui| self.toolbar(ui));
            });
        if let Some(error) = &self.error {
            let mut dismiss = false;
            TopBottomPanel::bottom("error").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    dismiss = ui.button("Dismiss").clicked();
                    ui.colored_label(RED, error);
                });
            });
            if dismiss {
                self.error = None;
            }
        }
        if self.file_pending {
            return;
        }
        if self.page != Page::Git {
            SidePanel::left("files")
                .resizable(true)
                .default_width(236.)
                .width_range(180.0..=310.0)
                .frame(Frame::new().fill(RAIL).inner_margin(12))
                .show(ctx, |ui| self.side(ui));
        }
        if self.file_pending {
            return;
        }
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(12))
            .show(ctx, |ui| self.content(ui));
        if self.confirm.is_none()
            && self
                .runner
                .as_mut()
                .is_some_and(|runner| runner.show(ctx, &self.runtime, &self.engine))
        {
            self.runner = None;
        }
        if let Some(saved) = self.network.as_mut().and_then(|editor| editor.show(ctx)) {
            self.network = None;
            if saved {
                if let Err(error) = self.reset_session() {
                    self.error = Some(error.to_string());
                }
            }
        }
        if self.confirm.is_some() {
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
    }
}
