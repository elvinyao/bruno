//! B22: Bruno's "Migrate to YML" (bruno-electron `ipc/yml-migration.js`,
//! `migrateCollectionOnDisk`). Every `.bru` file of a collection becomes
//! its `.yml` counterpart and `bruno.json` + `collection.bru` become
//! `opencollection.yml`. Destructive work comes last and is guarded by a
//! backup copy, so a failure or a cancel at any point leaves the
//! collection as it was:
//!  - parsing: read and convert everything in memory, nothing written
//!  - writing: create the yml files (rollback: delete them)
//!  - finalizing: copy the bru sources and bruno.json into a backup
//!    folder, then remove them (rollback: copy them back, delete the yml)
//!
//! Other files are never touched. A yml file that already exists aborts
//! the migration up front, so a rollback never deletes a file this run
//! did not create.
use anyhow::{bail, Context, Result};
use bruno_files::convert;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// The cancel's error (JS `MIGRATION_CANCELLED_MESSAGE`).
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Migration cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// Test hook: a run stopped as a crash or power loss would stop it, with
/// nothing rolled back.
#[cfg(test)]
#[derive(Debug)]
struct Halted;

#[cfg(test)]
impl std::fmt::Display for Halted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("halted")
    }
}

#[cfg(test)]
impl std::error::Error for Halted {}

/// Folder names the walk never enters, besides the collection's own
/// ignore list.
const IGNORED_DIRS: [&str; 2] = ["node_modules", ".git"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Parsing,
    Writing,
    Finalizing,
}

impl Phase {
    /// The modal's PHASE_LABELS.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Parsing => "Converting files",
            Phase::Writing => "Writing yml files",
            Phase::Finalizing => "Removing bru files",
        }
    }
}

/// Where a running migration is, shared with the UI thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub phase: Option<Phase>,
    pub current: usize,
    pub total: usize,
}

/// A running migration: its progress and its cancel flag.
#[derive(Clone, Default)]
pub struct Control {
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
    /// Test hook, as JS's BRUNO_MIGRATE_TO_YML_FILE_DELAY_MS: a pause per
    /// file so a test can cancel mid-migration.
    pub file_delay: Option<std::time::Duration>,
    /// Test hook: cancel once this phase reports this many files done.
    pub cancel_after: Option<(Phase, usize)>,
    /// Test hook: panic once this phase reports this many files done.
    #[cfg(test)]
    pub panic_after: Option<(Phase, usize)>,
    /// Test hook: stop as a crash would, with nothing rolled back.
    #[cfg(test)]
    pub halt_after: Option<(Phase, usize)>,
    #[cfg(test)]
    pub halted: Arc<AtomicBool>,
    /// Test hook: the rollback fails to restore this original.
    #[cfg(test)]
    pub fail_restore: Option<PathBuf>,
}

impl Control {
    fn check(&self) -> Result<()> {
        #[cfg(test)]
        if self.halted.load(Ordering::SeqCst) {
            return Err(Halted.into());
        }
        if self.cancel.load(Ordering::SeqCst) {
            return Err(Cancelled.into());
        }
        Ok(())
    }

    fn emit(&self, phase: Phase, current: usize, total: usize) {
        if self.cancel_after == Some((phase, current)) {
            self.cancel.store(true, Ordering::SeqCst);
        }
        #[cfg(test)]
        {
            if self.panic_after == Some((phase, current)) {
                panic!("test panic in {phase:?} at {current}");
            }
            if self.halt_after == Some((phase, current)) {
                self.halted.store(true, Ordering::SeqCst);
            }
        }
        *self.progress.lock().unwrap() = Progress {
            phase: Some(phase),
            current,
            total,
        };
    }
}

/// What a migration did: the old path of every converted file and its
/// new one.
pub type Migrated = BTreeMap<PathBuf, PathBuf>;

/// Messages a failed rollback reports (JS `main:display-error`).
pub type Reports = Arc<Mutex<Vec<String>>>;

/// `collectBruFilesForMigration`: every `.bru` file under `root`, skipping
/// symlinks and folders named in `ignored` (by name, at any depth).
fn bru_files(root: &Path, ignored: &HashSet<String>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = Vec::new();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if ignored.contains(&name) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|e| e == "bru") {
                out.push(path);
            }
        }
        // Depth-first in name order, as readdir's walk visits them.
        stack.extend(dirs.into_iter().rev());
    }
    out
}

fn with_yml(path: &Path) -> PathBuf {
    path.with_extension("yml")
}

fn read_text(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path)?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_owned)
        .unwrap_or(text))
}

/// A free path for the gRPC/WebSocket writers to stage a file at.
fn staging(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("staged-{n}.yml"))
}

/// Convert one `.bru` file; `None` for the root collection.bru, which
/// folds into opencollection.yml.
fn convert_file(
    root: &Path,
    path: &Path,
    stage: &Path,
    n: usize,
) -> Result<Option<(PathBuf, String)>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let dir = path.parent().unwrap_or(root);
    if name == "collection.bru" && dir == root {
        return Ok(None);
    }
    let text = read_text(path)?;
    let rewrite = convert::strip_bru_ext_in_run_request;
    if dir == root.join("environments") {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let yml = convert::environment_to_yml(&text, &stem)?;
        return Ok(Some((with_yml(path), yml)));
    }
    if name == "folder.bru" {
        let folder = convert::read_bru_folder(&text)?;
        let fallback = dir.file_name().unwrap_or_default().to_string_lossy();
        let shown = if folder.name.is_empty() {
            fallback.as_ref()
        } else {
            folder.name.as_str()
        };
        let seq = folder.seq.trim().parse::<usize>().ok();
        let seed = crate::fsops::new_folder_text(crate::fsops::Format::Yml, shown, seq)?;
        let yml = convert::folder_to_yml(&seed, &folder, rewrite)?;
        return Ok(Some((dir.join("folder.yml"), yml)));
    }
    let kind = convert::bru_kind(&text)?;
    let (protocol, keys): (_, fn(&str) -> &'static [&'static str]) = match kind.as_str() {
        "grpc" | "grpc-request" => (convert::Protocol::Grpc, crate::grpc::editor_auth_keys),
        "ws" | "websocket" | "ws-request" => {
            (convert::Protocol::WebSocket, crate::ws::editor_auth_keys)
        }
        _ => {
            return Ok(Some((
                with_yml(path),
                convert::request_to_yml(&text, rewrite)?,
            )))
        }
    };
    // What the protocol's editor does not write is added in Bruno's YML
    // form; what has none refuses the file (D44③).
    let extras =
        convert::protocol_extras(&text, protocol, keys, rewrite).map_err(anyhow::Error::msg)?;
    let yml = match protocol {
        convert::Protocol::Grpc => crate::grpc::bru_to_yml(&text, &staging(stage, n), rewrite)?,
        convert::Protocol::WebSocket => crate::ws::bru_to_yml(&text, &staging(stage, n), rewrite)?,
    };
    let yml = convert::add_protocol_extras(&yml, &extras)?;
    // The gRPC and WebSocket documents hold no sequence; carry it over.
    let (_, seq) = convert::bru_meta(&text)?;
    let yml = bruno_files::set_meta(
        Path::new("request.yml"),
        &yml,
        None,
        Some(convert::seq_of(&seq)),
    )?;
    Ok(Some((with_yml(path), yml)))
}

/// bruno.json + collection.bru as one opencollection.yml.
fn collection_yml(root: &Path, bruno_json: &str) -> Result<String> {
    let config: serde_json::Value = serde_json::from_str(bruno_json.trim_start_matches('\u{feff}'))
        .context("Invalid bruno.json")?;
    let name = config["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled Collection");
    let mut seed = format!(
        "opencollection: 1.0.0\n\ninfo:\n  name: {}\nbundled: false\n",
        crate::collnew::yaml_string(name)
    );
    // Folders the collection ignores, presets and the rest of its settings.
    seed = crate::collconfig::yaml_from_bruno_json(&seed, bruno_json)?;
    // Script options and OpenAPI sync entries live under extensions.bruno.
    let scripts = &config["scripts"];
    let mut extra = serde_json::Map::new();
    if scripts["additionalContextRoots"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        extra.insert(
            "additionalContextRoots".into(),
            scripts["additionalContextRoots"].clone(),
        );
    }
    if matches!(scripts["flow"].as_str(), Some("sandwich" | "sequential")) {
        extra.insert("flow".into(), scripts["flow"].clone());
    }
    let openapi = crate::openapi_sync::store::normalize_entries(&config["openapi"]);
    if !extra.is_empty() || !openapi.is_empty() {
        seed = bruno_files::patch_yaml(&seed, |doc| {
            let bruno = &mut doc["extensions"]["bruno"];
            if !extra.is_empty() {
                bruno["scripts"] = serde_yaml_ng::to_value(&extra).unwrap_or_default();
            }
            if !openapi.is_empty() {
                bruno["openapi"] = serde_yaml_ng::to_value(&openapi).unwrap_or_default();
            }
        })?;
    }
    let collection_bru = root.join("collection.bru");
    if collection_bru.is_file() {
        // Named as each refused file is.
        let named = |e: anyhow::Error| {
            anyhow::anyhow!(
                "Migration aborted — 1 file(s) failed to parse:\n{}: {e:#}",
                collection_bru.display()
            )
        };
        let folder = read_text(&collection_bru)
            .and_then(|text| Ok(convert::read_bru_folder(&text)?))
            .map_err(named)?;
        let mut scope = folder.scope;
        for code in [
            &mut scope.pre_script,
            &mut scope.post_script,
            &mut scope.tests,
        ] {
            *code = convert::strip_bru_ext_in_run_request(code);
        }
        seed = convert::collection_scope_to_yml(&seed, &scope).map_err(|e| named(e.into()))?;
    }
    Ok(seed)
}

/// Write `text` as a new file (never replacing one), atomically.
fn create(path: &Path, text: &str) -> Result<()> {
    bruno_files::atomic::write_new(path, text.as_bytes(), bruno_files::atomic::Access::Shared)
        .with_context(|| format!("Could not write {}", path.display()))
}

/// Copy `from` to `to` as a new file, making its folders. A backup copy
/// is private; a restored file gets `mode`, the original's permissions,
/// back (as fs-extra's copy keeps them).
fn copy_new(from: &Path, to: &Path, mode: Option<&Mode>) -> Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let bytes = fs::read(from)?;
    bruno_files::atomic::write_new(to, &bytes, bruno_files::atomic::Access::Private)?;
    if let Some(mode) = mode {
        mode.apply(to)?;
    }
    Ok(())
}

/// A file's permissions, kept in the recovery marker.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Mode {
    readonly: bool,
    /// The Unix mode bits.
    #[serde(default)]
    unix: Option<u32>,
}

impl Mode {
    fn of(path: &Path) -> Result<Self> {
        let permissions = fs::metadata(path)?.permissions();
        #[cfg(unix)]
        let unix = {
            use std::os::unix::fs::PermissionsExt;
            Some(permissions.mode() & 0o7777)
        };
        #[cfg(not(unix))]
        let unix = None;
        Ok(Mode {
            readonly: permissions.readonly(),
            unix,
        })
    }

    fn apply(&self, path: &Path) -> Result<()> {
        let mut permissions = fs::metadata(path)?.permissions();
        #[cfg(unix)]
        if let Some(mode) = self.unix {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(mode);
        }
        #[cfg(not(unix))]
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(self.readonly);
        fs::set_permissions(path, permissions)?;
        Ok(())
    }
}

/// FNV-1a: a fixed hash of a written file's bytes, so a recovery only
/// removes a yml file this run wrote and nobody changed since.
fn fingerprint(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:016x}-{}", hash, bytes.len())
}

/// A yml file a run writes, and the originals it came from.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Written {
    path: PathBuf,
    fingerprint: String,
    sources: Vec<PathBuf>,
}

/// An original the run removes, its backup copy and permissions.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Original {
    path: PathBuf,
    copy: PathBuf,
    mode: Mode,
}

/// The recovery marker: written before the first yml file and kept until
/// the run ends, so a migration a crash or power loss stopped is rolled
/// back from its backup the next time the collection opens ([`recover`]).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Marker {
    root: PathBuf,
    backup: Option<PathBuf>,
    written: Vec<Written>,
    originals: Vec<Original>,
}

/// The marker's file for the collection at `root`.
fn marker_path(backup_root: &Path, root: &Path) -> PathBuf {
    let key = fingerprint(root.as_os_str().as_encoded_bytes());
    backup_root.join(format!("migration-{key}.json"))
}

fn save_marker(path: &Path, marker: &Marker) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec_pretty(marker)?;
    bruno_files::atomic::replace(path, &bytes, bruno_files::atomic::Access::Private)
        .with_context(|| format!("Could not write {}", path.display()))
}

/// Collections being migrated by this process: their marker is theirs.
fn running() -> &'static Mutex<HashSet<PathBuf>> {
    static RUNNING: std::sync::OnceLock<Mutex<HashSet<PathBuf>>> = std::sync::OnceLock::new();
    RUNNING.get_or_init(Default::default)
}

/// Marks a collection as being migrated until dropped.
struct Running(PathBuf);

impl Running {
    fn start(root: &Path) -> Result<Self> {
        if !running().lock().unwrap().insert(root.to_owned()) {
            bail!("This collection is already being migrated");
        }
        Ok(Running(root.to_owned()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        running().lock().unwrap().remove(&self.0);
    }
}

/// Whether the collection at `root` is being migrated by this process.
pub fn is_running(root: &Path) -> bool {
    running().lock().unwrap().contains(root)
}

/// A new private folder under `root`, as `mkdtemp(backup-)`.
fn backup_dir(root: &Path) -> Result<PathBuf> {
    fs::create_dir_all(root)?;
    let dir = tempfile::Builder::new()
        .prefix("backup-")
        .tempdir_in(root)?;
    Ok(dir.keep())
}

/// `migrateCollectionOnDisk`. `backup_root` holds the backup copy while
/// the bru files are removed (Bruno's `userData/tmp/yml-migration`) and
/// the recovery marker. A panic anywhere in the run is rolled back like
/// any other failure.
pub fn migrate(
    root: &Path,
    backup_root: &Path,
    control: &Control,
    reports: &Reports,
) -> Result<Migrated> {
    let _running = Running::start(root)?;
    let mut state = Run {
        root: root.to_owned(),
        marker_path: marker_path(backup_root, root),
        marker: None,
        written: Vec::new(),
        restore: Vec::new(),
        backup: None,
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(&mut state, backup_root, control)
    }));
    let result = match outcome {
        Ok(result) => result,
        Err(panic) => {
            let what = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Err(anyhow::anyhow!(
                "Migration stopped by an internal error{}{what}",
                if what.is_empty() { "" } else { ": " }
            ))
        }
    };
    #[cfg(test)]
    if result.as_ref().err().is_some_and(|e| e.is::<Halted>()) {
        return result;
    }
    if result.is_err() {
        rollback(&state, reports, control);
    }
    result
}

/// What a run changed so far, for its rollback.
struct Run {
    root: PathBuf,
    marker_path: PathBuf,
    marker: Option<Marker>,
    /// The yml files written, with the originals each came from.
    written: Vec<(PathBuf, Vec<PathBuf>)>,
    /// Originals already removed: their backup copy and permissions.
    restore: Vec<Original>,
    backup: Option<PathBuf>,
}

fn run(state: &mut Run, backup_root: &Path, control: &Control) -> Result<Migrated> {
    let root = state.root.clone();
    if crate::openapi_sync::store::is_yml(&root) || root.join("opencollection.yaml").is_file() {
        bail!("Collection is already in YML format");
    }
    if state.marker_path.symlink_metadata().is_ok() {
        bail!(
            "An earlier migration of this collection did not finish; reopen the collection to restore it first ({})",
            state.marker_path.display()
        );
    }
    let bruno_json_path = root.join("bruno.json");
    let bruno_json = fs::read_to_string(&bruno_json_path).context("Could not read bruno.json")?;
    let config: serde_json::Value = serde_json::from_str(bruno_json.trim_start_matches('\u{feff}'))
        .context("Invalid bruno.json")?;
    let mut ignored: HashSet<String> = IGNORED_DIRS.iter().map(|s| (*s).to_owned()).collect();
    if let Some(list) = config["ignore"].as_array() {
        ignored.extend(list.iter().filter_map(|v| v.as_str()).map(str::to_owned));
    }
    let oc_path = root.join("opencollection.yml");
    let stage = tempfile::tempdir()?;
    let collection_text = collection_yml(&root, &bruno_json)?;
    let files = bru_files(&root, &ignored);
    // Phase 1: convert everything in memory.
    let mut errors = Vec::new();
    let mut plan: Vec<(PathBuf, String, PathBuf)> = Vec::new();
    let mut paths = BTreeMap::new();
    for (i, path) in files.iter().enumerate() {
        control.check()?;
        if let Some(delay) = control.file_delay {
            std::thread::sleep(delay);
        }
        match convert_file(&root, path, stage.path(), i) {
            Ok(Some((yml, text))) => {
                paths.insert(path.clone(), yml.clone());
                plan.push((yml, text, path.clone()));
            }
            Ok(None) => {}
            Err(e) => errors.push(format!("{}: {e:#}", path.display())),
        }
        control.check()?;
        control.emit(Phase::Parsing, i + 1, files.len());
    }
    if !errors.is_empty() {
        bail!(
            "Migration aborted — {} file(s) failed to parse:\n{}",
            errors.len(),
            errors.join("\n")
        );
    }
    let mut collisions: Vec<String> = plan
        .iter()
        .filter(|(p, ..)| p.symlink_metadata().is_ok())
        .map(|(p, ..)| p.display().to_string())
        .collect();
    if oc_path.symlink_metadata().is_ok() {
        collisions.push(oc_path.display().to_string());
    }
    if !collisions.is_empty() {
        bail!(
            "Migration aborted — target yml file(s) already exist:\n{}",
            collisions.join("\n")
        );
    }
    // opencollection.yml holds bruno.json and collection.bru.
    let mut oc_sources = vec![bruno_json_path.clone()];
    let collection_bru = root.join("collection.bru");
    if files.contains(&collection_bru) {
        oc_sources.push(collection_bru);
    }
    // The recovery marker, before anything is written.
    let mut marker = Marker {
        root: root.clone(),
        backup: None,
        written: plan
            .iter()
            .map(|(path, text, source)| Written {
                path: path.clone(),
                fingerprint: fingerprint(text.as_bytes()),
                sources: vec![source.clone()],
            })
            .chain(std::iter::once(Written {
                path: oc_path.clone(),
                fingerprint: fingerprint(collection_text.as_bytes()),
                sources: oc_sources.clone(),
            }))
            .collect(),
        originals: Vec::new(),
    };
    control.check()?;
    save_marker(&state.marker_path, &marker)?;
    state.marker = Some(marker.clone());
    // Phase 2: write the yml files.
    let total = plan.len() + 1;
    for (i, (path, text, source)) in plan.iter().enumerate() {
        control.check()?;
        create(path, text)?;
        state.written.push((path.clone(), vec![source.clone()]));
        control.emit(Phase::Writing, i + 1, total);
    }
    control.check()?;
    create(&oc_path, &collection_text)?;
    state.written.push((oc_path.clone(), oc_sources));
    control.emit(Phase::Writing, total, total);
    // Phase 3: back up the bru sources, then remove them.
    let mut originals = files.clone();
    originals.push(bruno_json_path.clone());
    let dir = backup_dir(backup_root)?;
    state.backup = Some(dir.clone());
    // The marker learns the backup folder at once, so a crash while
    // copying leaves nothing behind once recovered.
    marker.backup = Some(dir.clone());
    save_marker(&state.marker_path, &marker)?;
    let mut backed_up = Vec::new();
    for original in &originals {
        control.check()?;
        let relative = original.strip_prefix(&root).unwrap_or(original);
        let copy = dir.join(relative);
        let mode = Mode::of(original)?;
        copy_new(original, &copy, None)?;
        backed_up.push(Original {
            path: original.clone(),
            copy,
            mode,
        });
    }
    // The marker learns the backup before any original is removed.
    control.check()?;
    marker.originals.clone_from(&backed_up);
    save_marker(&state.marker_path, &marker)?;
    state.marker = Some(marker);
    for (i, original) in backed_up.iter().enumerate() {
        control.check()?;
        fs::remove_file(&original.path)
            .with_context(|| format!("Could not remove {}", original.path.display()))?;
        state.restore.push(original.clone());
        control.emit(Phase::Finalizing, i + 1, backed_up.len());
    }
    // Done: the marker goes first, so a crash now leaves only a stray
    // backup folder, never a marker without its backup.
    let _ = fs::remove_file(&state.marker_path);
    state.marker = None;
    let _ = fs::remove_dir_all(&dir);
    state.backup = None;
    Ok(paths)
}

/// Put the removed originals back first, then remove what the run wrote.
/// A yml file whose original could not be restored stays, as does the
/// backup and the marker, and each such file is reported.
fn rollback(state: &Run, reports: &Reports, control: &Control) {
    let _ = control;
    #[cfg(test)]
    let failing = |path: &Path| control.fail_restore.as_deref() == Some(path);
    #[cfg(not(test))]
    let failing = |_: &Path| false;
    let mut lost: HashSet<&Path> = HashSet::new();
    for original in &state.restore {
        if original.path.symlink_metadata().is_err()
            && (failing(&original.path)
                || copy_new(&original.copy, &original.path, Some(&original.mode)).is_err())
        {
            lost.insert(&original.path);
            reports.lock().unwrap().push(format!(
                "\"{}\" could not be restored after the failed migration — a copy is kept at {}",
                original.path.display(),
                state.backup.as_deref().unwrap_or(Path::new("")).display()
            ));
        }
    }
    for (file, sources) in &state.written {
        if let Some(source) = sources.iter().find(|s| lost.contains(s.as_path())) {
            reports.lock().unwrap().push(format!(
                "\"{}\" is kept: it holds the converted contents of \"{}\"",
                file.display(),
                source.display()
            ));
            continue;
        }
        let _ = fs::remove_file(file);
    }
    if lost.is_empty() {
        if let Some(dir) = &state.backup {
            let _ = fs::remove_dir_all(dir);
        }
        // Only a marker this run wrote: an earlier run's waits for its
        // recovery.
        if state.marker.is_some() {
            let _ = fs::remove_file(&state.marker_path);
        }
    }
}

/// Roll back a migration of the collection at `root` that a crash or a
/// power loss stopped, from its recovery marker and backup: removed
/// originals come back with their permissions, the yml files it wrote go
/// (only while they hold what it wrote). Messages for the user; none when
/// there was nothing to recover. A migration running in this process is
/// left alone.
pub fn recover(root: &Path, backup_root: &Path) -> Vec<String> {
    let path = marker_path(backup_root, root);
    if is_running(root) || path.symlink_metadata().is_err() {
        return Vec::new();
    }
    let marker: Marker = match fs::read(&path)
        .map_err(anyhow::Error::from)
        .and_then(|bytes| Ok(serde_json::from_slice(&bytes)?))
    {
        Ok(marker) => marker,
        Err(e) => {
            return vec![format!(
            "An interrupted migration of \"{}\" left a record that could not be read ({}): {e:#}",
            root.display(),
            path.display()
        )]
        }
    };
    if marker.root != root {
        return Vec::new();
    }
    let mut messages = Vec::new();
    let mut lost: HashSet<PathBuf> = HashSet::new();
    for original in &marker.originals {
        if original.path.symlink_metadata().is_ok() {
            continue;
        }
        if copy_new(&original.copy, &original.path, Some(&original.mode)).is_err() {
            lost.insert(original.path.clone());
            messages.push(format!(
                "\"{}\" could not be restored after the interrupted migration — a copy is kept at {}",
                original.path.display(),
                original.copy.display()
            ));
        }
    }
    for written in &marker.written {
        let Ok(bytes) = fs::read(&written.path) else {
            continue;
        };
        if let Some(source) = written.sources.iter().find(|s| lost.contains(*s)) {
            messages.push(format!(
                "\"{}\" is kept: it holds the converted contents of \"{}\"",
                written.path.display(),
                source.display()
            ));
            continue;
        }
        if fingerprint(&bytes) != written.fingerprint {
            messages.push(format!(
                "\"{}\" changed after the interrupted migration and is kept",
                written.path.display()
            ));
            continue;
        }
        let _ = fs::remove_file(&written.path);
    }
    if lost.is_empty() {
        if let Some(dir) = &marker.backup {
            let _ = fs::remove_dir_all(dir);
        }
        let _ = fs::remove_file(&path);
    } else {
        // Tried again on every later read of the collection, but told
        // once per session.
        static TOLD: std::sync::OnceLock<Mutex<HashSet<PathBuf>>> = std::sync::OnceLock::new();
        if !TOLD
            .get_or_init(Default::default)
            .lock()
            .unwrap()
            .insert(path)
        {
            return Vec::new();
        }
    }
    messages.insert(
        0,
        format!(
            "The migration of \"{}\" to YML was interrupted; the collection was restored from its backup",
            root.display()
        ),
    );
    messages
}

/// Where the backup copy lives while bru files are removed: Bruno's
/// `userData/tmp/yml-migration`, beside the preferences.
pub fn backup_root() -> PathBuf {
    crate::workspace::Preferences::path()
        .and_then(|p| p.parent().map(Path::to_owned))
        .unwrap_or_else(std::env::temp_dir)
        .join("tmp")
        .join("yml-migration")
}

/// Whether an error is the cancel's.
pub fn was_cancelled(error: &anyhow::Error) -> bool {
    error.chain().any(|e| e.is::<Cancelled>())
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "b22_qa_tests.rs"]
mod b22_qa_tests;
