//! B22: Bruno's API Specs: the sidebar section, its Create / Open /
//! Clone / Rename / Remove / Delete flows, and the API Spec page (the
//! spec's text on the left, an outline of its operations on the right).
//! Specs are listed in workspace.yml's `specs`; their files are read and
//! written off the UI thread.
use anyhow::{bail, Context as _, Result};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Bruno's INVALID_EXTENSION_MESSAGE.
pub const INVALID_EXTENSION: &str =
    "Invalid file format. Please select a valid OpenAPI spec in YAML or JSON format.";
pub const NAME_TAKEN: &str = "A spec with this name already exists in this location";
pub const INVALID_URL: &str = "Enter a valid http(s) URL";
const MIN_LEFT: f32 = 300.;
/// The largest spec file read (Bruno reads any size; a cap keeps a huge or
/// endless file from stalling the reader).
pub const MAX_SPEC_BYTES: u64 = 32 * 1024 * 1024;
/// The changed-on-disk refusal of a save.
pub const CHANGED_ON_DISK: &str = "The API spec changed on disk since it was opened; nothing was saved. Save again to replace it.";
const MIN_RIGHT: f32 = 450.;

/// The preview's messages (SPEC_PREVIEW_ERRORS).
pub const PREVIEW_EMPTY: &str = "Unable to render preview: No API definition provided.";
pub const PREVIEW_INVALID: &str = "Unable to render preview: content is not a valid YAML or JSON.";
pub const PREVIEW_NOT_OPENAPI: &str =
    "Unable to render preview: content is not a valid OpenAPI specification.";

/// Bruno's `validateApiSpec`: a .yaml, .yml or .json file.
pub fn validate(path: &Path) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("yaml" | "yml" | "json") => Ok(()),
        _ => bail!(INVALID_EXTENSION),
    }
}

/// The spec's text read as JSON, or else as YAML (`parseApiSpecContent`).
pub fn parse(text: &str) -> Option<serde_json::Value> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        return Some(v);
    }
    let yaml: serde_yaml_ng::Value = serde_yaml_ng::from_str(text).ok()?;
    serde_json::to_value(yaml).ok()
}

/// Bruno's `isOpenApiSpec`.
pub fn is_openapi(data: &serde_json::Value) -> bool {
    let text = |k: &str| data[k].as_str().is_some_and(|s| !s.trim().is_empty());
    data.is_object() && data["info"].is_object() && (text("openapi") || text("swagger"))
}

/// Bruno's `getApiSpecDisplayName`: `info.title`, else the file's stem.
pub fn display_name(data: Option<&serde_json::Value>, path: &Path) -> String {
    data.and_then(|d| d["info"]["title"].as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}

/// Bruno's `getApiSpecRejectionReason` for a spec read from a URL.
pub fn rejection(data: &serde_json::Value, is_openapi: bool) -> Option<String> {
    if !is_openapi {
        return Some("That URL does not return an OpenAPI specification.".into());
    }
    let version = |k: &str| {
        data[k]
            .as_str()
            .map(|s| s.trim().chars().take(20).collect::<String>())
            .unwrap_or_default()
    };
    let swagger = version("swagger");
    if !swagger.is_empty() {
        return Some(format!(
            "Swagger {swagger} is not supported. Provide an OpenAPI 3.x specification."
        ));
    }
    let openapi = version("openapi");
    if !openapi.starts_with("3.") {
        let shown = if openapi.is_empty() {
            "version"
        } else {
            &openapi
        };
        return Some(format!(
            "OpenAPI {shown} is not supported. Provide an OpenAPI 3.x specification."
        ));
    }
    None
}

/// Bruno's `detectApiSpecExtension`.
pub fn extension_of(raw: &str) -> &'static str {
    if serde_json::from_str::<serde_json::Value>(raw).is_ok() {
        ".json"
    } else {
        ".yaml"
    }
}

/// Bruno's `deriveApiSpecNameFromUrl`.
pub fn name_from_url(data: &serde_json::Value, url: &str) -> String {
    let title = crate::fsops::sanitize_name(data["info"]["title"].as_str().unwrap_or("").trim());
    if crate::fsops::name_error(&title).is_none() {
        return title;
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return String::new();
    };
    let file = parsed
        .path()
        .split('/')
        .rfind(|s| !s.is_empty())
        .unwrap_or("")
        .to_owned();
    let lower = file.to_ascii_lowercase();
    let stem = [".yaml", ".yml", ".json"]
        .iter()
        .find_map(|ext| {
            lower
                .ends_with(ext)
                .then(|| &file[..file.len() - ext.len()])
        })
        .unwrap_or(&file);
    let name = crate::fsops::sanitize_name(stem);
    if crate::fsops::name_error(&name).is_none() {
        name
    } else {
        String::new()
    }
}

/// One operation of the outline: method, path, summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub method: String,
    pub path: String,
    pub summary: String,
}

/// What the outline shows: the spec's title, version, servers (URL and
/// description) and operations in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    pub title: String,
    pub version: String,
    pub servers: Vec<(String, String)>,
    pub ops: Vec<Operation>,
}

/// The outline, or the preview message that stands in for it.
pub type OutlineResult = std::result::Result<Outline, &'static str>;

/// The outline that stands in for Bruno's Swagger UI preview.
pub fn outline(text: &str) -> OutlineResult {
    if text.trim().is_empty() {
        return Err(PREVIEW_EMPTY);
    }
    let Some(data) = parse(text) else {
        return Err(PREVIEW_INVALID);
    };
    if !is_openapi(&data) {
        return Err(PREVIEW_NOT_OPENAPI);
    }
    let title = data["info"]["title"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let version = data["info"]["version"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| data["info"]["version"].as_f64().map(|v| v.to_string()))
        .unwrap_or_default();
    let servers = data["servers"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|s| {
                    let url = s["url"].as_str()?.to_owned();
                    let about = s["description"].as_str().unwrap_or_default().to_owned();
                    Some((url, about))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut ops = Vec::new();
    if let Some(paths) = data["paths"].as_object() {
        for (path, item) in paths {
            let Some(item) = item.as_object() else {
                continue;
            };
            for (method, op) in item {
                if !matches!(
                    method.as_str(),
                    "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace"
                ) {
                    continue;
                }
                ops.push(Operation {
                    method: method.to_ascii_uppercase(),
                    path: path.clone(),
                    summary: op["summary"].as_str().unwrap_or_default().to_owned(),
                });
            }
        }
    }
    Ok(Outline {
        title,
        version,
        servers,
        ops,
    })
}

/// A spec of the workspace, as listed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    pub name: String,
    pub path: PathBuf,
}

/// A spec's file as read, and its unsaved text.
#[derive(Clone, Debug)]
pub struct Loaded {
    /// The saved text, or why it could not be read.
    pub raw: std::result::Result<String, String>,
    pub draft: Option<String>,
    /// The saved text the draft was started from, while it differs from
    /// `raw`: a save checks the file still holds it.
    pub base: Option<String>,
    /// Changes whenever `raw` does (the outline is cached by it).
    pub generation: u64,
}

impl Loaded {
    pub fn new(raw: std::result::Result<String, String>) -> Self {
        Self {
            raw,
            draft: None,
            base: None,
            generation: 0,
        }
    }

    /// The text a save expects the file to hold.
    pub fn expected(&self) -> Option<&str> {
        self.base.as_deref().or(self.raw.as_deref().ok())
    }

    pub fn text(&self) -> &str {
        self.draft
            .as_deref()
            .or(self.raw.as_deref().ok())
            .unwrap_or_default()
    }
    pub fn dirty(&self) -> bool {
        match (&self.draft, &self.raw) {
            (Some(d), Ok(r)) => d != r,
            (Some(_), Err(_)) => true,
            _ => false,
        }
    }
}

// ---- file and workspace.yml work, run off the UI thread ----

/// The workspace's specs and their files' text.
pub fn list(
    workspace: &Path,
) -> (
    Vec<Spec>,
    HashMap<PathBuf, std::result::Result<String, String>>,
) {
    let Ok(config) = crate::workspaces::read(workspace) else {
        return (vec![], HashMap::new());
    };
    let specs: Vec<Spec> = crate::workspaces::specs(workspace, &config)
        .into_iter()
        .map(|(name, path)| Spec { name, path })
        .collect();
    let files = specs
        .iter()
        .map(|s| {
            let text = read_spec(&s.path).map_err(|e| format!("{e:#}"));
            (s.path.clone(), text)
        })
        .collect();
    (specs, files)
}

/// A spec file's text: a regular file (links followed) of at most
/// [`MAX_SPEC_BYTES`], never a folder, device or pipe.
pub fn read_spec(path: &Path) -> Result<String> {
    use std::io::Read as _;
    let meta = std::fs::metadata(path)
        .with_context(|| format!("API spec file not found: {}", path.display()))?;
    if !meta.is_file() {
        bail!("API spec: {} is not a file", path.display());
    }
    if meta.len() > MAX_SPEC_BYTES {
        bail!(
            "API spec: {} is larger than {} MB",
            path.display(),
            MAX_SPEC_BYTES / 1024 / 1024
        );
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(path)?
        .take(MAX_SPEC_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SPEC_BYTES {
        bail!(
            "API spec: {} is larger than {} MB",
            path.display(),
            MAX_SPEC_BYTES / 1024 / 1024
        );
    }
    String::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("API spec: {} is not UTF-8 text", path.display()))
}

/// Bruno's `openApiSpec`: list a spec file in the workspace (by its
/// title) unless it is listed already.
pub fn open_file(workspace: &Path, path: &Path) -> Result<()> {
    validate(path)?;
    if crate::workspaces::has_spec(workspace, path) {
        return Ok(());
    }
    if std::fs::symlink_metadata(path).is_err() {
        bail!("API spec file not found: {}", path.display());
    }
    let text = read_spec(path)?;
    let name = display_name(parse(&text).as_ref(), path);
    crate::workspaces::add_spec(workspace, &name, path)
}

/// Bruno's `renderer:create-api-spec`: a new file (never replacing one),
/// listed in the workspace.
pub fn create(workspace: &Path, filename: &str, location: &Path, content: &str) -> Result<PathBuf> {
    if Path::new(filename).file_name().and_then(|f| f.to_str()) != Some(filename) {
        bail!("api spec: {filename} is not a valid filename");
    }
    validate(Path::new(filename))?;
    if !location.is_dir() {
        bail!("path: {} is not an existing directory", location.display());
    }
    let path = location.join(filename);
    if path.symlink_metadata().is_ok() {
        bail!("path: {} already exists", path.display());
    }
    bruno_files::atomic::write_new(&path, content.as_bytes(), Default::default())
        .with_context(|| format!("path: {} already exists", path.display()))?;
    open_file(workspace, &path)?;
    Ok(path)
}

/// Bruno's `renderer:save-api-spec`, only while the file still holds
/// `expected` (the text it was read as; `None` when it could not be read,
/// and then only where nothing is there). A link is written through to
/// its file, as Bruno's writeFile does, and stays a link.
/// [`bruno_files::Error::Stale`] when the file changed on disk.
pub fn save(path: &Path, expected: Option<&str>, content: &str) -> Result<()> {
    validate(path)?;
    let target = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => bruno_files::paths::canonical(path)
            .with_context(|| format!("API spec: {} links to nothing", path.display()))?,
        Ok(meta) if !meta.is_file() => bail!("API spec: {} is not a file", path.display()),
        Ok(_) => path.to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && expected.is_none() => {
            bruno_files::atomic::write_new(path, content.as_bytes(), Default::default())?;
            return Ok(());
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(bruno_files::Error::Stale.into())
        }
        Err(e) => return Err(e.into()),
    };
    let Some(expected) = expected else {
        bail!("API spec: {} could not be read", path.display());
    };
    bruno_files::atomic::replace_checked(&target, expected.as_bytes(), content.as_bytes())?;
    Ok(())
}

/// Whether a save failed because the file changed on disk.
pub fn is_stale(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<bruno_files::Error>(),
        Some(bruno_files::Error::Stale)
    )
}

/// Bruno's `assertKnownApiSpec`: a spec file listed in the workspace.
fn assert_known(workspace: &Path, path: &Path) -> Result<()> {
    validate(path)?;
    if !crate::workspaces::has_spec(workspace, path) {
        bail!(
            "api spec: {} is not listed in this workspace",
            path.display()
        );
    }
    Ok(())
}

/// Bruno's `cloneApiSpec`.
pub fn clone(workspace: &Path, source: &Path, name: &str, location: &Path) -> Result<PathBuf> {
    let trimmed = crate::workspaces::spec_name(name)?;
    let filename = crate::fsops::sanitize_name(&trimmed);
    if let Some(error) = crate::fsops::name_error(&filename) {
        bail!(error);
    }
    let ext = source
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    if filename.chars().count() + ext.chars().count() > 255 {
        bail!(
            "API spec name must be at most {} characters",
            255 - ext.chars().count()
        );
    }
    assert_known(workspace, source)?;
    if !std::fs::metadata(source).is_ok_and(|m| m.is_file()) {
        bail!("api spec: {} does not exist", source.display());
    }
    if !location.is_dir() {
        bail!("path: {} is not an existing directory", location.display());
    }
    let target = location.join(format!("{filename}{ext}"));
    if target.symlink_metadata().is_ok() {
        bail!("path: {} already exists", target.display());
    }
    let bytes = read_spec(source)?;
    bruno_files::atomic::write_new(&target, bytes.as_bytes(), Default::default())?;
    if let Err(e) = crate::workspaces::add_spec(workspace, &trimmed, &target) {
        let _ = std::fs::remove_file(&target);
        return Err(e);
    }
    Ok(target)
}

/// Bruno's `deleteApiSpec`, to the trash as Bruno Native deletes (D22).
/// Only a listed spec's regular file goes: an entry that leads to a
/// folder, a link or a device is refused, and one whose file is already
/// gone is only unlisted (Bruno's `rm({ force: true })`). Whether
/// workspace.yml was updated.
pub fn delete(workspace: &Path, path: &Path) -> Result<bool> {
    assert_known(workspace, path)?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            crate::wsops::move_to_trash(path)?;
        }
        Ok(_) => bail!("api spec: {} is not a file", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(crate::workspaces::remove_spec(workspace, path).is_ok())
}

/// The folder new specs go to (`useDefaultApiSpecLocation`): the default
/// location preference in the default workspace, else the workspace's
/// `apispec` folder, made when missing.
pub fn default_location(
    workspace: &Path,
    default_workspace: bool,
    preferred: &str,
) -> Result<PathBuf> {
    if default_workspace && !preferred.is_empty() {
        return Ok(PathBuf::from(preferred));
    }
    let dir = workspace.join("apispec");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(test)]
#[path = "apispec_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "apispec/b22_qa_tests.rs"]
mod b22_qa_tests;

#[cfg(test)]
#[path = "apispec/b22_rework_tests.rs"]
mod b22_rework_tests;

pub mod ui;
pub use ui::{ApiSpecs, Outbound};
