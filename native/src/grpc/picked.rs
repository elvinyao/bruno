//! Proto files and import folders the user picked in this app, kept on this
//! machine (never in the collection): only these may lie outside the
//! collection. A path the collection or a request names must be inside it.
use anyhow::{bail, Result};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static TURN: Mutex<()> = Mutex::new(());

fn store_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(
            std::env::temp_dir()
                .join(format!("bruno-native-tests-{}", std::process::id()))
                .join("picked-proto-paths.json"),
        )
    }
    #[cfg(not(test))]
    {
        Some(
            directories::ProjectDirs::from("com", "Bruno", "Bruno Native")?
                .config_dir()
                .join("picked-proto-paths.json"),
        )
    }
}

fn load(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn text(path: &Path) -> String {
    bruno_files::paths::key(path).to_string_lossy().into_owned()
}

/// The absolute form of `path` against `base`, without touching the disk.
pub fn lexical(base: &Path, path: &str) -> PathBuf {
    crate::openapi_sync::store::resolve(base, path.trim())
}

/// Record that the user picked `path` (a proto file or a folder) for the
/// collection or folder at `base`.
pub fn remember(base: &Path, path: &Path) -> Result<()> {
    let Some(file) = store_path() else {
        return Ok(());
    };
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load(&file);
    let mut add = vec![text(&lexical(base, &path.to_string_lossy()))];
    if let Ok(real) = bruno_files::paths::canonical(path) {
        add.push(text(&real));
    }
    let list = all
        .entry(text(base))
        .or_insert_with(|| Value::Array(vec![]));
    if !list.is_array() {
        *list = Value::Array(vec![]);
    }
    let list = list.as_array_mut().expect("array");
    for a in add {
        if !list.iter().any(|v| v.as_str() == Some(a.as_str())) {
            list.push(a.into());
        }
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::fsops::replace(&file, &serde_json::to_string_pretty(&Value::Object(all))?)
}

/// Whether the user picked the path at `lexical` for `base` on this machine.
pub fn was_picked(base: &Path, lexical: &Path) -> bool {
    let Some(file) = store_path() else {
        return false;
    };
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let want = text(lexical);
    load(&file)
        .get(&text(base))
        .and_then(Value::as_array)
        .is_some_and(|l| l.iter().any(|v| v.as_str() == Some(want.as_str())))
}

/// A proto file or import folder named by the collection or a request, as
/// a path to read: inside `base` (after links are followed), or picked by
/// the user in this app. Absolute, UNC and device paths the collection
/// names are refused before the disk is touched.
pub fn allowed(base: &Path, path: &str) -> Result<PathBuf> {
    let full = lexical(base, path);
    if was_picked(base, &full) {
        return Ok(full);
    }
    let outside = || {
        anyhow::anyhow!(
            "{} is outside the collection; choose it again with Browse",
            path.trim()
        )
    };
    if crate::openapi_sync::store::looks_absolute(path.trim())
        || !bruno_files::paths::within(&full, base)
    {
        return Err(outside());
    }
    if let (Ok(real), Ok(real_base)) = (
        bruno_files::paths::canonical(&full),
        bruno_files::paths::canonical(base),
    ) {
        if !bruno_files::paths::within(&real, &real_base) {
            bail!(outside());
        }
    }
    Ok(full)
}
