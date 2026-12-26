//! Test helper: folder trees deeper than a full path can name.
use std::{
    ffi::{CStr, CString},
    fs::File,
    io::{Error, ErrorKind, Result, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::{Path, PathBuf},
};

fn c(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| Error::from(ErrorKind::InvalidInput))
}

/// Opens the folder `name` inside `dir`; `None` when it isn't there.
fn open_dir_at(dir: &OwnedFd, name: &CStr) -> Result<Option<OwnedFd>> {
    // SAFETY: `dir` is an open folder and `name` ends with a NUL.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        let error = Error::last_os_error();
        return match error.kind() {
            ErrorKind::NotFound => Ok(None),
            _ => Err(error),
        };
    }
    // SAFETY: `fd` is a fresh descriptor nothing else owns.
    Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) }))
}

fn check(result: libc::c_int) -> Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(Error::last_os_error())
    }
}

/// A chain made by [`deep_chain`]. Dropping it removes the chain level by
/// level, so it must be dropped before the temp folder that holds it:
/// `std::fs::remove_dir_all` (and so `TempDir`'s drop) recurses once per
/// level and overflows a 2 MB test thread's stack on macOS at a couple of
/// thousand levels, which aborts the whole test binary.
#[must_use = "dropping the chain removes it"]
pub struct DeepChain {
    root: PathBuf,
    name: CString,
    leaf: CString,
}

impl DeepChain {
    /// Removes the chain with a fixed amount of stack and two open
    /// descriptors: the top level's child folder is moved up beside it,
    /// the emptied top is removed and the child takes its name.
    pub fn remove(&self) -> Result<()> {
        let root = OwnedFd::from(File::open(&self.root)?);
        let spare = c(".deep-chain-next")?;
        while let Some(top) = open_dir_at(&root, &self.name)? {
            // SAFETY: both descriptors are open folders; names end with NUL.
            let moved = unsafe {
                libc::renameat(
                    top.as_raw_fd(),
                    self.name.as_ptr(),
                    root.as_raw_fd(),
                    spare.as_ptr(),
                )
            };
            let bottom = if moved == 0 {
                false
            } else {
                let error = Error::last_os_error();
                if error.kind() != ErrorKind::NotFound {
                    return Err(error);
                }
                true
            };
            // SAFETY: as above.
            if unsafe { libc::unlinkat(top.as_raw_fd(), self.leaf.as_ptr(), 0) } != 0 {
                let error = Error::last_os_error();
                if error.kind() != ErrorKind::NotFound {
                    return Err(error);
                }
            }
            drop(top);
            // SAFETY: as above.
            check(unsafe {
                libc::unlinkat(root.as_raw_fd(), self.name.as_ptr(), libc::AT_REMOVEDIR)
            })?;
            if bottom {
                break;
            }
            // SAFETY: as above.
            check(unsafe {
                libc::renameat(
                    root.as_raw_fd(),
                    spare.as_ptr(),
                    root.as_raw_fd(),
                    self.name.as_ptr(),
                )
            })?;
        }
        Ok(())
    }
}

impl Drop for DeepChain {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

/// Make `levels` nested folders named `name` under `root` and the file
/// `leaf` (holding `contents`) at the bottom. Each step works relative to
/// the folder above, so the tree may be deeper than the longest path the
/// system takes (PATH_MAX: 1024 bytes on macOS, 4096 on Linux). Keep the
/// returned [`DeepChain`] alive until the test is done with the tree.
pub fn deep_chain(
    root: &Path,
    name: &str,
    levels: usize,
    leaf: &str,
    contents: &[u8],
) -> Result<DeepChain> {
    let chain = DeepChain {
        root: root.to_owned(),
        name: c(name)?,
        leaf: c(leaf)?,
    };
    let (name, leaf) = (&chain.name, &chain.leaf);
    let dir_mode: libc::mode_t = 0o755;
    let file_mode: libc::c_uint = 0o644;
    let mut dir = OwnedFd::from(File::open(root)?);
    for _ in 0..levels {
        // SAFETY: `dir` is an open folder and `name` ends with a NUL.
        if unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), dir_mode) } != 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: as above; the new descriptor is owned right away.
        let next = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if next < 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: `next` is a fresh descriptor nothing else owns.
        dir = unsafe { OwnedFd::from_raw_fd(next) };
    }
    // SAFETY: as above.
    let file = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            leaf.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC,
            file_mode,
        )
    };
    if file < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: `file` is a fresh descriptor nothing else owns.
    File::from(unsafe { OwnedFd::from_raw_fd(file) }).write_all(contents)?;
    Ok(chain)
}
