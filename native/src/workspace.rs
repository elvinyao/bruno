use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default, Serialize)]
pub struct Preferences {
    /// The active collection at the last exit.
    pub last: Option<PathBuf>,
    /// The open collections in the sidebar's order (B14). Files written
    /// before B14 have only `last`, which then is the one open collection.
    #[serde(default)]
    pub open: Vec<PathBuf>,
    #[serde(default)]
    pub selections: BTreeMap<PathBuf, Selection>,
    #[serde(default)]
    pub tabs: BTreeMap<PathBuf, crate::app::Snapshot>,
    /// The active global environment file of each workspace.
    #[serde(default)]
    pub global_environments: BTreeMap<PathBuf, String>,
    /// The workspaces besides the default one, and the active one (B14b).
    #[serde(default)]
    pub workspaces: crate::workspaces::Prefs,
    /// Bruno's Recents, newest first.
    #[serde(default)]
    pub recent_collections: Vec<crate::workspaces::Recent>,
    /// Collections whose "Migrate to YML" pill was dismissed (Bruno's
    /// localStorage `bruno.migrateToYmlPill.dismissed`, B22).
    #[serde(default)]
    pub migrate_pill_dismissed: Vec<PathBuf>,
    /// Preferences: Bruno's app-wide settings under its own keys.
    #[serde(flatten)]
    pub app: crate::prefs::AppPrefs,
}

/// Each part of the file is read on its own, so one bad value (a
/// mistyped preference, a stale tab) costs only that value: the rest of
/// the file, the last collection, tabs and selections included, is kept.
impl<'de> Deserialize<'de> for Preferences {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let serde_json::Value::Object(mut map) = value else {
            return Err(serde::de::Error::custom("preferences must be an object"));
        };
        fn entries<V: serde::de::DeserializeOwned>(
            value: Option<serde_json::Value>,
        ) -> BTreeMap<PathBuf, V> {
            let Some(serde_json::Value::Object(map)) = value else {
                return BTreeMap::new();
            };
            map.into_iter()
                .filter_map(|(key, value)| Some((key.into(), serde_json::from_value(value).ok()?)))
                .collect()
        }
        let last: Option<PathBuf> = map
            .remove("last")
            .and_then(|value| serde_json::from_value(value).ok());
        let open = match map.remove("open") {
            Some(serde_json::Value::Array(items)) => items
                .into_iter()
                .filter_map(|item| serde_json::from_value(item).ok())
                .collect(),
            _ => last.iter().cloned().collect(),
        };
        let selections = entries(map.remove("selections"));
        let tabs = entries(map.remove("tabs"));
        let global_environments = entries(map.remove("global_environments"));
        let workspaces = map
            .remove("workspaces")
            .map(|value| crate::workspaces::Prefs::lenient(&value))
            .unwrap_or_default();
        let recent_collections = match map.remove("recent_collections") {
            Some(serde_json::Value::Array(items)) => items
                .into_iter()
                .filter_map(|item| serde_json::from_value(item).ok())
                .collect(),
            _ => Vec::new(),
        };
        let migrate_pill_dismissed = match map.remove("migrate_pill_dismissed") {
            Some(serde_json::Value::Array(items)) => items
                .into_iter()
                .filter_map(|item| serde_json::from_value(item).ok())
                .collect(),
            _ => Vec::new(),
        };
        let app = crate::prefs::AppPrefs::lenient(&serde_json::Value::Object(map));
        Ok(Self {
            migrate_pill_dismissed,
            last,
            open,
            selections,
            tabs,
            global_environments,
            workspaces,
            recent_collections,
            app,
        })
    }
}

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// The collection's JavaScript sandbox choice: local CommonJS and JSON
    /// modules allowed. Kept locally per collection, as Bruno keeps
    /// `jsSandboxMode` in the app's own store, not in the collection.
    #[serde(default)]
    pub modules: bool,
    pub environment: Option<String>,
    pub dotenv: Option<String>,
    /// Only names explicitly shared with this collection are stored locally.
    #[serde(default)]
    pub system_keys: Vec<String>,
    /// The active global environment's file; chosen per workspace.
    #[serde(skip)]
    pub global: Option<PathBuf>,
    /// The active workspace's folder, whose `.env` is read under the
    /// collection's own (B14b: it follows the active workspace, as the
    /// global environments do); `None` in the default workspace.
    #[serde(skip)]
    pub workspace: Option<PathBuf>,
}

impl Selection {
    /// The active global environment's enabled variables, the lowest layer
    /// of every lookup. A missing file contributes nothing.
    pub fn global_fields(&self) -> Result<Vec<bruno_files::Field>> {
        let Some(path) = &self.global else {
            return Ok(Vec::new());
        };
        match bruno_files::read_environment(path) {
            Err(bruno_files::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(Vec::new())
            }
            result => Ok(result?.into_iter().filter(|f| f.enabled).collect()),
        }
    }

    /// The active global environment, the lowest variable layer.
    pub fn load_global(&self, state: &mut bruno_script::State) -> Result<()> {
        if let Some(path) = &self.global {
            state.scopes.global_env_name =
                path.file_stem().map(|s| s.to_string_lossy().into_owned());
            for field in self.global_fields()? {
                state.scopes.global_env.insert(field.name, field.value);
            }
        }
        Ok(())
    }

    pub fn load_environment(&self, root: &Path, state: &mut bruno_script::State) -> Result<()> {
        self.load_global(state)?;
        if let Some(name) = &self.environment {
            if Path::new(name).file_name() != Some(name.as_ref()) {
                bail!("Invalid environment name");
            }
            let directory = root.join("environments");
            if !directory.symlink_metadata()?.is_dir() {
                bail!("Expected a collection environments directory");
            }
            let path = directory.join(name);
            state.scopes.env_name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
            for field in bruno_files::read_environment(&path)?
                .into_iter()
                .filter(|f| f.enabled)
            {
                state.env.insert(field.name, field.value);
            }
        }
        for name in &self.system_keys {
            if let Ok(value) = std::env::var(name) {
                state.vars.insert(format!("process.env.{name}"), value);
            }
        }
        if let Some(dir) = &self.workspace {
            for field in dotenv(dir, ".env")? {
                state
                    .vars
                    .insert(format!("process.env.{}", field.name), field.value);
            }
        }
        for field in self.dotenv_fields(root)? {
            state
                .vars
                .insert(format!("process.env.{}", field.name), field.value);
        }
        Ok(())
    }

    /// The variable layers around a request, each read once:
    /// global, collection, environment, then folders outermost first
    /// (`scopes` as `read_inheritance` returns them), and `process.env`.
    /// Unreadable sources are skipped.
    fn editor_layers<'s>(&self, root: &Path, scopes: &'s [bruno_files::Scope]) -> EditorLayers<'s> {
        let has_collection = [
            "collection.bru",
            "opencollection.yml",
            "opencollection.yaml",
        ]
        .iter()
        .any(|name| root.join(name).is_file());
        let split = usize::from(has_collection && !scopes.is_empty());
        let (collection, folders) = scopes.split_at(split);
        let environment = self
            .environment
            .as_ref()
            .filter(|name| Path::new(name).file_name() == Some(name.as_ref()))
            .and_then(|name| {
                let path = root.join("environments").join(name);
                let (fields, secrets) = bruno_files::read_environment_with_secrets(&path).ok()?;
                let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                Some(((stem, fields), secrets))
            });
        let (environment, environment_secrets) = match environment {
            Some((env, secrets)) => (Some(env), secrets),
            None => (None, Vec::new()),
        };
        let global_secrets = self
            .global
            .as_deref()
            .and_then(|path| bruno_files::read_environment_with_secrets(path).ok())
            .map(|(_, secrets)| secrets)
            .unwrap_or_default();
        let mut process_env = BTreeMap::new();
        for name in &self.system_keys {
            if let Ok(value) = std::env::var(name) {
                process_env.insert(name.clone(), value);
            }
        }
        let workspace = self
            .workspace
            .as_deref()
            .and_then(|dir| dotenv(dir, ".env").ok())
            .unwrap_or_default();
        let selected = self.dotenv_fields(root).unwrap_or_default();
        for field in workspace.into_iter().chain(selected) {
            process_env.insert(field.name, field.value);
        }
        EditorLayers {
            global: self.global_fields().unwrap_or_default(),
            collection,
            environment,
            global_secrets,
            environment_secrets,
            folders,
            process_env,
        }
    }

    /// The variables a whole `{{reference}}` in the editor resolves against,
    /// layered as Bruno's `getAllVariables`.
    #[cfg(test)]
    pub fn editor_variables(
        &self,
        root: &Path,
        scopes: &[bruno_files::Scope],
    ) -> crate::vartype::Resolvable {
        self.editor_layers(root, scopes).variables()
    }

    /// The editors' variables from one read of the files: those whole
    /// `{{reference}}` values resolve against, and those the editors
    /// colour, complete and describe, each with its scope (request and
    /// runtime variables are added by the caller).
    pub fn editor_surroundings(
        &self,
        root: &Path,
        scopes: &[bruno_files::Scope],
    ) -> (crate::vartype::Resolvable, crate::codeedit::Known) {
        let layers = self.editor_layers(root, scopes);
        (layers.variables(), layers.known())
    }

    // A removed selection stays selected. Reload on every send so a restored
    // file works immediately, regardless of the file list refresh interval.
    pub fn dotenv_fields(&self, root: &Path) -> Result<Vec<bruno_files::Field>> {
        let name = self.dotenv.as_deref().unwrap_or(".env");
        dotenv(root, name)
    }
}

/// What [`Selection::editor_layers`] read, in layering order.
struct EditorLayers<'s> {
    global: Vec<bruno_files::Field>,
    collection: &'s [bruno_files::Scope],
    /// The environment's name and fields.
    environment: Option<(Option<String>, Vec<bruno_files::Field>)>,
    /// The names of the secret variables of the global and the collection
    /// environment (no values, D10).
    global_secrets: Vec<String>,
    environment_secrets: Vec<String>,
    folders: &'s [bruno_files::Scope],
    process_env: BTreeMap<String, String>,
}

impl EditorLayers<'_> {
    fn variables(&self) -> crate::vartype::Resolvable {
        use crate::vartype::add_fields;
        let mut vars = crate::vartype::Resolvable::new();
        add_fields(&mut vars, &self.global);
        for scope in self.collection {
            add_fields(&mut vars, &scope.vars);
        }
        if let Some((_, fields)) = &self.environment {
            add_fields(&mut vars, fields);
        }
        for scope in self.folders {
            add_fields(&mut vars, &scope.vars);
        }
        let env: serde_json::Map<String, serde_json::Value> = self
            .process_env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone().into()))
            .collect();
        vars.insert(
            "process".into(),
            serde_json::json!({ "env": serde_json::Value::Object(env) }),
        );
        vars
    }

    fn known(&self) -> crate::codeedit::Known {
        use crate::codeedit::Scope;
        let mut known = crate::codeedit::Known::default();
        known.add_fields(Scope::Global, &self.global);
        known.add_secret_names(
            Scope::Global,
            self.global_secrets.iter().map(String::as_str),
        );
        for scope in self.collection {
            known.add_fields(Scope::Collection, &scope.vars);
        }
        if let Some((name, fields)) = &self.environment {
            known.add_fields(Scope::Environment, fields);
            known.add_secret_names(
                Scope::Environment,
                self.environment_secrets.iter().map(String::as_str),
            );
            known.set_environment(name.clone());
        }
        for scope in self.folders {
            known.add_fields(Scope::Folder, &scope.vars);
        }
        known.set_process_env(self.process_env.clone());
        known
    }
}

fn dotenv(root: &Path, name: &str) -> Result<Vec<bruno_files::Field>> {
    match bruno_files::read_active_dotenv(root, name) {
        Err(bruno_files::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(Vec::new())
        }
        result => Ok(result?),
    }
}

/// The Bruno workspace above `root` that lists it, if any (the "Git
/// (workspace)" root of a collection).
pub fn workspace_dir(root: &Path) -> Option<PathBuf> {
    use crate::workspaces as wsm;
    let root = bruno_files::paths::canonical(root).ok()?;
    let key = wsm::path_key(&root);
    root.ancestors().skip(1).find_map(|dir| {
        let meta = dir.join(wsm::FILE).symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 1024 * 1024 {
            return None;
        }
        let config = wsm::open(dir).ok()?;
        wsm::members(dir, &config)
            .iter()
            .any(|m| wsm::path_key(&m.path) == key)
            .then(|| dir.to_owned())
    })
}

/// The preference folders of earlier test runs whose process has ended
/// (where the system lists processes in /proc).
#[cfg(test)]
fn remove_stale_test_folders() {
    let proc = Path::new("/proc");
    if !proc.join("self").exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix("bruno-native-tests-"))
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != std::process::id() && !proc.join(pid.to_string()).exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

impl Preferences {
    pub(crate) fn path() -> Option<PathBuf> {
        // Tests keep their preferences out of the user's, in a folder of
        // the test process.
        #[cfg(test)]
        {
            static CLEAN: std::sync::Once = std::sync::Once::new();
            CLEAN.call_once(remove_stale_test_folders);
            Some(
                std::env::temp_dir()
                    .join(format!("bruno-native-tests-{}", std::process::id()))
                    .join("preferences.json"),
            )
        }
        #[cfg(not(test))]
        {
            Some(
                directories::ProjectDirs::from("com", "Bruno", "Bruno Native")?
                    .config_dir()
                    .join("preferences.json"),
            )
        }
    }
    #[cfg(test)]
    pub fn load() -> Self {
        Self::path()
            .map(|p| Self::load_from(&p).0)
            .unwrap_or_default()
    }

    /// The preferences and, when the file could not be read as
    /// preferences, a message: the file is kept as `preferences.json.bak`
    /// before the defaults are ever saved over it.
    pub fn load_reporting() -> (Self, Option<String>) {
        match Self::path() {
            Some(p) => Self::load_from(&p),
            None => (Self::default(), None),
        }
    }

    pub(crate) fn load_from(path: &Path) -> (Self, Option<String>) {
        writer::flush();
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => {
                return (
                    Self::default(),
                    Some(format!(
                        "Could not read your preferences ({e}); defaults are used."
                    )),
                )
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(prefs) => (prefs, None),
            Err(_) => {
                let backup = Self::backup_path(path);
                let kept = bruno_files::atomic::replace(
                    &backup,
                    &bytes,
                    bruno_files::atomic::Access::Private,
                )
                .is_ok();
                let message = if kept {
                    format!(
                        "Your preferences could not be read and were reset; the old file is kept as {}.",
                        backup.display()
                    )
                } else {
                    "Your preferences could not be read and were reset.".into()
                };
                (Self::default(), Some(message))
            }
        }
    }

    /// Where an unreadable preferences file is kept.
    pub(crate) fn backup_path(path: &Path) -> PathBuf {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(".bak");
        path.with_file_name(name)
    }

    /// Queue the preferences for the writer thread and return at once:
    /// the app saves them on every collection switch, and a synced replace
    /// takes tens of milliseconds on Windows, which the UI thread must not
    /// wait for. A write that failed since the last save is reported here.
    pub fn save(&self) -> Result<()> {
        self.save_in(Self::path().context("No configuration folder")?)
    }

    /// [Preferences::save] to `path`.
    pub fn save_in(&self, path: PathBuf) -> Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if let Some(error) = writer::queue(path, bytes) {
            bail!(error);
        }
        Ok(())
    }

    /// Wait until every queued save is on disk (before quitting).
    pub fn flush() {
        writer::flush();
    }

    /// Write now, on this thread (tests).
    #[cfg(test)]
    pub(crate) fn save_to(&self, path: &Path) -> Result<()> {
        write_preferences(path, &serde_json::to_vec(self)?)
    }
}

/// Staged, synced to disk, then renamed over the file, so a crash leaves
/// the old preferences or the new ones.
fn write_preferences(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("No configuration folder")?;
    fs::create_dir_all(dir)?;
    bruno_files::atomic::replace(path, bytes, bruno_files::atomic::Access::Private)?;
    Ok(())
}

/// The preferences' writer thread. Only the newest bytes for a file are
/// kept while an older write runs; reads in this process and quitting wait
/// for the queue, so nothing reads or leaves behind a stale file.
mod writer {
    use std::{
        collections::BTreeMap,
        path::PathBuf,
        sync::{Condvar, Mutex, MutexGuard, PoisonError},
    };

    struct Queue {
        pending: BTreeMap<PathBuf, Vec<u8>>,
        writing: bool,
        started: bool,
        /// The last failed write of each file, until its next save.
        errors: BTreeMap<PathBuf, String>,
    }

    static QUEUE: Mutex<Queue> = Mutex::new(Queue {
        pending: BTreeMap::new(),
        writing: false,
        started: false,
        errors: BTreeMap::new(),
    });
    static CHANGED: Condvar = Condvar::new();

    fn lock() -> MutexGuard<'static, Queue> {
        QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queue `bytes` for `path`; the error of a write of `path` that
    /// failed since its last save, if any.
    pub(super) fn queue(path: PathBuf, bytes: Vec<u8>) -> Option<String> {
        let mut queue = lock();
        let error = queue.errors.remove(&path);
        queue.pending.insert(path, bytes);
        if !queue.started {
            let spawned = std::thread::Builder::new()
                .name("preferences".into())
                .spawn(run);
            match spawned {
                Ok(_) => queue.started = true,
                Err(_) => {
                    // No thread: write here rather than lose the save.
                    let pending = std::mem::take(&mut queue.pending);
                    drop(queue);
                    let failed = pending.iter().find_map(|(path, bytes)| {
                        super::write_preferences(path, bytes)
                            .err()
                            .map(|error| format!("{error:#}"))
                    });
                    return error.or(failed);
                }
            }
        }
        CHANGED.notify_all();
        error
    }

    pub(super) fn flush() {
        let mut queue = lock();
        while queue.started && (queue.writing || !queue.pending.is_empty()) {
            queue = CHANGED.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn run() {
        let mut queue = lock();
        loop {
            let Some((path, bytes)) = queue.pending.pop_first() else {
                queue = CHANGED.wait(queue).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            queue.writing = true;
            drop(queue);
            let result = super::write_preferences(&path, &bytes);
            queue = lock();
            queue.writing = false;
            match result {
                Ok(()) => {
                    queue.errors.remove(&path);
                }
                Err(error) => {
                    queue.errors.insert(path, format!("{error:#}"));
                }
            }
            CHANGED.notify_all();
        }
    }
}

#[derive(Default)]
pub struct Tree {
    pub scope: Box<bruno_files::Scope>,
    pub scope_error: Option<String>,
    pub title: String,
    pub rows: Vec<Row>,
    pub environments: Vec<String>,
    pub dotenv: Vec<String>,
    /// Every tag in the collection, gathered once per scan.
    tags: Arc<[String]>,
    /// The tags last looked up for one request, kept between frames.
    inherited: Mutex<Option<(PathBuf, InheritedTags)>>,
    /// Request files that could not be read as a request (Bruno's
    /// `item.error`), in sidebar order (B23).
    pub invalid: Vec<InvalidFile>,
    /// How many of [`Tree::invalid`] are under each folder, the root
    /// included.
    invalid_counts: HashMap<PathBuf, usize>,
}

/// A request file that failed to load: Bruno's item with `error`, listed
/// on the Overview under "Following requests were not loaded" and
/// counted by the sidebar's InvalidFilesBadge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidFile {
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: u64,
    /// Why it could not be read.
    pub message: String,
}

/// Bruno's watcher leaves files from this size on as unparsed
/// placeholders (MAX_FILE_SIZE, 2.5 MB). The scan does not parse them
/// either; this app opens them in full when asked.
pub const MAX_CHECKED_SIZE: u64 = 2_621_440;

/// Whether Bruno loads `path` as a request, or why not ([`crate::brucheck`]:
/// bruno-lang's grammar for .bru, parseItem's checks for .yml). Files from
/// [`MAX_CHECKED_SIZE`] on, links and folders are not checked.
pub fn check_request(path: &Path) -> Option<InvalidFile> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() >= MAX_CHECKED_SIZE {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let bru = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bru"));
    let message = crate::brucheck::rejects(&text, !bru)?;
    Some(InvalidFile {
        path: path.to_owned(),
        size: meta.len(),
        message,
    })
}

/// What the validity check last found for one file, kept while its size
/// and modification time stay the same.
#[derive(Clone)]
struct Checked {
    len: u64,
    modified: Option<std::time::SystemTime>,
    invalid: Option<InvalidFile>,
}

/// The validity check's answers by file, so a scan after one save parses
/// only that file again (B23).
#[derive(Default)]
pub struct ValidityCache(Mutex<HashMap<PathBuf, Checked>>);

/// The outcome of one validity check: the invalid files in order and how
/// many files were parsed (not answered from the cache).
#[derive(Debug, Default)]
pub struct Validity {
    pub invalid: Vec<InvalidFile>,
    pub parsed: usize,
}

/// Tests: the check of this file panics.
#[cfg(test)]
static PANIC_ON: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub fn panic_on_check(path: Option<PathBuf>) {
    *PANIC_ON.lock().unwrap_or_else(|e| e.into_inner()) = path;
}

/// [`check_request`], with a file whose check panicked counted invalid.
fn check_request_caught(path: &Path) -> Option<InvalidFile> {
    std::panic::catch_unwind(|| {
        #[cfg(test)]
        if PANIC_ON
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(path)
        {
            panic!("a test panic in the check");
        }
        check_request(path)
    })
    .unwrap_or_else(|payload| {
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "The file could not be read".into());
        Some(InvalidFile {
            path: path.to_owned(),
            size: fs::metadata(path).map_or(0, |m| m.len()),
            message,
        })
    })
}

/// One path through the cache: its answer, and whether it was parsed.
fn check_cached(path: &Path, cache: &ValidityCache) -> (Option<InvalidFile>, bool) {
    let meta = fs::symlink_metadata(path).ok();
    let key = meta.as_ref().map(|m| (m.len(), m.modified().ok()));
    if let Some((len, modified)) = key {
        let known = cache.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = known
            .get(path)
            .filter(|c| c.len == len && c.modified == modified)
        {
            return (hit.invalid.clone(), false);
        }
    }
    let invalid = check_request_caught(path);
    if let Some((len, modified)) = key {
        cache.0.lock().unwrap_or_else(|e| e.into_inner()).insert(
            path.to_owned(),
            Checked {
                len,
                modified,
                invalid: invalid.clone(),
            },
        );
    }
    (invalid, true)
}

/// [`check_requests_counted`] without the count (tests).
#[cfg(test)]
pub fn check_requests(
    paths: &[PathBuf],
    cache: &ValidityCache,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Validity> {
    check_requests_counted(
        paths,
        cache,
        cancel,
        &std::sync::atomic::AtomicUsize::new(0),
    )
}

/// [`check_request`] for every path, on a few threads at once, in order,
/// answering unchanged files from `cache`. `None` once `cancel` is set
/// (a newer scan superseded this one). The files read so far are counted
/// in `done` (the Overview's "X out of Y requests in the collection
/// loaded", B24).
pub fn check_requests_counted(
    paths: &[PathBuf],
    cache: &ValidityCache,
    cancel: &std::sync::atomic::AtomicBool,
    done: &std::sync::atomic::AtomicUsize,
) -> Option<Validity> {
    use std::sync::atomic::Ordering;
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 8)
        .min(paths.len().div_ceil(32).max(1));
    let chunk = paths.len().div_ceil(workers).max(1);
    let run = |part: &[PathBuf]| -> Option<Vec<(Option<InvalidFile>, bool)>> {
        let mut out = Vec::with_capacity(part.len());
        for path in part {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            out.push(check_cached(path, cache));
            done.fetch_add(1, Ordering::Relaxed);
        }
        Some(out)
    };
    let parts: Vec<Option<Vec<_>>> = if workers == 1 {
        vec![run(paths)]
    } else {
        std::thread::scope(|scope| {
            let handles: Vec<_> = paths
                .chunks(chunk)
                .map(|part| scope.spawn(move || run(part)))
                .collect();
            // check_cached catches each file's panic; a worker that still
            // fails only loses this check, not the app.
            handles
                .into_iter()
                .map(|h| h.join().ok().flatten())
                .collect()
        })
    };
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut validity = Validity::default();
    for part in parts {
        for (invalid, parsed) in part? {
            validity.parsed += usize::from(parsed);
            validity.invalid.extend(invalid);
        }
    }
    // Files gone from the collection leave the cache.
    let keep: HashSet<&PathBuf> = paths.iter().collect();
    cache
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|path, _| keep.contains(path));
    Some(validity)
}

/// Bruno's RequestsNotLoaded size: KB under 1 MB, MB under 1 GB, else
/// GB, rounded to two places (`{size} {unit}`).
pub fn size_label(bytes: u64) -> String {
    let megabytes = bytes as f64 / (1024. * 1024.);
    let (value, unit) = if megabytes < 1. {
        (megabytes * 1024., "KB")
    } else if megabytes < 1024. {
        (megabytes, "MB")
    } else {
        (megabytes / 1024., "GB")
    };
    let rounded = (value * 100.).round() / 100.;
    format!("{} {unit}", js_number(rounded))
}

/// A number as JavaScript prints it (no trailing `.0`).
fn js_number(value: f64) -> String {
    if value.fract() == 0. {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.2}");
        text.trim_end_matches('0').to_owned()
    }
}

/// Tags with the title of the folder that sets each.
pub type InheritedTags = Arc<[(String, String)]>;

pub struct Row {
    pub path: PathBuf,
    pub directory: bool,
    pub name: String,
    pub title: String,
    pub method: String,
    pub depth: usize,
    /// Request or folder tags (`meta.tags` / `info.tags`).
    pub tags: Vec<String>,
    /// The names of an HTTP request's response examples (B16).
    pub examples: Vec<String>,
    /// A request's URL, for global search (B23).
    pub url: String,
    /// A request's method badge in global search (B23).
    pub search_method: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Info {
    name: String,
    seq: String,
    #[serde(rename = "type")]
    kind: String,
    tags: Tags,
}

/// Tags read leniently: a malformed list must not hide the item's label.
#[derive(Default)]
struct Tags(Vec<String>);

impl<'de> Deserialize<'de> for Tags {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Item {
            Text(String),
            Other(serde::de::IgnoredAny),
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum List {
            Items(Vec<Item>),
            Other(serde::de::IgnoredAny),
        }
        Ok(Self(match List::deserialize(deserializer)? {
            List::Items(items) => items
                .into_iter()
                .filter_map(|item| match item {
                    Item::Text(tag) if !tag.trim().is_empty() => Some(tag),
                    _ => None,
                })
                .collect(),
            List::Other(_) => vec![],
        }))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Http {
    method: String,
    body: Option<Body>,
    url: Text,
}

/// A text field read leniently: anything but a string reads as empty.
#[derive(Default)]
struct Text(String);

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Value {
            Text(String),
            Other(serde::de::IgnoredAny),
        }
        Ok(Self(match Value::deserialize(deserializer)? {
            Value::Text(text) => text,
            Value::Other(_) => String::new(),
        }))
    }
}

/// The `graphql:` / `grpc:` / `websocket:` block of a .yml request,
/// for its URL and method (global search, B23).
#[derive(Default, Deserialize)]
#[serde(default)]
struct Transport {
    url: Text,
    method: Text,
}

#[derive(Deserialize)]
struct Body {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Label {
    info: Info,
    http: Http,
    graphql: Option<Lenient<Transport>>,
    grpc: Option<Lenient<Transport>>,
    #[serde(alias = "ws")]
    websocket: Option<Lenient<Transport>>,
}

/// A block read leniently: anything that does not read as `T` reads as
/// its default.
#[derive(Default)]
struct Lenient<T>(T);

impl<'de, T: Deserialize<'de> + Default> Deserialize<'de> for Lenient<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Value<T> {
            Known(T),
            Other(serde::de::IgnoredAny),
        }
        Ok(Self(match Value::<T>::deserialize(deserializer)? {
            Value::Known(value) => value,
            Value::Other(_) => T::default(),
        }))
    }
}

impl Label {
    fn method(&self) -> String {
        let kind = self.info.kind.to_ascii_lowercase();
        let body = self.http.body.as_ref().and_then(|b| b.kind.as_deref());
        if matches!(kind.as_str(), "websocket" | "ws") || self.websocket.is_some() {
            "WS".into()
        } else if kind == "grpc" || self.grpc.is_some() {
            "GRPC".into()
        } else if kind == "graphql" || self.graphql.is_some() || body == Some("graphql") {
            "GQL".into()
        } else {
            let method = self.http.method.trim();
            if method.len() <= 32 && method.bytes().all(|c| c.is_ascii_graphic()) {
                method.to_ascii_uppercase()
            } else {
                String::new()
            }
        }
    }

    /// The request's URL (Bruno's `item.request.url`).
    fn url(&self) -> String {
        [&self.websocket, &self.grpc, &self.graphql]
            .into_iter()
            .flatten()
            .map(|t| t.0.url.0.as_str())
            .find(|url| !url.is_empty())
            .unwrap_or(&self.http.url.0)
            .trim()
            .to_owned()
    }

    /// The method badge of a global search result: the request's method,
    /// as Bruno's search reads `item.request.method` (its `request.type`
    /// check for gRPC never holds, so a gRPC request shows its method
    /// path); none for WebSocket. Upper-cased, `-` as a space, when shown.
    fn search_method(&self, method: &str) -> String {
        match method {
            "WS" => String::new(),
            "GRPC" => self
                .grpc
                .as_ref()
                .map(|t| t.0.method.0.trim().to_uppercase())
                .unwrap_or_default(),
            "GQL" => {
                let method = self
                    .graphql
                    .as_ref()
                    .map(|t| t.0.method.0.trim())
                    .filter(|m| !m.is_empty())
                    .unwrap_or(self.http.method.trim());
                if method.is_empty() {
                    "POST".into()
                } else {
                    method.to_ascii_uppercase()
                }
            }
            other => other.to_owned(),
        }
    }

    // Only block headers and fields in meta and the transport block matter.
    // Nested examples, scripts and JSON may contain their own method or name.
    fn bru(text: &str) -> Self {
        let mut label = Self::default();
        let mut block = "";
        let mut transport = false;
        // Tags of a `tags: [` list, kept only once its `]` closes it.
        let mut tags: Option<Vec<String>> = None;
        for line in text.lines() {
            if let Some(list) = tags.as_mut() {
                let item = line.trim();
                if item == "]" {
                    label.info.tags.0 = tags.take().unwrap_or_default();
                    continue;
                }
                if item.is_empty() {
                    continue;
                }
                if bruno_files::valid_list_item(item) {
                    list.push(item.into());
                    continue;
                }
                // Not a list item: the list was never closed, so this line is
                // read as the file's own again.
                tags = None;
            }
            if block.is_empty() {
                let line = line.trim();
                if line.starts_with('#') || line.starts_with("//") {
                    continue;
                }
                let Some(header) = line.strip_suffix('{') else {
                    continue;
                };
                block = header.trim_end();
                match block {
                    "get" | "post" | "put" | "patch" | "delete" | "head" | "options"
                    | "connect" | "trace" => label.http.method = block.into(),
                    "ws" | "websocket" | "grpc" | "graphql" => label.info.kind = block.into(),
                    "meta" | "http" => {}
                    _ => block = "skip",
                }
            } else if line.trim_end() == "}" {
                // The transport block (method, URL) is
                // read whole before the scan stops (B23 global search).
                transport |= !matches!(block, "meta" | "skip");
                if !label.info.name.is_empty() && transport {
                    break;
                }
                block = "";
            } else if let Some((key, value)) = line.split_once(':') {
                let value = value.trim();
                match (block, key.trim()) {
                    ("meta", "name") => label.info.name = value.into(),
                    ("meta", "seq") => label.info.seq = value.into(),
                    ("meta", "tags") if value == "[" => tags = Some(vec![]),
                    ("meta", "type") => label.info.kind = value.into(),
                    ("http", "method") => label.http.method = value.into(),
                    ("meta" | "skip", _) => {}
                    (_, "url") => label.http.url = Text(value.into()),
                    ("grpc", "method") => {
                        label.grpc.get_or_insert_with(Default::default).0.method =
                            Text(value.into())
                    }
                    (_, "body") if block != "skip" && value == "graphql" => {
                        label.info.kind = "graphql".into()
                    }
                    _ => {}
                }
            }
        }
        label
    }

    fn read(path: &Path) -> Option<Self> {
        // Keep scan work bounded even for requests with large embedded bodies.
        // A label failure must never hide a file or abort a sibling scan.
        const LIMIT: usize = 32 * 1024;
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let mut bytes = vec![0; meta.len().min(LIMIT as u64) as usize];
        fs::File::open(path).ok()?.read_exact(&mut bytes).ok()?;
        if meta.len() > LIMIT as u64 {
            bytes.truncate(bytes.iter().rposition(|&b| b == b'\n')?);
        }
        let text = std::str::from_utf8(&bytes)
            .ok()?
            .trim_start_matches('\u{feff}');
        match path.extension()?.to_str()? {
            "bru" => Some(Self::bru(text)),
            "json" => Some(Self {
                info: serde_json::from_str(text).ok()?,
                ..Self::default()
            }),
            _ => serde_yaml_ng::from_str(text).ok(),
        }
    }

    fn scope(dir: &Path, names: &[&str]) -> Self {
        names
            .iter()
            .filter_map(|name| Self::read(&dir.join(name)))
            .find(|label| !label.info.name.trim().is_empty() || !label.info.seq.is_empty())
            .unwrap_or_default()
    }

    fn title(&self, fallback: &str) -> String {
        let title = self.info.name.trim();
        if title.is_empty() || title.chars().any(char::is_control) {
            fallback.to_owned()
        } else {
            title.to_owned()
        }
    }
}

pub(crate) fn is_request(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("bru" | "yml" | "yaml")
    ) && !matches!(
        path.file_stem().and_then(|s| s.to_str()),
        Some("collection" | "folder" | "opencollection" | "workspace")
    )
}

/// The display name and sidebar sequence of a request or folder, as Bruno
/// reads them for ordering: a request without a sequence counts as 1, a
/// folder without one is unsequenced.
pub(crate) fn item_order(path: &Path, directory: bool) -> (String, Option<usize>) {
    let label = if directory {
        Label::scope(path, &["folder.bru", "folder.yml", "folder.yaml"])
    } else {
        Label::read(path).unwrap_or_default()
    };
    let raw = label.info.seq.trim();
    let seq = if !directory && raw.is_empty() {
        Some(1)
    } else {
        raw.parse::<usize>().ok().filter(|n| *n > 0)
    };
    let fallback = if directory {
        path.file_name()
    } else {
        path.file_stem()
    }
    .unwrap_or_default()
    .to_string_lossy();
    (label.title(&fallback), seq)
}

impl Row {
    fn scan(
        path: PathBuf,
        name: String,
        directory: bool,
        depth: usize,
    ) -> Result<(Option<usize>, Self)> {
        let label = if directory {
            Label::scope(&path, &["folder.bru", "folder.yml", "folder.yaml"])
        } else {
            Label::read(&path).unwrap_or_default()
        };
        let seq = label.info.seq.parse::<usize>().ok().filter(|n| *n > 0);
        let fallback = if directory {
            &name
        } else {
            path.file_stem().and_then(|s| s.to_str()).unwrap_or(&name)
        };
        let title = label.title(fallback);
        let method = if directory {
            String::new()
        } else {
            label.method()
        };
        // Bruno lists examples under HTTP requests only.
        let examples = if directory || matches!(method.as_str(), "WS" | "GRPC" | "GQL") {
            vec![]
        } else {
            bruno_files::example_names(&path)
        };
        let (url, search_method) = if directory {
            Default::default()
        } else {
            (label.url(), label.search_method(&method))
        };
        let row = Self {
            path,
            directory,
            name,
            title,
            method,
            depth,
            tags: label.info.tags.0,
            examples,
            url,
            search_method,
        };
        Ok((seq, row))
    }
}

impl Tree {
    /// Every tag used by a request or folder, for tag suggestions.
    pub fn all_tags(&self) -> Arc<[String]> {
        self.tags.clone()
    }

    fn gather_tags(&self) -> Arc<[String]> {
        let mut tags: Vec<String> = self.rows.iter().flat_map(|row| row.tags.clone()).collect();
        tags.sort();
        tags.dedup();
        tags.into()
    }

    /// Tags a request inherits from its folders, outermost first, each with
    /// the title of the first folder that sets it. The last answer is kept, so
    /// asking every frame for the same request does not walk the tree again.
    pub fn inherited_tags(&self, request: &Path) -> Arc<[(String, String)]> {
        let mut cached = self.inherited.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((path, tags)) = cached.as_ref() {
            if path == request {
                return tags.clone();
            }
        }
        let tags: Arc<[(String, String)]> = self.find_inherited_tags(request).into();
        *cached = Some((request.to_path_buf(), tags.clone()));
        tags
    }

    fn find_inherited_tags(&self, request: &Path) -> Vec<(String, String)> {
        let mut sources: Vec<(String, String)> = vec![];
        let mut folders: Vec<&Row> = self
            .rows
            .iter()
            .filter(|row| row.directory && request.starts_with(&row.path) && request != row.path)
            .collect();
        folders.sort_by_key(|row| row.path.components().count());
        for folder in folders {
            for tag in &folder.tags {
                if !sources.iter().any(|(known, _)| known == tag) {
                    sources.push((tag.clone(), folder.title.clone()));
                }
            }
        }
        sources
    }

    /// How many invalid request files are under `dir` (a folder or the
    /// collection root).
    pub fn invalid_count(&self, dir: &Path) -> usize {
        self.invalid_counts.get(dir).copied().unwrap_or(0)
    }

    /// The request files of the tree, in sidebar order: what the validity
    /// check reads.
    /// Only files with the collection format's extension count, as
    /// Bruno's hasRequestExtension (a docker-compose.yml in a .bru
    /// collection is not a request there).
    pub fn request_paths(&self, root: &Path) -> Vec<PathBuf> {
        let extension = crate::fsops::Format::of(root).extension();
        self.rows
            .iter()
            .filter(|row| !row.directory)
            .filter(|row| {
                row.path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(extension))
            })
            .map(|row| row.path.clone())
            .collect()
    }

    /// Tests: run the validity check here and now, with no cache (the app
    /// runs it as a background job after each scan).
    #[cfg(test)]
    pub fn check_invalid(&mut self, root: &Path) {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let found = check_requests(
            &self.request_paths(root),
            &ValidityCache::default(),
            &cancel,
        )
        .map(|v| v.invalid)
        .unwrap_or_default();
        self.set_invalid(root, found);
    }

    /// Invalid files of an earlier tree that this one still lists: kept
    /// until this tree's own check answers, so badges do not blink.
    pub fn keep_invalid(&mut self, root: &Path, earlier: &Self) {
        let present: HashSet<&Path> = self
            .rows
            .iter()
            .filter(|row| !row.directory)
            .map(|row| row.path.as_path())
            .collect();
        let kept = earlier
            .invalid
            .iter()
            .filter(|f| present.contains(f.path.as_path()))
            .cloned()
            .collect();
        self.set_invalid(root, kept);
    }

    pub fn set_invalid(&mut self, root: &Path, invalid: Vec<InvalidFile>) {
        let mut counts = HashMap::new();
        for file in &invalid {
            for dir in file.path.ancestors().skip(1) {
                *counts.entry(dir.to_owned()).or_insert(0) += 1;
                if dir == root {
                    break;
                }
            }
        }
        self.invalid_counts = counts;
        self.invalid = invalid;
    }

    pub fn scan(root: &Path) -> Result<Self> {
        let config = Label::scope(
            root,
            &[
                "bruno.json",
                "opencollection.yml",
                "opencollection.yaml",
                "collection.bru",
            ],
        );
        let mut tree = Self {
            title: config.title(
                &root
                    .file_name()
                    .unwrap_or(root.as_os_str())
                    .to_string_lossy(),
            ),
            ..Self::default()
        };
        match bruno_files::read_collection(root) {
            Ok(scope) => tree.scope = Box::new(scope),
            Err(error) => tree.scope_error = Some(error.to_string()),
        }
        // Bruno hides what the collection's ignore list names (B19).
        let ignore = crate::collconfig::ignore_list(root);
        tree.visit(root, root, 0, &ignore)?;
        tree.tags = tree.gather_tags();
        crate::envmodel::sort_files(&mut tree.environments);
        tree.dotenv.sort();
        Ok(tree)
    }
    fn visit(&mut self, root: &Path, dir: &Path, depth: usize, ignore: &[String]) -> Result<()> {
        if depth > 64 {
            bail!("Collection exceeds 64 folder levels")
        }
        let mut folders = Vec::new();
        let mut files = Vec::new();
        for entry in fs::read_dir(dir).with_context(|| format!("Cannot read {}", dir.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if depth == 0 && kind.is_file() && bruno_files::valid_dotenv_name(&name) {
                self.dotenv.push(name);
                continue;
            }
            if name.starts_with('.') || name == "node_modules" || kind.is_symlink() {
                continue;
            }
            if crate::collconfig::is_ignored_path(root, ignore, &path) {
                continue;
            }
            if kind.is_dir() && name == "environments" {
                if depth == 0 {
                    for env in fs::read_dir(path)? {
                        let env = env?;
                        if env.file_type()?.is_file() && is_request(&env.path()) {
                            self.environments
                                .push(env.file_name().to_string_lossy().into_owned());
                        }
                    }
                }
                continue;
            }
            if kind.is_dir() || (kind.is_file() && is_request(&path)) {
                let (seq, row) = Row::scan(path, name, kind.is_dir(), depth)?;
                if row.directory {
                    folders.push((seq.unwrap_or_default(), row));
                } else {
                    // Bruno requests default to sequence 1. Preserve the original
                    // filename order within a sequence, including in the runner.
                    files.push((seq.unwrap_or(1), row));
                }
            }
        }
        for folder in ordered_folders(folders) {
            let index = self.rows.len();
            let path = folder.path.clone();
            self.rows.push(folder);
            self.visit(root, &path, depth + 1, ignore)?;
            // Skip unrelated empty directories, but keep folders that Bruno
            // created (they carry a folder file) so new folders are visible.
            let bruno_folder = ["folder.bru", "folder.yml", "folder.yaml"]
                .iter()
                .any(|name| fs::symlink_metadata(path.join(name)).is_ok_and(|m| m.is_file()));
            if self.rows.len() == index + 1 && !bruno_folder {
                self.rows.pop();
            }
        }
        files.sort_unstable_by(|(a, left), (b, right)| {
            a.cmp(b).then_with(|| left.path.cmp(&right.path))
        });
        self.rows.extend(files.into_iter().map(|(_, row)| row));
        Ok(())
    }

    pub fn visible(&self, query: &str, closed: &HashSet<PathBuf>) -> Vec<usize> {
        let query = query.to_lowercase();
        if !query.is_empty() {
            return self.search(&query);
        }
        let mut hidden = None;
        let mut rows = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if hidden.is_some_and(|depth| row.depth > depth) {
                continue;
            }
            hidden = (row.directory && closed.contains(&row.path)).then_some(row.depth);
            rows.push(i);
        }
        rows
    }

    /// Bruno's doesRequestMatchSearchText for a request row, and the
    /// folder-name half of doesFolderHaveItemsMatchSearchText for a
    /// folder row: `needle` (lower case) in the name or a request's URL.
    fn own_match(row: &Row, needle: &str) -> bool {
        row.title.to_lowercase().contains(needle)
            || !row.directory && row.url.to_lowercase().contains(needle)
    }

    /// Bruno's flattenSidebarTree while searching: the tree keeps its
    /// levels, every folder is open, a folder shows when its name or
    /// anything under it matches, and a request when it matches itself.
    fn search(&self, needle: &str) -> Vec<usize> {
        let mut shown = vec![false; self.rows.len()];
        let mut open: Vec<usize> = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            while open
                .last()
                .is_some_and(|&f| self.rows[f].depth >= row.depth)
            {
                open.pop();
            }
            if Self::own_match(row, needle) {
                shown[i] = true;
                // Its folders show too; once one is, those above it are.
                for &folder in open.iter().rev() {
                    if std::mem::replace(&mut shown[folder], true) {
                        break;
                    }
                }
            }
            if row.directory {
                open.push(i);
            }
        }
        (0..self.rows.len()).filter(|&i| shown[i]).collect()
    }

    /// Bruno's search match count (search_index_count_requests_in_collection):
    /// the requests whose name or URL holds `query`, and the folders
    /// whose name does, in the whole collection.
    pub fn match_count(&self, query: &str) -> usize {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return 0;
        }
        self.rows
            .iter()
            .filter(|row| Self::own_match(row, &needle))
            .count()
    }
}

// Bruno inserts sequenced folders into one-based slots in the alphabetical
// list. Folders sharing a sequence occupy one slot. Merge in a single pass,
// without allocating sparse slots for large sequence numbers.
fn ordered_folders(mut folders: Vec<(usize, Row)>) -> Vec<Row> {
    folders.sort_by_cached_key(|(seq, row)| (*seq, row.title.to_lowercase(), row.name.clone()));
    let split = folders.partition_point(|(seq, _)| *seq == 0);
    let numbered = folders.split_off(split);
    let mut plain = folders.into_iter().map(|(_, row)| row);
    let mut result = Vec::new();
    let mut last = 0;
    for (slot, row) in numbered {
        if slot != last {
            result.extend(plain.by_ref().take(slot - last - 1));
            last = slot;
        }
        result.push(row);
    }
    result.extend(plain);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_environment_is_the_lowest_layer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("api");
        fs::create_dir_all(root.join("environments"))?;
        fs::write(
            root.join("environments/Local.bru"),
            "vars {\n  host: collection\n}\n",
        )?;
        let global = dir.path().join("ws/environments");
        fs::create_dir_all(&global)?;
        fs::write(
            global.join("Shared.yml"),
            "name: Shared\nvariables:\n  - name: host\n    value: global\n  - name: token\n    value: abc\n  - name: off\n    value: x\n    disabled: true\n",
        )?;
        let selection = Selection {
            environment: Some("Local.bru".into()),
            global: Some(global.join("Shared.yml")),
            ..Default::default()
        };
        let mut state = bruno_script::State::default();
        selection.load_environment(&root, &mut state)?;
        assert_eq!(state.scopes.global_env_name.as_deref(), Some("Shared"));
        assert_eq!(state.scopes.global_env["host"], "global");
        assert_eq!(state.scopes.global_env["token"], "abc");
        assert!(!state.scopes.global_env.contains_key("off"));
        assert_eq!(state.env["host"], "collection");
        // A deleted global file leaves no variables rather than an error.
        let missing = Selection {
            global: Some(global.join("Gone.yml")),
            ..Default::default()
        };
        let mut state = bruno_script::State::default();
        missing.load_global(&mut state)?;
        assert!(state.scopes.global_env.is_empty());
        Ok(())
    }
    #[test]
    fn secret_environment_names_are_known_without_values() -> Result<()> {
        use crate::codeedit::Scope;
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("api");
        fs::create_dir_all(root.join("environments"))?;
        fs::write(
            root.join("collection.bru"),
            "vars:pre-request {\n  token: plain\n  other: plain\n  shared: plain\n}\n",
        )?;
        fs::write(
            root.join("environments/Local.bru"),
            "vars {\n  host: h\n}\nvars:secret [\n  token\n]\n",
        )?;
        let global = dir.path().join("ws/environments");
        fs::create_dir_all(&global)?;
        fs::write(
            global.join("Shared.yml"),
            "name: Shared\nvariables:\n  - name: g\n    value: ''\n    secret: true\n  - name: shared\n    value: ''\n    secret: true\n",
        )?;
        let selection = Selection {
            environment: Some("Local.bru".into()),
            global: Some(global.join("Shared.yml")),
            ..Default::default()
        };
        let scopes = vec![bruno_files::read_collection(&root)?];
        let (_, known) = selection.editor_surroundings(&root, &scopes);
        // The secret wins over the collection row: no warning (D10: no value).
        assert_eq!(known.saved_scope("token"), None);
        assert!(crate::sensitive::classify("{{token}}", Some(&known)).is_none());
        assert_eq!(known.saved_scope("g"), None);
        assert_eq!(known.saved_scope("other"), Some(Scope::Collection));
        // A collection row beats a global secret, as getVariableScope reads.
        assert_eq!(known.saved_scope("shared"), Some(Scope::Collection));
        assert_eq!(known.saved_scope("host"), Some(Scope::Environment));
        Ok(())
    }

    #[test]
    fn process_environment_follows_the_active_workspace_and_active_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("api");
        fs::create_dir(&root)?;
        fs::write(root.join(".env"), "CARGO_PKG_NAME=default")?;
        fs::write(dir.path().join(".env"), "CARGO_PKG_NAME=workspace")?;
        let mut selection = Selection {
            system_keys: vec!["CARGO_PKG_NAME".to_owned()],
            dotenv: Some(".env.qa".into()),
            ..Default::default()
        };
        let value = |selection: &Selection| -> Result<String> {
            let mut state = bruno_script::State::default();
            selection.load_environment(&root, &mut state)?;
            let (vars, _) = selection.editor_surroundings(&root, &[]);
            // The editors read the same layers as a run.
            assert_eq!(
                vars["process"]["env"]["CARGO_PKG_NAME"].as_str(),
                Some(state.vars["process.env.CARGO_PKG_NAME"].as_str())
            );
            Ok(state.vars["process.env.CARGO_PKG_NAME"].clone())
        };
        // The default workspace has no .env: only the system variable.
        assert_eq!(value(&selection)?, env!("CARGO_PKG_NAME"));
        // The active workspace's .env, whatever folder lists the collection
        // (B14b: as the global environments page shows it).
        selection.workspace = Some(dir.path().to_owned());
        assert_eq!(value(&selection)?, "workspace");
        fs::write(root.join(".env.qa"), "CARGO_PKG_NAME=collection")?;
        assert_eq!(value(&selection)?, "collection");
        fs::remove_file(root.join(".env.qa"))?;
        assert_eq!(value(&selection)?, "workspace");
        Ok(())
    }

    #[test]
    fn workspace_dir_needs_a_valid_file_that_lists_the_collection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("api");
        fs::create_dir(&root)?;
        let manifest = dir.path().join("workspace.yml");
        // Top-level name/type are no workspace for Bruno.
        fs::write(
            &manifest,
            "type: workspace\nname: Demo\ncollections: [{path: api}]",
        )?;
        assert_eq!(workspace_dir(&root), None);
        fs::write(
            &manifest,
            "info: {type: workspace, name: Demo}\ncollections: [{path: other}]",
        )?;
        assert_eq!(workspace_dir(&root), None);
        fs::write(
            &manifest,
            "info: {type: workspace, name: Demo}\ncollections: [{path: ./api/}]",
        )?;
        assert_eq!(
            workspace_dir(&root),
            Some(crate::workspaces::canonical(dir.path()))
        );
        Ok(())
    }

    #[test]
    fn selected_dotenv_replaces_default_and_survives_removal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut selection = Selection::default();
        assert!(selection.dotenv_fields(root)?.is_empty());
        fs::write(root.join(".env"), "SHARED=default")?;
        assert_eq!(selection.dotenv_fields(root)?[0].name, "SHARED");
        let picked = root.join(".env.alice");
        fs::write(&picked, "USER=alice")?;
        selection.dotenv = Some(".env.alice".into());
        let fields = selection.dotenv_fields(root)?;
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].value, "alice");
        fs::remove_file(&picked)?;
        assert!(selection.dotenv_fields(root)?.is_empty());
        fs::write(picked, "USER=updated")?;
        assert_eq!(selection.dotenv_fields(root)?[0].value, "updated");
        selection.dotenv = Some("../.env.other".into());
        assert!(selection.dotenv_fields(root).is_err());
        Ok(())
    }

    #[test]
    fn filter_visits_collapsed_requests_and_skips_metadata() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for dir in ["environments", "api", ".git", "node_modules"] {
            fs::create_dir(root.join(dir))?;
            fs::write(root.join(dir).join("example.bru"), "")?;
        }
        for file in [
            "api/folder.bru",
            "opencollection.yml",
            ".env.alice",
            "collection.bru",
        ] {
            fs::write(root.join(file), "")?;
        }
        let tree = Tree::scan(root)?;
        assert_eq!(tree.rows.len(), 2);
        assert_eq!(tree.environments, ["example.bru"]);
        assert_eq!(tree.dotenv, [".env.alice"]);
        let closed = HashSet::from([root.join("api")]);
        assert_eq!(tree.visible("", &closed), [0]);
        // Bruno's search keeps the tree: the request under its (open) folder.
        assert_eq!(tree.visible("EXAMPLE", &closed), [0, 1]);
        assert_eq!(tree.match_count("EXAMPLE"), 1);
        // The folder's own name matches it alone.
        assert_eq!(tree.visible("ap", &closed), [0]);
        assert_eq!(tree.match_count(" AP "), 1);
        Ok(())
    }

    #[test]
    fn unterminated_tag_list_keeps_the_rest_of_the_file() {
        let label = Label::bru(
            "meta {\n  name: Open\n  tags: [\n    auth\n}\n\npost {\n  url: https://x\n}\n",
        );
        assert_eq!(label.info.name, "Open");
        assert_eq!(label.http.method, "post");
        assert!(label.info.tags.0.is_empty());
        let label = Label::bru("meta {\n  name: A\n  tags: [\n    x\n\n    y\n  ]\n}\nget {\n}\n");
        assert_eq!(label.info.tags.0, ["x", "y"]);
    }

    #[test]
    fn tags_feed_suggestions_and_folder_inheritance() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("users/admin"))?;
        fs::write(
            root.join("users/folder.bru"),
            "meta {\n  name: Users\n  tags: [\n    auth\n    smoke\n  ]\n}\n",
        )?;
        fs::write(
            root.join("users/admin/folder.yml"),
            "info:\n  name: Admin\n  tags: [smoke, admin, 3]\n",
        )?;
        fs::write(
            root.join("users/admin/list.bru"),
            "meta {\n  name: List\n  tags: [\n    ready\n  ]\n}\nget {\n  url: https://x\n}\n",
        )?;
        fs::write(
            root.join("loose.yml"),
            "info:\n  name: Loose\n  tags: {odd: map}\nhttp:\n  method: get\n",
        )?;
        let tree = Tree::scan(root)?;
        assert_eq!(tree.all_tags()[..], ["admin", "auth", "ready", "smoke"]);
        assert!(tree
            .rows
            .iter()
            .any(|row| row.title == "Loose" && row.method == "GET"));
        assert_eq!(
            tree.inherited_tags(&root.join("users/admin/list.bru"))[..],
            [
                ("auth".to_owned(), "Users".to_owned()),
                ("smoke".to_owned(), "Users".to_owned()),
                ("admin".to_owned(), "Admin".to_owned()),
            ]
        );
        Ok(())
    }

    #[test]
    fn request_labels_and_sequences_use_metadata_without_renaming_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("bruno.json"),
            r#"{"version":"1","name":"Service API"}"#,
        )?;
        fs::write(root.join("z.bru"), "\u{feff}meta {\r\n  name: Users: create\r\n  type: http\r\n  seq: 1\r\n}\r\npost {\r\n  url: https://example.com\r\n}\r\n")?;
        fs::write(root.join("a.yaml"), "info:\n  name: '报告 #1' # comment\n  type: http\n  seq: 10\nhttp:\n  method: patch\n  url: https://example.com\n")?;
        fs::write(
            root.join("b.bru"),
            "meta {\n  name: Custom\n  seq: 2\n}\nhttp {\n  method: propfind\n}\n",
        )?;
        let tree = Tree::scan(root)?;
        assert_eq!(tree.title, "Service API");
        assert_eq!(
            tree.rows
                .iter()
                .map(|row| (row.name.as_str(), row.title.as_str(), row.method.as_str()))
                .collect::<Vec<_>>(),
            [
                ("z.bru", "Users: create", "POST"),
                ("b.bru", "Custom", "PROPFIND"),
                ("a.yaml", "报告 #1", "PATCH"),
            ]
        );
        assert_eq!(tree.rows[0].path, root.join("z.bru"));
        assert_eq!(tree.visible("CREATE", &HashSet::new()), [0]);
        // Bruno matches the name and the URL, not the method or file name.
        assert!(tree.visible("patch", &HashSet::new()).is_empty());
        assert!(tree.visible("z.bru", &HashSet::new()).is_empty());
        // b.bru has no URL.
        assert_eq!(tree.visible("EXAMPLE.com", &HashSet::new()), [0, 2]);
        Ok(())
    }

    #[test]
    fn protocols_and_collection_title_in_both_formats() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("opencollection.yaml"),
            "opencollection: '1.0.0'\ninfo:\n  name: My collection\n",
        )?;
        let cases = [
            (
                "1.bru",
                "meta {\n  type: ws\n  name: Socket\n}\nws {\n  url: ws://localhost\n}\n",
                "WS",
            ),
            (
                "2.bru",
                "meta {\n  type: graphql\n}\npost {\n  body: graphql\n}\n",
                "GQL",
            ),
            ("3.bru", "grpc {\n  method: Call\n}\n", "GRPC"),
            (
                "4.yml",
                "info: {name: Socket, type: websocket}\nwebsocket: {url: 'ws://localhost'}",
                "WS",
            ),
            (
                "5.yml",
                "info: {name: Graph, type: graphql}\ngraphql: {}",
                "GQL",
            ),
            ("6.yml", "info: {type: grpc}\ngrpc: {method: Call}", "GRPC"),
            (
                "7.yml",
                "http: {method: POST, body: {type: graphql}}",
                "GQL",
            ),
        ];
        for (name, body, _) in cases {
            fs::write(root.join(name), body)?;
        }
        let tree = Tree::scan(root)?;
        assert_eq!(tree.title, "My collection");
        assert_eq!(tree.rows.len(), cases.len());
        for ((name, _, expected), row) in cases.into_iter().zip(tree.rows) {
            assert_eq!(row.name, name);
            assert_eq!(row.method, expected, "{name}");
        }
        Ok(())
    }

    #[test]
    fn folders_fill_sequence_slots_before_requests_and_keep_descendants_together() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for (id, meta, body) in [
            ("a", "folder.yml", "info: {name: Zebra}"),
            ("b", "folder.bru", "meta {\n  name: Alpha\n}\n"),
            ("c", "folder.yaml", "info: {name: Charlie, seq: 2}"),
            ("d", "folder.bru", "meta {\n  name: Bravo\n  seq: 2\n}\n"),
            ("e", "folder.yml", "info: {name: Delta, seq: 99999999}"),
        ] {
            let folder = root.join(id);
            fs::create_dir(&folder)?;
            fs::write(folder.join(meta), body)?;
            fs::write(folder.join("request.bru"), "get {\n}\n")?;
        }
        fs::write(
            root.join("first.bru"),
            "meta {\n  name: Root item\n  seq: 1\n}\nget {\n}\n",
        )?;
        let tree = Tree::scan(root)?;
        assert_eq!(tree.rows.len(), 11);
        for (i, title) in ["Alpha", "Bravo", "Charlie", "Zebra", "Delta"]
            .into_iter()
            .enumerate()
        {
            let folder = &tree.rows[2 * i];
            assert_eq!(folder.title, title);
            assert!(folder.directory && folder.method.is_empty());
            assert_eq!(tree.rows[2 * i + 1].path, folder.path.join("request.bru"));
            assert_eq!(tree.rows[2 * i + 1].depth, 1);
        }
        assert_eq!(tree.rows[10].title, "Root item");
        Ok(())
    }

    #[test]
    fn malformed_files_fall_back_and_large_bodies_do_not_hide_headers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("bruno.json"), "{")?;
        fs::write(root.join("a.bru"), [0xff, 0xfe])?;
        fs::write(root.join("b.yml"), "info: [broken")?;
        fs::write(
            root.join("c.bru"),
            "meta {\n  name:  \n  seq: -10\n}\nexample {\n  name: fake\n  get {\n  }\n}\n",
        )?;
        fs::write(
            root.join("d.bru"),
            format!(
                "meta {{\n  name: Large\n  seq: 1\n}}\nput {{\n}}\nbody:text {{\n  {}\n}}\n",
                "大".repeat(100_000)
            ),
        )?;
        let large_body = "x".repeat(100_000);
        fs::write(
            root.join("e.yml"),
            format!("info: {{name: Second, seq: 2}}\nhttp:\n  method: POST\n  body:\n    type: text\n    data: |-\n      {large_body}"),
        )?;
        let tree = Tree::scan(root)?;
        assert_eq!(tree.title, root.file_name().unwrap().to_string_lossy());
        assert_eq!(
            tree.rows
                .iter()
                .map(|r| (r.title.as_str(), r.method.as_str()))
                .collect::<Vec<_>>(),
            [
                ("a", ""),
                ("b", ""),
                ("c", ""),
                ("Large", "PUT"),
                ("Second", "POST"),
            ]
        );
        Ok(())
    }

    #[test]
    fn scan_attached_collection_fixtures() -> Result<()> {
        let root = Path::new("crates/files/tests/fixtures").canonicalize()?;
        let tree = Tree::scan(&root)?;
        assert_eq!(tree.title, "bruno-yml-testbench");
        let delayed = tree
            .rows
            .iter()
            .find(|row| row.name == "delayed-body.yml")
            .unwrap();
        assert_eq!(delayed.title, "delayed body");
        assert_eq!(delayed.method, "GET");
        let create = tree
            .rows
            .iter()
            .find(|row| row.name == "create-user.bru")
            .unwrap();
        assert_eq!(create.title, "create-user");
        assert_eq!(create.method, "POST");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn linked_config_and_requests_are_skipped() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("root");
        fs::create_dir(&root)?;
        let target = tmp.path().join("target");
        fs::write(&target, r#"{"name":"external"}"#)?;
        for name in ["bruno.json", "linked.bru"] {
            symlink(&target, root.join(name))?;
        }
        let tree = Tree::scan(&root)?;
        assert_eq!(tree.title, "root");
        assert!(tree.rows.is_empty());
        Ok(())
    }
}

#[cfg(test)]
mod writer_tests {
    use super::{writer, Preferences};

    /// Saves return before the disk write; the newest one wins, and a
    /// read in this process sees it.
    #[test]
    fn queued_saves_land_newest_last_and_reads_wait_for_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("preferences.json");
        for i in 0..50 {
            let prefs = Preferences {
                last: Some(format!("/c{i}").into()),
                ..Default::default()
            };
            assert!(writer::queue(path.clone(), serde_json::to_vec(&prefs).unwrap()).is_none());
        }
        let (back, problem) = Preferences::load_from(&path);
        assert!(problem.is_none(), "{problem:?}");
        assert_eq!(back.last, Some("/c49".into()));
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
    }

    /// A write that fails is reported by the next save.
    #[test]
    fn a_failed_write_is_reported_by_the_next_save() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be: the replace refuses it.
        let path = dir.path().join("preferences.json");
        std::fs::create_dir(&path).unwrap();
        assert!(writer::queue(path.clone(), b"{}".to_vec()).is_none());
        writer::flush();
        let error = writer::queue(path, b"{}".to_vec());
        writer::flush();
        assert!(
            error.as_ref().is_some_and(|e| e.contains("folder")),
            "{error:?}"
        );
    }
}
