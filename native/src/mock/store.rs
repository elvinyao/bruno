//! B17: the mock servers of a workspace (`<workspace>/mocks/*.yml`), as
//! `@usebruno/mock-server`'s mock-server-store reads and writes them:
//! uids hashed from paths and names, a v1 file backed up to `.backup/`
//! before its first write, newer formats read-only.
use super::file::{self, HttpRoute, MockServer, Route, Source};
use anyhow::{anyhow, bail, Context, Result};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

pub const DEFAULT_PORT: u32 = 4000;
pub const DEFAULT_NAME: &str = "Mock Server";
pub const NOT_FOUND: &str = "Mock server not found.";

/// `@usebruno/common`'s `simpleHash`: JavaScript's 32-bit string hash
/// over UTF-16 code units, in base 36.
pub fn simple_hash(text: &str) -> String {
    let mut hash: i32 = 0;
    for unit in text.encode_utf16() {
        hash = hash
            .wrapping_shl(5)
            .wrapping_sub(hash)
            .wrapping_add(i32::from(unit));
    }
    to_base36(hash as u32)
}

fn to_base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `generateUidBasedOnHash`: the hash padded with zeros to 21 characters.
pub fn uid_of(text: &str) -> String {
    format!("{:0<21}", simple_hash(text))
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn mocks_dir(workspace: &Path) -> PathBuf {
    workspace.join("mocks")
}

/// Where a v1 file is kept before its first write.
pub fn backup_path(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    path.parent()
        .unwrap_or(Path::new(""))
        .join(".backup")
        .join(format!("{stem}.v1.yml"))
}

/// How a mock server's responses come about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SourceType {
    Collection,
    Spec,
    /// "Standalone": no source.
    #[default]
    Manual,
}

/// A mock server as the sidebar and dashboard know it (Bruno's instance).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Instance {
    pub uid: String,
    pub name: String,
    pub port: u32,
    pub source_type: SourceType,
    pub collection_path: Option<String>,
    pub spec_path: Option<String>,
    pub global_delay: u64,
    pub pathname: PathBuf,
    /// The file's newer format version: it cannot be written.
    pub newer_format: Option<String>,
}

/// What Create / Settings save (Bruno's instance payload).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct InstanceInput {
    /// The server being edited; none for a new one.
    pub uid: Option<String>,
    pub name: String,
    pub port: u32,
    pub source_type: SourceType,
    pub collection_path: Option<String>,
    pub spec_path: Option<String>,
    pub global_delay: u64,
}

impl Instance {
    pub fn input(&self) -> InstanceInput {
        InstanceInput {
            uid: Some(self.uid.clone()),
            name: self.name.clone(),
            port: self.port,
            source_type: self.source_type,
            collection_path: self.collection_path.clone(),
            spec_path: self.spec_path.clone(),
            global_delay: self.global_delay,
        }
    }
}

/// Files that could not be read, with why.
pub type Skipped = Vec<(PathBuf, String)>;

/// A file as read, with its uids.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub data: MockServer,
    /// The original text of a v1 file, backed up before the first write.
    pub legacy: Option<String>,
}

impl Entry {
    pub fn instance(&self) -> Instance {
        let data = &self.data;
        let (source_type, collection_path, spec_path) = match &data.source {
            Some(Source::Collection(p)) => (SourceType::Collection, Some(p.clone()), None),
            Some(Source::Spec(p)) => (SourceType::Spec, None, Some(p.clone())),
            _ => (SourceType::Manual, None, None),
        };
        Instance {
            uid: uid_of(&path_text(&self.path)),
            name: if data.name.is_empty() {
                DEFAULT_NAME.into()
            } else {
                data.name.clone()
            },
            port: data.port.filter(|p| *p > 0).unwrap_or(DEFAULT_PORT),
            source_type,
            collection_path,
            spec_path,
            global_delay: data.delay,
            pathname: self.path.clone(),
            newer_format: data.newer_format_version.clone(),
        }
    }
}

/// A new response (`createEmptyMockResponse`).
pub fn empty_response(name: &str) -> HttpRoute {
    HttpRoute {
        name: name.into(),
        ..Default::default()
    }
}

fn normalized(name: &str) -> String {
    name.trim().to_lowercase()
}

fn name_key(name: &str, occurrence: usize) -> String {
    let n = normalized(name);
    if occurrence > 1 {
        format!("{n}#{occurrence}")
    } else {
        n
    }
}

/// The route uids of each file, by name (mock-server-store's
/// `routeUidsByFile`), so that a route keeps its uid while it is renamed
/// and a new route never takes a used one.
#[derive(Default, Debug)]
pub struct Store {
    uids: HashMap<PathBuf, HashMap<String, String>>,
}

impl Store {
    fn resolve_uid(&mut self, path: &Path, key: &str) -> String {
        let map = self.uids.entry(path.to_owned()).or_default();
        if let Some(uid) = map.get(key) {
            return uid.clone();
        }
        let taken: HashSet<String> = map.values().cloned().collect();
        let base = format!("{}::route::{key}", path_text(path));
        let mut uid = uid_of(&base);
        let mut salt = 1;
        while taken.contains(&uid) {
            uid = uid_of(&format!("{base}::{salt}"));
            salt += 1;
        }
        map.insert(key.to_owned(), uid.clone());
        uid
    }

    /// `withRouteUids`: uids kept, missing ones given by name.
    fn with_uids(&mut self, path: &Path, routes: Vec<Route>) -> Vec<Route> {
        let mut seen: HashMap<String, usize> = HashMap::new();
        routes
            .into_iter()
            .map(|mut route| {
                let count = seen.entry(normalized(route.name())).or_default();
                *count += 1;
                if route.uid().is_empty() {
                    let uid = self.resolve_uid(path, &name_key(route.name(), *count));
                    route.set_uid(uid);
                }
                route
            })
            .collect()
    }

    /// `syncRouteUidMap`: names point at the routes as they now stand.
    fn sync_uids(&mut self, path: &Path, routes: &[Route]) {
        let map = self.uids.entry(path.to_owned()).or_default();
        map.clear();
        let mut seen: HashMap<String, usize> = HashMap::new();
        for route in routes {
            let count = seen.entry(normalized(route.name())).or_default();
            *count += 1;
            if !route.uid().is_empty() {
                map.insert(name_key(route.name(), *count), route.uid().to_owned());
            }
        }
    }

    /// The file is gone: forget its uids.
    pub fn forget(&mut self, path: &Path) {
        self.uids.remove(path);
    }

    pub fn read(&mut self, path: &Path) -> Result<Entry> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("Could not read {}", path.display()))?;
        let mut data = file::parse(&text)?;
        let legacy = data.legacy_format.then(|| text.clone());
        data.routes = self.with_uids(path, std::mem::take(&mut data.routes));
        Ok(Entry {
            path: path.to_owned(),
            data,
            legacy,
        })
    }

    /// The `.yml` files of the workspace's `mocks` folder, by name.
    pub fn files(workspace: &Path) -> Vec<PathBuf> {
        let Ok(dir) = fs::read_dir(mocks_dir(workspace)) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(".yml"))
                    && p.is_file()
            })
            .collect();
        files.sort();
        files
    }

    /// Every readable mock server with its routes; unreadable files are
    /// skipped with their error (`listMockServers` logs them).
    pub fn list(&mut self, workspace: &Path) -> (Vec<(Instance, Vec<Route>)>, Skipped) {
        let mut servers = Vec::new();
        let mut skipped = Vec::new();
        for path in Self::files(workspace) {
            match self.read(&path) {
                Ok(entry) => servers.push((entry.instance(), entry.data.routes)),
                Err(e) => skipped.push((path, file::error_message(&e))),
            }
        }
        (servers, skipped)
    }

    pub fn path_of(&self, workspace: &Path, uid: &str) -> Result<PathBuf> {
        if uid.is_empty() {
            bail!("Mock server id is required.");
        }
        Self::files(workspace)
            .into_iter()
            .find(|p| uid_of(&path_text(p)) == uid)
            .ok_or_else(|| anyhow!(NOT_FOUND))
    }

    pub fn entry(&mut self, workspace: &Path, uid: &str) -> Result<Entry> {
        let path = self.path_of(workspace, uid)?;
        self.read(&path)
    }

    /// `writeMockServerFile`.
    pub fn write(&mut self, entry: &mut Entry) -> Result<()> {
        if let Some(version) = &entry.data.newer_format_version {
            bail!("This mock server was saved by a newer version of Bruno (format {version}). Update Bruno to edit it.");
        }
        let dir = entry.path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir)?;
        let backup = backup_path(&entry.path);
        if let Some(legacy) = &entry.legacy {
            if fs::symlink_metadata(&backup).is_err() {
                let backup_dir = backup.parent().unwrap_or(dir);
                fs::create_dir_all(backup_dir)?;
                let ignore = backup_dir.join(".gitignore");
                if fs::symlink_metadata(&ignore).is_err() {
                    crate::fsops::replace(&ignore, "*\n")?;
                }
                // Staged and synced, and never over a backup that is there.
                let mut temp =
                    tempfile::NamedTempFile::new_in(bruno_files::paths::long(backup_dir))?;
                std::io::Write::write_all(&mut temp, legacy.as_bytes())?;
                temp.as_file().sync_all()?;
                temp.persist_noclobber(bruno_files::paths::long(&backup))
                    .map_err(|e| e.error)?;
            }
        }
        // Staged, synced and renamed over the file: a crash leaves the old
        // file or the new one, never half of it.
        crate::fsops::replace(&entry.path, &file::stringify(&entry.data))
            .with_context(|| format!("Could not write {}", entry.path.display()))?;
        entry.legacy = None;
        Ok(())
    }

    fn assert_unique_name(
        &mut self,
        workspace: &Path,
        name: &str,
        exclude: Option<&str>,
    ) -> Result<()> {
        let n = normalized(name);
        let (servers, _) = self.list(workspace);
        if servers
            .iter()
            .any(|(i, _)| Some(i.uid.as_str()) != exclude && normalized(&i.name) == n)
        {
            bail!("A mock server with this name already exists");
        }
        Ok(())
    }

    /// `createMockServerFilePathname`.
    pub fn new_path(workspace: &Path, name: &str) -> PathBuf {
        let sanitized = crate::fsops::sanitize_name(name);
        let base = if !sanitized.is_empty() && crate::fsops::name_error(&sanitized).is_none() {
            sanitized
        } else {
            "mock-server".into()
        };
        let dir = mocks_dir(workspace);
        let mut filename = format!("{base}.yml");
        let mut counter = 1;
        while dir.join(&filename).exists() {
            counter += 1;
            filename = format!("{base} {counter}.yml");
        }
        dir.join(filename)
    }

    /// `saveMockServer`: create a server or change one's settings.
    pub fn save_instance(&mut self, workspace: &Path, input: &InstanceInput) -> Result<Instance> {
        let name = input.name.trim();
        if name.is_empty() {
            bail!("Mock server name is required.");
        }
        self.assert_unique_name(workspace, name, input.uid.as_deref())?;
        let port = if input.port > 0 {
            input.port
        } else {
            DEFAULT_PORT
        };
        let mut entry = match &input.uid {
            Some(uid) => {
                let mut entry = self.entry(workspace, uid)?;
                let source = resolve_source(input, entry.data.source.as_ref())?;
                entry.data.name = name.into();
                entry.data.port = Some(port);
                entry.data.delay = input.global_delay;
                entry.data.source = source;
                entry
            }
            None => Entry {
                path: Self::new_path(workspace, name),
                data: MockServer {
                    name: name.into(),
                    port: Some(port),
                    delay: input.global_delay,
                    source: resolve_source(input, None)?,
                    ..Default::default()
                },
                legacy: None,
            },
        };
        self.write(&mut entry)?;
        Ok(entry.instance())
    }

    /// `deleteMockServer`: the file and its v1 backup.
    pub fn delete(&mut self, workspace: &Path, uid: &str) -> Result<()> {
        let path = self.path_of(workspace, uid)?;
        self.forget(&path);
        if path.exists() {
            fs::remove_file(&path)?;
        }
        let backup = backup_path(&path);
        let _ = fs::remove_file(&backup);
        if let Some(dir) = backup.parent() {
            let only_gitignore = fs::read_dir(dir).is_ok_and(|entries| {
                entries
                    .flatten()
                    .all(|e| e.file_name().to_string_lossy() == ".gitignore")
            });
            if dir.exists() && only_gitignore {
                let _ = fs::remove_dir_all(dir);
            }
        }
        Ok(())
    }

    pub fn routes(&mut self, workspace: &Path, uid: &str) -> Result<Vec<Route>> {
        Ok(self.entry(workspace, uid)?.data.routes)
    }

    /// `setMockServerResponses`.
    pub fn set_routes(
        &mut self,
        workspace: &Path,
        uid: &str,
        routes: Vec<Route>,
    ) -> Result<Vec<Route>> {
        let mut entry = self.entry(workspace, uid)?;
        entry.data.routes = self.with_uids(&entry.path, routes);
        self.write(&mut entry)?;
        Ok(entry.data.routes)
    }

    /// `saveMockResponse`: a new response is appended; an existing one
    /// (by uid) replaced. Names are unique, case aside.
    pub fn save_response(
        &mut self,
        workspace: &Path,
        uid: &str,
        response: HttpRoute,
    ) -> Result<HttpRoute> {
        let mut entry = self.entry(workspace, uid)?;
        let mut routes = entry.data.routes.clone();
        let index = (!response.uid.is_empty())
            .then(|| routes.iter().position(|r| r.uid() == response.uid))
            .flatten();
        let name = normalized(&response.name);
        let current = index.map(|i| normalized(routes[i].name()));
        let renamed = !name.is_empty() && Some(&name) != current.as_ref();
        if renamed
            && routes
                .iter()
                .any(|r| r.uid() != response.uid && normalized(r.name()) == name)
        {
            bail!("A mock response with this name already exists");
        }
        let saved = match index {
            Some(i) => {
                routes[i] = Route::Http(response.clone());
                response
            }
            None => {
                let mut response = response;
                if response.uid.is_empty() {
                    response.uid = self.resolve_uid(&entry.path, &name_key(&response.name, 1));
                }
                routes.push(Route::Http(response.clone()));
                response
            }
        };
        entry.data.routes = routes;
        self.write(&mut entry)?;
        if index.is_some() && renamed {
            let routes = entry.data.routes.clone();
            self.sync_uids(&entry.path, &routes);
        }
        Ok(saved)
    }

    /// `deleteMockResponse`.
    pub fn delete_response(&mut self, workspace: &Path, uid: &str, response: &str) -> Result<()> {
        let mut entry = self.entry(workspace, uid)?;
        let before = entry.data.routes.len();
        entry.data.routes.retain(|r| r.uid() != response);
        if entry.data.routes.len() == before {
            bail!("Mock response not found.");
        }
        self.write(&mut entry)
    }

    /// `cloneMockServerResponses`: every route of one server, uids anew,
    /// replaces the other's.
    pub fn clone_responses(&mut self, workspace: &Path, from: &str, to: &str) -> Result<usize> {
        let routes: Vec<Route> = self
            .routes(workspace, from)?
            .into_iter()
            .map(|mut r| {
                r.set_uid(String::new());
                r
            })
            .collect();
        Ok(self.set_routes(workspace, to, routes)?.len())
    }
}

/// `resolveSource`.
fn resolve_source(input: &InstanceInput, existing: Option<&Source>) -> Result<Option<Source>> {
    match input.source_type {
        SourceType::Spec => match input.spec_path.as_deref().filter(|p| !p.is_empty()) {
            Some(path) => Ok(Some(Source::Spec(path.into()))),
            None => bail!("API spec path is required."),
        },
        SourceType::Collection => {
            match input.collection_path.as_deref().filter(|p| !p.is_empty()) {
                Some(path) => Ok(Some(Source::Collection(path.into()))),
                None => match existing {
                    Some(Source::Collection(path)) => Ok(Some(Source::Collection(path.clone()))),
                    _ => bail!("Collection path is required."),
                },
            }
        }
        SourceType::Manual => Ok(match existing {
            Some(Source::Unsupported(raw)) => Some(Source::Unsupported(raw.clone())),
            _ => None,
        }),
    }
}
