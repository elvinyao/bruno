mod api_specs;
mod app_menu;
pub use app_menu::install_panic_hook;
mod auth_editor;
#[cfg(test)]
mod b14_qa_tests;
#[cfg(test)]
mod b14_tests;
#[cfg(test)]
mod b14b_qa_tests;
#[cfg(test)]
mod b14b_tests;
#[cfg(test)]
mod b15b_qa_tests;
#[cfg(test)]
mod b15b_tests;
#[cfg(test)]
mod b15c_pages_tests;
#[cfg(test)]
mod b15c_qa_tests;
#[cfg(test)]
mod b15c_tests;
#[cfg(test)]
mod b16_qa_tests;
#[cfg(test)]
mod b16_tests;
#[cfg(test)]
mod b17_qa_tests;
#[cfg(test)]
mod b17_tests;
#[cfg(test)]
mod b18_tests;
#[cfg(test)]
mod b19_qa_tests;
#[cfg(test)]
mod b19_tests;
#[cfg(test)]
mod b20_qa_tests;
#[cfg(test)]
mod b20_tests;
#[cfg(test)]
mod b21_qa_tests;
#[cfg(test)]
mod b21_tests;
#[cfg(test)]
mod b21b_tests;
#[cfg(test)]
mod b21p2_qa_tests;
#[cfg(test)]
mod b22_qa_tests;
#[cfg(test)]
mod b22_rework_tests;
#[cfg(test)]
mod b22_tests;
#[cfg(test)]
mod b23_qa_tests;
#[cfg(test)]
mod b23_rework_tests;
#[cfg(test)]
mod b23_tests;
#[cfg(test)]
mod b24_qa_tests;
#[cfg(test)]
mod b24_tests;
#[cfg(test)]
mod b6b_qa_tests;
#[cfg(test)]
mod b9_qa_tests;
mod chrome;
mod collection;
mod create_collection;
mod dotenv_pane;
mod env_dialogs;
mod env_editor;
mod env_io;
mod env_space;
mod env_table;
mod environment;
mod examples;
mod file_mode;
#[cfg(test)]
mod fix1_tests;
#[cfg(test)]
mod fix2_tests;
mod folder;
#[cfg(test)]
mod git_tokens_qa_tests;
#[cfg(test)]
mod git_tokens_tests;
mod global_search;
mod install_packages;
mod items;
mod migrate_ui;
mod mocks;
mod modal;
mod open_pages;
mod openapi;
#[cfg(test)]
mod p1_qa_tests;
#[cfg(test)]
mod p1_tests;
mod preferences;
mod quit_dialog;
mod save_request;
mod secrets;
mod side_layout;
mod sidebar_ops;
mod slots;
#[cfg(test)]
mod smoke_tests;
mod snapshot;
mod stale;
mod tab_close;
mod tools;
mod untitled_save;
#[cfg(test)]
mod untitled_save_tests;
mod var_jobs;
mod variables;
mod welcome;
mod workspace_files;
mod workspace_ui;
use crate::{
    editor::{self, Section},
    engine::{self, Engine},
    graphql::{Panel as GraphqlPanel, Schema},
    response::{Reply, Viewer},
    runner::Runner,
    sidebar::{Action, Shell, Sidebar},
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
    /// Bruno's preview tab (B19): opened from the sidebar and not yet
    /// kept; the next request opened replaces it. A double click or an
    /// edit keeps it.
    preview: bool,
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
    /// The last response, kept while a send checks for `{{?prompt}}`
    /// values: it comes back when the send stops to ask.
    before_prompt: Option<Box<BeforePrompt>>,
    /// Bruno's "Input Required" form for this tab's send.
    prompt: Option<crate::prompts::Form>,
    /// The values typed in it, for the next send of this tab.
    prompt_answer: Option<std::collections::BTreeMap<String, String>>,
    /// When auto save last saw this tab edited.
    edited_at: Option<std::time::Instant>,
    /// Bruno's RequestNotFound: the tab's file was deleted on disk; with
    /// no unsaved edits the tab shows that page in place of the editor.
    missing: bool,
    /// File Mode's text of the file while it differs from the file.
    raw: Option<String>,
    /// While a save of this tab is written off the UI thread: the request
    /// (and File Mode text) it writes. Edits made meanwhile keep the tab
    /// unsaved once it lands.
    saving: Option<(Request, Option<String>)>,
    /// Save asked for again while one was in flight: it runs once that
    /// one lands, with the tab as it is then.
    resave: bool,
    /// The blank tab left when the last tab closes (or a collection has
    /// none): not a request yet, so Cmd/Ctrl+S has nothing to save.
    placeholder: bool,
}

/// Which pane of a request tab is collapsed (RQ-038).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Collapsed {
    Request,
    Response,
}

/// Bruno's CollapsedPanelIndicator: a strip with a chevron and the pane's
/// name; a click, Enter/Space, or a drag expands the pane again.
fn collapsed_indicator(ui: &mut Ui, label: &str, vertical: bool) -> bool {
    let rect = ui.max_rect();
    let response = ui
        .interact(
            rect,
            ui.id().with(("collapsed-indicator", label)),
            Sense::click_and_drag(),
        )
        .on_hover_text(format!("Click to expand {label} pane, or drag to resize"));
    if response.hovered() {
        ui.ctx().set_cursor_icon(if vertical {
            egui::CursorIcon::ResizeVertical
        } else {
            egui::CursorIcon::ResizeHorizontal
        });
    }
    let painter = ui.painter();
    let color = muted();
    if vertical {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            format!("{} {label}", if label == "Request" { "⌄" } else { "⌃" }),
            egui::FontId::proportional(12.),
            color,
        );
    } else {
        // The label runs down the strip, one letter a line.
        let mut y = rect.top() + 12.;
        for ch in label.chars() {
            painter.text(
                egui::pos2(rect.center().x, y),
                Align2::CENTER_CENTER,
                ch,
                egui::FontId::proportional(11.),
                color,
            );
            y += 13.;
        }
    }
    let keyed = response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
    response.clicked() || response.drag_started() || keyed
}

/// What a send clears and puts back when it stops for prompts.
struct BeforePrompt {
    reply: Option<Result<Reply>>,
    stream: Stream,
    sent_at: Option<std::time::Instant>,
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
            preview: false,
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
            before_prompt: None,
            prompt: None,
            prompt_answer: None,
            edited_at: None,
            missing: false,
            raw: None,
            saving: None,
            resave: false,
            placeholder: true,
        }
    }
    /// Put back the response a send cleared before it stopped to ask for
    /// prompt values (or was stopped while checking).
    fn restore_before_prompt(&mut self) {
        if let Some(before) = self.before_prompt.take() {
            self.reply = before.reply;
            self.stream = before.stream;
            self.sent_at = before.sent_at;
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
        // Bruno saves examples of HTTP requests only.
        self.viewer.examples = path.is_some() && self.request.body_type != "graphql";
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    /// A response example's tab (B16).
    Example,
    /// The collection's OpenAPI sync tab (B18).
    OpenApiSync,
    /// The collection's read-only API Spec tab (B18).
    ApiSpec,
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
    /// A validity check's answer, `None` when it was cancelled.
    Validity(u64, PathBuf, Option<crate::workspace::Validity>),
    Opened(PathBuf, Result<Opened>),
    SocketSaved(Result<Box<crate::ws::Document>>),
    GrpcSaved(Result<Box<crate::grpc::Document>>),
    Saved(u64, Result<Box<Document>>),
    Response(u64, u64, Result<Reply>, Box<crate::response::Outcome>),
    Schema(u64, u64, String, Result<Schema>),
    /// What the editor reads from the files around a request (or the
    /// collection, for an unsaved tab), read off the UI thread.
    Surroundings(SurroundingsKey, Surroundings),
    /// A read or write of a request file's examples finished (B16).
    Example(Box<examples::ExampleDone>),
    /// Open tabs' files read again after a scan (fix round 1).
    TabsRefreshed(Vec<stale::TabRefresh>),
    /// A stale save was reloaded or overwritten.
    StaleResolved(u64, bool, Result<Box<Document>>),
    /// The WebSocket or gRPC page's file read again after a scan: the
    /// document as it was sent and what it became, and whether it was
    /// read again (it had no edits and its request changed).
    ProtocolRefreshed(Box<(stale::ProtocolDoc, stale::ProtocolDoc)>, bool),
    /// A stale WebSocket or gRPC save was reloaded or overwritten.
    ProtocolStaleResolved(stale::Protocol, bool, Result<stale::ProtocolDoc>),
    /// A sidebar item's Delete finished.
    ItemDeleted(Box<items::ItemDeleted>),
    /// A sidebar drop's moves finished (B19).
    ItemsMoved(Box<sidebar_ops::ItemsMoved>),
    /// A Clone Collection finished: the new collection's folder (B19).
    CollectionCloned(std::result::Result<PathBuf, String>),
    /// "+ Add request" made its file (B19).
    RequestAdded(Box<sidebar_ops::RequestAdded>),
    /// The files the Variables sidebar reads (B20).
    VarDisk(variables::VarKey, Box<crate::varpanel::Disk>),
    /// A collection's sensitive values (B20).
    SentFields(PathBuf, Vec<crate::sensitive_scan::SentField>),
    /// A variable write of the sidebar, hover card or secret popovers
    /// finished (B20).
    VarJob(Box<var_jobs::Done>),
    /// An interrupted Migrate to YML found when a collection opened was
    /// rolled back: what to tell the user (B22).
    MigrationRecovered(Vec<String>),
}

/// The collection root, the request path (empty for an unsaved tab) and
/// the selected environment.
type SurroundingsKey = (PathBuf, PathBuf, Option<String>);

/// What the request editor shows from files around the request.
#[derive(Clone, Default)]
struct Surroundings {
    /// An inheriting request resolves to some authentication.
    auth: bool,
    /// Where an inheriting request's authentication comes from.
    inherited: Option<std::sync::Arc<crate::folderconfig::RequestInherited>>,
    /// Variables that whole `{{reference}}` values resolve against.
    variables: std::sync::Arc<crate::vartype::Resolvable>,
    /// Variables with their scopes, for the editors.
    known: std::sync::Arc<crate::codeedit::Known>,
    /// The collection's and folders' headers, outermost first (folder
    /// names are filled in from the sidebar).
    headers: std::sync::Arc<[editor::HeaderSource]>,
    /// The HTTP version an HTTP request goes out with.
    http_version: crate::default_headers::Version,
}

enum Confirm {
    Quit,
    /// Close these request tabs; some have unsaved changes.
    CloseTabs(Vec<u64>),
    /// Open these collections (the first comes up), discarding unsaved
    /// work that belongs to no collection.
    Switch(Vec<PathBuf>),
}

pub struct App {
    logo: TextureHandle,
    hide_sidebar: bool,
    /// The sidebar's drags, pending opens, background jobs and dialogs
    /// (B19).
    side_state: sidebar_ops::SidebarState,
    /// Bruno's Create Collection dialog while shown (B15c).
    create_collection: Option<create_collection::CollectionForm>,
    /// Bruno's Install packages dialog after a Postman import (B15c).
    package_report: Option<install_packages::PackageDialog>,
    /// About, global search, the transient list, the Rosetta banner and
    /// the error page (B23).
    overlay: app_menu::Overlays,
    stacked: bool,
    /// The tab the last single close (the tab's ×, Close, Close Tab) was
    /// for: its confirmation is Bruno's ConfirmRequestClose (RQ-005).
    close_one: Option<u64>,
    /// The quit question's list while it is up (SH-030).
    quit_list: Option<Vec<quit_dialog::QuitItem>>,
    /// The tab strip's overflow and scroll (RQ-009).
    strip: chrome::StripState,
    /// The active collection's state; the other open collections' are
    /// parked in `collections` and swapped in whole (B14).
    c: Box<slots::CollectionState>,
    /// The environments the shared settings code acts on right now.
    env_space: env_space::Space,
    global: env_space::GlobalEnvs,
    /// Global environments with unsaved changes of workspaces other than
    /// the active collection's, by workspace root.
    parked_globals: HashMap<PathBuf, env_space::GlobalEnvs>,
    runtime: Runtime,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    sequence: u64,
    prefs: Preferences,
    /// The runners of collections opened before, most recent last.
    runners: Vec<(PathBuf, Runner)>,
    network: Option<crate::network::Editor>,
    /// Bruno's "Clone Git Repository" dialog, while open.
    git_clone: Option<bruno_git::CloneDialog>,
    file_pending: bool,
    /// Request saves being written off the UI thread. Unlike
    /// `file_pending` they hold nothing back: Bruno keeps the editor live
    /// while it saves. Quit and other writes of the file wait for them.
    saves: usize,
    error: Option<String>,
    confirm: Option<Confirm>,
    /// Untitled requests being saved, each asked where in the system's
    /// save dialog off the UI thread.
    untitled: Option<untitled_save::Flow>,
    /// A collection Save Request made for the untitled requests of no
    /// collection: its first scan keeps them (B24).
    adopt_drafts: Option<PathBuf>,
    /// A tab whose save found its file changed on disk.
    stale_save: Option<u64>,
    /// The WebSocket or gRPC page whose save found its file changed.
    stale_protocol: Option<stale::Protocol>,
    /// Tab refreshes applied (tests wait on it).
    tab_refreshes: u64,
    quitting: bool,
    /// A quit answered while work held the window open: it closes once
    /// that work is done.
    quit_when_idle: bool,
    /// Quit's Save All steps still to run, and the one running.
    quit_steps: std::collections::VecDeque<quit_dialog::QuitStep>,
    quit_step: Option<quit_dialog::QuitStep>,
    /// Tests: validity checks wait while this is set.
    #[cfg(test)]
    validity_hold: std::sync::Arc<std::sync::atomic::AtomicBool>,
    toasts: crate::toast::Toasts,
    dialog: Option<items::Dialog>,
    /// The Create, Rename and Delete Example dialogs (B16).
    example_dialog: Option<examples::ExampleDialog>,
    /// Example reads and writes on their way (B16).
    example_jobs: usize,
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
    /// The open collections in the sidebar's own order (B14).
    collections: Vec<slots::Open>,
    /// The active collection's index in `collections`.
    current: Option<usize>,
    /// The collection shown before the active one, by root.
    previous: Option<PathBuf>,
    /// Collections of the last session whose folder could not be opened;
    /// they stay in the preferences until removed (Bruno's "Failed to
    /// open").
    missing: Vec<PathBuf>,
    /// Counts changes of the active collection, so that a frame that
    /// switched does not read the new collection's choices as edits.
    switches: u64,
    /// Whether a parked collection's state is in the fields right now.
    background: bool,
    /// The Remove Collection dialog, while open.
    removal: Option<slots::Removal>,
    /// The workspace's API Specs: sidebar section, page and dialogs (B22).
    api_specs: crate::apispec::ApiSpecs,
    /// Bruno's Migrate to YML modal and its running migration (B22).
    migration: Option<migrate_ui::Migration>,
    /// Bruno's collection sort order for the session.
    collection_sort: slots::SortOrder,
    /// The sidebar's search, row focus and drag state, shared by every
    /// collection's tree.
    shell: Shell,
    /// The active workspace's folder; its collections are the open ones
    /// (B14b).
    workspace: PathBuf,
    /// The default workspace's folder.
    default_workspace: PathBuf,
    /// Workspaces switched away from, with their collections as they were.
    parked_workspaces: Vec<(PathBuf, workspace_ui::ParkedWorkspace)>,
    /// The active workspace's collections known only by a Git remote.
    ghosts: Vec<crate::workspaces::Member>,
    /// Whether a parked workspace's collections are in the fields now.
    workspace_background: bool,
    workspace_ui: workspace_ui::WorkspaceUi,
    /// The workspace's mock servers and the running ones (B17).
    mocks: crate::mock::ui::Mocks,
    /// The open collections' roots and names, for mock servers.
    mock_refs: (Vec<PathBuf>, Vec<crate::mock::ui::CollectionRef>),
    /// OpenAPI sync's stored specs and polling (B18).
    openapi: openapi::OpenApi,
    /// The Variables sidebar (B20).
    vars: variables::VarState,
    /// Where a test's preferences are saved, in place of the test
    /// process's folder.
    #[cfg(test)]
    prefs_file_for_test: Option<PathBuf>,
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
        crate::response::set_var_hooks(crate::codeedit::read_only_set_var_hooks());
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
            side_state: Default::default(),
            create_collection: None,
            package_report: None,
            overlay: app_menu::Overlays::new(),
            stacked: false,
            close_one: None,
            quit_list: None,
            strip: Default::default(),
            c: Box::new(slots::CollectionState::new(1)?),
            env_space: Default::default(),
            global: Default::default(),
            parked_globals: HashMap::new(),
            runtime,
            tx,
            rx,
            sequence: 1,
            prefs: Default::default(),
            runners: Vec::new(),
            network: None,
            git_clone: None,
            file_pending: false,
            saves: 0,
            error: None,
            confirm: None,
            untitled: None,
            adopt_drafts: None,
            stale_save: None,
            stale_protocol: None,
            tab_refreshes: 0,
            curl: Default::default(),
            quitting: false,
            quit_when_idle: false,
            quit_steps: Default::default(),
            quit_step: None,
            #[cfg(test)]
            validity_hold: Default::default(),
            toasts: Default::default(),
            dialog: None,
            example_dialog: None,
            example_jobs: 0,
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
            collections: Vec::new(),
            current: None,
            previous: None,
            missing: Vec::new(),
            switches: 0,
            background: false,
            removal: None,
            migration: None,
            api_specs: Default::default(),
            collection_sort: Default::default(),
            shell: Default::default(),
            workspace: PathBuf::new(),
            default_workspace: workspace_ui::default_workspace(),
            parked_workspaces: Vec::new(),
            ghosts: Vec::new(),
            workspace_background: false,
            workspace_ui: Default::default(),
            mocks: Default::default(),
            mock_refs: Default::default(),
            openapi: openapi::OpenApi::new(),
            vars: Default::default(),
            #[cfg(test)]
            prefs_file_for_test: None,
        };
        let (prefs, problem) = Preferences::load_reporting();
        app.prefs = prefs;
        if let Some(problem) = problem {
            app.toasts.push(crate::toast::Kind::Error, problem);
        }
        app.workspace = app.default_workspace.clone();
        // Each test's app starts in its own default workspace, whatever an
        // earlier test left in the shared preferences.
        if cfg!(test) {
            app.prefs.workspaces = Default::default();
            app.prefs.app.sidebar = Default::default();
        }
        app.hide_sidebar = app.prefs.app.sidebar.collapsed;
        // Tests start empty, whatever an earlier test left in the
        // preferences or passed on the command line.
        if !cfg!(test) {
            let argument = std::env::args_os()
                .nth(1)
                .map(PathBuf::from)
                .map(|path| crate::workspaces::canonical(&path));
            app.start_with(ctx, argument);
        }
        // Bruno's SidebarAccordionProvider opens only Collections.
        app.api_specs.collapsed = true;
        app.mocks.collapsed = true;
        Ok(app)
    }

    /// Open the collections of the last session, and a collection or
    /// request file given on the command line (which comes up active).
    fn start_with(&mut self, ctx: &egui::Context, argument: Option<PathBuf>) {
        // Bruno's onboarding looks at the collections of the last session
        // before anything opens.
        let sample = self.onboard();
        // The workspace active at the last exit, while its file is valid;
        // the default one otherwise. The default one is made on the first
        // start, listing the collections open before workspaces (B14b).
        if !cfg!(test) && self.prefs.workspaces.active_workspace_path.is_none() {
            self.migrate_to_workspaces();
        }
        let workspace = self
            .prefs
            .workspaces
            .active_workspace_path
            .clone()
            .filter(|ws| {
                self.prefs.workspaces.last_opened_workspaces.contains(ws)
                    && crate::workspaces::open(ws).is_ok()
            })
            .unwrap_or_else(|| self.default_workspace.clone());
        self.workspace = workspace.clone();
        let (mut paths, ghosts) = self.workspace_paths(&workspace);
        self.ghosts = ghosts;
        // Bruno opens a new user's sample collection once the workspaces
        // are ready.
        if let Some(sample) = sample.filter(|_| workspace == self.default_workspace) {
            let sample = crate::workspaces::canonical(&sample);
            if !paths.contains(&sample) {
                paths.push(sample);
            }
        }
        let mut active = self.prefs.last.clone();
        let mut requested = None;
        if let Some(path) = argument {
            let root = if path.is_file() {
                let root = path
                    .ancestors()
                    .skip(1)
                    .find(|p| p.join("bruno.json").is_file() || is_yaml_collection(p))
                    .or_else(|| path.parent())
                    .map(Path::to_owned);
                requested = Some(path);
                root
            } else {
                Some(path)
            };
            if let Some(root) = root {
                let root = crate::workspaces::canonical(&root);
                if !paths.contains(&root) {
                    paths.push(root.clone());
                }
                active = Some(root);
            }
        }
        self.restore_collections(ctx, paths, active, requested);
    }
    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn scan(&mut self, ctx: &egui::Context, path: PathBuf) {
        let snapshot = (self.c.root.as_ref() != Some(&path))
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
        self.c.scan = Some(id);
        self.c.scan_first = self.c.root.as_deref() != Some(path.as_path());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let root = crate::workspaces::canonical(&path);
            // A migration a crash or power loss stopped is rolled back
            // before the collection is read (B22).
            let recovered = crate::migrate::recover(&root, &crate::migrate::backup_root());
            if !recovered.is_empty() {
                let _ = tx.send(Event::MigrationRecovered(recovered));
            }
            let result = Tree::scan(&root);
            let tabs = snapshot.and_then(|snapshot| {
                let tree = result.as_ref().ok()?;
                Some(Box::new(snapshot.load(&root, tree, requested)))
            });
            let _ = tx.send(Event::Scan(id, root, result, tabs));
            ctx.request_repaint();
        });
    }
    /// Start the request validity check of the tree just scanned, off the
    /// UI thread; a check still running for an earlier scan is cancelled.
    fn check_validity(&mut self, ctx: &egui::Context, root: &Path) {
        if let Some((_, cancel)) = self.c.validity.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let id = self.next();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.c.validity = Some((id, cancel.clone()));
        let paths = self.c.sidebar.tree.request_paths(root);
        let cache = self.c.validity_cache.clone();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // Until the first check is done the Overview counts it (Bruno's
        // collection loading).
        self.c.loading = (!self.c.loaded).then(|| (done.clone(), paths.len()));
        let root = root.to_owned();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        #[cfg(test)]
        let hold = self.validity_hold.clone();
        self.runtime.spawn_blocking(move || {
            #[cfg(test)]
            while hold.load(std::sync::atomic::Ordering::Relaxed)
                && !cancel.load(std::sync::atomic::Ordering::Relaxed)
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let found = crate::workspace::check_requests_counted(&paths, &cache, &cancel, &done);
            let _ = tx.send(Event::Validity(id, root, found));
            ctx.request_repaint();
        });
    }
    fn store(&mut self) {
        if let Some(root) = &self.c.root {
            self.prefs
                .selections
                .insert(root.clone(), self.c.selection.clone());
        }
        if !self.workspace_background {
            self.prefs.last = match self.current_root() {
                Some(root) => Some(root.to_owned()),
                None if !self.background => self.c.root.clone(),
                None => self.prefs.last.clone(),
            };
            self.prefs.open = self.open_paths();
            self.prefs.workspaces.active_workspace_path =
                (!self.default_active()).then(|| self.workspace.clone());
        }
        if !self.background {
            match self.current_root().map(Path::to_owned) {
                Some(root) => {
                    self.prefs
                        .workspaces
                        .last_active_collections
                        .insert(self.workspace.clone(), root);
                }
                None => {
                    self.prefs
                        .workspaces
                        .last_active_collections
                        .remove(&self.workspace);
                }
            }
        }
        self.sync_workspace_file();
        // Tests share one preferences file; like save_preferences, they
        // write none (one test's settings would leak into the next),
        // unless a test runs in a child process with a home of its own.
        if cfg!(test) && std::env::var_os("BRUNO_TEST_SAVE_PREFS").is_none() {
            return;
        }
        if let Err(e) = self.prefs.save() {
            self.error = Some(format!("Could not save preferences: {e}"));
        }
    }
    /// The parked collection an event belongs to; `None` for the active
    /// one and for events of the app as a whole.
    fn event_owner(&self, event: &Event) -> Option<usize> {
        self.collections.iter().position(|open| {
            open.parked
                .as_deref()
                .is_some_and(|slot| workspace_ui::owns(slot, event))
        })
    }
    /// Hand an event to the collection of the fields' workspace it
    /// belongs to.
    fn route(&mut self, ctx: &egui::Context, event: Event) {
        match self.event_owner(&event) {
            Some(i) => self.with_parked(i, |app| app.handle(ctx, event)),
            None => self.handle(ctx, event),
        }
    }
    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            // A drop's moves reach every open copy of its collection,
            // in this workspace and in the ones switched away from.
            let event = match event {
                Event::ItemsMoved(moved) => {
                    self.items_moved(ctx, *moved);
                    continue;
                }
                event => event,
            };
            let here = workspace_ui::owns(&self.c, &event) || self.event_owner(&event).is_some();
            match (here, self.workspace_owner(&event)) {
                (false, Some(w)) => self.with_workspace(w, |app| app.route(ctx, event)),
                _ => self.route(ctx, event),
            }
        }
        self.drop_unopened();
    }
    fn handle(&mut self, ctx: &egui::Context, event: Event) {
        {
            match event {
                Event::Files(id, result) => self.files_changed(id, result),
                Event::Scan(id, path, result, tabs) if self.c.scan == Some(id) => {
                    self.c.scan = None;
                    match result {
                        Ok(tree) => {
                            self.c.collection_auth.scanned(&path);
                            self.c.settings.scanned(&path);
                            self.vars.files_scanned();
                            self.c.config_page.scanned(&path);
                            if let Some(folder) = &mut self.c.folder {
                                folder.scanned();
                                if !folder.dir.is_dir() && !folder.dirty() {
                                    self.c.folder = None;
                                    if self.c.page == Page::Folder {
                                        self.c.page = Page::Overview;
                                    }
                                }
                            }
                            let first = self.c.root.as_ref() != Some(&path);
                            if first {
                                if let Err(e) = self.reset_session() {
                                    self.error = Some(e.to_string());
                                    return;
                                }
                                // A global draft is not this collection's: a
                                // new collection's first scan keeps its state.
                                let adopt = self.adopt_drafts.take_if(|root| *root == path);
                                if self.c.root.is_some()
                                    || (self.has_collection_drafts() && adopt.is_none())
                                {
                                    self.clear_tabs();
                                }
                                self.c.sidebar = Sidebar::default();
                                self.c.loaded = false;
                                self.c.selection = match self.prefs.selections.get(&path) {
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
                                self.c.root = Some(path.clone());
                                self.c.git = None;
                                self.c.other_git = None;
                                self.c.openapi = None;
                                self.c.api_spec = None;
                                if matches!(
                                    self.c.page,
                                    Page::Git | Page::OpenApiSync | Page::ApiSpec
                                ) {
                                    self.c.page = Page::Overview;
                                }
                                self.c.collection_section = Default::default();
                                self.c.settings_section = Default::default();
                                if self.c.tabs.len() == 1
                                    && self.c.tabs[0].empty()
                                    && self.c.page == Page::Requests
                                {
                                    self.c.page = Page::Overview;
                                }
                                self.c.monitor = Default::default();
                                self.store();
                            }
                            self.c.monitor.last = None;
                            let mut tree = tree;
                            tree.keep_invalid(&path, &self.c.sidebar.tree);
                            self.c.sidebar.replace(tree);
                            self.check_validity(ctx, &path);
                            if first {
                                // Bruno's createCollection collapses the new
                                // collection and its folders; the one that
                                // comes up is expanded (expandCollection).
                                self.c.sidebar.collapse_all();
                                if std::mem::take(&mut self.c.expand) {
                                    self.c.sidebar.expand_collection();
                                }
                            }
                            if let Some(runner) = &mut self.c.runner {
                                runner.refresh(&self.c.sidebar.tree);
                            }
                            if let Some(tabs) = tabs {
                                self.restore_tabs(*tabs);
                            }
                            // The app's own writes (a renumbering, a
                            // sync) leave open tabs saveable.
                            self.refresh_open_tabs(ctx);
                            self.refresh_protocol_docs(ctx);
                        }
                        Err(e) => {
                            // A collection that failed to open adopts nothing
                            // later.
                            self.adopt_drafts.take_if(|root| *root == path);
                            self.error = Some(format!("{e:#}"));
                        }
                    }
                }
                Event::Validity(id, path, found) if self.c.validating(id) => {
                    self.c.validity = None;
                    if found.is_some() {
                        self.c.loading = None;
                        self.c.loaded = true;
                    }
                    if let Some(found) = found {
                        self.c.validity_parsed = found.parsed;
                        if self.c.root.as_ref() == Some(&path) {
                            self.c.sidebar.tree.set_invalid(&path, found.invalid);
                        }
                    }
                }
                Event::Opened(path, result) => {
                    self.file_pending = false;
                    let preview = self.side_state.preview_pending.as_ref() == Some(&path);
                    if preview {
                        self.side_state.preview_pending = None;
                    }
                    match result {
                        Ok(Opened::Request(doc)) => {
                            self.c.page = Page::Requests;
                            if self.side_state.run_pending.as_ref() == Some(&path) {
                                self.side_state.run_pending = None;
                            }
                            self.open_document_as(path, *doc, preview);
                        }
                        Ok(Opened::WebSocket(doc)) => {
                            self.c.page = Page::WebSocket;
                            self.c.ws.open(doc);
                        }
                        Ok(Opened::Grpc(doc)) => {
                            self.c.page = Page::Grpc;
                            self.c.grpc.open(*doc);
                        }
                        Err(error) => {
                            if self.side_state.run_pending.as_ref() == Some(&path) {
                                self.side_state.run_pending = None;
                            }
                            self.error = Some(format!("{} — {error:#}", path.display()));
                        }
                    }
                }
                Event::SocketSaved(result) => self.protocol_saved(
                    ctx,
                    stale::Protocol::Ws,
                    result.map(stale::ProtocolDoc::Ws),
                ),
                Event::GrpcSaved(result) => self.protocol_saved(
                    ctx,
                    stale::Protocol::Grpc,
                    result.map(stale::ProtocolDoc::Grpc),
                ),
                Event::ProtocolRefreshed(docs, reloaded) => {
                    let (seen, new) = *docs;
                    self.protocol_refreshed(seen, new, reloaded)
                }
                Event::ProtocolStaleResolved(which, overwrite, result) => {
                    self.protocol_stale_resolved(ctx, which, overwrite, result)
                }
                Event::ItemDeleted(deleted) => self.item_deleted(ctx, *deleted),
                Event::ItemsMoved(moved) => self.items_moved(ctx, *moved),
                Event::CollectionCloned(result) => self.collection_cloned(ctx, result),
                Event::MigrationRecovered(messages) => self.migration_recovered(messages),
                Event::RequestAdded(added) => self.request_added(ctx, *added),
                Event::Saved(id, Err(error))
                    if matches!(
                        error.downcast_ref::<bruno_files::Error>(),
                        Some(bruno_files::Error::Stale)
                    ) =>
                {
                    self.saves = self.saves.saturating_sub(1);
                    if let Some(tab) = self.c.tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.saving = None;
                        tab.resave = false;
                    }
                    self.save_was_stale(id);
                }
                Event::TabsRefreshed(found) => self.tabs_refreshed(found),
                Event::StaleResolved(id, overwrite, result) => {
                    self.stale_resolved(ctx, id, overwrite, result)
                }
                Event::Saved(id, result) => self.request_saved(ctx, id, result),
                Event::Example(done) => self.example_done(ctx, *done),
                Event::VarDisk(key, disk) => self.vars.received(key, *disk),
                Event::VarJob(done) => self.var_job_done(ctx, *done),
                Event::SentFields(root, fields) => {
                    self.vars.sent_pending = false;
                    self.vars.sent = Some((root, std::sync::Arc::new(fields)));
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
                    if let Some(tab) = self.c.tabs.iter_mut().find(|tab| {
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
                    if let Some(tab) = self.c.tabs.iter_mut().find(|tab| {
                        tab.id == tab_id && tab.running.as_ref().is_some_and(|(id, _)| *id == job)
                    }) {
                        // The send stopped for {{?prompt}} values: nothing
                        // ran, and the last response comes back.
                        if let Some(need) = result
                            .as_ref()
                            .err()
                            .and_then(|e| e.downcast_ref::<crate::prompts::NeedPrompts>())
                        {
                            tab.prompt = Some(crate::prompts::Form::new(need.0.clone()));
                            tab.recording = None;
                            tab.running = None;
                            tab.restore_before_prompt();
                        } else {
                            tab.before_prompt = None;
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
                }
                _ => {}
            }
        }
    }
    fn after_save(&mut self, ctx: &egui::Context, saved: Result<()>) {
        self.file_pending = false;
        self.saved_rescan(ctx, saved);
    }

    /// After a save: its error, or the collection read again.
    fn saved_rescan(&mut self, ctx: &egui::Context, saved: Result<()>) {
        if let Err(error) = saved {
            self.error = Some(format!("Save failed — {error:#}"));
            return;
        }
        if let Some(root) = self.c.root.clone() {
            self.scan(ctx, root);
        }
        if let Some(git) = &mut self.c.git {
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
        if self.c.page == Page::WebSocket {
            let mut doc = self.c.ws.doc.clone();
            self.runtime.spawn_blocking(move || {
                finish(Event::SocketSaved(doc.save(&path).map(|_| Box::new(doc))));
            });
        } else {
            let mut doc = self.c.grpc.doc.clone();
            self.runtime.spawn_blocking(move || {
                finish(Event::GrpcSaved(doc.save(&path).map(|_| Box::new(doc))));
            });
        }
    }

    fn has_drafts(&self) -> bool {
        self.has_collection_drafts() || self.global.dirty()
    }

    /// Unsaved work of the collection in `c`, the global environments
    /// left out.
    fn has_collection_drafts(&self) -> bool {
        self.c.has_drafts()
    }

    fn clear_tabs(&mut self) {
        self.c.settings = Default::default();
        self.c.collection_auth = Default::default();
        self.c.folder = None;
        self.c.folder_tabs.clear();
        if self.c.page == Page::Folder {
            self.c.page = Page::Overview;
        }
        self.c.env_editor = Default::default();
        self.c.viewed_environment = None;
        self.c.env_list = Default::default();
        self.c.env_dialog = None;
        self.c.env_io = None;
        self.c.dotenv_pane = Default::default();
        self.c.env_colors.clear();
        self.c.env_toast = None;
        self.c.env_search.clear();
        self.c.system_key.clear();
        self.c.ws = Default::default();
        self.c.grpc = Default::default();
        self.c.tabs.clear();
        // Reopen history and the clipboard are app-wide: only this
        // collection's own files leave them.
        let mine = |app: &Self, path: &Path| match app.c.root.as_deref() {
            Some(root) => match app.collection_index(root) {
                Some(i) => app.owner_of_path(path) == Some(i),
                None => path.starts_with(root),
            },
            None => false,
        };
        let closed = std::mem::take(&mut self.closed_tabs);
        self.closed_tabs = closed
            .into_iter()
            .filter(|path| !mine(self, path))
            .collect();
        if self
            .clipboard
            .as_deref()
            .is_some_and(|path| mine(self, path))
        {
            self.clipboard = None;
        }
        if !self.background {
            self.dialog = None;
        }
        self.placeholder_tab();
    }

    // A different dotenv may identify another account on the same host.
    fn reset_session(&mut self) -> Result<()> {
        self.c.engine = Engine::new()?;
        // An open Cookies manager moves to the new session's jar; a parked
        // collection's new session is not the one it shows.
        if let Some((_, client)) = self.cookies.as_mut().filter(|_| !self.background) {
            *client = self.c.engine.cookie_client();
        }
        self.c.collection_auth.reset_session();
        // A run keeps going with the engine it started with, as Bruno's
        // runner does; only switching collections cancels it.
        self.c.ws.reset_session();
        self.c.grpc.reset_call();
        for tab in &mut self.c.tabs {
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
        self.placeholder_tab();
        self.c.tabs[self.c.active].placeholder = false;
    }
    /// The blank tab shown where no request tab is left.
    fn placeholder_tab(&mut self) {
        let id = self.next();
        self.c.tabs.push(Tab::new(id));
        self.c.active = self.c.tabs.len() - 1;
        self.c.page = Page::Requests;
    }
    /// A new unsaved tab holding `request` (New Request › From cURL).
    fn new_tab_with(&mut self, request: Request) {
        let id = self.next();
        let mut tab = Tab::new(id);
        tab.placeholder = false;
        tab.section = if request.body_type == "graphql" {
            Section::Body
        } else {
            Section::Params
        };
        tab.request = request;
        tab.dirty = true;
        self.c.tabs.push(tab);
        self.c.active = self.c.tabs.len() - 1;
        self.c.page = Page::Requests;
    }
    fn open(&mut self, ctx: &egui::Context, path: &Path) {
        let path = crate::workspaces::canonical(path);
        // A request of another open collection opens there (B14).
        if !self.background {
            if let Some(i) = self.owner_of_path(&path) {
                self.activate(i);
            }
        }
        if self.c.ws.doc.path.as_ref() == Some(&path) {
            self.c.page = Page::WebSocket;
            return;
        }
        if self.c.grpc.doc.path.as_ref() == Some(&path) {
            self.c.page = Page::Grpc;
            return;
        }
        if let Some(i) = self.c.tabs.iter().position(|t| t.path() == Some(&path)) {
            self.c.page = Page::Requests;
            self.c.active = i;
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
    /// Open `doc` in a tab, a preview tab when `preview` (only
    /// [`App::open_preview`]'s opens: the sidebar's click, a new or cloned
    /// request; every other open keeps its tab). As Bruno's addTab, the last tab takes its place when
    /// that one is still a preview — unless it holds unsaved edits, a
    /// reply or a running request, which a replaced tab would lose here.
    fn open_document_as(&mut self, path: PathBuf, doc: Document, preview: bool) {
        // A second read of a file already open (a click and a double
        // click) only shows its tab.
        if let Some(i) = self.c.tabs.iter().position(|t| t.path() == Some(&path)) {
            self.c.active = i;
            self.c.page = Page::Requests;
            return;
        }
        let last = self.c.tabs.len() - 1;
        let replaceable = |tab: &Tab| {
            tab.preview
                && !tab.dirty
                && tab.file.is_some()
                && tab.reply.is_none()
                && tab.running.is_none()
        };
        if self.c.tabs[self.c.active].empty() {
        } else if replaceable(&self.c.tabs[last]) {
            let id = self.next();
            self.c.tabs[last] = Tab::new(id);
            self.c.tabs[last].placeholder = false;
            self.c.active = last;
            self.c.page = Page::Requests;
        } else {
            self.new_tab();
        }
        self.c.tabs[self.c.active].preview = preview;
        let tab = &mut self.c.tabs[self.c.active];
        tab.request = doc.request.clone();
        tab.uploads = Default::default();
        crate::query::on_open(&mut tab.request);
        if tab.request.body_type != "none" {
            tab.section = Section::Body;
        }
        tab.file = Some((path, doc));
        tab.placeholder = false;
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

    fn save(&mut self, ctx: &egui::Context) -> Result<()> {
        self.save_at(ctx, self.c.active);
        Ok(())
    }

    /// Save the tab at `index`: its file is written off the UI thread
    /// (one save of a tab at a time; a second waits for the first), an
    /// untitled one asks where first.
    fn save_at(&mut self, ctx: &egui::Context, index: usize) {
        let Some(tab) = self.c.tabs.get_mut(index) else {
            return;
        };
        let id = tab.id;
        if tab.saving.is_some() {
            tab.resave = true;
            return;
        }
        // File Mode writes the file's text as typed (Bruno's saveFile).
        if let (Some(raw), Some((_, doc))) = (&tab.raw, &tab.file) {
            let (raw, mut doc) = (raw.clone(), doc.clone());
            tab.saving = Some((Self::prepared(tab), Some(raw.clone())));
            self.saves += 1;
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            self.runtime.spawn_blocking(move || {
                let result = doc.save_text(&raw).map(|()| doc).map_err(Into::into);
                let _ = tx.send(Event::Saved(id, result.map(Box::new)));
                ctx.request_repaint();
            });
            return;
        }
        let request = Self::prepared(tab);
        let Some((path, doc)) = &tab.file else {
            // Where to save it is asked off the UI thread.
            self.save_untitled(ctx, vec![id], untitled_save::Then::Save, false);
            return;
        };
        let (path, existing) = (path.clone(), Some(doc.clone()));
        self.spawn_save(ctx, id, path, request, existing);
    }

    /// Write a request tab's request off the UI thread: over `existing`,
    /// or to a new file at `path`. While a save of the tab is in flight
    /// this one waits and then writes the tab as it is by then.
    fn spawn_save(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        path: PathBuf,
        request: Request,
        existing: Option<Document>,
    ) {
        if let Some(tab) = self.c.tabs.iter_mut().find(|tab| tab.id == id) {
            if tab.saving.is_some() {
                tab.resave = true;
                return;
            }
            tab.saving = Some((request.clone(), None));
        }
        self.saves += 1;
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
    }

    /// A request save landed: the tab is saved unless it was edited while
    /// the file was written; a save asked for meanwhile runs now.
    fn request_saved(&mut self, ctx: &egui::Context, id: u64, result: Result<Box<Document>>) {
        self.saves = self.saves.saturating_sub(1);
        let mut again = None;
        let saved = result.map(|doc| {
            if let Some(index) = self.c.tabs.iter().position(|tab| tab.id == id) {
                let tab = &mut self.c.tabs[index];
                let sent = tab.saving.take();
                let edited = match &sent {
                    Some((_, Some(raw))) => tab.raw.as_ref() != Some(raw),
                    Some((request, None)) => tab.raw.is_some() || Self::prepared(tab) != *request,
                    None => false,
                };
                if !edited {
                    // A File Mode save: the request is what the text reads as.
                    if tab.raw.take().is_some() {
                        tab.request = doc.request.clone();
                        crate::query::on_open(&mut tab.request);
                    }
                    tab.request.name.clone_from(&doc.request.name);
                    tab.dirty = false;
                }
                tab.file = Some((doc.path().to_owned(), *doc));
                if std::mem::take(&mut tab.resave) && tab.dirty {
                    again = Some(index);
                }
            }
        });
        if saved.is_err() {
            if let Some(tab) = self.c.tabs.iter_mut().find(|tab| tab.id == id) {
                tab.saving = None;
                tab.resave = false;
            }
        }
        self.saved_rescan(ctx, saved);
        if let Some(index) = again {
            self.save_at(ctx, index);
        }
    }
    fn send(&mut self, ctx: &egui::Context, resend: bool, introspect: bool) {
        let job = self.next();
        let tab = &mut self.c.tabs[self.c.active];
        if let Some((_, handle)) = tab.running.take() {
            handle.abort();
            // A send stopped while it checked for prompts leaves the last
            // response as it was.
            tab.restore_before_prompt();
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
        let mut engine = self.c.engine.clone();
        // Bruno asks for {{?prompt}} values first; a send from the form
        // carries them.
        engine.prompts = match tab.prompt_answer.take() {
            Some(values) => crate::prompts::Prompts::Answered(values),
            None if introspect => crate::prompts::Prompts::Off,
            None => crate::prompts::Prompts::Ask,
        };
        // Which prompts a request has is known only once the engine has read
        // its surroundings, off this thread. Until then the last response is
        // kept aside, to come back if the send stops to ask (Bruno asks
        // before it clears anything).
        let stream = std::mem::take(&mut tab.stream);
        let reply = tab.reply.take();
        if engine.prompts == crate::prompts::Prompts::Ask {
            tab.before_prompt = Some(Box::new(BeforePrompt {
                reply,
                stream,
                sent_at: tab.sent_at,
            }));
        } else {
            tab.before_prompt = None;
        }
        tab.sent_at = Some(std::time::Instant::now());
        engine.on_sse = Some(tab.stream.observer(ctx.clone()));
        engine.uploads = tab.uploads.clone();
        let req = tab.request.clone();
        let path = tab.path().map(Path::to_owned);
        let selection = self.c.selection.clone();
        let root = self.c.root.clone();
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
        // The reply lives on the tab here (in Bruno, on the request), so
        // a sent preview tab is kept rather than replaced and its reply lost.
        tab.preview = false;
    }
    /// Bruno's PromptVariablesModal: Continue sends the request with the
    /// values, Cancel sends nothing.
    fn prompt_dialog(&mut self, ctx: &egui::Context) {
        let Some(index) = self.c.tabs.iter().position(|t| t.prompt.is_some()) else {
            return;
        };
        let tab = &mut self.c.tabs[index];
        let Some(answer) = tab.prompt.as_mut().and_then(|form| form.show(ctx)) else {
            return;
        };
        tab.prompt = None;
        if let crate::prompts::Answer::Continue(values) = answer {
            tab.prompt_answer = Some(values);
            self.c.active = index;
            self.send(ctx, false, false);
        }
    }
    fn perform(&mut self, ctx: &egui::Context, action: Confirm) {
        match action {
            Confirm::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Confirm::CloseTabs(ids) => self.close_now(&ids, true),
            Confirm::Switch(paths) => self.open_several_now(ctx, paths),
        }
    }
    fn confirm(&mut self, ctx: &egui::Context, action: Confirm) {
        let dirty = match &action {
            Confirm::CloseTabs(ids) => self
                .c
                .tabs
                .iter()
                .any(|tab| tab.dirty && ids.contains(&tab.id)),
            _ => self.has_drafts() || self.c.git.as_ref().is_some_and(GitPanel::editing_conflict),
        };
        if dirty {
            self.confirm = Some(action)
        } else {
            self.perform(ctx, action)
        }
    }
    /// Close request tabs, asking first when any has unsaved changes.
    fn close_tabs(&mut self, ctx: &egui::Context, ids: Vec<u64>) {
        self.close_one = None;
        if !ids.is_empty() {
            self.confirm(ctx, Confirm::CloseTabs(ids));
        }
    }

    /// Close one request tab (its ×, Close, Close Tab): with unsaved
    /// changes Bruno asks with ConfirmRequestClose.
    fn close_tab(&mut self, ctx: &egui::Context, id: u64) {
        self.close_tabs(ctx, vec![id]);
        self.close_one = Some(id);
    }

    /// Close request tabs without asking. If the active tab closes, the last
    /// remaining tab becomes active, like Bruno.
    fn close_now(&mut self, ids: &[u64], remember: bool) {
        let closed: Vec<usize> = self
            .c
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| ids.contains(&tab.id))
            .map(|(i, _)| i)
            .collect();
        if remember {
            let paths: Vec<PathBuf> = closed
                .iter()
                .filter_map(|&i| self.c.tabs[i].path().map(Path::to_owned))
                .collect();
            tab_close::remember_closed(&mut self.closed_tabs, paths.iter().map(PathBuf::as_path));
        }
        let active = tab_close::active_after_close(self.c.tabs.len(), self.c.active, &closed);
        self.c.tabs.retain(|tab| !ids.contains(&tab.id));
        match active {
            Some(active) => self.c.active = active,
            None => self.placeholder_tab(),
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

    /// Save a request tab that has a file, synchronously. Ok(false) for an
    /// untitled request: where it goes is asked off the UI thread, through
    /// [`App::save_untitled`].
    fn save_now(&mut self, id: u64) -> Result<bool> {
        let Some(index) = self.c.tabs.iter().position(|tab| tab.id == id) else {
            return Ok(true);
        };
        let tab = &self.c.tabs[index];
        let Some((_, doc)) = &tab.file else {
            return Ok(false);
        };
        let mut doc = doc.clone();
        doc.request = Self::prepared(tab);
        doc.save()?;
        let tab = &mut self.c.tabs[index];
        tab.request.name.clone_from(&doc.request.name);
        tab.file = Some((doc.path().to_owned(), doc));
        tab.dirty = false;
        Ok(true)
    }

    /// Discard a request tab's unsaved changes.
    fn revert(&mut self, index: usize) {
        let tab = &mut self.c.tabs[index];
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

    /// Where the Open Collection folder dialog answers.
    fn choose_id() -> Id {
        Id::new("open-collection-folder")
    }

    fn choose(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new().set_title("Open Bruno collection");
        let location = &self.prefs.app.general.default_location;
        if !location.is_empty() && Path::new(location).is_dir() {
            dialog = dialog.set_directory(location);
        }
        crate::picker::open(ctx, Self::choose_id(), move || dialog.pick_folder());
    }

    /// Native dialogs opened by the app itself that answered.
    fn picked(&mut self, ctx: &egui::Context) {
        use crate::picker::answer;
        if let Some(path) = answer::<PathBuf>(ctx, Self::choose_id()) {
            self.request_open(ctx, path);
        }
        self.untitled_step(ctx);
        self.run_quit_steps(ctx);
        if let Some(path) = answer::<PathBuf>(ctx, Self::open_workspace_id()) {
            self.workspace_chosen(ctx, &path);
        }
        if let Some(folders) = answer::<Vec<PathBuf>>(ctx, Self::collection_folders_id()) {
            self.collection_folders_chosen(ctx, folders);
        }
        match answer::<Result<(), String>>(ctx, Self::export_workspace_id()) {
            Some(Ok(())) => self.toasts.success("Workspace exported successfully"),
            Some(Err(error)) => self.toasts.error(error),
            None => {}
        }
    }
    fn side(&mut self, ui: &mut Ui) {
        self.adopt_current();
        // Bruno's SidebarContent: the sections share the height equally
        // among those open; a closed one is its header, and a closed one
        // below an open one sits at the bottom (it follows in order).
        let area = ui.available_rect_before_wrap();
        let open = [
            !self.shell.section_collapsed,
            !self.api_specs.collapsed,
            !self.mocks.collapsed,
        ];
        let heights = crate::sidebar::section_heights(area.height(), open);
        let mut top = area.top();
        let mut rects = [Rect::NOTHING; 3];
        for (rect, height) in rects.iter_mut().zip(heights) {
            *rect = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), height));
            top += height;
        }
        ui.allocate_rect(area, Sense::hover());
        for (i, rect) in rects.into_iter().enumerate().skip(1) {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                ui.painter()
                    .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, edge()));
                Frame::new()
                    .inner_margin(Margin::symmetric(4, 4))
                    .show(ui, |ui| {
                        ui.set_width(rect.width() - 8.);
                        if i == 1 {
                            ScrollArea::vertical()
                                .id_salt("api-specs-scroll")
                                .auto_shrink([false, true])
                                .max_height(rect.height() - 8.)
                                .show(ui, |ui| self.spec_section(ui));
                        } else {
                            ScrollArea::vertical()
                                .id_salt("mock-servers-scroll")
                                .auto_shrink([false, true])
                                .max_height(rect.height() - 8.)
                                .show(ui, |ui| self.mock_section(ui));
                        }
                    });
            });
        }
        let collections = rects[0];
        ui.scope_builder(egui::UiBuilder::new().max_rect(collections), |ui| {
            ui.set_clip_rect(collections.intersect(ui.clip_rect()));
            self.collections_section(ui);
        });
    }

    /// The Collections section (Bruno's CollectionsSection).
    fn collections_section(&mut self, ui: &mut Ui) {
        let current: Option<PathBuf> = match self.c.page {
            Page::WebSocket => self.c.ws.doc.path.clone(),
            Page::Grpc => self.c.grpc.doc.path.clone(),
            Page::Requests => self.c.tabs[self.c.active].path().map(Path::to_owned),
            Page::Example => self
                .c
                .examples
                .get(self.c.active_example)
                .map(|page| page.path.clone()),
            _ => None,
        };
        let current_example = (self.c.page == Page::Example)
            .then(|| self.c.examples.get(self.c.active_example).map(|p| p.index))
            .flatten();
        self.shell.can_paste = self.clipboard.is_some();
        self.shell.has_drafts = self.c.has_drafts()
            || self.collections.iter().any(|open| {
                open.parked
                    .as_deref()
                    .is_some_and(slots::CollectionState::has_drafts)
            });
        let order = self.sidebar_order();
        let fallbacks: Vec<String> = self
            .collections
            .iter()
            .map(|open| {
                open.root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let sort = (
            self.collection_sort.next().label(),
            self.collection_sort.glyph(),
        );
        let refresh = self.c.root.is_some();
        let ghosts: Vec<(String, String)> = self
            .ghosts
            .iter()
            .map(|g| (g.name.clone(), g.remote.clone().unwrap_or_default()))
            .collect();
        self.shell.workspace_git = !self.default_active();
        self.shell.held = self.modal_open();
        let external: Vec<bool> = self
            .collections
            .iter()
            .map(|open| crate::wsops::is_external(&self.workspace, &open.root))
            .collect();
        let action = {
            let mut own = Some(&mut self.c.sidebar);
            let scanning = self.c.scan.is_some() && self.c.scan_first;
            let mut views: Vec<Option<(&Path, &mut Sidebar, bool, bool)>> = self
                .collections
                .iter_mut()
                .map(|open| {
                    let root = open.root.as_path();
                    match open.parked.as_deref_mut() {
                        Some(slot) => {
                            let loading = slot.scan.is_some() && slot.scan_first;
                            Some((root, slot.sidebar_mut(), false, loading))
                        }
                        None => own.take().map(|view| (root, view, true, scanning)),
                    }
                })
                .collect();
            let mut entries: Vec<crate::sidebar::Entry> = order
                .iter()
                .filter_map(|&index| {
                    let (root, view, active, loading) = views[index].take()?;
                    Some(crate::sidebar::Entry {
                        index,
                        root,
                        view,
                        active,
                        loading,
                        current: current.as_deref(),
                        fallback: &fallbacks[index],
                        external: external[index],
                        current_example: if active { current_example } else { None },
                    })
                })
                .collect();
            self.shell
                .draw(ui, &mut entries, &self.missing, &ghosts, sort, refresh)
        };
        let ctx = ui.ctx().clone();
        // While a drop's files move, the other collections wait: the
        // moved tabs must still be where the drop's outcome finds them.
        let other = match &action {
            Some(
                Action::Open(i, ..)
                | Action::Root(i, ..)
                | Action::Item(i, ..)
                | Action::Example(i, ..)
                | Action::AddRequest(i, ..)
                | Action::Pin(i, ..)
                | Action::DropItems { index: i, .. },
            ) => Some(*i) != self.current,
            Some(Action::CloseAll | Action::Move(..) | Action::RemoveCollections(_)) => true,
            _ => false,
        };
        if other && self.items_moving() {
            return;
        }
        if matches!(
            action,
            Some(
                Action::Open(..)
                    | Action::Root(..)
                    | Action::Item(..)
                    | Action::Example(..)
                    | Action::InvalidFiles(..)
            )
        ) {
            self.workspace_ui.home = None;
            self.workspace_ui.manage = false;
            self.mocks.shown = false;
        }
        match action {
            Some(Action::Open(i, path)) => {
                self.activate(i);
                self.open_preview(&ctx, &path);
            }
            Some(Action::Root(i, crate::sidebar::Command::Remove)) => {
                // The active collection stays active while another one is
                // removed; this also works before its first scan finishes.
                let root = self.collections[i].root.clone();
                self.request_remove(vec![root]);
            }
            Some(Action::Root(i, command)) => {
                self.activate(i);
                self.root_command(&ctx, command);
            }
            Some(Action::Item(i, command, path, directory)) => {
                self.activate(i);
                self.item_command(&ctx, command, path, directory)
            }
            Some(Action::Example(i, path, index, command)) => {
                self.activate(i);
                self.example_command(&ctx, path, index, command)
            }
            Some(Action::NewCollection) => self.start_inline_create(),
            Some(Action::CreateCollection(name, outside)) => {
                self.inline_create(&ctx, &name, outside)
            }
            Some(Action::AdvancedCreate(name)) => self.open_create_collection(&name),
            Some(Action::OpenChooseFolder) => {
                self.open_collection_modal(Some(workspace_ui::OpenPage::ChooseFolder))
            }
            Some(Action::Refresh) => {
                if let Some(root) = &self.c.root {
                    self.scan(&ctx, root.clone());
                }
            }
            Some(Action::Sort) => self.collection_sort = self.collection_sort.next(),
            Some(Action::CloseAll) => {
                let roots = order
                    .iter()
                    .map(|&i| self.collections[i].root.clone())
                    .collect();
                self.request_remove(roots);
            }
            Some(Action::SaveAll) => self.save_all_collections(&ctx),
            Some(Action::Retry(path)) => {
                self.missing.retain(|p| *p != path);
                self.open_collection(&ctx, path, None);
            }
            Some(Action::Forget(path)) => {
                self.missing.retain(|p| *p != path);
                self.store();
            }
            Some(Action::Terminal) => {
                let ws = self.workspace.clone();
                self.open_in_terminal(&ws);
            }
            Some(Action::WorkspaceGit) => self.show_workspace_git(),
            Some(Action::OpenModal) => self.open_collection_modal(None),
            Some(Action::Ghost(i, command)) => {
                if let Some(member) = self.ghosts.get(i).cloned() {
                    self.ghost_command(&ctx, &member, command);
                }
            }
            Some(Action::Move(roots, to)) => {
                // Bruno's moveCollectionAndPersist for each dragged
                // collection in order: each goes just before the target.
                if let Some(target) = self.collections.get(to).map(|open| open.root.clone()) {
                    for root in roots {
                        if let (Some(from), Some(to)) =
                            (self.collection_index(&root), self.collection_index(&target))
                        {
                            self.move_collection(from, to);
                        }
                    }
                }
            }
            Some(Action::AddRequest(i, dir, kind)) => {
                self.activate(i);
                self.add_request(&ctx, dir, kind);
            }
            Some(Action::Pin(i, path)) => {
                self.activate(i);
                self.pin_tab(&ctx, &path);
            }
            Some(Action::DropItems {
                index,
                items,
                target,
                target_is_dir,
                drop,
            }) => {
                self.activate(index);
                self.drop_items(&ctx, items, target, target_is_dir, drop);
            }
            Some(Action::RemoveCollections(roots)) => self.request_remove(roots),
            Some(Action::InvalidFiles(i)) => {
                self.activate(i);
                self.root_command(&ctx, crate::sidebar::Command::Settings);
                self.c.collection_section = collection::Section::Overview;
                self.overlay.scroll_to_not_loaded = true;
            }
            Some(Action::DeleteItems(entries)) => {
                let entries = entries
                    .into_iter()
                    .map(|(root, path, directory)| {
                        let name = self.item_title(&root, &path);
                        (root, path, directory, name)
                    })
                    .collect();
                self.side_state.dialog = Some(sidebar_ops::SidebarDialog::DeleteMany { entries });
            }
            None => {}
        }
    }
    fn content(&mut self, ui: &mut Ui) {
        if self.c.page == Page::Preferences {
            if self.prefs_tab {
                self.preferences_page(ui);
            } else {
                self.c.page = Page::Requests;
            }
            return;
        }
        if self.c.page == Page::Overview {
            self.overview(ui);
            return;
        }
        if self.c.page == Page::Folder {
            self.folder_settings(ui);
            return;
        }
        if self.c.page == Page::Example {
            self.example_content(ui);
            return;
        }
        if self.c.page == Page::Runner {
            let loading = self.c.scan.is_some();
            match &mut self.c.runner {
                Some(runner) => runner.show(
                    ui,
                    &self.runtime,
                    &self.c.engine,
                    &self.c.selection,
                    loading,
                ),
                None => self.c.page = Page::Overview,
            }
            return;
        }
        if self.c.page == Page::WebSocket {
            let path = self.c.ws.doc.path.clone();
            let vars = self.c.ws.doc.variables();
            self.protocol_known(ui.ctx(), path, &vars);
            share_engine(&mut self.c.ws.engine, self.c.root.is_some(), &self.c.engine);
            self.c
                .ws
                .show(ui, &self.runtime, self.c.root.as_deref(), &self.c.selection);
            if let Some(action) = self.c.ws.file_action.take() {
                self.protocol_file(ui.ctx(), action);
            }
            return;
        }
        if self.c.page == Page::Grpc {
            let path = self.c.grpc.doc.path.clone();
            let vars = self.c.grpc.doc.variables();
            self.protocol_known(ui.ctx(), path, &vars);
            share_engine(
                &mut self.c.grpc.engine,
                self.c.root.is_some(),
                &self.c.engine,
            );
            self.c
                .grpc
                .show(ui, &self.runtime, self.c.root.as_deref(), &self.c.selection);
            if let Some(action) = self.c.grpc.file_action.take() {
                self.protocol_file(ui.ctx(), action);
            }
            if std::mem::take(&mut self.c.grpc.open_protobuf_settings) && self.c.root.is_some() {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Protobuf;
            }
            return;
        }
        if self.c.page == Page::OpenApiSync {
            if self.c.openapi.is_some() {
                self.openapi_page(ui);
            } else {
                self.c.page = Page::Overview;
            }
            return;
        }
        if self.c.page == Page::ApiSpec {
            if self.c.api_spec.is_some() {
                self.api_spec_page(ui);
            } else {
                self.c.page = Page::Overview;
            }
            return;
        }
        if self.c.page == Page::Git {
            self.git_scope(ui);
            let dirty = self.has_drafts();
            if let Some(git) = &mut self.c.git {
                git.has_drafts = dirty;
                git.set_token_hosts(&self.prefs.app.git_token_hosts);
                let switched = git.show(ui);
                for text in git.take_toasts() {
                    self.toasts.success(text);
                }
                if let Some(hosts) = git.take_token_hosts() {
                    // Host names only: the tokens stay with Git's helper.
                    self.prefs.app.git_token_hosts = hosts;
                    let saved = match self.prefs_file() {
                        Some(path) => self.prefs.save_in(path),
                        None => Err(anyhow::anyhow!("No configuration folder")),
                    };
                    if let Err(error) = saved {
                        self.toasts.push(
                            crate::toast::Kind::Error,
                            format!("Failed to update preferences: {error}"),
                        );
                    }
                }
                if switched {
                    self.remember_tabs();
                    self.c.selection.modules = false;
                    self.c.monitor = Default::default();
                    self.clear_tabs();
                    self.c.page = Page::Git;
                    if let Err(error) = self.reset_session() {
                        self.error = Some(error.to_string());
                    }
                    if let Some(root) = self.c.root.clone() {
                        self.scan_with_tabs(ui.ctx(), root, None);
                    }
                }
            }
            return;
        }

        // Bruno's start page while nothing is open (B14b).
        if self.c.root.is_none() && self.c.tabs.len() == 1 && self.c.tabs[0].empty() {
            self.start_page(ui);
            return;
        }
        // Bruno's RequestNotFound: the file is gone and nothing is unsaved.
        if self.c.tabs[self.c.active].missing && !self.c.tabs[self.c.active].dirty {
            if stale::request_not_found(ui) {
                let id = self.c.tabs[self.c.active].id;
                self.close_now(&[id], false);
            }
            return;
        }
        if self.c.file_mode && self.c.tabs[self.c.active].file.is_some() {
            if self.file_editor(ui) {
                if let Err(err) = self.save(ui.ctx()) {
                    self.error = Some(format!("{err:#}"));
                }
            }
            return;
        }
        let context = self.editor_context(ui.ctx());
        let tab = &mut self.c.tabs[self.c.active];
        let mut save = false;
        let mut generate = false;
        let mut reply_action = None;
        let mut open_auth = None;
        let mut open_headers = None;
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
                let area = ui.available_rect_before_wrap();
                // Bruno keeps the orientation the preference names, however
                // narrow the window (RQ-037).
                let vertical = stacked;
                // RQ-038: a pane dragged to the edge collapses to an
                // indicator; clicking (or dragging) the indicator expands it.
                let collapsed_id = egui::Id::new(("pane-collapsed", tab.id));
                let collapsed: Option<Collapsed> = ui.data(|d| d.get_temp(collapsed_id));
                if let Some(pane) = collapsed {
                    let (label, salt) = match pane {
                        Collapsed::Request => ("Request", "request-collapsed"),
                        Collapsed::Response => ("Response", "response-collapsed"),
                    };
                    let mut expand = false;
                    let frame = Frame::new().fill(bg());
                    match (pane, vertical) {
                        (Collapsed::Response, true) => TopBottomPanel::bottom(salt)
                            .exact_height(28.)
                            .frame(frame)
                            .show_inside(ui, |ui| expand = collapsed_indicator(ui, label, true)),
                        (Collapsed::Response, false) => SidePanel::right(salt)
                            .exact_width(28.)
                            .frame(frame)
                            .show_inside(ui, |ui| expand = collapsed_indicator(ui, label, false)),
                        (Collapsed::Request, true) => TopBottomPanel::top(salt)
                            .exact_height(28.)
                            .frame(frame)
                            .show_inside(ui, |ui| expand = collapsed_indicator(ui, label, true)),
                        (Collapsed::Request, false) => SidePanel::left(salt)
                            .exact_width(28.)
                            .frame(frame)
                            .show_inside(ui, |ui| expand = collapsed_indicator(ui, label, false)),
                    };
                    if expand {
                        ui.data_mut(|d| d.remove::<Collapsed>(collapsed_id));
                    }
                    if pane == Collapsed::Request {
                        CentralPanel::default()
                            .frame(Frame::new().fill(bg()).inner_margin(6))
                            .show_inside(ui, |ui| reply_action = tab.render_reply(ui, stacked));
                        return send;
                    }
                } else if vertical {
                    TopBottomPanel::bottom("response-panel")
                        .resizable(true)
                        .default_height(height * 0.46)
                        .height_range(118.0..=(height - 127.).max(118.))
                        .frame(Frame::new().fill(bg()).inner_margin(6))
                        .show_inside(ui, |ui| reply_action = tab.render_reply(ui, stacked));
                } else {
                    // Bruno's clamp: the request pane keeps
                    // MIN_LEFT_PANE_WIDTH however narrow the window, and
                    // the response MIN_RIGHT_PANE_WIDTH while there is
                    // room for it; else the response takes what is left
                    // (RQ-037).
                    const MIN_LEFT_PANE_WIDTH: f32 = 350.;
                    const MIN_RIGHT_PANE_WIDTH: f32 = 490.;
                    let most = (width - MIN_LEFT_PANE_WIDTH).max(0.);
                    SidePanel::right("response-side")
                        .resizable(true)
                        .default_width((width * 0.54).clamp(MIN_RIGHT_PANE_WIDTH.min(most), most))
                        .width_range(MIN_RIGHT_PANE_WIDTH.min(most)..=most)
                        .frame(Frame::new().fill(bg()).inner_margin(Margin {
                            left: 16,
                            ..Default::default()
                        }))
                        .show_inside(ui, |ui| reply_action = tab.render_reply(ui, stacked));
                }
                if collapsed.is_none() {
                    // Bruno's handleDragbarMouseDown: a double click on the
                    // divider puts the panes back to their default sizes.
                    let panel = if vertical {
                        "response-panel"
                    } else {
                        "response-side"
                    };
                    let bar = ui
                        .ctx()
                        .read_response(egui::Id::new(panel).with("__resize"))
                        .map(|r| r.rect);
                    // Bruno's `e.detail > 1`: a double or a triple click.
                    let double = ui.input(|i| {
                        let button = egui::PointerButton::Primary;
                        (i.pointer.button_double_clicked(button)
                            || i.pointer.button_triple_clicked(button))
                        .then(|| i.pointer.interact_pos())
                        .flatten()
                    });
                    if let (Some(bar), Some(at)) = (bar, double) {
                        if bar.contains(at) {
                            reset_split(ui.ctx(), panel);
                        }
                    }
                    // Bruno's COLLAPSE_EDGE_THRESHOLD: the divider dragged
                    // within 80 px of an edge collapses that side's pane.
                    let panel = if vertical {
                        "response-panel"
                    } else {
                        "response-side"
                    };
                    let resize = egui::Id::new(panel).with("__resize");
                    let dragging = ui.ctx().read_response(resize).is_some_and(|r| r.dragged());
                    if let (true, Some(p)) = (dragging, ui.ctx().pointer_interact_pos()) {
                        const EDGE: f32 = 80.;
                        let pane = if vertical {
                            (p.y > area.bottom() - EDGE)
                                .then_some(Collapsed::Response)
                                .or((p.y < area.top() + EDGE).then_some(Collapsed::Request))
                        } else {
                            (p.x > area.right() - EDGE)
                                .then_some(Collapsed::Response)
                                .or((p.x < area.left() + EDGE).then_some(Collapsed::Request))
                        };
                        if let Some(pane) = pane {
                            ui.data_mut(|d| d.insert_temp(collapsed_id, pane));
                        }
                    }
                }
                CentralPanel::default()
                    .frame(Frame::new().inner_margin(Margin {
                        right: 22,
                        ..Default::default()
                    }))
                    .show_inside(ui, |ui| {
                        let mut oauth = crate::oauth2::Controls {
                            with_params: true,
                            panel: &mut tab.oauth,
                            runtime: &self.runtime,
                            engine: &self.c.engine,
                            root: self.c.root.as_deref(),
                            path: tab.file.as_ref().map(|(path, _)| path.as_path()),
                            selection: &self.c.selection,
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
                        open_auth = tab.pane.open_auth.take();
                        open_headers = tab.pane.open_headers.take();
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
                if self.c.tabs[self.c.active].running.is_some() {
                    self.send(ui.ctx(), false, false);
                }
            }
            Some(ReplyAction::Viewer(action)) => self.reply_action(ui.ctx(), action),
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
        // "Open headers in …": the source's Headers settings.
        match open_headers {
            Some(Some(dir)) => {
                self.open_folder_settings(dir, Some(crate::folderconfig::FolderTab::Headers))
            }
            Some(None) => {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Headers;
            }
            None => {}
        }
        // "Auth inherited from …": the source's Auth settings.
        match open_auth {
            Some(Some(dir)) => {
                self.open_folder_settings(dir, Some(crate::folderconfig::FolderTab::Auth))
            }
            Some(None) => {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Auth;
            }
            None => {}
        }
    }
    /// The collection facts the active request editor shows: tag
    /// suggestions, folder tags, the file format and inherited auth.
    fn editor_context(&mut self, ctx: &egui::Context) -> editor::Context {
        let tab = &self.c.tabs[self.c.active];
        let path = tab.path().map(Path::to_path_buf);
        let tree = &self.c.sidebar.tree;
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
            inherited: None,
            variables: Default::default(),
            inherited_headers: std::sync::Arc::new([]),
            http_version: crate::default_headers::Version::Http1,
        };
        let inherits = tab.request.auth_type == "inherit";
        let request_vars: Vec<bruno_files::Field> = tab.request.vars.clone();
        // The editors colour variables on every section, so the files
        // around the request are read for each.
        if let Some(known) = self.surroundings_of(ctx, path) {
            context.inherited_auth = inherits && known.auth;
            context.inherited = known.inherited.map(|source| {
                let name = match &source.folder {
                    Some(dir) => self.folder_title(dir),
                    None => "Collection".to_owned(),
                };
                (name, source)
            });
            context.variables = known.variables;
            context.http_version = known.http_version;
            context.inherited_headers = known
                .headers
                .iter()
                .map(|source| editor::HeaderSource {
                    name: match &source.folder {
                        Some(dir) => self.folder_title(dir),
                        None => source.name.clone(),
                    },
                    ..source.clone()
                })
                .collect();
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
            self.c.root.clone().unwrap_or_default(),
            path.clone().unwrap_or_default(),
            self.c.selection.environment.clone(),
        );
        let known = self.surroundings.get(&key).cloned();
        // Folder, collection and environment files are read on a worker
        // thread; the last answer stands until a fresh one arrives.
        let stale = known
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_secs(3));
        if stale && !self.surroundings_pending.contains(&key) {
            if let Some(root) = self.c.root.clone() {
                self.surroundings_pending.insert(key.clone());
                let selection = self.c.selection.clone();
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                self.runtime.spawn_blocking(move || {
                    let (dirs, scopes): (Vec<_>, Vec<_>) = match &path {
                        Some(path) => bruno_files::read_inheritance_layers(&root, path)
                            .unwrap_or_default()
                            .into_iter()
                            .unzip(),
                        None => bruno_files::read_collection(&root)
                            .into_iter()
                            .map(|scope| (root.clone(), scope))
                            .unzip(),
                    };
                    let (variables, known) = selection.editor_surroundings(&root, &scopes);
                    let inherited = path.as_ref().map(|_| {
                        std::sync::Arc::new(crate::folderconfig::inherited_from(
                            &root, &dirs, &scopes,
                        ))
                    });
                    let collection_name = workspace_ui::collection_name(&root);
                    let headers = dirs
                        .iter()
                        .zip(&scopes)
                        .map(|(dir, scope)| {
                            let collection = *dir == root;
                            editor::HeaderSource {
                                folder: (!collection).then(|| dir.clone()),
                                name: if collection {
                                    collection_name.clone()
                                } else {
                                    String::new()
                                },
                                headers: scope.headers.clone(),
                            }
                        })
                        .collect();
                    let http_version = crate::collconfig::read(&root)
                        .ok()
                        .map_or_else(crate::network::inherited_http_version, |config| {
                            config.version_for(false)
                        });
                    let value = Surroundings {
                        auth: editor::inherited_auth(&scopes),
                        inherited,
                        variables: variables.into(),
                        known: known.into(),
                        headers,
                        http_version: match http_version {
                            bruno_http::HttpVersion::Auto => crate::default_headers::Version::Auto,
                            bruno_http::HttpVersion::Http1 => {
                                crate::default_headers::Version::Http1
                            }
                            bruno_http::HttpVersion::Http2 => {
                                crate::default_headers::Version::Http2
                            }
                        },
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
        let runtime = self.c.engine.runtime_vars();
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
    fn reply_action(&mut self, ctx: &egui::Context, action: crate::response::Action) {
        use crate::response::Action;
        match action {
            Action::Clear => {
                let tab = &mut self.c.tabs[self.c.active];
                tab.reply = None;
                tab.stream = Stream::default();
                tab.viewer.clear();
            }
            Action::ToggleLayout => self.stacked = !self.stacked,
            Action::Toast(kind, text) => self.toasts.push(kind, text),
            Action::OpenPreferences => self.open_preferences(crate::prefs::Tab::General),
            Action::SaveExample => self.save_response_dialog(ctx),
            // Bruno's useJumpToErrorSource: the request's script tab.
            Action::JumpToScript(kind) => {
                let tab = &mut self.c.tabs[self.c.active];
                tab.section = match kind {
                    "pre-request" => Section::Pre,
                    "post-response" => Section::Post,
                    _ => Section::Tests,
                };
            }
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
            if self.c.page == Page::Requests {
                let ids = self.c.tabs.iter().map(|tab| tab.id).collect();
                self.close_tabs(ctx, ids);
            }
        } else if !crate::codeedit::plain_text_focused(ctx) && fired("globalSearch") {
            // Mousetrap: not while typing in a plain text field.
            self.open_global_search();
        } else if !ctx.wants_keyboard_input() && fired("sidebarSearch") {
            // Bruno lets an editor's own Find take the keys; here every
            // text field keeps them.
            self.hide_sidebar = false;
            if self.c.page == Page::Git {
                self.c.page = Page::Overview;
            }
            self.shell.toggle_search();
        } else if fired("openCollection") {
            self.open_collection_modal(Some(workspace_ui::OpenPage::ChooseFolder));
        } else if fired("openTerminal") {
            self.terminal_shortcut(ctx);
        } else if fired("importCollection") {
            self.open_collection_import();
        } else if fired("editEnvironment") {
            if self.c.root.is_some() {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Environments;
            }
        } else if fired("newRequest") {
            // On a focused sidebar folder, Bruno creates the request there;
            // a focused request row keeps the keys (SH-221, RQ-034).
            match self.shell.focused(ctx) {
                Some((_, false)) => {}
                Some((path, true)) => {
                    // The focused row may be in another open collection.
                    if let Some(i) = self.owner_of_path(&path) {
                        self.activate(i);
                    }
                    if self.c.root.is_some() {
                        self.new_request_dialog(path)
                    } else {
                        self.new_tab()
                    }
                }
                // Bruno's RequestTab: the New Request dialog where the
                // active tab is (resolveNewRequestTarget).
                _ => match self.new_request_target() {
                    Some(dir) => self.new_request_dialog(dir),
                    None => self.new_tab(),
                },
            }
        } else if fired("saveAllTabs") {
            self.save_all_tabs();
        } else if fired("saveAllWorkspace") {
            self.save_all_collections(ctx);
        } else if let Some(position) = (1..=8).find(|&n| fired(SWITCH_TO_TAB[n - 1])) {
            self.switch_to_tab(position - 1);
        } else if fired("switchToLastTab") {
            self.switch_to_tab(self.c.tabs.len().saturating_sub(1));
        } else if fired("switchToPreviousTab") {
            self.cycle_tab(-1);
        } else if fired("switchToNextTab") {
            self.cycle_tab(1);
        } else if self.c.page == Page::Preferences {
            if fired("closeTab") {
                self.close_preferences();
            }
        } else if self.c.page == Page::Folder {
            if fired("closeTab") {
                self.close_folder_settings();
            }
        } else if self.c.page == Page::Runner {
            if fired("closeTab") {
                self.close_runner_tab();
            }
        } else if self.c.page == Page::Example {
            // The page takes Ctrl/Cmd+S itself while editing.
            if fired("closeTab") {
                self.close_example(self.c.active_example, true);
            } else if fired("changeLayout") {
                self.stacked = !self.stacked;
            }
        } else if self.c.page == Page::Requests {
            // Bruno saves a request with changes, and a transient one
            // (never saved) even without any.
            let tab = &self.c.tabs[self.c.active];
            let savable =
                tab.dirty || (tab.file.is_none() && tab.raw.is_none() && !tab.placeholder);
            if fired("save") {
                if savable {
                    if let Err(e) = self.save(ctx) {
                        self.error = Some(format!("{e:#}"));
                    }
                }
            } else if fired("sendRequest") {
                self.send(ctx, self.c.tabs[self.c.active].stream.started(), false);
            } else if fired("closeTab") {
                self.close_tab(ctx, self.c.tabs[self.c.active].id);
            } else if fired("changeLayout") {
                self.stacked = !self.stacked;
            } else if fired("moveTabLeft") {
                self.move_tab(-1);
            } else if fired("moveTabRight") {
                self.move_tab(1);
            }
        }
    }

    /// Bruno's resolveNewRequestTarget: the folder of the active request
    /// (the collection root for one without a file), the folder of the
    /// Folder Settings tab, otherwise the collection root; none without
    /// a collection.
    fn new_request_target(&self) -> Option<PathBuf> {
        let root = self.c.root.clone()?;
        let inside = |path: Option<&Path>| {
            path.and_then(Path::parent)
                .filter(|dir| dir.starts_with(&root))
                .map(Path::to_owned)
        };
        let dir = match self.c.page {
            Page::Requests => inside(self.c.tabs[self.c.active].path()),
            Page::WebSocket => inside(self.c.ws.doc.path.as_deref()),
            Page::Grpc => inside(self.c.grpc.doc.path.as_deref()),
            Page::Example => inside(
                self.c
                    .examples
                    .get(self.c.active_example)
                    .map(|page| page.path.as_path()),
            ),
            Page::Folder => self.c.folder.as_ref().map(|page| page.dir.clone()),
            _ => None,
        };
        Some(dir.unwrap_or(root))
    }

    /// Bruno's Switch to Tab at Position: the n-th request tab.
    fn switch_to_tab(&mut self, index: usize) {
        if index < self.c.tabs.len() {
            self.c.active = index;
            self.c.page = Page::Requests;
        }
    }

    /// Bruno's Previous / Next Tab, wrapping around.
    fn cycle_tab(&mut self, step: isize) {
        let count = self.c.tabs.len() as isize;
        if count > 1 {
            self.c.active = (self.c.active as isize + step).rem_euclid(count) as usize;
            self.c.page = Page::Requests;
        }
    }

    /// Bruno's Move Tab Left / Right.
    /// Put the tab `id` at `to`, the active tab staying active (Bruno's
    /// `reorderTabs` while a tab is dragged over another).
    fn move_tab_to(&mut self, id: u64, to: usize) {
        let Some(from) = self.c.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        if from == to || to >= self.c.tabs.len() {
            return;
        }
        let active = self.c.tabs[self.c.active].id;
        let tab = self.c.tabs.remove(from);
        self.c.tabs.insert(to, tab);
        if let Some(i) = self.c.tabs.iter().position(|t| t.id == active) {
            self.c.active = i;
        }
    }

    fn move_tab(&mut self, step: isize) {
        let target = self.c.active as isize + step;
        if target >= 0 && (target as usize) < self.c.tabs.len() {
            self.c.tabs.swap(self.c.active, target as usize);
            self.c.active = target as usize;
        }
    }

    /// Bruno's Save All Tabs: every request tab with changes and a file.
    fn save_all_tabs(&mut self) {
        let ids: Vec<u64> = self
            .c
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

/// Forget a request/response divider's dragged position, so the panel
/// takes its default size again (Bruno's resetPaneBoundaries).
fn reset_split(ctx: &egui::Context, panel: &str) {
    ctx.data_mut(|d| d.remove::<egui::containers::panel::PanelState>(egui::Id::new(panel)));
}

/// Hand a gRPC/WebSocket pane the collection's engine (its OAuth 2.0
/// tokens) when it has none or another one, not every frame.
fn share_engine(slot: &mut Option<Engine>, has_root: bool, engine: &Engine) {
    if !has_root {
        *slot = None;
    } else if !slot.as_ref().is_some_and(|e| e.same(engine)) {
        *slot = Some(engine.clone());
    }
}

#[test]
fn panes_keep_the_engine_until_it_changes() {
    let a = Engine::new().unwrap();
    let b = Engine::new().unwrap();
    let mut slot = None;
    share_engine(&mut slot, true, &a);
    assert!(slot.as_ref().is_some_and(|e| e.same(&a)));
    share_engine(&mut slot, true, &a);
    assert!(slot.as_ref().is_some_and(|e| e.same(&a) && !e.same(&b)));
    share_engine(&mut slot, true, &b);
    assert!(slot.as_ref().is_some_and(|e| e.same(&b)));
    share_engine(&mut slot, false, &b);
    assert!(slot.is_none());
}

fn is_yaml_collection(path: &Path) -> bool {
    path.join("opencollection.yml").is_file() || path.join("opencollection.yaml").is_file()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Bruno's ErrorBoundary (B23): a frame that panics shows the error
        // page until "Return to App".
        if self.overlay.crash.is_some() {
            // Events still arrive (writes finishing) and a close still
            // waits for them and asks about unsaved changes, as in the
            // app's own frame.
            let kept = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.receive(ctx);
                self.poll_delete_collection(ctx);
                self.close_requests(ctx);
            }));
            if let Err(payload) = kept {
                if ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                }
                self.overlay.crash = Some(app_menu::Crash::new(payload.as_ref()));
            }
            self.error_page(ctx);
            let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if matches!(self.confirm, Some(Confirm::Quit)) {
                    self.discard_dialog(ctx);
                }
            }));
            if let Err(payload) = asked {
                self.confirm = None;
                self.overlay.crash = Some(app_menu::Crash::new(payload.as_ref()));
            }
            return;
        }
        let frame = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.frame(ctx)));
        if let Err(payload) = frame {
            self.overlay.crash = Some(app_menu::Crash::new(payload.as_ref()));
            ctx.request_repaint();
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.exit();
    }
}

impl App {
    fn frame(&mut self, ctx: &egui::Context) {
        self.frame_body(ctx);
        self.scan_overlay(ctx);
    }

    /// No file work is on its way: neither one that holds the app back
    /// nor a request save.
    #[cfg(test)]
    pub(super) fn files_idle(&self) -> bool {
        !self.file_pending && self.saves == 0
    }

    /// Whether the active collection is loading for the first time.
    pub(super) fn first_load(&self) -> bool {
        self.c.scan.is_some() && self.c.scan_first
    }

    /// Whether the active collection's first load holds the app back.
    fn scan_holds(&self) -> bool {
        self.first_load() && !self.file_pending && self.confirm.is_none()
    }

    /// While the first load holds the app back, the keys typed go nowhere:
    /// no global shortcut and no page's own (a gRPC Save or Send, a .env
    /// save, an example save, Prettify) fires on the tree being replaced.
    fn hold_keys(&self, ctx: &egui::Context) {
        if self.scan_holds() {
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key { .. }
                            | egui::Event::Text(_)
                            | egui::Event::Paste(_)
                            | egui::Event::Copy
                            | egui::Event::Cut
                            | egui::Event::Ime(_)
                    )
                });
            });
        }
    }

    /// While a scan holds the app back, a layer over it takes every
    /// click, drag and scroll (the full-screen spinner did before).
    fn scan_overlay(&mut self, ctx: &egui::Context) {
        if !self.scan_holds() {
            return;
        }
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("scan-hold"))
            .fixed_pos(screen.min)
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                ui.allocate_response(screen.size(), Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::Progress);
            });
    }

    fn frame_body(&mut self, ctx: &egui::Context) {
        #[cfg(test)]
        if std::mem::take(&mut self.overlay.panic_next_frame) {
            panic!("a test panic");
        }
        #[cfg(test)]
        if std::mem::take(&mut self.overlay.panic_in_parked) {
            if let Some(&i) = self.parked_indices().first() {
                self.with_parked(i, |_| panic!("a test panic in a parked collection"));
            }
        }
        self.apply_preferences(ctx);
        self.receive(ctx);
        self.follow_run();
        self.picked(ctx);
        self.mock_frame(ctx);
        self.spec_frame(ctx);
        self.openapi_frame(ctx);
        self.check_files(ctx);
        // Idle parked collections stay parked: only one whose file check
        // is due is swapped in.
        for i in self.parked_indices() {
            let due = self.collections[i]
                .parked
                .as_ref()
                .is_some_and(|slot| slot.file_check_due(ctx));
            if due {
                self.with_parked(i, |app| app.check_files(ctx));
            }
        }
        self.sync_global(ctx);
        self.poll_delete_collection(ctx);
        self.toasts.show(ctx);
        let switching = self.c.git.as_ref().is_some_and(GitPanel::switching);
        self.close_requests(ctx);
        self.hold_keys(ctx);
        self.global_shortcuts(ctx);
        self.window_shortcuts(ctx);
        self.hand_card_context(ctx);
        self.hand_secret_targets(ctx);
        self.open_requested_preferences(ctx);
        self.auto_save(ctx);
        for i in self.parked_indices() {
            let due = self.collections[i]
                .parked
                .as_ref()
                .is_some_and(|slot| slot.auto_save_pending());
            if due {
                self.with_parked(i, |app| app.auto_save(ctx));
            }
        }
        if self.file_pending && self.confirm.is_none() {
            CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
            });
            return;
        }
        // A first load holds the app back as before, but shows it, with
        // Bruno's spinner on the loading collection's row (SH-068): nothing
        // takes the keyboard, and `scan_overlay` takes the pointer. A
        // rescan holds nothing back.
        if self.scan_holds() {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        TopBottomPanel::bottom("status")
            .frame(Frame::new().fill(rail()))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!switching, |ui| self.footer(ui));
            });
        self.rosetta_banner(ctx);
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
        self.sidebar_panel(ctx);
        if self.file_pending {
            return;
        }
        let previous = self.c.selection.clone();
        let switches = self.switches;
        // An API Spec page takes the main area (B22).
        if self.api_specs.page_shown() {
            CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(bg())
                        .inner_margin(Margin::symmetric(16, 12)),
                )
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!switching, |ui| self.spec_page(ui));
                });
        } else if self.mock_page_shown() {
            CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(bg())
                        .inner_margin(Margin::symmetric(20, 14)),
                )
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!switching, |ui| self.mock_page(ui));
                });
        } else if self.workspace_ui.manage || self.workspace_ui.home.is_some() {
            // Manage Workspace and the workspace's own tabs take the main area.
            CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(bg())
                        .inner_margin(Margin::symmetric(20, 14)),
                )
                .show(ctx, |ui| {
                    ui.add_enabled_ui(!switching, |ui| match self.workspace_ui.home {
                        _ if self.workspace_ui.manage => self.manage_page(ui),
                        Some(home) => self.workspace_home(ui, home),
                        None => {}
                    });
                });
        } else {
            CentralPanel::default()
                .frame(Frame::new().fill(bg()))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.add_enabled_ui(!switching, |ui| {
                        self.collection_bar(ui);
                        self.strip(ui);
                    });
                    ui.add_enabled_ui(!switching, |ui| self.variables_sidebar(ui));
                    // A collection opened from the menu brings its own choices.
                    if self.switches == switches {
                        self.apply_selection(previous);
                    }
                    ui.spacing_mut().item_spacing.y = 6.;
                    Frame::new()
                        .inner_margin(Margin::symmetric(16, 12))
                        .show(ui, |ui| self.content(ui));
                });
        }
        if let Some(manager) = &mut self.c.manager {
            let previous = self.c.selection.clone();
            if manager.show(ctx, &mut self.c.selection) {
                self.c.manager = None;
                self.c.monitor.last = None;
            }
            self.apply_selection(previous);
        }
        if self.confirm.is_none() {
            if let Some(runner) = self.c.runner.as_mut().filter(|r| r.dialog_open()) {
                let loading = self.c.scan.is_some();
                let outcome = runner.show_dialog(
                    ctx,
                    &self.runtime,
                    &self.c.engine,
                    &self.c.selection,
                    loading,
                );
                if outcome == crate::runner::ModalOutcome::ShowRunner {
                    self.c.runner_tab = true;
                    self.c.page = Page::Runner;
                }
            }
        }
        self.git_clone_dialog(ctx);
        self.prompt_dialog(ctx);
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
        self.migrate_dialog(ctx);
        if self.confirm.is_none() {
            self.welcome_modal(ctx);
            self.create_collection_dialog(ctx);
            self.package_dialog(ctx);
            self.workspace_dialogs(ctx);
            self.open_modal(ctx);
            self.removal_dialog(ctx);
            self.dialogs(ctx);
            self.example_dialogs(ctx);
            self.mock_dialogs(ctx);
            self.spec_dialogs(ctx);
            self.env_dialogs(ctx);
            self.env_io(ctx);
            self.tool_dialogs(ctx);
            self.stale_dialog(ctx);
            self.sidebar_dialogs(ctx);
            self.global_search_dialog(ctx);
            self.about_dialog(ctx);
        }
        if matches!(self.confirm, Some(Confirm::CloseTabs(_))) {
            self.unsaved_dialog(ctx);
        } else {
            self.discard_dialog(ctx);
        }
        self.untitled_modal(ctx);
        self.transient_summary_dialog(ctx);
        self.card_actions(ctx);
        self.secret_actions(ctx);
        if self.c.scan.is_none() && !self.file_pending && self.saves == 0 {
            self.remember_tabs();
        }
        self.remember_sidebar();
        // Bruno keeps a preview tab once it is edited.
        for tab in &mut self.c.tabs {
            if tab.dirty {
                tab.preview = false;
            }
        }
        self.follow_view();
    }
    /// Work that holds the window open when it is asked to close: a save
    /// dialog of an untitled request still up (its answer is written when
    /// it comes), files on their way, a branch switch, a sidebar drop or
    /// clone still writing, a running migration (closes once it ends,
    /// B22).
    fn close_busy(&self) -> bool {
        self.file_pending
            || self.saves > 0
            || self.c.git.as_ref().is_some_and(GitPanel::switching)
            || self.untitled.is_some()
            || self.side_state.jobs > 0
            || self.workspace_ui.deleting.is_some()
            || self.migration_running()
    }

    /// A request to close the window: held while work is on its way,
    /// asked about while anything is unsaved. Run by every frame, the
    /// error page's too.
    fn close_requests(&mut self, ctx: &egui::Context) {
        let busy = self.close_busy();
        let requested = ctx.input(|i| i.viewport().close_requested());
        if busy && requested {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            // The Save Request modal waits for its answer: say so, and put
            // the focus back in it.
            if let Some(form) = self.untitled.as_mut().and_then(|flow| flow.form.as_mut()) {
                form.refocus();
                self.toasts
                    .warning("Save or cancel the request in the Save Request dialog first");
            }
            self.close_after_migration();
            // A quit already answered (Discard, Force Quit) waits for the
            // work and then closes; it does not stay set for a later
            // close, which must ask again.
            if std::mem::take(&mut self.quitting) {
                self.quit_when_idle = true;
            }
        }
        if !busy && std::mem::take(&mut self.quit_when_idle) {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if requested && !self.quitting && !busy && self.any_drafts() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Confirm::Quit);
            self.quit_list = None;
        }
    }

    /// The "Discard unsaved changes?" question of [`Confirm::Quit`] and
    /// [`Confirm::Switch`].
    fn discard_dialog(&mut self, ctx: &egui::Context) {
        if self.confirm.is_none() || matches!(self.confirm, Some(Confirm::CloseTabs(_))) {
            return;
        }
        // The error page keeps the plain question: the list's Inspect and
        // Save All reach into the app that just failed.
        if matches!(self.confirm, Some(Confirm::Quit)) && self.overlay.crash.is_none() {
            return self.quit_dialog(ctx);
        }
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

    fn exit(&mut self) {
        // Bruno's quit flow stops every mock server.
        self.mocks.servers.stop_all();
        // Files written for "Open in browser" / "Open in default app".
        let clear = |app: &mut App| {
            app.each_collection(|app| {
                for tab in &mut app.c.tabs {
                    tab.viewer.clear();
                }
            })
        };
        clear(self);
        for i in 0..self.parked_workspaces.len() {
            self.with_workspace(i, clear);
        }
        crate::response::remove_temp_files();
        crate::workspace::Preferences::flush();
    }
}
