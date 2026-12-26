//! What Bruno's OpenAPI sync IPC handlers do (bruno-electron
//! ipc/openapi-sync.js): fetch the spec, compare it with the last synced
//! spec and with the collection, show one endpoint's expected result, and
//! write a sync, a reset, a restore or a delete. Everything here touches
//! the disk or the network; the tab runs it off the UI thread.
use super::merge::{
    changed_name_and_docs, compare_request_fields, js_json, merge_spec_into_request,
    name_and_docs_from_spec, MergeOptions,
};
use super::schema;
use super::store::{self, Config, Specs, SyncConfig};
use crate::transfer::js::{at, string_of};
use anyhow::{anyhow, bail, Result};
use bruno_files::{Document, Request};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Folders a scan of the collection skips.
pub const RESERVED_FOLDER_NAMES: [&str; 4] = ["node_modules", ".git", "environments", "mocks"];
const COLLECTION_ROOT_BASENAMES: [&str; 4] = [
    "collection.bru",
    "collection.yml",
    "collection.yaml",
    "opencollection.yml",
];
const FOLDER_ROOT_BASENAMES: [&str; 3] = ["folder.bru", "folder.yml", "folder.yaml"];

/// `normalizeUrlPath`: a request URL down to a comparable path.
pub fn normalize_url_path(url: &str) -> String {
    use std::sync::OnceLock;
    static RES: OnceLock<[regex::Regex; 6]> = OnceLock::new();
    let res = RES.get_or_init(|| {
        [
            regex::Regex::new(r"\{\{[^}]+\}\}").expect("valid"),
            regex::Regex::new(r"^https?://[^/]+").expect("valid"),
            regex::Regex::new(r"\?.*$").expect("valid"),
            regex::Regex::new(r"\{([^}]+)\}").expect("valid"),
            regex::Regex::new(r"/+").expect("valid"),
            regex::Regex::new(r"/$").expect("valid"),
        ]
    });
    let s = res[0].replace_all(url, "");
    let s = res[1].replace(&s, "");
    let s = res[2].replace(&s, "");
    let s = res[3].replace_all(&s, ":$1");
    let s = res[4].replace_all(&s, "/");
    res[5].replace(&s, "").into_owned()
}

/// `METHOD:path` of a request item.
fn endpoint_id(item: &Value) -> String {
    let method = at(at(item, "request"), "method")
        .as_str()
        .filter(|m| !m.is_empty())
        .map_or_else(|| "GET".into(), str::to_uppercase);
    let url = at(at(item, "request"), "url").as_str().unwrap_or("");
    format!("{method}:{}", normalize_url_path(url))
}

/// Split `METHOD:path` on its first colon (paths keep their `:param`s).
pub fn split_id(id: &str) -> (String, String) {
    match id.split_once(':') {
        Some((m, p)) => (m.to_owned(), p.to_owned()),
        None => (id.to_owned(), String::new()),
    }
}

/// An endpoint in one of the sync's lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Endpoint {
    pub id: String,
    pub method: String,
    pub path: String,
    pub name: String,
    /// The file relative to the collection (collection endpoints).
    pub file_path: Option<PathBuf>,
    /// The file's full path (collection endpoints).
    pub pathname: Option<PathBuf>,
    /// `changes` of a modified endpoint, joined with ", ".
    pub changes: String,
    /// Name or docs changed in both the spec and the collection.
    pub conflicting_fields: Vec<String>,
    /// Modified in both the spec and the collection (Spec Updates).
    pub conflict: bool,
}

impl Endpoint {
    fn spec(id: &str, name: &str) -> Self {
        let (method, path) = split_id(id);
        Self {
            id: id.into(),
            method,
            path,
            name: name.into(),
            ..Default::default()
        }
    }
}

/// Spec items keyed by endpoint id, in Bruno's `Map` order: a later item
/// with the same id replaces an earlier one in its place.
#[derive(Default)]
pub struct SpecItems {
    pub order: Vec<String>,
    pub items: HashMap<String, (Value, Option<String>)>,
}

impl SpecItems {
    /// `buildSpecItemsMap`.
    pub fn of(items: &Value) -> Self {
        let mut out = Self::default();
        fn walk(items: &Value, folder: Option<&str>, out: &mut SpecItems) {
            for item in crate::transfer::js::items(items) {
                if at(item, "type").as_str() == Some("folder") && item.get("items").is_some() {
                    walk(at(item, "items"), at(item, "name").as_str(), out);
                } else if item.get("request").is_some_and(|r| !r.is_null()) {
                    let id = endpoint_id(item);
                    if !out.items.contains_key(&id) {
                        out.order.push(id.clone());
                    }
                    out.items
                        .insert(id, (item.clone(), folder.map(str::to_owned)));
                }
            }
        }
        walk(items, None, &mut out);
        out
    }

    pub fn get(&self, id: &str) -> Option<&Value> {
        self.items.get(id).map(|(v, _)| v)
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value, Option<&String>)> {
        self.order
            .iter()
            .filter_map(|id| self.items.get(id).map(|(v, f)| (id, v, f.as_ref())))
    }
}

/// `findItemInCollection`: the first request (depth first) with this
/// method and path, with its folder's name.
pub fn find_item<'a>(
    items: &'a Value,
    method: &str,
    path: &str,
) -> Option<(&'a Value, Option<&'a str>)> {
    fn walk<'a>(
        items: &'a Value,
        method: &str,
        target: &str,
        folder: Option<&'a str>,
    ) -> Option<(&'a Value, Option<&'a str>)> {
        for item in crate::transfer::js::items(items) {
            if at(item, "type").as_str() == Some("folder") && item.get("items").is_some() {
                if let Some(found) =
                    walk(at(item, "items"), method, target, at(item, "name").as_str())
                {
                    return Some(found);
                }
            }
            let req = at(item, "request");
            if at(req, "method")
                .as_str()
                .is_some_and(|m| m.to_lowercase() == method.to_lowercase())
                && normalize_url_path(at(req, "url").as_str().unwrap_or("")) == target
            {
                return Some((item, folder));
            }
        }
        None
    }
    walk(items, method, &normalize_url_path(path), None)
}

/// A request as Bruno's parsed request item, with the stored text of the
/// body modes the request is not in (as `parseRequest` reads the blocks).
pub fn item_of(r: &Request) -> Value {
    let mut item = crate::transfer::export::request_json(r, 1);
    let body = &mut item["request"]["body"];
    for (mode, text) in &r.inactive_bodies {
        if !text.is_empty() && body.get(mode).is_none() {
            body[mode.as_str()] = text.clone().into();
        }
    }
    if r.body_type != "formUrlEncoded" && !r.form.is_empty() {
        let mut other = r.clone();
        other.body_type = "formUrlEncoded".into();
        let form = crate::transfer::export::request_json(&other, 1);
        body["formUrlEncoded"] = form["request"]["body"]["formUrlEncoded"].clone();
    }
    if r.body_type != "multipartForm" && !r.multipart.is_empty() {
        let mut other = r.clone();
        other.body_type = "multipartForm".into();
        let form = crate::transfer::export::request_json(&other, 1);
        body["multipartForm"] = form["request"]["body"]["multipartForm"].clone();
    }
    item
}

fn is_request_file(name: &str, dir: &Path, root: &Path) -> bool {
    let lower = name.to_owned();
    (lower.ends_with(".bru") || lower.ends_with(".yml") || lower.ends_with(".yaml"))
        && !FOLDER_ROOT_BASENAMES.contains(&name)
        && !(bruno_files::paths::same(dir, root) && COLLECTION_ROOT_BASENAMES.contains(&name))
}

/// A request file of the collection.
#[derive(Clone)]
pub struct Local {
    pub full: PathBuf,
    pub rel: PathBuf,
    pub item: Value,
    pub name: String,
}

/// Every HTTP request file under `root`, read as Bruno's scan does:
/// reserved folders skipped, folder and collection files left out, files
/// that do not read as HTTP requests skipped. Names are sorted, links are
/// not followed.
pub fn scan(root: &Path) -> Vec<Local> {
    fn walk(dir: &Path, rel: &Path, root: &Path, out: &mut Vec<Local>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if RESERVED_FOLDER_NAMES.contains(&name.as_str()) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let full = entry.path();
            let rel = rel.join(&name);
            if kind.is_dir() {
                walk(&full, &rel, root, out);
            } else if kind.is_file() && is_request_file(&name, dir, root) {
                if let Ok(doc) = Document::open(&full) {
                    let request = doc.request;
                    let name = if request.name.is_empty() {
                        name.clone()
                    } else {
                        request.name.clone()
                    };
                    out.push(Local {
                        item: item_of(&request),
                        full,
                        rel,
                        name,
                    });
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(root, Path::new(""), root, &mut out);
    out
}

/// `findRequestFileOnDisk`.
fn find_on_disk(root: &Path, method: &str, path: &str) -> Option<Local> {
    scan(root).into_iter().find(|l| {
        at(at(&l.item, "request"), "method")
            .as_str()
            .is_some_and(|m| m.to_uppercase() == method)
            && normalize_url_path(at(at(&l.item, "request"), "url").as_str().unwrap_or("")) == path
    })
}

/// The spec converted to a Bruno collection.
pub fn convert(spec: &Value, sync: &SyncConfig, root: &Path) -> Result<Value> {
    crate::transfer::openapi::to_bruno(spec, &sync.conversion(root))
}

fn sync_of(root: &Path) -> SyncConfig {
    Config::load(root)
        .ok()
        .and_then(|c| c.sync())
        .unwrap_or_else(|| SyncConfig {
            group_by: "tags".into(),
            ..Default::default()
        })
}

fn stored_spec(specs: &Specs, root: &Path) -> Option<Value> {
    let text = fs::read_to_string(specs.stored_path(root)?).ok()?;
    store::parse_spec(&text).filter(Value::is_object)
}

// ---------------------------------------------------------------------------
// Fetching the spec

/// A failed fetch, with Bruno's error code for a missing source file.
#[derive(Clone, Debug, PartialEq)]
pub struct FetchError {
    pub message: String,
    pub file_not_found: bool,
}

impl FetchError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            file_not_found: false,
        }
    }
}

/// The spec's text and its parsed value.
pub type Fetched = std::result::Result<(String, Option<Value>), FetchError>;

const MAX_SPEC: u64 = 100 * 1024 * 1024;

/// The message for a local spec the collection names outside itself.
pub const OUTSIDE_COLLECTION: &str =
    "The spec file must be inside the collection. Choose it again in Connection Settings.";

/// A local spec's file, checked before anything is read: a path the
/// collection gives must be relative and lead to a regular file inside the
/// collection (after links are followed); a file the user chose in this
/// app (recorded on this machine) may be anywhere, but is still a regular
/// file. Absolute, UNC and device paths from the collection are refused
/// before the disk is touched.
pub fn local_spec(specs: &Specs, root: &Path, source: &str) -> Result<PathBuf, FetchError> {
    let lexical = store::resolve(root, source);
    let chosen = specs.consent(root, source) == Some(store::Consent::Chosen);
    if !chosen && (store::looks_absolute(source) || !bruno_files::paths::within(&lexical, root)) {
        return Err(FetchError::new(OUTSIDE_COLLECTION));
    }
    if fs::symlink_metadata(&lexical).is_err() {
        return Err(FetchError {
            message: format!("Spec file not found at: {source}"),
            file_not_found: true,
        });
    }
    let real =
        bruno_files::paths::canonical(&lexical).map_err(|e| FetchError::new(e.to_string()))?;
    if !chosen {
        let real_root =
            bruno_files::paths::canonical(root).map_err(|e| FetchError::new(e.to_string()))?;
        if !bruno_files::paths::within(&real, &real_root) {
            return Err(FetchError::new(OUTSIDE_COLLECTION));
        }
    }
    let meta = fs::metadata(&real).map_err(|e| FetchError::new(e.to_string()))?;
    if !meta.is_file() {
        return Err(FetchError::new("The spec source is not a regular file"));
    }
    Ok(real)
}

/// A local spec's bytes, at most [`MAX_SPEC`].
fn read_local(path: &Path) -> Result<Vec<u8>, FetchError> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|e| FetchError::new(e.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAX_SPEC + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| FetchError::new(e.to_string()))?;
    if bytes.len() as u64 > MAX_SPEC {
        return Err(FetchError::new("The spec file is too large"));
    }
    Ok(bytes)
}

/// At most this many redirects are followed for a spec URL, never from
/// https to http (D-consent).
pub const MAX_REDIRECTS: usize = 5;

/// `fetchSpecFromSource`: a local file (relative to the collection) or an
/// http(s) URL, fetched with a cache-busting query and no-cache headers.
pub fn fetch_source(
    rt: &tokio::runtime::Handle,
    specs: &Specs,
    root: &Path,
    source: &str,
) -> Fetched {
    if source.is_empty() {
        return Err(FetchError::new(
            "Invalid source: only http/https URLs and local file paths are allowed",
        ));
    }
    let content = if !store::is_http_url(source) {
        let path = local_spec(specs, root, source)?;
        let bytes = read_local(&path)?;
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        let bust = format!(
            "{source}{}_={}",
            if source.contains('?') { '&' } else { '?' },
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let source = source.to_owned();
        rt.block_on(async move {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::custom(|attempt| {
                    let downgrade = attempt.url().scheme() != "https"
                        && attempt.previous().iter().any(|u| u.scheme() == "https");
                    if attempt.previous().len() > MAX_REDIRECTS {
                        attempt.error("too many redirects")
                    } else if downgrade {
                        attempt.error("redirect from https to http")
                    } else {
                        attempt.follow()
                    }
                }))
                .build()
                .map_err(|e| FetchError::new(e.to_string()))?;
            let reason = |e: &reqwest::Error| -> String {
                let text = format!("{e:?}").to_lowercase();
                if e.is_timeout() {
                    "ECONNABORTED".into()
                } else if text.contains("dns") || text.contains("failed to lookup") {
                    "ENOTFOUND".into()
                } else if e.is_connect() {
                    "ECONNREFUSED".into()
                } else {
                    "ERR_NETWORK".into()
                }
            };
            let response = client
                .get(&bust)
                .header("Cache-Control", "no-cache, no-store, must-revalidate")
                .header("Pragma", "no-cache")
                .send()
                .await
                .map_err(|e| {
                    FetchError::new(format!("Could not reach {source} ({})", reason(&e)))
                })?;
            let status = response.status();
            if !status.is_success() {
                return Err(FetchError::new(format!(
                    "Failed to fetch spec: {} {}",
                    status.as_u16(),
                    status.canonical_reason().unwrap_or("")
                )));
            }
            let bytes = crate::transfer::detect::read_capped(response, &source, MAX_SPEC)
                .await
                .map_err(|e| FetchError::new(format!("{e:#}")))?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        })?
    };
    let spec = store::parse_spec(&content);
    Ok((content, spec))
}

/// `renderer:fetch-openapi-spec`: the text of a valid OpenAPI 3.x spec.
pub fn fetch_valid(
    rt: &tokio::runtime::Handle,
    specs: &Specs,
    root: &Path,
    source: &str,
) -> Result<String, String> {
    match fetch_source(rt, specs, root, source) {
        Err(e) => Err(e.message),
        Ok((content, spec)) => match spec {
            Some(s) if store::is_valid_spec(&s) => Ok(content),
            other => Err(store::invalid_spec_error(other.as_ref()).into()),
        },
    }
}

/// `renderer:check-openapi-updates`: whether the source's hash differs
/// from the stored one.
pub fn check_updates(
    rt: &tokio::runtime::Handle,
    specs: &Specs,
    root: &Path,
    source: &str,
    stored_hash: Option<&str>,
) -> Result<bool, String> {
    let (_, spec) = fetch_source(rt, specs, root, source).map_err(|e| e.message)?;
    let hash = spec.as_ref().map(store::spec_hash);
    Ok(stored_hash != hash.as_deref())
}

// ---------------------------------------------------------------------------
// Spec against the last synced spec

/// `renderer:compare-openapi-specs`.
#[derive(Clone, Debug, Default)]
pub struct SpecDrift {
    pub is_valid: bool,
    pub error: Option<String>,
    pub file_not_found: bool,
    pub added: Vec<Endpoint>,
    pub removed: Vec<Endpoint>,
    pub modified: Vec<Endpoint>,
    pub unchanged: Vec<Endpoint>,
    pub version_changed: bool,
    pub stored_version: Option<String>,
    pub new_version: Option<String>,
    pub stored_title: Option<String>,
    pub new_title: Option<String>,
    pub metadata_changed: bool,
    pub has_changes: bool,
    pub stored_spec: Option<Value>,
    pub new_spec: Option<Value>,
    pub new_spec_content: Option<String>,
    pub spec_filename: String,
    pub has_remote_changes: bool,
    pub stored_spec_hash: Option<String>,
    pub remote_spec_hash: Option<String>,
    pub stored_spec_missing: bool,
    /// The side-by-side text diff of the pretty-printed specs.
    pub text_diff: Option<std::sync::Arc<super::textdiff::TextDiff>>,
}

fn info_text(spec: Option<&Value>, key: &str) -> Option<String> {
    spec.map(|s| &s["info"][key])
        .filter(|v| crate::transfer::js::truthy(v))
        .map(string_of)
}

/// `compareSpecs`: endpoints added, removed, modified and unchanged
/// between two specs, compared as Bruno requests.
pub fn compare_specs(
    old: Option<&Value>,
    new: Option<&Value>,
    sync: &SyncConfig,
    root: &Path,
) -> Result<SpecDrift> {
    let empty = json!({"items": []});
    let old_c = match old {
        Some(s) => convert(s, sync, root)?,
        None => empty.clone(),
    };
    let new_c = match new {
        Some(s) => convert(s, sync, root)?,
        None => empty,
    };
    let (old_items, new_items) = (
        SpecItems::of(&old_c["items"]),
        SpecItems::of(&new_c["items"]),
    );
    let mut d = SpecDrift::default();
    for (id, item, _) in new_items.iter() {
        let name = at(item, "name").as_str().unwrap_or("");
        match old_items.get(id) {
            None => d.added.push(Endpoint::spec(id, name)),
            Some(old_item) => {
                let cmp =
                    compare_request_fields(&old_item["request"], &item["request"], false, None);
                let names = changed_name_and_docs(Some(old_item), Some(item));
                if cmp.has_diff || !names.is_empty() {
                    let mut e = Endpoint::spec(id, name);
                    let mut changes = cmp.changes;
                    changes.extend(names.iter().map(|s| (*s).to_owned()));
                    e.changes = changes.join(", ");
                    d.modified.push(e);
                } else {
                    d.unchanged.push(Endpoint::spec(id, name));
                }
            }
        }
    }
    for (id, item, _) in old_items.iter() {
        if new_items.get(id).is_none() {
            d.removed
                .push(Endpoint::spec(id, at(item, "name").as_str().unwrap_or("")));
        }
    }
    d.stored_title = info_text(old, "title");
    d.new_title = info_text(new, "title");
    d.stored_version = info_text(old, "version");
    d.new_version = info_text(new, "version");
    d.version_changed = d.stored_version != d.new_version;
    let description_changed = info_text(old, "description") != info_text(new, "description");
    d.metadata_changed = d.stored_title != d.new_title || d.version_changed || description_changed;
    d.has_changes = !d.added.is_empty()
        || !d.removed.is_empty()
        || !d.modified.is_empty()
        || d.metadata_changed;
    Ok(d)
}

/// `prettyPrintSpec`.
fn pretty(content: &str) -> String {
    match super::merge::js_parse(content) {
        Some(v) => js_json(&v, 2),
        None => content.to_owned(),
    }
}

/// Fetch the source and compare it with the last synced spec.
pub fn compare(
    rt: &tokio::runtime::Handle,
    specs: &Specs,
    root: &Path,
    source: &str,
) -> Result<SpecDrift> {
    let stored_path = specs.stored_path(root);
    let stored_missing = stored_path.is_none();
    let stored_content = stored_path
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default();
    let stored = if stored_missing {
        None
    } else {
        store::parse_spec(&stored_content)
    };
    let (content, spec) = match fetch_source(rt, specs, root, source) {
        Ok(f) => f,
        Err(e) => {
            return Ok(SpecDrift {
                is_valid: false,
                error: Some(e.message),
                file_not_found: e.file_not_found,
                stored_spec: stored,
                stored_spec_missing: stored_missing,
                ..Default::default()
            })
        }
    };
    let Some(new_spec) = spec.filter(store::is_valid_spec) else {
        let parsed = store::parse_spec(&content);
        return Ok(SpecDrift {
            is_valid: false,
            error: Some(store::invalid_spec_error(parsed.as_ref()).into()),
            ..Default::default()
        });
    };
    let sync = sync_of(root);
    let mut d = compare_specs(stored.as_ref(), Some(&new_spec), &sync, root)?;
    d.is_valid = true;
    d.stored_spec_hash = stored.as_ref().map(store::spec_hash);
    d.remote_spec_hash = Some(store::spec_hash(&new_spec));
    d.has_remote_changes = d.stored_spec_hash != d.remote_spec_hash;
    d.stored_spec_missing = stored_missing;
    d.spec_filename = if store::is_yaml_content(&content) {
        "openapi.yaml".into()
    } else {
        "openapi.json".into()
    };
    d.text_diff = Some(std::sync::Arc::new(super::textdiff::TextDiff::new(
        &pretty(&stored_content),
        &pretty(&content),
    )));
    d.stored_spec = stored;
    d.new_spec = Some(new_spec);
    d.new_spec_content = Some(content);
    Ok(d)
}

// ---------------------------------------------------------------------------
// Collection against a spec

/// `renderer:get-collection-drift`.
#[derive(Clone, Debug, Default)]
pub struct Drift {
    pub no_stored_spec: bool,
    pub in_sync: Vec<Endpoint>,
    pub modified: Vec<Endpoint>,
    pub edited: Vec<Endpoint>,
    pub local_only: Vec<Endpoint>,
    pub missing: Vec<Endpoint>,
    /// The counts Bruno's drift reply carries (`specEndpointCount`,
    /// `collectionEndpointCount`); its UI shows neither.
    #[cfg_attr(not(test), allow(dead_code))]
    pub spec_endpoint_count: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub collection_endpoint_count: usize,
}

/// The body schema a spec declares for an endpoint (`declaredBodyOf`).
pub fn declared_body<'a>(spec: &'a Value, method: &str, path: &str) -> Option<schema::Node<'a>> {
    let paths = spec.get("paths")?.as_object()?;
    let target = normalize_url_path(path);
    let op_key = method.to_lowercase();
    let operation = |key: &str| -> Option<&'a Value> {
        let item = schema::deref(spec, paths.get(key))?;
        item.get(op_key.as_str()).filter(|o| o.is_object())
    };
    let matches = |key: &str| normalize_url_path(key) == target && operation(key).is_some();
    let template = regex::Regex::new(r":([^/]+)")
        .expect("valid")
        .replace_all(path, "{$1}")
        .into_owned();
    let key = if paths.contains_key(&template) && matches(&template) {
        template
    } else {
        paths.keys().find(|k| matches(k))?.clone()
    };
    let op = operation(&key)?;
    let body = schema::deref(spec, op.get("requestBody"))?;
    let media = body.get("content")?.as_object()?.values().next()?;
    if !media.is_object() {
        return None;
    }
    schema::node(spec, &[media.get("schema")])
}

/// Compare the collection's requests with `compare_spec`, or with the last
/// synced spec when none is given.
pub fn collection_drift(specs: &Specs, root: &Path, compare_spec: Option<&Value>) -> Result<Drift> {
    let config = Config::load(root)?;
    let sync = config.sync().unwrap_or_else(|| SyncConfig {
        group_by: "tags".into(),
        ..Default::default()
    });
    let stored_owned;
    let spec = match compare_spec {
        Some(s) => s,
        None => {
            let has_source = !sync.source_url.is_empty();
            match stored_spec_text(specs, root).filter(|_| has_source) {
                Some(text) => {
                    stored_owned = store::parse_spec(&text).unwrap_or(Value::Null);
                    &stored_owned
                }
                None => {
                    return Ok(Drift {
                        no_stored_spec: true,
                        ..Default::default()
                    })
                }
            }
        }
    };
    let spec_collection = convert(spec, &sync, root)?;
    let spec_items = SpecItems::of(&spec_collection["items"]);
    let stored_items = match compare_spec {
        Some(_) => stored_spec(specs, root)
            .and_then(|s| convert(&s, &sync, root).ok())
            .map(|c| SpecItems::of(&c["items"]))
            .unwrap_or_default(),
        None => SpecItems::default(),
    };
    let locals = scan(root);
    let mut d = Drift {
        collection_endpoint_count: locals.len(),
        spec_endpoint_count: spec_items.len(),
        ..Default::default()
    };
    let mut found = std::collections::HashSet::new();
    for local in &locals {
        let id = endpoint_id(&local.item);
        found.insert(id.clone());
        let (method, path) = split_id(&id);
        let base = Endpoint {
            id: id.clone(),
            method: method.clone(),
            path: path.clone(),
            name: local.name.clone(),
            file_path: Some(local.rel.clone()),
            pathname: Some(local.full.clone()),
            ..Default::default()
        };
        let Some(spec_item) = spec_items.get(&id) else {
            d.local_only.push(base);
            continue;
        };
        let actual = &local.item["request"];
        let any = compare_request_fields(&spec_item["request"], actual, false, None);
        let cmp = if compare_spec.is_some() {
            any.clone()
        } else {
            let declared = declared_body(spec, &method, &path);
            compare_request_fields(&spec_item["request"], actual, true, declared.as_ref())
        };
        let stored_item = stored_items.get(&id);
        let from_spec = name_and_docs_from_spec(stored_item, Some(spec_item), Some(&local.item));
        let edited_fields = changed_name_and_docs(stored_item, Some(&local.item));
        let conflicting: Vec<String> = from_spec
            .iter()
            .filter(|f| edited_fields.contains(f))
            .map(|f| (*f).to_owned())
            .collect();
        if any.has_diff || cmp.has_diff {
            d.edited.push(base.clone());
        }
        if cmp.has_diff || !from_spec.is_empty() {
            let mut changes = cmp.changes;
            changes.extend(from_spec.iter().map(|s| (*s).to_owned()));
            d.modified.push(Endpoint {
                changes: changes.join(", "),
                conflicting_fields: conflicting,
                ..base
            });
        } else {
            d.in_sync.push(base);
        }
    }
    for (id, item, _) in spec_items.iter() {
        if !found.contains(id) {
            let name = at(item, "name")
                .as_str()
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    at(at(item, "request"), "url")
                        .as_str()
                        .filter(|u| !u.is_empty())
                })
                .unwrap_or(id);
            d.missing.push(Endpoint::spec(id, name));
        }
    }
    Ok(d)
}

fn stored_spec_text(specs: &Specs, root: &Path) -> Option<String> {
    fs::read_to_string(specs.stored_path(root)?).ok()
}

/// What sync, or Reset, will make of one endpoint, beside what the
/// collection has now (`renderer:get-endpoint-diff-data`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EndpointDiff {
    /// The collection's request (None for a new endpoint).
    pub old: Option<Value>,
    /// The expected request (None for a removed endpoint).
    pub new: Option<Value>,
}

/// `transformToVisualFormat`.
fn visual(item: &Value) -> Value {
    let req = at(item, "request");
    let url = at(req, "url").as_str().unwrap_or("");
    let url = url.split('?').next().unwrap_or("");
    let params: Vec<Value> = crate::transfer::js::items(at(req, "params"))
        .into_iter()
        .map(|p| json!({"name": p["name"], "value": p["value"], "enabled": p["enabled"] != Value::Bool(false), "type": p["type"]}))
        .collect();
    let headers: Vec<Value> = crate::transfer::js::items(at(req, "headers"))
        .into_iter()
        .map(|h| json!({"name": h["name"], "value": h["value"], "enabled": h["enabled"] != Value::Bool(false)}))
        .collect();
    let docs = at(req, "docs")
        .as_str()
        .map(|d| d.replace("\r\n", "\n").replace('\r', "\n"))
        .unwrap_or_default();
    json!({
        "name": item["name"],
        "request": {
            "method": req["method"],
            "url": url,
            "params": params,
            "headers": headers,
            "body": if req["body"].is_object() { req["body"].clone() } else { json!({}) },
            "auth": if req["auth"].is_object() { req["auth"].clone() } else { json!({}) },
            "docs": docs,
        }
    })
}

/// `mergeOptionsFor`: the previous spec's item and the new spec's body
/// schema for an endpoint.
struct Previous {
    stored: Option<Value>,
}

impl Previous {
    fn load(specs: &Specs, root: &Path, sync: &SyncConfig, with_spec: bool) -> Self {
        let stored = with_spec
            .then(|| stored_spec(specs, root))
            .flatten()
            .and_then(|s| convert(&s, sync, root).ok());
        Self { stored }
    }

    fn item(&self, method: &str, path: &str) -> Value {
        self.stored
            .as_ref()
            .and_then(|c| find_item(&c["items"], method, path))
            .map(|(v, _)| v.clone())
            .unwrap_or_else(|| json!({"request": {"body": {}}}))
    }
}

/// `renderer:get-endpoint-diff-data`.
pub fn endpoint_diff(
    specs: &Specs,
    root: &Path,
    endpoint: &Endpoint,
    new_spec: Option<&Value>,
    preserve: bool,
    reset_to_spec: bool,
) -> Result<EndpointDiff> {
    let sync = Config::load(root)?.sync().unwrap_or_default();
    let (method, path) = split_id(&endpoint.id);
    let stored;
    let spec = match new_spec.filter(|_| !reset_to_spec) {
        Some(s) => s,
        None => {
            stored = (!sync.source_url.is_empty())
                .then(|| stored_spec(specs, root))
                .flatten()
                .ok_or_else(|| anyhow!("No spec available"))?;
            &stored
        }
    };
    let collection = convert(spec, &sync, root)?;
    let spec_item = find_item(&collection["items"], &method, &path).map(|(v, _)| v.clone());
    let actual = if let (true, Some(pathname)) = (reset_to_spec, endpoint.pathname.as_ref()) {
        if !inside(pathname, root) {
            bail!("Request file is outside the collection");
        }
        Some(item_of(&Document::open(pathname)?.request))
    } else {
        find_on_disk(root, &method.to_uppercase(), &path).map(|l| l.item)
    };
    let mut expected = spec_item.clone();
    if let (Some(spec_item), Some(actual)) = (&spec_item, &actual) {
        let previous = Previous::load(specs, root, &sync, true);
        let prev = previous.item(&method, &path);
        let declared = declared_body(spec, &method, &path);
        let merged = merge_spec_into_request(
            actual,
            spec_item,
            MergeOptions {
                full_reset: false,
                preserve: preserve || reset_to_spec,
                previous: Some(&prev),
                declared: declared.as_ref(),
                restore: reset_to_spec,
            },
        );
        let mut shown = spec_item.clone();
        shown["name"] = merged["name"].clone();
        shown["request"] = merged["request"].clone();
        expected = Some(shown);
    }
    Ok(EndpointDiff {
        old: actual.as_ref().map(visual),
        new: expected.as_ref().map(visual),
    })
}

// ---------------------------------------------------------------------------
// Writing

/// `isPathInsideCollection`.
pub fn inside(path: &Path, root: &Path) -> bool {
    let p = store::resolve(Path::new(""), &path.to_string_lossy());
    let r = store::resolve(Path::new(""), &root.to_string_lossy());
    bruno_files::paths::within(&p, &r) || bruno_files::paths::same(&p, &r)
}

/// Write a merged request item over the file it came from: only what the
/// sync sets (name, method, URL, params, headers, the body of the merged
/// mode, auth, docs) changes; scripts, tests, variables, assertions,
/// settings, tags and other body modes' blocks stay as they are.
pub(crate) fn write_merged(path: &Path, merged: &Value) -> Result<Warnings> {
    let yml = !path.extension().is_some_and(|e| e == "bru");
    let format = if yml {
        crate::transfer::write::FileFormat::Yml
    } else {
        crate::transfer::write::FileFormat::Bru
    };
    let mut doc = Document::open(path)?;
    let (new, issues) = crate::transfer::write::request_of_existing(merged, format);
    let r = &mut doc.request;
    if merged.get("name").is_some() {
        r.name = new.name;
    }
    r.method = new.method;
    r.url = new.url;
    r.params = new.params;
    r.path_params = new.path_params;
    r.headers = new.headers;
    r.docs = new.docs;
    let body_mode = merged["request"]["body"]["mode"].as_str().unwrap_or("none");
    let body_mode = if merged["request"].get("body").is_none_or(Value::is_null) {
        "none"
    } else {
        body_mode
    };
    r.switch_body_mode(
        match body_mode {
            "json" | "text" | "xml" | "sparql" | "formUrlEncoded" | "multipartForm" | "graphql"
            | "file" | "none" => body_mode,
            _ => r.body_type.as_str(),
        }
        .to_owned()
        .as_str(),
    );
    match body_mode {
        "json" | "text" | "xml" | "sparql" => r.body = new.body,
        "formUrlEncoded" => r.form = new.form,
        "multipartForm" => r.multipart = new.multipart,
        "graphql" => r.graphql = new.graphql,
        _ => {}
    }
    r.auth = if r.auth_type == new.auth_type {
        keep_auth_values(std::mem::take(&mut r.auth), new.auth)
    } else {
        new.auth
    };
    r.auth_type = new.auth_type;
    if doc.is_dirty() {
        doc.save()?;
    }
    Ok(issues)
}

/// The auth fields a sync writes over a file whose auth is of the same
/// mode: a value the merge left empty keeps the file's own (a literal
/// secret is never blanked), and fields the merge does not know stay.
fn keep_auth_values(
    old: Vec<bruno_files::Field>,
    new: Vec<bruno_files::Field>,
) -> Vec<bruno_files::Field> {
    let mut out: Vec<bruno_files::Field> = new
        .into_iter()
        .map(|mut f| {
            if f.value.is_empty() {
                if let Some(o) = old.iter().find(|o| o.name == f.name && !o.value.is_empty()) {
                    f.value = o.value.clone();
                }
            }
            f
        })
        .collect();
    for o in old {
        if !out.iter().any(|f| f.name == o.name) {
            out.push(o);
        }
    }
    out
}

/// `ensureTagFolder`: the tag's folder, made with its folder file when
/// missing; a reserved or unsafe name places requests in the root.
pub(crate) fn ensure_tag_folder(root: &Path, name: &str, yml: bool) -> Result<PathBuf> {
    let safe = crate::fsops::sanitize_name(name);
    if safe.is_empty()
        || RESERVED_FOLDER_NAMES
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&safe))
        || safe == "."
        || safe == ".."
        || safe.contains(['/', '\\'])
    {
        return Ok(root.to_owned());
    }
    let safe = truncate_bytes(&safe, MAX_NAME_BYTES)
        .trim_end_matches(['.', ' '])
        .to_owned();
    if safe.is_empty() {
        return Ok(root.to_owned());
    }
    let target = root.join(&safe);
    // A tag folder that is a link (or not a folder) is never written into:
    // it could lead out of the collection.
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() => {
            bail!("The folder {safe} is a link; requests are not written through it")
        }
        Ok(meta) if !meta.is_dir() => bail!("{safe} is not a folder"),
        _ => {}
    }
    let existed = target.exists();
    if !existed {
        fs::create_dir_all(&target)?;
    }
    let real_root = bruno_files::paths::canonical(root)?;
    let real = bruno_files::paths::canonical(&target)?;
    if !bruno_files::paths::within(&real, &real_root) || bruno_files::paths::same(&real, &real_root)
    {
        bail!("The folder {safe} is outside the collection");
    }
    if !existed {
        let (file, text) = if yml {
            let mut info = serde_yaml_ng::Mapping::new();
            info.insert("name".into(), safe.clone().into());
            info.insert("type".into(), "folder".into());
            let mut doc = serde_yaml_ng::Mapping::new();
            doc.insert("info".into(), info.into());
            (
                "folder.yml",
                format!(
                    "{}\nrequest:\n  auth: inherit\n",
                    serde_yaml_ng::to_string(&doc)?
                ),
            )
        } else {
            (
                "folder.bru",
                bruno_files::set_meta(
                    Path::new("folder.bru"),
                    "meta {\n  name: x\n}\n\nauth {\n  mode: inherit\n}\n",
                    Some(&safe),
                    None,
                )?,
            )
        };
        let path = target.join(file);
        // Never through a link, never over a file that is there.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(text.as_bytes())?;
                f.sync_all()?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(target)
}

/// The longest file or folder name most filesystems take, in bytes (255
/// UTF-8 bytes on Linux and macOS; Windows counts 255 UTF-16 units, which
/// this never passes).
pub const MAX_NAME_BYTES: usize = 255;

/// `text` cut to at most `max` bytes, at a character boundary.
pub fn truncate_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `writeFileUnique` of a spec item: `name.bru`, then `name 1.bru`...
pub(crate) fn create_request(dir: &Path, item: &Value, yml: bool) -> Result<PathBuf> {
    let format = if yml {
        crate::transfer::write::FileFormat::Yml
    } else {
        crate::transfer::write::FileFormat::Bru
    };
    let ext = if yml { "yml" } else { "bru" };
    let base = match item
        .get("filename")
        .and_then(Value::as_str)
        .filter(|f| !f.is_empty())
    {
        Some(f) => f
            .strip_suffix(".bru")
            .or_else(|| f.strip_suffix(".yml"))
            .unwrap_or(f)
            .to_owned(),
        None => string_of(at(item, "name")),
    };
    let name = crate::fsops::sanitize_name(&format!("{base}.{ext}"));
    let mut base = name
        .strip_suffix(&format!(".{ext}"))
        .unwrap_or(&name)
        .to_owned();
    if base.is_empty() || base.starts_with('.') {
        base = crate::transfer::write::safe_name(&base);
    }
    // Room for the extension and a " 199" counter, in bytes.
    let limit = MAX_NAME_BYTES - ext.len() - 1 - 4;
    if base.len() > limit {
        base = truncate_bytes(&base, limit)
            .trim_end_matches(['.', ' '])
            .to_owned();
    }
    let seq = at(item, "seq")
        .as_f64()
        .filter(|s| *s >= 1.0)
        .map_or(1, |s| s as usize);
    let (request, _) = crate::transfer::write::request_of(item, format);
    for n in 0..200 {
        let file = if n == 0 {
            format!("{base}.{ext}")
        } else {
            format!("{base} {n}.{ext}")
        };
        let path = dir.join(&file);
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        match Document::create_in_sequence(&path, request.clone(), seq) {
            Ok(_) => return Ok(path),
            Err(e) if fs::symlink_metadata(&path).is_ok() => {
                let _ = e;
                continue;
            }
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Too many items named \"{base}\" (limit 200). Please use a different name.")
}

fn add_item(
    root: &Path,
    item: &Value,
    folder: Option<&str>,
    group_by: &str,
    yml: bool,
) -> Result<PathBuf> {
    let dir = match folder {
        Some(f) if group_by == "tags" => ensure_tag_folder(root, f, yml)?,
        _ => root.to_owned(),
    };
    create_request(&dir, item, yml)
}

/// How Bruno's sync applies: save only the spec, reset every endpoint to
/// the spec, or sync the chosen changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    SpecOnly,
    Reset,
    Sync,
}

/// What the apply needs from the review (`renderer:apply-openapi-sync`).
#[derive(Clone, Debug)]
pub struct Apply {
    pub add_new: bool,
    pub added: Vec<Endpoint>,
    pub modified: Vec<Endpoint>,
    pub local_only_to_remove: Vec<Endpoint>,
    pub drifted_to_reset: Vec<Endpoint>,
    pub mode: Mode,
    /// Endpoint ids the user kept as they are.
    pub keep_mine: std::collections::HashSet<String>,
    pub preserve: bool,
    pub new_spec: Option<Value>,
    pub new_spec_content: Option<String>,
}

/// Problems that did not stop the rest (Bruno logs them).
pub type Warnings = Vec<String>;

fn save_spec_and_meta(
    specs: &Specs,
    config: &mut Config,
    a: &Apply,
    sync: &SyncConfig,
) -> Result<()> {
    if let Some(spec) = a.new_spec.as_ref().filter(|s| s.is_object()) {
        let content = a
            .new_spec_content
            .clone()
            .unwrap_or_else(|| js_json(spec, 2));
        specs.save(&config.root, &content, &sync.source_url)?;
    }
    let mut patch = vec![("lastSyncDate", Value::from(store::now_iso()))];
    if let Some(spec) = &a.new_spec {
        patch.push(("specHash", store::spec_hash(spec).into()));
    }
    config.patch_first(&patch);
    config.save()
}

pub fn apply(specs: &Specs, root: &Path, a: &Apply) -> Result<Warnings> {
    let mut config = Config::load(root)?;
    let sync = config.sync().unwrap_or_default();
    let yml = config.yml;
    let mut warnings = Warnings::new();
    if a.mode == Mode::SpecOnly {
        save_spec_and_meta(specs, &mut config, a, &sync)?;
        return Ok(warnings);
    }
    if a.mode == Mode::Reset {
        if let Some(spec) = &a.new_spec {
            let collection = convert(spec, &sync, root)?;
            let mut items = SpecItems::of(&collection["items"]);
            for local in scan(root) {
                let id = endpoint_id(&local.item);
                if let Some((spec_item, _)) = items.items.get(&id).cloned() {
                    let merged = merge_spec_into_request(
                        &local.item,
                        &spec_item,
                        MergeOptions {
                            full_reset: true,
                            ..Default::default()
                        },
                    );
                    match write_merged(&local.full, &merged) {
                        Ok(notes) => warnings.extend(
                            notes
                                .into_iter()
                                .map(|n| format!("{}: {n}", local.rel.display())),
                        ),
                        Err(e) => warnings.push(format!("{}: {e:#}", local.rel.display())),
                    }
                    items.items.remove(&id);
                }
            }
            for id in items.order.clone() {
                if let Some((item, folder)) = items.items.get(&id) {
                    if let Err(e) = add_item(root, item, folder.as_deref(), &sync.group_by, yml) {
                        warnings.push(format!("{id}: {e:#}"));
                    }
                }
            }
            save_spec_and_meta(specs, &mut config, a, &sync)?;
            return Ok(warnings);
        }
    }
    let new_collection = a
        .new_spec
        .as_ref()
        .and_then(|s| convert(s, &sync, root).ok());
    let previous = Previous::load(specs, root, &sync, a.new_spec.is_some());
    let sync_existing = |local: &Local, new_item: &Value, e: &Endpoint| -> Result<Warnings> {
        let prev = previous.item(&e.method, &e.path);
        let declared = a
            .new_spec
            .as_ref()
            .and_then(|s| declared_body(s, &e.method, &e.path));
        let merged = merge_spec_into_request(
            &local.item,
            new_item,
            MergeOptions {
                full_reset: false,
                preserve: a.preserve,
                previous: Some(&prev),
                declared: declared.as_ref(),
                restore: false,
            },
        );
        write_merged(&local.full, &merged)
    };
    for e in &a.local_only_to_remove {
        let Some(rel) = &e.file_path else { continue };
        let full = store::resolve(root, &rel.to_string_lossy());
        if !inside(&full, root) || !full.is_file() {
            continue;
        }
        if let Ok(doc) = Document::open(&full) {
            let item = item_of(&doc.request);
            if endpoint_id(&item) == format!("{}:{}", e.method, e.path) {
                if let Err(err) = fs::remove_file(&full) {
                    warnings.push(format!("{}: {err}", rel.display()));
                }
            }
        }
    }
    if let Some(collection) = &new_collection {
        if a.add_new {
            for e in &a.added {
                let Some((new_item, folder)) = find_item(&collection["items"], &e.method, &e.path)
                else {
                    continue;
                };
                let result = match find_on_disk(
                    root,
                    &e.method.to_uppercase(),
                    &normalize_url_path(&e.path),
                ) {
                    Some(local) => sync_existing(&local, new_item, e),
                    None => add_item(root, new_item, folder, &sync.group_by, yml).map(|_| vec![]),
                };
                match result {
                    Ok(notes) => {
                        warnings.extend(notes.into_iter().map(|n| format!("{}: {n}", e.id)))
                    }
                    Err(err) => warnings.push(format!("{}: {err:#}", e.id)),
                }
            }
        }
        for e in &a.modified {
            let id = if e.id.is_empty() {
                format!(
                    "{}:{}",
                    e.method.to_uppercase(),
                    normalize_url_path(&e.path)
                )
            } else {
                e.id.clone()
            };
            if a.keep_mine.contains(&id) {
                continue;
            }
            let found = find_item(&collection["items"], &e.method, &e.path);
            let local = find_on_disk(root, &e.method.to_uppercase(), &normalize_url_path(&e.path));
            if let (Some((new_item, _)), Some(local)) = (found, local) {
                match sync_existing(&local, new_item, e) {
                    Ok(notes) => {
                        warnings.extend(notes.into_iter().map(|n| format!("{}: {n}", e.id)))
                    }
                    Err(err) => warnings.push(format!("{}: {err:#}", e.id)),
                }
            }
        }
    }
    if !a.drifted_to_reset.is_empty() {
        let collection = new_collection
            .clone()
            .or_else(|| stored_spec(specs, root).and_then(|s| convert(&s, &sync, root).ok()));
        if let Some(collection) = collection {
            let items = SpecItems::of(&collection["items"]);
            for e in &a.drifted_to_reset {
                let Some(spec_item) = items.get(&e.id) else {
                    continue;
                };
                let Some(rel) = &e.file_path else { continue };
                let full = store::resolve(root, &rel.to_string_lossy());
                if !inside(&full, root) || !full.is_file() {
                    continue;
                }
                let result = Document::open(&full)
                    .map_err(anyhow::Error::from)
                    .and_then(|doc| {
                        let merged = merge_spec_into_request(
                            &item_of(&doc.request),
                            spec_item,
                            MergeOptions {
                                full_reset: true,
                                ..Default::default()
                            },
                        );
                        write_merged(&full, &merged)
                    });
                match result {
                    Ok(notes) => {
                        warnings.extend(notes.into_iter().map(|n| format!("{}: {n}", e.id)))
                    }
                    Err(err) => warnings.push(format!("{}: {err:#}", e.id)),
                }
            }
        }
    }
    save_spec_and_meta(specs, &mut config, a, &sync)?;
    Ok(warnings)
}

/// `renderer:save-openapi-spec` / `saveSpecAndUpdateMetadata`: store the
/// spec and record when and what was synced.
pub fn save_spec(specs: &Specs, root: &Path, content: &str) -> Result<(String, String)> {
    let mut config = Config::load(root)?;
    let source = config.sync().map(|s| s.source_url).unwrap_or_default();
    specs.save(root, content, &source)?;
    let parsed = store::parse_spec(content).unwrap_or(Value::Null);
    let hash = store::spec_hash(&parsed);
    let date = store::now_iso();
    config.patch_first(&[
        ("lastSyncDate", date.clone().into()),
        ("specHash", hash.clone().into()),
    ]);
    config.save()?;
    Ok((date, hash))
}

/// After an import with Check for Spec Updates: the collection stores a
/// local spec's path relative to itself, and the spec is saved with the
/// sync's date and hash (`saveSpecAndUpdateMetadata`).
pub fn after_import(specs: Option<&Specs>, root: &Path, content: &str) -> Result<()> {
    let mut config = Config::load(root)?;
    match specs {
        Some(specs) => {
            // Imported here with Check for Spec Updates: the user's choice.
            if let Some(sync) = config.sync() {
                specs.confirm(root, &sync.source_url, store::Consent::Chosen)?;
            }
            save_spec(specs, root, content)?;
        }
        None => config.save()?,
    }
    Ok(())
}

/// `renderer:remove-openapi-sync-config`.
pub fn disconnect(specs: &Specs, root: &Path, delete_file: bool) -> Result<()> {
    let mut config = Config::load(root)?;
    config.entries.clear();
    config.save()?;
    specs.remove(root, delete_file)
}

fn stored_collection(specs: &Specs, root: &Path, sync: &SyncConfig) -> Result<Value> {
    let spec = (!sync.source_url.is_empty())
        .then(|| stored_spec(specs, root))
        .flatten()
        .ok_or_else(|| anyhow!("No stored spec file found. Please sync with remote spec first."))?;
    convert(&spec, sync, root)
}

/// `renderer:add-missing-endpoints`: restore endpoints from the last
/// synced spec. The number added.
pub fn add_missing(specs: &Specs, root: &Path, endpoints: &[Endpoint]) -> Result<usize> {
    let config = Config::load(root)?;
    let sync = config.sync().unwrap_or_default();
    let collection = stored_collection(specs, root, &sync)?;
    let mut added = 0;
    for e in endpoints {
        if let Some((item, folder)) = find_item(&collection["items"], &e.method, &e.path) {
            add_item(root, item, folder, &sync.group_by, config.yml)?;
            added += 1;
        }
    }
    Ok(added)
}

/// `renderer:reset-endpoints-to-spec`: Reset (restore the spec's types,
/// keep values) or, with `full_reset`, Revert All (the spec's values too).
pub fn reset_endpoints(
    specs: &Specs,
    root: &Path,
    endpoints: &[Endpoint],
    full_reset: bool,
) -> Result<(usize, Warnings)> {
    let config = Config::load(root)?;
    let sync = config.sync().unwrap_or_default();
    let collection = stored_collection(specs, root, &sync)?;
    let stored = stored_spec(specs, root);
    let previous = Previous::load(specs, root, &sync, true);
    let mut count = 0;
    let mut warnings = Warnings::new();
    for e in endpoints {
        let Some((spec_item, _)) = find_item(&collection["items"], &e.method, &e.path) else {
            continue;
        };
        let Some(pathname) = &e.pathname else {
            continue;
        };
        if !inside(pathname, root) {
            warnings.push(format!("{}: outside the collection", pathname.display()));
            continue;
        }
        let result = Document::open(pathname)
            .map_err(anyhow::Error::from)
            .and_then(|doc| {
                let item = item_of(&doc.request);
                let merged = if full_reset {
                    merge_spec_into_request(
                        &item,
                        spec_item,
                        MergeOptions {
                            full_reset: true,
                            ..Default::default()
                        },
                    )
                } else {
                    let prev = previous.item(&e.method, &e.path);
                    let declared = stored
                        .as_ref()
                        .and_then(|s| declared_body(s, &e.method, &e.path));
                    merge_spec_into_request(
                        &item,
                        spec_item,
                        MergeOptions {
                            full_reset: false,
                            preserve: true,
                            previous: Some(&prev),
                            declared: declared.as_ref(),
                            restore: true,
                        },
                    )
                };
                write_merged(pathname, &merged)
            });
        match result {
            Ok(notes) => {
                count += 1;
                warnings.extend(
                    notes
                        .into_iter()
                        .map(|n| format!("{}: {n}", pathname.display())),
                );
            }
            Err(err) => warnings.push(format!("{}: {err:#}", pathname.display())),
        }
    }
    Ok((count, warnings))
}

/// `renderer:delete-endpoints`. The number deleted.
pub fn delete_endpoints(root: &Path, endpoints: &[Endpoint]) -> Result<usize> {
    let mut count = 0;
    for e in endpoints {
        let Some(pathname) = &e.pathname else {
            continue;
        };
        if pathname.exists() {
            if !inside(pathname, root) {
                continue;
            }
            fs::remove_file(pathname)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Count the HTTP operations of a spec (`countEndpoints`).
pub fn count_endpoints(spec: &Value) -> Option<usize> {
    const METHODS: [&str; 8] = [
        "get", "post", "put", "patch", "delete", "options", "head", "trace",
    ];
    let paths = spec
        .get("paths")
        .filter(|p| crate::transfer::js::truthy(p))?;
    Some(
        crate::transfer::js::items(paths)
            .into_iter()
            .map(|p| {
                p.as_object().map_or(0, |m| {
                    m.keys()
                        .filter(|k| METHODS.contains(&k.to_lowercase().as_str()))
                        .count()
                })
            })
            .sum(),
    )
}

/// The endpoints of Spec Updates, by who changed them
/// (`categorizeEndpoints`).
#[derive(Clone, Debug, Default)]
pub struct Categories {
    pub added: Vec<Endpoint>,
    pub updated: Vec<Endpoint>,
    pub local_updated: Vec<Endpoint>,
    pub removed: Vec<Endpoint>,
}

pub fn categorize(
    remote: &Drift,
    spec: Option<&SpecDrift>,
    collection: Option<&Drift>,
) -> Categories {
    let ids = |l: Option<&Vec<Endpoint>>| -> std::collections::HashSet<String> {
        l.map(|l| l.iter().map(|e| e.id.clone()).collect())
            .unwrap_or_default()
    };
    let added_ids = ids(spec.map(|s| &s.added));
    let removed_ids = ids(spec.map(|s| &s.removed));
    let modified_ids = ids(spec.map(|s| &s.modified));
    let local_ids = ids(collection.map(|c| &c.edited));
    let no_base = collection.is_some_and(|c| c.no_stored_spec);
    let mut c = Categories {
        added: remote
            .missing
            .iter()
            .filter(|e| added_ids.contains(&e.id))
            .cloned()
            .collect(),
        removed: remote
            .local_only
            .iter()
            .filter(|e| removed_ids.contains(&e.id))
            .cloned()
            .collect(),
        ..Default::default()
    };
    for e in &remote.modified {
        let spec_changed = !no_base && modified_ids.contains(&e.id);
        let local_changed =
            !no_base && (local_ids.contains(&e.id) || !e.conflicting_fields.is_empty());
        if !spec_changed && local_changed {
            c.local_updated.push(e.clone());
        } else {
            let mut e = e.clone();
            e.conflict = spec_changed && local_changed;
            c.updated.push(e);
        }
    }
    c
}
