//! B15c: Bruno's Create Collection (`renderer:create-collection`), its
//! form checks, the inline creator's default name, and the sample
//! collection a new user gets on the first start (`onboardUser`).
use crate::fsops::{js_len, name_error, sanitize_name};
use crate::transfer::write::FileFormat;
use anyhow::{anyhow, bail, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Bruno's DEFAULT_GITIGNORE, written into every new collection.
pub const DEFAULT_GITIGNORE: &str = crate::workspaces::DEFAULT_GITIGNORE;

/// The inline creator's starting name.
pub const UNTITLED: &str = "Untitled Collection";

/// The sample collection Bruno imports for a new user
/// (`resources/data/sample-collection.json`, copied unchanged).
pub const SAMPLE_JSON: &str = include_str!("../assets/sample-collection.json");
pub const SAMPLE_NAME: &str = "Sample API Collection";

/// The Create Collection form's errors by field (`name`, `folder`,
/// `location`, as Bruno's Yup schema words them), first error per field.
pub fn create_errors(name: &str, folder: &str, location: &str) -> Vec<(&'static str, String)> {
    let mut errors = Vec::new();
    let trimmed = name.trim();
    if trimmed.is_empty() {
        errors.push(("name", "Collection name is required".into()));
    } else if js_len(trimmed) > 255 {
        errors.push(("name", "Must be 255 characters or less".into()));
    }
    if folder.is_empty() {
        errors.push(("folder", "Folder name is required".into()));
    } else if js_len(folder) > 255 {
        errors.push(("folder", "Must be 255 characters or less".into()));
    } else if let Some(error) = name_error(folder) {
        errors.push(("folder", error));
    }
    if location.is_empty() {
        errors.push(("location", "Location is required".into()));
    }
    errors
}

/// The `bruno.json` of a new BRU collection: `JSON.stringify(config, null, 2)`.
pub fn bruno_json(name: &str) -> String {
    let config = serde_json::json!({
        "version": "1",
        "name": name,
        "type": "collection",
        "ignore": ["node_modules", ".git"],
    });
    serde_json::to_string_pretty(&config).expect("a JSON value")
}

/// The `opencollection.yml` of a new YAML collection, as Bruno's
/// `stringifyCollection` writes it with the `yaml` package.
pub fn opencollection_yml(name: &str) -> String {
    format!(
        "opencollection: 1.0.0\n\ninfo:\n  name: {}\nbundled: false\nextensions:\n  bruno:\n    ignore:\n      - node_modules\n      - .git\n",
        yaml_string(name)
    )
}

/// A string scalar as the `yaml` package writes it with
/// `defaultStringType: 'PLAIN'`, on one line ([`bruno_files::yaml_text`]).
pub fn yaml_string(value: &str) -> String {
    bruno_files::yaml_text::inline(value, false)
}

/// Bruno's `renderer:create-collection`: the folder `folder` in
/// `location` (reused when it exists and is empty, numbered when it is
/// taken), its config file in `format` and its .gitignore. Returns the
/// collection's folder.
pub fn create(name: &str, folder: &str, location: &Path, format: FileFormat) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Collection name is required");
    }
    let folder = sanitize_name(folder);
    if let Some(error) = name_error(&folder) {
        bail!(error);
    }
    if location.as_os_str().is_empty() {
        bail!("Location is required");
    }
    let desired = location.join(&folder);
    let (dir, made) = match fs::symlink_metadata(&desired) {
        Err(_) => {
            fs::create_dir_all(&desired)
                .with_context(|| format!("Could not create {}", desired.display()))?;
            (desired, true)
        }
        Ok(meta)
            if meta.is_dir()
                && fs::read_dir(&desired)
                    .with_context(|| format!("Could not read {}", desired.display()))?
                    .next()
                    .is_none() =>
        {
            (desired, false)
        }
        Ok(_) => (mkdir_unique(location, &folder)?, true),
    };
    let config = match format {
        FileFormat::Yml => (dir.join("opencollection.yml"), opencollection_yml(name)),
        FileFormat::Bru => (dir.join("bruno.json"), bruno_json(name)),
    };
    write_new_files(
        &dir,
        made,
        &[
            config,
            (dir.join(".gitignore"), DEFAULT_GITIGNORE.to_owned()),
        ],
    )?;
    Ok(dir)
}

/// The Clone Collection form's errors by field (`name`, `folder`,
/// `location`), worded as Bruno's CloneCollection Yup schema.
pub fn clone_errors(name: &str, folder: &str, location: &str) -> Vec<(&'static str, String)> {
    let mut errors = Vec::new();
    if name.is_empty() {
        errors.push(("name", "collection name is required".into()));
    } else if js_len(name) > 255 {
        errors.push(("name", "must be 255 characters or less".into()));
    }
    if folder.is_empty() {
        errors.push(("folder", "folder name is required".into()));
    } else if js_len(folder) > 255 {
        errors.push(("folder", "must be 255 characters or less".into()));
    } else if let Some(error) = name_error(folder) {
        errors.push(("folder", error));
    }
    if location.is_empty() {
        errors.push(("location", "location is required".into()));
    }
    errors
}

/// Bruno's `renderer:clone-collection`: a new folder `folder` in
/// `location` (numbered when taken) holding the collection's config with
/// its name set to `name`, and a copy of every request-format file of the
/// collection at `source` (`.bru` or `.yml`, folder and environment files
/// included) in the same layout. Links are not followed. Returns the new
/// collection's folder; on a failure the new folder is removed again.
pub fn clone(name: &str, folder: &str, location: &Path, source: &Path) -> Result<PathBuf> {
    let folder = sanitize_name(folder);
    if let Some(error) = name_error(&folder) {
        bail!(error);
    }
    let yml = source.join("opencollection.yml");
    let json = source.join("bruno.json");
    let (config_name, extension) = if yml.is_file() {
        ("opencollection.yml", "yml")
    } else if json.is_file() {
        ("bruno.json", "bru")
    } else {
        bail!("Invalid collection format: {}", source.display());
    };
    let config_text = fs::read_to_string(source.join(config_name))
        .with_context(|| format!("Could not read {config_name}"))?;
    let config_text = if extension == "yml" {
        bruno_files::set_meta(&yml, &config_text, Some(name), None)?
    } else {
        let mut config: serde_json::Value =
            serde_json::from_str(config_text.trim_start_matches('\u{feff}'))
                .context("Invalid bruno.json")?;
        config
            .as_object_mut()
            .context("bruno.json is not a JSON object")?
            .insert("name".into(), name.into());
        serde_json::to_string_pretty(&config)?
    };
    let mut files = Vec::new();
    collect_files(source, source, extension, 0, &mut files)?;
    let dir = mkdir_unique(location, &folder)?;
    let copied = (|| -> Result<()> {
        crate::fsops::create_file(&dir.join(config_name), &config_text)
            .with_context(|| format!("Could not create {config_name}"))?;
        for relative in &files {
            let target = dir.join(relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let bytes = fs::read(source.join(relative))?;
            bruno_files::atomic::write_new(&target, &bytes, bruno_files::atomic::Access::Shared)
                .with_context(|| format!("Could not create {}", target.display()))?;
        }
        Ok(())
    })();
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(&dir);
        return Err(error);
    }
    Ok(dir)
}

/// The files under `dir` ending in `.{extension}`, relative to `root`,
/// except the root's own config file; links are skipped.
fn collect_files(
    root: &Path,
    dir: &Path,
    extension: &str,
    depth: usize,
    out: &mut Vec<PathBuf>,
) -> Result<()> {
    if depth > 64 {
        bail!("Collection exceeds 64 folder levels");
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .with_context(|| format!("Cannot read {}", dir.display()))?
        .collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_files(root, &path, extension, depth + 1, out)?;
        } else if kind.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some(extension)
            && !(depth == 0
                && matches!(
                    entry.file_name().to_str(),
                    Some("bruno.json" | "opencollection.yml")
                ))
        {
            out.push(path.strip_prefix(root)?.to_owned());
        }
    }
    Ok(())
}

/// Write `files` as new files in `dir`, or none of them: on a failure
/// only what this call made is taken back, its own files and then `dir`
/// when it `made` it and it is empty again (never anything else there).
pub(crate) fn write_new_files(dir: &Path, made: bool, files: &[(PathBuf, String)]) -> Result<()> {
    let mut created: Vec<PathBuf> = Vec::new();
    let written = files
        .iter()
        .try_for_each(|(path, text)| new_file(path, text, &mut created));
    if written.is_err() {
        for file in &created {
            let _ = fs::remove_file(file);
        }
        if made {
            let _ = fs::remove_dir(dir);
        }
    }
    written
}

/// Write a new file (never one that exists), noting it in `created` as
/// soon as it exists.
fn new_file(path: &Path, text: &str, created: &mut Vec<PathBuf>) -> Result<()> {
    crate::fsops::create_file(path, text)
        .with_context(|| format!("Could not create {}", path.display()))?;
    created.push(path.to_owned());
    Ok(())
}

fn mkdir_unique(location: &Path, folder: &str) -> Result<PathBuf> {
    for candidate in crate::fsops::candidates(folder, "") {
        let path = location.join(candidate);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e).with_context(|| format!("Could not create {}", path.display()))
            }
        }
    }
    Err(anyhow!(
        "Too many items named \"{folder}\" (limit 200). Please use a different name."
    ))
}

/// Bruno's `findUniqueFolderName`: `base`, then `base - 1`, `base - 2` …,
/// the first whose sanitized folder does not exist in `location`.
pub fn unique_name(base: &str, location: &Path) -> String {
    for counter in 0..10_000usize {
        let name = if counter == 0 {
            base.to_owned()
        } else {
            format!("{base} - {counter}")
        };
        if fs::symlink_metadata(location.join(sanitize_name(&name))).is_err() {
            return name;
        }
    }
    base.to_owned()
}

/// What the inline creator does with the name typed (Bruno's
/// InlineCollectionCreator `handleCreate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineOutcome {
    /// Create `name` in the folder `sanitizeName(name)`.
    Create(String),
    /// Show this error; `close` when the creator goes away too.
    Error { message: String, close: bool },
    /// Close without a word.
    Cancel,
}

/// The inline creator's decision for `typed`; `outside` when a click
/// elsewhere submitted it, `location` the default location.
pub fn inline_outcome(typed: &str, outside: bool, location: &str) -> InlineOutcome {
    let name = typed.trim();
    if name.is_empty() {
        return if outside {
            InlineOutcome::Cancel
        } else {
            InlineOutcome::Error {
                message: "Collection name is required".into(),
                close: false,
            }
        };
    }
    if let Some(message) = name_error(name) {
        return InlineOutcome::Error {
            message,
            close: outside,
        };
    }
    if location.is_empty() {
        return InlineOutcome::Error {
            message: "Please set a default location in Preferences > General".into(),
            close: true,
        };
    }
    InlineOutcome::Create(name.to_owned())
}

/// Bruno's `resolveDefaultLocation`: `~/Documents/bruno`, else the app's
/// data folder, made when missing.
pub fn resolve_default_location() -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dirs) = directories::UserDirs::new() {
        if let Some(documents) = dirs.document_dir() {
            candidates.push(documents.join("bruno"));
        }
    }
    if let Some(data) =
        crate::globalenv::default_root().and_then(|p| p.parent().map(Path::to_owned))
    {
        candidates.push(data);
    }
    for dir in candidates {
        if fs::create_dir_all(&dir).is_ok() {
            return Ok(dir);
        }
    }
    bail!("Failed to create default location")
}

/// Bruno's `importSampleCollection`: the sample collection, named
/// "Sample API Collection" (numbered when taken), written into
/// `location` in the default format. Returns its folder.
pub fn import_sample(location: &Path) -> Result<PathBuf> {
    let mut collection: serde_json::Value = serde_json::from_str(SAMPLE_JSON)?;
    let name = unique_name(SAMPLE_NAME, location);
    collection["name"] = name.into();
    let written = crate::transfer::write::write_collection(&collection, location, FileFormat::Yml)?;
    Ok(written.root)
}

/// Whether the sample import is switched off
/// (`DISABLE_SAMPLE_COLLECTION_IMPORT=true`).
pub fn sample_disabled(value: Option<&str>) -> bool {
    value == Some("true")
}
