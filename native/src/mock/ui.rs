//! B17: the app's side of mock servers: the sidebar's "Mock Servers"
//! section, its dialogs (Create / Settings, Clone, Rename, Delete, the
//! mock response dialogs and Sync with Collection Examples), and what
//! their buttons do. The dashboard and the mock response page are in
//! `pages`.
use super::file::{HttpRoute, Route};
use super::routes;
use super::server::{self, Servers, Status, TryResult};
use super::store::{self, Instance, InstanceInput, SourceType, Store, DEFAULT_PORT};
use crate::theme::*;
use crate::toast::Kind;
use eframe::egui::*;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

/// An open collection of the workspace a mock server can be linked to.
#[derive(Clone, Debug, PartialEq)]
pub struct CollectionRef {
    pub name: String,
    pub root: PathBuf,
}

/// What the mock UI needs from the app.
pub struct Host<'a> {
    pub workspace: &'a Path,
    pub runtime: &'a tokio::runtime::Runtime,
    pub collections: &'a [CollectionRef],
    /// The workspace's API specs (B24).
    pub specs: &'a [crate::apispec::Spec],
}

/// What the app does for the mock UI.
#[derive(Clone, Debug, PartialEq)]
pub enum Outbound {
    /// "Open as New Request": a new unsaved request tab.
    OpenRequest(Box<bruno_files::Request>),
}

/// The Create / Settings form (CreateMockServerModal).
#[derive(Clone, Debug, Default)]
pub struct ServerForm {
    pub editing: Option<Instance>,
    pub name: String,
    pub source: SourceType,
    pub collection: Option<PathBuf>,
    /// The linked API spec's file (B24).
    pub spec: Option<PathBuf>,
    pub port: String,
    pub delay: String,
    pub sync: bool,
    pub advanced: bool,
    pub name_error: Option<String>,
    pub collection_error: Option<String>,
    pub spec_error: Option<String>,
    pub port_error: Option<String>,
    pub focus: bool,
}

/// A collection example to copy (`collectCollectionExamples`).
#[derive(Clone, Debug)]
pub struct ExampleEntry {
    pub path: PathBuf,
    pub request_name: String,
    pub request: bruno_files::Request,
    pub example: bruno_files::Example,
}

/// The Create Mock Response form.
#[derive(Clone, Debug, Default)]
pub struct ResponseForm {
    pub server: String,
    pub name: String,
    pub description: String,
    pub status: i64,
    pub body_type: String,
    pub use_example: bool,
    pub examples: Vec<ExampleEntry>,
    pub selected: Option<usize>,
    pub submit_error: Option<String>,
    pub example_error: Option<String>,
    pub focus: bool,
    /// The collection whose examples are still being read.
    pub examples_from: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum Dialog {
    Server(Box<ServerForm>),
    Clone {
        source: Instance,
        name: String,
        port: String,
        name_error: Option<String>,
        port_error: Option<String>,
        focus: bool,
    },
    Rename {
        uid: String,
        name: String,
        error: Option<String>,
        focus: bool,
    },
    Delete(Instance),
    CreateResponse(Box<ResponseForm>),
    RenameResponse {
        server: String,
        response: String,
        name: String,
        submit_error: Option<String>,
        focus: bool,
    },
    DeleteResponse {
        server: String,
        response: String,
        name: String,
    },
    SyncExamples {
        server: String,
    },
    /// Sync with API Spec (B24).
    SyncSpec {
        server: String,
        syncing: bool,
    },
    /// The mock response page closes with unsaved edits.
    CloseResponse,
}

/// Where a Try's result arrives.
type TrySlot = Arc<Mutex<Option<Result<TryResult, String>>>>;

/// The mock UI's state: the active workspace's mock servers, the running
/// servers of the app, the open page and dialog.
#[derive(Default)]
pub struct Mocks {
    pub store: Store,
    pub servers: Servers,
    loaded_for: Option<PathBuf>,
    stamp: Vec<(PathBuf, Option<SystemTime>, u64)>,
    checked: Option<Instant>,
    pub instances: Vec<Instance>,
    pub responses: HashMap<String, Vec<Route>>,
    /// The error of the last failed start, by server.
    pub errors: HashMap<String, String>,
    /// Servers whose responses the sidebar shows.
    pub expanded: HashSet<String>,
    /// The section is folded.
    pub collapsed: bool,
    pub dialog: Option<Dialog>,
    pub page: Option<super::pages::Page>,
    /// The page takes the main area (it stays kept while hidden).
    pub shown: bool,
    pub toasts: Vec<(Kind, String)>,
    pub outbox: Vec<Outbound>,
    /// The last text copied (Copy mock URL and the like).
    pub copied: Option<String>,
    tries: Vec<(String, TrySlot)>,
    pub try_results: HashMap<String, TryResult>,
    pub notify: Option<server::Notify>,
    /// The page of each workspace switched away from.
    parked: HashMap<PathBuf, super::pages::Page>,
    /// Collection examples read off the UI thread, by collection root.
    scans: HashMap<PathBuf, ExampleSlot>,
    /// API spec files read off the UI thread, by path (B24).
    spec_reads: HashMap<PathBuf, SpecSlot>,
    /// The Browse dialog's answer for the API Spec field.
    spec_browse: Option<Arc<Mutex<Option<Option<PathBuf>>>>>,
    /// The once-a-second check of the workspace's mock files, running off
    /// the UI thread.
    watch: Option<Watch>,
    /// Counts reads of the mock files on the UI thread, so that a
    /// background read that started before one is dropped.
    generation: u64,
}

type Stamp = Vec<(PathBuf, Option<SystemTime>, u64)>;

/// A background check of a workspace's mock files: when their stamp
/// changed, they are read again with a copy of the store.
struct Watch {
    workspace: PathBuf,
    generation: u64,
    rx: std::sync::mpsc::Receiver<Option<Listed>>,
}

/// The mock files as read off the UI thread.
struct Listed {
    store: Store,
    servers: Vec<(Instance, Vec<Route>)>,
    skipped: super::store::Skipped,
    stamp: Stamp,
}

/// Where a collection's examples arrive.
type ExampleSlot = Arc<Mutex<Option<Vec<ExampleEntry>>>>;

/// A spec read and checked off the UI thread, with the mock responses
/// generated from it there too (B24): a spec that cannot generate is still
/// a valid source (Bruno creates the server and shows the error).
#[derive(Debug)]
pub struct SpecRead {
    pub routes: Result<Vec<HttpRoute>, String>,
}

/// Where a spec file read off the UI thread arrives (B24).
type SpecSlot = Arc<Mutex<Option<Result<Arc<SpecRead>, String>>>>;

/// SpecSourceField's BROWSE_HINT.
pub const BROWSE_HINT: &str = "OpenAPI or Swagger file (.yaml, .yml, .json).";

/// The options of the API Spec select (buildSpecSelectOptions): the
/// workspace's specs and a chosen file that is not one of them, by name.
pub fn spec_options(
    specs: &[crate::apispec::Spec],
    chosen: Option<&Path>,
) -> Vec<(String, PathBuf)> {
    let mut options: Vec<(String, PathBuf)> = specs
        .iter()
        .map(|s| (s.name.clone(), s.path.clone()))
        .collect();
    if let Some(chosen) = chosen {
        if !options
            .iter()
            .any(|(_, p)| bruno_files::paths::same(p, chosen))
        {
            let name = chosen
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            options.push((name, chosen.to_owned()));
        }
    }
    options.sort_by(|a, b| routes::locale_cmp(&a.0, &b.0));
    options
}

/// `getMockServerNameError`.
pub fn server_name_error(name: &str) -> Option<String> {
    let value = name.trim();
    if value.is_empty() {
        return Some("Name is required".into());
    }
    if crate::fsops::js_len(value) > 255 {
        return Some("Must be 255 characters or less".into());
    }
    None
}

/// `getMockResponseNameError`.
pub fn response_name_error(name: &str) -> Option<String> {
    crate::fsops::name_error(name.trim())
}

/// `getMockResponseDescriptionError`.
pub fn description_error(text: &str) -> Option<String> {
    (crate::fsops::js_len(text.trim()) > 1000)
        .then(|| "Description must be 1000 characters or less".into())
}

/// `toMockServerDelayInputValue`: digits only.
pub fn delay_input(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

fn same_path(stored: &str, root: &Path) -> bool {
    bruno_files::paths::same(&crate::workspaces::canonical(Path::new(stored)), root)
        || bruno_files::paths::same(Path::new(stored), root)
}

impl Mocks {
    fn toast(&mut self, kind: Kind, text: impl Into<String>) {
        self.toasts.push((kind, text.into()));
    }

    pub fn instance(&self, uid: &str) -> Option<&Instance> {
        self.instances.iter().find(|i| i.uid == uid)
    }

    pub fn routes_of(&self, uid: &str) -> &[Route] {
        self.responses.get(uid).map_or(&[], Vec::as_slice)
    }

    /// The other servers' ports (`getConfiguredMockServerPorts`).
    pub fn configured_ports(&self, exclude: Option<&str>) -> Vec<u32> {
        self.instances
            .iter()
            .filter(|i| Some(i.uid.as_str()) != exclude)
            .map(|i| i.port)
            .filter(|p| (1..=65535).contains(p))
            .collect()
    }

    pub fn status(&mut self, uid: &str) -> Status {
        self.servers.status(uid)
    }

    /// Read the workspace's mock servers again.
    pub fn load(&mut self, workspace: &Path) {
        let (servers, skipped) = self.store.list(workspace);
        let stamp = stamp(workspace);
        self.generation += 1;
        self.watch = None;
        self.apply(workspace, servers, skipped, stamp);
    }

    /// Take the workspace's mock servers as read.
    fn apply(
        &mut self,
        workspace: &Path,
        mut servers: Vec<(Instance, Vec<Route>)>,
        skipped: super::store::Skipped,
        stamp: Stamp,
    ) {
        let reload = self.loaded_for.as_deref() == Some(workspace);
        for (path, error) in skipped {
            eprintln!(
                "[MockServerStore] Skipping unreadable mock server file ({}): {error}",
                path.display()
            );
            // A known file that stops parsing raises no event in Bruno (the
            // watcher logs the error): the server keeps its last routes.
            if reload {
                if let Some(old) = self.instances.iter().find(|i| i.pathname == path) {
                    servers.push((old.clone(), self.routes_of(&old.uid).to_vec()));
                }
            }
        }
        servers.sort_by(|a, b| a.0.pathname.cmp(&b.0.pathname));
        let gone: Vec<String> = self
            .instances
            .iter()
            .filter(|i| !servers.iter().any(|(s, _)| s.uid == i.uid))
            .map(|i| i.uid.clone())
            .collect();
        self.instances = servers.iter().map(|(i, _)| i.clone()).collect();
        self.responses = servers
            .into_iter()
            .map(|(i, routes)| (i.uid, routes))
            .collect();
        // A server whose file went away stops (mockServerFileDeletedEvent).
        if reload {
            for uid in gone {
                self.servers.stop(&uid);
                if self.page.as_ref().is_some_and(|p| p.server() == uid) {
                    self.page = None;
                }
            }
        }
        // A running server follows its file (mockServerFileEvent).
        for instance in &self.instances {
            if self.servers.get(&instance.uid).is_some() {
                let map = routes::route_map(self.routes_of(&instance.uid));
                self.servers.set_routes(&instance.uid, map);
            }
        }
        if let Some(page) = &mut self.page {
            page.follow(&self.responses);
        }
        self.loaded_for = Some(workspace.to_owned());
        self.stamp = stamp;
        self.checked = Some(Instant::now());
    }

    /// Start the background check of the workspace's mock files: their
    /// stamp, and when it changed, the files themselves.
    fn watch(&mut self, workspace: &Path) {
        let (tx, rx) = std::sync::mpsc::channel();
        let known = self.stamp.clone();
        let mut store = self.store.clone();
        let dir = workspace.to_owned();
        let notify = self.notify.clone();
        let spawned = std::thread::Builder::new()
            .name("mock-files".into())
            .spawn(move || {
                let now = stamp(&dir);
                let listed = (now != known).then(|| {
                    let (servers, skipped) = store.list(&dir);
                    Listed {
                        store,
                        servers,
                        skipped,
                        stamp: now,
                    }
                });
                let changed = listed.is_some();
                let _ = tx.send(listed);
                if changed {
                    if let Some(notify) = notify {
                        notify();
                    }
                }
            });
        if spawned.is_ok() {
            self.watch = Some(Watch {
                workspace: workspace.to_owned(),
                generation: self.generation,
                rx,
            });
        }
    }

    /// The background check's outcome, once it is in: changed files are
    /// taken as read, unless the workspace changed or the files were read
    /// on the UI thread meanwhile.
    fn watched(&mut self, workspace: &Path) {
        let Some(watch) = &self.watch else {
            return;
        };
        let listed = match watch.rx.try_recv() {
            Ok(listed) => listed,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        let current = watch.workspace == workspace && watch.generation == self.generation;
        self.watch = None;
        self.checked = Some(Instant::now());
        if let (Some(listed), true) = (listed, current) {
            self.store = listed.store;
            self.apply(workspace, listed.servers, listed.skipped, listed.stamp);
        }
    }

    /// Each frame: the active workspace's files, changes on disk (about
    /// once a second) and Try results.
    pub fn tick(&mut self, workspace: &Path) {
        if self.loaded_for.as_deref() != Some(workspace) {
            // Another workspace: its own servers and page. The page of the
            // one before (with its unsaved edits) is parked until it comes
            // back, as its collections are; dialogs close.
            if let Some(old) = self.loaded_for.clone() {
                if let Some(page) = self.page.take() {
                    self.parked.insert(old, page);
                }
                self.shown = false;
                self.dialog = None;
            }
            self.load(workspace);
            if let Some(mut page) = self.parked.remove(workspace) {
                page.follow(&self.responses);
                let server = page.server().to_owned();
                if self.instance(&server).is_some() {
                    self.page = Some(page);
                }
            }
        } else {
            self.watched(workspace);
            if self.watch.is_none()
                && self
                    .checked
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            {
                self.checked = Some(Instant::now());
                self.watch(workspace);
            }
        }
        let mut done = Vec::new();
        self.tries.retain(|(uid, slot)| {
            let taken = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            match taken {
                Some(result) => {
                    done.push((uid.clone(), result));
                    false
                }
                None => true,
            }
        });
        for (uid, result) in done {
            if let Some(super::pages::Page::Response(page)) = &mut self.page {
                if page.uid == uid {
                    page.trying = false;
                }
            }
            match result {
                Ok(result) => {
                    let text = format!("Mock returned {} {}", result.status, result.status_text);
                    self.toast(Kind::Success, text.trim().to_owned());
                    if let Some(super::pages::Page::Response(page)) = &mut self.page {
                        if page.uid == uid {
                            page.response_tab = super::pages::ResponseTab::TryResult;
                        }
                    }
                    self.try_results.insert(uid, result);
                }
                Err(error) => self.toast(Kind::Error, error),
            }
        }
    }

    pub fn trying(&self) -> bool {
        !self.tries.is_empty()
    }

    // -----------------------------------------------------------------------
    // Servers

    /// Start Server (sidebar, dashboard, mock response page).
    pub fn start(&mut self, host: &Host<'_>, uid: &str) {
        let Some(instance) = self.instance(uid).cloned() else {
            return;
        };
        let configured = self.configured_ports(Some(uid));
        if let Err(problem) = self
            .servers
            .check_port(instance.port, Some(uid), &configured)
        {
            self.toast(Kind::Error, server::port_message(problem, instance.port));
            return;
        }
        let ready = match instance.source_type {
            SourceType::Manual => Ok(()),
            // Bruno serves the stored responses; the spec only has to be named.
            SourceType::Spec => {
                if instance.spec_path.as_deref().is_some_and(|p| !p.is_empty()) {
                    Ok(())
                } else {
                    Err(
                        "Selected API spec is not available. Open it in the workspace first."
                            .to_owned(),
                    )
                }
            }
            SourceType::Collection => {
                let open = instance
                    .collection_path
                    .as_deref()
                    .is_some_and(|p| host.collections.iter().any(|c| same_path(p, &c.root)));
                if open {
                    Ok(())
                } else {
                    Err("Selected collection is not available.".to_owned())
                }
            }
        };
        if let Err(error) = ready {
            self.toast(Kind::Error, error);
            return;
        }
        let routes = match self.store.routes(host.workspace, uid) {
            Ok(routes) => routes,
            Err(e) if e.to_string() == store::NOT_FOUND => Vec::new(),
            Err(e) => {
                self.errors.insert(uid.to_owned(), e.to_string());
                self.toast(Kind::Error, e.to_string());
                return;
            }
        };
        let notify = self.notify.clone().unwrap_or_else(|| Arc::new(|| {}));
        match self.servers.start(
            host.runtime,
            uid,
            instance.port,
            routes::route_map(&routes),
            instance.global_delay,
            notify,
        ) {
            Ok((_, base_url)) => {
                self.errors.remove(uid);
                self.responses.insert(uid.to_owned(), routes);
                self.toast(Kind::Success, format!("Mock server started at {base_url}"));
            }
            Err(error) => {
                self.errors.insert(uid.to_owned(), error.clone());
                self.toast(Kind::Error, error);
            }
        }
    }

    pub fn stop(&mut self, uid: &str) {
        if self.servers.stop(uid) {
            self.toast(Kind::Success, "Mock server stopped");
        }
    }

    /// Refresh routes: the file read again, the running server's routes
    /// replaced.
    pub fn refresh(&mut self, host: &Host<'_>, uid: &str) {
        match self.store.routes(host.workspace, uid) {
            Ok(routes) => {
                let map = routes::route_map(&routes);
                let text = format!(
                    "Routes refreshed: {} routes, {} responses",
                    routes::route_table(&routes).len(),
                    routes.len()
                );
                self.servers.set_routes(uid, map);
                self.responses.insert(uid.to_owned(), routes);
                self.toast(Kind::Success, text);
            }
            Err(e) => self.toast(Kind::Error, e.to_string()),
        }
    }

    fn reload_routes(&mut self, host: &Host<'_>, uid: &str) {
        if let Ok(routes) = self.store.routes(host.workspace, uid) {
            self.servers.set_routes(uid, routes::route_map(&routes));
            self.responses.insert(uid.to_owned(), routes);
        }
        self.stamp = stamp(host.workspace);
        if let Some(page) = &mut self.page {
            page.follow(&self.responses);
        }
    }

    /// Save a server's settings (or a new server), then the lists.
    pub fn save_instance(
        &mut self,
        host: &Host<'_>,
        input: &InstanceInput,
    ) -> anyhow::Result<Instance> {
        let saved = self.store.save_instance(host.workspace, input)?;
        self.load(host.workspace);
        Ok(saved)
    }

    pub fn delete_server(&mut self, host: &Host<'_>, uid: &str) {
        self.servers.stop(uid);
        match self.store.delete(host.workspace, uid) {
            Ok(()) => {
                if self.page.as_ref().is_some_and(|p| p.server() == uid) {
                    self.page = None;
                    self.shown = false;
                }
                self.errors.remove(uid);
                self.load(host.workspace);
                self.toast(Kind::Success, "Mock server deleted");
            }
            Err(_) => self.toast(Kind::Error, "Failed to delete mock server"),
        }
    }

    pub fn open_dashboard(&mut self, uid: &str) {
        if self.instance(uid).is_none() {
            return;
        }
        if !matches!(&self.page, Some(super::pages::Page::Dashboard(d)) if d.uid == uid) {
            if self.page_dirty() {
                // The unsaved mock response stays until it is saved or dropped.
                self.shown = true;
                self.dialog = Some(Dialog::CloseResponse);
                return;
            }
            self.page = Some(super::pages::Page::Dashboard(Box::new(
                super::pages::Dashboard::new(uid),
            )));
        }
        self.shown = true;
    }

    pub fn open_response(&mut self, server: &str, response: &str) {
        let Some(route) = self
            .routes_of(server)
            .iter()
            .find(|r| r.uid() == response)
            .and_then(Route::http)
            .cloned()
        else {
            return;
        };
        if matches!(&self.page, Some(super::pages::Page::Response(p)) if p.uid == response) {
            self.shown = true;
            return;
        }
        if self.page_dirty() {
            self.shown = true;
            self.dialog = Some(Dialog::CloseResponse);
            return;
        }
        self.page = Some(super::pages::Page::Response(Box::new(
            super::pages::ResponsePage::new(server, route),
        )));
        self.shown = true;
    }

    /// Read a collection's examples again, off the UI thread.
    pub fn rescan(&mut self, root: &Path) {
        let slot: ExampleSlot = Arc::default();
        let (out, dir, notify) = (slot.clone(), root.to_owned(), self.notify.clone());
        let spawned = std::thread::Builder::new()
            .name("mock-examples".into())
            .spawn(move || {
                let found = collect_examples(&dir);
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
                if let Some(notify) = notify {
                    notify();
                }
            });
        if spawned.is_ok() {
            self.scans.insert(root.to_owned(), slot);
        }
    }

    /// Start reading a collection's examples unless that is under way or
    /// done.
    pub fn ensure_scan(&mut self, root: &Path) {
        if !self.scans.contains_key(root) {
            self.rescan(root);
        }
    }

    /// The spec at `path` once read and checked off the UI thread (Bruno's
    /// readMockServerSpec); until then `None`, with the read started.
    pub fn spec_now(&mut self, path: &Path) -> Option<Result<Arc<SpecRead>, String>> {
        if !self.spec_reads.contains_key(path) {
            let slot: SpecSlot = Arc::default();
            let (out, file, notify) = (slot.clone(), path.to_owned(), self.notify.clone());
            let spawned = std::thread::Builder::new()
                .name("mock-spec".into())
                .spawn(move || {
                    let read = super::spec::read(&file)
                        .map(|spec| {
                            // generateMockResponsesFromSpec: bodies from
                            // the schemas.
                            let routes =
                                super::spec::generate(&spec, true).map_err(|e| format!("{e:#}"));
                            Arc::new(SpecRead { routes })
                        })
                        .map_err(|e| format!("{e:#}"));
                    *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(read);
                    if let Some(notify) = notify {
                        notify();
                    }
                });
            if spawned.is_err() {
                return Some(Err("Could not read the API spec".into()));
            }
            self.spec_reads.insert(path.to_owned(), slot);
        }
        self.spec_reads
            .get(path)
            .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    /// Read the spec at `path` afresh next time.
    pub fn forget_spec(&mut self, path: &Path) {
        self.spec_reads.remove(path);
    }

    /// The API spec a spec server links to (resolveInstanceSpec): its
    /// path, and its name in the workspace or else the file's name.
    pub fn linked_spec(&self, host: &Host<'_>, server: &str) -> Option<(PathBuf, String)> {
        let path = self.instance(server)?.spec_path.clone()?;
        if path.is_empty() {
            return None;
        }
        let path = PathBuf::from(path);
        let name = host
            .specs
            .iter()
            .find(|s| bruno_files::paths::same(&s.path, &path))
            .map(|s| s.name.clone())
            .unwrap_or_else(|| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
        Some((path, name))
    }

    /// Sync with API Spec: matching responses take the spec's data (bodies
    /// generated from schemas), new endpoints are added, the rest stay.
    pub fn sync_spec(&mut self, host: &Host<'_>, server: &str) -> Option<bool> {
        let (path, _) = self.linked_spec(host, server)?;
        let spec = match self.spec_now(&path)? {
            Ok(spec) => spec,
            Err(e) => {
                self.forget_spec(&path);
                self.toast(Kind::Error, e);
                return Some(false);
            }
        };
        self.forget_spec(&path);
        let next = match &spec.routes {
            Ok(routes) => routes.clone(),
            Err(e) => {
                self.toast(Kind::Error, e.clone());
                return Some(false);
            }
        };
        let count = next.len();
        let merged = routes::merge(self.routes_of(server), next, true);
        Some(
            match self.store.set_routes(host.workspace, server, merged) {
                Ok(_) => {
                    self.reload_routes(host, server);
                    self.toast(
                        Kind::Success,
                        format!("Synced {count} mock response(s) with spec"),
                    );
                    true
                }
                Err(e) => {
                    self.toast(Kind::Error, e.to_string());
                    false
                }
            },
        )
    }

    /// The Browse button of the API Spec field: an OpenAPI file chosen in
    /// the system dialog, off the UI thread.
    fn browse_spec(&mut self) {
        if self.spec_browse.is_some() {
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        let (out, notify) = (slot.clone(), self.notify.clone());
        let spawned = std::thread::Builder::new()
            .name("mock-spec-browse".into())
            .spawn(move || {
                let chosen = rfd::FileDialog::new()
                    .add_filter("OpenAPI Spec", &["yaml", "yml", "json"])
                    .pick_file();
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(chosen);
                if let Some(notify) = notify {
                    notify();
                }
            });
        if spawned.is_ok() {
            self.spec_browse = Some(slot);
        }
    }

    /// The file Browse chose, once (validateApiSpec checks its extension).
    fn browsed_spec(&mut self) -> Option<PathBuf> {
        let answer = self
            .spec_browse
            .as_ref()?
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        self.spec_browse = None;
        let path = answer?;
        match crate::apispec::validate(&path) {
            Ok(()) => Some(crate::workspaces::canonical(&path)),
            Err(e) => {
                self.toast(Kind::Error, e.to_string());
                None
            }
        }
    }

    /// A collection's examples, once read.
    pub fn scanned(&self, root: &Path) -> Option<Vec<ExampleEntry>> {
        self.scans
            .get(root)
            .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    /// A collection's examples once read off the UI thread; until then
    /// `None`, with the read started.
    fn examples_now(&mut self, root: &Path) -> Option<Vec<ExampleEntry>> {
        self.ensure_scan(root);
        self.scanned(root)
    }

    /// The open mock response has unsaved edits.
    pub fn page_dirty(&self) -> bool {
        matches!(&self.page, Some(super::pages::Page::Response(p)) if p.dirty())
    }

    /// The open mock response, or one parked with another workspace, has
    /// unsaved edits (the quit prompt counts them).
    pub fn any_page_dirty(&self) -> bool {
        self.page_dirty()
            || self
                .parked
                .values()
                .any(|p| matches!(p, super::pages::Page::Response(r) if r.dirty()))
    }

    // -----------------------------------------------------------------------
    // Responses

    fn save_response(
        &mut self,
        host: &Host<'_>,
        server: &str,
        route: HttpRoute,
    ) -> anyhow::Result<HttpRoute> {
        let saved = self.store.save_response(host.workspace, server, route)?;
        self.reload_routes(host, server);
        Ok(saved)
    }

    pub fn create_response(&mut self, host: &Host<'_>, form: &ResponseForm) -> Result<(), String> {
        let route = match form.selected.filter(|_| form.use_example) {
            Some(i) => {
                let entry = &form.examples[i];
                let mut route =
                    routes::from_example(&entry.example, Some(&entry.path), Some(&entry.request));
                route.name = form.name.trim().into();
                route.description = form.description.trim().into();
                route
            }
            None => {
                let mut route = store::empty_response(form.name.trim());
                route.description = form.description.trim().into();
                route.response.status = if form.status == 0 { 200 } else { form.status };
                route.response.body_type = form.body_type.clone();
                route
            }
        };
        let from_example = form.use_example && form.selected.is_some();
        match self.save_response(host, &form.server, route) {
            Ok(saved) => {
                if from_example {
                    self.toast(Kind::Success, "Mock response created from example");
                }
                self.open_response(&form.server, &saved.uid);
                Ok(())
            }
            Err(e) => {
                let text = e.to_string();
                self.toast(Kind::Error, text.clone());
                Err(text)
            }
        }
    }

    pub fn rename_response(
        &mut self,
        host: &Host<'_>,
        server: &str,
        response: &str,
        name: &str,
    ) -> bool {
        let Some(mut route) = self
            .routes_of(server)
            .iter()
            .find(|r| r.uid() == response)
            .and_then(Route::http)
            .cloned()
        else {
            return false;
        };
        route.name = name.into();
        match self.save_response(host, server, route.clone()) {
            Ok(_) => {
                if let Some(super::pages::Page::Response(page)) = &mut self.page {
                    if page.uid == response {
                        page.saved.name = route.name.clone();
                        page.draft.name = route.name.clone();
                    }
                }
                self.toast(Kind::Success, "Mock response renamed");
                true
            }
            Err(e) => {
                self.toast(Kind::Error, e.to_string());
                false
            }
        }
    }

    pub fn clone_response(&mut self, host: &Host<'_>, server: &str, response: &str) {
        let Some(route) = self
            .routes_of(server)
            .iter()
            .find(|r| r.uid() == response)
            .and_then(Route::http)
            .cloned()
        else {
            return;
        };
        match self.save_response(host, server, routes::clone_route(&route, "")) {
            Ok(saved) => {
                self.open_response(server, &saved.uid);
                self.toast(Kind::Success, "Mock response cloned");
            }
            Err(e) => self.toast(Kind::Error, e.to_string()),
        }
    }

    pub fn delete_response(&mut self, host: &Host<'_>, server: &str, response: &str) -> bool {
        match self.store.delete_response(host.workspace, server, response) {
            Ok(()) => {
                if matches!(&self.page, Some(super::pages::Page::Response(p)) if p.uid == response)
                {
                    self.page = None;
                    self.shown = false;
                }
                self.reload_routes(host, server);
                self.toast(Kind::Success, "Mock response deleted");
                true
            }
            Err(e) => {
                self.toast(Kind::Error, e.to_string());
                false
            }
        }
    }

    /// Save the mock response page's draft.
    pub fn save_page(&mut self, host: &Host<'_>) -> bool {
        let Some(super::pages::Page::Response(page)) = &self.page else {
            return false;
        };
        let (server, draft) = (page.server.clone(), page.draft.clone());
        match self.save_response(host, &server, draft.clone()) {
            Ok(saved) => {
                if let Some(super::pages::Page::Response(page)) = &mut self.page {
                    page.saved = saved.clone();
                    page.draft = saved;
                    page.editing = false;
                }
                self.toast(Kind::Success, "Mock response saved");
                true
            }
            Err(e) => {
                self.toast(Kind::Error, e.to_string());
                false
            }
        }
    }

    /// Sync with Collection Examples.
    pub fn sync_examples(&mut self, host: &Host<'_>, server: &str) -> bool {
        let Some(root) = self.linked_collection(host, server) else {
            self.toast(
                Kind::Error,
                "Collection is not loaded. Open the linked collection first.",
            );
            return false;
        };
        let Some(entries) = self.examples_now(&root.root) else {
            self.toast(Kind::Info, "Still reading the collection's examples…");
            return false;
        };
        let next: Vec<HttpRoute> = entries
            .iter()
            .map(|e| routes::from_example(&e.example, Some(&e.path), Some(&e.request)))
            .collect();
        let merged = routes::merge(self.routes_of(server), next, false);
        match self.store.set_routes(host.workspace, server, merged) {
            Ok(_) => {
                self.reload_routes(host, server);
                self.toast(
                    Kind::Success,
                    "Mock responses synced with collection examples",
                );
                true
            }
            Err(e) => {
                self.toast(Kind::Error, e.to_string());
                false
            }
        }
    }

    /// The open collection a collection server is linked to.
    pub fn linked_collection(&self, host: &Host<'_>, server: &str) -> Option<CollectionRef> {
        let path = self.instance(server)?.collection_path.clone()?;
        host.collections
            .iter()
            .find(|c| same_path(&path, &c.root))
            .cloned()
    }

    /// Try: the demo request sent to the running server.
    pub fn try_page(&mut self, host: &Host<'_>) {
        let Some(super::pages::Page::Response(page)) = &mut self.page else {
            return;
        };
        let Some(running) = self.servers.get(&page.server) else {
            self.toasts.push((
                Kind::Error,
                "Start the mock server before trying this response".into(),
            ));
            return;
        };
        if page.draft.request.url.is_empty() {
            self.toasts.push((
                Kind::Error,
                "Set a request URL before trying this response".into(),
            ));
            return;
        }
        let demo = routes::demo_request(&page.draft.request, &page.draft.rules);
        let request = routes::try_request(u32::from(running.port), &demo);
        page.trying = true;
        let slot = Arc::new(Mutex::new(None));
        let out = slot.clone();
        let notify = self.notify.clone();
        host.runtime.spawn(async move {
            let result = server::try_request(request).await;
            *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            if let Some(notify) = notify {
                notify();
            }
        });
        self.tries.push((page.uid.clone(), slot));
    }

    /// Open as New Request: the demo request in a new tab.
    pub fn open_as_request(&mut self, host: &Host<'_>) {
        let Some(super::pages::Page::Response(page)) = &self.page else {
            return;
        };
        if page.draft.request.url.is_empty() {
            self.toast(
                Kind::Error,
                "Set a request URL before opening it as a request",
            );
            return;
        }
        if host.collections.is_empty() {
            self.toast(
                Kind::Error,
                "Open a collection in this workspace to create a request",
            );
            return;
        }
        let port = self
            .servers
            .get(&page.server)
            .map(|r| u32::from(r.port))
            .or_else(|| self.instance(&page.server).map(|i| i.port))
            .unwrap_or(DEFAULT_PORT);
        let demo = routes::demo_request(&page.draft.request, &page.draft.rules);
        let mut request = bruno_files::Request {
            name: page.saved.name.clone(),
            method: demo.method.clone(),
            url: routes::try_url(port, &demo.url, &demo.params),
            ..Default::default()
        };
        crate::query::from_url(&mut request);
        request.headers = demo
            .headers
            .iter()
            .map(|(name, value)| bruno_files::Field {
                name: name.clone(),
                value: value.clone(),
                ..Default::default()
            })
            .collect();
        if let Some(body) = &demo.body {
            request.body_type = "json".into();
            request.body = body.clone();
        }
        self.outbox.push(Outbound::OpenRequest(Box::new(request)));
        self.toast(Kind::Success, "Opened demo request in a new tab");
    }

    // -----------------------------------------------------------------------
    // Dialog openers

    pub fn open_create(&mut self, host: &Host<'_>) {
        // Examples to sync are read afresh for this form.
        self.scans.clear();
        let configured = self.configured_ports(None);
        let suggested = self
            .servers
            .suggest_port(suggest_local(&configured), &configured)
            .unwrap_or(DEFAULT_PORT);
        self.spec_reads.clear();
        let source = if !host.collections.is_empty() {
            SourceType::Collection
        } else if !host.specs.is_empty() {
            SourceType::Spec
        } else {
            SourceType::Manual
        };
        self.dialog = Some(Dialog::Server(Box::new(ServerForm {
            source,
            port: suggested.to_string(),
            delay: "0".into(),
            sync: true,
            focus: true,
            ..Default::default()
        })));
    }

    /// The API spec row menu's "Create Mock Server": the form with the
    /// spec chosen (defaultSourceType spec, defaultApiSpecUid).
    pub fn open_create_for_spec(&mut self, host: &Host<'_>, spec: &Path) {
        self.open_create(host);
        if let Some(Dialog::Server(form)) = &mut self.dialog {
            form.source = SourceType::Spec;
            form.spec = Some(spec.to_owned());
        }
    }

    pub fn open_settings(&mut self, uid: &str) {
        let Some(instance) = self.instance(uid).cloned() else {
            return;
        };
        self.spec_reads.clear();
        self.dialog = Some(Dialog::Server(Box::new(ServerForm {
            name: instance.name.clone(),
            source: instance.source_type,
            collection: instance
                .collection_path
                .as_deref()
                .map(|p| crate::workspaces::canonical(Path::new(p))),
            spec: instance
                .spec_path
                .as_deref()
                .filter(|p| !p.is_empty())
                .map(PathBuf::from),
            port: instance.port.to_string(),
            delay: instance.global_delay.to_string(),
            sync: false,
            advanced: true,
            focus: true,
            editing: Some(instance),
            ..Default::default()
        })));
    }

    pub fn open_clone(&mut self, uid: &str) {
        let Some(source) = self.instance(uid).cloned() else {
            return;
        };
        let configured = self.configured_ports(None);
        let port = self
            .servers
            .suggest_port(suggest_local(&configured), &configured)
            .unwrap_or(DEFAULT_PORT);
        self.dialog = Some(Dialog::Clone {
            name: format!("{} copy", source.name),
            source,
            port: port.to_string(),
            name_error: None,
            port_error: None,
            focus: true,
        });
    }

    pub fn open_rename(&mut self, uid: &str) {
        let Some(instance) = self.instance(uid) else {
            return;
        };
        self.dialog = Some(Dialog::Rename {
            uid: uid.into(),
            name: instance.name.clone(),
            error: None,
            focus: true,
        });
    }

    pub fn open_delete(&mut self, uid: &str) {
        if let Some(instance) = self.instance(uid).cloned() {
            self.dialog = Some(Dialog::Delete(instance));
        }
    }

    pub fn open_create_response(&mut self, host: &Host<'_>, server: &str) {
        let root = match self.instance(server).map(|i| i.source_type) {
            Some(SourceType::Spec) => None,
            _ => self.linked_collection(host, server).map(|c| c.root),
        };
        // The examples are read off the UI thread; the list fills in.
        if let Some(root) = &root {
            self.rescan(root);
        }
        self.dialog = Some(Dialog::CreateResponse(Box::new(ResponseForm {
            server: server.into(),
            status: 200,
            body_type: "json".into(),
            examples_from: root,
            focus: true,
            ..Default::default()
        })));
    }

    pub fn open_rename_response(&mut self, server: &str, response: &str) {
        let Some(route) = self.routes_of(server).iter().find(|r| r.uid() == response) else {
            return;
        };
        self.dialog = Some(Dialog::RenameResponse {
            server: server.into(),
            response: response.into(),
            name: route.name().into(),
            submit_error: None,
            focus: true,
        });
    }

    pub fn open_delete_response(&mut self, server: &str, response: &str) {
        let Some(route) = self.routes_of(server).iter().find(|r| r.uid() == response) else {
            return;
        };
        self.dialog = Some(Dialog::DeleteResponse {
            server: server.into(),
            response: response.into(),
            name: route.name().into(),
        });
    }

    /// Copy text (the app puts it on the clipboard).
    pub fn copy(&mut self, ctx: &Context, text: String) {
        ctx.copy_text(text.clone());
        self.copied = Some(text);
    }

    pub fn copy_response_url(&mut self, ctx: &Context, server: &str, route: &HttpRoute) {
        let port = self
            .servers
            .get(server)
            .map(|r| u32::from(r.port))
            .or_else(|| self.instance(server).map(|i| i.port))
            .unwrap_or(DEFAULT_PORT);
        let url = routes::try_url(
            port,
            &route.request.url,
            &routes::query_params(&route.request),
        );
        self.copy(ctx, url);
        self.toast(Kind::Success, "URL copied");
    }
}

/// `suggestNextMockServerPort`: 4000 and up, past the configured ports.
pub fn suggest_local(configured: &[u32]) -> u32 {
    let mut port = DEFAULT_PORT;
    while configured.contains(&port) {
        port += 1;
        if port > 65535 {
            return DEFAULT_PORT;
        }
    }
    port
}

fn stamp(workspace: &Path) -> Stamp {
    Store::files(workspace)
        .into_iter()
        .map(|p| {
            let meta = std::fs::metadata(&p).ok();
            let modified = meta.as_ref().and_then(|m| m.modified().ok());
            let len = meta.map_or(0, |m| m.len());
            (p, modified, len)
        })
        .collect()
}

/// The largest request file read for its examples.
pub const MAX_EXAMPLE_FILE: u64 = 16 * 1024 * 1024;

/// A request file's text, at most [`MAX_EXAMPLE_FILE`] bytes.
fn read_small(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_EXAMPLE_FILE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_EXAMPLE_FILE {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The HTTP examples of a collection's requests (`collectCollectionExamples`),
/// by file path.
pub fn collect_examples(root: &Path) -> Vec<ExampleEntry> {
    let mut out = Vec::new();
    walk(root, root, &mut out, 0);
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<ExampleEntry>, depth: usize) {
    if depth > 32 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    // Links are not followed (as the collection scan does): a link could
    // lead out of the collection or loop.
    let mut paths: Vec<(PathBuf, std::fs::FileType)> = entries
        .flatten()
        .filter_map(|e| e.file_type().ok().map(|t| (e.path(), t)))
        .filter(|(_, t)| !t.is_symlink())
        .collect();
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in paths {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if kind.is_dir() {
            if name.starts_with('.')
                || name == "node_modules"
                || (dir == root && name == "environments")
            {
                continue;
            }
            walk(root, &path, out, depth + 1);
            continue;
        }
        let request_file =
            (name.ends_with(".bru") || name.ends_with(".yml") || name.ends_with(".yaml"))
                && !matches!(
                    name.as_str(),
                    "collection.bru"
                        | "folder.bru"
                        | "folder.yml"
                        | "folder.yaml"
                        | "opencollection.yml"
                        | "opencollection.yaml"
                );
        if !request_file || !kind.is_file() {
            continue;
        }
        let Some(text) = read_small(&path) else {
            continue;
        };
        let Ok(request) = bruno_files::parse_request(&path, &text) else {
            continue;
        };
        if request.body_type == "graphql" {
            continue;
        }
        let Ok(examples) = bruno_files::parse_examples(&path, &text) else {
            continue;
        };
        for example in examples.into_iter().filter(|e| e.error.is_none()) {
            out.push(ExampleEntry {
                path: path.clone(),
                request_name: request.name.clone(),
                request: request.clone(),
                example,
            });
        }
    }
}

// ---------------------------------------------------------------------------
// The sidebar section

/// A command from the sidebar's rows and menus.
#[derive(Clone, Debug, PartialEq)]
pub enum SideCommand {
    Create,
    Open(String),
    Toggle(String),
    Start(String),
    Stop(String),
    Rename(String),
    Clone(String),
    Settings(String),
    Delete(String),
    OpenResponse(String, String),
    RenameResponse(String, String),
    CloneResponse(String, String),
    DeleteResponse(String, String),
}

fn status_dot(ui: &Ui, center: Pos2, running: bool) {
    ui.painter()
        .circle_filled(center, 3.5, if running { green() } else { muted() });
}

fn row_more(ui: &mut Ui, rect: Rect, id: Id, hovered: bool, tip: &str) -> Response {
    let button = Rect::from_center_size(rect.right_center() - vec2(14., 0.), vec2(20., 20.));
    let open = Popup::is_id_open(ui.ctx(), id.with("popup"));
    let sense = if hovered || open {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(button, id, sense);
    if hovered || open {
        if response.hovered() || open {
            ui.painter().rect_filled(button, 4, edge());
        }
        Icon::Dots.paint(
            ui,
            button.center(),
            15.,
            if response.hovered() { ink() } else { muted() },
        );
        response.on_hover_text(tip)
    } else {
        response
    }
}

fn menu_item(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        Button::new(label).frame(false).min_size(vec2(140., 22.)),
    )
    .clicked()
}

impl Mocks {
    /// Bruno's MockServersSection: the header with its + and the servers.
    pub fn sidebar(&mut self, ui: &mut Ui) -> Option<SideCommand> {
        let mut command = None;
        let header = ui.allocate_space(vec2(ui.available_width(), 28.)).1;
        let toggle = ui.interact(header, ui.id().with("mock-servers-header"), Sense::click());
        let chevron = if self.collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        chevron.paint(ui, header.left_center() + vec2(10., 0.), 13., muted());
        ui.painter().text(
            header.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            "Mock Servers",
            bold(12.),
            ink(),
        );
        let plus_rect =
            Rect::from_center_size(header.right_center() - vec2(14., 0.), vec2(20., 20.));
        let plus = ui.interact(
            plus_rect,
            ui.id().with("mock-servers-create"),
            Sense::click(),
        );
        if plus.hovered() {
            ui.painter().rect_filled(plus_rect, 4, edge());
        }
        Icon::Plus.paint(
            ui,
            plus_rect.center(),
            14.,
            if plus.hovered() { ink() } else { muted() },
        );
        plus.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Create mock server"));
        let plus = plus.on_hover_text("Create mock server");
        if plus.clicked() {
            // Bruno's section actions open a folded section.
            self.collapsed = false;
            command = Some(SideCommand::Create);
        } else if toggle.clicked() {
            self.collapsed = !self.collapsed;
        }
        if self.collapsed {
            return command;
        }
        if self.instances.is_empty() {
            ui.add_space(6.);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No mock servers yet.")
                        .size(12.)
                        .color(muted()),
                );
                ui.label(
                    RichText::new("Use the + button to create one.")
                        .size(12.)
                        .color(muted()),
                );
            });
            ui.add_space(6.);
            return command;
        }
        let instances = self.instances.clone();
        for instance in &instances {
            let uid = instance.uid.clone();
            let running = self.servers.get(&uid).is_some();
            let stopping = self.servers.status(&uid) == Status::Stopping;
            let expanded = self.expanded.contains(&uid);
            let current = self.shown
                && matches!(&self.page, Some(super::pages::Page::Dashboard(d)) if d.uid == uid);
            let rect = ui.allocate_space(vec2(ui.available_width(), 25.)).1;
            let id = ui.id().with(("mock-server", &uid));
            let row = ui.interact(rect, id, Sense::click());
            if row.hovered() || current {
                ui.painter().rect_filled(rect, 4, lift());
            }
            let chevron_rect =
                Rect::from_center_size(rect.left_center() + vec2(12., 0.), vec2(16., 16.));
            let chevron = ui.interact(chevron_rect, id.with("chevron"), Sense::click());
            (if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            })
            .paint(ui, chevron_rect.center(), 13., muted());
            chevron.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Toggle mock responses")
            });
            let chevron = chevron.on_hover_text("Toggle mock responses");
            status_dot(ui, rect.left_center() + vec2(28., 0.), running);
            let count = self.routes_of(&uid).len();
            let name = ui.painter().text(
                rect.left_center() + vec2(38., 0.),
                Align2::LEFT_CENTER,
                &instance.name,
                FontId::proportional(13.),
                ink(),
            );
            if count > 0 {
                ui.painter().text(
                    pos2(name.right() + 3., name.top()),
                    Align2::LEFT_TOP,
                    count.to_string(),
                    FontId::proportional(9.),
                    muted(),
                );
            }
            let more = row_more(
                ui,
                rect,
                id.with("more"),
                row.contains_pointer(),
                "Mock server actions",
            );
            Popup::menu(&more).show(|ui| {
                if running || stopping {
                    if menu_item(
                        ui,
                        if stopping {
                            "Stopping..."
                        } else {
                            "Stop Server"
                        },
                        !stopping,
                    ) {
                        command = Some(SideCommand::Stop(uid.clone()));
                    }
                } else if menu_item(ui, "Start Server", true) {
                    command = Some(SideCommand::Start(uid.clone()));
                }
                if menu_item(ui, "Rename", true) {
                    command = Some(SideCommand::Rename(uid.clone()));
                }
                if menu_item(ui, "Clone", true) {
                    command = Some(SideCommand::Clone(uid.clone()));
                }
                if menu_item(ui, "Settings", true) {
                    command = Some(SideCommand::Settings(uid.clone()));
                }
                if ui
                    .add(
                        Button::new(RichText::new("Delete").color(red()))
                            .frame(false)
                            .min_size(vec2(140., 22.)),
                    )
                    .clicked()
                {
                    command = Some(SideCommand::Delete(uid.clone()));
                }
            });
            if chevron.clicked() {
                command = Some(SideCommand::Toggle(uid.clone()));
            } else if row.clicked() && command.is_none() {
                command = Some(SideCommand::Open(uid.clone()));
            }
            if !expanded {
                continue;
            }
            let routes = self.routes_of(&uid).to_vec();
            if routes.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(36.);
                    ui.label(
                        RichText::new("No mock responses yet")
                            .size(12.)
                            .color(muted()),
                    );
                });
                continue;
            }
            for route in &routes {
                let response_uid = route.uid().to_owned();
                let rect = ui.allocate_space(vec2(ui.available_width(), 24.)).1;
                let rid = ui.id().with(("mock-response", &uid, &response_uid));
                let unsupported = route.http().is_none();
                let current = self.shown
                    && matches!(&self.page, Some(super::pages::Page::Response(p)) if p.uid == response_uid);
                let row = ui.interact(
                    rect,
                    rid,
                    if unsupported {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                if (row.hovered() && !unsupported) || current {
                    ui.painter().rect_filled(rect, 4, lift());
                }
                ui.painter().text(
                    rect.left_center() + vec2(40., 0.),
                    Align2::LEFT_CENTER,
                    route.name(),
                    if current {
                        bold(12.5)
                    } else {
                        FontId::proportional(12.5)
                    },
                    if unsupported { muted() } else { ink() },
                );
                let row = match route.unsupported_label() {
                    Some(label) => row.on_hover_text(label),
                    None => row,
                };
                let more = row_more(
                    ui,
                    rect,
                    rid.with("more"),
                    row.contains_pointer(),
                    "Mock response actions",
                );
                let mut chosen = None;
                Popup::menu(&more).show(|ui| {
                    if !unsupported {
                        if menu_item(ui, "Rename", true) {
                            chosen = Some(SideCommand::RenameResponse(
                                uid.clone(),
                                response_uid.clone(),
                            ));
                        }
                        if menu_item(ui, "Clone", true) {
                            chosen = Some(SideCommand::CloneResponse(
                                uid.clone(),
                                response_uid.clone(),
                            ));
                        }
                    }
                    if ui
                        .add(
                            Button::new(RichText::new("Delete").color(red()))
                                .frame(false)
                                .min_size(vec2(140., 22.)),
                        )
                        .clicked()
                    {
                        chosen = Some(SideCommand::DeleteResponse(
                            uid.clone(),
                            response_uid.clone(),
                        ));
                    }
                });
                if chosen.is_some() {
                    command = chosen;
                } else if row.clicked() && !unsupported {
                    command = Some(SideCommand::OpenResponse(uid.clone(), response_uid.clone()));
                }
            }
        }
        command
    }

    /// Carry out a sidebar command.
    pub fn side_command(&mut self, host: &Host<'_>, command: SideCommand) {
        match command {
            SideCommand::Create => self.open_create(host),
            SideCommand::Open(uid) => {
                if !self.expanded.remove(&uid) {
                    self.expanded.insert(uid.clone());
                }
                self.open_dashboard(&uid);
            }
            SideCommand::Toggle(uid) => {
                if !self.expanded.remove(&uid) {
                    self.expanded.insert(uid);
                }
            }
            SideCommand::Start(uid) => self.start(host, &uid),
            SideCommand::Stop(uid) => self.stop(&uid),
            SideCommand::Rename(uid) => self.open_rename(&uid),
            SideCommand::Clone(uid) => self.open_clone(&uid),
            SideCommand::Settings(uid) => self.open_settings(&uid),
            SideCommand::Delete(uid) => self.open_delete(&uid),
            SideCommand::OpenResponse(server, response) => self.open_response(&server, &response),
            SideCommand::RenameResponse(server, response) => {
                self.open_rename_response(&server, &response)
            }
            SideCommand::CloneResponse(server, response) => {
                self.clone_response(host, &server, &response)
            }
            SideCommand::DeleteResponse(server, response) => {
                self.open_delete_response(&server, &response)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dialogs

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.).strong());
    ui.add_space(4.);
}

fn label(ui: &mut Ui, text: &str) {
    ui.add_space(6.);
    ui.label(RichText::new(text).strong());
}

fn error_line(ui: &mut Ui, error: &Option<String>) {
    if let Some(error) = error {
        ui.colored_label(red(), error);
    }
}

fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(text).color(on_accent()).strong())
            .fill(accent())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

fn danger_button(ui: &mut Ui, text: &str) -> bool {
    ui.add(
        Button::new(RichText::new(text).color(on_accent()).strong())
            .fill(red())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

/// What a dialog's buttons asked for.
enum Then {
    Keep,
    Close,
    Replace(Box<Dialog>),
}

impl Mocks {
    /// The open dialog, if any.
    pub fn dialogs(&mut self, ctx: &Context, host: &Host<'_>) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut then = Then::Keep;
        let modal = Modal::new(Id::new("mock-dialog")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.spacing_mut().item_spacing.y = 6.;
            then = self.dialog_body(ui, host, &mut dialog);
        });
        if modal.should_close() && matches!(then, Then::Keep) {
            then = Then::Close;
        }
        match then {
            Then::Keep => self.dialog = Some(dialog),
            Then::Close => {}
            Then::Replace(next) => self.dialog = Some(*next),
        }
    }

    fn dialog_body(&mut self, ui: &mut Ui, host: &Host<'_>, dialog: &mut Dialog) -> Then {
        match dialog {
            Dialog::Server(form) => self.server_dialog(ui, host, form),
            Dialog::Clone {
                source,
                name,
                port,
                name_error,
                port_error,
                focus,
            } => {
                title(ui, "Clone Mock Server");
                label(ui, "Name");
                let input = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                if std::mem::take(focus) {
                    input.request_focus();
                }
                error_line(ui, name_error);
                label(ui, "Port");
                if ui
                    .add(TextEdit::singleline(port).desired_width(f32::INFINITY))
                    .changed()
                {
                    *port = delay_input(port);
                    *port_error = None;
                }
                error_line(ui, port_error);
                ui.add_space(4.);
                ui.label(
                    RichText::new("Clones mock responses and server settings.")
                        .size(11.)
                        .color(muted()),
                );
                ui.add_space(8.);
                let mut confirm = false;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm = primary_button(ui, "Clone", true);
                    cancel = ui.button("Cancel").clicked();
                });
                if cancel {
                    return Then::Close;
                }
                if !confirm {
                    return Then::Keep;
                }
                let others: Vec<&Instance> = self.instances.iter().collect();
                *name_error = server_name_error(name).or_else(|| {
                    let n = name.trim().to_lowercase();
                    others
                        .iter()
                        .any(|i| i.name.trim().to_lowercase() == n)
                        .then(|| "A mock server with this name already exists".into())
                });
                *port_error = server::port_range_error(port)
                    .map(str::to_owned)
                    .or_else(|| {
                        let p: u32 = port.parse().unwrap_or(0);
                        others
                            .iter()
                            .any(|i| i.port == p)
                            .then(|| "This port is already used by another mock server".into())
                    });
                if name_error.is_some() || port_error.is_some() {
                    return Then::Keep;
                }
                let port: u32 = port.parse().unwrap_or(DEFAULT_PORT);
                if let Err(problem) =
                    self.servers
                        .check_port(port, None, &self.configured_ports(None))
                {
                    *port_error = Some(server::port_message(problem, port));
                    return Then::Keep;
                }
                let input = InstanceInput {
                    uid: None,
                    name: name.trim().into(),
                    port,
                    source_type: source.source_type,
                    collection_path: source.collection_path.clone(),
                    spec_path: source.spec_path.clone(),
                    global_delay: source.global_delay,
                };
                let result = self.save_instance(host, &input).and_then(|saved| {
                    self.store
                        .clone_responses(host.workspace, &source.uid, &saved.uid)
                        .map(|_| saved)
                });
                match result {
                    Ok(saved) => {
                        self.load(host.workspace);
                        self.open_dashboard(&saved.uid);
                        self.toast(Kind::Success, "Mock server cloned");
                        Then::Close
                    }
                    Err(e) => {
                        self.toast(Kind::Error, e.to_string());
                        Then::Keep
                    }
                }
            }
            Dialog::Rename {
                uid,
                name,
                error,
                focus,
            } => {
                title(ui, "Rename Mock Server");
                label(ui, "Name");
                let input = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                if std::mem::take(focus) {
                    input.request_focus();
                }
                error_line(ui, error);
                ui.add_space(8.);
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let mut confirm = enter;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm |= primary_button(ui, "Rename", true);
                    cancel = ui.button("Cancel").clicked();
                });
                if cancel {
                    return Then::Close;
                }
                if !confirm {
                    return Then::Keep;
                }
                let n = name.trim().to_lowercase();
                *error = server_name_error(name).or_else(|| {
                    self.instances
                        .iter()
                        .any(|i| i.uid != *uid && i.name.trim().to_lowercase() == n)
                        .then(|| "A mock server with this name already exists".into())
                });
                if error.is_some() {
                    return Then::Keep;
                }
                let Some(mut input) = self.instance(uid).map(Instance::input) else {
                    return Then::Close;
                };
                input.name = name.trim().into();
                match self.save_instance(host, &input) {
                    Ok(_) => {
                        self.toast(Kind::Success, "Mock server renamed");
                        Then::Close
                    }
                    Err(e) => {
                        self.toast(Kind::Error, e.to_string());
                        Then::Keep
                    }
                }
            }
            Dialog::Delete(instance) => {
                title(ui, "Delete Mock Server");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label("Are you sure you want to delete ");
                    ui.label(RichText::new(&instance.name).strong());
                    ui.label("?");
                });
                if instance.source_type == SourceType::Spec {
                    ui.label(
                        RichText::new("This removes the mock server configuration only. Your API spec file is not deleted.")
                            .size(11.)
                            .color(muted()),
                    );
                }
                ui.add_space(8.);
                let mut confirm = false;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm = danger_button(ui, "Delete");
                    cancel = ui.button("Cancel").clicked();
                });
                if confirm {
                    let uid = instance.uid.clone();
                    self.delete_server(host, &uid);
                    return Then::Close;
                }
                if cancel {
                    Then::Close
                } else {
                    Then::Keep
                }
            }
            Dialog::CreateResponse(form) => self.create_response_dialog(ui, host, form),
            Dialog::RenameResponse {
                server,
                response,
                name,
                submit_error,
                focus,
            } => {
                title(ui, "Rename Mock Response");
                label(ui, "Name");
                let input = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                if std::mem::take(focus) {
                    input.request_focus();
                }
                if input.changed() {
                    *submit_error = None;
                }
                let trimmed = name.trim().to_owned();
                let taken = |m: &Mocks| {
                    m.routes_of(server).iter().any(|r| {
                        r.uid() != response
                            && r.name().trim().to_lowercase() == trimmed.to_lowercase()
                    })
                };
                let input_error = if trimmed.is_empty() {
                    None
                } else {
                    response_name_error(&trimmed).or_else(|| {
                        taken(self).then(|| "A mock response with this name already exists".into())
                    })
                };
                error_line(ui, &input_error.clone().or_else(|| submit_error.clone()));
                ui.add_space(8.);
                let enabled = !trimmed.is_empty() && input_error.is_none();
                let mut confirm = false;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm = primary_button(ui, "Rename", enabled);
                    cancel = ui.button("Cancel").clicked();
                });
                if cancel {
                    return Then::Close;
                }
                if !confirm {
                    return Then::Keep;
                }
                if let Some(error) = response_name_error(&trimmed) {
                    *submit_error = Some(error);
                    return Then::Keep;
                }
                let (server, response) = (server.clone(), response.clone());
                if self.rename_response(host, &server, &response, &trimmed) {
                    Then::Close
                } else {
                    Then::Keep
                }
            }
            Dialog::DeleteResponse {
                server,
                response,
                name,
            } => {
                title(ui, "Delete Mock Response");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label("Are you sure you want to delete the mock response ");
                    ui.label(RichText::new(name.as_str()).strong());
                    ui.label("?");
                });
                ui.add_space(8.);
                let mut confirm = false;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm = danger_button(ui, "Delete");
                    cancel = ui.button("Cancel").clicked();
                });
                if confirm {
                    let (server, response) = (server.clone(), response.clone());
                    return if self.delete_response(host, &server, &response) {
                        Then::Close
                    } else {
                        Then::Keep
                    };
                }
                if cancel {
                    Then::Close
                } else {
                    Then::Keep
                }
            }
            Dialog::SyncSpec { server, syncing } => {
                title(ui, "Sync with API Spec");
                let name = self
                    .linked_spec(host, server)
                    .map_or_else(|| "this API spec".to_owned(), |(_, n)| n);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label("Mock responses matching an endpoint in ");
                    ui.label(RichText::new(&name).strong());
                    ui.label(" will be overwritten with the latest spec data (bodies generated from schema), and new endpoints will be added.");
                });
                ui.label(
                    RichText::new(
                        "Custom mock responses without a matching endpoint will be kept.",
                    )
                    .size(12.)
                    .color(muted()),
                );
                ui.add_space(8.);
                let mut confirm = false;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm =
                        primary_button(ui, if *syncing { "Syncing..." } else { "Sync" }, !*syncing);
                    cancel = ui.add_enabled(!*syncing, Button::new("Cancel")).clicked();
                });
                if confirm {
                    *syncing = true;
                    if let Some((path, _)) = self.linked_spec(host, server) {
                        // Read afresh for this sync.
                        self.forget_spec(&path);
                    }
                }
                if *syncing {
                    let server = server.clone();
                    return match self.sync_spec(host, &server) {
                        None if self.linked_spec(host, &server).is_some() => Then::Keep,
                        Some(true) | None => Then::Close,
                        Some(false) => {
                            *syncing = false;
                            Then::Keep
                        }
                    };
                }
                if cancel {
                    Then::Close
                } else {
                    Then::Keep
                }
            }
            Dialog::SyncExamples { server } => {
                title(ui, "Sync with Collection Examples");
                let root = self.linked_collection(host, server).map(|c| c.root);
                if let Some(root) = &root {
                    self.ensure_scan(root);
                }
                let ready = root.as_ref().is_none_or(|r| self.scanned(r).is_some());
                ui.label("Mock responses that match collection examples will be overwritten with the latest example data.");
                ui.label(
                    RichText::new("Custom mock responses without a matching example will be kept.")
                        .size(12.)
                        .color(muted()),
                );
                ui.add_space(8.);
                let mut confirm = false;
                let mut cancel = false;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    confirm = primary_button(ui, "Sync", ready);
                    cancel = ui.button("Cancel").clicked();
                    if !ready {
                        ui.spinner();
                    }
                });
                if confirm {
                    let server = server.clone();
                    return if self.sync_examples(host, &server) {
                        Then::Close
                    } else {
                        Then::Keep
                    };
                }
                if cancel {
                    Then::Close
                } else {
                    Then::Keep
                }
            }
            Dialog::CloseResponse => {
                let name = match &self.page {
                    Some(super::pages::Page::Response(p)) => p.saved.name.clone(),
                    _ => return Then::Close,
                };
                ui.horizontal(|ui| {
                    Icon::AlertTriangle.paint(ui, ui.cursor().min + vec2(14., 14.), 26., warning());
                    ui.add_space(32.);
                    ui.label(RichText::new("Hold on..").size(16.).strong());
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label("You have unsaved changes in mock response ");
                    ui.label(RichText::new(&name).strong());
                    ui.label(".");
                });
                ui.add_space(10.);
                let mut choice = None;
                ui.horizontal(|ui| {
                    if danger_button(ui, "Don't Save") {
                        choice = Some(0);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, "Save", true) {
                            choice = Some(2);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(1);
                        }
                    });
                });
                match choice {
                    Some(0) => {
                        self.page = None;
                        self.shown = false;
                        Then::Close
                    }
                    Some(2) => {
                        if self.save_page(host) {
                            self.page = None;
                            self.shown = false;
                        }
                        Then::Close
                    }
                    Some(_) => Then::Close,
                    None => Then::Keep,
                }
            }
        }
    }

    fn server_dialog(&mut self, ui: &mut Ui, host: &Host<'_>, form: &mut ServerForm) -> Then {
        let editing = form.editing.clone();
        title(
            ui,
            if editing.is_some() {
                "Mock Server Settings"
            } else {
                "Create Mock Server"
            },
        );
        label(ui, "Name");
        let input = ui.add(TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY));
        if std::mem::take(&mut form.focus) {
            input.request_focus();
        }
        if input.changed() && form.name_error.is_some() {
            form.name_error = None;
        }
        error_line(ui, &form.name_error);
        label(ui, "Source");
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!host.collections.is_empty(), |ui| {
                ui.radio_value(&mut form.source, SourceType::Collection, "Collection");
            });
            ui.radio_value(&mut form.source, SourceType::Spec, "API Spec");
            ui.radio_value(&mut form.source, SourceType::Manual, "Standalone");
        });
        match form.source {
            SourceType::Collection => {
                label(ui, "Collection");
                if host.collections.is_empty() {
                    ui.label(
                        RichText::new("Open a collection in this workspace to link it here.")
                            .size(11.)
                            .color(muted()),
                    );
                } else {
                    let mut options: Vec<&CollectionRef> = host.collections.iter().collect();
                    options.sort_by(|a, b| routes::locale_cmp(&a.name, &b.name));
                    let shown = form
                        .collection
                        .as_ref()
                        .and_then(|root| options.iter().find(|c| c.root == *root))
                        .map_or("Select a collection".to_owned(), |c| c.name.clone());
                    ComboBox::from_id_salt("mock-server-collection")
                        .width(ui.available_width())
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(form.collection.is_none(), "Select a collection")
                                .clicked()
                            {
                                form.collection = None;
                            }
                            for c in &options {
                                let selected = form.collection.as_ref() == Some(&c.root);
                                if ui.selectable_label(selected, &c.name).clicked() {
                                    form.collection = Some(c.root.clone());
                                    form.collection_error = None;
                                }
                            }
                        });
                }
                error_line(ui, &form.collection_error);
            }
            SourceType::Spec => {
                if let Some(path) = self.browsed_spec() {
                    form.spec = Some(path);
                    form.spec_error = None;
                }
                label(ui, "API Spec");
                let options = spec_options(host.specs, form.spec.as_deref());
                let browsing = self.spec_browse.is_some();
                if options.is_empty() {
                    let pick = ui.add_enabled(
                        !browsing,
                        Button::new(RichText::new("Choose an API spec file…").color(muted()))
                            .min_size(vec2(ui.available_width(), 26.)),
                    );
                    if pick.clicked() {
                        self.browse_spec();
                    }
                    ui.label(RichText::new(BROWSE_HINT).size(11.).color(muted()));
                } else {
                    ui.horizontal(|ui| {
                        let shown = form
                            .spec
                            .as_ref()
                            .and_then(|p| {
                                options.iter().find(|(_, o)| bruno_files::paths::same(o, p))
                            })
                            .map_or("Select an API spec".to_owned(), |(n, _)| n.clone());
                        let combo = ComboBox::from_id_salt("mock-server-spec")
                            .width(ui.available_width() - 84.)
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(form.spec.is_none(), "Select an API spec")
                                    .clicked()
                                {
                                    form.spec = None;
                                }
                                for (name, path) in &options {
                                    let selected = form.spec.as_ref() == Some(path);
                                    if ui.selectable_label(selected, name).clicked() {
                                        form.spec = Some(path.clone());
                                        form.spec_error = None;
                                    }
                                }
                            });
                        if let Some(path) = &form.spec {
                            combo.response.on_hover_text(path.to_string_lossy());
                        }
                        let browse = ui
                            .add_enabled(!browsing, Button::new("Browse"))
                            .on_hover_text(BROWSE_HINT);
                        if browse.clicked() {
                            self.browse_spec();
                        }
                        if browsing {
                            ui.spinner();
                        }
                    });
                }
                error_line(ui, &form.spec_error);
            }
            SourceType::Manual => {
                ui.add_space(4.);
                ui.label(
                    RichText::new("A standalone mock server has no source. Add responses manually from the dashboard.")
                        .size(11.)
                        .color(muted()),
                );
            }
        }
        if editing.is_none() && form.source != SourceType::Manual {
            ui.add_space(4.);
            let text = if form.source == SourceType::Spec {
                "Sync mock responses with API spec"
            } else {
                "Sync mock responses with collection examples"
            };
            ui.checkbox(&mut form.sync, RichText::new(text).strong());
        }
        // Examples to sync, and the spec, are read off the UI thread while
        // the form is open.
        let pending = match (&form.collection, form.sync && editing.is_none()) {
            (Some(root), true) if form.source == SourceType::Collection => {
                self.ensure_scan(root);
                self.scanned(root).is_none()
            }
            _ => false,
        } || match (&form.spec, form.source) {
            (Some(path), SourceType::Spec) => self.spec_now(&path.clone()).is_none(),
            _ => false,
        };
        ui.add_space(4.);
        let caret = if form.advanced { " ▴" } else { " ▾" };
        if ui
            .link(RichText::new(format!("Advanced settings{caret}")).color(blue()))
            .clicked()
        {
            form.advanced = !form.advanced;
        }
        if form.advanced {
            label(ui, "Port");
            let port = ui.add(TextEdit::singleline(&mut form.port).desired_width(f32::INFINITY));
            if port.changed() {
                form.port = delay_input(&form.port);
                form.port_error = None;
            }
            if port.lost_focus() {
                form.port_error = self.port_error(form);
            }
            error_line(ui, &form.port_error);
            label(ui, "Response delay (ms)");
            if ui
                .add(TextEdit::singleline(&mut form.delay).desired_width(f32::INFINITY))
                .changed()
            {
                form.delay = delay_input(&form.delay);
            }
        } else {
            ui.label(
                RichText::new("Bruno will pick the next available port automatically.")
                    .size(11.)
                    .color(muted()),
            );
        }
        ui.add_space(10.);
        let mut confirm = false;
        let mut cancel = false;
        let mut delete = false;
        ui.horizontal(|ui| {
            if editing.is_some()
                && ui
                    .add(Button::new(RichText::new("Delete").color(red())))
                    .clicked()
            {
                delete = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                confirm = primary_button(
                    ui,
                    if editing.is_some() { "Save" } else { "Create" },
                    !pending,
                );
                cancel = ui.button("Cancel").clicked();
                if pending {
                    ui.spinner();
                }
            });
        });
        if delete {
            if let Some(instance) = editing {
                return Then::Replace(Box::new(Dialog::Delete(instance)));
            }
        }
        if cancel {
            return Then::Close;
        }
        if !confirm {
            return Then::Keep;
        }
        if self.submit_server(host, form) {
            Then::Close
        } else {
            Then::Keep
        }
    }

    fn port_error(&self, form: &ServerForm) -> Option<String> {
        if let Some(error) = server::port_range_error(&form.port) {
            return Some(error.into());
        }
        let port: u32 = form.port.parse().unwrap_or(0);
        let own = form.editing.as_ref();
        if own.is_some_and(|i| i.port == port) {
            return None;
        }
        let exclude = own.map(|i| i.uid.as_str());
        self.servers
            .check_port(port, exclude, &self.configured_ports(exclude))
            .err()
            .map(|problem| server::port_message(problem, port))
    }

    pub(crate) fn submit_server(&mut self, host: &Host<'_>, form: &mut ServerForm) -> bool {
        let editing = form.editing.clone();
        let exclude = editing.as_ref().map(|i| i.uid.clone());
        let n = form.name.trim().to_lowercase();
        form.name_error = server_name_error(&form.name).or_else(|| {
            self.instances
                .iter()
                .any(|i| Some(&i.uid) != exclude.as_ref() && i.name.trim().to_lowercase() == n)
                .then(|| "A mock server with this name already exists".into())
        });
        form.collection_error = (form.source == SourceType::Collection
            && form.collection.is_none())
        .then(|| "Collection is required".into());
        form.spec_error = (form.source == SourceType::Spec && form.spec.is_none())
            .then(|| "Select an API spec or browse for one".into());
        let needs_port = form.advanced || editing.is_some();
        if needs_port {
            form.port_error = server::port_range_error(&form.port).map(str::to_owned);
        }
        if form.name_error.is_some()
            || form.collection_error.is_some()
            || form.spec_error.is_some()
            || form.port_error.is_some()
        {
            return false;
        }
        let configured = self.configured_ports(exclude.as_deref());
        let mut port: u32 = form.port.parse().unwrap_or(DEFAULT_PORT);
        let unchanged = editing.as_ref().is_some_and(|i| i.port == port);
        if editing.is_none() && !form.advanced {
            port = self
                .servers
                .suggest_port(suggest_local(&configured), &configured)
                .unwrap_or(DEFAULT_PORT);
        } else if !unchanged {
            if let Err(problem) = self
                .servers
                .check_port(port, exclude.as_deref(), &configured)
            {
                form.port_error = Some(server::port_message(problem, port));
                return false;
            }
        }
        let collection = match form.source {
            SourceType::Collection => {
                let linked = form
                    .collection
                    .as_ref()
                    .and_then(|root| host.collections.iter().find(|c| c.root == *root));
                match linked {
                    Some(c) => Some(c.clone()),
                    None => {
                        form.collection_error = Some("Selected collection is not available".into());
                        return false;
                    }
                }
            }
            _ => None,
        };
        // A spec must read as one (loadMockResponsesFromSpec), off the UI
        // thread first.
        let spec = match (&form.spec, form.source) {
            (Some(path), SourceType::Spec) => match self.spec_now(&path.clone()) {
                None => return false,
                Some(Err(e)) => {
                    self.forget_spec(&path.clone());
                    form.spec_error = Some(e);
                    return false;
                }
                Some(Ok(spec)) => Some((path.clone(), spec)),
            },
            _ => None,
        };
        // The examples to sync are read off the UI thread first.
        let examples = match (&collection, editing.is_none() && form.sync) {
            (Some(c), true) => match self.examples_now(&c.root) {
                Some(found) => Some(found),
                None => return false,
            },
            _ => None,
        };
        let input = InstanceInput {
            uid: exclude.clone(),
            name: form.name.trim().into(),
            port,
            source_type: form.source,
            collection_path: collection
                .as_ref()
                .map(|c| c.root.to_string_lossy().into_owned()),
            spec_path: spec
                .as_ref()
                .map(|(path, _)| path.to_string_lossy().into_owned()),
            global_delay: form.delay.parse().unwrap_or(0),
        };
        let saved = match self.save_instance(host, &input) {
            Ok(saved) => saved,
            Err(_) => {
                self.toast(Kind::Error, "Failed to save mock server");
                return false;
            }
        };
        let mut sync_error = None;
        if let (Some((path, spec)), true) = (&spec, editing.is_none() && form.sync) {
            // generateMockResponsesFromSpec, generated off the UI thread;
            // appendMockResponses keeps the first response of a route.
            match &spec.routes {
                Ok(next) if !next.is_empty() => {
                    let appended = routes::append(&[], next.clone());
                    if let Err(e) = self.store.set_routes(host.workspace, &saved.uid, appended) {
                        sync_error = Some(e.to_string());
                    }
                    self.load(host.workspace);
                }
                Ok(_) => {}
                Err(e) => sync_error = Some(e.clone()),
            }
            self.forget_spec(path);
        }
        if editing.is_none() && form.sync {
            if let Some(entries) = examples {
                if !entries.is_empty() {
                    let next: Vec<HttpRoute> = entries
                        .iter()
                        .map(|e| routes::from_example(&e.example, Some(&e.path), Some(&e.request)))
                        .collect();
                    let merged = routes::merge(&[], next, false);
                    if let Err(e) = self.store.set_routes(host.workspace, &saved.uid, merged) {
                        sync_error = Some(e.to_string());
                    }
                    self.load(host.workspace);
                }
            }
        }
        if editing.is_none() {
            self.open_dashboard(&saved.uid);
        }
        match sync_error {
            Some(e) => self.toast(Kind::Error, e),
            None => self.toast(
                Kind::Success,
                if editing.is_some() {
                    "Mock server settings saved"
                } else {
                    "Mock server created"
                },
            ),
        }
        true
    }

    fn create_response_dialog(
        &mut self,
        ui: &mut Ui,
        host: &Host<'_>,
        form: &mut ResponseForm,
    ) -> Then {
        title(ui, "Create Mock Response");
        if let Some(root) = form.examples_from.clone() {
            match self.scanned(&root) {
                Some(found) => {
                    form.examples = found;
                    form.examples_from = None;
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Reading collection examples…")
                                .size(12.)
                                .color(muted()),
                        );
                    });
                }
            }
        }
        let linked = form
            .selected
            .filter(|_| form.use_example)
            .and_then(|i| form.examples.get(i))
            .cloned();
        label(ui, "Name");
        let mut name = if form.name.is_empty() {
            linked
                .as_ref()
                .map(|e| e.example.name.clone())
                .unwrap_or_default()
        } else {
            form.name.clone()
        };
        let input = ui.add(TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        if std::mem::take(&mut form.focus) {
            input.request_focus();
        }
        if input.changed() {
            form.name = name.clone();
            form.submit_error = None;
        }
        let trimmed = name.trim().to_owned();
        let taken = self
            .routes_of(&form.server)
            .iter()
            .any(|r| r.name().trim().to_lowercase() == trimmed.to_lowercase());
        let input_error = if trimmed.is_empty() {
            None
        } else {
            response_name_error(&trimmed)
                .or_else(|| taken.then(|| "A mock response with this name already exists".into()))
        };
        error_line(
            ui,
            &input_error.clone().or_else(|| form.submit_error.clone()),
        );
        label(ui, "Description");
        ui.add(
            TextEdit::multiline(&mut form.description)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        let description = description_error(&form.description);
        error_line(ui, &description);
        let status = linked
            .as_ref()
            .and_then(|e| e.example.status_code())
            .map_or(form.status, i64::from);
        let body_type = linked
            .as_ref()
            .and_then(|e| {
                e.example
                    .response
                    .as_ref()?
                    .body
                    .as_ref()
                    .map(|b| b.kind.clone())
            })
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| form.body_type.clone());
        ui.columns(2, |cols| {
            label(&mut cols[0], "Status Code");
            cols[0].add_enabled_ui(linked.is_none(), |ui| {
                let shown = format!(
                    "{status} {}",
                    crate::response::format::status_phrase(status as u16).unwrap_or("")
                );
                ComboBox::from_id_salt("mock-response-status")
                    .width(ui.available_width())
                    .selected_text(shown.trim_end().to_owned())
                    .show_ui(ui, |ui| {
                        for code in 100u16..600 {
                            if let Some(phrase) = crate::response::format::status_phrase(code) {
                                if ui
                                    .selectable_label(
                                        i64::from(code) == status,
                                        format!("{code} {phrase}"),
                                    )
                                    .clicked()
                                {
                                    form.status = i64::from(code);
                                }
                            }
                        }
                    });
            });
            label(&mut cols[1], "Body Type");
            cols[1].add_enabled_ui(linked.is_none(), |ui| {
                let types = [
                    ("json", "JSON"),
                    ("text", "Text"),
                    ("xml", "XML"),
                    ("html", "HTML"),
                ];
                let shown = types
                    .iter()
                    .find(|(v, _)| *v == body_type)
                    .map_or(body_type.clone(), |(_, l)| (*l).to_owned());
                ComboBox::from_id_salt("mock-response-body-type")
                    .width(ui.available_width())
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (value, text) in types {
                            if ui.selectable_label(body_type == value, text).clicked() {
                                form.body_type = value.into();
                            }
                        }
                    });
            });
        });
        if !form.examples.is_empty() {
            ui.add_space(4.);
            if ui
                .checkbox(
                    &mut form.use_example,
                    RichText::new("Copy from a collection example").strong(),
                )
                .changed()
            {
                form.example_error = None;
                if !form.use_example {
                    form.selected = None;
                }
            }
            ui.label(
                RichText::new("Reuses the example's request, status code and body instead of starting from an empty response.")
                    .size(11.)
                    .color(muted()),
            );
            if form.use_example {
                let shown = form
                    .selected
                    .and_then(|i| form.examples.get(i))
                    .map_or("Select an example".to_owned(), |e| {
                        format!("{} ({})", e.example.name, e.request_name)
                    });
                ComboBox::from_id_salt("mock-response-example")
                    .width(ui.available_width())
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(form.selected.is_none(), "Select an example")
                            .clicked()
                        {
                            form.selected = None;
                        }
                        for (i, e) in form.examples.iter().enumerate() {
                            if ui
                                .selectable_label(
                                    form.selected == Some(i),
                                    format!("{} ({})", e.example.name, e.request_name),
                                )
                                .clicked()
                            {
                                form.selected = Some(i);
                                form.example_error = None;
                            }
                        }
                    });
                error_line(ui, &form.example_error);
            }
        }
        ui.add_space(8.);
        let enabled = !trimmed.is_empty() && input_error.is_none() && description.is_none();
        let mut confirm = false;
        let mut cancel = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            confirm = primary_button(ui, "Create", enabled);
            cancel = ui.button("Cancel").clicked();
        });
        if cancel {
            return Then::Close;
        }
        if !confirm {
            return Then::Keep;
        }
        if let Some(error) = response_name_error(&trimmed) {
            form.submit_error = Some(error);
            return Then::Keep;
        }
        if form.use_example && form.selected.is_none() {
            form.example_error = Some("Select a collection example".into());
            return Then::Keep;
        }
        let mut submitted = form.clone();
        submitted.name = trimmed;
        submitted.status = status;
        submitted.body_type = body_type;
        match self.create_response(host, &submitted) {
            Ok(()) => Then::Close,
            Err(_) => Then::Keep,
        }
    }
}
