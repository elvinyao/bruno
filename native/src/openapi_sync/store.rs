//! Where OpenAPI sync keeps its state, as Bruno does: the sync settings in
//! the collection (`openapi` in bruno.json, `extensions.bruno.openapi` in
//! opencollection.yml, a local spec file's path relative to the
//! collection) and the last synced spec in the app's `specs` folder with
//! `metadata.json` mapping each collection to its spec file.
use super::merge::{js_json, js_parse};
use anyhow::{anyhow, bail, Context, Result};
use bruno_files::atomic::Access;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const AUTH_PLACEMENTS: [&str; 2] = ["request", "collection"];
pub const REQUEST_NAME_SOURCES: [&str; 4] = ["summary", "operationId", "description", "path"];
pub const DEFAULT_AUTH_PLACEMENT: &str = "request";
pub const DEFAULT_REQUEST_NAME_SOURCE: &str = "summary";
const GROUP_BY: [&str; 2] = ["tags", "path"];

/// The app's folder for synced specs, outside any collection.
pub fn default_specs_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(
        directories::ProjectDirs::from("com", "Bruno", "Bruno Native")?
            .config_dir()
            .join("specs"),
    )
}

/// `isValidHttpUrl`.
pub fn is_http_url(text: &str) -> bool {
    url::Url::parse(text).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

/// `path.resolve` without touching the disk.
pub fn resolve(base: &Path, path: &str) -> PathBuf {
    let joined = base.join(path);
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    out.push(c);
                }
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// `resolveSourceUrl`: a local spec's absolute path; URLs stay.
pub fn resolve_source(root: &Path, source: &str) -> String {
    if source.is_empty() || is_http_url(source) {
        return source.to_owned();
    }
    resolve(root, source).to_string_lossy().into_owned()
}

/// A local spec's path as the collection stores it.
fn stored_source(root: &Path, source: &str) -> String {
    if source.is_empty() || is_http_url(source) {
        return source.to_owned();
    }
    crate::collconfig::relative_path(root, Path::new(source))
}

/// `getCollectionFormat`.
pub fn is_yml(root: &Path) -> bool {
    root.join("opencollection.yml").is_file()
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(crate::transfer::js::truthy)
}

/// `normalizeOpenApiSyncConfigs` of @usebruno/common.
pub fn normalize_entries(entries: &Value) -> Vec<Value> {
    let Some(list) = entries.as_array() else {
        return vec![];
    };
    list.iter()
        .filter(|e| {
            e.get("sourceUrl")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
        })
        .map(|e| {
            let mut m = Map::new();
            m.insert("sourceUrl".into(), e["sourceUrl"].clone());
            let pick = |m: &mut Map<String, Value>, k: &str, allowed: &[&str]| {
                if let Some(v) = e
                    .get(k)
                    .and_then(Value::as_str)
                    .filter(|v| allowed.contains(v))
                {
                    m.insert(k.into(), v.into());
                }
            };
            pick(&mut m, "groupBy", &GROUP_BY);
            pick(&mut m, "authPlacement", &AUTH_PLACEMENTS);
            pick(&mut m, "requestNameSource", &REQUEST_NAME_SOURCES);
            for k in ["lastSyncDate", "specHash"] {
                if truthy(e.get(k)) {
                    m.insert(k.into(), e[k].clone());
                }
            }
            m.insert(
                "autoCheck".into(),
                (e.get("autoCheck") != Some(&Value::Bool(false))).into(),
            );
            let interval = e
                .get("autoCheckInterval")
                .filter(|v| crate::transfer::js::truthy(v));
            m.insert(
                "autoCheckInterval".into(),
                interval.cloned().unwrap_or_else(|| 5.into()),
            );
            Value::Object(m)
        })
        .collect()
}

/// A collection's settings file with its OpenAPI sync entries.
#[derive(Clone, Debug)]
pub struct Config {
    pub root: PathBuf,
    pub yml: bool,
    path: PathBuf,
    source: String,
    /// The `openapi` entries, local sources resolved to absolute paths.
    pub entries: Vec<Value>,
}

/// The first sync entry, as the tab reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncConfig {
    pub source_url: String,
    pub group_by: String,
    pub auth_placement: Option<String>,
    pub request_name_source: Option<String>,
    pub last_sync_date: Option<String>,
    pub spec_hash: Option<String>,
    pub auto_check: bool,
    pub auto_check_interval: u64,
}

impl SyncConfig {
    pub fn of(entry: &Value) -> Self {
        let text = |k: &str| entry.get(k).and_then(Value::as_str).map(str::to_owned);
        Self {
            source_url: text("sourceUrl").unwrap_or_default(),
            group_by: text("groupBy")
                .filter(|g| !g.is_empty())
                .unwrap_or_else(|| "tags".into()),
            auth_placement: text("authPlacement"),
            request_name_source: text("requestNameSource"),
            last_sync_date: text("lastSyncDate").filter(|s| !s.is_empty()),
            spec_hash: text("specHash").filter(|s| !s.is_empty()),
            auto_check: entry.get("autoCheck") != Some(&Value::Bool(false)),
            auto_check_interval: entry
                .get("autoCheckInterval")
                .and_then(Value::as_f64)
                .filter(|v| *v > 0.0)
                .map_or(5, |v| v as u64),
        }
    }

    /// The import options a sync converts the spec with
    /// (`specConversionOptions`).
    pub fn conversion(&self, root: &Path) -> crate::transfer::openapi::Options {
        let collection_auth = (self.auth_placement.as_deref() == Some("collection"))
            .then(|| collection_root_auth(root));
        crate::transfer::openapi::Options {
            group_by: self.group_by.clone(),
            auth_placement: self.auth_placement.clone().unwrap_or_default(),
            request_name_source: self.request_name_source.clone().unwrap_or_default(),
            yml: is_yml(root),
            collection_auth,
        }
    }
}

/// `collectionRootAuth`: the collection's own auth as Bruno's auth object.
fn collection_root_auth(root: &Path) -> Value {
    match bruno_files::read_collection(root) {
        Ok(scope) if !scope.auth_type.is_empty() => {
            crate::transfer::export::auth_json(&scope.auth_type, &scope.auth)
        }
        _ => json!({"mode": "none"}),
    }
}

impl Config {
    /// `loadBrunoConfig`.
    pub fn load(root: &Path) -> Result<Self> {
        let yml = is_yml(root);
        let path = root.join(if yml {
            "opencollection.yml"
        } else {
            "bruno.json"
        });
        let source = fs::read_to_string(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                anyhow!(
                    "{} not found",
                    if yml {
                        "opencollection.yml"
                    } else {
                        "bruno.json"
                    }
                )
            } else {
                anyhow!(e)
            }
        })?;
        let text = source.strip_prefix('\u{feff}').unwrap_or(&source);
        let entries = if yml {
            let doc: Value = serde_yaml_ng::from_str(text).context("Invalid opencollection.yml")?;
            normalize_entries(&doc["extensions"]["bruno"]["openapi"])
        } else {
            let doc: Value = serde_json::from_str(text).context("Invalid bruno.json")?;
            match doc.get("openapi") {
                Some(Value::Array(a)) => a.clone(),
                _ => vec![],
            }
        };
        let entries = entries
            .into_iter()
            .map(|mut e| {
                if let Some(s) = e.get("sourceUrl").and_then(Value::as_str) {
                    let resolved = resolve_source(root, s);
                    e["sourceUrl"] = resolved.into();
                }
                e
            })
            .collect();
        Ok(Self {
            root: root.to_owned(),
            yml,
            path,
            source,
            entries,
        })
    }

    pub fn sync(&self) -> Option<SyncConfig> {
        self.entries.first().map(SyncConfig::of)
    }

    /// `saveBrunoConfig`: write the entries back, local sources relative to
    /// the collection; with no entries the `openapi` key goes.
    pub fn save(&mut self) -> Result<()> {
        let stored: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                let mut e = e.clone();
                if let Some(s) = e.get("sourceUrl").and_then(Value::as_str) {
                    e["sourceUrl"] = stored_source(&self.root, s).into();
                }
                e
            })
            .collect();
        let bom = self.source.starts_with('\u{feff}');
        let text = self.source.strip_prefix('\u{feff}').unwrap_or(&self.source);
        let mut output = if self.yml {
            let entries = normalize_entries(&Value::Array(stored));
            bruno_files::patch_yaml(text, |doc| {
                use serde_yaml_ng::{Mapping, Value as Y};
                if entries.is_empty() {
                    if let Some(bruno) = doc
                        .get_mut("extensions")
                        .and_then(|e| e.get_mut("bruno"))
                        .and_then(Y::as_mapping_mut)
                    {
                        bruno.remove("openapi");
                        if bruno.is_empty() {
                            if let Some(ext) = doc.get_mut("extensions").and_then(Y::as_mapping_mut)
                            {
                                ext.remove("bruno");
                            }
                        }
                    }
                    if doc
                        .get("extensions")
                        .and_then(Y::as_mapping)
                        .is_some_and(Mapping::is_empty)
                    {
                        if let Some(m) = doc.as_mapping_mut() {
                            m.remove("extensions");
                        }
                    }
                    return;
                }
                if !doc["extensions"].is_mapping() {
                    doc["extensions"] = Y::Mapping(Mapping::new());
                }
                if !doc["extensions"]["bruno"].is_mapping() {
                    doc["extensions"]["bruno"] = Y::Mapping(Mapping::new());
                }
                doc["extensions"]["bruno"]["openapi"] =
                    serde_yaml_ng::to_value(&entries).unwrap_or_default();
            })?
        } else {
            let mut doc: Value = serde_json::from_str(text).context("Invalid bruno.json")?;
            let map = doc
                .as_object_mut()
                .context("bruno.json is not a JSON object")?;
            if stored.is_empty() {
                map.shift_remove("openapi");
            } else {
                map.insert("openapi".into(), Value::Array(stored));
            }
            let mut out = js_json(&doc, 2);
            if text.ends_with('\n') {
                out.push('\n');
            }
            out
        };
        if bom && !output.starts_with('\u{feff}') {
            output.insert(0, '\u{feff}');
        }
        bruno_files::write_checked(&self.path, Some(&self.source), &output).map_err(
            |e| match e {
                bruno_files::Error::Stale => anyhow!(
                    "{} changed on disk. Reload and try again.",
                    self.path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
                other => anyhow!(other),
            },
        )?;
        self.source = output;
        Ok(())
    }

    /// Set keys of the first entry (`{ ...entry, ...patch }`).
    pub fn patch_first(&mut self, patch: &[(&str, Value)]) {
        if let Some(Value::Object(m)) = self.entries.first_mut() {
            for (k, v) in patch {
                m.insert((*k).into(), v.clone());
            }
        }
    }
}

/// `renderer:update-openapi-sync-config`: merge allowed keys into the
/// single entry, or create it with auto-check on every 5 minutes.
pub fn update_config(root: &Path, config: &Map<String, Value>) -> Result<()> {
    const ALLOWED: [&str; 8] = [
        "sourceUrl",
        "groupBy",
        "authPlacement",
        "requestNameSource",
        "lastSyncDate",
        "specHash",
        "autoCheck",
        "autoCheckInterval",
    ];
    let mut file = Config::load(root)?;
    let mut clean = Map::new();
    for k in ALLOWED {
        if let Some(v) = config.get(k) {
            clean.insert(k.into(), v.clone());
        }
    }
    let source = clean
        .get("sourceUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("sourceUrl is required to update openapi sync config"))?
        .to_owned();
    if source.contains("://") && !is_http_url(&source) {
        bail!("Invalid URL: only http and https URLs are allowed");
    }
    clean.insert("sourceUrl".into(), resolve_source(root, &source).into());
    for (k, allowed) in [
        ("authPlacement", &AUTH_PLACEMENTS[..]),
        ("requestNameSource", &REQUEST_NAME_SOURCES[..]),
    ] {
        if let Some(v) = clean.get(k) {
            if !v.as_str().is_some_and(|s| allowed.contains(&s)) {
                bail!("{k} must be one of: {}", allowed.join(", "));
            }
        }
    }
    match file.entries.first() {
        Some(Value::Object(existing)) => {
            let mut m = existing.clone();
            for (k, v) in clean {
                m.insert(k, v);
            }
            file.entries = vec![Value::Object(m)];
        }
        _ => {
            clean.entry("autoCheck").or_insert(true.into());
            clean.entry("autoCheckInterval").or_insert(5.into());
            file.entries = vec![Value::Object(clean)];
        }
    }
    file.save()
}

// ---------------------------------------------------------------------------
// Specs folder

/// The app's specs folder (`<userData>/specs`).
#[derive(Clone, Debug)]
pub struct Specs {
    pub dir: PathBuf,
}

/// The metadata key of a collection: its path as text.
pub fn key(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

impl Specs {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn metadata_path(&self) -> PathBuf {
        self.dir.join("metadata.json")
    }

    /// `loadSpecMetadata`: unreadable metadata reads as empty.
    pub fn metadata(&self) -> Map<String, Value> {
        fs::read_to_string(self.metadata_path())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    /// `saveSpecMetadata`: written to a temporary file, then renamed.
    pub fn save_metadata(&self, meta: &Map<String, Value>) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        bruno_files::atomic::replace(
            &self.metadata_path(),
            js_json(&Value::Object(meta.clone()), 2).as_bytes(),
            Access::Shared,
        )?;
        Ok(())
    }

    /// The stored spec's file name for a collection.
    pub fn entry(&self, root: &Path) -> Option<String> {
        self.metadata()
            .get(&key(root))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|e| e.get("filename"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    /// The stored spec file, when it is there. A file name that would lead
    /// out of the specs folder is not followed.
    pub fn stored_path(&self, root: &Path) -> Option<PathBuf> {
        let name = self.entry(root)?;
        let mut parts = Path::new(&name).components();
        if !matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        ) {
            return None;
        }
        let path = self.dir.join(name);
        path.is_file().then_some(path)
    }

    /// `renderer:read-openapi-spec`.
    pub fn read(&self, root: &Path) -> Result<String> {
        let path = self
            .stored_path(root)
            .ok_or_else(|| anyhow!("Spec file not found"))?;
        Ok(fs::read_to_string(path)?)
    }

    /// `saveOpenApiSpecFile`: one spec per collection, its file name kept
    /// across syncs.
    pub fn save(&self, root: &Path, content: &str, source: &str) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut meta = self.metadata();
        let filename = match self.entry(root).filter(|n| {
            let mut c = Path::new(n).components();
            matches!((c.next(), c.next()), (Some(Component::Normal(_)), None))
        }) {
            Some(name) => name,
            None => format!(
                "{}.{}",
                random_uuid(),
                if is_yaml_content(content) {
                    "yaml"
                } else {
                    "json"
                }
            ),
        };
        meta.insert(
            key(root),
            json!([{ "filename": filename, "sourceUrl": resolve_source(root, source) }]),
        );
        self.save_metadata(&meta)?;
        bruno_files::atomic::replace(
            &self.dir.join(&filename),
            content.as_bytes(),
            Access::Shared,
        )?;
        Ok(())
    }

    /// `cleanupSpecFilesForCollection`, when a collection is removed: every
    /// stored file of the collection and its metadata entry go.
    pub fn cleanup(&self, root: &Path) -> Result<()> {
        let mut meta = self.metadata();
        let entries = meta
            .get(&key(root))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for name in entries
            .iter()
            .filter_map(|e| e.get("filename").and_then(Value::as_str))
        {
            let mut c = Path::new(name).components();
            if !matches!((c.next(), c.next()), (Some(Component::Normal(_)), None)) {
                continue;
            }
            let path = self.dir.join(name);
            if path.is_file() {
                fs::remove_file(path)?;
            }
        }
        if !entries.is_empty() {
            meta.shift_remove(&key(root));
            self.save_metadata(&meta)?;
        }
        Ok(())
    }

    /// The removal part of disconnecting: the metadata entry goes, and the
    /// file when asked.
    pub fn remove(&self, root: &Path, delete_file: bool) -> Result<()> {
        let mut meta = self.metadata();
        if delete_file {
            if let Some(path) = self.stored_path(root) {
                fs::remove_file(path)?;
            }
        }
        if meta.shift_remove(&key(root)).is_some() {
            self.save_metadata(&meta)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Sources confirmed on this machine (D-consent; Bruno has no such step)

const CONFIRMED_FILE: &str = "confirmed-sources.json";

/// How a source came to be confirmed: chosen by the user in this app (a
/// file picked or typed, a URL entered), or found in the collection and
/// allowed once in the tab's prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    Chosen,
    Allowed,
}

/// The text a source is confirmed by: a URL as it is, a local file as its
/// absolute path (lexical, so nothing on the disk is touched to compare).
fn consent_key(root: &Path, source: &str) -> String {
    let source = source.trim();
    if is_http_url(source) {
        source.to_owned()
    } else {
        resolve(root, source).to_string_lossy().into_owned()
    }
}

/// Whether a path's text names an absolute, drive, UNC or device path on
/// any system: a collection may come from another machine.
pub fn looks_absolute(source: &str) -> bool {
    let b = source.as_bytes();
    source.starts_with('/')
        || source.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || Path::new(source).has_root()
        || Path::new(source).is_absolute()
}

impl Specs {
    fn confirmed_path(&self) -> PathBuf {
        self.dir.join(CONFIRMED_FILE)
    }

    fn confirmed_all(&self) -> Map<String, Value> {
        fs::read_to_string(self.confirmed_path())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    /// How the user confirmed `source` for this collection on this
    /// machine, if they have.
    pub fn consent(&self, root: &Path, source: &str) -> Option<Consent> {
        let want = consent_key(root, source);
        let all = self.confirmed_all();
        let entries = all.get(&key(root)).and_then(Value::as_array)?;
        let mut found = None;
        for e in entries {
            if e.get("source").and_then(Value::as_str) == Some(want.as_str()) {
                if e.get("chosen").and_then(Value::as_bool) == Some(true) {
                    return Some(Consent::Chosen);
                }
                found = Some(Consent::Allowed);
            }
        }
        found
    }

    /// Record the user's confirmation of `source`, kept in the app's own
    /// folder and never in the collection.
    pub fn confirm(&self, root: &Path, source: &str, how: Consent) -> Result<()> {
        if source.trim().is_empty() {
            return Ok(());
        }
        if self.consent(root, source) == Some(Consent::Chosen)
            || self.consent(root, source) == Some(how)
        {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let mut all = self.confirmed_all();
        let want = consent_key(root, source);
        let list = all.entry(key(root)).or_insert_with(|| Value::Array(vec![]));
        if !list.is_array() {
            *list = Value::Array(vec![]);
        }
        let list = list.as_array_mut().expect("array");
        list.retain(|e| e.get("source").and_then(Value::as_str) != Some(want.as_str()));
        list.push(json!({ "source": want, "chosen": how == Consent::Chosen }));
        bruno_files::atomic::replace(
            &self.confirmed_path(),
            js_json(&Value::Object(all), 2).as_bytes(),
            Access::Private,
        )?;
        Ok(())
    }
}

/// A random version 4 UUID, as `crypto.randomUUID()`.
pub fn random_uuid() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// `isYamlContent`: not JSON, and YAML that reads as an object or list.
pub fn is_yaml_content(content: &str) -> bool {
    if content.is_empty() || serde_json::from_str::<Value>(content).is_ok() {
        return false;
    }
    serde_yaml_ng::from_str::<Value>(content).is_ok_and(|v| v.is_object() || v.is_array())
}

/// `parseSpec`: JSON, else YAML.
pub fn parse_spec(content: &str) -> Option<Value> {
    let text = content.strip_prefix('\u{feff}').unwrap_or(content);
    js_parse(text).or_else(|| {
        serde_yaml_ng::from_str::<Value>(text)
            .ok()
            .map(super::merge::normalize)
    })
}

/// `generateSpecHash`: MD5 of the spec's `JSON.stringify`.
pub fn spec_hash(spec: &Value) -> String {
    use md5::{Digest, Md5};
    Md5::digest(js_json(spec, 0).as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `isValidOpenApiSpec`: OpenAPI 3.x with paths (Swagger 2.0 is not).
pub fn is_valid_spec(spec: &Value) -> bool {
    if !spec.is_object() || crate::transfer::js::truthy(&spec["swagger"]) {
        return false;
    }
    spec["openapi"]
        .as_str()
        .is_some_and(|v| v.starts_with("3."))
        && spec
            .get("paths")
            .is_some_and(|p| p.is_object() || p.is_array())
}

/// The error for a source that is not an OpenAPI 3.x spec.
pub fn invalid_spec_error(spec: Option<&Value>) -> &'static str {
    if spec.is_some_and(|s| crate::transfer::js::truthy(&s["swagger"])) {
        "Swagger 2.0 is not supported. Please convert your spec to OpenAPI 3.x."
    } else {
        "The source does not contain a valid OpenAPI 3.x specification"
    }
}

// ---------------------------------------------------------------------------
// Times

/// `new Date().toISOString()`.
pub fn now_iso() -> String {
    crate::envio::iso8601(std::time::SystemTime::now())
}

/// Milliseconds since the epoch of an ISO date (`Date.parse` of what
/// `toISOString` wrote, with or without milliseconds or zone).
pub fn parse_iso(text: &str) -> Option<i64> {
    let t = text.trim();
    let num = |s: &str| s.parse::<i64>().ok();
    let (date, time) = t.split_once('T').unwrap_or((t, "00:00:00Z"));
    let mut d = date.split('-');
    let (y, m, day) = (num(d.next()?)?, num(d.next()?)?, num(d.next()?)?);
    let (clock, offset) = if let Some(c) = time.strip_suffix('Z') {
        (c, 0)
    } else if let Some(i) = time.rfind(['+', '-']).filter(|i| *i > 0) {
        let (c, o) = time.split_at(i);
        let sign = if o.starts_with('-') { -1 } else { 1 };
        let mut parts = o[1..].split(':');
        let h = num(parts.next()?)?;
        let min = parts.next().and_then(num).unwrap_or(0);
        (c, sign * (h * 3600 + min * 60))
    } else {
        (time, 0)
    };
    let mut c = clock.split(':');
    let (h, min) = (num(c.next()?)?, num(c.next()?)?);
    let sec_text = c.next().unwrap_or("0");
    let (s, frac) = sec_text.split_once('.').unwrap_or((sec_text, "0"));
    let s = num(s)?;
    let ms = num(&format!("{:0<3}", &frac[..frac.len().min(3)]))?;
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + h * 3600 + min * 60 + s) - offset) * 1000 + ms)
}

/// moment's `fromNow()` with its default thresholds.
pub fn from_now(then_ms: i64, now_ms: i64) -> String {
    let diff = now_ms - then_ms;
    let future = diff < 0;
    let secs = (diff.abs() as f64) / 1000.0;
    let round = |x: f64| x.round() as i64;
    let (mins, hours, days) = (secs / 60.0, secs / 3600.0, secs / 86_400.0);
    let text = if round(secs) < 45 {
        "a few seconds".to_owned()
    } else if round(mins) <= 1 {
        "a minute".to_owned()
    } else if round(mins) < 45 {
        format!("{} minutes", round(mins))
    } else if round(hours) <= 1 {
        "an hour".to_owned()
    } else if round(hours) < 22 {
        format!("{} hours", round(hours))
    } else if round(days) <= 1 {
        "a day".to_owned()
    } else if round(days) < 26 {
        format!("{} days", round(days))
    } else {
        let months = round(days / 30.436_875);
        if months <= 1 {
            "a month".to_owned()
        } else if months < 11 {
            format!("{months} months")
        } else {
            let years = round(days / 365.25);
            if years <= 1 {
                "a year".to_owned()
            } else {
                format!("{years} years")
            }
        }
    };
    if future {
        format!("in {text}")
    } else {
        format!("{text} ago")
    }
}

/// `moment(date).format('MMMM D, YYYY [at] h:mm A')` in local time.
pub fn long_date(ms: i64) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms.max(0) as u64);
    let local = ms / 1000 + bruno_http::clock::local_offset(at);
    let (days, rest) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m) = (rest / 3600, rest % 3600 / 60);
    let (h12, ampm) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!(
        "{} {day}, {year} at {h12}:{m:02} {ampm}",
        MONTHS[month as usize - 1]
    )
}
