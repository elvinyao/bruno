//! Workspace file operations (B15b): the workspace's Docs, Export and
//! Import as a ZIP (Bruno's `renderer:export-workspace` and
//! `renderer:import-workspace`), Delete (the folder goes to the trash,
//! Bruno's `deleteWorkspaceFolder`) and Move into Workspace (Bruno's
//! `renderer:move-collection-to-workspace`).
//!
//! Nothing here deletes a user's folder for good: Delete moves it to the
//! system trash, or refuses where that is not possible (another drive than
//! the trash, Windows), and Move renames the folder, refusing a move to
//! another drive rather than copying and deleting.
use crate::transfer::zip;
use crate::workspaces as wsm;
use anyhow::{anyhow, bail, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Bruno's MAX_WORKSPACE_FILE_BYTES: a larger workspace.yml in an archive
/// does not make it a workspace export.
pub const MAX_ARCHIVED_FILE: usize = 1024 * 1024;
/// The name an imported workspace gets when its file names none.
pub const IMPORTED_NAME: &str = "Imported Workspace";

/// Bruno's `updateWorkspaceDocs`: the file is written again with the new
/// docs, everything else as it was read.
pub fn set_docs(dir: &Path, docs: &str) -> Result<()> {
    let mut config = wsm::read(dir)?;
    config.docs = docs.to_owned();
    wsm::write(dir, &config)
}

/// What a workspace export leaves out: `node_modules` and `.git` folders
/// (as Bruno does) and, unlike Bruno, every `.env` / `.env.*` file, as the
/// collection export does (decision D14), so secrets never travel with an
/// archive. Links are not followed (the archive writer skips them).
pub fn export_skips(name: &str, is_dir: bool) -> bool {
    if is_dir {
        name.eq_ignore_ascii_case("node_modules") || zip::is_git_name(name)
    } else {
        zip::is_dotenv_name(name)
    }
}

/// The archive's suggested file name (Bruno's `${sanitizeName(name)}.zip`).
pub fn export_file_name(name: &str) -> String {
    format!("{}.zip", crate::fsops::sanitize_name(name))
}

/// Bruno's export: every file of the workspace folder, with paths relative
/// to the folder itself (no enclosing folder in the archive).
pub fn export(dir: &Path) -> Result<Vec<u8>> {
    if !dir.is_dir() {
        bail!("Workspace path does not exist");
    }
    zip::archive_contents_with(dir, &export_skips)
}

fn is_git_part(part: std::path::Component) -> bool {
    part.as_os_str().to_str().is_some_and(zip::is_git_name)
}

/// The folder of the archive that holds the workspace: the one top-level
/// folder when everything is in one (Bruno's `isInOneFolder`), else the
/// archive's root. `.git` entries do not count.
fn archive_root(files: &[zip::File]) -> PathBuf {
    let mut top: Option<&std::ffi::OsStr> = None;
    let mut one = true;
    let mut nested = false;
    for file in files {
        let mut parts = file.path.components();
        let Some(first) = parts.next() else { continue };
        if is_git_part(first) {
            continue;
        }
        match top {
            None => top = Some(first.as_os_str()),
            Some(t) if t != first.as_os_str() => one = false,
            Some(_) => {}
        }
        nested |= parts.next().is_some();
    }
    match top {
        Some(top) if one && nested => PathBuf::from(top),
        _ => PathBuf::new(),
    }
}

/// workspace.yml of an archive's files, when it makes the archive a
/// workspace export (Bruno's `isWorkspaceExport`): the folder that holds
/// it and its parsed, valid config.
pub fn workspace_in(files: &[zip::File]) -> Option<(PathBuf, wsm::Config)> {
    let root = archive_root(files);
    let wanted = root.join(wsm::FILE);
    let file = files.iter().find(|f| f.path == wanted)?;
    if file.contents.len() > MAX_ARCHIVED_FILE {
        return None;
    }
    let config = wsm::Config::parse(std::str::from_utf8(&file.contents).ok()?).ok()?;
    config.validate().ok()?;
    Some((root, config))
}

/// Whether a ZIP archive is a Bruno workspace export (Bruno's
/// `isWorkspaceZip`, which also gives up on archives over 20 MiB). Like
/// Bruno's `isWorkspaceExport`, only the central directory's names are
/// read, and only workspace.yml is unpacked.
#[cfg(test)]
pub fn is_workspace_zip(bytes: &[u8]) -> bool {
    bytes.len() <= 20 * 1024 * 1024 && zip::list(bytes).is_ok_and(|e| workspace_entry_ok(bytes, &e))
}

/// Bruno's `findWorkspaceFileEntry` over the listed names, then its
/// size and config checks.
pub fn workspace_entry_ok(bytes: &[u8], entries: &[zip::Listed]) -> bool {
    let first = |name: &str| name.split('/').next().unwrap_or("").to_owned();
    let content: Vec<&zip::Listed> = entries
        .iter()
        .filter(|e| !zip::is_git_name(&first(&e.name)))
        .collect();
    let tops: std::collections::HashSet<String> = content.iter().map(|e| first(&e.name)).collect();
    let wanted = match tops.iter().next() {
        Some(top)
            if tops.len() == 1
                && content
                    .iter()
                    .any(|e| e.name.starts_with(&format!("{top}/"))) =>
        {
            format!("{top}/{}", wsm::FILE)
        }
        _ => wsm::FILE.to_owned(),
    };
    let Some(entry) = content.iter().find(|e| e.name == wanted) else {
        return false;
    };
    zip::read_listed(bytes, entry, MAX_ARCHIVED_FILE as u64)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| wsm::Config::parse(&t).ok())
        .is_some_and(|c| c.validate().is_ok())
}

/// Bruno's import: the archive (without its `.git` folders) is extracted
/// into a folder named after the workspace in `location` (numbered
/// `Name (1)`, `Name (2)` … when taken), through a temporary folder there.
/// Unlike Bruno, the workspace.yml is checked before anything is written,
/// so an invalid archive leaves nothing behind. Returns the new folder.
pub fn import(bytes: &[u8], location: &Path, now_ms: u64) -> Result<PathBuf> {
    if !location.is_dir() {
        bail!("Extract location does not exist");
    }
    let mut files = zip::read(bytes)?;
    files.retain(|f| !f.path.components().any(is_git_part));
    let root = archive_root(&files);
    let wanted = root.join(wsm::FILE);
    let text = files
        .iter()
        .find(|f| f.path == wanted)
        .map(|f| String::from_utf8_lossy(&f.contents).into_owned())
        .ok_or_else(|| anyhow!("Invalid workspace: workspace.yml not found in the zip file"))?;
    let config = wsm::Config::parse(&text)?;
    config.validate()?;
    let name = config
        .name
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| IMPORTED_NAME.into());
    let mut folder = crate::fsops::sanitize_name(&name);
    if crate::fsops::name_error(&folder).is_some() {
        folder = IMPORTED_NAME.into();
    }
    let files: Vec<zip::File> = files
        .into_iter()
        .filter_map(|f| {
            let path = f.path.strip_prefix(&root).ok()?.to_owned();
            (!path.as_os_str().is_empty()).then_some(zip::File {
                path,
                contents: f.contents,
            })
        })
        .collect();
    let temp = location.join(format!("_bruno_temp_{now_ms}"));
    fs::create_dir(&temp).with_context(|| format!("Could not create {}", temp.display()))?;
    // `temp` is this call's own new folder: it may be removed again.
    let result = zip::extract(&files, &temp).and_then(|()| {
        for counter in 0..=MAX_NUMBERED {
            let target = if counter == 0 {
                location.join(&folder)
            } else {
                location.join(format!("{folder} ({counter})"))
            };
            if !free(&target)? {
                continue;
            }
            match rename_noreplace(&temp, &target) {
                Ok(()) => return Ok(target),
                Err(e) if taken(&e) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        bail!(
            "Too many folders named \"{folder}\" in {}",
            location.display()
        )
    });
    match result {
        Ok(target) => {
            wsm::open(&target)?;
            Ok(wsm::canonical(&target))
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&temp);
            Err(error)
        }
    }
}

/// Whether `inner` is `folder` or inside it (Bruno's `isPathInsideFolder`),
/// by the paths' text alone (no file system access: the sidebar asks
/// every frame). Case is ignored on Windows.
pub fn inside(folder: &Path, inner: &Path) -> bool {
    // Compared without any verbatim prefix (`\\?\`), which a deep or
    // reserved-name canonical path keeps.
    let key = |p: &Path| wsm::normalize(&bruno_files::paths::key(p));
    let (folder, inner) = (key(folder), key(inner));
    if cfg!(windows) {
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        lower(&inner).starts_with(lower(&folder))
    } else {
        inner.starts_with(&folder)
    }
}

/// Bruno's `deleteWorkspaceFolder` checks, plus some of the native app's
/// own: the folder must be an open workspace other than the default one,
/// hold workspace.yml and no other open workspace, and must not be a
/// drive's root, the home folder or a folder that holds it, or hold the
/// default workspace. Returns the folder's real path.
pub fn delete_check(
    path: &Path,
    open: &[PathBuf],
    default: &Path,
    home: Option<&Path>,
) -> Result<PathBuf> {
    let real = bruno_files::paths::canonical(path).context("Workspace path does not exist")?;
    let real_of = |p: &Path| bruno_files::paths::canonical(p).ok();
    let same = bruno_files::paths::same;
    if real_of(default).is_some_and(|d| same(&d, &real)) {
        bail!("Cannot delete the default workspace");
    }
    let open: Vec<PathBuf> = open.iter().filter_map(|p| real_of(p)).collect();
    if !open.iter().any(|p| same(p, &real)) {
        bail!("Only an open workspace can be deleted");
    }
    if let Some(nested) = open.iter().find(|p| !same(p, &real) && inside(&real, p)) {
        bail!(
            "Another open workspace is inside this folder: {}. Remove it first.",
            nested.display()
        );
    }
    if !wsm::has_file(&real) {
        bail!("Invalid workspace: workspace.yml not found");
    }
    if real.parent().is_none() {
        bail!("A drive's root folder cannot be deleted");
    }
    if let Some(home) = home.and_then(&real_of) {
        if inside(&real, &home) {
            bail!("The folder holds your home folder and cannot be deleted");
        }
    }
    if let Some(d) = real_of(default) {
        if inside(&real, &d) {
            bail!("The folder holds the default workspace and cannot be deleted");
        }
    }
    Ok(real)
}

/// Checks before a collection's folder goes to the trash: it is a
/// collection folder, not a drive's root, and holds neither the home
/// folder, the workspace, the default workspace nor any workspace of the
/// list (`workspaces`, the last opened ones).
pub fn collection_delete_check(
    root: &Path,
    workspace: &Path,
    default: &Path,
    home: Option<&Path>,
    workspaces: &[PathBuf],
) -> Result<()> {
    if !wsm::is_collection_dir(root) {
        bail!("Collection: {} does not exist", root.display());
    }
    let real = bruno_files::paths::canonical(root)?;
    if real.parent().is_none() {
        bail!("A drive's root folder cannot be deleted");
    }
    for (holds, what) in [
        (home, "your home folder"),
        (Some(workspace), "the workspace"),
        (Some(default), "the default workspace"),
    ] {
        if let Some(real_held) = holds.and_then(|h| bruno_files::paths::canonical(h).ok()) {
            if inside(&real, &real_held) {
                bail!("The collection's folder holds {what} and cannot be deleted");
            }
        }
    }
    for ws in workspaces {
        let held = bruno_files::paths::canonical(ws).unwrap_or_else(|_| ws.clone());
        if inside(&real, &held) {
            bail!(
                "The collection's folder holds the workspace {} and cannot be deleted. Remove that workspace first.",
                held.display()
            );
        }
    }
    Ok(())
}

/// `%`-encode a path for a `.trashinfo` file (the freedesktop Trash spec's
/// URL escaping: everything but unreserved characters and `/`). Only the
/// Unix trash uses these helpers; tests check them on every system.
#[cfg(any(unix, test))]
pub fn trash_info_path(path: &Path) -> String {
    let bytes = path.as_os_str().as_encoded_bytes();
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `YYYY-MM-DDThh:mm:ss` of `ms` (UTC) shifted by `offset` seconds.
#[cfg(any(unix, test))]
pub fn trash_date(ms: u64, offset: i64) -> String {
    let secs = i64::try_from(ms / 1000).unwrap_or(i64::MAX);
    let local = u64::try_from(secs.saturating_add(offset)).unwrap_or(0);
    let (y, m, d) = wsm::civil(local * 1000);
    let secs = local % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// The local time zone's offset from UTC at `ms`, in seconds (0 where
/// the system does not say).
// `tm_gmtoff` is an i32 on 32-bit systems.
#[cfg(any(unix, test))]
#[allow(clippy::useless_conversion)]
pub fn local_offset(ms: u64) -> i64 {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let Ok(t) = libc::time_t::try_from(ms / 1000) else {
            return 0;
        };
        // SAFETY: `tm` is plain data, all zeroes is a valid value.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid for the call; localtime_r keeps
        // no reference to them and is thread-safe.
        let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
        if ok {
            return i64::from(tm.tm_gmtoff);
        }
        0
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = ms;
        0
    }
}

/// The `.trashinfo` DeletionDate: local time, as the Trash spec asks.
#[cfg(any(unix, test))]
pub fn local_trash_date(ms: u64) -> String {
    trash_date(ms, local_offset(ms))
}

/// Whether nothing is at `path` (only "not found" counts: a folder that
/// cannot be read is not free).
fn free(path: &Path) -> std::io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        // Windows calls a path under a file missing too; Unix says ENOTDIR.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            match path.parent().map(fs::metadata) {
                Some(Ok(parent)) if !parent.is_dir() => {
                    Err(std::io::ErrorKind::NotADirectory.into())
                }
                _ => Ok(true),
            }
        }
        Err(e) => Err(e),
    }
}

/// Whether a rename failed because the target is taken (EEXIST, or
/// ENOTEMPTY for a folder in the way).
fn taken(error: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    matches!(
        error.kind(),
        ErrorKind::AlreadyExists | ErrorKind::DirectoryNotEmpty
    ) || (cfg!(unix)
        && matches!(error.raw_os_error(), Some(code) if code == eexist() || code == enotempty()))
}

#[cfg(unix)]
fn eexist() -> i32 {
    libc::EEXIST
}
#[cfg(unix)]
fn enotempty() -> i32 {
    libc::ENOTEMPTY
}
#[cfg(not(unix))]
fn eexist() -> i32 {
    -1
}
#[cfg(not(unix))]
fn enotempty() -> i32 {
    -1
}

/// Rename `from` to `to` without ever replacing what is at `to`:
/// `renameat2(RENAME_NOREPLACE)` on Linux, `renamex_np(RENAME_EXCL)` on
/// macOS. Where the file system does not support that, `to` is checked
/// first (a plain rename still never replaces a folder that holds files).
pub fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(any(
        all(target_os = "linux", any(target_env = "gnu", target_env = "musl")),
        target_os = "macos"
    ))]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| {
            std::ffi::CString::new(p.as_os_str().as_bytes())
                .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))
        };
        let (a, b) = (c(from)?, c(to)?);
        // SAFETY: both are valid NUL-terminated paths for the call.
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                a.as_ptr(),
                libc::AT_FDCWD,
                b.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        // SAFETY: both are valid NUL-terminated paths for the call.
        #[cfg(target_os = "macos")]
        let result = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) };
        if result == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        let unsupported = matches!(
            error.raw_os_error(),
            Some(code) if code == libc::EINVAL || code == libc::ENOSYS || code == libc::ENOTSUP
        );
        if !unsupported {
            return Err(error);
        }
    }
    if !free(to)? {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    fs::rename(from, to)
}

/// Whether moving to the trash can work for `path`: the platform has a
/// trash this version can use and it is on the folder's own drive.
/// Checked before anything closes, so a refusal changes nothing.
pub fn trash_check(path: &Path) -> Result<()> {
    if !TRASH_AVAILABLE {
        bail!("Moving folders to the Recycle Bin is not available in this version");
    }
    trash_check_at(path, &trash_location()?)
}

fn trash_check_at(path: &Path, trash: &Path) -> Result<()> {
    if !TRASH_AVAILABLE {
        bail!("Moving folders to the Recycle Bin is not available in this version");
    }
    let path = std::path::absolute(path)?;
    #[cfg(unix)]
    if !same_device(&path, trash) {
        bail!("The folder is on another drive than the trash");
    }
    let _ = (path, trash);
    Ok(())
}

/// Whether Delete (to the trash) is offered at all: not on Windows.
pub const TRASH_AVAILABLE: bool = cfg!(unix);

/// The hover hint where Delete is not offered.
pub const NO_TRASH_HINT: &str =
    "Moving folders to the Recycle Bin is not available in this version. Remove it, then delete its folder yourself.";

/// The trash folder of this platform (`None` in a test without one).
fn trash_dir() -> Result<Option<PathBuf>> {
    #[cfg(test)]
    {
        Ok(TEST_TRASH.with(|t| t.borrow().clone()))
    }
    #[cfg(all(not(test), target_os = "macos"))]
    {
        let home = directories::BaseDirs::new().context("No home folder")?;
        Ok(Some(home.home_dir().join(".Trash")))
    }
    #[cfg(all(not(test), unix, not(target_os = "macos")))]
    {
        let dirs = directories::BaseDirs::new().context("No home folder")?;
        Ok(Some(dirs.data_dir().join("Trash")))
    }
    #[cfg(all(not(test), not(unix)))]
    {
        Ok(None)
    }
}

#[cfg(unix)]
fn same_device(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    // The nearest existing folder stands in for a trash not made yet.
    let mut b = Some(b);
    while let Some(p) = b {
        if let (Ok(x), Ok(y)) = (fs::symlink_metadata(a), fs::metadata(p)) {
            return x.dev() == y.dev();
        }
        b = p.parent();
    }
    false
}

#[cfg(unix)]
fn private_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if !dir.exists() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Move `path` into the freedesktop trash at `trash` (`files/` and
/// `info/`): the `.trashinfo` file is made first, so the name is taken,
/// then the folder is renamed in. Only a trash on the folder's own drive
/// is used: a folder on another drive is refused rather than copied.
#[cfg(unix)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn freedesktop_trash(path: &Path, trash: &Path, now_ms: u64) -> Result<PathBuf> {
    use std::io::Write;
    let path = std::path::absolute(path)?;
    if !same_device(&path, trash) {
        bail!("The folder is on another drive than the trash");
    }
    private_dir(trash)?;
    let (files, info) = (trash.join("files"), trash.join("info"));
    private_dir(&files)?;
    private_dir(&info)?;
    let base = path
        .file_name()
        .context("The folder has no name")?
        .to_string_lossy()
        .into_owned();
    let entry = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        trash_info_path(&path),
        local_trash_date(now_ms)
    );
    for n in 1..=1000 {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{base}.{n}")
        };
        let info_file = info.join(format!("{name}.trashinfo"));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_file)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        let target = files.join(&name);
        let written = file
            .write_all(entry.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        // The info file is this call's own: it goes again when the folder
        // does not move in.
        match written.and_then(|()| rename_noreplace(&path, &target)) {
            Ok(()) => return Ok(target),
            Err(e) if taken(&e) => {
                let _ = fs::remove_file(&info_file);
                continue;
            }
            Err(e) => {
                let _ = fs::remove_file(&info_file);
                return Err(e.into());
            }
        }
    }
    bail!("The trash holds too many items named \"{base}\"")
}

/// Move `path` into a macOS trash folder (`~/.Trash`), named `Name`,
/// `Name 2` … when taken. Finder's Put Back does not know items moved this
/// way. Only a trash on the folder's own drive is used.
#[cfg(unix)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn folder_trash(path: &Path, trash: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if !same_device(&path, trash) {
        bail!("The folder is on another drive than the trash");
    }
    private_dir(trash)?;
    let base = path
        .file_name()
        .context("The folder has no name")?
        .to_string_lossy()
        .into_owned();
    for n in 1..=1000 {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{base} {n}")
        };
        let target = trash.join(name);
        if !free(&target)? {
            continue;
        }
        match rename_noreplace(&path, &target) {
            Ok(()) => return Ok(target),
            Err(e) if taken(&e) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("The trash holds too many items named \"{base}\"")
}

#[cfg(test)]
thread_local! {
    /// The trash a test's own thread uses: tests never touch the real one
    /// (without it, moving to the trash fails).
    pub static TEST_TRASH: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Move a folder to the system trash (Electron's `shell.trashItem`).
pub fn move_to_trash(path: &Path) -> Result<PathBuf> {
    move_to_trash_at(path, &trash_location()?)
}

/// The trash [`move_to_trash`] uses, found on the calling thread (a
/// test's trash is its own thread's).
pub fn trash_location() -> Result<PathBuf> {
    match trash_dir()? {
        Some(trash) => Ok(trash),
        None => bail!("No trash in tests"),
    }
}

/// [`move_to_trash`] into `trash` (from [`trash_location`]), for another
/// thread.
pub fn move_to_trash_at(path: &Path, trash: &Path) -> Result<PathBuf> {
    trash_check_at(path, trash)?;
    let trash = trash.to_owned();
    #[cfg(all(target_os = "macos", not(test)))]
    {
        folder_trash(path, &trash)
    }
    // Tests use a freedesktop trash of their own everywhere.
    #[cfg(all(unix, any(test, not(target_os = "macos"))))]
    {
        freedesktop_trash(path, &trash, wsm::now_ms())
    }
    #[cfg(not(unix))]
    {
        let _ = trash;
        bail!("Moving folders to the Recycle Bin is not available in this version")
    }
}

/// Bruno's `isPathExternalToBasePath` for "Move into Workspace": the
/// collection is outside the workspace folder. Unlike Bruno, a collection
/// that is the workspace folder itself, or holds it, is not external, as
/// it cannot move into its own folder.
pub fn is_external(workspace: &Path, collection: &Path) -> bool {
    !inside(workspace, collection) && !inside(collection, workspace)
}

fn numbered(base: &str, counter: usize) -> String {
    let candidate = if counter == 0 {
        base.to_owned()
    } else {
        format!("{base} - {counter}")
    };
    crate::fsops::sanitize_name(&candidate)
}

/// Bruno's `findUniqueFolderName`: `Name`, `Name - 1`, `Name - 2` … with
/// the first that is not taken in `location`. Only a name with nothing
/// at it counts as free; an error reading the folder is returned.
/// ([`move_collection`] numbers the same way, trying each name.)
#[cfg(test)]
pub fn unique_folder(base: &str, location: &Path) -> Result<String> {
    for counter in 0..=MAX_NUMBERED {
        let name = numbered(base, counter);
        if free(&location.join(&name))? {
            return Ok(name);
        }
    }
    bail!(
        "Too many folders named \"{base}\" in {}",
        location.display()
    )
}

/// How many numbered names are tried before giving up.
const MAX_NUMBERED: usize = 10_000;

/// Where Move into Workspace puts the collection: `<workspace>/collections`.
pub fn collections_dir(workspace: &Path) -> PathBuf {
    workspace.join("collections")
}

fn crosses_devices(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::CrossesDevices
        || matches!(error.raw_os_error(), Some(18) if cfg!(unix))
        || matches!(error.raw_os_error(), Some(17) if cfg!(windows))
}

/// Bruno's move into the workspace: the collection's folder is renamed to
/// `<workspace>/collections/<folder>` (numbered when taken; the rename
/// never replaces anything there). Unlike Bruno (which copies and
/// deletes), a move to another drive is refused. A collection that is a
/// symbolic link is refused, as Bruno's `isDirectory` (lstat) does.
/// Returns the new folder.
pub fn move_collection(workspace: &Path, collection: &Path) -> Result<PathBuf> {
    if !wsm::has_file(workspace) {
        bail!("Invalid workspace: workspace.yml not found");
    }
    match fs::symlink_metadata(collection) {
        Ok(meta) if meta.file_type().is_symlink() => bail!(
            "Collection: {} is a link. Open the folder it points to, then move that.",
            collection.display()
        ),
        Ok(meta) if meta.is_dir() => {}
        _ => bail!("Collection: {} does not exist", collection.display()),
    }
    if !is_external(workspace, collection) {
        bail!("Collection is already inside the workspace");
    }
    let target_dir = collections_dir(workspace);
    fs::create_dir_all(&target_dir)?;
    let base =
        crate::fsops::sanitize_name(&collection.file_name().unwrap_or_default().to_string_lossy());
    if base.is_empty() {
        bail!("The collection's folder has no usable name");
    }
    for counter in 0..=MAX_NUMBERED {
        let target = target_dir.join(numbered(&base, counter));
        if !free(&target)? {
            continue;
        }
        match rename_noreplace(collection, &target) {
            Ok(()) => return Ok(wsm::canonical(&target)),
            Err(e) if taken(&e) => continue,
            Err(e) if crosses_devices(&e) => bail!(
                "The collection is on another drive than the workspace. Move its folder there yourself, then open it."
            ),
            Err(e) => bail!("Could not move the collection: {e}"),
        }
    }
    bail!(
        "Too many folders named \"{base}\" in {}",
        target_dir.display()
    )
}

/// Whether the collection's `.git` is a file (a Git worktree or
/// submodule): it may name its repository by a relative path, which a
/// move breaks.
pub fn git_is_link(collection: &Path) -> bool {
    fs::symlink_metadata(collection.join(".git")).is_ok_and(|m| m.is_file())
}

/// Bruno's `updatePath`: a Recents row follows its collection to the new
/// folder, keeping its name and time.
pub fn move_recent(list: &mut Vec<wsm::Recent>, from: &Path, to: &Path) -> bool {
    let (from_key, to_key) = (wsm::path_key(from), wsm::path_key(to));
    let key = |r: &wsm::Recent| wsm::path_key(&r.path);
    if !list.iter().any(|r| key(r) == from_key) {
        return false;
    }
    if to_key != from_key {
        list.retain(|r| key(r) != to_key);
    }
    let Some(row) = list.iter_mut().find(|r| key(r) == from_key) else {
        return false;
    };
    row.path = wsm::normalize(to);
    row.folder_name = to
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    true
}

#[cfg(test)]
#[path = "wsops_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "wsops_qa_tests.rs"]
mod qa_tests;
