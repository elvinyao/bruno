//! Bruno workspaces (B14b): a folder with a `workspace.yml` listing its
//! collections, read and written as Bruno's `utils/workspace-config.js`
//! does, so either app opens the other's workspaces. The default workspace
//! lives in the app's config folder; the others are remembered in the
//! preferences as Bruno's `workspaces.lastOpenedWorkspaces`. Also Bruno's
//! Recents list (services/recent-collections) and the command that opens a
//! system terminal in a folder (Bruno's own terminal is built in).
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Component, Path, PathBuf},
};

pub const FILE: &str = "workspace.yml";
/// The default workspace's name; Bruno shows it whatever its file says.
pub const DEFAULT_NAME: &str = "My Workspace";
const OPENCOLLECTION_VERSION: &str = "1.0.0";
const WORKSPACE_TYPE: &str = "workspace";
/// Bruno's DEFAULT_GITIGNORE for a new workspace.
pub const DEFAULT_GITIGNORE: &str =
    "# Secrets\n.env*\n\n# Dependencies\nnode_modules\n\n# OS files\n.DS_Store\nThumbs.db";
const GITIGNORE_START: &str = "# Bruno managed collection remotes";
const GITIGNORE_END: &str = "# End Bruno managed collection remotes";
/// Larger files are not read as a workspace.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// A `collections` entry as written: only string fields are kept, as
/// Bruno's `isValidCollectionEntry` accepts only strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: Option<String>,
    pub path: Option<String>,
    pub remote: Option<String>,
}

/// A `specs` entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    pub name: Option<String>,
    pub path: Option<String>,
}

/// workspace.yml after Bruno's `normalizeWorkspaceConfig`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// The `opencollection` value as written (a number stays a number).
    pub opencollection: Option<String>,
    /// `info.name` (Bruno's normalizeWorkspaceConfig reads only `info`);
    /// `None` when missing or false in JavaScript's sense.
    pub name: Option<String>,
    /// The name was a number or `true` rather than text: written back as
    /// text, but no valid name (Bruno's `typeof name !== 'string'`).
    pub name_not_text: bool,
    /// `info.type`.
    pub kind: Option<String>,
    pub collections: Vec<Entry>,
    pub specs: Vec<Spec>,
    pub docs: String,
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// A number as JavaScript's `String(n)` writes it: `1.0` is `1`.
fn js_number(n: &serde_yaml_ng::Number) -> String {
    if n.is_i64() || n.is_u64() {
        return n.to_string();
    }
    let f = n.as_f64().unwrap_or(f64::NAN);
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0. { "Infinity" } else { "-Infinity" }.into()
    } else if f == 0. {
        "0".into()
    } else if f.abs() >= 1e21 || f.abs() < 1e-6 {
        let text = format!("{f:e}");
        match text.split_once('e') {
            Some((mantissa, exp)) if !exp.starts_with('-') => format!("{mantissa}e+{exp}"),
            _ => text,
        }
    } else {
        f.to_string()
    }
}

/// A scalar as the text a JS template literal gives it, `None` for what
/// JavaScript takes as false (`false`, `0`, `NaN`, `""`, null), which
/// Bruno replaces with its default.
fn truthy_scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(f64::NAN);
            (f != 0. && !f.is_nan()).then(|| js_number(n))
        }
        Value::Bool(true) => Some("true".into()),
        Value::Tagged(tagged) => truthy_scalar(&tagged.value),
        _ => None,
    }
}

impl Config {
    /// Bruno's `createWorkspaceConfig`.
    pub fn new(name: &str) -> Self {
        Self {
            opencollection: Some(OPENCOLLECTION_VERSION.into()),
            name: Some(name.into()),
            kind: Some(WORKSPACE_TYPE.into()),
            ..Default::default()
        }
    }

    /// Parse workspace.yml text.
    pub fn parse(text: &str) -> Result<Self> {
        let doc: Value = serde_yaml_ng::from_str(text)
            .map_err(|_| anyhow!("Invalid workspace: workspace.yml is malformed"))?;
        let Value::Mapping(_) = &doc else {
            bail!("Invalid workspace: workspace.yml is malformed");
        };
        let info = |key: &str| doc["info"].get(key).and_then(truthy_scalar);
        let seq = |key: &str| doc[key].as_sequence().cloned().unwrap_or_default();
        Ok(Self {
            opencollection: doc.get("opencollection").and_then(truthy_scalar),
            name: info("name"),
            name_not_text: doc["info"]
                .get("name")
                .is_some_and(|v| !matches!(v, Value::String(_)) && truthy_scalar(v).is_some()),
            kind: info("type"),
            collections: seq("collections")
                .iter()
                .map(|c| Entry {
                    name: string(&c["name"]),
                    path: string(&c["path"]),
                    remote: string(&c["remote"]),
                })
                .collect(),
            specs: seq("specs")
                .iter()
                .map(|s| Spec {
                    name: string(&s["name"]),
                    path: string(&s["path"]),
                })
                .collect(),
            docs: doc["docs"].as_str().unwrap_or_default().to_owned(),
        })
    }

    /// Bruno's `validateWorkspaceConfig`.
    pub fn validate(&self) -> Result<()> {
        if self.kind.as_deref() != Some(WORKSPACE_TYPE) {
            bail!("Invalid workspace: not a bruno workspace");
        }
        if self.name_not_text || self.name.as_deref().is_none_or(str::is_empty) {
            bail!("Workspace must have a valid name");
        }
        Ok(())
    }

    /// Bruno's `generateYamlContent`, byte for byte.
    pub fn generate(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        let name = self
            .name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or("Untitled Workspace");
        let kind = self
            .kind
            .as_deref()
            .filter(|k| !k.is_empty())
            .unwrap_or(WORKSPACE_TYPE);
        let version = self
            .opencollection
            .as_deref()
            .filter(|v| !v.is_empty())
            .unwrap_or(OPENCOLLECTION_VERSION);
        lines.push(format!("opencollection: {version}"));
        lines.push("info:".into());
        lines.push(format!("  name: {}", quote(name)));
        lines.push(format!("  type: {kind}"));
        lines.push(String::new());
        lines.push("collections:".into());
        for entry in sanitize_collections(&self.collections) {
            lines.push(format!(
                "  - name: {}",
                quote(entry.name.as_deref().unwrap_or(""))
            ));
            lines.push(format!(
                "    path: {}",
                quote(entry.path.as_deref().unwrap_or(""))
            ));
            if let Some(remote) = entry.remote.as_deref().filter(|r| !r.is_empty()) {
                lines.push(format!("    remote: {}", quote(remote)));
            }
        }
        lines.push(String::new());
        lines.push("specs:".into());
        for spec in &self.specs {
            let (Some(name), Some(path)) = (spec.name.as_deref(), spec.path.as_deref()) else {
                continue;
            };
            if name.trim().is_empty() || path.trim().is_empty() {
                continue;
            }
            lines.push(format!("  - name: {}", quote(name.trim())));
            lines.push(format!("    path: {}", quote(&posix(path.trim()))));
        }
        lines.push(String::new());
        if self.docs.is_empty() {
            lines.push("docs: ''".into());
        } else if self.docs.contains('\n') {
            lines.push(format!(
                "docs: |-\n  {}",
                self.docs.split('\n').collect::<Vec<_>>().join("\n  ")
            ));
        } else {
            lines.push(format!("docs: {}", quote(&self.docs)));
        }
        lines.push(String::new());
        lines.join("\n")
    }
}

/// Bruno's `quoteYamlValue`: a double-quoted scalar with escapes for the
/// quote, the backslash and every control character.
pub fn quote(value: &str) -> String {
    bruno_files::yaml_text::always_quoted(value)
}

/// Bruno's `posixifyPath`.
pub fn posix(path: &str) -> String {
    path.replace('\\', "/")
}

fn posix_path(path: &Path) -> String {
    posix(&path.to_string_lossy())
}

/// Bruno's `sanitizeCollections`: entries with a name and a path, trimmed.
fn sanitize_collections(entries: &[Entry]) -> Vec<Entry> {
    entries
        .iter()
        .filter_map(|e| {
            let name = e.name.as_deref()?.trim();
            let path = e.path.as_deref()?.trim();
            (!name.is_empty() && !path.is_empty()).then(|| Entry {
                name: Some(name.to_owned()),
                path: Some(posix(path)),
                remote: e.remote.as_deref().map(|r| r.trim().to_owned()),
            })
        })
        .collect()
}

/// `path.normalize` without touching the disk.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) || !out.pop()
                {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub use bruno_files::paths::{simplified, simplified_str, strip_verbatim};

/// `canonicalize` without the verbatim prefix; the path as given when it
/// cannot be read.
pub fn canonical(path: &Path) -> PathBuf {
    path.canonicalize()
        .map(simplified)
        .unwrap_or_else(|_| path.to_owned())
}

/// Push a stored relative path onto `base` part by part, so `/` and `..`
/// are separators and parent folders everywhere, also under a verbatim
/// Windows path, which takes neither.
fn push_parts(mut base: PathBuf, relative: &str) -> PathBuf {
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if matches!(base.components().next_back(), Some(Component::Normal(_))) {
                    base.pop();
                }
            }
            part => base.push(part),
        }
    }
    base
}

/// A stored path, absolute or relative to the workspace, as an absolute one.
pub fn resolve(workspace: &Path, stored: &str) -> PathBuf {
    let stored = posix(&simplified_str(stored).unwrap_or_else(|| stored.to_owned()));
    let path = Path::new(&stored);
    if path.is_absolute() {
        normalize(path)
    } else if stored.starts_with('/') {
        // Windows: a path from the root is on the workspace's drive, as
        // node's `path.resolve` takes it.
        normalize(&simplified(workspace.to_owned()).join(path))
    } else {
        push_parts(normalize(&simplified(workspace.to_owned())), &stored)
    }
}

/// Bruno's `makeRelativePath`: relative to the workspace unless that
/// climbs more than two folders up.
pub fn make_relative(workspace: &Path, path: &Path) -> String {
    // Stored text: never a verbatim prefix, on any system.
    let workspace = strip_verbatim(workspace.to_owned());
    let path = strip_verbatim(path.to_owned());
    if !path.is_absolute() {
        return posix_path(&path);
    }
    let (from, to) = (normalize(&workspace), normalize(&path));
    let a: Vec<Component> = from.components().collect();
    let b: Vec<Component> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // Another drive or root: nothing is shared.
    if common == 0 {
        return posix_path(&to);
    }
    let ups = a.len() - common;
    if ups > 2 {
        return posix_path(&to);
    }
    let mut parts: Vec<String> = vec!["..".into(); ups];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// Bruno's `isValidCollectionDirectory`.
pub fn is_collection_dir(path: &Path) -> bool {
    path.is_dir() && (path.join("bruno.json").exists() || path.join("opencollection.yml").exists())
}

/// Whether `dir` holds a workspace.yml.
pub fn has_file(dir: &Path) -> bool {
    dir.join(FILE).is_file()
}

/// Bruno's `readWorkspaceConfig`.
pub fn read(dir: &Path) -> Result<Config> {
    let path = dir.join(FILE);
    let meta =
        fs::metadata(&path).map_err(|_| anyhow!("Invalid workspace: workspace.yml not found"))?;
    if !meta.is_file() {
        bail!("Invalid workspace: workspace.yml not found");
    }
    if meta.len() > MAX_FILE {
        bail!("Invalid workspace: workspace.yml is malformed");
    }
    Config::parse(&fs::read_to_string(&path)?)
}

/// Read and validate, as opening a workspace does.
pub fn open(dir: &Path) -> Result<Config> {
    if !dir.exists() {
        bail!("Workspace path does not exist: {}", dir.display());
    }
    let config = read(dir)?;
    config.validate()?;
    Ok(config)
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    // A new file is private to its owner; one that is there keeps its
    // permissions.
    bruno_files::atomic::replace(path, text.as_bytes(), bruno_files::atomic::Access::Private)?;
    Ok(())
}

/// One read-change-write of a workspace.yml at a time in this process
/// (Bruno's `withLock(getWorkspaceLockKey(...))`): the API Specs list is
/// written off the UI thread while the collections list is written on it.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The workspace's API specs (Bruno's `getWorkspaceApiSpecs`): each
/// entry's name and its path made absolute. Entries without a path are
/// left out.
pub fn specs(dir: &Path, config: &Config) -> Vec<(String, PathBuf)> {
    config
        .specs
        .iter()
        .filter_map(|spec| {
            let path = spec.path.as_deref().filter(|p| !p.trim().is_empty())?;
            Some((
                spec.name.clone().unwrap_or_default(),
                resolve(dir, &posix(path)),
            ))
        })
        .collect()
}

fn same_spec(dir: &Path, spec: &Spec, path: &Path) -> bool {
    spec.path
        .as_deref()
        .filter(|p| !p.is_empty())
        .is_some_and(|p| path_key(&resolve(dir, &posix(p))) == path_key(path))
}

/// Bruno's `addApiSpecToWorkspace`: the entry for `path` takes `name`,
/// or a new entry is added at the end.
pub fn add_spec(dir: &Path, name: &str, path: &Path) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Invalid API spec: name and path are required");
    }
    let _guard = lock();
    let mut config = read(dir)?;
    let entry = Spec {
        name: Some(name.to_owned()),
        path: Some(make_relative(dir, path)),
    };
    match config.specs.iter().position(|s| same_spec(dir, s, path)) {
        Some(i) => config.specs[i] = entry,
        None => config.specs.push(entry),
    }
    write(dir, &config)
}

/// Bruno's `renameApiSpecInWorkspace`.
pub fn rename_spec(dir: &Path, path: &Path, name: &str) -> Result<()> {
    let name = spec_name(name)?;
    let _guard = lock();
    let mut config = read(dir)?;
    let spec = config
        .specs
        .iter_mut()
        .find(|s| same_spec(dir, s, path))
        .context("API spec not found in workspace")?;
    spec.name = Some(name);
    write(dir, &config)
}

/// Bruno's `removeApiSpecFromWorkspace`: whether an entry was removed.
pub fn remove_spec(dir: &Path, path: &Path) -> Result<bool> {
    let _guard = lock();
    let mut config = read(dir)?;
    let before = config.specs.len();
    config.specs.retain(|s| !same_spec(dir, s, path));
    let removed = config.specs.len() != before;
    write(dir, &config)?;
    Ok(removed)
}

/// Whether `path` is one of the workspace's API specs.
pub fn has_spec(dir: &Path, path: &Path) -> bool {
    read(dir).is_ok_and(|c| c.specs.iter().any(|s| same_spec(dir, s, path)))
}

/// Bruno's `assertWritableApiSpecName`.
pub fn spec_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("API spec name is required");
    }
    if name
        .chars()
        .any(|c| (c as u32) < 0x20 || (0x7f..=0x9f).contains(&(c as u32)))
    {
        bail!("API spec name cannot contain line breaks or control characters");
    }
    Ok(name.to_owned())
}

pub fn write(dir: &Path, config: &Config) -> Result<()> {
    write_text(&dir.join(FILE), &config.generate())
}

/// A listed collection, its path made absolute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub path: PathBuf,
    pub remote: Option<String>,
}

impl Member {
    /// Listed with a Git remote but not cloned here: Bruno's ghost row.
    pub fn not_cloned(&self) -> bool {
        self.remote.is_some() && !is_collection_dir(&self.path)
    }
}

/// One text for every spelling of a folder: the real path where it can be
/// read (links followed, no verbatim prefix), else the path normalized.
pub fn path_key(path: &Path) -> String {
    let path = match path.canonicalize() {
        // Compared without any verbatim prefix, also where a path needs it.
        Ok(real) => bruno_files::paths::key(&real),
        Err(_) => real_prefix(normalize(&bruno_files::paths::key(&strip_verbatim(
            path.to_owned(),
        )))),
    };
    let text = posix_path(&path);
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// A path that is not there, with its deepest existing folder resolved,
/// so it keys like the same path once it exists (macOS's /var is a link
/// to /private/var).
fn real_prefix(path: PathBuf) -> PathBuf {
    if !path.is_absolute() {
        return path;
    }
    for above in path.ancestors().skip(1) {
        if let Ok(real) = above.canonicalize() {
            let rest = path.strip_prefix(above).unwrap_or(&path);
            return bruno_files::paths::key(&real).join(rest);
        }
    }
    path
}

/// Bruno's `resolveWorkspaceCollectionPaths`: entries with a path, made
/// absolute, the first of each path only.
pub fn members(dir: &Path, config: &Config) -> Vec<Member> {
    let mut seen = std::collections::HashSet::new();
    config
        .collections
        .iter()
        .filter_map(|e| {
            let stored = e.path.as_deref().filter(|p| !p.is_empty())?;
            let path = resolve(dir, stored);
            seen.insert(path_key(&path)).then(|| Member {
                name: e
                    .name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| {
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    }),
                path,
                remote: e.remote.clone().filter(|r| !r.trim().is_empty()),
            })
        })
        .collect()
}

/// Bring workspace.yml up to date with the app's open collections, as
/// Bruno's add-collection-to-workspace, remove-collection-from-workspace
/// and reorder-workspace-collections do: only what changed since `before`
/// (the open collections last written or read) is touched. A collection
/// closed since then loses its entries; a newly open one not listed yet
/// gets one at the end, with `name` and a path relative to the workspace;
/// when the open ones are listed in another order they move to the front
/// in the app's order. Every other entry (one added elsewhere, as by a git
/// pull, or a collection known only by its remote) stays as it is.
/// Returns whether the file changed.
pub fn set_members(dir: &Path, before: &[PathBuf], open: &[(PathBuf, String)]) -> Result<bool> {
    let _guard = lock();
    let mut config = read(dir)?;
    let original = sanitize_collections(&config.collections);
    let open_keys: Vec<String> = open.iter().map(|(p, _)| path_key(p)).collect();
    let closed: Vec<String> = before
        .iter()
        .map(|p| path_key(p))
        .filter(|k| !open_keys.contains(k))
        .collect();
    let entry_key = |e: &Entry| {
        e.path
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(|p| path_key(&resolve(dir, p)))
    };
    if !closed.is_empty() {
        config
            .collections
            .retain(|e| entry_key(e).is_none_or(|k| !closed.contains(&k)));
    }
    let mut keys: Vec<Option<String>> = config.collections.iter().map(entry_key).collect();
    for ((path, name), key) in open.iter().zip(&open_keys) {
        if !keys.iter().any(|k| k.as_ref() == Some(key)) {
            config.collections.push(Entry {
                name: Some(name.clone()),
                path: Some(make_relative(dir, path)),
                remote: None,
            });
            keys.push(Some(key.clone()));
        }
    }
    // Where each open collection is listed first.
    let places: Vec<usize> = open_keys
        .iter()
        .filter_map(|key| keys.iter().position(|k| k.as_ref() == Some(key)))
        .collect();
    if places.windows(2).any(|w| w[0] > w[1]) {
        let mut taken = vec![false; config.collections.len()];
        let mut ordered = Vec::with_capacity(config.collections.len());
        for i in places {
            if !taken[i] {
                taken[i] = true;
                ordered.push(config.collections[i].clone());
            }
        }
        for (i, entry) in config.collections.iter().enumerate() {
            if !taken[i] {
                ordered.push(entry.clone());
            }
        }
        config.collections = ordered;
    }
    if sanitize_collections(&config.collections) == original {
        return Ok(false);
    }
    write(dir, &config)?;
    Ok(true)
}

/// Bruno's `updateWorkspaceName`.
pub fn rename(dir: &Path, name: &str) -> Result<()> {
    let _guard = lock();
    let mut config = read(dir)?;
    config.name = Some(name.to_owned());
    config.name_not_text = false;
    write(dir, &config)
}

/// Change every entry for `collection`, by path, as Bruno's set and clear
/// remote map over all of them; an error when there is none.
fn each_entry(
    dir: &Path,
    config: &mut Config,
    collection: &Path,
    mut change: impl FnMut(&mut Entry),
) -> Result<()> {
    let key = path_key(collection);
    let mut matched = false;
    for entry in &mut config.collections {
        if entry
            .path
            .as_deref()
            .is_some_and(|p| !p.is_empty() && path_key(&resolve(dir, p)) == key)
        {
            matched = true;
            change(entry);
        }
    }
    if !matched {
        bail!("Collection not found in workspace");
    }
    Ok(())
}

/// Bruno's `setCollectionGitRemote` and the .gitignore entry it adds.
pub fn set_remote(dir: &Path, collection: &Path, url: &str) -> Result<()> {
    let url = url.trim();
    if url.is_empty() {
        bail!("A non-empty Git remote URL is required");
    }
    let _guard = lock();
    let mut config = read(dir)?;
    each_entry(dir, &mut config, collection, |e| {
        e.remote = Some(url.to_owned())
    })?;
    write(dir, &config)?;
    gitignore_add(dir, collection)
}

/// Bruno's `clearCollectionGitRemote`.
pub fn clear_remote(dir: &Path, collection: &Path) -> Result<()> {
    let _guard = lock();
    let mut config = read(dir)?;
    each_entry(dir, &mut config, collection, |e| e.remote = None)?;
    write(dir, &config)?;
    gitignore_remove(dir, collection)
}

/// Bruno's ConnectGitRemote check and the main process's URL check.
pub fn remote_error(url: &str) -> Option<&'static str> {
    let url = url.trim();
    if url.is_empty() {
        return Some("Git remote URL is required");
    }
    let schemes = ["http://", "https://", "git@", "ssh://", "git://"];
    let rest = schemes.iter().find_map(|s| url.strip_prefix(s));
    if rest.is_none_or(str::is_empty) {
        return Some("Enter a valid Git URL");
    }
    None
}

fn gitignore_entry(dir: &Path, collection: &Path) -> Option<String> {
    let (from, to) = (normalize(dir), normalize(collection));
    let relative = to.strip_prefix(&from).ok()?;
    if relative.as_os_str().is_empty() {
        return None;
    }
    Some(format!("{}/", posix_path(relative).trim_end_matches('/')))
}

fn managed_block(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.trim() == GITIGNORE_START)?;
    let end = lines
        .iter()
        .enumerate()
        .position(|(i, l)| i > start && l.trim() == GITIGNORE_END)?;
    Some((start, end))
}

/// Bruno's `addCollectionToWorkspaceGitignore`.
pub fn gitignore_add(dir: &Path, collection: &Path) -> Result<()> {
    let Some(entry) = gitignore_entry(dir, collection) else {
        return Ok(());
    };
    let path = dir.join(".gitignore");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<&str> = existing.split('\n').collect();
    if lines.iter().any(|l| l.trim() == entry) {
        return Ok(());
    }
    let text = match managed_block(&lines) {
        Some((_, end)) => {
            let mut updated: Vec<&str> = lines.clone();
            updated.insert(end, &entry);
            updated.join("\n")
        }
        None => {
            let prefix = if existing.is_empty() || existing.ends_with('\n') {
                existing.clone()
            } else {
                format!("{existing}\n")
            };
            format!("{prefix}{GITIGNORE_START}\n{entry}\n{GITIGNORE_END}\n")
        }
    };
    write_text(&path, &text)
}

/// Bruno's `removeCollectionFromWorkspaceGitignore`.
pub fn gitignore_remove(dir: &Path, collection: &Path) -> Result<()> {
    let Some(entry) = gitignore_entry(dir, collection) else {
        return Ok(());
    };
    let path = dir.join(".gitignore");
    let Ok(existing) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let lines: Vec<&str> = existing.split('\n').collect();
    let Some((start, end)) = managed_block(&lines) else {
        return Ok(());
    };
    let managed = &lines[start + 1..end];
    let kept: Vec<&str> = managed
        .iter()
        .copied()
        .filter(|l| l.trim() != entry)
        .collect();
    if kept.len() == managed.len() {
        return Ok(());
    }
    let filtered: Vec<&str> = if kept.iter().any(|l| !l.trim().is_empty()) {
        lines[..=start]
            .iter()
            .copied()
            .chain(kept)
            .chain(lines[end..].iter().copied())
            .collect()
    } else {
        lines[..start]
            .iter()
            .copied()
            .chain(lines[end + 1..].iter().copied())
            .collect()
    };
    write_text(&path, &filtered.join("\n"))
}

/// Bruno's CreateWorkspace checks: the name's message, then the folder's.
pub fn create_errors(name: &str, folder: &str, location: &str) -> Vec<(&'static str, String)> {
    let mut errors = Vec::new();
    let trimmed = name.trim();
    if trimmed.is_empty() {
        errors.push(("name", "Workspace name is required".into()));
    } else if crate::fsops::js_len(trimmed) > 255 {
        errors.push(("name", "Must be 255 characters or less".into()));
    }
    if folder.is_empty() {
        errors.push(("folder", "Folder name is required".into()));
    } else if crate::fsops::js_len(folder) > 255 {
        errors.push(("folder", "Must be 255 characters or less".into()));
    } else if let Some(error) = crate::fsops::name_error(folder) {
        errors.push(("folder", error));
    }
    if location.is_empty() {
        errors.push(("location", "Location is required".into()));
    }
    errors
}

/// Bruno's `renderer:create-workspace`: the folder (numbered when taken
/// and not empty), its `collections` folder, workspace.yml and .gitignore.
pub fn create(name: &str, folder: &str, location: &Path) -> Result<PathBuf> {
    let folder = crate::fsops::sanitize_name(folder);
    if crate::fsops::name_error(&folder).is_some() {
        bail!(
            "Invalid workspace directory name: {}",
            location.join(&folder).display()
        );
    }
    let desired = location.join(&folder);
    let dir = if !desired.exists() {
        fs::create_dir_all(&desired)
            .with_context(|| format!("Could not create {}", desired.display()))?;
        desired
    } else if desired.is_dir() && fs::read_dir(&desired)?.next().is_none() {
        desired
    } else {
        let mut made = None;
        for candidate in crate::fsops::candidates(&folder, "") {
            let path = location.join(candidate);
            match fs::create_dir(&path) {
                Ok(()) => {
                    made = Some(path);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        made.ok_or_else(|| {
            anyhow!("Too many items named \"{folder}\" (limit 200). Please use a different name.")
        })?
    };
    fs::create_dir_all(dir.join("collections"))?;
    write(&dir, &Config::new(name))?;
    write_text(&dir.join(".gitignore"), DEFAULT_GITIGNORE)?;
    Ok(dir)
}

/// The default workspace, made as Bruno's `initializeDefaultWorkspace`
/// makes it, its collections taken from `migrate` (the collections open
/// before workspaces existed). Leaves a valid one alone. Returns whether
/// it wrote the file.
pub fn ensure_default(dir: &Path, migrate: &[PathBuf]) -> Result<bool> {
    if read(dir).and_then(|c| c.validate()).is_ok() {
        return Ok(false);
    }
    // A file that is there but not valid is kept as workspace.yml.bak
    // before a new one is written.
    let file = dir.join(FILE);
    if file.is_file() {
        fs::copy(&file, dir.join(format!("{FILE}.bak")))
            .with_context(|| format!("Could not back up {}", file.display()))?;
    }
    fs::create_dir_all(dir.join("collections"))?;
    fs::create_dir_all(dir.join("environments"))?;
    let mut config = Config::new(DEFAULT_NAME);
    let mut seen = std::collections::HashSet::new();
    for path in migrate {
        if !seen.insert(path_key(path)) {
            continue;
        }
        config.collections.push(Entry {
            name: Some(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            path: Some(posix_path(&strip_verbatim(path.clone()))),
            remote: None,
        });
    }
    write(dir, &config)?;
    Ok(true)
}

/// Bruno's `preferences.workspaces` and `workspaces.lastOpenedWorkspaces`,
/// kept under one key. Workspaces are known by folder rather than uid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub last_opened_workspaces: Vec<PathBuf>,
    pub active_workspace_path: Option<PathBuf>,
    pub pinned_workspaces: Vec<PathBuf>,
    pub pinned_order: Vec<PathBuf>,
    pub unpinned_order: Vec<PathBuf>,
    /// The active collection each workspace showed last.
    pub last_active_collections: BTreeMap<PathBuf, PathBuf>,
}

impl Prefs {
    /// Read each field, and each item of a list or map, on its own, so one
    /// bad value costs only itself (as the rest of the preferences are
    /// read).
    pub fn lenient(value: &serde_json::Value) -> Self {
        use serde_json::Value as Json;
        let path = |v: &Json| v.as_str().filter(|s| !s.is_empty()).map(PathBuf::from);
        let paths = |key: &str| -> Vec<PathBuf> {
            value
                .get(key)
                .and_then(Json::as_array)
                .map(|items| items.iter().filter_map(path).collect())
                .unwrap_or_default()
        };
        Self {
            last_opened_workspaces: paths("lastOpenedWorkspaces"),
            active_workspace_path: value.get("activeWorkspacePath").and_then(path),
            pinned_workspaces: paths("pinnedWorkspaces"),
            pinned_order: paths("pinnedOrder"),
            unpinned_order: paths("unpinnedOrder"),
            last_active_collections: value
                .get("lastActiveCollections")
                .and_then(Json::as_object)
                .map(|map| {
                    map.iter()
                        .filter(|(k, _)| !k.is_empty())
                        .filter_map(|(k, v)| Some((PathBuf::from(k), path(v)?)))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Bruno's `LastOpenedWorkspaces.add`: new ones go first.
    pub fn add(&mut self, path: &Path) {
        if !self.last_opened_workspaces.iter().any(|p| p == path) {
            self.last_opened_workspaces.insert(0, path.to_owned());
        }
    }

    /// Bruno's close-workspace: off the list, its choices forgotten.
    pub fn remove(&mut self, path: &Path) {
        self.last_opened_workspaces.retain(|p| p != path);
        self.pinned_workspaces.retain(|p| p != path);
        self.pinned_order.retain(|p| p != path);
        self.unpinned_order.retain(|p| p != path);
        self.last_active_collections.remove(path);
        if self.active_workspace_path.as_deref() == Some(path) {
            self.active_workspace_path = None;
        }
    }

    pub fn pinned(&self, path: &Path) -> bool {
        self.pinned_workspaces.iter().any(|p| p == path)
    }

    /// Bruno's `toggleWorkspacePin`.
    pub fn toggle_pin(&mut self, path: &Path) {
        let path = path.to_owned();
        if self.pinned(&path) {
            self.pinned_workspaces.retain(|p| *p != path);
            self.pinned_order.retain(|p| *p != path);
            self.unpinned_order.push(path);
        } else {
            self.pinned_workspaces.push(path.clone());
            self.pinned_order.push(path.clone());
            self.unpinned_order.retain(|p| *p != path);
        }
    }
}

/// A workspace in the switcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub path: PathBuf,
    /// Its name as written; `None` shows as "Untitled Workspace".
    pub name: Option<String>,
    pub default: bool,
}

impl Known {
    /// Bruno's `getWorkspaceDisplayName`.
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or("Untitled Workspace")
    }
}

/// Accented Latin letters by their base letter, accents in rough order of
/// their weight in Unicode's collation (acute, grave, breve, circumflex,
/// caron, ring, diaeresis, tilde, ...).
const LATIN_ACCENTS: [(char, &str); 19] = [
    ('a', "áàăâǎåäãąā"),
    ('c', "ćĉčċç"),
    ('d', "ďđ"),
    ('e', "éèĕêěëẽėęē"),
    ('g', "ğĝġģ"),
    ('h', "ĥħ"),
    ('i', "íìĭîǐïĩįīı"),
    ('j', "ĵ"),
    ('k', "ķ"),
    ('l', "ĺľļłŀ"),
    ('n', "ńňñņ"),
    ('o', "óòŏôǒöőõøō"),
    ('r', "ŕřŗ"),
    ('s', "śŝšşß"),
    ('t', "ťţŧ"),
    ('u', "úùŭûǔůüűũųū"),
    ('w', "ŵ"),
    ('y', "ýŷÿ"),
    ('z', "źžż"),
];

/// A character's collation weights: primary (group, letter), the accent
/// (secondary) and the case (tertiary).
type Weights = ((u8, u32), u8, u8);

/// One character's [`Weights`].
fn collation_key(c: char) -> Weights {
    let lower = c.to_lowercase().next().unwrap_or(c);
    let case = u8::from(lower != c);
    if c.is_whitespace() {
        return ((0, c as u32), 0, 0);
    }
    if c.is_ascii_digit() {
        return ((2, c as u32), 0, 0);
    }
    if lower.is_ascii_lowercase() {
        return ((3, lower as u32), 0, case);
    }
    for (base, accented) in LATIN_ACCENTS {
        if let Some(at) = accented.chars().position(|a| a == lower) {
            return ((3, base as u32), at as u8 + 1, case);
        }
    }
    if c.is_alphanumeric() {
        // Other scripts after Latin, roughly in Unicode's script order.
        ((4, lower as u32), 0, case)
    } else {
        // Punctuation and symbols before digits.
        ((1, c as u32), 0, 0)
    }
}

/// `localeCompare` as ICU's root collation orders common names: spaces,
/// punctuation, digits, then letters with accents and case weighed only
/// when the letters tie (accents first, then lower case before upper).
fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let keys = |s: &str| s.chars().map(collation_key).collect::<Vec<_>>();
    let (ka, kb) = (keys(a), keys(b));
    let level = |f: fn(&Weights) -> u32| {
        let x: Vec<u32> = ka.iter().map(f).collect();
        let y: Vec<u32> = kb.iter().map(f).collect();
        x.cmp(&y)
    };
    let primary = {
        let x: Vec<(u8, u32)> = ka.iter().map(|k| k.0).collect();
        let y: Vec<(u8, u32)> = kb.iter().map(|k| k.0).collect();
        x.cmp(&y)
    };
    primary
        .then_with(|| level(|k| u32::from(k.1)))
        .then_with(|| level(|k| u32::from(k.2)))
        .then_with(|| a.cmp(b))
}

/// Bruno's `sortWorkspaces`: the default one, the pinned ones, the rest.
pub fn sort(list: &[Known], prefs: &Prefs) -> Vec<Known> {
    let by = |order: &[PathBuf]| {
        let order = order.to_vec();
        move |a: &Known, b: &Known| {
            let ai = order.iter().position(|p| *p == a.path);
            let bi = order.iter().position(|p| *p == b.path);
            match (ai, bi) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => locale_cmp(
                    a.name.as_deref().unwrap_or(""),
                    b.name.as_deref().unwrap_or(""),
                ),
            }
        }
    };
    let mut pinned: Vec<Known> = list
        .iter()
        .filter(|w| !w.default && prefs.pinned(&w.path))
        .cloned()
        .collect();
    let mut rest: Vec<Known> = list
        .iter()
        .filter(|w| !w.default && !prefs.pinned(&w.path))
        .cloned()
        .collect();
    pinned.sort_by(by(&prefs.pinned_order));
    rest.sort_by(by(&prefs.unpinned_order));
    list.iter()
        .filter(|w| w.default)
        .take(1)
        .cloned()
        .chain(pinned)
        .chain(rest)
        .collect()
}

/// The workspaces to list: the default one and every remembered one whose
/// workspace.yml is still valid (Bruno's `resolveLastOpenedWorkspacePaths`
/// with validateConfig).
pub fn known(default: &Path, prefs: &Prefs) -> Vec<Known> {
    let mut list = vec![Known {
        path: default.to_owned(),
        name: Some(DEFAULT_NAME.into()),
        default: true,
    }];
    for path in &prefs.last_opened_workspaces {
        if normalize(path) == normalize(default) || list.iter().any(|k| k.path == *path) {
            continue;
        }
        if let Ok(config) = open(path) {
            list.push(Known {
                path: path.clone(),
                name: config.name,
                default: false,
            });
        }
    }
    list
}

/// A Recents row (Bruno's recent_collections table).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub path: PathBuf,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub folder_name: String,
    /// Milliseconds since the epoch.
    #[serde(default)]
    pub updated_at: u64,
}

impl Recent {
    /// The name the list shows.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.folder_name)
    }
}

/// Recents keeps at most this many collections.
pub const MAX_RECENTS: usize = 50;
/// Longer names are cut to this many UTF-16 units.
const MAX_RECENT_NAME: usize = 256;

fn stored_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    let mut units = 0;
    let mut out = String::new();
    for c in name.chars() {
        units += c.len_utf16();
        if units > MAX_RECENT_NAME {
            break;
        }
        out.push(c);
    }
    Some(out)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Bruno's `record`: the collections go on top in the order given, each
/// path once; the list keeps the newest fifty. Relative paths are skipped.
pub fn record(list: &mut Vec<Recent>, items: &[(PathBuf, String)], now: u64) -> bool {
    let mut unique: Vec<(PathBuf, Option<String>)> = Vec::new();
    for (path, name) in items {
        if !path.is_absolute() {
            continue;
        }
        let path = normalize(path);
        if unique.iter().any(|(p, _)| path_key(p) == path_key(&path)) {
            continue;
        }
        unique.push((path, stored_name(name)));
    }
    if unique.is_empty() {
        return false;
    }
    let newest = list.iter().map(|r| r.updated_at).max().unwrap_or(0);
    let first = now.max(newest + 1) + unique.len() as u64 - 1;
    for (i, (path, name)) in unique.into_iter().enumerate() {
        let key = path_key(&path);
        // Without a usable name the row keeps the one it has.
        let old = list
            .iter()
            .position(|r| path_key(&r.path) == key)
            .map(|at| list.remove(at));
        list.retain(|r| path_key(&r.path) != key);
        let name = name.or_else(|| old.and_then(|r| r.name));
        let folder_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        list.push(Recent {
            path,
            name,
            folder_name,
            updated_at: first - i as u64,
        });
    }
    list.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
    list.truncate(MAX_RECENTS);
    true
}

/// Bruno's `remove`.
pub fn forget(list: &mut Vec<Recent>, paths: &[PathBuf]) -> bool {
    let before = list.len();
    list.retain(|r| !paths.iter().any(|p| path_key(p) == path_key(&r.path)));
    list.len() != before
}

/// Bruno's `updateName`.
pub fn rename_recent(list: &mut [Recent], path: &Path, name: &str) -> bool {
    let Some(name) = stored_name(name) else {
        return false;
    };
    match list
        .iter_mut()
        .find(|r| path_key(&r.path) == path_key(path))
    {
        Some(row) if row.name.as_deref() != Some(&name) => {
            row.name = Some(name);
            true
        }
        _ => false,
    }
}

/// Whether a collection's folder was deleted, or replaced by a file, on a
/// drive that is connected (Bruno's isFolderDeleted). A link whose target
/// is missing is kept, as its target may be on a drive that is unplugged.
fn folder_deleted(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => !meta.is_dir(),
        Err(_) => !under_broken_link(path) && volume_reachable(path),
    }
}

/// This path, or a folder above it, is a link whose target is missing.
fn under_broken_link(path: &Path) -> bool {
    for dir in path.ancestors() {
        match fs::symlink_metadata(dir) {
            Ok(meta) => return meta.file_type().is_symlink() && fs::metadata(dir).is_err(),
            Err(_) => continue,
        }
    }
    false
}

/// The nearest folder that is there, walking up from `dir`, has anything
/// in it.
fn nearest_folder_not_empty(dir: &Path) -> bool {
    dir.ancestors()
        .find(|d| fs::metadata(d).is_ok())
        .is_some_and(|d| fs::read_dir(d).is_ok_and(|mut e| e.next().is_some()))
}

/// The real path of a folder whose last parts may be missing.
fn real_path_allowing_missing(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    for dir in path.ancestors() {
        if let Ok(real) = dir.canonicalize() {
            let mut out = simplified(real);
            out.extend(rest.iter().rev());
            return out;
        }
        if let Some(name) = dir.file_name() {
            rest.push(name.to_owned());
        }
    }
    path.to_owned()
}

/// Bruno's isVolumeReachable: whether the drive holding `path` is
/// connected, so a folder missing from it is really gone.
fn volume_reachable(path: &Path) -> bool {
    if path.parent().is_some_and(under_broken_link) {
        return false;
    }
    let not_empty = |d: &Path| fs::read_dir(d).is_ok_and(|mut e| e.next().is_some());
    if cfg!(windows) {
        let root: PathBuf = path
            .components()
            .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .collect();
        return not_empty(&root);
    }
    let real = real_path_allowing_missing(path);
    let text = real.to_string_lossy();
    // A removable volume's own folder: /Volumes/<name>, gvfs shares.
    let parts: Vec<&str> = text.split('/').collect();
    let volume = if cfg!(target_os = "macos") {
        (parts.len() > 2 && parts[1] == "Volumes").then(|| parts[..3].join("/"))
    } else {
        (parts.len() > 5
            && parts[1] == "run"
            && parts[2] == "user"
            && parts[3].chars().all(|c| c.is_ascii_digit())
            && !parts[3].is_empty()
            && parts[4] == "gvfs")
            .then(|| parts[..6].join("/"))
    };
    if let Some(volume) = volume {
        return not_empty(Path::new(&volume));
    }
    if cfg!(target_os = "linux") {
        if let Some(mount) = ["/media", "/run/media", "/mnt"]
            .into_iter()
            .find(|m| text.starts_with(&format!("{m}/")))
        {
            return mount_point_between(Path::new(mount), real.parent().unwrap_or(&real));
        }
    }
    let home = directories::BaseDirs::new()
        .and_then(|b| bruno_files::paths::canonical(b.home_dir()).ok())
        .filter(|home| {
            bruno_files::paths::within(&real, home) && !bruno_files::paths::same(&real, home)
        });
    match home {
        Some(home) => nearest_folder_not_empty(&home),
        None => nearest_folder_not_empty(real.parent().unwrap_or(&real)),
    }
}

/// Any folder from `dir` up to (not including) `mount` is on another
/// device than its parent: a drive is mounted there.
#[cfg(unix)]
fn mount_point_between(mount: &Path, dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    dir.ancestors()
        .take_while(|d| d.starts_with(mount) && *d != mount)
        .any(|d| {
            let parent = d.parent().unwrap_or(d);
            match (fs::metadata(d), fs::metadata(parent)) {
                (Ok(a), Ok(b)) => a.dev() != b.dev(),
                _ => false,
            }
        })
}

#[cfg(not(unix))]
fn mount_point_between(_mount: &Path, _dir: &Path) -> bool {
    false
}

/// Bruno's `removeDeletedAndListRecentCollections`: drops the rows of
/// deleted folders and returns the rest, newest first.
pub fn prune(list: &mut Vec<Recent>) -> bool {
    let before = list.len();
    list.retain(|r| !folder_deleted(&r.path));
    list.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
    list.len() != before
}

/// The UTC calendar date of a time in milliseconds: (year, month 1-12, day).
pub(crate) fn civil(ms: u64) -> (i64, u32, u32) {
    let days = (ms / 86_400_000) as i64;
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Bruno's `formatRelativeTime` for a Recents row (calendar days in UTC).
pub fn relative_time(then: u64, now: u64) -> String {
    const MINUTE: u64 = 60_000;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let elapsed = now.saturating_sub(then);
    if elapsed < MINUTE {
        return "just now".into();
    }
    if elapsed < HOUR {
        return format!("{}m ago", elapsed / MINUTE);
    }
    if elapsed < DAY {
        return format!("{}h ago", elapsed / HOUR);
    }
    let days = now / DAY - then / DAY;
    if days <= 1 {
        return "yesterday".into();
    }
    if days < 7 {
        return format!("{days}d ago");
    }
    if days < 30 {
        return format!("{}w ago", days / 7);
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (year, month, day) = civil(then);
    let month = MONTHS[month as usize - 1];
    if year == civil(now).0 {
        format!("{month} {day}")
    } else {
        format!("{month} {day}, {year}")
    }
}

/// The system the terminal opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// One way to start a terminal: the program, its arguments and the folder
/// it starts in. No shell reads any of it, and the folder is passed as the
/// working directory (on macOS as one argument of `open`), so its name
/// cannot run anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
}

/// Terminals tried on Linux, in order, after `$TERMINAL`.
const LINUX_TERMINALS: [&str; 8] = [
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "kitty",
    "alacritty",
    "wezterm",
    "xterm",
];

/// Whether `$TERMINAL` names a program to start: an absolute path, or a
/// bare name looked up in `PATH`. A relative path such as `./run.sh` is
/// never taken, as it would start from the collection's folder.
fn terminal_program(terminal: &str) -> bool {
    !terminal.is_empty()
        && !terminal.contains(char::is_whitespace)
        && (Path::new(terminal).is_absolute() || !terminal.contains(['/', '\\']))
}

/// Windows' own cmd.exe, by its full path.
fn windows_cmd() -> OsString {
    let root = std::env::var_os("SystemRoot")
        .filter(|r| Path::new(r).is_absolute())
        .unwrap_or_else(|| r"C:\Windows".into());
    let mut path = PathBuf::from(root);
    path.push("System32");
    path.push("cmd.exe");
    path.into_os_string()
}

/// The ways to open a terminal at `dir`, tried in turn. `terminal` is the
/// user's `$TERMINAL`, used only as a program name.
pub fn terminal_launches(
    dir: &Path,
    platform: Platform,
    terminal: Option<&str>,
) -> Result<Vec<Launch>> {
    if !dir.is_absolute() {
        bail!("The folder must be an absolute path");
    }
    let launch = |program: OsString, args: Vec<OsString>| Launch {
        program,
        args,
        cwd: dir.to_owned(),
    };
    Ok(match platform {
        Platform::Mac => vec![launch(
            "/usr/bin/open".into(),
            vec!["-a".into(), "Terminal".into(), dir.as_os_str().to_owned()],
        )],
        // A new console (CREATE_NEW_CONSOLE) in the folder; cmd takes no
        // argument, so nothing is parsed.
        Platform::Windows => vec![launch(windows_cmd(), Vec::new())],
        Platform::Linux => terminal
            .map(str::trim)
            .filter(|t| terminal_program(t))
            .into_iter()
            .chain(LINUX_TERMINALS)
            .map(|program| launch(program.into(), Vec::new()))
            .collect(),
    })
}

/// A bare program name as the absolute path `PATH` gives it, looking only
/// in absolute folders (an empty or relative `PATH` entry would mean the
/// collection's folder). An absolute program stays as it is.
fn in_path(program: &OsString, path: Option<&std::ffi::OsStr>) -> Option<OsString> {
    let name = Path::new(program);
    if name.is_absolute() {
        return Some(program.clone());
    }
    std::env::split_paths(path?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .map(PathBuf::into_os_string)
}

/// Open the system terminal at `dir`.
pub fn open_terminal(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        bail!("path: {} does not exist", dir.display());
    }
    let terminal = std::env::var("TERMINAL").ok();
    let launches = terminal_launches(dir, Platform::current(), terminal.as_deref())?;
    let path = std::env::var_os("PATH");
    for launch in launches {
        let Some(program) = in_path(&launch.program, path.as_deref()) else {
            continue;
        };
        let mut command = std::process::Command::new(&program);
        command
            .args(&launch.args)
            .current_dir(&launch.cwd)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
            command.creation_flags(CREATE_NEW_CONSOLE);
        }
        if let Ok(mut child) = command.spawn() {
            // Reap it off the UI thread.
            std::thread::spawn(move || child.wait());
            return Ok(());
        }
    }
    bail!("Could not open a terminal")
}

#[cfg(test)]
#[path = "workspaces_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workspaces_qa_tests.rs"]
mod qa_tests;
