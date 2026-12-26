//! Test helper: folder trees deeper than a full path can name.
use std::{
    ffi::CString,
    fs::File,
    io::{Error, ErrorKind, Result, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
};

/// Make `levels` nested folders named `name` under `root` and the file
/// `leaf` (holding `contents`) at the bottom. Each step works relative to
/// the folder above, so the tree may be deeper than the longest path the
/// system takes (PATH_MAX: 1024 bytes on macOS, 4096 on Linux).
pub fn deep_chain(
    root: &Path,
    name: &str,
    levels: usize,
    leaf: &str,
    contents: &[u8],
) -> Result<()> {
    let c = |s: &str| CString::new(s).map_err(|_| Error::from(ErrorKind::InvalidInput));
    let (name, leaf) = (c(name)?, c(leaf)?);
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
    File::from(unsafe { OwnedFd::from_raw_fd(file) }).write_all(contents)
}
