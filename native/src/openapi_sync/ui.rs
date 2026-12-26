//! The OpenAPI sync tab (Bruno's OpenAPISyncTab) and the read-only spec
//! tab (OpenAPISpecTab), with their modals, and the polling behind the
//! header's update indicator. Everything that reads or writes runs on a
//! worker thread; results come back over a channel.
use super::engine::{self, Apply, Categories, Drift, Endpoint, EndpointDiff, Mode, SpecDrift};
use super::store::{self, Specs, SyncConfig};
use super::textdiff::{self, Kind as LineKind, TextDiff};
use crate::theme::*;
use crate::toast::{self, Kind};
use eframe::egui::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub const FEATURES: [&str; 4] = [
    "Detect new, modified, and removed endpoints",
    "Track local changes against the spec",
    "Sync collection with a single click",
    "Your tests, assertions, and scripts are preserved during sync",
];

const RESET_OUTCOME: &str = "Fields you added are removed and fields you deleted come back. Your values are kept unless their auth mode, body mode or type differs from the spec.";
const INVALID_SPEC: &str = "The selected spec is not a valid OpenAPI 3.x specification";
const FILE_PARSE_ERROR: &str = "Failed to parse the file – ensure it is valid JSON or YAML";
const INVALID_URL_SPEC: &str = "The URL does not point to a valid OpenAPI 3.x specification";

/// An API spec of the workspace (workspace.yml `specs`).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceSpec {
    pub name: String,
    pub pathname: PathBuf,
    /// Why it cannot be picked (`getOpenApiSpecError`), if it cannot.
    pub error: Option<String>,
}

impl WorkspaceSpec {
    /// `getSpecLabel`.
    pub fn label(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        self.pathname.file_name().map_or_else(
            || self.pathname.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

/// `getOpenApiSpecError` of the spec picker.
pub fn spec_error(spec: &Value) -> Option<&'static str> {
    if !crate::transfer::openapi::is_openapi(spec) {
        return Some(INVALID_SPEC);
    }
    if crate::transfer::js::truthy(&spec["swagger"]) {
        return Some("Swagger 2.0 is not supported. Please convert your spec to OpenAPI 3.x.");
    }
    let ok = spec["openapi"]
        .as_str()
        .is_some_and(|s| s.starts_with("3."))
        && spec["paths"].is_object();
    (!ok).then_some(INVALID_SPEC)
}

/// A picked spec file's error, read as Bruno's picker reads it.
pub fn file_error(path: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return Some(e.to_string()),
    };
    match crate::transfer::detect::parse_text(&text) {
        Ok(v) if v.is_object() => spec_error(&v).map(str::to_owned),
        _ => Some(FILE_PARSE_ERROR.into()),
    }
}

/// The API specs listed in a workspace's workspace.yml, each read to see
/// whether it can be synced from.
pub fn workspace_specs(workspace: &Path) -> Vec<WorkspaceSpec> {
    let Ok(text) = std::fs::read_to_string(workspace.join("workspace.yml")) else {
        return vec![];
    };
    let Ok(doc) = serde_yaml_ng::from_str::<Value>(&text) else {
        return vec![];
    };
    crate::transfer::js::items(&doc["specs"])
        .into_iter()
        .filter_map(|s| {
            let name = s["name"].as_str()?.trim().to_owned();
            let path = s["path"].as_str()?.trim().replace('\\', "/");
            if name.is_empty() || path.is_empty() {
                return None;
            }
            let pathname = if Path::new(&path).is_absolute() {
                PathBuf::from(&path)
            } else {
                workspace.join(&path)
            };
            let error = file_error(&pathname);
            Some(WorkspaceSpec {
                name,
                pathname,
                error,
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SourceMode {
    #[default]
    Workspace,
    Url,
    File,
}

impl SourceMode {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Workspace, "Workspace"),
        (Self::Url, "URL"),
        (Self::File, "File"),
    ];

    pub fn hint(self) -> &'static str {
        match self {
            Self::Workspace => "Select the spec from the active workspace",
            Self::Url => "Supports OpenAPI 3.x specifications in JSON or YAML format",
            Self::File => "Select a local OpenAPI/Swagger JSON or YAML file",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Workspace => 0,
            Self::Url => 1,
            Self::File => 2,
        }
    }
}

/// `isSpecSourceReady`.
pub fn source_ready(mode: SourceMode, value: &str, specs: &[WorkspaceSpec]) -> bool {
    let v = value.trim();
    match mode {
        SourceMode::Url => store::is_http_url(v),
        SourceMode::Workspace => find_spec(specs, v).is_some(),
        SourceMode::File => !v.is_empty(),
    }
}

fn find_spec<'a>(specs: &'a [WorkspaceSpec], path: &str) -> Option<&'a WorkspaceSpec> {
    if path.is_empty() {
        return None;
    }
    let key = |p: &Path| {
        let text = p.to_string_lossy().replace('\\', "/");
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    specs
        .iter()
        .find(|s| key(&s.pathname) == key(Path::new(path)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Overview,
    CollectionChanges,
    SpecUpdates,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    KeepMine,
    Accept,
}

/// A collection change awaiting its confirmation (useEndpointActions).
#[derive(Clone, Debug, PartialEq)]
pub enum ActionKind {
    Reset(Endpoint),
    ResetAll,
    Delete(Endpoint),
    DeleteAll,
    RevertAll,
    Restore(Endpoint),
    RestoreAll,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub kind: ActionKind,
    pub title: String,
    pub message: String,
}

/// A group of the Confirm Sync modal.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub label: &'static str,
    pub kind: &'static str,
    pub endpoints: Vec<Endpoint>,
    pub expanded: bool,
}

/// The Connection Settings form.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub mode: SourceMode,
    pub sources: [String; 3],
    pub auto_check: bool,
    pub interval: u64,
    pub saving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Modal {
    Settings(Settings),
    Disconnect,
    Action(Pending),
    ConfirmSync(Vec<Group>),
    SpecDiff { current: usize },
}

/// One endpoint row's diff preview.
#[derive(Clone, Debug, Default)]
pub struct RowDiff {
    request: u64,
    pub loading: bool,
    pub diff: Option<EndpointDiff>,
    pub error: Option<String>,
}

/// What the app does for the tab.
#[derive(Clone, Debug, PartialEq)]
pub enum Outbound {
    /// Open this request file in its tab.
    OpenRequest(PathBuf),
    /// Open the read-only spec tab.
    ViewSpec,
    /// The spec tab shows a spec that is gone.
    CloseSpecTab,
    /// Files of the collection changed.
    Rescan,
    /// The header's update indicator.
    Updates {
        has_updates: bool,
        error: Option<String>,
    },
    /// The sync settings changed.
    ConfigChanged,
}

/// What the tab reads from the app each frame.
pub struct Host<'a> {
    pub runtime: &'a tokio::runtime::Runtime,
    pub collection_name: &'a str,
    /// Requests in the collection (getTotalRequestCountInCollection).
    pub request_count: usize,
    pub workspace_specs: &'a [WorkspaceSpec],
}

/// A check's results: the spec against the last synced one, then the
/// collection against the new spec and against the last synced one.
struct Checked {
    spec: SpecDrift,
    remote: Option<Result<Drift, String>>,
    local: Option<Drift>,
}

type Outcome<T> = std::result::Result<T, String>;

enum Done {
    Config(Option<SyncConfig>),
    Checked(u64, Box<Outcome<Checked>>),
    /// The source has not been confirmed on this machine yet.
    NeedsConsent(u64, String),
    Connected(Outcome<Option<Box<SpecDrift>>>),
    Disconnected(Outcome<()>),
    Saved(Outcome<String>),
    Action {
        ok: String,
        error: String,
        result: Outcome<engine::Warnings>,
    },
    Synced(Mode, Outcome<engine::Warnings>),
    Drifts(Option<Drift>, Option<Drift>),
    Row(String, u64, Outcome<EndpointDiff>),
}

/// Bruno's OpenAPI tab of one collection.
pub struct SyncTab {
    pub root: PathBuf,
    specs: Option<Specs>,
    pub config: Option<SyncConfig>,
    pub config_loaded: bool,
    pub source: String,
    pub connect_mode: SourceMode,
    pub loading: bool,
    pub drift_loading: bool,
    pub syncing: bool,
    pub error: Option<String>,
    pub file_not_found: bool,
    pub spec_drift: Option<Arc<SpecDrift>>,
    pub collection_drift: Option<Arc<Drift>>,
    pub remote_drift: Option<Arc<Drift>>,
    /// The stored spec's title, version and endpoint count.
    pub stored_meta: Option<(Option<String>, Option<String>, Option<usize>)>,
    pub view: View,
    pub expanded_sections: HashMap<&'static str, bool>,
    pub expanded_rows: HashSet<String>,
    pub decisions: HashMap<String, Decision>,
    pub preserve: bool,
    pub modal: Option<Modal>,
    pub rows: HashMap<String, RowDiff>,
    count_at_fetch: Option<usize>,
    check_seq: u64,
    row_seq: u64,
    checked_once: bool,
    /// A source from the collection that waits for the user's go-ahead
    /// before it is fetched (D-consent).
    pub consent: Option<String>,
    /// What the last sync or action could not do as asked.
    pub warnings: Vec<String>,
    /// Set by the app each frame: a request of the collection has unsaved
    /// edits, so the sync's writes wait (as Git's do).
    pub drafts: bool,
    /// A message to show once as a toast.
    notice: Option<String>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    outbound: Vec<Outbound>,
    busy: usize,
}

/// Why a sync's write waits.
pub const DRAFTS_BLOCK: &str =
    "Save or discard the unsaved requests of this collection before syncing";

fn err_text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The source as the collection now stores it (a local file relative to
/// the collection) is the same choice as the one just made.
fn confirm_stored(specs: &Specs, root: &Path) {
    if let Some(stored) = store::Config::load(root).ok().and_then(|c| c.sync()) {
        let _ = specs.confirm(root, &stored.source_url, store::Consent::Chosen);
    }
}

impl SyncTab {
    pub fn new(root: PathBuf, specs: Option<Specs>) -> Self {
        let (tx, rx) = channel();
        let mut tab = Self {
            root,
            specs,
            config: None,
            config_loaded: false,
            source: String::new(),
            connect_mode: SourceMode::Workspace,
            loading: false,
            drift_loading: false,
            syncing: false,
            error: None,
            file_not_found: false,
            spec_drift: None,
            collection_drift: None,
            remote_drift: None,
            stored_meta: None,
            view: View::Overview,
            expanded_sections: HashMap::new(),
            expanded_rows: HashSet::new(),
            decisions: HashMap::new(),
            preserve: true,
            modal: None,
            rows: HashMap::new(),
            count_at_fetch: None,
            check_seq: 0,
            row_seq: 0,
            checked_once: false,
            consent: None,
            warnings: vec![],
            drafts: false,
            notice: None,
            tx,
            rx,
            outbound: vec![],
            busy: 0,
        };
        tab.reload_config();
        tab
    }

    /// Whether a job is still running (tests wait on it).
    pub fn busy(&self) -> bool {
        self.busy > 0
    }

    pub fn take_outbound(&mut self) -> Vec<Outbound> {
        std::mem::take(&mut self.outbound)
    }

    pub fn is_configured(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| !c.source_url.is_empty())
    }

    fn specs(&self) -> Specs {
        self.specs.clone().unwrap_or_else(|| {
            // Without an app folder nothing is stored; reads find nothing.
            Specs::new(std::env::temp_dir().join("bruno-native-no-specs"))
        })
    }

    fn spawn(&mut self, job: impl FnOnce() -> Done + Send + 'static) {
        let tx = self.tx.clone();
        self.busy += 1;
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }

    pub fn reload_config(&mut self) {
        let root = self.root.clone();
        self.spawn(move || Done::Config(store::Config::load(&root).ok().and_then(|c| c.sync())));
    }

    /// `checkForUpdates`.
    pub fn check(&mut self, runtime: &tokio::runtime::Runtime, source_override: Option<String>) {
        let source = source_override
            .unwrap_or_else(|| self.source.clone())
            .trim()
            .to_owned();
        if source.is_empty() {
            self.error = Some("Please enter a URL or select a file".into());
            return;
        }
        self.loading = true;
        self.error = None;
        self.file_not_found = false;
        self.consent = None;
        self.check_seq += 1;
        let seq = self.check_seq;
        let (specs, root, rt) = (self.specs(), self.root.clone(), runtime.handle().clone());
        self.spawn(move || {
            // A source the collection names is fetched only once the user
            // has confirmed it on this machine; a local file outside the
            // collection is refused by the fetch itself.
            if specs.consent(&root, &source).is_none()
                && (store::is_http_url(&source)
                    || engine::local_spec(&specs, &root, &source).is_ok())
            {
                return Done::NeedsConsent(seq, source);
            }
            let result = (|| -> anyhow::Result<Checked> {
                let spec = engine::compare(&rt, &specs, &root, &source)?;
                if spec.file_not_found {
                    return Ok(Checked {
                        spec,
                        remote: None,
                        local: None,
                    });
                }
                let remote = spec
                    .new_spec
                    .as_ref()
                    .map(|s| engine::collection_drift(&specs, &root, Some(s)).map_err(err_text));
                let local = if spec.stored_spec_missing {
                    None
                } else {
                    engine::collection_drift(&specs, &root, None).ok()
                };
                Ok(Checked {
                    spec,
                    remote,
                    local,
                })
            })();
            Done::Checked(seq, Box::new(result.map_err(err_text)))
        });
    }

    fn reload_drift(&mut self) {
        let (specs, root) = (self.specs(), self.root.clone());
        let new_spec = self.spec_drift.as_ref().and_then(|d| d.new_spec.clone());
        self.drift_loading = true;
        self.spawn(move || {
            let local = engine::collection_drift(&specs, &root, None).ok();
            let remote =
                new_spec.and_then(|s| engine::collection_drift(&specs, &root, Some(&s)).ok());
            Done::Drifts(local, remote)
        });
    }

    /// The user allows the collection's source on this machine: record it
    /// (in the app's folder, not the collection) and check.
    pub fn allow_source(&mut self, runtime: &tokio::runtime::Runtime) {
        let Some(source) = self.consent.take() else {
            return;
        };
        let (specs, root) = (self.specs(), self.root.clone());
        if let Err(e) = specs.confirm(&root, &source, store::Consent::Allowed) {
            self.error = Some(err_text(e));
            return;
        }
        self.outbound.push(Outbound::ConfigChanged);
        self.check(runtime, Some(source));
    }

    /// `handleConnect`: validate, save the settings, and store the spec at
    /// once when the collection already matches it.
    pub fn connect(&mut self, runtime: &tokio::runtime::Runtime) {
        let source = self.source.trim().to_owned();
        if source.is_empty() {
            self.error = Some("Please enter a URL or select a file".into());
            return;
        }
        self.loading = true;
        self.error = None;
        self.file_not_found = false;
        let (specs, root, rt) = (self.specs(), self.root.clone(), runtime.handle().clone());
        self.spawn(move || {
            let result = (|| -> Outcome<Option<Box<SpecDrift>>> {
                // Typed or picked here: the user's own choice.
                specs
                    .confirm(&root, &source, store::Consent::Chosen)
                    .map_err(err_text)?;
                if store::is_http_url(&source)
                    && engine::fetch_valid(&rt, &specs, &root, &source).is_err()
                {
                    return Err(INVALID_URL_SPEC.into());
                }
                let spec = engine::compare(&rt, &specs, &root, &source).map_err(err_text)?;
                if !spec.is_valid {
                    return Ok(Some(Box::new(spec)));
                }
                let config = json!({
                    "sourceUrl": source,
                    "groupBy": "tags",
                    "authPlacement": store::DEFAULT_AUTH_PLACEMENT,
                    "requestNameSource": store::DEFAULT_REQUEST_NAME_SOURCE,
                    "autoCheck": true,
                    "autoCheckInterval": 5
                });
                store::update_config(&root, config.as_object().expect("object"))
                    .map_err(err_text)?;
                confirm_stored(&specs, &root);
                if let Some(new_spec) = &spec.new_spec {
                    if let Ok(d) = engine::collection_drift(&specs, &root, Some(new_spec)) {
                        if d.missing.is_empty() && d.modified.is_empty() && d.local_only.is_empty()
                        {
                            let content = spec
                                .new_spec_content
                                .clone()
                                .unwrap_or_else(|| super::merge::js_json(new_spec, 2));
                            engine::save_spec(&specs, &root, &content).map_err(err_text)?;
                        }
                    }
                }
                Ok(None)
            })();
            Done::Connected(result)
        });
    }

    /// `handleDisconnect`.
    pub fn disconnect(&mut self) {
        let (specs, root) = (self.specs(), self.root.clone());
        self.spawn(move || {
            Done::Disconnected(engine::disconnect(&specs, &root, true).map_err(err_text))
        });
    }

    /// `handleSaveSettings`.
    pub fn save_settings(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        source: String,
        auto_check: bool,
        interval: u64,
    ) {
        let changed = self.config.as_ref().map(|c| c.source_url.as_str()) != Some(source.as_str());
        let (specs, root, rt) = (self.specs(), self.root.clone(), runtime.handle().clone());
        if let Some(Modal::Settings(s)) = &mut self.modal {
            s.saving = true;
        }
        self.spawn(move || {
            // Saved here: the user's own choice.
            if specs
                .confirm(&root, &source, store::Consent::Chosen)
                .is_err()
            {
                return Done::Saved(Err("Failed to save settings".into()));
            }
            if changed
                && store::is_http_url(&source)
                && engine::fetch_valid(&rt, &specs, &root, &source).is_err()
            {
                return Done::Saved(Err(INVALID_URL_SPEC.into()));
            }
            let config = json!({"sourceUrl": source, "autoCheck": auto_check, "autoCheckInterval": interval});
            match store::update_config(&root, config.as_object().expect("object")) {
                Ok(()) => {
                    confirm_stored(&specs, &root);
                    Done::Saved(Ok(source))
                }
                Err(_) => Done::Saved(Err("Failed to save settings".into())),
            }
        });
    }

    /// The message waiting to be shown (tests).
    #[cfg(test)]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Whether a write must wait: an open request of the collection has
    /// unsaved edits the write could put out of step with its file.
    fn blocked_by_drafts(&mut self) -> bool {
        if self.drafts {
            self.modal = None;
            self.notice = Some(DRAFTS_BLOCK.into());
        }
        self.drafts
    }

    fn run_action(&mut self, kind: ActionKind) {
        if self.blocked_by_drafts() {
            return;
        }
        let drift = self.collection_drift.clone().unwrap_or_default();
        let (specs, root) = (self.specs(), self.root.clone());
        let ep = |e: &Endpoint| format!("{} {}", e.method, e.path);
        let (ok, error): (String, &str) = match &kind {
            ActionKind::Reset(e) => (
                format!("Reset {} to spec", ep(e)),
                "Failed to reset endpoint",
            ),
            ActionKind::ResetAll => (
                format!("Reset {} endpoints to spec", drift.modified.len()),
                "Failed to reset endpoints",
            ),
            ActionKind::Delete(e) => (format!("Deleted {}", ep(e)), "Failed to delete endpoint"),
            ActionKind::DeleteAll => (
                format!("Deleted {} local-only endpoints", drift.local_only.len()),
                "Failed to delete endpoints",
            ),
            ActionKind::RevertAll => (
                "All changes discarded successfully".into(),
                "Failed to discard changes",
            ),
            ActionKind::Restore(e) => (
                format!("Added {} to collection", ep(e)),
                "Failed to add endpoint",
            ),
            ActionKind::RestoreAll => (
                format!("Added {} endpoints to collection", drift.missing.len()),
                "Failed to add endpoints",
            ),
        };
        let error = error.to_owned();
        self.spawn(move || {
            let result = (|| -> anyhow::Result<engine::Warnings> {
                match kind {
                    ActionKind::Reset(e) => {
                        engine::reset_endpoints(&specs, &root, &[e], false).map(|r| r.1)
                    }
                    ActionKind::ResetAll => {
                        engine::reset_endpoints(&specs, &root, &drift.modified, false).map(|r| r.1)
                    }
                    ActionKind::Delete(e) => engine::delete_endpoints(&root, &[e]).map(|_| vec![]),
                    ActionKind::DeleteAll => {
                        engine::delete_endpoints(&root, &drift.local_only).map(|_| vec![])
                    }
                    ActionKind::Restore(e) => {
                        engine::add_missing(&specs, &root, &[e]).map(|_| vec![])
                    }
                    ActionKind::RestoreAll => {
                        engine::add_missing(&specs, &root, &drift.missing).map(|_| vec![])
                    }
                    ActionKind::RevertAll => {
                        let mut warnings = vec![];
                        if !drift.modified.is_empty() {
                            warnings =
                                engine::reset_endpoints(&specs, &root, &drift.modified, true)?.1;
                        }
                        if !drift.missing.is_empty() {
                            engine::add_missing(&specs, &root, &drift.missing)?;
                        }
                        if !drift.local_only.is_empty() {
                            engine::delete_endpoints(&root, &drift.local_only)?;
                        }
                        Ok(warnings)
                    }
                }
            })();
            Done::Action {
                ok,
                error,
                result: result.map_err(err_text),
            }
        });
    }

    fn perform_sync(&mut self, apply: Apply) {
        if self.blocked_by_drafts() {
            return;
        }
        self.modal = None;
        self.syncing = true;
        self.error = None;
        let mode = apply.mode;
        let (specs, root) = (self.specs(), self.root.clone());
        self.spawn(move || {
            Done::Synced(mode, engine::apply(&specs, &root, &apply).map_err(err_text))
        });
    }

    fn load_row(&mut self, key: &str, endpoint: &Endpoint, reset_to_spec: bool) {
        self.row_seq += 1;
        let request = self.row_seq;
        let row = self.rows.entry(key.to_owned()).or_default();
        row.request = request;
        row.loading = true;
        row.error = None;
        let (specs, root) = (self.specs(), self.root.clone());
        let new_spec = self.spec_drift.as_ref().and_then(|d| d.new_spec.clone());
        let (endpoint, preserve, key) = (endpoint.clone(), self.preserve, key.to_owned());
        self.spawn(move || {
            let result = engine::endpoint_diff(
                &specs,
                &root,
                &endpoint,
                new_spec.as_ref(),
                preserve,
                reset_to_spec,
            )
            .map_err(err_text);
            Done::Row(key, request, result)
        });
    }

    /// Take the workers' results.
    pub fn poll(&mut self, ctx: &Context, runtime: &tokio::runtime::Runtime) {
        if let Some(text) = self.notice.take() {
            toast::post(ctx, Kind::Error, text);
        }
        if self.busy > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        while let Ok(done) = self.rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            ctx.request_repaint();
            self.handle(done, ctx, runtime);
        }
    }

    fn handle(&mut self, done: Done, ctx: &Context, runtime: &tokio::runtime::Runtime) {
        match done {
            Done::Config(config) => {
                self.config = config;
                self.config_loaded = true;
                if let Some(c) = &self.config {
                    self.source = c.source_url.clone();
                }
                // The tab checks as soon as it is configured.
                if self.is_configured() && !self.checked_once && !self.loading {
                    self.checked_once = true;
                    self.check(runtime, None);
                }
            }
            Done::NeedsConsent(seq, source) => {
                if seq != self.check_seq {
                    return;
                }
                self.loading = false;
                self.consent = Some(source);
            }
            Done::Checked(seq, result) => {
                if seq != self.check_seq {
                    return;
                }
                self.loading = false;
                match *result {
                    Err(e) => {
                        self.error = Some(e.clone());
                        self.outbound.push(Outbound::Updates {
                            has_updates: false,
                            error: Some(e),
                        });
                    }
                    Ok(c) if c.spec.file_not_found => {
                        self.file_not_found = true;
                        self.error = c.spec.error.clone();
                    }
                    Ok(c) => self.checked(c),
                }
            }
            Done::Connected(result) => {
                self.loading = false;
                match result {
                    Ok(Some(invalid)) => {
                        self.error = invalid.error.clone();
                        self.spec_drift = Some(Arc::new(*invalid));
                    }
                    Ok(None) => {
                        toast::post(ctx, Kind::Success, "OpenAPI sync connected");
                        self.outbound.push(Outbound::ConfigChanged);
                        self.outbound.push(Outbound::Rescan);
                        self.reload_config();
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Done::Disconnected(result) => match result {
                Ok(()) => {
                    self.source.clear();
                    self.config = None;
                    self.spec_drift = None;
                    self.collection_drift = None;
                    self.remote_drift = None;
                    self.stored_meta = None;
                    self.decisions.clear();
                    self.rows.clear();
                    self.expanded_rows.clear();
                    self.expanded_sections.clear();
                    self.view = View::Overview;
                    self.checked_once = false;
                    self.error = None;
                    self.outbound.push(Outbound::CloseSpecTab);
                    self.outbound.push(Outbound::Updates {
                        has_updates: false,
                        error: None,
                    });
                    self.outbound.push(Outbound::ConfigChanged);
                    toast::post(ctx, Kind::Success, "OpenAPI sync disconnected");
                }
                Err(_) => toast::post(ctx, Kind::Error, "Failed to disconnect sync"),
            },
            Done::Saved(result) => match result {
                Ok(source) => {
                    self.modal = None;
                    self.source = source.clone();
                    self.file_not_found = false;
                    toast::post(ctx, Kind::Success, "Settings saved");
                    self.outbound.push(Outbound::ConfigChanged);
                    self.reload_config();
                    self.check(runtime, Some(source));
                }
                Err(message) => {
                    if let Some(Modal::Settings(s)) = &mut self.modal {
                        s.saving = false;
                    }
                    toast::post(ctx, Kind::Error, message);
                }
            },
            Done::Action { ok, error, result } => {
                match result {
                    Ok(warnings) => {
                        toast::post(ctx, Kind::Success, ok);
                        self.warn(ctx, warnings);
                    }
                    Err(_) => toast::post(ctx, Kind::Error, error),
                }
                self.outbound.push(Outbound::Rescan);
                self.rows.clear();
                self.reload_drift();
            }
            Done::Synced(mode, result) => {
                self.syncing = false;
                match result {
                    Ok(warnings) => {
                        self.warn(ctx, warnings);
                        self.outbound.push(Outbound::Updates {
                            has_updates: false,
                            error: None,
                        });
                        toast::post(
                            ctx,
                            Kind::Success,
                            match mode {
                                Mode::SpecOnly => "Spec updated successfully",
                                Mode::Reset => "Collection reset to spec successfully",
                                Mode::Sync => "Collection synced successfully",
                            },
                        );
                        self.outbound.push(Outbound::Rescan);
                        self.outbound.push(Outbound::ConfigChanged);
                        self.reload_config();
                        self.check(runtime, None);
                    }
                    Err(e) => {
                        self.error = Some(if e.is_empty() {
                            "Failed to sync collection".into()
                        } else {
                            e
                        })
                    }
                }
            }
            Done::Drifts(local, remote) => {
                self.drift_loading = false;
                if let Some(l) = local {
                    self.collection_drift = Some(Arc::new(l));
                }
                if let Some(r) = remote {
                    self.remote_drift = Some(Arc::new(r));
                }
                self.count_at_fetch = None;
            }
            Done::Row(key, request, result) => {
                if let Some(row) = self.rows.get_mut(&key) {
                    if row.request == request {
                        row.loading = false;
                        match result {
                            Ok(d) => {
                                row.diff = Some(d);
                                row.error = None;
                            }
                            Err(e) => row.error = Some(e),
                        }
                    }
                }
            }
        }
    }

    /// What a write could not do as asked, kept on the tab and told once.
    fn warn(&mut self, ctx: &Context, warnings: engine::Warnings) {
        if !warnings.is_empty() {
            toast::post(
                ctx,
                Kind::Info,
                format!("Some files need attention: {}", warnings.join("; ")),
            );
        }
        self.warnings = warnings;
    }

    fn checked(&mut self, c: Checked) {
        let spec = c.spec;
        let info = |k: &str| {
            spec.stored_spec.as_ref().and_then(|s| {
                s["info"][k]
                    .as_str()
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
            })
        };
        self.stored_meta = Some((
            info("title"),
            info("version"),
            spec.stored_spec.as_ref().and_then(engine::count_endpoints),
        ));
        self.outbound.push(Outbound::Updates {
            has_updates: spec.is_valid && spec.has_changes,
            error: (!spec.is_valid).then(|| spec.error.clone().unwrap_or_default()),
        });
        match c.remote {
            Some(Ok(r)) => self.remote_drift = Some(Arc::new(r)),
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
        if !spec.stored_spec_missing {
            self.collection_drift = c.local.map(Arc::new);
            self.count_at_fetch = None;
        }
        self.spec_drift = Some(Arc::new(spec));
        self.decisions.clear();
        self.rows.clear();
    }

    // -----------------------------------------------------------------------
    // Derived counts

    fn has_drift_data(&self) -> bool {
        self.collection_drift
            .as_ref()
            .is_some_and(|d| !d.no_stored_spec)
    }

    pub fn collection_changes(&self) -> usize {
        match &self.collection_drift {
            Some(d) if !d.no_stored_spec => d.modified.len() + d.missing.len() + d.local_only.len(),
            _ => 0,
        }
    }

    pub fn spec_updates(&self) -> usize {
        if self.has_drift_data() {
            self.spec_drift
                .as_ref()
                .map_or(0, |s| s.added.len() + s.modified.len() + s.removed.len())
        } else {
            self.remote_drift
                .as_ref()
                .map_or(0, |r| r.modified.len() + r.missing.len())
        }
    }

    /// `syncStatus` of the header: in sync, not in sync, or unknown.
    pub fn sync_status(&self) -> Option<bool> {
        if self.loading {
            return None;
        }
        if self.error.is_some() {
            return Some(false);
        }
        if !self.has_drift_data() {
            return None;
        }
        Some(self.collection_changes() == 0 && self.spec_updates() == 0)
    }

    pub fn categories(&self) -> Categories {
        match &self.remote_drift {
            Some(r) => engine::categorize(
                r,
                self.spec_drift.as_deref(),
                self.collection_drift.as_deref(),
            ),
            None => Categories::default(),
        }
    }

    /// Review decisions: the saved ones, else accept for spec changes (none
    /// for conflicts) and keep for changes only the collection made.
    pub fn decisions_of(&self, c: &Categories) -> HashMap<String, Option<Decision>> {
        let mut out: HashMap<String, Option<Decision>> = self
            .decisions
            .iter()
            .map(|(k, v)| (k.clone(), Some(*v)))
            .collect();
        for e in &c.updated {
            out.entry(e.id.clone()).or_insert(if e.conflict {
                None
            } else {
                Some(Decision::Accept)
            });
        }
        for e in &c.local_updated {
            out.entry(e.id.clone()).or_insert(Some(Decision::KeepMine));
        }
        for e in c.added.iter().chain(&c.removed) {
            out.entry(e.id.clone()).or_insert(Some(Decision::Accept));
        }
        out
    }

    /// The groups of Confirm Sync for the review's decisions.
    pub fn confirm_groups(&self, c: &Categories) -> Vec<Group> {
        let d = self.decisions_of(c);
        let is = |e: &Endpoint, want: Decision| d.get(&e.id).copied().flatten() == Some(want);
        let pick = |l: &[Endpoint], f: &dyn Fn(&Endpoint) -> bool| {
            l.iter().filter(|e| f(e)).cloned().collect::<Vec<_>>()
        };
        let all = [
            (
                "New endpoints to add",
                "add",
                pick(&c.added, &|e| is(e, Decision::Accept)),
            ),
            (
                "Endpoints to update",
                "update",
                pick(&c.updated, &|e| is(e, Decision::Accept)),
            ),
            (
                "Endpoints to delete",
                "remove",
                pick(&c.removed, &|e| is(e, Decision::Accept)),
            ),
            (
                "Keeping local version",
                "keep",
                pick(&c.updated, &|e| e.conflict && is(e, Decision::KeepMine)),
            ),
            (
                "Retaining removed endpoints",
                "keep",
                pick(&c.removed, &|e| is(e, Decision::KeepMine)),
            ),
            (
                "Skipped new endpoints",
                "keep",
                pick(&c.added, &|e| is(e, Decision::KeepMine)),
            ),
            (
                "Keeping current version (skipped updates)",
                "keep",
                pick(&c.updated, &|e| !e.conflict && is(e, Decision::KeepMine)),
            ),
        ];
        all.into_iter()
            .filter(|(_, _, l)| !l.is_empty())
            .map(|(label, kind, endpoints)| Group {
                label,
                kind,
                endpoints,
                expanded: false,
            })
            .collect()
    }

    /// `handleConfirmApply` of the review page.
    pub fn apply_review(&mut self) {
        let c = self.categories();
        let d = self.decisions_of(&c);
        let accepted = |e: &Endpoint| d.get(&e.id).copied().flatten() == Some(Decision::Accept);
        let spec = self.spec_drift.clone().unwrap_or_default();
        let mut modified: Vec<Endpoint> = c
            .updated
            .iter()
            .filter(|e| !e.conflict && accepted(e))
            .cloned()
            .collect();
        modified.extend(
            c.updated
                .iter()
                .filter(|e| e.conflict && accepted(e))
                .cloned(),
        );
        let removed: HashSet<String> = c
            .removed
            .iter()
            .filter(|e| accepted(e))
            .map(|e| e.id.clone())
            .collect();
        let remote = self.remote_drift.clone().unwrap_or_default();
        self.perform_sync(Apply {
            add_new: true,
            added: c.added.iter().filter(|e| accepted(e)).cloned().collect(),
            modified,
            local_only_to_remove: remote
                .local_only
                .iter()
                .filter(|e| removed.contains(&e.id))
                .cloned()
                .collect(),
            drifted_to_reset: c
                .local_updated
                .iter()
                .filter(|e| accepted(e))
                .cloned()
                .collect(),
            mode: Mode::Sync,
            keep_mine: d
                .iter()
                .filter(|(_, v)| **v == Some(Decision::KeepMine))
                .map(|(k, _)| k.clone())
                .collect(),
            preserve: self.preserve,
            new_spec: spec.new_spec.clone(),
            new_spec_content: spec.new_spec_content.clone(),
        });
    }

    /// `handleRestoreSpec`.
    pub fn restore_spec(&mut self) {
        let spec = self.spec_drift.clone().unwrap_or_default();
        let removed: HashSet<String> = spec.removed.iter().map(|e| e.id.clone()).collect();
        let remote = self.remote_drift.clone().unwrap_or_default();
        self.perform_sync(Apply {
            add_new: true,
            added: spec.added.clone(),
            modified: spec.modified.clone(),
            local_only_to_remove: remote
                .local_only
                .iter()
                .filter(|e| removed.contains(&e.id))
                .cloned()
                .collect(),
            drifted_to_reset: vec![],
            mode: Mode::Sync,
            keep_mine: HashSet::new(),
            preserve: true,
            new_spec: spec.new_spec.clone(),
            new_spec_content: spec.new_spec_content.clone(),
        });
    }

    /// Open a confirmation for a collection change (useEndpointActions).
    pub fn ask(&mut self, kind: ActionKind) {
        let d = self.collection_drift.clone().unwrap_or_default();
        let ep = |e: &Endpoint| format!("{} {}", e.method, e.path);
        let (title, message) = match &kind {
            ActionKind::Reset(e) => (
                "Reset Endpoint",
                format!("Reset \"{}\" to the spec? {RESET_OUTCOME}", ep(e)),
            ),
            ActionKind::ResetAll if d.modified.is_empty() => return,
            ActionKind::ResetAll => (
                "Reset All Modified",
                format!(
                    "Reset {} modified endpoint(s) to the spec? {RESET_OUTCOME}",
                    d.modified.len()
                ),
            ),
            ActionKind::Delete(e) => (
                "Delete Endpoint",
                format!(
                    "Are you sure you want to delete \"{}\"? This action cannot be undone.",
                    ep(e)
                ),
            ),
            ActionKind::DeleteAll if d.local_only.is_empty() => return,
            ActionKind::DeleteAll => (
                "Delete All Local Endpoints",
                format!(
                    "Are you sure you want to delete {} local-only endpoint(s)? This action cannot be undone.",
                    d.local_only.len()
                ),
            ),
            ActionKind::RevertAll => (
                "Revert All Changes",
                format!(
                    "Are you sure you want to revert all changes? This will reset {} modified, restore {} missing, and delete {} local-only endpoint(s). Your values (tokens, {{{{env}}}} references, credentials) will be replaced with the spec's.",
                    d.modified.len(),
                    d.missing.len(),
                    d.local_only.len()
                ),
            ),
            ActionKind::Restore(e) => (
                "Restore Endpoint",
                format!(
                    "Are you sure you want to restore \"{}\" to your collection?",
                    ep(e)
                ),
            ),
            ActionKind::RestoreAll if d.missing.is_empty() => return,
            ActionKind::RestoreAll => (
                "Restore All Missing",
                format!(
                    "Are you sure you want to restore {} missing endpoint(s) to your collection?",
                    d.missing.len()
                ),
            ),
        };
        self.modal = Some(Modal::Action(Pending {
            kind,
            title: title.into(),
            message,
        }));
    }

    pub fn confirm_action(&mut self) {
        if let Some(Modal::Action(p)) = self.modal.take() {
            self.run_action(p.kind);
        }
    }

    /// Open Connection Settings on the tab the source belongs to
    /// (`resolveInitialSource`).
    pub fn open_settings(&mut self, workspace_specs: &[WorkspaceSpec]) {
        let source = self
            .config
            .as_ref()
            .map(|c| c.source_url.clone())
            .unwrap_or_else(|| self.source.clone());
        let source = source.trim();
        let (mode, sources) = if store::is_http_url(source) {
            (
                SourceMode::Url,
                [String::new(), source.to_owned(), String::new()],
            )
        } else {
            let path = if source.is_empty() {
                String::new()
            } else {
                store::resolve_source(&self.root, source)
            };
            if find_spec(workspace_specs, &path).is_some() {
                (SourceMode::Workspace, [path, String::new(), String::new()])
            } else {
                (SourceMode::File, [String::new(), String::new(), path])
            }
        };
        let c = self.config.clone().unwrap_or_default();
        self.modal = Some(Modal::Settings(Settings {
            mode,
            sources,
            auto_check: c.auto_check || self.config.is_none(),
            interval: if c.auto_check_interval == 0 {
                5
            } else {
                c.auto_check_interval
            },
            saving: false,
        }));
    }

    /// Expand or fold an endpoint row; its diff loads on the first expand.
    pub fn toggle_row(&mut self, key: &str, endpoint: &Endpoint, reset_to_spec: bool) {
        if !self.expanded_rows.remove(key) {
            self.expanded_rows.insert(key.to_owned());
            let needs = self
                .rows
                .get(key)
                .is_none_or(|r| r.diff.is_none() && !r.loading);
            if needs {
                self.load_row(key, endpoint, reset_to_spec);
            }
        }
    }

    /// The Preserve values switch: expanded rows load again, collapsed
    /// ones drop their preview.
    pub fn set_preserve(&mut self, on: bool) {
        if self.preserve == on {
            return;
        }
        self.preserve = on;
        let expanded = self.expanded_rows.clone();
        self.rows.retain(|k, _| expanded.contains(k));
        let c = self.categories();
        for e in c.updated.iter().chain(&c.added).chain(&c.removed) {
            if expanded.contains(&e.id) {
                self.load_row(&e.id, e, false);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Drawing

    pub fn show(&mut self, ui: &mut Ui, host: &Host) {
        self.poll(ui.ctx(), host.runtime);
        // The collection gained or lost requests: track its changes again.
        if let Some(count) = self.count_at_fetch {
            if count != host.request_count
                && self.is_configured()
                && !self.loading
                && !self.drift_loading
            {
                self.reload_drift();
            }
        }
        if self.has_drift_data() && self.count_at_fetch.is_none() && !self.drift_loading {
            self.count_at_fetch = Some(host.request_count);
        }
        ScrollArea::vertical()
            .id_salt("openapi-sync")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.);
                if !self.config_loaded {
                    ui.label(RichText::new("Loading…").color(muted()));
                    return;
                }
                if !self.is_configured() {
                    self.connect_form(ui, host);
                    return;
                }
                self.header(ui, host);
                ui.add_space(10.);
                let tabs = [
                    (View::Overview, "Overview", 0),
                    (
                        View::CollectionChanges,
                        "Collection Changes",
                        self.collection_changes(),
                    ),
                    (View::SpecUpdates, "Spec Updates", self.spec_updates()),
                ];
                ui.horizontal(|ui| {
                    for (view, label, count) in tabs {
                        let mark = if count > 0 {
                            Mark::Count(count)
                        } else {
                            Mark::None
                        };
                        if tab_marked(ui, label, self.view == view, mark).clicked() {
                            self.view = view;
                        }
                    }
                });
                ui.separator();
                ui.add_space(6.);
                match self.view {
                    View::Overview => self.overview(ui, host),
                    View::CollectionChanges => self.collection_section(ui),
                    View::SpecUpdates => self.spec_section(ui, host),
                }
            });
    }

    /// SpecSourcePicker: the Workspace / URL / File tabs and their input.
    /// `Some("")` clears an error, `Some(text)` reports one.
    fn source_picker(
        ui: &mut Ui,
        mode: &mut SourceMode,
        value: &mut String,
        specs: &[WorkspaceSpec],
        id: &str,
    ) -> Option<String> {
        let mut error = None;
        ui.horizontal(|ui| {
            for (m, label) in SourceMode::ALL {
                if tab(ui, label, *mode == m).clicked() && *mode != m {
                    *mode = m;
                    error = Some(String::new());
                }
            }
        });
        ui.horizontal(|ui| match mode {
            SourceMode::Url => {
                ui.add(
                    TextEdit::singleline(value)
                        .hint_text("https://api.example.com/openapi.json")
                        .desired_width(360.),
                );
            }
            SourceMode::File => {
                let label = if value.is_empty() {
                    "Select File".to_owned()
                } else {
                    value.rsplit(['/', '\\']).next().unwrap_or(value).to_owned()
                };
                let id = Id::new("openapi-source-file");
                if ui.add_sized([360., 26.], Button::new(label)).clicked() {
                    let dialog =
                        rfd::FileDialog::new().add_filter("OpenAPI", &["json", "yaml", "yml"]);
                    // The file is read and checked off the UI thread too.
                    crate::picker::open(ui.ctx(), id, move || {
                        dialog.pick_file().map(|path| {
                            let error = file_error(&path);
                            (path, error)
                        })
                    });
                }
                type Checked = (std::path::PathBuf, Option<String>);
                if let Some((path, checked)) = crate::picker::answer::<Checked>(ui.ctx(), id) {
                    match checked {
                        Some(e) => error = Some(e),
                        None => {
                            *value = path.to_string_lossy().into_owned();
                            error = Some(String::new());
                        }
                    }
                }
            }
            SourceMode::Workspace => {
                if specs.is_empty() {
                    ui.add_enabled(
                        false,
                        Button::new("No API specs in this workspace").min_size(vec2(360., 26.)),
                    );
                    return;
                }
                let selected = find_spec(specs, value)
                    .map_or_else(|| "Select an API spec".to_owned(), WorkspaceSpec::label);
                let trigger = dropdown(ui, &selected, 360., true);
                Popup::menu(&trigger)
                    .id(Id::new(("spec-select", id)))
                    .show(|ui| {
                        for s in specs {
                            let chosen = find_spec(specs, value).is_some_and(|x| x == s);
                            if ui.selectable_label(chosen, s.label()).clicked() {
                                match &s.error {
                                    Some(e) => error = Some(e.clone()),
                                    None => {
                                        *value = s.pathname.to_string_lossy().into_owned();
                                        error = Some(String::new());
                                    }
                                }
                            }
                        }
                    });
            }
        });
        error
    }

    fn connect_form(&mut self, ui: &mut Ui, host: &Host) {
        ui.vertical_centered(|ui| {
            ui.add_space(30.);
            ui.label(RichText::new("Connect to OpenAPI Spec").size(18.).strong());
            ui.label(
                RichText::new("Keep your collection synchronized with an OpenAPI specification.")
                    .color(muted()),
            );
            ui.label(
                RichText::new("Changes in the spec will be detected automatically.").color(muted()),
            );
            ui.add_space(14.);
            ui.set_max_width(460.);
            let mut mode = self.connect_mode;
            let picked = Self::source_picker(
                ui,
                &mut mode,
                &mut self.source,
                host.workspace_specs,
                "connect",
            );
            if mode != self.connect_mode {
                // A new source tab starts empty (handleModeChange).
                self.connect_mode = mode;
                self.source.clear();
                self.error = None;
            }
            match picked {
                Some(e) if e.is_empty() => self.error = None,
                Some(e) => {
                    self.error = Some(e);
                    self.source.clear();
                }
                None => {}
            }
            let ready = source_ready(self.connect_mode, &self.source, host.workspace_specs);
            ui.add_space(6.);
            let label = if self.loading {
                "Connecting…"
            } else {
                "Connect"
            };
            if ui
                .add_enabled(ready && !self.loading, Button::new(label))
                .clicked()
            {
                self.connect(host.runtime);
            }
            ui.label(
                RichText::new(self.connect_mode.hint())
                    .size(12.)
                    .color(muted()),
            );
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(red()));
            }
            ui.add_space(14.);
            for f in FEATURES {
                ui.label(format!("✓  {f}"));
            }
        });
    }

    fn header(&mut self, ui: &mut Ui, host: &Host) {
        let title = self
            .stored_meta
            .as_ref()
            .and_then(|m| m.0.clone())
            .or_else(|| {
                self.spec_drift
                    .as_ref()
                    .and_then(|d| d.stored_spec.as_ref().or(d.new_spec.as_ref()))
                    .and_then(|s| {
                        s["info"]["title"]
                            .as_str()
                            .filter(|t| !t.is_empty())
                            .map(str::to_owned)
                    })
            })
            .unwrap_or_else(|| "Unknown API".into());
        let local = !store::is_http_url(&self.source);
        let shown = if local && !self.source.is_empty() {
            store::resolve_source(&self.root, &self.source)
        } else {
            self.source.clone()
        };
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(6)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&title).size(15.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let more = Icon::Dots.button(ui, "More options");
                        Popup::menu(&more).show(|ui| {
                            if ui.button("Edit connection settings").clicked() {
                                self.open_settings(host.workspace_specs);
                            }
                            if ui
                                .button(RichText::new("Disconnect Sync").color(red()))
                                .clicked()
                            {
                                self.modal = Some(Modal::Disconnect);
                            }
                        });
                        if ui.button("View spec").clicked() {
                            self.outbound.push(Outbound::ViewSpec);
                        }
                        let label = if self.loading {
                            "Checking…"
                        } else {
                            "Check for updates"
                        };
                        let can = !self.source.trim().is_empty() && !self.loading;
                        if ui.add_enabled(can, Button::new(label)).clicked() {
                            self.check(host.runtime, None);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    let label = if local { "Source File:" } else { "Source URL:" };
                    ui.label(RichText::new(label).color(muted()));
                    if local {
                        if ui
                            .link(&shown)
                            .on_hover_text("Reveal in file manager")
                            .clicked()
                            && crate::fsops::reveal(Path::new(&shown)).is_err()
                        {
                            toast::post(ui.ctx(), Kind::Error, "Failed to open in file manager");
                        }
                    } else {
                        ui.hyperlink_to(&shown, &shown);
                    }
                    let tip = if local { "Copy path" } else { "Copy URL" };
                    if ui.small_button("⧉").on_hover_text(tip).clicked() {
                        ui.ctx().copy_text(shown.clone());
                        let done = if local {
                            "Path copied to clipboard"
                        } else {
                            "URL copied to clipboard"
                        };
                        toast::post(ui.ctx(), Kind::Success, done);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Linked Collection:").color(muted()));
                    ui.label(host.collection_name);
                    match self.sync_status() {
                        Some(true) => {
                            ui.label(RichText::new("✔").color(green()))
                                .on_hover_text("Collection is up to date with the spec");
                        }
                        Some(false) => {
                            ui.label(RichText::new("⚠").color(warning()))
                                .on_hover_text("Collection is not up to date with the spec");
                        }
                        None => {}
                    }
                });
            });
    }

    fn banner(
        ui: &mut Ui,
        color: Color32,
        title: &str,
        subtitle: Option<&str>,
        add: impl FnOnce(&mut Ui),
    ) {
        Frame::new()
            .fill(tint(color, 0.08))
            .stroke(Stroke::new(1_f32, tint(color, 0.35)))
            .corner_radius(6)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(color));
                    ui.label(RichText::new(title).strong());
                });
                if let Some(s) = subtitle {
                    ui.label(RichText::new(s).color(muted()));
                }
                ui.horizontal_wrapped(add);
            });
    }

    fn overview(&mut self, ui: &mut Ui, host: &Host) {
        let config = self.config.clone().unwrap_or_default();
        let drift_data = self.has_drift_data();
        let changed = self.collection_changes();
        let pending = self.spec_updates();
        let error = self.error.clone();
        let spec = self.spec_drift.clone();
        let version_info = match spec.as_deref() {
            Some(SpecDrift {
                stored_version: Some(a),
                new_version: Some(b),
                ..
            }) if a != b => format!(" (v{a} → v{b})"),
            _ => String::new(),
        };
        let stored_missing = spec.as_ref().is_some_and(|s| s.stored_spec_missing);
        let last = config.last_sync_date.clone();
        let mut go = None;
        let mut settings = false;
        let mut allow = false;
        if let Some(source) = &self.consent {
            Self::banner(
                ui,
                warning(),
                "Fetch this collection's OpenAPI spec on this computer?",
                Some(&format!(
                    "The collection syncs from {}. Nothing is fetched until you allow it.",
                    if store::is_http_url(source) {
                        source.clone()
                    } else {
                        store::resolve_source(&self.root, source)
                    }
                )),
                |ui| {
                    allow |= ui.button("Allow and check").clicked();
                    settings |= ui.button("Update connection settings").clicked();
                },
            );
        } else if let Some(e) = &error {
            Self::banner(
                ui,
                red(),
                "Failed to check for spec updates",
                Some(e),
                |ui| {
                    settings |= ui.button("Update connection settings").clicked();
                },
            );
        } else if stored_missing && last.is_none() {
            Self::banner(
                ui,
                warning(),
                "Initial sync required — your collection differs from the spec",
                Some("Review the changes and sync to bring your collection up to date."),
                |ui| {
                    if ui.button("Review and Sync Collection").clicked() {
                        go = Some(View::SpecUpdates);
                    }
                },
            );
        } else if pending > 0 && changed > 0 {
            Self::banner(
                ui,
                warning(),
                &format!("OpenAPI spec has new updates{version_info} and the collection has changes"),
                Some("New or changed requests are available. Some collection changes may be overwritten."),
                |ui| {
                    if ui.button("View Collection Changes").clicked() {
                        go = Some(View::CollectionChanges);
                    }
                    if ui.button("Review and Sync Collection").clicked() {
                        go = Some(View::SpecUpdates);
                    }
                },
            );
        } else if pending > 0 {
            Self::banner(
                ui,
                warning(),
                &format!("OpenAPI spec has new updates{version_info}"),
                Some("New or changed requests are available."),
                |ui| {
                    if ui.button("Review and Sync Collection").clicked() {
                        go = Some(View::SpecUpdates);
                    }
                },
            );
        } else if stored_missing && last.is_some() {
            Self::banner(
                ui,
                warning(),
                "Last synced spec not found",
                Some("The last synced spec is missing in the storage. Restore the latest spec from the source to track collection changes."),
                |ui| {
                    if ui.button("Go to Spec Updates").clicked() {
                        go = Some(View::SpecUpdates);
                    }
                },
            );
        } else if drift_data && changed > 0 {
            Self::banner(
                ui,
                muted(),
                "Collection has changes not in the spec",
                Some("Some requests have been modified or removed and no longer match the spec."),
                |ui| {
                    if ui.button("View Collection Changes").clicked() {
                        go = Some(View::CollectionChanges);
                    }
                },
            );
        }
        ui.add_space(14.);
        ui.label(RichText::new("Endpoint Summary").strong());
        let conflicts = if drift_data && self.remote_drift.is_some() {
            self.categories()
                .updated
                .iter()
                .filter(|e| e.conflict)
                .count()
        } else {
            0
        };
        let in_sync = self.remote_drift.as_ref().map(|r| r.in_sync.len());
        let pending_shown = if error.is_some() || spec.is_none() {
            None
        } else {
            Some(pending)
        };
        type Card<'a> = (&'a str, Option<usize>, Color32, &'a str, Option<View>);
        let cards: [Card; 4] = [
            (
                "Total in Collection",
                Some(host.request_count),
                blue(),
                "Total endpoints in your collection",
                None,
            ),
            (
                "In Sync with Spec",
                in_sync,
                green(),
                "Endpoints that currently match the latest spec from the source",
                None,
            ),
            (
                "Changed in Collection",
                Some(changed),
                muted(),
                "Endpoints modified, deleted, or added locally since last sync",
                Some(View::CollectionChanges),
            ),
            (
                "Spec Updates Pending",
                pending_shown,
                warning(),
                "Spec changes available to sync to your collection",
                Some(View::SpecUpdates),
            ),
        ];
        ui.horizontal_wrapped(|ui| {
            for (label, count, color, tip, target) in cards {
                let color = if count.unwrap_or(0) > 0 {
                    color
                } else {
                    muted()
                };
                let clickable = target.is_some() && count.unwrap_or(0) > 0;
                let r = Frame::new()
                    .stroke(Stroke::new(1_f32, edge()))
                    .corner_radius(6)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_min_width(150.);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let text = count.map_or_else(|| "–".into(), |c| c.to_string());
                                ui.label(RichText::new(text).size(20.).color(color).strong());
                                if label == "Spec Updates Pending" && conflicts > 0 {
                                    let word = if conflicts == 1 {
                                        "conflict"
                                    } else {
                                        "conflicts"
                                    };
                                    ui.label(
                                        RichText::new(format!("({conflicts} {word})")).color(red()),
                                    );
                                }
                                info_tip(ui, tip);
                            });
                            ui.label(RichText::new(label).color(muted()));
                        });
                    });
                if clickable && r.response.interact(Sense::click()).clicked() {
                    go = target;
                }
            }
        });
        ui.add_space(16.);
        ui.label(RichText::new("Last Synced Spec Details").strong());
        self.details(ui, &config);
        if let Some(v) = go {
            self.view = v;
        }
        if settings {
            self.open_settings(host.workspace_specs);
        }
        if allow {
            self.allow_source(host.runtime);
        }
    }

    fn details(&self, ui: &mut Ui, config: &SyncConfig) {
        let meta = self.stored_meta.clone().unwrap_or_default();
        let name_source = config
            .request_name_source
            .as_deref()
            .filter(|s| store::REQUEST_NAME_SOURCES.contains(s))
            .unwrap_or(store::DEFAULT_REQUEST_NAME_SOURCE);
        let placement = config
            .auth_placement
            .as_deref()
            .filter(|s| store::AUTH_PLACEMENTS.contains(s))
            .unwrap_or(store::DEFAULT_AUTH_PLACEMENT);
        let capitalize = |s: &str| {
            let mut c = s.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let synced = config.last_sync_date.as_deref().and_then(store::parse_iso);
        Grid::new("openapi-spec-details")
            .num_columns(2)
            .spacing([24., 6.])
            .show(ui, |ui| {
                ui.label(RichText::new("Spec Version").color(muted()));
                ui.label(meta.1.map_or_else(|| "–".into(), |v| format!("v{v}")));
                ui.end_row();
                ui.label(RichText::new("Endpoints in Spec").color(muted()));
                ui.label(meta.2.map_or_else(|| "–".into(), |c| c.to_string()));
                ui.end_row();
                ui.label(RichText::new("Last Synced At").color(muted()));
                ui.horizontal(|ui| {
                    let r = ui.label(synced.map_or_else(|| "–".into(), |ms| store::from_now(ms, now)));
                    if let Some(ms) = synced {
                        r.on_hover_text(store::long_date(ms));
                    }
                    let (badge, tip) = if config.auto_check {
                        (
                            format!("Auto-check every {} min", config.auto_check_interval),
                            format!("Bruno checks the spec for changes every {} minutes. You can change this in Edit connection settings.", config.auto_check_interval),
                        )
                    } else {
                        (
                            "Auto-check off".into(),
                            "Bruno does not check the spec for changes on its own. Use Check for updates, or turn it on in Edit connection settings.".into(),
                        )
                    };
                    ui.label(RichText::new(badge).size(11.).color(muted()));
                    info_tip(ui, &tip);
                });
                ui.end_row();
                ui.label(RichText::new("Folder Grouping").color(muted()));
                ui.label(capitalize(&config.group_by));
                ui.end_row();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Request Naming").color(muted()));
                    info_tip(ui, "Requests are named using the field you pick. If a request doesn't have it, Bruno tries the others in this order: Summary → OperationId → Description → Path.");
                });
                ui.label(match name_source {
                    "operationId" => "OperationId",
                    "description" => "Description",
                    "path" => "Path",
                    _ => "Summary",
                });
                ui.end_row();
                ui.label(RichText::new("Auth Placement").color(muted()));
                ui.horizontal(|ui| {
                    ui.label(capitalize(placement));
                    info_tip(
                        ui,
                        if placement == "collection" {
                            "Authentication is set at the collection level and inherited by each request."
                        } else {
                            "Authentication is set separately on each request."
                        },
                    );
                });
                ui.end_row();
            });
    }

    /// An EndpointChangeSection header; whether the section is open.
    #[allow(clippy::too_many_arguments)]
    fn section_header(
        &mut self,
        ui: &mut Ui,
        key: &'static str,
        title: &str,
        count: usize,
        subtitle: Option<&str>,
        default: bool,
        extra: Option<&str>,
        actions: impl FnOnce(&mut Ui, &mut Self),
    ) -> bool {
        let open = *self.expanded_sections.get(key).unwrap_or(&default);
        let mut toggle = false;
        ui.horizontal(|ui| {
            let arrow = if open { "▾" } else { "▸" };
            let r = ui.add(
                Label::new(RichText::new(format!("{arrow} {title}")).strong())
                    .sense(Sense::click()),
            );
            toggle |= r.clicked();
            ui.label(RichText::new(count.to_string()).color(muted()));
            if let Some(s) = subtitle {
                ui.label(RichText::new(s).size(12.).color(muted()));
            }
            if let (false, Some(e)) = (open, extra) {
                ui.label(RichText::new(e).color(red()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| actions(ui, self));
        });
        if toggle {
            self.expanded_sections.insert(key, !open);
        }
        open != toggle
    }

    /// An ExpandableEndpointRow.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        endpoint: &Endpoint,
        reset_to_spec: bool,
        labels: (&str, &str),
        swap: bool,
        decision: Option<(Option<Decision>, (&str, &str))>,
        actions: impl FnOnce(&mut Ui, &mut Self),
    ) {
        let key = row_key(endpoint, reset_to_spec);
        let open = self.expanded_rows.contains(&key);
        let mut toggle = false;
        ui.push_id(&key, |ui| {
            ui.horizontal(|ui| {
                toggle |= ui.add(Label::new(if open { "▾" } else { "▸" }).sense(Sense::click())).clicked();
                let method = RichText::new(&endpoint.method)
                    .color(method_color(&endpoint.method))
                    .strong()
                    .size(11.);
                ui.label(method);
                toggle |= ui.add(Label::new(&endpoint.path).sense(Sense::click())).clicked();
                if !endpoint.name.is_empty() {
                    ui.label(RichText::new(&endpoint.name).color(muted()));
                }
                if endpoint.conflict {
                    ui.label(RichText::new("Conflict").color(red()).strong());
                    info_tip(ui, "This endpoint was modified in both the spec and your collection. Choose which version to keep.");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some((current, (keep, accept))) = decision {
                        let a = ui
                            .selectable_label(current == Some(Decision::Accept), format!("✓ {accept}"))
                            .on_hover_text("Accept the spec version");
                        let k = ui
                            .selectable_label(current == Some(Decision::KeepMine), format!("✕ {keep}"))
                            .on_hover_text("Keep your local version");
                        if a.clicked() {
                            self.decisions.insert(endpoint.id.clone(), Decision::Accept);
                        }
                        if k.clicked() {
                            self.decisions.insert(endpoint.id.clone(), Decision::KeepMine);
                        }
                    }
                    actions(ui, self);
                });
            });
            if toggle {
                self.toggle_row(&key, endpoint, reset_to_spec);
            }
            if self.expanded_rows.contains(&key) {
                let row = self.rows.get(&key).cloned().unwrap_or_default();
                Frame::new().fill(rail()).corner_radius(4).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match (&row.diff, &row.error) {
                        (Some(d), _) => visual_diff(ui, d, labels, swap),
                        (None, Some(e)) => {
                            ui.label(RichText::new(format!("Error: {e}")).color(red()));
                        }
                        (None, None) => {
                            ui.label(RichText::new("Loading diff...").color(muted()));
                        }
                    }
                });
            }
        });
    }

    fn empty(ui: &mut Ui, title: &str, text: &str) {
        ui.vertical_centered(|ui| {
            ui.add_space(20.);
            ui.label(RichText::new(title).strong());
            ui.label(RichText::new(text).color(muted()));
        });
    }

    fn collection_section(&mut self, ui: &mut Ui) {
        let drift = self.collection_drift.clone();
        let stored = drift.as_ref().is_some_and(|d| !d.no_stored_spec);
        if stored && self.collection_changes() > 0 {
            let d = drift.unwrap_or_default();
            Self::banner(
                ui,
                muted(),
                "Collection has changes since last sync",
                None,
                |ui| {
                    if !d.modified.is_empty() {
                        ui.label(
                            RichText::new(format!("{} modified", d.modified.len()))
                                .color(warning()),
                        );
                    }
                    if !d.missing.is_empty() {
                        ui.label(
                            RichText::new(format!("{} deleted", d.missing.len())).color(red()),
                        );
                    }
                    if !d.local_only.is_empty() {
                        ui.label(
                            RichText::new(format!("{} added", d.local_only.len())).color(muted()),
                        );
                    }
                    if ui
                        .button(RichText::new("Revert All to Spec").color(red()))
                        .clicked()
                    {
                        self.ask(ActionKind::RevertAll);
                    }
                },
            );
            ui.add_space(8.);
            ui.label(RichText::new("What's tracked: Changes to parameters, headers, body and auth compared to the synced spec. Your variables, scripts, tests, assertions, settings etc. are not tracked here.").size(12.).color(muted()));
            ui.add_space(8.);
            let labels = ("Last Synced Spec", "Current (in collection)");
            let open = !d.modified.is_empty()
                && self.section_header(
                    ui,
                    "drift-modified",
                    "Modified in Collection",
                    d.modified.len(),
                    None,
                    false,
                    None,
                    |ui, s| {
                        if ui
                            .button("↺ Reset All")
                            .on_hover_text("Reset all modified endpoints to match the spec")
                            .clicked()
                        {
                            s.ask(ActionKind::ResetAll);
                        }
                    },
                );
            if open {
                for e in &d.modified {
                    self.row(ui, e, true, labels, true, None, |ui, s| {
                        if ui
                            .small_button("↺ Reset")
                            .on_hover_text("Reset to spec")
                            .clicked()
                        {
                            s.ask(ActionKind::Reset(e.clone()));
                        }
                        if ui
                            .small_button("↗ Open")
                            .on_hover_text("Open in tab")
                            .clicked()
                        {
                            if let Some(p) = &e.pathname {
                                s.outbound.push(Outbound::OpenRequest(p.clone()));
                            }
                        }
                    });
                }
            }
            let open = !d.missing.is_empty()
                && self.section_header(
                    ui,
                    "drift-missing",
                    "Deleted from Collection",
                    d.missing.len(),
                    None,
                    false,
                    None,
                    |ui, s| {
                        if ui
                            .button("+ Restore All")
                            .on_hover_text("Add all deleted endpoints back to collection")
                            .clicked()
                        {
                            s.ask(ActionKind::RestoreAll);
                        }
                    },
                );
            if open {
                for e in &d.missing {
                    self.row(ui, e, true, labels, true, None, |ui, s| {
                        if ui
                            .small_button("+ Restore")
                            .on_hover_text("Restore to collection")
                            .clicked()
                        {
                            s.ask(ActionKind::Restore(e.clone()));
                        }
                    });
                }
            }
            let open = !d.local_only.is_empty()
                && self.section_header(
                    ui,
                    "drift-local-only",
                    "Added to Collection",
                    d.local_only.len(),
                    None,
                    false,
                    None,
                    |ui, s| {
                        if ui
                            .button(RichText::new("Delete All").color(red()))
                            .on_hover_text("Delete all locally added endpoints")
                            .clicked()
                        {
                            s.ask(ActionKind::DeleteAll);
                        }
                    },
                );
            if open {
                for e in &d.local_only {
                    self.row(ui, e, true, labels, true, None, |ui, s| {
                        if ui
                            .small_button(RichText::new("Delete").color(red()))
                            .on_hover_text("Delete endpoint")
                            .clicked()
                        {
                            s.ask(ActionKind::Delete(e.clone()));
                        }
                        if ui
                            .small_button("↗ Open")
                            .on_hover_text("Open in tab")
                            .clicked()
                        {
                            if let Some(p) = &e.pathname {
                                s.outbound.push(Outbound::OpenRequest(p.clone()));
                            }
                        }
                    });
                }
            }
        } else if self.drift_loading || self.loading {
            Self::empty(
                ui,
                "Checking for updates",
                "Comparing your collection with the last synced spec...",
            );
        } else if !stored {
            let synced = self
                .config
                .as_ref()
                .is_some_and(|c| c.last_sync_date.is_some());
            if synced {
                Self::empty(ui, "Cannot track collection changes", "The last synced spec is missing. Go to the 'Spec Updates' tab to restore it, or sync the collection if updates are available to track future changes.");
            } else {
                Self::empty(
                    ui,
                    "Waiting for initial sync",
                    "Once you sync your collection with the spec, local changes will appear here.",
                );
            }
            ui.vertical_centered(|ui| {
                if ui.button("Go to Spec Updates").clicked() {
                    self.view = View::SpecUpdates;
                }
            });
        } else {
            Self::empty(
                ui,
                "No changes in collection",
                "The collection endpoints match the last synced spec. Nothing to review.",
            );
        }
    }

    fn spec_section(&mut self, ui: &mut Ui, host: &Host) {
        let spec = self.spec_drift.clone();
        let remote = self.remote_drift.clone();
        let has_remote = remote
            .as_ref()
            .is_some_and(|r| r.missing.len() + r.modified.len() + r.local_only.len() > 0);
        let invalid = spec.as_ref().is_some_and(|s| !s.is_valid);
        let mut settings = false;
        if self.file_not_found {
            Self::banner(
                ui,
                red(),
                &format!("Source file not found at {}", self.source),
                None,
                |ui| {
                    settings |= ui.button("Update connection settings").clicked();
                },
            );
        } else if self.error.is_some() || invalid {
            let message = self
                .error
                .clone()
                .or_else(|| spec.as_ref().and_then(|s| s.error.clone()))
                .unwrap_or_else(|| "Invalid OpenAPI specification".into());
            Self::banner(ui, red(), &message, None, |ui| {
                settings |= ui.button("Update connection settings").clicked();
            });
        } else if let Some(s) = spec.as_deref() {
            let updates = if s.stored_spec_missing {
                has_remote
            } else {
                s.added.len() + s.modified.len() + s.removed.len() > 0
            };
            if updates {
                let version = match (&s.stored_version, &s.new_version) {
                    (Some(a), Some(b)) if a != b => format!(" (v{a} → v{b})"),
                    _ => String::new(),
                };
                let plural = |n: usize| if n > 1 { "endpoints" } else { "endpoint" };
                Self::banner(
                    ui,
                    warning(),
                    &format!("OpenAPI spec has been updated{version}"),
                    None,
                    |ui| {
                        if !s.modified.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{} {} updated",
                                    s.modified.len(),
                                    plural(s.modified.len())
                                ))
                                .color(warning()),
                            );
                        }
                        if !s.added.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{} {} added",
                                    s.added.len(),
                                    plural(s.added.len())
                                ))
                                .color(green()),
                            );
                        }
                        if !s.removed.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{} {} removed",
                                    s.removed.len(),
                                    plural(s.removed.len())
                                ))
                                .color(red()),
                            );
                        }
                    },
                );
            }
        }
        if settings {
            self.open_settings(host.workspace_specs);
        }
        ui.add_space(10.);
        let synced = self
            .config
            .as_ref()
            .is_some_and(|c| c.last_sync_date.is_some());
        if self.error.is_some() || self.file_not_found || invalid {
            Self::empty(
                ui,
                "Unable to check for updates",
                "Fix the connection issue above and check again.",
            );
        } else if spec.as_ref().is_some_and(|s| s.stored_spec_missing) && synced && !has_remote {
            Self::empty(ui, "No updates from the spec", "The spec endpoints have not been updated since the last sync. You can restore the spec file to track local collection changes.");
            ui.vertical_centered(|ui| {
                let label = if self.syncing {
                    "Restoring…"
                } else {
                    "Restore Spec File"
                };
                if ui.add_enabled(!self.syncing, Button::new(label)).clicked() {
                    self.restore_spec();
                }
            });
        } else {
            self.review(ui);
        }
    }

    /// The Sync Collection button's label (SyncReviewPage).
    pub fn sync_label(&self, c: &Categories) -> String {
        let d = self.decisions_of(c);
        let unresolved = c
            .updated
            .iter()
            .filter(|e| e.conflict && d.get(&e.id).copied().flatten().is_none())
            .count();
        let remote = c.added.len() + c.updated.len() + c.removed.len() > 0;
        if unresolved > 0 {
            format!(
                "Resolve {unresolved} conflict{}",
                if unresolved != 1 {
                    "s and sync"
                } else {
                    " and sync"
                }
            )
        } else if !remote
            && self
                .spec_drift
                .as_ref()
                .is_some_and(|s| s.stored_spec_missing)
        {
            "Restore Spec File".into()
        } else {
            "Sync Collection".into()
        }
    }

    fn review(&mut self, ui: &mut Ui) {
        let c = self.categories();
        let spec = self.spec_drift.clone();
        let decisions = self.decisions_of(&c);
        let conflicts = c.updated.iter().filter(|e| e.conflict).count();
        let decidable: Vec<Endpoint> = c
            .updated
            .iter()
            .chain(&c.added)
            .chain(&c.removed)
            .cloned()
            .collect();
        let all = |want: Decision| {
            !decidable.is_empty()
                && decidable
                    .iter()
                    .all(|e| decisions.get(&e.id).copied().flatten() == Some(want))
        };
        let unresolved = c
            .updated
            .iter()
            .filter(|e| e.conflict && decisions.get(&e.id).copied().flatten().is_none())
            .count();
        let review_loading = self.loading
            || (self.collection_drift.is_none()
                && !spec.as_ref().is_some_and(|s| s.stored_spec_missing));
        let total = c.added.len() + c.updated.len() + c.local_updated.len() + c.removed.len();
        if decidable.is_empty() {
            if self.loading {
                Self::empty(
                    ui,
                    "Checking for updates",
                    "Comparing your last synced spec with the latest spec...",
                );
            } else {
                Self::empty(
                    ui,
                    "No updates from the spec",
                    "The spec endpoints have not been updated since the last sync.",
                );
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Review Changes").size(15.).strong());
                if total > 0 {
                    ui.label(RichText::new("Choose to keep the current version or accept the updated one.").color(muted()));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.selectable_label(all(Decision::Accept), "✓ Accept All").clicked() {
                    for e in &decidable {
                        self.decisions.insert(e.id.clone(), Decision::Accept);
                    }
                }
                if ui.selectable_label(all(Decision::KeepMine), "✕ Skip All").clicked() {
                    for e in &decidable {
                        self.decisions.insert(e.id.clone(), Decision::KeepMine);
                    }
                }
                if spec.as_ref().is_some_and(|s| s.text_diff.is_some()) && ui.button("⇄ View Spec Diff").clicked() {
                    self.modal = Some(Modal::SpecDiff { current: 0 });
                }
                info_tip(ui, "When enabled, your edited values are preserved during sync. When disabled, all values are updated to match the OpenAPI spec.");
                let mut on = self.preserve;
                if ui.checkbox(&mut on, "Preserve values").changed() {
                    self.set_preserve(on);
                }
            });
        });
        ui.add_space(8.);
        let labels = ("Current (in collection)", "Expected (from spec)");
        let extra = (conflicts > 0).then(|| {
            format!(
                "{conflicts} {}",
                if conflicts == 1 {
                    "Conflict"
                } else {
                    "Conflicts"
                }
            )
        });
        let sections = [
            (
                "review-spec-modified",
                "Updated in Spec",
                "The spec has updates for these endpoints",
                &c.updated,
                ("Keep Current", "Update"),
                extra.as_deref(),
            ),
            (
                "review-added",
                "New in Spec",
                "New endpoints from the spec",
                &c.added,
                ("Skip", "Add"),
                None,
            ),
            (
                "review-removed",
                "Removed from Spec",
                "These endpoints are in your collection but not in the spec",
                &c.removed,
                ("Keep", "Delete"),
                None,
            ),
        ];
        for (key, title, subtitle, list, words, extra) in sections {
            if list.is_empty() {
                continue;
            }
            if self.section_header(
                ui,
                key,
                title,
                list.len(),
                Some(subtitle),
                true,
                extra,
                |_, _| {},
            ) {
                for e in list {
                    let d = decisions.get(&e.id).copied().flatten();
                    self.row(ui, e, false, labels, false, Some((d, words)), |_, _| {});
                }
            }
        }
        ui.add_space(8.);
        ui.label(RichText::new("What gets updated: Parameters, headers, body and auth will be updated, and the name and docs when the spec changed them. Tests, scripts, and assertions are always preserved.").size(12.).color(muted()));
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if total == 0 {
                let text = if spec.as_ref().is_some_and(|s| s.stored_spec_missing) {
                    "Sync will update the spec file"
                } else {
                    "No endpoint changes to apply"
                };
                ui.label(RichText::new(text).color(muted()));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut label = self.sync_label(&c);
                if unresolved == 0 {
                    label.push_str(" →");
                }
                let enabled = unresolved == 0 && !self.syncing && !review_loading;
                if ui.add_enabled(enabled, Button::new(label)).clicked() {
                    if total == 0 {
                        self.apply_review();
                    } else {
                        self.modal = Some(Modal::ConfirmSync(self.confirm_groups(&c)));
                    }
                }
            });
        });
    }

    /// The tab's modals.
    pub fn dialogs(&mut self, ctx: &Context, host: &Host) {
        let Some(modal) = self.modal.clone() else {
            return;
        };
        let mut close = false;
        let mut next: Option<Modal> = None;
        let shown = eframe::egui::Modal::new(Id::new(("openapi-sync-modal", &self.root))).show(ctx, |ui| {
            ui.set_width(if matches!(modal, Modal::SpecDiff { .. }) { 900. } else { 460. });
            match modal.clone() {
                Modal::Disconnect => {
                    ui.label(RichText::new("Disconnect Sync").size(15.).strong());
                    ui.add_space(6.);
                    ui.label("Are you sure you want to disconnect OpenAPI sync?");
                    ui.add_space(6.);
                    ui.label("This will only disconnect the sync configuration. Your collection will remain intact.");
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Disconnect").color(red())).clicked() {
                            close = true;
                            self.disconnect();
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                Modal::Action(p) => {
                    ui.label(RichText::new(&p.title).size(15.).strong());
                    ui.add_space(6.);
                    ui.label(&p.message);
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        let danger = matches!(p.kind, ActionKind::Delete(_) | ActionKind::DeleteAll);
                        let confirm = if danger {
                            RichText::new("Confirm").color(red())
                        } else {
                            RichText::new("Confirm")
                        };
                        if ui.button(confirm).clicked() {
                            self.confirm_action();
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                Modal::ConfirmSync(mut groups) => {
                    ui.label(RichText::new("Confirm Sync").size(15.).strong());
                    ui.add_space(6.);
                    let none = groups.is_empty();
                    if none {
                        ui.label("Your collection is already in sync with the remote spec. Syncing will update the local spec file to match the latest remote version.");
                    } else {
                        ui.label("The following changes will be applied to your collection. This action cannot be undone. Are you sure you want to proceed?");
                        let mut changed = false;
                        for g in &mut groups {
                            let arrow = if g.expanded { "▾" } else { "▸" };
                            let text = RichText::new(format!("{arrow} {}  {}", g.label, g.endpoints.len())).strong();
                            if ui.add(Label::new(text).sense(Sense::click())).clicked() {
                                g.expanded = !g.expanded;
                                changed = true;
                            }
                            if g.expanded {
                                for e in &g.endpoints {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&e.method).color(method_color(&e.method)).size(11.).strong());
                                        ui.label(&e.path);
                                        if !e.name.is_empty() {
                                            ui.label(RichText::new(&e.name).color(muted()));
                                        }
                                    });
                                }
                            }
                        }
                        if changed {
                            next = Some(Modal::ConfirmSync(groups.clone()));
                        }
                    }
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        let label = if none { "Restore Spec File" } else { "Confirm & Sync Collection" };
                        if ui.add_enabled(!self.syncing, Button::new(label)).clicked() {
                            self.apply_review();
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                Modal::Settings(mut s) => {
                    ui.label(RichText::new("Connection Settings").size(15.).strong());
                    ui.add_space(8.);
                    ui.label(RichText::new("Spec Source").strong());
                    let mut mode = s.mode;
                    let mut value = s.sources[mode.index()].clone();
                    let before = value.clone();
                    let error = Self::source_picker(ui, &mut mode, &mut value, host.workspace_specs, "settings");
                    if mode != s.mode {
                        s.mode = mode;
                    } else if value != before {
                        s.sources[mode.index()] = value;
                    }
                    if let Some(e) = error.filter(|e| !e.is_empty()) {
                        toast::post(ui.ctx(), Kind::Error, e);
                    }
                    ui.add_space(8.);
                    ui.label(RichText::new("Auto-check for updates").strong());
                    ui.checkbox(&mut s.auto_check, "Automatically check for spec changes at a regular interval");
                    if s.auto_check {
                        ui.label(RichText::new("Check interval").strong());
                        ui.horizontal(|ui| {
                            for mins in [5, 15, 30, 60] {
                                if ui.selectable_label(s.interval == mins, format!("{mins} min")).clicked() {
                                    s.interval = mins;
                                }
                            }
                        });
                    }
                    ui.add_space(10.);
                    let effective = s.sources[s.mode.index()].trim().to_owned();
                    let can_save = source_ready(s.mode, &effective, host.workspace_specs);
                    ui.horizontal(|ui| {
                        if ui.link(RichText::new("Disconnect sync").color(red())).clicked() {
                            next = Some(Modal::Disconnect);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = if s.saving { "Saving…" } else { "Save" };
                            if ui.add_enabled(can_save && !s.saving, Button::new(label)).clicked() {
                                s.saving = true;
                                self.modal = Some(Modal::Settings(s.clone()));
                                self.save_settings(host.runtime, effective.clone(), s.auto_check, s.interval);
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                    if next.is_none() {
                        next = Some(Modal::Settings(s));
                    }
                }
                Modal::SpecDiff { current } => {
                    let spec = self.spec_drift.clone().unwrap_or_default();
                    if let Some(n) = spec_diff(ui, &spec, current) {
                        next = Some(Modal::SpecDiff { current: n });
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                }
            }
        });
        if shown.should_close() {
            close = true;
        }
        if close {
            self.modal = None;
        } else if let Some(n) = next {
            if self.modal.is_some() {
                self.modal = Some(n);
            }
        }
    }
}

/// The key of an endpoint row's expanded state and preview: its file for
/// Collection Changes rows, its id otherwise.
pub fn row_key(endpoint: &Endpoint, reset_to_spec: bool) -> String {
    match (&endpoint.pathname, reset_to_spec) {
        (Some(p), true) => p.to_string_lossy().into_owned(),
        _ => endpoint.id.clone(),
    }
}

/// The lines one side of an endpoint diff shows for a section.
pub fn side_lines(v: Option<&Value>, section: &str) -> Vec<String> {
    use crate::transfer::js::{display_string, items, string_of};
    let Some(v) = v else {
        return vec![];
    };
    let req = &v["request"];
    let field_rows = |list: &Value, with_type: bool| -> Vec<String> {
        items(list)
            .into_iter()
            .map(|f| {
                let off = if f["enabled"] == Value::Bool(false) {
                    "~"
                } else {
                    ""
                };
                let kind = if with_type {
                    format!(" ({})", f["type"].as_str().unwrap_or("query"))
                } else {
                    String::new()
                };
                format!(
                    "{off}{}: {}{kind}",
                    string_of(&f["name"]),
                    display_string(&f["value"], "", 0)
                )
            })
            .collect()
    };
    let mode_rows = |block: &Value| -> Vec<String> {
        let mode = block["mode"].as_str().unwrap_or("none");
        if mode == "none" {
            return vec![];
        }
        let mut out = vec![format!("mode: {mode}")];
        match &block[mode] {
            Value::String(s) => out.extend(s.lines().map(str::to_owned)),
            Value::Array(_) => out.extend(field_rows(&block[mode], false)),
            Value::Object(m) => out.extend(
                m.iter()
                    .map(|(k, x)| format!("{k}: {}", display_string(x, "", 0))),
            ),
            _ => {}
        }
        out
    };
    match section {
        "Name" => v["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .map(|n| vec![n.to_owned()])
            .unwrap_or_default(),
        "URL" => vec![format!(
            "{} {}",
            req["method"].as_str().unwrap_or("").to_uppercase(),
            req["url"].as_str().unwrap_or("")
        )],
        "Parameters" => field_rows(&req["params"], true),
        "Headers" => field_rows(&req["headers"], false),
        "Authentication" => mode_rows(&req["auth"]),
        "Body" => mode_rows(&req["body"]),
        "Docs" => req["docs"]
            .as_str()
            .map(|d| d.lines().map(str::to_owned).collect())
            .unwrap_or_default(),
        _ => vec![],
    }
}

/// `openAPISectionHasChanges` of EndpointVisualDiff.
pub fn section_changed(section: &str, old: Option<&Value>, new: Option<&Value>) -> bool {
    let get = |v: Option<&Value>, p: &str| -> Value {
        v.map(|v| crate::transfer::js::path(v, p).clone())
            .unwrap_or(Value::Null)
    };
    let mode_of = |o: &Value, n: &Value| -> String {
        o["mode"]
            .as_str()
            .or(n["mode"].as_str())
            .unwrap_or("none")
            .to_owned()
    };
    match section {
        "Body" => {
            let (o, n) = (get(old, "request.body"), get(new, "request.body"));
            if o["mode"] != n["mode"] {
                return true;
            }
            let mode = mode_of(&o, &n);
            mode != "none" && o[mode.as_str()] != n[mode.as_str()]
        }
        "Authentication" => {
            let (o, n) = (get(old, "request.auth"), get(new, "request.auth"));
            if o["mode"] != n["mode"] {
                return true;
            }
            let mode = mode_of(&o, &n);
            if mode == "none" {
                return false;
            }
            let (oc, nc) = (&o[mode.as_str()], &n[mode.as_str()]);
            let fields: Vec<&str> = match mode.as_str() {
                "oauth2" => {
                    let grant = oc["grantType"]
                        .as_str()
                        .or(nc["grantType"].as_str())
                        .unwrap_or("");
                    let extra: &[&str] = match grant {
                        "authorization_code" => &[
                            "authorizationUrl",
                            "accessTokenUrl",
                            "refreshTokenUrl",
                            "callbackUrl",
                            "clientId",
                            "clientSecret",
                        ],
                        "implicit" => &["authorizationUrl", "callbackUrl"],
                        "password" => &[
                            "accessTokenUrl",
                            "refreshTokenUrl",
                            "clientId",
                            "clientSecret",
                        ],
                        "client_credentials" => &["accessTokenUrl", "clientId", "clientSecret"],
                        _ => &[],
                    };
                    ["grantType", "scope", "state"]
                        .iter()
                        .chain(extra)
                        .copied()
                        .collect()
                }
                "basic" | "digest" => vec!["username", "password"],
                "bearer" => vec!["token"],
                "apikey" => vec!["key", "value", "placement"],
                _ => return oc != nc,
            };
            fields.iter().any(|f| oc[*f] != nc[*f])
        }
        "URL" => {
            get(old, "request.url") != get(new, "request.url")
                || get(old, "request.method") != get(new, "request.method")
        }
        "Name" => get(old, "name") != get(new, "name"),
        "Parameters" => get(old, "request.params") != get(new, "request.params"),
        "Headers" => get(old, "request.headers") != get(new, "request.headers"),
        "Docs" => get(old, "request.docs") != get(new, "request.docs"),
        _ => false,
    }
}

pub const DIFF_SECTIONS: [&str; 7] = [
    "Name",
    "URL",
    "Parameters",
    "Headers",
    "Authentication",
    "Body",
    "Docs",
];

/// The sections an endpoint diff shows: those with content on a side and
/// a change (VisualDiffContent with hideUnchanged).
pub fn diff_sections(d: &EndpointDiff) -> Vec<&'static str> {
    DIFF_SECTIONS
        .into_iter()
        .filter(|s| {
            (!side_lines(d.old.as_ref(), s).is_empty() || !side_lines(d.new.as_ref(), s).is_empty())
                && section_changed(s, d.old.as_ref(), d.new.as_ref())
        })
        .collect()
}

fn visual_diff(ui: &mut Ui, d: &EndpointDiff, labels: (&str, &str), swap: bool) {
    let (left, right) = if swap {
        (d.new.as_ref(), d.old.as_ref())
    } else {
        (d.old.as_ref(), d.new.as_ref())
    };
    let sections = diff_sections(d);
    if sections.is_empty() {
        ui.label(RichText::new("No content to display").color(muted()));
        return;
    }
    let half = ((ui.available_width() - 16.) / 2.).max(80.);
    ui.horizontal(|ui| {
        for l in [labels.0, labels.1] {
            ui.allocate_ui(vec2(half, 18.), |ui| {
                ui.label(RichText::new(l).strong().color(muted()));
            });
        }
    });
    for s in sections {
        ui.label(RichText::new(s).strong());
        let (a, b) = (side_lines(left, s), side_lines(right, s));
        ui.horizontal_top(|ui| {
            for (lines, other, color) in [(&a, &b, red()), (&b, &a, green())] {
                ui.allocate_ui_with_layout(vec2(half, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(half);
                    for line in lines {
                        let text = RichText::new(line).monospace().size(12.);
                        ui.label(if other.contains(line) {
                            text
                        } else {
                            text.color(color)
                        });
                    }
                });
            }
        });
        ui.separator();
    }
}

/// The Spec Diff modal's body. The change Previous or Next moved to.
fn spec_diff(ui: &mut Ui, spec: &SpecDrift, current: usize) -> Option<usize> {
    ui.label(RichText::new("Spec Diff").size(15.).strong());
    let mut next = None;
    let diff: Arc<TextDiff> = spec.text_diff.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("Endpoint Changes:");
        if !spec.modified.is_empty() {
            ui.label(RichText::new(format!("Updated: {}", spec.modified.len())).color(warning()));
        }
        if !spec.added.is_empty() {
            ui.label(RichText::new(format!("Added: {}", spec.added.len())).color(green()));
        }
        if !spec.removed.is_empty() {
            ui.label(RichText::new(format!("Removed: {}", spec.removed.len())).color(red()));
        }
        if spec.version_changed {
            ui.label(format!(
                "v{} → v{}",
                spec.stored_version.as_deref().unwrap_or("?"),
                spec.new_version.as_deref().unwrap_or("")
            ));
        }
        if spec.text_diff.is_some() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = diff.blocks.len();
                if ui
                    .add_enabled(n > 0, Button::new("⌄ Next"))
                    .on_hover_text("Next change")
                    .clicked()
                {
                    next = Some(textdiff::wrap(current as isize + 1, n));
                }
                if ui
                    .add_enabled(n > 0, Button::new("⌃ Previous"))
                    .on_hover_text("Previous change")
                    .clicked()
                {
                    next = Some(textdiff::wrap(current as isize - 1, n));
                }
                ui.label(if n == 0 {
                    "No changes".to_owned()
                } else {
                    format!("{} of {n} changes", current + 1)
                });
            });
        }
    });
    let subtitle = if spec.stored_spec_missing {
        "The current spec file is missing. The full remote spec is shown below."
    } else {
        "Side-by-side diff of your current spec vs the updated spec from the spec URL."
    };
    ui.label(RichText::new(subtitle).color(muted()));
    if spec.text_diff.is_none() {
        ui.label("No text diff available.");
        return next;
    }
    let half = (ui.available_width() - 16.) / 2.;
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(half, 18.), |ui| {
            let left = if spec.stored_spec_missing {
                "Current Spec (missing)"
            } else {
                "Current Spec"
            };
            ui.label(RichText::new(left).strong());
        });
        ui.label(RichText::new("Updated Spec").strong());
    });
    if diff.rows.is_empty() {
        ui.label("No changes to display.");
        return next;
    }
    let active = diff.blocks.get(next.unwrap_or(current)).copied();
    let row_height = 18.;
    let mut area = ScrollArea::vertical()
        .max_height(460.)
        .id_salt("spec-diff-rows");
    if let Some((start, _)) = next.and(active) {
        area = area.vertical_scroll_offset((start as f32 * row_height - 200.).max(0.));
    }
    area.show_rows(ui, row_height, diff.rows.len(), |ui, range| {
        for i in range {
            let row = &diff.rows[i];
            let in_block = active.is_some_and(|(a, b)| i >= a && i <= b);
            ui.horizontal(|ui| {
                for (num, text, kind) in [
                    (row.left_num, &row.left, row.left_kind),
                    (row.right_num, &row.right, row.right_kind),
                ] {
                    let strength = if in_block { 0.25 } else { 0.12 };
                    let (fill, marker) = match kind {
                        LineKind::Del => (tint(red(), strength), "-"),
                        LineKind::Ins => (tint(green(), strength), "+"),
                        LineKind::Hunk => (tint(blue(), 0.1), ""),
                        LineKind::Empty => (rail(), ""),
                        LineKind::Ctx => (Color32::TRANSPARENT, " "),
                    };
                    Frame::new().fill(fill).show(ui, |ui| {
                        ui.set_width(half);
                        ui.set_height(row_height - 2.);
                        ui.horizontal(|ui| {
                            let n = num.map_or_else(String::new, |n| format!("{n:>5}"));
                            ui.label(RichText::new(n).monospace().size(11.).color(muted()));
                            ui.label(
                                RichText::new(format!("{marker} {text}"))
                                    .monospace()
                                    .size(12.),
                            );
                        });
                    });
                }
            });
        }
    });
    next
}

/// A spec tab's read: the text, the error, the source fetched from.
type Loaded = (Option<String>, Option<String>, Option<String>);

/// The read-only spec tab (OpenAPISpecTab).
pub struct SpecTab {
    pub content: Option<String>,
    pub error: Option<String>,
    /// The source the spec was fetched from, when no stored copy exists.
    pub remote: Option<String>,
    pub loading: bool,
    rx: Option<Receiver<Loaded>>,
}

/// `prettyPrintSpec` of the spec tab: JSON text indented, YAML as it is.
pub fn pretty_spec(content: &str) -> String {
    if !content.trim_start().starts_with('{') {
        return content.to_owned();
    }
    match super::merge::js_parse(content) {
        Some(v) => super::merge::js_json(&v, 2),
        None => content.to_owned(),
    }
}

impl SpecTab {
    /// Read the stored spec, or fetch it from the source when it is gone.
    pub fn open(root: PathBuf, specs: Option<Specs>, runtime: &tokio::runtime::Runtime) -> Self {
        let (tx, rx) = channel();
        let (r, rt) = (root.clone(), runtime.handle().clone());
        std::thread::spawn(move || {
            let stored = specs.as_ref().map(|s| s.read(&r));
            let result = match stored {
                Some(Ok(text)) => (Some(pretty_spec(&text)), None, None),
                other => {
                    let error = match other {
                        Some(Err(e)) => e.to_string(),
                        _ => "Spec file not found".into(),
                    };
                    let source = store::Config::load(&r)
                        .ok()
                        .and_then(|c| c.sync())
                        .map(|c| c.source_url)
                        .filter(|s| !s.is_empty());
                    // Only a source confirmed on this machine is fetched.
                    let source = source
                        .zip(specs.clone())
                        .filter(|(s, specs)| specs.consent(&r, s).is_some());
                    match source.map(|(s, specs)| (engine::fetch_valid(&rt, &specs, &r, &s), s)) {
                        Some((Ok(text), s)) => (Some(pretty_spec(&text)), None, Some(s)),
                        _ => (None, Some(error), None),
                    }
                }
            };
            let _ = tx.send(result);
        });
        Self {
            content: None,
            error: None,
            remote: None,
            loading: true,
            rx: Some(rx),
        }
    }

    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx {
            if let Ok((content, error, remote)) = rx.try_recv() {
                self.content = content;
                self.error = error;
                self.remote = remote;
                self.loading = false;
                self.rx = None;
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.poll();
        if self.loading {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Loading spec...").color(muted()))
            });
            return;
        }
        let Some(content) = &self.content else {
            let text = self
                .error
                .clone()
                .unwrap_or_else(|| "No spec file found. Sync your collection first.".into());
            ui.centered_and_justified(|ui| ui.label(RichText::new(text).color(muted())));
            return;
        };
        if let Some(url) = &self.remote {
            ui.label(
                RichText::new(format!("☁ Showing spec file from {url}."))
                    .size(12.)
                    .color(muted()),
            );
            ui.separator();
        }
        let mut text = content.as_str();
        ScrollArea::both()
            .id_salt("openapi-spec-text")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_width(f32::INFINITY),
                );
            });
    }
}

/// The header's update indicator for a collection, fed by the polling.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateState {
    pub configured: bool,
    pub auto_check: bool,
    pub interval_minutes: u64,
    pub has_updates: bool,
    pub error: Option<String>,
    pub last_checked: Option<std::time::Instant>,
}

/// `useOpenAPISyncPolling`: 10 seconds after start, then every 5 minutes,
/// each open collection with sync and auto-check on whose own interval has
/// passed is checked for a changed spec hash.
pub struct Poller {
    pub states: HashMap<PathBuf, UpdateState>,
    started: std::time::Instant,
    next: Option<std::time::Instant>,
    inflight: HashSet<PathBuf>,
    tx: Sender<(PathBuf, UpdateState)>,
    rx: Receiver<(PathBuf, UpdateState)>,
}

impl Default for Poller {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            states: HashMap::new(),
            started: std::time::Instant::now(),
            next: None,
            inflight: HashSet::new(),
            tx,
            rx,
        }
    }
}

pub const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5 * 60);
pub const FIRST_POLL: std::time::Duration = std::time::Duration::from_secs(10);

impl Poller {
    /// Read a collection's sync settings (no fetch) the first time it is
    /// seen, for the header icon.
    pub fn probe(&mut self, root: &Path) {
        if self.inflight.contains(root) || self.states.contains_key(root) {
            return;
        }
        self.spawn(root, None);
    }

    /// Read a collection's settings again (they changed).
    pub fn refresh(&mut self, root: &Path) {
        if !self.inflight.contains(root) {
            self.spawn(root, None);
        }
    }

    /// What the tab found by checking itself (`setCollectionUpdate`).
    pub fn set(&mut self, root: &Path, has_updates: bool, error: Option<String>) {
        let s = self.states.entry(root.to_owned()).or_default();
        s.has_updates = has_updates;
        s.error = error;
        s.last_checked = Some(std::time::Instant::now());
    }

    fn spawn(&mut self, root: &Path, check: Option<(tokio::runtime::Handle, Specs)>) {
        self.inflight.insert(root.to_owned());
        let (tx, root, previous) = (
            self.tx.clone(),
            root.to_owned(),
            self.states.get(root).cloned(),
        );
        std::thread::spawn(move || {
            let config = store::Config::load(&root)
                .ok()
                .and_then(|c| c.sync())
                .filter(|c| !c.source_url.is_empty());
            let mut state = previous.unwrap_or_default();
            state.configured = config.is_some();
            match &config {
                Some(c) => {
                    state.auto_check = c.auto_check;
                    state.interval_minutes = c.auto_check_interval;
                    // A source nobody confirmed on this machine is never
                    // polled (D-consent).
                    let check =
                        check.filter(|(_, specs)| specs.consent(&root, &c.source_url).is_some());
                    if let Some((rt, specs)) = check {
                        match engine::check_updates(
                            &rt,
                            &specs,
                            &root,
                            &c.source_url,
                            c.spec_hash.as_deref(),
                        ) {
                            Ok(has) => {
                                state.has_updates = has;
                                state.error = None;
                            }
                            Err(e) => {
                                state.has_updates = false;
                                state.error = Some(e);
                            }
                        }
                        state.last_checked = Some(std::time::Instant::now());
                    }
                }
                None => {
                    state.has_updates = false;
                    state.error = None;
                }
            }
            let _ = tx.send((root, state));
        });
    }

    /// Take results and start the checks that are due.
    pub fn tick(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        specs: Option<&Specs>,
        roots: &[PathBuf],
        now: std::time::Instant,
    ) {
        while let Ok((root, state)) = self.rx.try_recv() {
            self.inflight.remove(&root);
            self.states.insert(root, state);
        }
        let due = match self.next {
            None => now.duration_since(self.started) >= FIRST_POLL,
            Some(at) => now >= at,
        };
        if !due {
            return;
        }
        self.next = Some(now + POLL_INTERVAL);
        for root in roots {
            let Some(s) = self.states.get(root) else {
                continue;
            };
            if !s.configured || !s.auto_check || self.inflight.contains(root) {
                continue;
            }
            let interval = std::time::Duration::from_secs(s.interval_minutes.max(1) * 60);
            if s.last_checked
                .is_none_or(|t| now.duration_since(t) >= interval)
            {
                if let Some(specs) = specs {
                    self.spawn(root, Some((runtime.handle().clone(), specs.clone())));
                }
            }
        }
    }

    /// The header icon's tooltip and dot colour, for a collection that syncs.
    pub fn indicator(&self, root: &Path) -> Option<(&'static str, Option<Color32>)> {
        let s = self.states.get(root).filter(|s| s.configured)?;
        Some(if s.error.is_some() {
            ("OpenAPI Error", Some(red()))
        } else if s.has_updates {
            ("OpenAPI Updates Available", Some(warning()))
        } else {
            ("OpenAPI", None)
        })
    }

    /// Whether a read or check is running (tests wait on it).
    pub fn inflight(&self) -> bool {
        !self.inflight.is_empty()
    }

    /// Make the next tick due now (tests).
    #[cfg(test)]
    pub fn force_due(&mut self) {
        self.next = Some(std::time::Instant::now());
    }
}
