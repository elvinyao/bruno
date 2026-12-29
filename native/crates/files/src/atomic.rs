//! The one way the app writes a whole file: the new bytes are staged next
//! to the file under a unique temporary name, synced to disk and renamed
//! into place, so a crash leaves the old file or the new one, never half
//! of either.
//!
//! - [`write_new`] creates a file and never replaces anything there.
//! - [`replace_checked`] replaces a file only while it still holds the
//!   bytes the caller read ([`Error::Stale`] otherwise).
//! - [`replace`] creates or replaces a file the app owns (its settings).
//!
//! Every replace keeps the old file's permissions, refuses a read-only
//! file, never writes through a link (a checked replace refuses one; an
//! app-owned file's link is replaced in place, its target left alone), and
//! takes this process's save turn: a lock on the folder
//! on Unix, a process-wide lock on Windows, where the file's own handle
//! has to be closed before the rename. On Windows a rename over a file
//! that another reader holds open is tried again for a moment. Paths go
//! through [`paths::long`], so files past MAX_PATH work on Windows.
use crate::{paths, Error, Result};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;

/// Who may read a file this module creates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// As `fs::write` creates a file: read and write for everyone, less
    /// the user's umask.
    #[default]
    Shared,
    /// Only the owner (0600 on Unix), for files that may hold secrets.
    Private,
}

fn folder(path: &Path) -> Result<&Path> {
    match path.parent() {
        Some(dir) if dir.as_os_str().is_empty() => Ok(Path::new(".")),
        Some(dir) => Ok(dir),
        None => Err(Error::Invalid("missing directory")),
    }
}

/// The bytes in a synced temporary file in `path`'s folder, ready to be
/// renamed over `path`.
pub(crate) fn stage(path: &Path, bytes: &[u8], access: Access) -> Result<NamedTempFile> {
    // In long form, as the rename that persists it needs past MAX_PATH.
    let dir = paths::long(folder(path)?);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    if access == Access::Shared {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    #[cfg(not(unix))]
    let _ = access;
    let mut tmp = builder.tempfile_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

/// This process's turn to replace a file in `dir`, held until the rename.
struct Turn {
    #[cfg(unix)]
    _dir: File,
    #[cfg(not(unix))]
    _turn: std::sync::MutexGuard<'static, ()>,
}

fn turn(dir: &Path) -> Result<Turn> {
    #[cfg(unix)]
    {
        let dir = File::open(dir)?;
        dir.lock()?;
        Ok(Turn { _dir: dir })
    }
    // A directory cannot be opened as a file on Windows, and the file's own
    // lock has to go before the rename, so saves in this process take turns
    // here: a second handle waiting on the file would make the rename fail.
    #[cfg(not(unix))]
    {
        let _ = dir;
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        Ok(Turn {
            _turn: TURN.lock().unwrap_or_else(|err| err.into_inner()),
        })
    }
}

fn regular(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(Error::Unsupported("expected a regular file, not a symlink"));
    }
    Ok(meta)
}

fn stale_if_gone(e: Error) -> Error {
    match e {
        Error::Io(ref err) if err.kind() == io::ErrorKind::NotFound => Error::Stale,
        other => other,
    }
}

/// Rename the staged file over `path`, which has `meta`: with its
/// permissions, never over a read-only file.
fn swap(staged: NamedTempFile, path: &Path, meta: Option<&fs::Metadata>) -> Result<()> {
    if let Some(meta) = meta {
        if meta.permissions().readonly() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
        }
        staged.as_file().set_permissions(meta.permissions())?;
    }
    let target = paths::long(path);
    while_in_use(
        staged,
        |staged| {
            staged
                .persist(&target)
                .map(drop)
                .map_err(|e| (e.error, e.file))
        },
        in_use,
        IN_USE_WAIT,
    )
}

/// How long a replace waits for a file another reader holds open.
const IN_USE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether a rename failed only because another handle has the target
/// open. Windows refuses to rename over an open file (access denied,
/// os error 5, also when the reader shares delete; a sharing or lock
/// violation otherwise), and the app's own readers (a rescan, the
/// sensitive-field scan, the variable panel) or another program (an
/// editor, a virus scanner, the indexer) may hold it for a moment.
fn in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// Run `rename` with `staged` until it works, fails for another reason
/// than [`in_use`], or `wait` has passed; each failure hands `staged`
/// back for the next try.
fn while_in_use<S>(
    mut staged: S,
    mut rename: impl FnMut(S) -> std::result::Result<(), (io::Error, S)>,
    in_use: impl Fn(&io::Error) -> bool,
    wait: std::time::Duration,
) -> Result<()> {
    let deadline = std::time::Instant::now() + wait;
    let mut pause = std::time::Duration::from_millis(1);
    loop {
        match rename(staged) {
            Ok(()) => return Ok(()),
            Err((error, back)) if in_use(&error) && std::time::Instant::now() < deadline => {
                staged = back;
                std::thread::sleep(pause);
                pause = (pause * 2).min(std::time::Duration::from_millis(50));
            }
            Err((error, _)) => return Err(error.into()),
        }
    }
}

/// Create `path` holding `bytes`. Nothing there is ever replaced: a
/// taken path is an [`io::ErrorKind::AlreadyExists`] error.
pub fn write_new(path: &Path, bytes: &[u8], access: Access) -> Result<()> {
    stage(path, bytes, access)?
        .persist_noclobber(paths::long(path))
        .map_err(|e| Error::Io(e.error))?;
    Ok(())
}

/// Replace the regular file at `path` with `bytes` only while it still
/// holds `expected`, compared under the save turn just before the rename.
/// [`Error::Stale`] when it changed or is gone. A non-cooperating writer
/// can still race the check and the rename.
pub fn replace_checked(path: &Path, expected: &[u8], bytes: &[u8]) -> Result<()> {
    let staged = if expected != bytes {
        Some(stage(path, bytes, Access::Private)?)
    } else {
        None
    };
    let _turn = turn(folder(path)?)?;
    let meta = regular(path).map_err(stale_if_gone)?;
    #[cfg(windows)]
    let disk = {
        use std::io::Read;
        let mut file = File::open(path)?;
        file.lock()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let handle = same_file::Handle::from_file(file)?;
        if handle != same_file::Handle::from_path(path)? {
            return Err(Error::Stale);
        }
        (bytes, handle)
    };
    #[cfg(not(windows))]
    let disk = (fs::read(path).map_err(|e| stale_if_gone(e.into()))?, ());
    if disk.0 != expected {
        return Err(Error::Stale);
    }
    // Windows refuses to replace a file that is still open, so close the
    // handle (and its lock) that checked the bytes before the rename.
    drop(disk);
    match staged {
        Some(staged) => swap(staged, path, Some(&meta)),
        None => Ok(()),
    }
}

/// Create or replace the file at `path` with `bytes`, whatever it holds:
/// for files the app owns, such as its settings. A new file gets
/// `access`; an existing one keeps its permissions. A link at `path` is
/// replaced by the file itself (never written through, so its target is
/// left alone); a folder or a read-only file is refused.
pub fn replace(path: &Path, bytes: &[u8], access: Access) -> Result<()> {
    let staged = stage(path, bytes, access)?;
    let _turn = turn(folder(path)?)?;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            return Err(Error::Unsupported("expected a file, not a folder"))
        }
        Ok(meta) if meta.file_type().is_symlink() => None,
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    swap(staged, path, meta.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_new_never_replaces() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        write_new(&path, b"one", Access::Shared)?;
        let again = write_new(&path, b"two", Access::Shared);
        assert!(matches!(again, Err(Error::Io(ref e)) if e.kind() == io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read(&path)?, b"one");
        // No staged file is left behind.
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn access_sets_new_file_permissions() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let private = dir.path().join("p");
        let shared = dir.path().join("s");
        write_new(&private, b"x", Access::Private)?;
        replace(&shared, b"x", Access::Shared)?;
        assert_eq!(fs::metadata(&private)?.permissions().mode() & 0o777, 0o600);
        // The umask decides the rest, but the owner can always read.
        assert_ne!(fs::metadata(&shared)?.permissions().mode() & 0o600, 0);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn replace_keeps_permissions() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a");
        fs::write(&path, "old")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
        replace(&path, b"new", Access::Private)?;
        replace_checked(&path, b"new", b"newer")?;
        assert_eq!(fs::read(&path)?, b"newer");
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o640);
        Ok(())
    }

    #[test]
    fn replace_checked_is_stale_when_changed_or_gone() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a");
        fs::write(&path, "disk")?;
        assert!(matches!(
            replace_checked(&path, b"seen", b"new"),
            Err(Error::Stale)
        ));
        assert_eq!(fs::read(&path)?, b"disk");
        fs::remove_file(&path)?;
        assert!(matches!(
            replace_checked(&path, b"disk", b"new"),
            Err(Error::Stale)
        ));
        assert!(!path.exists());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn replace_refuses_read_only_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a");
        fs::write(&path, "old")?;
        let mut perms = fs::metadata(&path)?.permissions();
        perms.set_readonly(true);
        fs::set_permissions(&path, perms.clone())?;
        assert!(replace(&path, b"new", Access::Shared).is_err());
        assert!(replace_checked(&path, b"old", b"new").is_err());
        assert_eq!(fs::read(&path)?, b"old");
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&path, perms)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_written_through() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        fs::write(&target, "keep")?;
        std::os::unix::fs::symlink(&target, &link)?;
        // A checked replace of a user's file refuses the link.
        assert!(matches!(
            replace_checked(&link, b"keep", b"new"),
            Err(Error::Unsupported(_))
        ));
        assert!(fs::symlink_metadata(&link)?.file_type().is_symlink());
        // An app-owned file's link is replaced in place.
        replace(&link, b"new", Access::Shared)?;
        assert!(fs::symlink_metadata(&link)?.is_file());
        assert_eq!(fs::read(&link)?, b"new");
        assert_eq!(fs::read(&target)?, b"keep");
        Ok(())
    }

    #[test]
    fn a_folder_is_never_replaced() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let sub = dir.path().join("sub");
        fs::create_dir(&sub)?;
        assert!(replace(&sub, b"x", Access::Shared).is_err());
        assert!(sub.is_dir());
        Ok(())
    }

    /// A rename refused while a reader holds the file is tried again
    /// with the same staged file; any other error ends it at once.
    #[test]
    fn a_held_file_is_renamed_once_it_is_free() {
        let busy = || io::Error::from_raw_os_error(5);
        let held = |e: &io::Error| e.raw_os_error() == Some(5);
        let mut tries = 0;
        let done = while_in_use(
            "staged",
            |s| {
                tries += 1;
                if tries < 4 {
                    Err((busy(), s))
                } else {
                    Ok(())
                }
            },
            held,
            std::time::Duration::from_secs(5),
        );
        assert!(done.is_ok());
        assert_eq!(tries, 4);
        // Still held when the wait is over: the error comes back.
        let mut tries = 0;
        let late = while_in_use(
            (),
            |s| {
                tries += 1;
                Err((busy(), s))
            },
            held,
            std::time::Duration::ZERO,
        );
        assert!(matches!(late, Err(Error::Io(ref e)) if e.raw_os_error() == Some(5)));
        assert_eq!(tries, 1);
        // Another error is not waited on.
        let mut tries = 0;
        let other = while_in_use(
            (),
            |s| {
                tries += 1;
                Err((io::Error::from(io::ErrorKind::NotFound), s))
            },
            held,
            std::time::Duration::from_secs(5),
        );
        assert!(other.is_err());
        assert_eq!(tries, 1);
        // Only Windows counts these codes as a reader holding the file.
        assert_eq!(in_use(&busy()), cfg!(windows));
    }

    #[test]
    fn a_relative_path_writes_in_the_current_folder_form() -> Result<()> {
        assert_eq!(folder(Path::new("a.txt"))?, Path::new("."));
        Ok(())
    }
}
