//! B15c: the Open collection modal's My computer page: Bruno's search
//! locations (`services/collection-scan/locations.js`) and their scan,
//! here with the Choose folder search's walker (Bruno scans in a utility
//! process; "Search my whole computer" is not offered here). Like Bruno's
//! scan (`collection-scan/scan.js`, `cloud-folders.js`), it does not go
//! into network drives and FUSE or removable mounts, cloud sync folders
//! (iCloud Drive, CloudStorage, Dropbox, OneDrive), package caches, or
//! folders more than 32 levels deep. Unlike Bruno, it does not read
//! Windows' registered sync roots (other cloud apps there) or hide
//! collections whose files are cloud-only placeholders.
use crate::foldersearch::{self, key_of, path_key, Skips};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// Bruno's MAX_FOLDER_DEPTH.
pub const MAX_FOLDER_DEPTH: usize = 32;
const PACKAGE_FOLDER_NAMES: [&str; 2] = ["site-packages", "steamapps"];
const HOME_PACKAGE_FOLDERS: [&[&str]; 6] = [
    &["go", "pkg", "mod"],
    &["anaconda3", "pkgs"],
    &["miniconda3", "pkgs"],
    &["miniforge3", "pkgs"],
    &["scoop", "apps"],
    &["scoop", "cache"],
];

/// The platform whose cloud folders are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
    Linux,
    Other,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

/// `dropboxFolders` of a Dropbox info.json.
fn dropbox_folders(info: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(info) else {
        return vec![];
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return vec![];
    };
    ["personal", "business"]
        .iter()
        .filter_map(|k| value.get(k)?.get("path")?.as_str())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Bruno's `findCloudFolders` (its sync folders): the folders a scan does
/// not go into. `env` stands for the environment.
pub fn cloud_folders(
    platform: Platform,
    home: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Vec<PathBuf> {
    match platform {
        Platform::Mac => {
            let mut out = vec![
                home.join("Library").join("Mobile Documents"),
                home.join("Library").join("CloudStorage"),
            ];
            out.extend(dropbox_folders(&home.join(".dropbox").join("info.json")));
            out
        }
        Platform::Linux => dropbox_folders(&home.join(".dropbox").join("info.json")),
        Platform::Windows => {
            let mut folders: Vec<PathBuf> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
                .iter()
                .filter_map(|k| env(k).filter(|v| !v.is_empty()).map(PathBuf::from))
                .collect();
            let profile = env("USERPROFILE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.to_owned());
            folders.push(profile.join("OneDrive"));
            for base in ["LOCALAPPDATA", "APPDATA"] {
                if let Some(base) = env(base).filter(|v| !v.is_empty()) {
                    folders.extend(dropbox_folders(
                        &Path::new(&base).join("Dropbox").join("info.json"),
                    ));
                }
            }
            // Either slash: `join` puts `\` after a value written with `/`.
            let key = |p: &Path| {
                p.to_string_lossy()
                    .to_lowercase()
                    .replace('\\', "/")
                    .trim_end_matches('/')
                    .to_owned()
            };
            let mut out: Vec<PathBuf> = Vec::new();
            for folder in folders {
                if !out.iter().any(|o| key(o) == key(&folder)) {
                    out.push(folder);
                }
            }
            out
        }
        Platform::Other => vec![],
    }
}

/// `toRealPathKeyWithoutOpening`: a link's target, else the real parent
/// with the folder's own name (the folder itself is not opened, so a
/// cloud folder is not downloaded).
fn key_without_opening(path: &Path) -> String {
    let is_link = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    if is_link {
        return key_of(&bruno_files::paths::canonical(path).unwrap_or_else(|_| path.to_owned()));
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => key_of(
            &bruno_files::paths::canonical(parent)
                .unwrap_or_else(|_| parent.to_owned())
                .join(name),
        ),
        _ => key_of(path),
    }
}

/// The key of `path` under its nearest real ancestor: the deepest folder
/// above it that exists is resolved and the rest of the path joined on,
/// so the key matches the real paths the walk compares it with (Windows'
/// 8.3 short names such as `RUNNER~1`, macOS's `/var` link). The path
/// itself is never opened, so a network mount point is not touched.
/// Bruno keys these folders by their resolved path; its home folder is
/// already real, which this makes sure of.
fn key_under_real_parent(path: &Path) -> String {
    let mut rest = Vec::new();
    let mut base = path;
    while let (Some(parent), Some(name)) = (base.parent(), base.file_name()) {
        rest.push(name);
        if let Ok(real) = bruno_files::paths::canonical(parent) {
            let mut real = real;
            real.extend(rest.iter().rev());
            return key_of(&real);
        }
        base = parent;
    }
    key_of(path)
}

/// My computer's skips: non-local skipped mounts, cloud sync folders and
/// package caches, by Bruno's rules.
pub fn skips(
    mounts: &[crate::mounts::Mount],
    platform: Platform,
    home: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Skips {
    let mut keys: std::collections::HashSet<String> = crate::mounts::skipped_points(mounts, true)
        .iter()
        .map(|p| key_under_real_parent(Path::new(p)))
        .collect();
    if let Some(home) = home {
        keys.extend(
            cloud_folders(platform, home, env)
                .iter()
                .map(|p| key_without_opening(p)),
        );
        for parts in HOME_PACKAGE_FOLDERS {
            let mut path = home.to_owned();
            path.extend(parts);
            keys.insert(key_under_real_parent(&path));
        }
    }
    Skips {
        keys,
        names: PACKAGE_FOLDER_NAMES.to_vec(),
        max_depth: Some(MAX_FOLDER_DEPTH),
    }
}

/// [`skips`] for this computer.
pub fn this_computer_skips() -> Skips {
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_owned());
    skips(
        &crate::mounts::read_table(),
        Platform::current(),
        home.as_deref(),
        &|k| std::env::var(k).ok(),
    )
}

/// Where a location comes from (Bruno's SEARCH_LOCATION_KINDS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    DefaultLocation,
    Documents,
    Workspace,
    User,
    /// "Search my whole computer": the home folder…
    Home,
    /// …and the system root.
    Computer,
}

impl Kind {
    /// Whether the location is the whole computer's search.
    pub fn whole_computer(self) -> bool {
        matches!(self, Self::Home | Self::Computer)
    }

    /// LocationRow's label of a location that is not the user's own.
    pub fn label(self) -> &'static str {
        match self {
            Self::DefaultLocation => "Default collection location",
            Self::Documents => "Documents/bruno",
            Self::Workspace => "All open workspace folders",
            Self::User | Self::Home | Self::Computer => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub id: String,
    pub path: PathBuf,
    pub kind: Kind,
}

/// Bruno's `buildScanLocations`: the default location, Documents/bruno and
/// every workspace folder when they are folders, the user's own folders
/// and, with "Search my whole computer", the home folder; one row per
/// folder, a user folder taking over a built-in one; then the system root.
#[cfg(test)]
pub fn locations(
    default_location: &str,
    documents: Option<&Path>,
    workspaces: &[PathBuf],
    search_folders: &[String],
) -> Vec<Location> {
    locations_with(
        default_location,
        documents,
        workspaces,
        search_folders,
        None,
    )
}

/// [`locations`] with the whole computer's (home folder, system root).
pub fn locations_with(
    default_location: &str,
    documents: Option<&Path>,
    workspaces: &[PathBuf],
    search_folders: &[String],
    whole: Option<(&Path, &Path)>,
) -> Vec<Location> {
    let mut candidates: Vec<(Kind, PathBuf)> =
        vec![(Kind::DefaultLocation, PathBuf::from(default_location))];
    if let Some(documents) = documents {
        candidates.push((Kind::Documents, documents.join("bruno")));
    }
    candidates.extend(workspaces.iter().map(|w| (Kind::Workspace, w.clone())));
    candidates.extend(
        search_folders
            .iter()
            .map(|f| (Kind::User, PathBuf::from(f))),
    );
    if let Some((home, _)) = whole {
        candidates.push((Kind::Home, home.to_owned()));
    }
    let mut out: Vec<Location> = Vec::new();
    for (kind, path) in candidates {
        let checked = matches!(
            kind,
            Kind::DefaultLocation | Kind::Documents | Kind::Workspace
        );
        if !path.is_absolute() || (checked && !path.is_dir()) {
            continue;
        }
        let path = crate::workspaces::normalize(&path);
        let id = id_of(&path);
        if let Some(i) = out.iter().position(|l| l.id == id) {
            if kind != Kind::User || out[i].kind == Kind::User {
                continue;
            }
            out.remove(i);
        }
        out.push(Location { id, path, kind });
    }
    if let Some((_, root)) = whole {
        out.push(Location {
            id: "computer".into(),
            path: root.to_owned(),
            kind: Kind::Computer,
        });
    }
    out
}

/// The system root the whole computer's search starts at.
pub fn system_root() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\")
    } else {
        PathBuf::from("/")
    }
}

fn id_of(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// A location's scan state (describeLocationStatus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocStatus {
    Idle,
    Scanning,
    Denied,
    Missing,
    Done(usize),
}

impl LocStatus {
    pub fn text(self) -> String {
        match self {
            Self::Scanning => "Scanning…".into(),
            Self::Denied => "No access".into(),
            Self::Missing => "Not found".into(),
            Self::Done(found) => format!("{found} found"),
            Self::Idle => "Not scanned".into(),
        }
    }
    pub fn problem(self) -> bool {
        matches!(self, Self::Denied | Self::Missing)
    }
}

/// A collection found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRow {
    pub path: PathBuf,
    pub name: String,
    /// The folder's modification time (ms), 0 when unknown.
    pub mtime: u64,
}

/// A finished scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scanned {
    pub statuses: Vec<LocStatus>,
    /// Sorted by path, each collection once.
    pub rows: Vec<FoundRow>,
}

/// Scan every location. `None` when cancelled.
pub fn scan(locations: &[Location], cancel: &AtomicBool) -> Option<Scanned> {
    scan_with(locations, cancel, &this_computer_skips())
}

/// [`scan`] with the given skips.
pub fn scan_with(locations: &[Location], cancel: &AtomicBool, skips: &Skips) -> Option<Scanned> {
    let mut scanned = Scanned::default();
    let mut keys = std::collections::HashSet::new();
    for location in locations {
        let status = match std::fs::read_dir(&location.path) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => LocStatus::Denied,
            Err(_) => LocStatus::Missing,
            Ok(_) => {
                let found = foldersearch::find_in_folders_with(
                    std::slice::from_ref(&location.path),
                    cancel,
                    foldersearch::MAX_FOLDERS,
                    skips,
                )?;
                for (path, name) in &found.collections {
                    if keys.insert(path_key(path)) {
                        scanned.rows.push(FoundRow {
                            path: path.clone(),
                            name: name.clone(),
                            mtime: mtime(path),
                        });
                    }
                }
                LocStatus::Done(found.collections.len())
            }
        };
        scanned.statuses.push(status);
    }
    scanned.rows.sort_by(|a, b| a.path.cmp(&b.path));
    Some(scanned)
}

fn mtime(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// One row of the Locations page (`toLocationRows`): the workspaces as one
/// row whose state is the most telling of theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocationRow {
    pub kind: Kind,
    /// The folder of a user's own location.
    pub path: Option<PathBuf>,
    pub status: LocStatus,
}

pub fn location_rows(locations: &[Location], statuses: &[LocStatus]) -> Vec<LocationRow> {
    let status_of = |i: usize| statuses.get(i).copied().unwrap_or(LocStatus::Idle);
    let workspaces: Vec<LocStatus> = locations
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == Kind::Workspace)
        .map(|(i, _)| status_of(i))
        .collect();
    let mut rows = Vec::new();
    let mut grouped = false;
    for (i, location) in locations.iter().enumerate() {
        if location.kind.whole_computer() {
            continue;
        }
        if location.kind == Kind::Workspace {
            if grouped {
                continue;
            }
            grouped = true;
            let status = [LocStatus::Scanning, LocStatus::Denied, LocStatus::Missing]
                .into_iter()
                .find(|s| workspaces.contains(s))
                .unwrap_or_else(|| {
                    if workspaces.iter().all(|s| *s == LocStatus::Idle) {
                        LocStatus::Idle
                    } else {
                        LocStatus::Done(
                            workspaces
                                .iter()
                                .map(|s| match s {
                                    LocStatus::Done(n) => *n,
                                    _ => 0,
                                })
                                .sum(),
                        )
                    }
                });
            rows.push(LocationRow {
                kind: Kind::Workspace,
                path: None,
                status,
            });
        } else {
            rows.push(LocationRow {
                kind: location.kind,
                path: (location.kind == Kind::User).then(|| location.path.clone()),
                status: status_of(i),
            });
        }
    }
    rows
}

/// `countSearchLocations`: the workspaces count once, and so does the
/// whole computer.
pub fn count_locations(locations: &[Location]) -> usize {
    let separate = locations
        .iter()
        .filter(|l| l.kind != Kind::Workspace && !l.kind.whole_computer())
        .count();
    separate
        + usize::from(locations.iter().any(|l| l.kind == Kind::Workspace))
        + usize::from(locations.iter().any(|l| l.kind.whole_computer()))
}

/// Bruno's SKIPS_TEXT ("What Bruno skips").
pub const SKIPS_TEXT: &str = "Bruno skips system and hidden folders, dependency caches, network drives and cloud folders like iCloud Drive, OneDrive and Dropbox.";

/// The folders to add when the user adds `picked` (addSearchFolders): the
/// ones not saved yet.
pub fn added_folders(saved: &[String], picked: &[PathBuf]) -> Vec<String> {
    let keys: Vec<String> = saved.iter().map(|s| id_of(Path::new(s))).collect();
    let mut out: Vec<String> = Vec::new();
    for path in picked {
        let text = path.to_string_lossy().into_owned();
        if !keys.contains(&id_of(path)) && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

#[cfg(test)]
mod b22_tests {
    use super::*;

    #[test]
    fn the_whole_computer_adds_home_and_root_counted_once_and_unlisted() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        let root = dir.path().join("root");
        let user = home.join("projects").display().to_string();
        let found = locations_with(
            "",
            None,
            std::slice::from_ref(&ws),
            &[user],
            Some((&home, &root)),
        );
        let kinds: Vec<Kind> = found.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [Kind::Workspace, Kind::User, Kind::Home, Kind::Computer]
        );
        assert_eq!(found[3].id, "computer");
        // Workspaces count once and the whole computer once.
        assert_eq!(count_locations(&found), 3);
        // The Locations list shows neither home nor the root.
        let rows = location_rows(&found, &[]);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| !r.kind.whole_computer()));
        // Off: as before.
        let found = locations_with("", None, &[ws], &[], None);
        assert_eq!(found.len(), 1);
    }
}
