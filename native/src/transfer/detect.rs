//! What an import source is (`import-sources.js`): text, a file or a URL
//! is parsed as JSON or YAML and recognized as one of Bruno's formats.
use super::js::at;
use super::{insomnia, openapi, postman, Issue};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const UNSUPPORTED: &str = "Unsupported collection format";
pub const WORKSPACE_FILE: &str =
    "This is a Bruno workspace file, not a collection. Choose its folder to open the workspace.";
pub const PARSE_FAILED: &str = "Failed to parse the file – ensure it is valid JSON or YAML";
pub const WSDL_UNSUPPORTED: &str = "WSDL import is not supported in Bruno Native yet";
/// Largest import file read into memory.
pub const MAX_FILE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    OpenApi,
    Wsdl,
    Postman,
    Insomnia,
    OpenCollection,
    Bruno,
    BrunoZip,
}

/// A recognized import source, ready for the Import Collection dialog.
#[derive(Clone, Debug)]
pub struct Source {
    pub kind: Kind,
    pub data: Value,
    /// The file an OpenAPI spec came from (Check for Spec Updates).
    pub file_path: Option<PathBuf>,
    pub source_url: Option<String>,
    /// A ZIP archive's bytes.
    pub zip: Option<std::sync::Arc<Vec<u8>>>,
    pub zip_name: String,
    /// The text the spec was read from, stored for OpenAPI sync (B18).
    pub raw: Option<std::sync::Arc<str>>,
}

fn is_open_collection(data: &Value) -> bool {
    at(data, "opencollection")
        .as_str()
        .is_some_and(|s| !s.trim().is_empty())
        && at(data, "info").is_object()
}

fn is_workspace(data: &Value) -> bool {
    at(at(data, "info"), "type").as_str() == Some("workspace")
}

fn is_bruno(data: &Value) -> bool {
    at(data, "version")
        .as_str()
        .is_some_and(|s| !s.trim().is_empty())
        && at(data, "name")
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        && at(data, "items").is_array()
}

/// `detectImportFormat`.
pub fn detect(data: &Value) -> Option<Kind> {
    if !data.is_object() {
        return None;
    }
    if openapi::is_openapi(data) {
        Some(Kind::OpenApi)
    } else if postman::is_postman(data) {
        Some(Kind::Postman)
    } else if insomnia::is_insomnia(data) {
        Some(Kind::Insomnia)
    } else if is_open_collection(data)
        && at(data, "bundled") != &Value::Bool(false)
        && !is_workspace(data)
    {
        Some(Kind::OpenCollection)
    } else if is_bruno(data) {
        Some(Kind::Bruno)
    } else {
        None
    }
}

fn unsupported(data: &Value) -> anyhow::Error {
    anyhow!(if is_workspace(data) {
        WORKSPACE_FILE
    } else {
        UNSUPPORTED
    })
}

/// JSON first, then YAML; the result must be an object (or array).
pub fn parse_text(text: &str) -> Result<Value> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Ok(v);
    }
    match serde_yaml_ng::from_str::<Value>(text) {
        Ok(v) if v.is_object() || v.is_array() => Ok(v),
        _ => bail!("Could not parse the text as JSON or YAML"),
    }
}

fn is_wsdl_text(text: &str) -> bool {
    let mut rest = text.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("<?") {
            rest = r.split_once("?>").map_or("", |(_, t)| t).trim_start();
        } else if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.split_once("-->").map_or("", |(_, t)| t).trim_start();
        } else if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case("<!DOCTYPE") {
            rest = rest.split_once('>').map_or("", |(_, t)| t).trim_start();
        } else {
            break;
        }
    }
    let tag = rest.strip_prefix('<').unwrap_or("");
    let tag = tag.strip_prefix("wsdl:").unwrap_or(tag);
    tag.strip_prefix("definitions")
        .is_some_and(|t| t.is_empty() || t.starts_with([' ', '\t', '\n', '\r', '/', '>']))
}

fn source(kind: Kind, data: Value) -> Source {
    Source {
        kind,
        data,
        file_path: None,
        source_url: None,
        zip: None,
        zip_name: String::new(),
        raw: None,
    }
}

/// `readRawText`: pasted JSON, YAML or WSDL.
pub fn read_text(text: &str) -> Result<Source> {
    if text.trim_start().starts_with('<') {
        if !is_wsdl_text(text) {
            bail!(UNSUPPORTED);
        }
        bail!(WSDL_UNSUPPORTED);
    }
    let data = parse_text(text)?;
    if !data.is_object() {
        bail!("Could not parse the text as JSON or YAML");
    }
    let kind = detect(&data).ok_or_else(|| unsupported(&data))?;
    let mut s = source(kind, data);
    s.raw = Some(text.into());
    Ok(s)
}

/// `tidyPastedText`.
pub fn tidy_pasted(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: &str = &unified;
    // Leading blank lines go, along with the whitespace on them.
    if let Some(pos) = lines.find(|c: char| !c.is_whitespace()) {
        if let Some(nl) = lines[..pos].rfind('\n') {
            lines = &lines[nl + 1..];
        }
    }
    let tidied = lines.trim_end();
    if tidied.contains('\n') {
        tidied.to_owned()
    } else {
        tidied.trim_start().to_owned()
    }
}

pub fn is_http_url(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// `isZipUrl`.
pub fn is_zip_url(text: &str) -> bool {
    if !is_http_url(text) {
        return false;
    }
    let lower = text.trim().to_ascii_lowercase();
    lower.split('?').next().unwrap_or("").ends_with(".zip")
}

pub fn is_zip_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

/// Whether ZIP files hold a Bruno collection (`bruno.json` or
/// `opencollection.yml` at the top or one folder down).
pub fn zip_has_collection(files: &[super::zip::File]) -> bool {
    files.iter().any(|f| {
        let parts: Vec<_> = f.path.components().collect();
        let last = f.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        parts.len() <= 2 && (last == "bruno.json" || last == "opencollection.yml")
    })
}

/// A picked or dropped ZIP is a workspace export: the import hands it to
/// Import Workspace (Bruno's `workspace-zip` import type).
#[derive(Debug)]
pub struct WorkspaceZip(pub PathBuf);

impl std::fmt::Display for WorkspaceZip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "This is a Bruno workspace export, not a collection")
    }
}

impl std::error::Error for WorkspaceZip {}

/// Read one picked or dropped file (`readImportableFile`).
pub fn read_file(path: &Path) -> Result<Source> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_FILE {
        bail!("The file is too large to import");
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = std::fs::read(path)?;
    if is_zip_name(&name) {
        let files = super::zip::read(&bytes)?;
        // Bruno's readZip asks whether it is a workspace export first.
        if bytes.len() <= 20 * 1024 * 1024 && crate::wsops::workspace_in(&files).is_some() {
            return Err(WorkspaceZip(path.to_owned()).into());
        }
        if !zip_has_collection(&files) {
            bail!("The ZIP file is not a valid Bruno collection");
        }
        let mut s = source(Kind::BrunoZip, Value::Null);
        s.zip = Some(std::sync::Arc::new(bytes));
        s.zip_name = name
            .strip_suffix(".zip")
            .or_else(|| name.strip_suffix(".ZIP"))
            .unwrap_or(&name)
            .to_owned();
        s.file_path = Some(path.to_owned());
        return Ok(s);
    }
    let text = String::from_utf8(bytes).map_err(|_| anyhow!(PARSE_FAILED))?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".wsdl") || (lower.ends_with(".xml") && text.trim_start().starts_with('<')) {
        bail!(WSDL_UNSUPPORTED);
    }
    let data = if lower.ends_with(".json") {
        serde_json::from_str::<Value>(text.strip_prefix('\u{feff}').unwrap_or(&text))
            .map_err(|_| anyhow!(PARSE_FAILED))?
    } else {
        parse_text(&text).map_err(|_| anyhow!(PARSE_FAILED))?
    };
    if !data.is_object() {
        bail!(PARSE_FAILED);
    }
    let kind = detect(&data).ok_or_else(|| unsupported(&data))?;
    let mut s = source(kind, data);
    s.file_path = Some(path.to_owned());
    s.raw = Some(text.as_str().into());
    Ok(s)
}

/// Read picked or dropped files for the single Import Collection dialog:
/// one file, or one ZIP. Several collection files go to Bulk Import
/// (`bulk::read_several`) instead; the checks on ZIPs are Bruno's.
pub fn read_files(paths: &[PathBuf]) -> Result<Source> {
    let zips = paths
        .iter()
        .filter(|p| is_zip_name(&p.to_string_lossy()))
        .count();
    if zips > 0 && zips < paths.len() {
        bail!("Cannot mix ZIP files with other file types. Please select either a single ZIP file OR collection files (JSON/YAML)");
    }
    if zips > 1 {
        bail!("Multiple ZIP files selected. Please select only one ZIP file at a time for import.");
    }
    match paths {
        [] => bail!("No files selected"),
        [one] => read_file(one),
        _ => bail!(
            "Select one file at a time: bulk import of several collections is not available yet"
        ),
    }
}

/// Fetch a spec or collection from an http(s) URL, as Bruno does on Enter
/// in the Import page.
pub async fn fetch_url(client: &reqwest::Client, url: &str) -> Result<Source> {
    let url = url.trim();
    if url.contains(['\r', '\n']) || url::Url::parse(url).is_err() {
        bail!("Please enter a valid URL");
    }
    let parsed = url::Url::parse(url)?;
    let host = parsed.host_str().unwrap_or("that URL").to_owned();
    let response = client.get(url).send().await.map_err(|e| {
        anyhow!(fetch_error(
            &e.to_string(),
            &host,
            e.is_timeout(),
            e.is_connect()
        ))
    })?;
    let status = response.status();
    if !status.is_success() {
        bail!("{host} responded with {}.", status.as_u16());
    }
    let bytes = read_capped(response, &host, MAX_FILE).await?;
    let text = String::from_utf8_lossy(&bytes);
    let data =
        serde_yaml_ng::from_str::<Value>(&text).or_else(|_| serde_json::from_str::<Value>(&text));
    let data = match data {
        Ok(d) if d.is_object() => d,
        _ => bail!(UNSUPPORTED),
    };
    let kind = detect(&data).ok_or_else(|| unsupported(&data))?;
    let mut s = source(kind, data);
    s.source_url = Some(url.to_owned());
    s.raw = Some(text.as_ref().into());
    Ok(s)
}

const TOO_LARGE: &str = "The file is too large to import";

/// The response body, refused as soon as its declared length or the bytes
/// read so far pass `limit`, so a huge or endless body is never held whole.
pub(crate) async fn read_capped(
    mut response: reqwest::Response,
    host: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > limit) {
        bail!(TOO_LARGE);
    }
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| anyhow!(fetch_error(&e.to_string(), host, e.is_timeout(), false)))?
    {
        if (out.len() + chunk.len()) as u64 > limit {
            bail!(TOO_LARGE);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// `getFetchErrorMessage`.
pub fn fetch_error(raw: &str, host: &str, timeout: bool, connect: bool) -> String {
    let lower = raw.to_lowercase();
    if timeout || lower.contains("timed out") || lower.contains("timeout") {
        format!("{host} took too long to respond.")
    } else if lower.contains("dns")
        || lower.contains("failed to lookup")
        || lower.contains("name or service")
    {
        format!("Could not find {host}. Check the address for a typo.")
    } else if lower.contains("certificate") || lower.contains("cert") {
        format!("The certificate for {host} could not be verified.")
    } else if connect || lower.contains("connection refused") {
        format!("Nothing is listening at {host}. Check the URL, or start the server.")
    } else {
        format!("Could not fetch a specification from {host}.")
    }
}

/// `getCollectionName` of the Import Collection dialog.
pub fn collection_name(source: &Source) -> String {
    let data = &source.data;
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    match source.kind {
        Kind::OpenApi => {
            text(super::js::path(data, "info.title")).unwrap_or_else(|| "OpenAPI Collection".into())
        }
        Kind::Postman => text(super::js::path(data, "info.name"))
            .or_else(|| text(super::js::path(data, "collection.info.name")))
            .or_else(|| text(at(data, "name")))
            .unwrap_or_else(|| "Postman Collection".into()),
        Kind::Insomnia => at(data, "resources")
            .as_array()
            .and_then(|r| {
                r.iter()
                    .find(|x| at(x, "_type").as_str() == Some("workspace"))
            })
            .and_then(|w| text(at(w, "name")))
            .or_else(|| text(at(data, "name")))
            .unwrap_or_else(|| "Insomnia Collection".into()),
        Kind::Bruno => text(at(data, "name")).unwrap_or_else(|| "Bruno Collection".into()),
        Kind::OpenCollection => {
            text(super::js::path(data, "info.name")).unwrap_or_else(|| "OpenCollection".into())
        }
        Kind::Wsdl => "WSDL Collection".into(),
        Kind::BrunoZip => {
            if source.zip_name.is_empty() {
                "Bruno Collection".into()
            } else {
                source.zip_name.clone()
            }
        }
    }
}

/// Options of the Import Collection dialog.
#[derive(Clone, Debug, Default)]
pub struct ImportOptions {
    pub format: super::write::FileFormat,
    pub openapi: openapi::Options,
    pub preserve_scripts: bool,
    /// Check for Spec Updates (OpenAPI from a file or URL, not Swagger 2).
    pub check_spec_updates: bool,
}

/// `processBrunoCollection` for a Bruno JSON export.
pub fn bruno_collection(data: &Value) -> Result<Value> {
    let mut c = data.clone();
    if let Some(m) = c.as_object_mut() {
        m.shift_remove("exportedAt");
        m.shift_remove("exportedUsing");
    }
    super::common::hydrate_seq(&mut c);
    super::common::transform_items(&mut c);
    super::common::example_status(&mut c);
    // Older exports listed bruno.json as an item.
    if let Some(items) = c.get_mut("items").and_then(Value::as_array_mut) {
        items.retain(|i| {
            !(at(i, "name").as_str() == Some("bruno") && at(i, "type").as_str() == Some("json"))
        });
    }
    Ok(c)
}

/// Convert a recognized source to a Bruno collection (`convertCollection`).
pub fn convert(source: &Source, options: &ImportOptions) -> Result<(Value, Vec<Issue>)> {
    match source.kind {
        Kind::Postman => {
            let r = postman::to_bruno(
                &source.data,
                postman::Options {
                    preserve_scripts: options.preserve_scripts,
                },
            )?;
            Ok((r.collection, r.issues))
        }
        Kind::Insomnia => Ok((insomnia::to_bruno(&source.data)?, vec![])),
        Kind::OpenApi => {
            let mut opts = options.openapi.clone();
            opts.yml = options.format == super::write::FileFormat::Yml;
            let (mut collection, issues) = openapi::to_bruno_with_issues(&source.data, &opts)?;
            let sync_source = source
                .source_url
                .clone()
                .or_else(|| source.file_path.as_ref().map(|p| p.display().to_string()));
            if options.check_spec_updates && !openapi::is_swagger2(&source.data) {
                if let Some(url) = sync_source {
                    collection["brunoConfig"] = serde_json::json!({
                        "version": "1",
                        "name": collection["name"],
                        "type": "collection",
                        "ignore": ["node_modules", ".git"],
                        "openapi": [{
                            "sourceUrl": url, "groupBy": opts.group_by,
                            "authPlacement": if opts.auth_placement.is_empty() { "request".to_owned() } else { opts.auth_placement.clone() },
                            "requestNameSource": if opts.request_name_source.is_empty() { "summary".to_owned() } else { opts.request_name_source.clone() },
                            "autoCheck": true, "autoCheckInterval": 5
                        }]
                    });
                }
            }
            Ok((collection, issues))
        }
        Kind::Bruno => Ok((bruno_collection(&source.data)?, vec![])),
        Kind::OpenCollection | Kind::BrunoZip => Ok((source.data.clone(), vec![])),
        Kind::Wsdl => bail!(WSDL_UNSUPPORTED),
    }
}

/// Whether the dialog shows "Check for Spec Updates" (OpenAPI from a file
/// or a URL) and whether it is disabled (Swagger 2.0).
pub fn spec_updates(source: &Source) -> (bool, bool) {
    let show =
        source.kind == Kind::OpenApi && (source.file_path.is_some() || source.source_url.is_some());
    (show, show && openapi::is_swagger2(&source.data))
}
