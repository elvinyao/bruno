use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

// Store only collection-relative paths and view choices. Always reload the
// documents on the scan worker, including after a Git worktree change.
#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Snapshot {
    requests: Vec<(PathBuf, Section)>,
    /// The request tabs still in preview (B19).
    previews: Vec<PathBuf>,
    active: Option<PathBuf>,
    websocket: Option<PathBuf>,
    grpc: Option<PathBuf>,
    git_workspace: Option<bool>,
    page: Page,
    collection: collection::Section,
    settings_section: crate::collconfig::SettingsSection,
    viewed_environment: Option<String>,
    stacked: bool,
}

pub(super) struct Loaded {
    view: Snapshot,
    documents: Vec<(PathBuf, Opened, Option<Section>)>,
    git_root: Option<PathBuf>,
    error: Option<String>,
}

impl Snapshot {
    pub(super) fn load(mut self, root: &Path, tree: &Tree, requested: Option<PathBuf>) -> Loaded {
        let allowed: HashSet<_> = tree
            .rows
            .iter()
            .filter(|row| !row.directory)
            .map(|row| row.path.as_path())
            .collect();
        let mut seen = HashSet::new();
        let mut documents = Vec::new();
        let mut error = None;
        let paths = self
            .requests
            .iter()
            .map(|(path, section)| (path, Some(*section)))
            .chain(
                self.websocket
                    .iter()
                    .chain(&self.grpc)
                    .map(|path| (path, None)),
            );
        for (relative, section) in paths {
            if relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                continue;
            }
            let path = root.join(relative);
            if requested.as_ref() == Some(&path) || !seen.insert(relative) {
                continue;
            }
            if !allowed.contains(path.as_path()) {
                error = Some(format!(
                    "Could not reopen {} — no longer in the collection",
                    relative.display()
                ));
                continue;
            }
            match Opened::read(&path) {
                Ok(doc) => documents.push((path, doc, section)),
                Err(err) => {
                    error = Some(format!("Could not reopen {} — {err:#}", relative.display()))
                }
            }
        }
        if let Some(path) = requested {
            match Opened::read(&path) {
                Ok(doc) => {
                    self.page = match &doc {
                        Opened::Request(_) => {
                            self.active = None;
                            Page::Requests
                        }
                        Opened::WebSocket(_) => Page::WebSocket,
                        Opened::Grpc(_) => Page::Grpc,
                    };
                    documents.push((path, doc, None));
                }
                Err(err) => error = Some(format!("{} — {err:#}", path.display())),
            }
        }
        let git_root = self.git_workspace.map(|workspace| {
            if workspace {
                crate::workspace::workspace_dir(root).unwrap_or_else(|| root.to_owned())
            } else {
                root.to_owned()
            }
        });
        Loaded {
            view: self,
            documents,
            git_root,
            error,
        }
    }
}

impl Snapshot {
    /// B22: point the tabs of migrated files at their `.yml` paths
    /// (Bruno's `remapCollectionTabPaths` with the migration's tabPathMap).
    pub(super) fn remap(&mut self, root: &Path, map: &BTreeMap<PathBuf, PathBuf>) {
        let relative: HashMap<PathBuf, PathBuf> = map
            .iter()
            .filter_map(|(old, new)| {
                Some((
                    old.strip_prefix(root).ok()?.to_owned(),
                    new.strip_prefix(root).ok()?.to_owned(),
                ))
            })
            .collect();
        let fix = |path: &mut PathBuf| {
            if let Some(new) = relative.get(path) {
                path.clone_from(new);
            }
        };
        for (path, _) in &mut self.requests {
            fix(path);
        }
        self.previews.iter_mut().for_each(fix);
        for path in [&mut self.active, &mut self.websocket, &mut self.grpc]
            .into_iter()
            .flatten()
        {
            fix(path);
        }
    }

    /// Come up on the collection's Overview, as Bruno does after a
    /// migration.
    pub(super) fn show_overview(&mut self) {
        self.page = Page::Overview;
        self.collection = collection::Section::Overview;
    }
}

impl App {
    pub(super) fn remember_tabs(&mut self) {
        let Some(view) = self.tab_view() else { return };
        let Some(root) = &self.c.root else { return };
        if self.prefs.tabs.get(root) != Some(&view) {
            self.prefs.tabs.insert(root.clone(), view);
            self.store();
        }
    }

    /// The open tabs and view of the collection in `c`, as stored.
    pub(super) fn tab_view(&self) -> Option<Snapshot> {
        let root = self.c.root.as_ref()?;
        let relative = |p: &Path| p.strip_prefix(root).ok().map(Path::to_owned);
        Some(Snapshot {
            requests: self
                .c
                .tabs
                .iter()
                .filter_map(|tab| Some((relative(tab.path()?)?, tab.section)))
                .collect(),
            previews: self
                .c
                .tabs
                .iter()
                .filter(|tab| tab.preview)
                .filter_map(|tab| relative(tab.path()?))
                .collect(),
            active: self.c.tabs[self.c.active].path().and_then(relative),
            websocket: self.c.ws.doc.path.as_deref().and_then(relative),
            grpc: self.c.grpc.doc.path.as_deref().and_then(relative),
            git_workspace: self.c.git.as_ref().map(|panel| panel.root() != root),
            page: self.c.page,
            collection: self.c.collection_section,
            settings_section: self.c.settings_section,
            viewed_environment: self.c.viewed_environment.clone(),
            stacked: self.stacked,
        })
    }

    pub(super) fn restore_tabs(&mut self, loaded: Loaded) {
        let view = loaded.view;
        // The window's layout follows the collection that comes up active.
        if !self.background {
            self.stacked = view.stacked;
        }
        self.c.collection_section = view.collection;
        self.c.settings_section = view.settings_section;
        self.c.viewed_environment = view.viewed_environment;
        if self.c.git.is_none() {
            self.c.git = loaded.git_root.map(GitPanel::new);
        }
        for (path, doc, section) in loaded.documents {
            match doc {
                Opened::Request(doc) => {
                    // Kept while restoring, so that one preview does not
                    // replace another; the previews are marked after.
                    self.open_document_as(path, *doc, false);
                    if let Some(section) = section {
                        self.c.tabs[self.c.active].section = section;
                    }
                }
                Opened::WebSocket(doc) => self.c.ws.open(doc),
                Opened::Grpc(doc) => self.c.grpc.open(*doc),
            }
        }
        if let Some(root) = &self.c.root {
            for tab in &mut self.c.tabs {
                if let Some(relative) = tab.path().and_then(|p| p.strip_prefix(root).ok()) {
                    if view.previews.iter().any(|p| p == relative) {
                        tab.preview = true;
                    }
                }
            }
        }
        if let (Some(root), Some(active)) = (&self.c.root, view.active) {
            let path = root.join(active);
            if let Some(i) = self.c.tabs.iter().position(|tab| tab.path() == Some(&path)) {
                self.c.active = i;
            }
        }
        self.c.page = match view.page {
            Page::Overview => Page::Overview,
            Page::Git if self.c.git.is_some() => Page::Git,
            Page::WebSocket if self.c.ws.doc.path.is_some() => Page::WebSocket,
            Page::Grpc if self.c.grpc.doc.path.is_some() => Page::Grpc,
            _ if !self.c.tabs[self.c.active].empty() => Page::Requests,
            _ => Page::Overview,
        };
        if loaded.error.is_some() {
            self.error = loaded.error;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reopens_current_files_and_workspace_without_duplicating_tabs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let workspace = bruno_files::paths::canonical(tmp.path())?;
        let root = workspace.join("api");
        fs::create_dir(&root)?;
        fs::write(
            workspace.join("workspace.yml"),
            "info: {type: workspace, name: Demo}\ncollections: [{path: api}]",
        )?;
        let path = root.join("list.bru");
        let mut doc = Document::create(
            &path,
            Request {
                name: "List".into(),
                url: "http://example.org/before".into(),
                ..Default::default()
            },
        )?;
        let mut prefs: Preferences = serde_json::from_str(r#"{"last":null}"#)?;
        prefs.tabs.insert(
            root.clone(),
            Snapshot {
                page: Page::Git,
                git_workspace: Some(true),
                active: Some("list.bru".into()),
                requests: ["list.bru", "gone.bru", "../other.bru", "list.bru"]
                    .into_iter()
                    .map(|name| (name.into(), Section::Headers))
                    .collect(),
                ..Default::default()
            },
        );
        let json = serde_json::to_string(&prefs)?;
        assert!(!json.contains("example.org"));
        let mut prefs: Preferences = serde_json::from_str(&json)?;
        let snapshot = prefs.tabs.remove(&root).unwrap();
        doc.request.url = "http://example.org/after".into();
        doc.save()?;
        let tree = Tree::scan(&root)?;
        let loaded = snapshot.clone().load(&root, &tree, None);
        assert_eq!(loaded.git_root.as_ref(), Some(&workspace));
        assert!(loaded.view.page == Page::Git);
        assert_eq!(loaded.documents.len(), 1);
        assert!(loaded
            .error
            .as_deref()
            .is_some_and(|s| s.contains("gone.bru")));
        let (_, Opened::Request(doc), Some(Section::Headers)) = &loaded.documents[0] else {
            panic!("wrong tab")
        };
        assert_eq!(doc.request.url, "http://example.org/after");
        fs::remove_file(workspace.join("workspace.yml"))?;
        let selected = snapshot.load(&root, &tree, Some(path));
        assert_eq!(selected.git_root.as_ref(), Some(&root));
        assert_eq!(selected.documents.len(), 1);
        assert!(selected.view.page == Page::Requests);
        Ok(())
    }
}
