//! B15c: Bruno's folder search for the Open collection modal's Choose
//! folder page (`services/collection-search/find-in-folders.js`, `walk.js`,
//! `importable-files.js`) and what the page does with the result
//! (`open-collection-modal/folder-results.js`).
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Bruno's MAX_FOLDERS: a search reads at most this many folders.
pub const MAX_FOLDERS: usize = 50_000;
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const SNIFF_BYTES: usize = 64 * 1024;
const MAX_ZIP_BYTES: u64 = 20 * 1024 * 1024;
const CONFIG_FILES: [&str; 2] = ["opencollection.yml", "bruno.json"];
const PRUNED: [&str; 14] = [
    "node_modules",
    "bower_components",
    "venv",
    "__pycache__",
    "dist",
    "build",
    "target",
    "out",
    "Library",
    "AppData",
    "$Recycle.Bin",
    "System Volume Information",
    "Applications",
    "CMakeFiles",
];
const PRUNED_SUFFIXES: [&str; 3] = [".app", ".framework", ".xcodeproj"];
const LINUX_ROOT_SYSTEM: [&str; 3] = ["proc", "sys", "dev"];

/// Bruno's COLLECTION_FOLDER_HINT.
pub const COLLECTION_FOLDER_HINT: &str =
    "A collection folder has a bruno.json or opencollection.yml at its top level.";
const STOPPED_EARLY_TEXT: &str =
    "Bruno stopped searching after too many folders, so some collections may be missing.";

/// Bruno's `toPathKey`: the real path, lower-cased on Windows.
pub fn path_key(path: &Path) -> String {
    let real = crate::workspaces::canonical(path);
    let text = real.to_string_lossy().into_owned();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

fn same_or_inside(parent: &str, child: &str) -> bool {
    let sep = std::path::MAIN_SEPARATOR;
    child == parent
        || child.starts_with(&if parent.ends_with(sep) {
            parent.to_owned()
        } else {
            format!("{parent}{sep}")
        })
}

/// Bruno's `isPrunedFolderName`: folders a search does not go into.
pub fn pruned(name: &str, parent_is_root: bool) -> bool {
    name.starts_with('.')
        || PRUNED.contains(&name)
        || PRUNED_SUFFIXES.iter().any(|s| name.ends_with(s))
        || (cfg!(target_os = "linux") && parent_is_root && LINUX_ROOT_SYSTEM.contains(&name))
}

/// A picked folder's state (Bruno's folder statuses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Collection,
    BrokenCollection,
    Workspace,
    Folder,
    NotFound,
    NoAccess,
    NotAFolder,
    Unreadable,
}

impl Status {
    fn problem(self, name: &str) -> Option<String> {
        Some(match self {
            Self::NotFound => format!("{name} doesn’t exist anymore."),
            Self::NoAccess => format!("Bruno can’t read {name}. Check its permissions."),
            Self::NotAFolder => format!("{name} isn’t a folder."),
            Self::Unreadable => format!("Bruno couldn’t read {name}."),
            Self::BrokenCollection => format!(
                "Bruno can’t open {name} because its config can’t be read. Check its bruno.json or opencollection.yml."
            ),
            _ => return None,
        })
    }
    fn unreadable(self) -> bool {
        matches!(self, Self::NotFound | Self::NoAccess | Self::Unreadable)
    }
}

/// An export file found in a picked folder (`findImportableFiles`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Importable {
    pub path: PathBuf,
    pub name: String,
    pub format: &'static str,
}

/// One picked folder's summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    pub status: Status,
    pub collections: Vec<PathBuf>,
    pub importable: Vec<Importable>,
}

/// What a search found (`findCollectionsInFolders`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub folders: Vec<Folder>,
    /// Openable collections and their names.
    pub collections: Vec<(PathBuf, String)>,
    pub broken: Vec<PathBuf>,
    pub unreadable: usize,
    pub stopped_early: bool,
}

struct Hit {
    path: PathBuf,
    key: String,
    link_key: Option<String>,
}

/// Folders a search leaves out beyond Bruno's pruned names: mount points
/// (network drives, FUSE and removable media), and for My computer cloud
/// sync folders, package caches and a depth limit.
#[derive(Clone, Debug, Default)]
pub struct Skips {
    /// Real-path keys (see [`path_key`]) of folders never entered.
    pub keys: HashSet<String>,
    /// Folder names never entered (My computer's package folders).
    pub names: Vec<&'static str>,
    /// Bruno's MAX_FOLDER_DEPTH: folders this many parts below the file
    /// system's root are not looked into.
    pub max_depth: Option<usize>,
}

impl Skips {
    /// The Choose folder search's skips (Bruno's getSkippedMountPoints).
    pub fn choose_folder() -> Self {
        let mounts = crate::mounts::read_table();
        Self {
            keys: crate::mounts::skipped_points(&mounts, false)
                .iter()
                .map(|p| key_of(Path::new(p)))
                .collect(),
            ..Self::default()
        }
    }

    fn skips(&self, name: &str, child_real: &Path) -> bool {
        let named = if cfg!(windows) {
            self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
        } else {
            self.names.contains(&name)
        };
        named || (!self.keys.is_empty() && self.keys.contains(&key_of(child_real)))
    }

    fn on_skipped(&self, key: &str) -> bool {
        self.keys.iter().any(|k| same_or_inside(k, key))
    }
}

struct Walker<'a> {
    cancel: &'a AtomicBool,
    skips: &'a Skips,
    /// Folders left unread because a level would have outgrown the
    /// folder budget.
    dropped: bool,
    max: usize,
    visited: HashSet<String>,
    hits: Vec<Hit>,
    count: usize,
    unreadable: usize,
    stopped_early: bool,
}

fn has_config(dir: &Path) -> bool {
    CONFIG_FILES.iter().any(|f| dir.join(f).is_file())
}

impl Walker<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Breadth first from `root`, like CollectionWalker.walk.
    fn walk(&mut self, root: &Path) {
        let Ok(real) = bruno_files::paths::canonical(root) else {
            self.unreadable += 1;
            return;
        };
        let mut level = self.visit(root.to_owned(), real, true);
        while !level.is_empty() && !self.stopped_early && !self.cancelled() {
            let mut next = Vec::new();
            for (path, real) in level {
                if self.stopped_early || self.cancelled() {
                    break;
                }
                next.extend(self.visit(path, real, false));
                // No more than the budget's remaining folders can ever be
                // read, so a level never grows past them.
                let room = self.max.saturating_sub(self.count);
                if next.len() > room {
                    next.truncate(room);
                    self.dropped = true;
                }
            }
            level = next;
        }
        if self.dropped && !self.cancelled() {
            self.stopped_early = true;
        }
    }

    fn visit(&mut self, path: PathBuf, real: PathBuf, root: bool) -> Vec<(PathBuf, PathBuf)> {
        let key = key_of(&real);
        if self.visited.contains(&key) {
            return vec![];
        }
        if !root && self.count >= self.max {
            self.stopped_early = true;
            return vec![];
        }
        self.visited.insert(key.clone());
        self.count += 1;
        let Ok(entries) = fs::read_dir(&path) else {
            self.unreadable += 1;
            return vec![];
        };
        let entries: Vec<fs::DirEntry> = entries.flatten().collect();
        let names: Vec<String> = entries
            .iter()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let config = entries.iter().zip(&names).any(|(e, n)| {
            CONFIG_FILES.contains(&n.as_str())
                && e.file_type().is_ok_and(|t| t.is_file() || t.is_symlink())
        });
        if config {
            let openable = match fs::symlink_metadata(&path) {
                Ok(m) if m.file_type().is_symlink() => real.clone(),
                _ => path.clone(),
            };
            self.hits.push(Hit {
                path: openable,
                key,
                link_key: None,
            });
            return vec![];
        }
        if self.skips.max_depth.is_some_and(|max| {
            real.components()
                .filter(|c| matches!(c, std::path::Component::Normal(_)))
                .count()
                >= max
        }) {
            return vec![];
        }
        let parent_is_root = real.parent().is_none();
        let room = self.max.saturating_sub(self.count);
        let mut subfolders = Vec::new();
        for (entry, name) in entries.iter().zip(&names) {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let child = path.join(name);
            let child_real = real.join(name);
            if (kind.is_dir() || kind.is_symlink()) && self.skips.skips(name, &child_real) {
                continue;
            }
            if kind.is_dir() && !pruned(name, parent_is_root) {
                if subfolders.len() < room {
                    subfolders.push((child, child_real));
                } else {
                    self.dropped = true;
                }
            } else if kind.is_dir() || kind.is_symlink() {
                self.add_if_collection(&child, &child_real, kind.is_symlink());
            }
        }
        subfolders
    }

    /// A pruned folder or a link that is itself a collection still counts
    /// (Bruno's addIfCollection).
    fn add_if_collection(&mut self, path: &Path, real: &Path, link: bool) {
        let target = if link {
            match bruno_files::paths::canonical(path) {
                Ok(t) => t,
                Err(_) => return,
            }
        } else {
            real.to_owned()
        };
        let key = key_of(&target);
        if (link && self.skips.on_skipped(&key))
            || !target.is_dir()
            || !has_config(path)
            || self.visited.contains(&key)
        {
            return;
        }
        self.visited.insert(key.clone());
        self.hits.push(if link {
            Hit {
                path: target,
                key,
                link_key: Some(key_of(real)),
            }
        } else {
            Hit {
                path: path.to_owned(),
                key,
                link_key: None,
            }
        });
    }
}

pub(crate) fn key_of(real: &Path) -> String {
    // One key for a path with or without Windows' verbatim prefix.
    let text = bruno_files::paths::key(real).to_string_lossy().into_owned();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// Bruno's `readCollectionConfig`: the collection's name, or the folder's
/// when its config cannot be read (then it is broken).
pub fn collection_config(root: &Path) -> (String, bool) {
    let folder = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for file in CONFIG_FILES {
        let path = root.join(file);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            return (folder, true);
        }
        if meta.len() > MAX_CONFIG_BYTES {
            return (folder, false);
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return (folder, true);
        };
        let name = if file == "bruno.json" {
            serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .filter(|v| v.get("type").and_then(|t| t.as_str()) == Some("collection"))
                .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_owned))
        } else {
            serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&text)
                .ok()
                .filter(|v| v.is_mapping())
                .map(|v| {
                    v.get("info")
                        .and_then(|i| i.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("Untitled Collection")
                        .to_owned()
                })
        };
        return match name.filter(|n| crate::fsops::js_len(n) <= 256 && !n.is_empty()) {
            Some(name) => (name, false),
            None => (folder, true),
        };
    }
    (folder, true)
}

fn read_start(path: &Path) -> String {
    use std::io::Read;
    let mut buffer = vec![0; SNIFF_BYTES];
    let Ok(mut file) = fs::File::open(path) else {
        return String::new();
    };
    let mut read = 0;
    while read < buffer.len() {
        match file.read(&mut buffer[read..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => read += n,
        }
    }
    buffer.truncate(read);
    String::from_utf8_lossy(&buffer).into_owned()
}

fn patterns() -> &'static [regex::Regex; 6] {
    static P: std::sync::OnceLock<[regex::Regex; 6]> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let r = |p: &str| regex::Regex::new(p).expect("a valid pattern");
        [
            r(r#""(?:openapi|swagger)"\s*:\s*"\d"#),
            r(r#""_type"\s*:\s*"export"|"__export_format"|"type"\s*:\s*"collection\.insomnia\.rest/5"#),
            r(r"_postman_id|schema\.getpostman\.com"),
            r(r"(?m)^(?:openapi|swagger)[ \t]*:"),
            r(r#"(?m)^_type[ \t]*:[ \t]*["']?export|^__export_format[ \t]*:|^type[ \t]*:[ \t]*["']?collection\.insomnia\.rest/5"#),
            r(r"^(?:[^/]+/)?(?:bruno\.json|opencollection\.yml)$"),
        ]
    })
}

/// Bruno's `detectFormat` of an export file by its name and first bytes.
pub fn detect_format(path: &Path, name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    let p = patterns();
    if lower.ends_with(".zip") {
        // Like adm-zip's getEntries: only the central directory's names
        // are read, and only a workspace.yml is unpacked.
        let small = fs::metadata(path).is_ok_and(|m| m.len() <= MAX_ZIP_BYTES);
        let bytes = small.then(|| fs::read(path).ok()).flatten()?;
        let entries = crate::transfer::zip::list(&bytes).ok()?;
        let collection = entries.iter().any(|e| p[5].is_match(&e.name));
        return (collection || crate::wsops::workspace_entry_ok(&bytes, &entries)).then_some("zip");
    }
    if lower.ends_with(".postman_collection.json") {
        return Some("postman");
    }
    if lower.ends_with(".json") {
        let start = read_start(path);
        return if p[0].is_match(&start) {
            Some("openapi")
        } else if p[1].is_match(&start) {
            Some("insomnia")
        } else if p[2].is_match(&start) {
            Some("postman")
        } else {
            None
        };
    }
    if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        let start = read_start(path);
        let start = start.trim_start_matches('\u{feff}');
        return if p[3].is_match(start) {
            Some("openapi")
        } else if p[4].is_match(start) {
            Some("insomnia")
        } else {
            None
        };
    }
    None
}

/// Bruno's `findImportableFiles`: the export files at a folder's top level.
pub fn importable_files(dir: &Path) -> Vec<Importable> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut found: Vec<Importable> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let format = detect_format(&e.path(), &name)?;
            Some(Importable {
                path: e.path(),
                name,
                format,
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Search `paths` (Bruno's `findCollectionsInFolders`). `None` when
/// cancelled.
pub fn find_in_folders(paths: &[PathBuf], cancel: &AtomicBool, max: usize) -> Option<Found> {
    find_in_folders_with(paths, cancel, max, &Skips::choose_folder())
}

/// [`find_in_folders`] with the given skips.
pub fn find_in_folders_with(
    paths: &[PathBuf],
    cancel: &AtomicBool,
    max: usize,
    skips: &Skips,
) -> Option<Found> {
    let mut walker = Walker {
        cancel,
        skips,
        dropped: false,
        max,
        visited: HashSet::new(),
        hits: Vec::new(),
        count: 0,
        unreadable: 0,
        stopped_early: false,
    };
    // Each picked folder: its key and whether it is a workspace, or why
    // it cannot be searched.
    type Inspected = Result<(String, bool), Status>;
    let mut picked: Vec<(PathBuf, Inspected)> = Vec::new();
    for path in paths {
        if walker.cancelled() {
            return None;
        }
        let inspected = match fs::metadata(path) {
            Err(e) => Err(io_status(&e)),
            Ok(m) if !m.is_dir() => Err(Status::NotAFolder),
            Ok(_) => match fs::read_dir(path) {
                Err(e) => Err(io_status(&e)),
                Ok(_) => Ok((
                    key_of(&bruno_files::paths::canonical(path).unwrap_or_else(|_| path.clone())),
                    crate::workspaces::open(path).is_ok(),
                )),
            },
        };
        if inspected.is_ok() {
            walker.walk(path);
        }
        picked.push((path.clone(), inspected));
    }
    if walker.cancelled() {
        return None;
    }
    let mut collections: Vec<(Hit, String, bool)> = Vec::new();
    for hit in std::mem::take(&mut walker.hits) {
        let (name, broken) = collection_config(&hit.path);
        collections.push((hit, name, broken));
    }
    let only = picked.len() == 1;
    let folders = picked
        .into_iter()
        .map(|(path, inspected)| match inspected {
            Err(status) => Folder {
                path,
                status,
                collections: vec![],
                importable: vec![],
            },
            Ok((key, workspace)) => {
                let own: Vec<&(Hit, String, bool)> =
                    collections.iter().filter(|(h, ..)| h.key == key).collect();
                let found: Vec<&(Hit, String, bool)> = if own.is_empty() {
                    collections
                        .iter()
                        .filter(|(h, ..)| {
                            same_or_inside(&key, &h.key)
                                || h.link_key
                                    .as_deref()
                                    .is_some_and(|l| same_or_inside(&key, l))
                        })
                        .collect()
                } else {
                    own.clone()
                };
                let status = if workspace {
                    Status::Workspace
                } else {
                    match own.first() {
                        None => Status::Folder,
                        Some((_, _, true)) => Status::BrokenCollection,
                        Some(_) => Status::Collection,
                    }
                };
                let importable = if only && !workspace && found.is_empty() {
                    importable_files(&path)
                } else {
                    vec![]
                };
                Folder {
                    path,
                    status,
                    collections: found
                        .iter()
                        .filter(|(_, _, broken)| !broken)
                        .map(|(h, ..)| h.path.clone())
                        .collect(),
                    importable,
                }
            }
        })
        .collect();
    Some(Found {
        folders,
        collections: collections
            .iter()
            .filter(|(_, _, broken)| !broken)
            .map(|(h, name, _)| (h.path.clone(), name.clone()))
            .collect(),
        broken: collections
            .iter()
            .filter(|(_, _, broken)| *broken)
            .map(|(h, ..)| h.path.clone())
            .collect(),
        unreadable: walker.unreadable,
        stopped_early: walker.stopped_early,
    })
}

fn io_status(error: &std::io::Error) -> Status {
    match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Status::NotFound,
        std::io::ErrorKind::PermissionDenied => Status::NoAccess,
        _ => Status::Unreadable,
    }
}

/// A note's colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warning,
    Danger,
}

/// The note over a result (Bruno's Note with its action target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub tone: Tone,
    pub text: String,
    /// "Open as workspace".
    pub workspace: Option<PathBuf>,
    /// "Import it".
    pub import_file: Option<Importable>,
}

/// What the Choose folder page does with a search (Bruno's outcomes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Show these collections to pick from.
    List {
        collections: Vec<(PathBuf, String)>,
        folders: Vec<PathBuf>,
        preselect: Vec<PathBuf>,
        note: Note,
    },
    Message(Note),
    Open {
        paths: Vec<PathBuf>,
        skipped: String,
    },
    /// The one collection picked is open already.
    Switch {
        path: PathBuf,
        name: String,
        skipped: String,
    },
    /// Hand these export files to Import.
    Import {
        files: Vec<Importable>,
        skipped: String,
    },
    AlreadyOpen {
        paths: Vec<PathBuf>,
        skipped: String,
    },
}

/// Bruno's `countOf`.
pub fn count_of(count: usize, word: &str) -> String {
    if count == 1 {
        format!("{count} {word}")
    } else {
        format!("{count} {word}s")
    }
}

fn sentences(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bruno's `getFolderName`.
pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn unique(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn message(tone: Tone, text: String) -> Outcome {
    Outcome::Message(Note {
        tone,
        text,
        workspace: None,
        import_file: None,
    })
}

/// Bruno's `getFolderSearchOutcome`; `open` holds the open collections'
/// path keys.
pub fn outcome(found: &Found, open: &HashSet<String>, dropped_files: usize) -> Outcome {
    let decided = decide(found, open);
    if dropped_files == 0 {
        return decided;
    }
    let one = dropped_files == 1;
    let dropped = format!(
        "{} {} opened. Use Import file or URL to import {}.",
        count_of(dropped_files, "dropped file"),
        if one { "wasn’t" } else { "weren’t" },
        if one { "it" } else { "them" }
    );
    match decided {
        Outcome::List {
            collections,
            folders,
            preselect,
            mut note,
        } => {
            note.text = sentences(&[&note.text, &dropped]);
            Outcome::List {
                collections,
                folders,
                preselect,
                note,
            }
        }
        Outcome::Message(mut note) => {
            note.text = sentences(&[&note.text, &dropped]);
            Outcome::Message(note)
        }
        Outcome::Open { paths, skipped } => Outcome::Open {
            paths,
            skipped: sentences(&[&skipped, &dropped]),
        },
        Outcome::Switch {
            path,
            name,
            skipped,
        } => Outcome::Switch {
            path,
            name,
            skipped: sentences(&[&skipped, &dropped]),
        },
        Outcome::Import { files, skipped } => Outcome::Import {
            files,
            skipped: sentences(&[&skipped, &dropped]),
        },
        Outcome::AlreadyOpen { paths, skipped } => Outcome::AlreadyOpen {
            paths,
            skipped: sentences(&[&skipped, &dropped]),
        },
    }
}

fn decide(found: &Found, open: &HashSet<String>) -> Outcome {
    let is_open = |p: &Path| open.contains(&path_key(p));
    let name_of = |p: &Path| {
        found
            .collections
            .iter()
            .find(|(c, _)| c == p)
            .map(|(_, n)| n.clone())
            .unwrap_or_default()
    };
    let rows = |paths: &[PathBuf]| -> Vec<(PathBuf, String)> {
        paths.iter().map(|p| (p.clone(), name_of(p))).collect()
    };
    let stopped = if found.stopped_early {
        STOPPED_EARLY_TEXT
    } else {
        ""
    };
    let broken_count = found.broken.len();
    let broken = if broken_count > 0 {
        let one = broken_count == 1;
        format!(
            "{} {} skipped because {} config can’t be read.",
            count_of(broken_count, "collection"),
            if one { "was" } else { "were" },
            if one { "its" } else { "their" }
        )
    } else {
        String::new()
    };
    let search_tone = if found.stopped_early || !broken.is_empty() || found.unreadable > 0 {
        Tone::Warning
    } else {
        Tone::Info
    };
    let missing = |place: &str| {
        let unreadable = if found.unreadable > 0 {
            format!(
                "Bruno couldn’t read {} inside {place}.",
                count_of(found.unreadable, "folder")
            )
        } else {
            String::new()
        };
        sentences(&[&unreadable, stopped])
    };
    let switch_to = |path: &Path, skipped: String| Outcome::Switch {
        path: path.to_owned(),
        name: name_of(path),
        skipped,
    };

    if let [folder] = found.folders.as_slice() {
        let name = folder_name(&folder.path);
        let list = |lead: String, workspace: Option<PathBuf>| Outcome::List {
            collections: rows(&folder.collections),
            folders: vec![folder.path.clone()],
            preselect: vec![],
            note: Note {
                tone: search_tone,
                text: sentences(&[&lead, &broken, &missing("it")]),
                workspace,
                import_file: None,
            },
        };
        if folder.status == Status::Workspace {
            let describe = if name.to_lowercase().ends_with("workspace") {
                name.clone()
            } else {
                format!("{name} workspace")
            };
            let lead = if folder.collections.is_empty() {
                format!("{name} is a Bruno workspace, not a collection.")
            } else {
                format!("These collections are part of the {describe}.")
            };
            return list(lead, Some(folder.path.clone()));
        }
        if let Some(problem) = folder.status.problem(&name) {
            return message(Tone::Warning, problem);
        }
        if folder.status == Status::Collection {
            let path = &folder.collections[0];
            return if is_open(path) {
                switch_to(path, String::new())
            } else {
                Outcome::Open {
                    paths: vec![path.clone()],
                    skipped: String::new(),
                }
            };
        }
        if folder.collections.is_empty() {
            let missing_text = missing("it");
            if !broken.is_empty() {
                return message(
                    Tone::Warning,
                    sentences(&[
                        &format!("{name} has no collections Bruno can open."),
                        &broken,
                        &missing_text,
                    ]),
                );
            }
            let (zips, exports): (Vec<&Importable>, Vec<&Importable>) =
                folder.importable.iter().partition(|f| f.format == "zip");
            if !exports.is_empty() {
                let skipped_zips = if zips.is_empty() {
                    String::new()
                } else {
                    let one = zips.len() == 1;
                    format!(
                        "{} {} imported. Use Import file or URL to import {}.",
                        zips.iter()
                            .map(|z| z.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        if one { "wasn’t" } else { "weren’t" },
                        if one { "it" } else { "them" }
                    )
                };
                return Outcome::Import {
                    files: exports.into_iter().cloned().collect(),
                    skipped: sentences(&[&skipped_zips, &missing(&name)]),
                };
            }
            if let Some(zip) = zips.first() {
                return Outcome::Message(Note {
                    tone: if missing_text.is_empty() {
                        Tone::Info
                    } else {
                        Tone::Warning
                    },
                    text: sentences(&[
                        &format!(
                            "{name} isn’t a collection, but it has an importable file in it ({}). That needs importing, not opening.",
                            zip.name
                        ),
                        &missing_text,
                    ]),
                    workspace: None,
                    import_file: Some((*zip).clone()),
                });
            }
            return message(
                Tone::Danger,
                sentences(&[
                    &format!("{name} isn’t a Bruno collection."),
                    COLLECTION_FOLDER_HINT,
                    &missing_text,
                ]),
            );
        }
        return list("Show this folder in My computer every time?".into(), None);
    }

    if found.folders.iter().all(|f| f.status.problem("").is_some()) {
        let texts: Vec<String> = found
            .folders
            .iter()
            .filter_map(|f| f.status.problem(&folder_name(&f.path)))
            .collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        return message(Tone::Warning, sentences(&refs));
    }
    let empty: Vec<&Folder> = found
        .folders
        .iter()
        .filter(|f| f.collections.is_empty())
        .collect();
    let names = |keep: &dyn Fn(&Folder) -> bool| -> Vec<String> {
        empty
            .iter()
            .filter(|f| keep(f))
            .map(|f| folder_name(&f.path))
            .collect()
    };
    let not_collections = names(&|f| matches!(f.status, Status::NotAFolder | Status::Folder));
    let unreadable_names = names(&|f| f.status.unreadable());
    let not_collections_text = if not_collections.is_empty() {
        String::new()
    } else {
        format!(
            "{} {} skipped.",
            not_collections.join(", "),
            if not_collections.len() == 1 {
                "isn’t a collection, so it was"
            } else {
                "aren’t collections, so they were"
            }
        )
    };
    let unreadable_text = if unreadable_names.is_empty() {
        String::new()
    } else {
        format!("Bruno couldn’t read {}.", unreadable_names.join(", "))
    };
    let all = unique(found.folders.iter().flat_map(|f| f.collections.clone()));
    if all.is_empty() {
        let nothing = if broken.is_empty() {
            sentences(&[
                "None of those folders is a Bruno collection.",
                COLLECTION_FOLDER_HINT,
            ])
        } else {
            sentences(&[
                "None of those folders has a collection Bruno can open.",
                &broken,
            ])
        };
        return message(
            if broken.is_empty() {
                Tone::Danger
            } else {
                Tone::Warning
            },
            sentences(&[&nothing, &unreadable_text, &missing("them")]),
        );
    }
    let picked: Vec<&Folder> = found
        .folders
        .iter()
        .filter(|f| f.status == Status::Collection)
        .collect();
    let direct = unique(picked.iter().flat_map(|f| f.collections.clone()));
    let with_collections: Vec<&Folder> = found
        .folders
        .iter()
        .filter(|f| {
            matches!(f.status, Status::Folder | Status::Workspace) && !f.collections.is_empty()
        })
        .collect();
    if with_collections.is_empty() {
        let skipped = sentences(&[
            &not_collections_text,
            &broken,
            &unreadable_text,
            &missing("them"),
        ]);
        let to_open: Vec<PathBuf> = direct.iter().filter(|p| !is_open(p)).cloned().collect();
        if !to_open.is_empty() {
            return Outcome::Open {
                paths: to_open,
                skipped,
            };
        }
        return if direct.len() == 1 {
            switch_to(&direct[0], skipped)
        } else {
            Outcome::AlreadyOpen {
                paths: direct,
                skipped,
            }
        };
    }
    let mut listed = direct.clone();
    listed.extend(all);
    Outcome::List {
        collections: rows(&unique(listed)),
        folders: unique(
            with_collections
                .iter()
                .chain(picked.iter())
                .map(|f| f.path.clone()),
        ),
        preselect: if found.folders.iter().any(|f| f.status == Status::Workspace) {
            vec![]
        } else {
            direct
        },
        note: Note {
            tone: search_tone,
            text: sentences(&[
                "Show these folders in My computer every time?",
                &not_collections_text,
                &broken,
                &unreadable_text,
                &missing("them"),
            ]),
            workspace: None,
            import_file: None,
        },
    }
}

/// Bruno's `getSearchLabel`.
pub fn search_label(paths: &[PathBuf]) -> String {
    match paths {
        [one] => folder_name(one),
        _ => format!("{} folders", paths.len()),
    }
}

/// Bruno's `tildify`: a path under the home folder starts with `~`.
pub fn tildify(path: &Path, home: Option<&Path>) -> String {
    let text = path.display().to_string();
    let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) else {
        return text;
    };
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        Err(_) => text,
    }
}

/// CollectionList's search: by name, by the `~` path, or by the full path
/// when the query has a `/`.
pub fn matches(name: &str, path: &Path, query: &str, home: Option<&Path>) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let path_query = query
        .strip_prefix('"')
        .and_then(|q| q.strip_suffix('"'))
        .filter(|q| !q.is_empty())
        .unwrap_or(&query)
        .replace('\\', "/");
    let posix = |s: String| s.replace('\\', "/").to_lowercase();
    name.to_lowercase().contains(&query)
        || posix(tildify(path, home)).contains(&path_query)
        || (path_query.contains('/') && posix(path.display().to_string()).contains(&path_query))
}
