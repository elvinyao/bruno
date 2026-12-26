//! Bruno's gRPC method cache (`useReflectionManagement` /
//! `useProtoFileManagement` keep the methods in local storage): the
//! descriptors last loaded for a server URL or a proto file, kept on disk
//! so that reopening the request lists its methods without loading them
//! again.
use super::wire::Method;
use prost_reflect::DescriptorPool;
use std::path::{Path, PathBuf};

const MAX: u64 = 32 * 1024 * 1024;

/// What the folder keeps at most: the newest method lists first.
const LIMITS: crate::cachefs::Limits = crate::cachefs::Limits {
    files: 128,
    bytes: 128 * 1024 * 1024,
};

#[cfg(test)]
static DIR: crate::cachefs::TestDir = crate::cachefs::TestDir::new();

pub fn dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = DIR.get() {
        return Some(dir);
    }
    if cfg!(test) {
        return None;
    }
    Some(
        directories::ProjectDirs::from("com", "Bruno", "Bruno Native")?
            .cache_dir()
            .join("grpc-methods"),
    )
}

#[cfg(test)]
pub fn set_dir(dir: Option<PathBuf>) {
    DIR.set(dir);
}

/// The cache key of methods from reflection on `url`, or from `proto`
/// under the collection `root`.
pub fn key(reflection: bool, url: &str, proto: &str, root: Option<&Path>) -> Option<String> {
    if reflection {
        let url = url.trim();
        (!url.is_empty()).then(|| format!("reflection\n{url}"))
    } else {
        let proto = proto.trim();
        (!proto.is_empty()).then(|| {
            format!(
                "proto\n{}\n{proto}",
                root.map(|r| r.display().to_string()).unwrap_or_default()
            )
        })
    }
}

/// Where `key`'s methods are kept.
pub(super) fn file(dir: &Path, key: &str) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    dir.join(format!("{hash:016x}.pb"))
}

/// Keep the descriptors the methods come from.
pub fn save(dir: &Path, key: &str, methods: &[Method]) -> std::io::Result<()> {
    let Some(first) = methods.first() else {
        return Ok(());
    };
    let bytes = first.descriptor.parent_pool().encode_to_vec();
    if bytes.len() as u64 > MAX {
        return Ok(());
    }
    crate::cachefs::save(&file(dir, key), &bytes, "pb", LIMITS)
}

/// The methods kept for `key` when they still hold the request's saved
/// `method` (an empty one is always held); otherwise they load afresh.
pub fn restore(dir: &Path, key: &str, method: &str) -> Option<Vec<Method>> {
    let methods = load(dir, key)?;
    (method.is_empty() || methods.iter().any(|m| m.path == method)).then_some(methods)
}

/// The methods kept for `key`, sorted by path; `None` when there are none
/// or they no longer read.
pub fn load(dir: &Path, key: &str) -> Option<Vec<Method>> {
    let path = file(dir, key);
    if std::fs::metadata(&path).ok()?.len() > MAX {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let Ok(pool) = DescriptorPool::decode(bytes.as_slice()) else {
        let _ = std::fs::remove_file(path);
        return None;
    };
    let mut methods: Vec<Method> = pool
        .services()
        .flat_map(|s| s.methods().map(Method::new).collect::<Vec<_>>())
        .collect();
    methods.sort_by(|a, b| a.path.cmp(&b.path));
    (!methods.is_empty()).then_some(methods)
}
