//! Bruno's schema cache (`useGraphqlSchema`'s `bruno.graphqlSchema.<hash>`
//! local storage): the last schema loaded for an endpoint, kept on disk so
//! that reopening a request with the same URL has its schema again.
use std::path::{Path, PathBuf};

/// Files over this size are neither written nor read.
const MAX: u64 = 64 * 1024 * 1024;

/// What the folder keeps at most: the newest schemas first.
const LIMITS: crate::cachefs::Limits = crate::cachefs::Limits {
    files: 64,
    bytes: 256 * 1024 * 1024,
};

#[cfg(test)]
static DIR: crate::cachefs::TestDir = crate::cachefs::TestDir::new();

/// The cache folder: the app's cache folder unless one was set.
pub fn dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = DIR.get() {
        return Some(dir);
    }
    // Tests touch no real cache unless they set a folder.
    if cfg!(test) {
        return None;
    }
    Some(
        directories::ProjectDirs::from("com", "Bruno", "Bruno Native")?
            .cache_dir()
            .join("graphql-schemas"),
    )
}

/// Use `dir` for the cache (tests).
#[cfg(test)]
pub fn set_dir(dir: Option<PathBuf>) {
    DIR.set(dir);
}

/// The file of an endpoint: a hash of its URL as Bruno writes it.
pub fn file(dir: &Path, endpoint: &str) -> PathBuf {
    // FNV-1a: stable between runs, unlike the std hasher.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in endpoint.trim().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    dir.join(format!("{hash:016x}.schema"))
}

/// Keep `raw` as the schema of `endpoint`.
pub fn save(dir: &Path, endpoint: &str, raw: &str) -> std::io::Result<()> {
    if endpoint.trim().is_empty() || raw.len() as u64 > MAX {
        return Ok(());
    }
    crate::cachefs::save(&file(dir, endpoint), raw.as_bytes(), "schema", LIMITS)
}

/// The schema text kept for `endpoint`, if any. A file that is not text
/// is removed, as Bruno drops a schema that no longer reads.
pub fn load(dir: &Path, endpoint: &str) -> Option<String> {
    if endpoint.trim().is_empty() {
        return None;
    }
    let path = file(dir, endpoint);
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > MAX || !meta.is_file() {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(_) => {
            let _ = std::fs::remove_file(path);
            None
        }
    }
}

/// Drop a cached schema that no longer reads (Bruno removes it).
pub fn forget(dir: &Path, endpoint: &str) {
    let _ = std::fs::remove_file(file(dir, endpoint));
}
