//! Small on-disk caches (GraphQL schemas, gRPC methods): atomic writes
//! under unique temporary names and a bound on how much a folder keeps.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// How many files and bytes one cache folder keeps.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub files: usize,
    pub bytes: u64,
}

/// Write `bytes` to `path` through a temporary file of its own, so two
/// writers of the same entry never share one, then trim the folder to
/// `limits` (oldest first; `extension` names the cache's files).
pub fn save(path: &Path, bytes: &[u8], extension: &str, limits: Limits) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!(
        "{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    evict(dir, extension, limits);
    Ok(())
}

/// Remove the oldest files with `extension` until the folder holds at
/// most `limits`, and temporary files left over for an hour.
pub fn evict(dir: &Path, extension: &str, limits: Limits) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut files: Vec<(SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        match path.extension().and_then(|e| e.to_str()) {
            Some(ext) if ext == extension => files.push((modified, meta.len(), path)),
            Some("tmp")
                if now
                    .duration_since(modified)
                    .is_ok_and(|age| age > Duration::from_secs(3600)) =>
            {
                let _ = std::fs::remove_file(&path);
            }
            _ => {}
        }
    }
    // Newest first.
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut total = 0u64;
    for (n, (_, len, path)) in files.into_iter().enumerate() {
        total = total.saturating_add(len);
        if n >= limits.files || total > limits.bytes {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A cache folder that tests set: one test holds it from setting a folder
/// until it clears it, so tests running at once never share or clear
/// each other's folder (a test that fails while holding it frees it after
/// a while).
#[cfg(test)]
pub struct TestDir {
    dir: std::sync::Mutex<(Option<std::path::PathBuf>, Option<std::time::Instant>)>,
    freed: std::sync::Condvar,
}

#[cfg(test)]
impl TestDir {
    pub const fn new() -> Self {
        Self {
            dir: std::sync::Mutex::new((None, None)),
            freed: std::sync::Condvar::new(),
        }
    }

    pub fn get(&self) -> Option<std::path::PathBuf> {
        self.dir.lock().ok().and_then(|d| d.0.clone())
    }

    pub fn set(&self, dir: Option<std::path::PathBuf>) {
        let Ok(mut slot) = self.dir.lock() else {
            return;
        };
        if dir.is_some() {
            while slot
                .1
                .is_some_and(|at| at.elapsed() < Duration::from_secs(20))
            {
                slot = match self.freed.wait_timeout(slot, Duration::from_millis(50)) {
                    Ok((slot, _)) => slot,
                    Err(_) => return,
                };
            }
            *slot = (dir, Some(std::time::Instant::now()));
        } else {
            *slot = (None, None);
            self.freed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_atomically_and_keeps_the_newest_within_limits() {
        let dir = tempfile::tempdir().unwrap();
        let limits = Limits {
            files: 3,
            bytes: 25,
        };
        for n in 0..5 {
            let path = dir.path().join(format!("{n}.c"));
            save(&path, &[b'x'; 10], "c", limits).unwrap();
            // Distinct modification times.
            let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + n);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        evict(dir.path(), "c", limits);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        // 25 bytes: the two newest of 10 bytes each.
        assert_eq!(left, ["3.c", "4.c"]);
        // Other files are left alone, old temporary files go.
        std::fs::write(dir.path().join("keep.txt"), "x").unwrap();
        let old = dir.path().join("a.1-2.tmp");
        std::fs::write(&old, "x").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH)
            .unwrap();
        evict(dir.path(), "c", limits);
        assert!(dir.path().join("keep.txt").exists());
        assert!(!old.exists());
        // Concurrent writers of one entry each use their own temporary file.
        let path = dir.path().join("same.c");
        std::thread::scope(|s| {
            for n in 0..8u8 {
                let path = &path;
                s.spawn(move || save(path, &[n; 4], "c", limits).unwrap());
            }
        });
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.iter().all(|b| *b == bytes[0]));
        assert!(std::fs::read_dir(dir.path()).unwrap().all(|e| e
            .unwrap()
            .path()
            .extension()
            .is_none_or(|x| x != "tmp")));
    }
}
