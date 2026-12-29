//! Sidebar file operations: create, clone, paste, rename and delete
//! requests and folders, and rename the collection. Every function takes
//! plain paths and values so that it can be tested without a window.
//! Names follow Bruno's rules (`@usebruno/common` naming utilities).
use anyhow::{bail, Context, Result};
use bruno_files::{atomic::Access, Document, Request};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Same limit as the Electron app's duplicate name resolution.
const MAX_DUPLICATE_NAMES: usize = 200;
const MAX_NAME: usize = 255;
const FOLDER_FILES: [&str; 3] = ["folder.bru", "folder.yml", "folder.yaml"];

/// Length as JavaScript counts it (UTF-16 code units), which is how Bruno
/// measures names against its 255 character limit.
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JavaScript's `\s`: Rust's whitespace without U+0085, plus the BOM.
pub fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn invalid(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20
}

fn reserved_device(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
}

/// Replace characters that are illegal in file names with `-`, and trim
/// leading spaces and hyphens and trailing dots and spaces.
pub fn sanitize_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| if invalid(c) { '-' } else { c })
        .collect();
    replaced
        .trim_start_matches(|c: char| js_space(c) || c == '-')
        .trim_end_matches(|c: char| js_space(c) || c == '.')
        .to_owned()
}

/// The message Bruno shows for an invalid file or folder name, if any.
pub fn name_error(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("Name cannot be empty.".into());
    }
    if js_len(name) > MAX_NAME {
        return Some("Name cannot exceed 255 characters.".into());
    }
    if reserved_device(name) {
        return Some("Name cannot be a reserved device name.".into());
    }
    let chars: Vec<char> = name.chars().collect();
    let bad = |c: char| {
        format!("Special characters aren't allowed in the name. Invalid character '{c}'.")
    };
    let first = chars[0];
    if invalid(first) || js_space(first) || first == '-' {
        return Some(bad(first));
    }
    if let Some(c) = chars.iter().copied().find(|c| invalid(*c)) {
        return Some(bad(c));
    }
    let last = chars[chars.len() - 1];
    if last == '.' || js_space(last) {
        return Some(bad(last));
    }
    None
}

/// Validate a display name as typed in a dialog.
pub fn display_name_error(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        Some("name is required".into())
    } else if js_len(name) > MAX_NAME {
        Some("must be 255 characters or less".into())
    } else if name.contains(['\n', '\r']) {
        Some("name must be a single line".into())
    } else {
        None
    }
}

const ENVIRONMENTS_RESERVED: &str =
    r#"The folder name "environments" at the root of the collection is reserved in bruno"#;

fn required(name: &str, directory: bool) -> Option<String> {
    name.trim().is_empty().then(|| {
        if directory {
            "foldername is required"
        } else {
            "filename is required"
        }
        .into()
    })
}

/// Validate a filesystem name (without extension) for a new, cloned or
/// renamed item, like Bruno's New Request, Clone and Rename dialogs:
/// "collection" and "folder" are reserved for every item, and a folder at the
/// root cannot use a name containing "environments".
pub fn filename_error(name: &str, directory: bool, top_level: bool) -> Option<String> {
    if let Some(error) = required(name, directory) {
        return Some(error);
    }
    let name = name.trim();
    if let Some(error) = name_error(name) {
        return Some(error);
    }
    if matches!(name, "collection" | "folder") {
        return Some(r#"The file names "collection" and "folder" are reserved in bruno"#.into());
    }
    if directory && top_level && name.to_lowercase().contains("environments") {
        return Some(ENVIRONMENTS_RESERVED.into());
    }
    None
}

/// Validate a directory name in the New Folder dialog. Like Bruno, it does
/// not reserve "collection" and "folder", only "environments" at the root.
pub fn new_folder_error(name: &str, top_level: bool) -> Option<String> {
    if let Some(error) = required(name, true) {
        return Some(error);
    }
    let name = name.trim();
    if let Some(error) = name_error(name) {
        return Some(error);
    }
    if top_level && name.to_lowercase().contains("environments") {
        return Some(ENVIRONMENTS_RESERVED.into());
    }
    None
}

/// Remove every trailing ` copy` / ` copy N` token.
pub fn strip_copy_suffix(name: &str) -> &str {
    let mut base = name;
    loop {
        let without_number = base
            .rfind(' ')
            .filter(|&i| {
                let digits = &base[i + 1..];
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            })
            .map_or(base, |i| &base[..i]);
        match without_number.strip_suffix(" copy") {
            Some(rest) => base = rest,
            None => break,
        }
    }
    if base.is_empty() {
        name
    } else {
        base
    }
}

/// `<base> copy`, then `<base> copy 2`, … — the first name not in `existing`.
pub fn next_copy_name(source: &str, existing: &[String]) -> String {
    let base = strip_copy_suffix(source);
    let taken = |name: &str| name == base || existing.iter().any(|e| e == name);
    let mut name = format!("{base} copy");
    let mut counter = 1;
    while taken(&name) {
        counter += 1;
        name = format!("{base} copy {counter}");
    }
    name
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Bru,
    Yml,
}

impl Format {
    pub fn of(root: &Path) -> Self {
        if root.join("opencollection.yml").is_file() || root.join("opencollection.yaml").is_file() {
            Self::Yml
        } else {
            Self::Bru
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Bru => "bru",
            Self::Yml => "yml",
        }
    }
}

/// Reject anything that is not strictly inside the collection root.
fn guard(root: &Path, path: &Path) -> Result<()> {
    let root = bruno_files::paths::canonical(root)?;
    let parent = path.parent().context("Path has no parent folder")?;
    let parent = bruno_files::paths::canonical(parent)?;
    let name = path.file_name().context("Path has no name")?;
    if Path::new(name).components().count() != 1 || name == ".." {
        bail!("Invalid item name");
    }
    if !bruno_files::paths::within(&parent, &root) {
        bail!("The item is outside the collection");
    }
    Ok(())
}

fn existing_item(root: &Path, path: &Path) -> Result<fs::Metadata> {
    guard(root, path)?;
    // A missing item says so (and names it) before anything else.
    let meta = fs::symlink_metadata(path)
        .with_context(|| format!("path: {} does not exist", path.display()))?;
    if bruno_files::paths::same(
        &bruno_files::paths::canonical(path)?,
        &bruno_files::paths::canonical(root)?,
    ) {
        bail!("The collection itself cannot be changed here");
    }
    if meta.file_type().is_symlink() {
        bail!("Linked items are not supported");
    }
    Ok(meta)
}

fn ignored(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// Folders and requests directly inside `dir`, as the sidebar lists them
/// (what the collection's ignore list names left out): (all items,
/// requests only).
pub fn sibling_counts(root: &Path, dir: &Path) -> (usize, usize) {
    let ignore = crate::collconfig::ignore_list(root);
    let mut items = 0;
    let mut requests = 0;
    for (path, directory) in sibling_entries(root, dir, &ignore) {
        items += 1;
        if !directory && crate::workspace::is_request(&path) {
            requests += 1;
        }
    }
    (items, requests)
}

/// The folders and request files directly inside `dir`, in file name
/// order, without hidden entries, links, the root's environments folder
/// and what `ignore` (the collection's ignore list) names.
fn sibling_entries(root: &Path, dir: &Path, ignore: &[String]) -> Vec<(PathBuf, bool)> {
    let at_root = dir == root;
    let mut entries: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type().ok()?;
            if ignored(&name) || kind.is_symlink() {
                return None;
            }
            let path = entry.path();
            let directory = kind.is_dir();
            let keep = if directory {
                !(at_root && name == "environments")
            } else {
                kind.is_file() && crate::workspace::is_request(&path)
            };
            let keep = keep && !crate::collconfig::is_ignored_path(root, ignore, &path);
            keep.then_some((path, directory))
        })
        .collect();
    entries.sort();
    entries
}

fn suffixed(base: &str, extension: &str, n: usize) -> String {
    let suffix = if n == 0 {
        String::new()
    } else {
        format!(" {n}")
    };
    if extension.is_empty() {
        format!("{base}{suffix}")
    } else {
        format!("{base}{suffix}.{extension}")
    }
}

/// Shorten `base` so that it, the longest duplicate suffix (` 199`) and the
/// extension fit in 255 characters, like Bruno's `truncateBaseForSuffix`.
/// Lengths are counted in UTF-16 units; a character is never split.
pub fn truncate_base<'a>(base: &'a str, extension: &str) -> &'a str {
    let extension = if extension.is_empty() {
        0
    } else {
        js_len(extension) + 1
    };
    let reserve = (MAX_DUPLICATE_NAMES - 1).to_string().len() + 1;
    let max = MAX_NAME.saturating_sub(extension + reserve).max(1);
    let mut units = 0;
    for (index, c) in base.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &base[..index];
        }
    }
    base
}

/// The names Bruno tries for `<base>` in turn: `<base>`, `<base> 1`, … with
/// the base shortened to leave room for the suffix.
pub(crate) fn candidates<'a>(
    base: &'a str,
    extension: &'a str,
) -> impl Iterator<Item = String> + 'a {
    let base = truncate_base(base, extension);
    (0..MAX_DUPLICATE_NAMES).map(move |n| suffixed(base, extension, n))
}

fn too_many(base: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "Too many items named \"{base}\" (limit {MAX_DUPLICATE_NAMES}). Please use a different name."
    )
}

/// The first free `<base>`, `<base> 1`, `<base> 2` … in `dir`. The writers
/// below try the same names but claim them atomically.
#[cfg(test)]
pub fn unique_path(dir: &Path, base: &str, extension: &str) -> Result<PathBuf> {
    candidates(base, extension)
        .map(|name| dir.join(name))
        .find(|p| fs::symlink_metadata(p).is_err())
        .ok_or_else(|| too_many(base))
}

/// `bruno_files`' error as an I/O error, its kind kept.
pub(crate) fn into_io(error: bruno_files::Error) -> std::io::Error {
    match error {
        bruno_files::Error::Io(e) => e,
        other => std::io::Error::other(other),
    }
}

/// Create `path` holding `text` (staged and renamed into place), never
/// over anything there: a taken path is an `AlreadyExists` error.
pub(crate) fn create_file(path: &Path, text: &str) -> std::io::Result<()> {
    bruno_files::atomic::write_new(path, text.as_bytes(), Access::Shared).map_err(into_io)
}

/// Create `path` holding `text`; fails if it exists.
pub(crate) fn create_new(path: &Path, text: &str) -> Result<()> {
    write_new(path, text)
}

fn write_new(path: &Path, text: &str) -> Result<()> {
    create_file(path, text).with_context(|| format!("Could not create {}", path.display()))
}

/// Create a file named `<base>.<extension>` in `dir`, numbering the name if
/// it is taken, like Bruno's `writeFileUnique`. Never replaces a file.
fn write_unique(dir: &Path, base: &str, extension: &str, text: &str) -> Result<PathBuf> {
    for name in candidates(base, extension) {
        let path = dir.join(name);
        match create_file(&path, text) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("Could not create {}", path.display()))
            }
        }
    }
    Err(too_many(base))
}

/// Create a directory named `base` in `dir`, numbering the name if it is
/// taken, like Bruno's `mkdirUnique`.
fn mkdir_unique(dir: &Path, base: &str) -> Result<PathBuf> {
    for name in candidates(base, "") {
        let path = dir.join(name);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("Could not create {}", path.display()))
            }
        }
    }
    Err(too_many(base))
}

/// Whether two existing paths name the same file, as on case-insensitive
/// file systems for a case-only rename.
fn same_file(a: &Path, b: &Path) -> bool {
    match (
        bruno_files::paths::canonical(a),
        bruno_files::paths::canonical(b),
    ) {
        (Ok(a), Ok(b)) => bruno_files::paths::same(&a, &b),
        _ => false,
    }
}

/// Where to rename `old` when the user asked for `desired`: the desired path
/// or, if another item has it, the first free numbered name, like Bruno's
/// `getUniqueRenamePath`. `old` itself counts as free.
fn unique_rename_path(old: &Path, desired: &Path, directory: bool) -> Result<PathBuf> {
    let dir = desired.parent().context("No parent folder")?;
    let (base, extension) = if directory {
        (desired.file_name(), "")
    } else {
        (
            desired.file_stem(),
            desired.extension().and_then(|e| e.to_str()).unwrap_or(""),
        )
    };
    let base = base.unwrap_or_default().to_string_lossy();
    let found = candidates(&base, extension)
        .map(|name| dir.join(name))
        .find(|p| p == old || fs::symlink_metadata(p).is_err() || same_file(p, old));
    found.ok_or_else(|| too_many(&base))
}

/// Create or replace a file the app owns with `text`, whatever it holds
/// now (staged, synced and renamed into place).
pub(crate) fn replace(path: &Path, text: &str) -> Result<()> {
    bruno_files::atomic::replace(path, text.as_bytes(), Access::Private)?;
    Ok(())
}

/// Write a file the user chose in a save dialog (an export, a saved
/// response): created or replaced whole, never through a link.
pub(crate) fn export(path: &Path, bytes: &[u8]) -> Result<()> {
    bruno_files::atomic::replace(path, bytes, Access::Shared)
        .with_context(|| format!("Could not write {}", path.display()))
}

/// Replace a user's file that was read as `previous` with `text`, only
/// while it still holds `previous`.
pub(crate) fn replace_read(path: &Path, previous: &str, text: &str) -> Result<()> {
    bruno_files::atomic::replace_checked(path, previous.as_bytes(), text.as_bytes())
        .with_context(|| format!("Could not write {}", path.display()))
}

fn folder_file(dir: &Path) -> Option<PathBuf> {
    FOLDER_FILES
        .iter()
        .map(|name| dir.join(name))
        .find(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
}

pub(crate) fn new_folder_text(format: Format, name: &str, seq: Option<usize>) -> Result<String> {
    Ok(match format {
        Format::Bru => {
            let seq = seq.map(|n| format!("  seq: {n}\n")).unwrap_or_default();
            format!("meta {{\n  name: {name}\n{seq}}}\n\nauth {{\n  mode: inherit\n}}\n")
        }
        Format::Yml => {
            let mut info = serde_yaml_ng::Mapping::new();
            info.insert("name".into(), name.into());
            info.insert("type".into(), "folder".into());
            if let Some(seq) = seq {
                info.insert("seq".into(), (seq as u64).into());
            }
            let mut doc = serde_yaml_ng::Mapping::new();
            doc.insert("info".into(), info.into());
            let info = serde_yaml_ng::to_string(&doc)?;
            format!("{info}\nrequest:\n  auth: inherit\n")
        }
    })
}

/// The folder file Bruno would write for `dir` in this collection, as a
/// file name and its first text: used by Folder Settings to create the file
/// on the first save of a folder that has none.
pub fn folder_seed(root: &Path, dir: &Path) -> Result<(&'static str, String)> {
    let format = Format::of(root);
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let file = match format {
        Format::Bru => "folder.bru",
        Format::Yml => "folder.yml",
    };
    Ok((file, new_folder_text(format, &name, None)?))
}

/// Write or update a folder's metadata file. A new folder file takes `name`,
/// or the directory's name when `name` is `None`.
fn set_folder_meta(root: &Path, dir: &Path, name: Option<&str>, seq: Option<usize>) -> Result<()> {
    if let Some(path) = folder_file(dir) {
        let text = fs::read_to_string(&path)?;
        let updated = bruno_files::set_meta(&path, &text, name, seq)?;
        if updated != text {
            replace_read(&path, &text, &updated)?;
        }
    } else {
        let format = Format::of(root);
        let path = dir.join(format!("folder.{}", format.extension()));
        let fallback = dir.file_name().unwrap_or_default().to_string_lossy();
        let name = name.unwrap_or(&fallback);
        write_new(&path, &new_folder_text(format, name, seq)?)?;
    }
    Ok(())
}

/// The kinds of request the New Request dialog can create.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RequestKind {
    #[default]
    Http,
    Graphql,
    Grpc,
    WebSocket,
}

/// Create a request in `dir`. A taken file name is numbered (`Users 1.bru`)
/// like Bruno's `writeFileUnique`; an existing file is never replaced.
pub fn create_request(
    root: &Path,
    dir: &Path,
    name: &str,
    filename: &str,
    kind: RequestKind,
    method: &str,
    url: &str,
) -> Result<PathBuf> {
    if let Some(error) = display_name_error(name) {
        bail!(error);
    }
    if let Some(error) = filename_error(filename, false, dir == root) {
        bail!(error);
    }
    if matches!(kind, RequestKind::Grpc | RequestKind::WebSocket) {
        return create_protocol_request(root, dir, name.trim(), filename, kind, url);
    }
    let mut request = Request {
        name: name.trim().to_owned(),
        method: method.to_owned(),
        url: url.to_owned(),
        auth_type: "inherit".into(),
        ..Default::default()
    };
    if kind == RequestKind::Graphql {
        request.body_type = "graphql".into();
        request.method = "POST".into();
    }
    create_request_from(root, dir, filename, request)
}

/// A gRPC or WebSocket request file (`newGrpcRequest`, `newWsRequest`),
/// numbered like the others when the name is taken, placed last.
fn create_protocol_request(
    root: &Path,
    dir: &Path,
    name: &str,
    filename: &str,
    kind: RequestKind,
    url: &str,
) -> Result<PathBuf> {
    let base = filename.trim();
    let extension = Format::of(root).extension();
    guard(root, &dir.join(suffixed(base, extension, 0)))?;
    let (items, _) = sibling_counts(root, dir);
    for candidate in candidates(base, extension) {
        let path = dir.join(candidate);
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        let created = if kind == RequestKind::Grpc {
            crate::grpc::create_request_file(&path, name, url)
        } else {
            crate::ws::create_request_file(&path, name, url)
        };
        match created {
            Ok(()) => {
                let text = fs::read_to_string(&path)?;
                let updated = bruno_files::set_meta(&path, &text, None, Some(items + 1))?;
                if updated != text {
                    replace_read(&path, &text, &updated)?;
                }
                return Ok(path);
            }
            Err(_) if fs::symlink_metadata(&path).is_ok() => continue,
            Err(error) => return Err(error),
        }
    }
    Err(too_many(base))
}

/// Create a request file holding `request` (New Request › From cURL);
/// its name is the request's.
pub fn create_request_from(
    root: &Path,
    dir: &Path,
    filename: &str,
    request: Request,
) -> Result<PathBuf> {
    if let Some(error) = display_name_error(&request.name) {
        bail!(error);
    }
    if let Some(error) = filename_error(filename, false, dir == root) {
        bail!(error);
    }
    let base = filename.trim();
    let extension = Format::of(root).extension();
    guard(root, &dir.join(suffixed(base, extension, 0)))?;
    let (items, _) = sibling_counts(root, dir);
    for candidate in candidates(base, extension) {
        let path = dir.join(candidate);
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        match Document::create_in_sequence(&path, request.clone(), items + 1) {
            Ok(_) => return Ok(path),
            // Another process took the name in between: try the next one.
            Err(_) if fs::symlink_metadata(&path).is_ok() => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(too_many(base))
}

/// Create a folder in `parent`, with its folder file. A taken directory name
/// is numbered like Bruno's `mkdirUnique`.
pub fn create_folder(root: &Path, parent: &Path, name: &str, dirname: &str) -> Result<PathBuf> {
    if let Some(error) = display_name_error(name) {
        bail!(error);
    }
    let dirname = sanitize_name(dirname.trim());
    if let Some(error) = new_folder_error(&dirname, parent == root) {
        bail!(error);
    }
    guard(root, &parent.join(&dirname))?;
    let (items, _) = sibling_counts(root, parent);
    let path = mkdir_unique(parent, &dirname)?;
    if let Err(error) = set_folder_meta(root, &path, Some(name.trim()), Some(items + 1)) {
        let _ = fs::remove_dir_all(&path);
        return Err(error);
    }
    Ok(path)
}

fn copy_tree(from: &Path, to: &Path, depth: usize) -> Result<()> {
    if depth > 64 {
        bail!("Folder exceeds 64 levels");
    }
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        if kind.is_symlink() || ignored(&name.to_string_lossy()) {
            continue;
        }
        let source = entry.path();
        let target = to.join(&name);
        if kind.is_dir() {
            fs::create_dir(&target)?;
            copy_tree(&source, &target, depth + 1)?;
        } else if kind.is_file()
            && (crate::workspace::is_request(&source)
                || FOLDER_FILES.contains(&name.to_string_lossy().as_ref()))
        {
            write_new(&target, &fs::read_to_string(&source)?)?;
        }
    }
    Ok(())
}

/// How a copy's file name is chosen. Either way a taken name is numbered
/// (` 1`, ` 2` …), like Bruno, and nothing is replaced.
pub enum Target<'a> {
    /// The file name the user typed.
    Exact(&'a str),
    /// The sanitized display name.
    Unique,
}

/// Copy a request or folder into `dir` with display `name`. Folders are
/// copied recursively. The copy goes last in its folder.
pub fn copy_item(
    root: &Path,
    source: &Path,
    dir: &Path,
    name: &str,
    target: Target,
) -> Result<PathBuf> {
    copy_item_with(root, source, dir, name, target, None)
}

/// Like [`copy_item`]. For a request, `draft` is the file text to copy in
/// place of the saved file, such as a tab's unsaved edits, as Bruno clones
/// an item's draft.
pub fn copy_item_with(
    root: &Path,
    source: &Path,
    dir: &Path,
    name: &str,
    target: Target,
    draft: Option<&str>,
) -> Result<PathBuf> {
    if let Some(error) = display_name_error(name) {
        bail!(error);
    }
    let meta = existing_item(root, source)?;
    guard(root, &dir.join("item"))?;
    let directory = meta.is_dir();
    if directory {
        let dir_canonical = bruno_files::paths::canonical(dir)?;
        if bruno_files::paths::within(&dir_canonical, &bruno_files::paths::canonical(source)?) {
            bail!("Cannot paste a folder into itself");
        }
    }
    let extension = if directory {
        String::new()
    } else {
        source
            .extension()
            .and_then(|e| e.to_str())
            .context("Request file has no extension")?
            .to_owned()
    };
    let (items, requests) = sibling_counts(root, dir);
    let base = match target {
        Target::Exact(filename) => filename.trim().to_owned(),
        Target::Unique => sanitize_name(name),
    };
    if let Some(error) = filename_error(&base, directory, dir == root) {
        bail!(error);
    }
    if directory {
        let path = mkdir_unique(dir, &base)?;
        let result = copy_tree(source, &path, 0)
            .and_then(|()| set_folder_meta(root, &path, Some(name.trim()), Some(items + 1)));
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&path);
            return Err(error);
        }
        Ok(path)
    } else {
        let text = match draft {
            Some(text) => text.to_owned(),
            None => fs::read_to_string(source)?,
        };
        let text = bruno_files::set_meta(source, &text, Some(name.trim()), Some(requests + 1))?;
        write_unique(dir, &base, &extension, &text)
    }
}

/// The new path of `path` after a rename. Keeps the extension of requests.
pub fn renamed_path(path: &Path, directory: bool, filename: &str) -> PathBuf {
    let name = if directory {
        filename.trim().to_owned()
    } else {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("bru");
        format!("{}.{extension}", filename.trim())
    };
    path.with_file_name(name)
}

/// Rename an item's display name and, when `filename` is given, its file or
/// folder on disk. A file name another item has is numbered, like Bruno's
/// `getUniqueRenamePath`. Returns the item's (possibly new) path.
pub fn rename_item(
    root: &Path,
    path: &Path,
    name: &str,
    filename: Option<&str>,
) -> Result<PathBuf> {
    if let Some(error) = display_name_error(name) {
        bail!(error);
    }
    let name = name.trim();
    let meta = existing_item(root, path)?;
    let directory = meta.is_dir();
    let parent = path.parent().context("No parent folder")?;
    let target = match filename {
        Some(filename) => {
            if let Some(error) = filename_error(filename, directory, parent == root) {
                bail!(error);
            }
            let desired = renamed_path(path, directory, filename);
            guard(root, &desired)?;
            unique_rename_path(path, &desired, directory)?
        }
        None => path.to_owned(),
    };
    let moving = target != path;
    if directory {
        if !moving {
            set_folder_meta(root, path, Some(name), None)?;
            return Ok(target);
        }
        // Move the folder first so that a failed rename changes nothing.
        fs::rename(path, &target)?;
        if let Err(error) = set_folder_meta(root, &target, Some(name), None) {
            let _ = fs::rename(&target, path);
            return Err(error);
        }
        return Ok(target);
    }
    let text = fs::read_to_string(path)?;
    let updated = bruno_files::set_meta(path, &text, Some(name), None)?;
    if !moving {
        if updated != text {
            replace(path, &updated)?;
        }
        return Ok(target);
    }
    if same_file(path, &target) {
        replace(path, &updated)?;
        fs::rename(path, &target)?;
    } else {
        write_new(&target, &updated)?;
        if let Err(error) = fs::remove_file(path) {
            let _ = fs::remove_file(&target);
            return Err(error.into());
        }
    }
    Ok(target)
}

struct Sibling {
    path: PathBuf,
    directory: bool,
    name: String,
    seq: Option<usize>,
}

/// The folders and requests directly inside `dir`, in file name order,
/// without what `ignore` names.
fn siblings(root: &Path, dir: &Path, ignore: &[String]) -> Vec<Sibling> {
    sibling_entries(root, dir, ignore)
        .into_iter()
        .map(|(path, directory)| {
            let (name, seq) = crate::workspace::item_order(&path, directory);
            Sibling {
                path,
                directory,
                name,
                seq,
            }
        })
        .collect()
}

/// Order items like `sortByNameThenSequence` in `@usebruno/common`: sort by
/// name, then put each sequenced item into its one-based slot among the
/// unsequenced ones. Items sharing a sequence share a slot.
fn sort_by_name_then_sequence<T>(
    items: Vec<T>,
    key: impl Fn(&T) -> (&str, Option<usize>),
) -> Vec<T> {
    let mut items = items;
    items.sort_by(|a, b| {
        let (a, b) = (key(a).0, key(b).0);
        if a.is_empty() || b.is_empty() {
            std::cmp::Ordering::Equal
        } else {
            a.to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| a.cmp(b))
        }
    });
    let (mut sequenced, plain): (Vec<T>, Vec<T>) =
        items.into_iter().partition(|i| key(i).1.is_some());
    sequenced.sort_by_key(|i| key(i).1);
    let mut slots: Vec<Vec<T>> = plain.into_iter().map(|i| vec![i]).collect();
    for item in sequenced {
        let seq = key(&item).1.unwrap_or(1);
        let position = seq - 1;
        match slots.get_mut(position) {
            Some(slot) if key(&slot[0]).1 == Some(seq) => slot.push(item),
            _ => slots.insert(position.min(slots.len()), vec![item]),
        }
    }
    slots.into_iter().flatten().collect()
}

/// Number the folders and requests in `dir` 1, 2, 3 … in their sidebar
/// order, like Bruno does after a delete. Only changed files are written;
/// folders on `ignore` (the collection's ignore list) are left alone.
fn resequence(root: &Path, dir: &Path, ignore: &[String]) -> Result<()> {
    let ordered = sort_by_name_then_sequence(siblings(root, dir, ignore), |s| (&s.name, s.seq));
    for (index, item) in ordered.iter().enumerate() {
        write_seq(root, item, index + 1)?;
    }
    Ok(())
}

/// Bruno's generateUniqueRequestName for `base` in `dir`: `base` when no
/// request file there is named `base` or `base<N>`, else `base` followed by
/// one more than the highest such N (`Untitled`, `Untitled1`, …).
pub fn unique_request_name(dir: &Path, base: &str) -> String {
    let mut highest: Option<u64> = None;
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|k| k.is_dir()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let name = name.trim_matches(js_space);
        let lower = name.to_ascii_lowercase();
        let stem = [".bru", ".yml", ".yaml"]
            .iter()
            .find(|ext| lower.ends_with(*ext))
            .map(|ext| &name[..name.len() - ext.len()]);
        let Some(rest) = stem.and_then(|stem| stem.strip_prefix(base)) else {
            continue;
        };
        let number = if rest.is_empty() {
            Some(0)
        } else if rest.bytes().all(|b| b.is_ascii_digit()) {
            rest.parse::<u64>().ok()
        } else {
            None
        };
        if let Some(number) = number {
            highest = Some(highest.map_or(number, |h| h.max(number)));
        }
    }
    match highest {
        None => base.to_owned(),
        Some(n) => format!("{base}{}", n + 1),
    }
}

/// Where a dragged sidebar item lands on its target row (Bruno's
/// determineCollectionItemDrop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Above,
    Below,
    Inside,
}

impl Drop {
    /// The drop a pointer at `y` makes on a row spanning `top..top+height`:
    /// a folder's upper 30% is above, its lower 30% below and the rest
    /// inside; a request's upper half is above, the rest below.
    pub fn at(directory: bool, top: f32, height: f32, y: f32) -> Self {
        let offset = y - top;
        if directory {
            if offset < height * 0.3 {
                Self::Above
            } else if offset > height * 0.7 {
                Self::Below
            } else {
                Self::Inside
            }
        } else if offset < height * 0.5 {
            Self::Above
        } else {
            Self::Below
        }
    }
}

/// The folder a dropped item goes into: the target folder (or the
/// collection) for Inside, else the target's own folder. `None` when a
/// request is the target of an Inside drop.
pub fn drop_dir(target: &Path, target_is_dir: bool, drop: Drop) -> Option<PathBuf> {
    match drop {
        Drop::Inside if target_is_dir => Some(target.to_owned()),
        Drop::Inside => None,
        Drop::Above | Drop::Below => target.parent().map(Path::to_owned),
    }
}

/// Bruno's canCollectionItemBeDropped within one collection: not onto
/// itself, not into a request, and not into itself or anything inside it.
pub fn can_drop(dragged: &Path, target: &Path, target_is_dir: bool, drop: Drop) -> bool {
    dragged != target
        && drop_dir(target, target_is_dir, drop).is_some()
        && !target.starts_with(dragged)
}

/// Move a request or folder into `dir` of the same collection, keeping its
/// file or folder name; a taken name is numbered (` 1`, ` 2` …) like
/// Bruno's getUniqueTargetPath. A request's bytes are copied through the
/// atomic writer and the old file removed; a folder is renamed. Returns
/// the item's new path (the same path when it already is in `dir`).
pub fn move_into(root: &Path, source: &Path, dir: &Path) -> Result<PathBuf> {
    let meta = existing_item(root, source)?;
    guard(root, &dir.join("item"))?;
    let dir_meta = fs::symlink_metadata(dir)
        .with_context(|| format!("Target directory: {} does not exist", dir.display()))?;
    if !dir_meta.is_dir() {
        bail!("Target directory: {} does not exist", dir.display());
    }
    let parent = source.parent().context("No parent folder")?;
    if same_file(parent, dir) {
        return Ok(source.to_owned());
    }
    let directory = meta.is_dir();
    if directory
        && bruno_files::paths::within(
            &bruno_files::paths::canonical(dir)?,
            &bruno_files::paths::canonical(source)?,
        )
    {
        bail!("Cannot move a folder into itself");
    }
    let name = source.file_name().context("Path has no name")?;
    if directory {
        let target = unique_rename_path(source, &dir.join(name), true)?;
        // Never over an existing (empty) folder that appeared meanwhile.
        crate::wsops::rename_noreplace(source, &target)?;
        return Ok(target);
    }
    if !crate::workspace::is_request(source) {
        bail!("path: {} is not a valid request file", source.display());
    }
    let bytes = fs::read(source)?;
    let desired = dir.join(name);
    let stem = desired
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let extension = desired
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_owned();
    for candidate in candidates(&stem, &extension) {
        let target = dir.join(candidate);
        match bruno_files::atomic::write_new(&target, &bytes, Access::Shared).map_err(into_io) {
            Ok(()) => {
                if let Err(error) = fs::remove_file(source) {
                    let _ = fs::remove_file(&target);
                    return Err(error.into());
                }
                return Ok(target);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("Could not create {}", target.display()))
            }
        }
    }
    Err(too_many(&stem))
}

/// Write `seq` into a sibling's file when it differs.
fn write_seq(root: &Path, item: &Sibling, seq: usize) -> Result<()> {
    if item.seq == Some(seq) {
        return Ok(());
    }
    if item.directory {
        set_folder_meta(root, &item.path, None, Some(seq))
    } else {
        let text = fs::read_to_string(&item.path)?;
        let updated = bruno_files::set_meta(&item.path, &text, None, Some(seq))?;
        if updated != text {
            replace_read(&item.path, &text, &updated)?;
        }
        Ok(())
    }
}

/// Put `dragged` right above (or below) `target` in `dir`, both direct
/// children of it, and number the folder's items 1, 2, 3 … in that order,
/// like Bruno's getReorderedItemsInTargetDirectory: every item, the
/// dragged one included, is ordered by sortByNameThenSequence, then the
/// dragged one moves next to the target. A dragged item that just came
/// from another folder takes the target's seq for that ordering, as
/// Bruno's handleMoveToNewLocation gives it. Only changed files are
/// written. Nothing happens when either is not in `dir`.
fn place(
    root: &Path,
    dir: &Path,
    ignore: &[String],
    dragged: &Path,
    target: &Path,
    below: bool,
    arrived: bool,
) -> Result<()> {
    guard(root, &dir.join("item"))?;
    let all = siblings(root, dir, ignore);
    let Some(target_seq) = all.iter().find(|s| s.path == target).map(|s| s.seq) else {
        return Ok(());
    };
    if !all.iter().any(|s| s.path == dragged) {
        return Ok(());
    }
    // The seq each item is ordered by (the dragged one's may differ from
    // its file's).
    let keyed: Vec<(Option<usize>, Sibling)> = all
        .into_iter()
        .map(|s| {
            let seq = if arrived && s.path == dragged {
                target_seq
            } else {
                s.seq
            };
            (seq, s)
        })
        .collect();
    let mut ordered = sort_by_name_then_sequence(keyed, |(seq, s)| (&s.name, *seq));
    let (Some(target_index), Some(dragged_index)) = (
        ordered.iter().position(|(_, s)| s.path == target),
        ordered.iter().position(|(_, s)| s.path == dragged),
    ) else {
        return Ok(());
    };
    let mut new_index = if below {
        target_index + 1
    } else {
        target_index
    };
    if dragged_index < new_index {
        new_index -= 1;
    }
    let item = ordered.remove(dragged_index);
    ordered.insert(new_index, item);
    for (index, (_, item)) in ordered.iter().enumerate() {
        write_seq(root, item, index + 1)?;
    }
    Ok(())
}

/// Bruno's handleMultipleCollectionItemsDrop within one collection: move
/// each dragged item (in sidebar order) into the drop's folder, renumber
/// the folders they left, and for Above / Below put them next to the
/// target in turn. Returns each move made (old path, new path); the
/// error, if any, comes with the moves made before it.
pub fn drop_items(
    root: &Path,
    items: &[PathBuf],
    target: &Path,
    target_is_dir: bool,
    drop: Drop,
) -> (Vec<(PathBuf, PathBuf)>, Result<()>) {
    let mut moves = Vec::new();
    let result = (|| -> Result<()> {
        let Some(dir) = drop_dir(target, target_is_dir, drop) else {
            return Ok(());
        };
        // Read once: folders on the ignore list are not renumbered.
        let ignore = crate::collconfig::ignore_list(root);
        let mut current = target.to_owned();
        for path in items {
            if !can_drop(path, target, target_is_dir, drop) {
                continue;
            }
            let parent = path.parent().context("No parent folder")?.to_owned();
            if drop == Drop::Inside && same_file(&parent, &dir) {
                continue;
            }
            let moved = move_into(root, path, &dir)?;
            let arrived = moved != *path;
            if arrived {
                moves.push((path.clone(), moved.clone()));
                resequence(root, &parent, &ignore)?;
            }
            if drop != Drop::Inside {
                let below = drop == Drop::Below;
                place(root, &dir, &ignore, &moved, &current, below, arrived)?;
                if drop == Drop::Below {
                    current = moved;
                }
            }
        }
        Ok(())
    })();
    (moves, result)
}

/// [`delete_item_with`] with the collection's ignore list read here.
#[cfg(test)]
pub fn delete_item(root: &Path, path: &Path) -> Result<()> {
    delete_item_with(root, path, &crate::collconfig::ignore_list(root))
}

/// Delete a request file or a folder with everything in it, then renumber
/// the items left in its folder, leaving out what `ignore` (the
/// collection's ignore list, read once per job) names.
pub fn delete_item_with(root: &Path, path: &Path, ignore: &[String]) -> Result<()> {
    let meta = existing_item(root, path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        if !crate::workspace::is_request(path) {
            bail!("path: {} is not a valid request file", path.display());
        }
        fs::remove_file(path)?;
    }
    let parent = path.parent().context("No parent folder")?;
    resequence(root, parent, ignore)
        .context("The item was deleted, but the remaining items could not be renumbered")
}

/// Rename the collection: `name` in bruno.json, or `info.name` in
/// opencollection.yml. The name is trimmed.
pub fn rename_collection(root: &Path, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        bail!("name is required");
    }
    if name.contains(['\n', '\r']) {
        bail!("name must be a single line");
    }
    for file in ["opencollection.yml", "opencollection.yaml"] {
        let path = root.join(file);
        if path.is_file() {
            let text = fs::read_to_string(&path)?;
            let original: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
            if !original.is_mapping() {
                bail!("{file} is not a YAML mapping");
            }
            // The collection info block has the same shape as a request's.
            let updated = bruno_files::set_meta(&path, &text, Some(name), None)?;
            replace_read(&path, &text, &updated)?;
            return Ok(());
        }
    }
    let path = root.join("bruno.json");
    let text = fs::read_to_string(&path).context("Could not read bruno.json")?;
    let mut config: serde_json::Value = serde_json::from_str(&text)?;
    let object = config
        .as_object_mut()
        .context("bruno.json is not a JSON object")?;
    object.insert("name".into(), name.into());
    let mut output = serde_json::to_string_pretty(&config)?;
    if text.ends_with('\n') {
        output.push('\n');
    }
    replace_read(&path, &text, &output)
}

/// The platform's label for showing an item in the file manager.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Reveal in Finder"
    } else if cfg!(windows) {
        "Reveal in File Explorer"
    } else {
        "Reveal in File Manager"
    }
}

/// Show `path` in the system file manager.
pub fn reveal(path: &Path) -> Result<()> {
    use std::process::Command;
    if !path.exists() {
        bail!("path: {} does not exist", path.display());
    }
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("explorer");
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path);
        c.arg(arg);
        c
    } else {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().context("No parent folder")?
        };
        let mut c = Command::new("xdg-open");
        c.arg(dir);
        c
    };
    let mut child = command.spawn().context("Error opening the folder")?;
    // Reap the launcher so that it does not linger as a zombie process.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(format: Format) -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        match format {
            Format::Bru => fs::write(
                dir.path().join("bruno.json"),
                "{\n  \"version\": \"1\",\n  \"name\": \"API\",\n  \"type\": \"collection\"\n}\n",
            )?,
            Format::Yml => fs::write(
                dir.path().join("opencollection.yml"),
                "opencollection: 1.0.0\ninfo:\n  name: API\n",
            )?,
        }
        Ok(dir)
    }

    #[test]
    fn names_follow_bruno_rules() {
        assert_eq!(sanitize_name(" -a/b:c?. "), "a-b-c-");
        assert_eq!(sanitize_name("My Request"), "My Request");
        assert!(name_error("ok name").is_none());
        assert!(name_error("").is_some());
        assert!(name_error("CON").is_some());
        assert!(name_error("com1").is_some());
        assert!(name_error("a/b").unwrap().contains("'/'"));
        assert!(name_error("..").is_some());
        assert!(name_error("x.").is_some());
        assert!(name_error("-x").is_some());
        assert!(filename_error("folder", false, false).is_some());
        assert!(filename_error("folder", true, false).is_some());
        assert!(new_folder_error("folder", false).is_none());
        assert!(filename_error("environments", true, true).is_some());
        assert!(filename_error("environments", true, false).is_none());
        assert!(new_folder_error("old environments", true).is_some());
        assert!(new_folder_error("old environments", false).is_none());
    }

    #[test]
    fn copy_names_skip_taken_slots() {
        let existing = vec!["Login".to_owned(), "Login copy".to_owned()];
        assert_eq!(next_copy_name("Login", &existing), "Login copy 2");
        assert_eq!(next_copy_name("Login copy", &existing), "Login copy 2");
        assert_eq!(next_copy_name("Login copy 3", &[]), "Login copy");
        assert_eq!(next_copy_name("copy", &[]), "copy copy");
        assert_eq!(strip_copy_suffix("A copy copy 2"), "A");
    }

    #[test]
    fn create_clone_rename_and_delete_requests() -> Result<()> {
        for format in [Format::Bru, Format::Yml] {
            let tmp = collection(format)?;
            let root = &tmp.path().canonicalize()?;
            let ext = format.extension();
            let first = create_request(
                root,
                root,
                "List users",
                "List users",
                RequestKind::Http,
                "GET",
                "https://x",
            )?;
            assert_eq!(first, root.join(format!("List users.{ext}")));
            let again = create_request(
                root,
                root,
                "Again",
                "List users",
                RequestKind::Http,
                "GET",
                "",
            )?;
            assert_eq!(again, root.join(format!("List users 1.{ext}")));
            assert_eq!(Document::open(&first)?.request.name, "List users");
            delete_item(root, &again)?;
            assert!(
                create_request(root, root, "Bad", "../evil", RequestKind::Http, "GET", "").is_err()
            );
            let doc = Document::open(&first)?;
            assert_eq!(doc.request.name, "List users");
            let gql = create_request(root, root, "Q", "q", RequestKind::Graphql, "GET", "")?;
            assert_eq!(Document::open(&gql)?.request.body_type, "graphql");

            let clone = copy_item(root, &first, root, "List users copy", Target::Unique)?;
            assert_eq!(clone, root.join(format!("List users copy.{ext}")));
            let doc = Document::open(&clone)?;
            assert_eq!(doc.request.name, "List users copy");
            assert_eq!(doc.request.url, "https://x");
            let second = copy_item(root, &first, root, "List users copy", Target::Unique)?;
            assert_eq!(second, root.join(format!("List users copy 1.{ext}")));
            let exact = copy_item(root, &first, root, "X", Target::Exact("List users"))?;
            assert_eq!(exact, root.join(format!("List users 1.{ext}")));
            delete_item(root, &exact)?;

            let renamed = rename_item(root, &clone, "Users", Some("users"))?;
            assert_eq!(renamed, root.join(format!("users.{ext}")));
            assert!(!clone.exists());
            assert_eq!(Document::open(&renamed)?.request.name, "Users");
            let same = rename_item(root, &renamed, "Users 2", None)?;
            assert_eq!(same, renamed);
            assert_eq!(Document::open(&renamed)?.request.name, "Users 2");
            let taken = rename_item(root, &renamed, "X", Some("List users"))?;
            assert_eq!(taken, root.join(format!("List users 1.{ext}")));
            assert_eq!(Document::open(&first)?.request.name, "List users");
            let renamed = taken;

            delete_item(root, &renamed)?;
            assert!(!renamed.exists());
            assert!(delete_item(root, root).is_err());
            assert!(delete_item(root, &root.join("bruno.json")).is_err());
        }
        Ok(())
    }

    #[test]
    fn folders_are_created_cloned_pasted_and_renamed() -> Result<()> {
        for format in [Format::Bru, Format::Yml] {
            let tmp = collection(format)?;
            let root = &tmp.path().canonicalize()?;
            let ext = format.extension();
            assert!(create_folder(root, root, "Env", "environments").is_err());
            let users = create_folder(root, root, "Users", "users")?;
            let meta = users.join(format!("folder.{ext}"));
            assert!(meta.is_file());
            let again = create_folder(root, root, "Users", "users")?;
            assert_eq!(again, root.join("users 1"));
            delete_item(root, &again)?;
            let nested = create_folder(root, &users, "Admin", "admin")?;
            create_request(
                root,
                &nested,
                "Get",
                "get",
                RequestKind::Http,
                "GET",
                "https://x",
            )?;

            let tree = crate::workspace::Tree::scan(root)?;
            let titles: Vec<_> = tree.rows.iter().map(|r| r.title.as_str()).collect();
            assert_eq!(titles, ["Users", "Admin", "Get"]);

            let copy = copy_item(root, &users, root, "Users copy", Target::Unique)?;
            assert!(copy.join("admin").join(format!("get.{ext}")).is_file());
            let tree = crate::workspace::Tree::scan(root)?;
            let row = tree.rows.iter().find(|r| r.path == copy).unwrap();
            assert_eq!(row.title, "Users copy");
            assert!(copy_item(root, &users, &nested, "Loop", Target::Unique).is_err());

            let pasted = copy_item(
                root,
                &users.join("admin").join(format!("get.{ext}")),
                &copy,
                "Get copy",
                Target::Unique,
            )?;
            assert_eq!(pasted.parent(), Some(copy.as_path()));

            let moved = rename_item(root, &copy, "Team", Some("team"))?;
            assert!(moved.join("admin").is_dir() && !copy.exists());
            let tree = crate::workspace::Tree::scan(root)?;
            assert!(tree
                .rows
                .iter()
                .any(|r| r.path == moved && r.title == "Team"));
            delete_item(root, &moved)?;
            assert!(!moved.exists());
        }
        Ok(())
    }

    #[test]
    fn long_bases_are_shortened_like_truncate_base_for_suffix() {
        assert_eq!(truncate_base("short", "bru"), "short");
        assert_eq!(js_len(truncate_base(&"a".repeat(300), "bru")), 247);
        assert_eq!(js_len(truncate_base(&"a".repeat(300), "")), 251);
        // A character outside the BMP counts as two units and is never split.
        let emoji = "😀".repeat(200);
        let cut = truncate_base(&emoji, "yml");
        assert_eq!(js_len(cut), 246);
        assert!(cut.chars().all(|c| c == '😀'));
    }

    #[test]
    fn sequence_slots_follow_common_sort_by_name_then_sequence() {
        let order = |items: Vec<(&'static str, Option<usize>)>| -> Vec<&'static str> {
            sort_by_name_then_sequence(items, |i| (i.0, i.1))
                .into_iter()
                .map(|i| i.0)
                .collect()
        };
        assert_eq!(order(vec![("C", Some(3)), ("A", Some(1))]), ["A", "C"]);
        assert_eq!(
            order(vec![("b", None), ("a", None), ("z", Some(1))]),
            ["z", "a", "b"]
        );
        // Items sharing a sequence share a slot, in name order.
        assert_eq!(
            order(vec![("y", Some(1)), ("x", Some(1)), ("w", None)]),
            ["x", "y", "w"]
        );
        assert_eq!(order(vec![("far", Some(99)), ("n", None)]), ["n", "far"]);
    }

    #[test]
    fn delete_renumbers_remaining_folders_and_requests() -> Result<()> {
        for format in [Format::Bru, Format::Yml] {
            let tmp = collection(format)?;
            let root = &tmp.path().canonicalize()?;
            let ext = format.extension();
            let users = create_folder(root, root, "Users", "users")?;
            let a = create_request(root, root, "A", "a", RequestKind::Http, "GET", "")?;
            let b = create_request(root, root, "B", "b", RequestKind::Http, "GET", "")?;
            let c = create_request(root, root, "C", "c", RequestKind::Http, "GET", "")?;
            let titles = |root: &Path| -> Result<Vec<String>> {
                Ok(crate::workspace::Tree::scan(root)?
                    .rows
                    .into_iter()
                    .map(|r| r.title)
                    .collect())
            };
            assert_eq!(titles(root)?, ["Users", "A", "B", "C"]);
            delete_item(root, &a)?;
            assert_eq!(titles(root)?, ["Users", "B", "C"]);
            let seq = |path: &Path| crate::workspace::item_order(path, path.is_dir()).1;
            assert_eq!(seq(&users), Some(1));
            assert_eq!(seq(&b), Some(2));
            assert_eq!(seq(&c), Some(3));
            delete_item(root, &users)?;
            assert_eq!((seq(&b), seq(&c)), (Some(1), Some(2)));
            // A folder without a folder file gets one carrying its sequence.
            let plain = root.join("plain");
            fs::create_dir(&plain)?;
            create_request(root, &plain, "P", "p", RequestKind::Http, "GET", "")?;
            delete_item(root, &b)?;
            assert!(plain.join(format!("folder.{ext}")).is_file());
            assert_eq!(titles(root)?, ["plain", "P", "C"]);
        }
        Ok(())
    }

    #[test]
    fn clone_with_draft_copies_unsaved_edits() -> Result<()> {
        let tmp = collection(Format::Bru)?;
        let root = &tmp.path().canonicalize()?;
        let source = create_request(
            root,
            root,
            "A",
            "a",
            RequestKind::Http,
            "GET",
            "https://saved",
        )?;
        let mut doc = Document::open(&source)?;
        doc.request.url = "https://edited".into();
        let draft = doc.render()?;
        let copy = copy_item_with(root, &source, root, "A copy", Target::Unique, Some(&draft))?;
        let copied = Document::open(&copy)?.request;
        assert_eq!(copied.url, "https://edited");
        assert_eq!(copied.name, "A copy");
        assert_eq!(Document::open(&source)?.request.url, "https://saved");
        Ok(())
    }

    #[test]
    fn folder_rename_moves_the_directory_before_writing_its_name() -> Result<()> {
        let tmp = collection(Format::Bru)?;
        let root = &tmp.path().canonicalize()?;
        let team = create_folder(root, root, "Team", "team")?;
        let moved = rename_item(root, &team, "Crew", Some("crew"))?;
        assert!(!team.exists());
        assert_eq!(crate::workspace::item_order(&moved, true).0, "Crew");
        Ok(())
    }

    #[test]
    fn collection_rename_trims_and_rejects_blank_names() -> Result<()> {
        let tmp = collection(Format::Bru)?;
        assert!(rename_collection(tmp.path(), " \t ").is_err());
        rename_collection(tmp.path(), "  Service ")?;
        assert_eq!(crate::workspace::Tree::scan(tmp.path())?.title, "Service");
        Ok(())
    }

    #[test]
    fn collection_rename_keeps_other_settings() -> Result<()> {
        let tmp = collection(Format::Bru)?;
        rename_collection(tmp.path(), "Service")?;
        let text = fs::read_to_string(tmp.path().join("bruno.json"))?;
        let value: serde_json::Value = serde_json::from_str(&text)?;
        assert_eq!(value["name"], "Service");
        assert_eq!(value["type"], "collection");
        assert_eq!(crate::workspace::Tree::scan(tmp.path())?.title, "Service");

        let tmp = collection(Format::Yml)?;
        rename_collection(tmp.path(), "Service: v2")?;
        assert_eq!(
            crate::workspace::Tree::scan(tmp.path())?.title,
            "Service: v2"
        );
        assert!(rename_collection(tmp.path(), "").is_err());
        Ok(())
    }
}

#[cfg(test)]
#[path = "fsops_qa_tests.rs"]
mod qa_tests;
