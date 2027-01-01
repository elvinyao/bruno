//! Workspaces (B14b, D16): the active workspace's open collections are the
//! app's; switching parks the whole set and brings the other workspace's
//! set (or its workspace.yml) in. Also the workspace switcher, its dialogs,
//! Manage Workspace, the workspace's Overview and Environments tabs, the
//! start page, the Open collection modal with Recents, ghost rows of
//! collections listed with a Git remote, and Open in Terminal.
use super::{slots::CollectionState, *};
use crate::{
    sidebar::GhostCommand,
    workspaces::{self as wsm, Known, Member},
};
use anyhow::bail;

/// A workspace switched away from, as it was.
pub(super) struct ParkedWorkspace {
    c: Box<CollectionState>,
    collections: Vec<slots::Open>,
    current: Option<usize>,
    previous: Option<PathBuf>,
    missing: Vec<PathBuf>,
    sort: slots::SortOrder,
    ghosts: Vec<Member>,
}

impl ParkedWorkspace {
    /// The roots of its open collections.
    pub(super) fn collections(&self) -> impl Iterator<Item = &Path> {
        self.collections.iter().map(|open| open.root.as_path())
    }
}

/// The workspace's own tabs (Bruno's workspaceOverview and
/// workspaceEnvironments).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Home {
    Overview,
    Environments,
}

/// The Open collection modal's pages, in menu order.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum OpenPage {
    #[default]
    Recents,
    ChooseFolder,
    Import,
    /// B15c: Sources › My computer.
    MyComputer,
    /// B15c: My computer's Locations sub-page.
    Locations,
    Git,
}

impl OpenPage {
    const ALL: [Self; 5] = [
        Self::Recents,
        Self::ChooseFolder,
        Self::Import,
        Self::MyComputer,
        Self::Git,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::Recents => "Recents",
            Self::ChooseFolder => "Choose folder",
            Self::Import => "Import file or URL",
            Self::MyComputer => "My computer",
            Self::Locations => "Locations",
            Self::Git => "Git",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Recents => "Recents",
            Self::ChooseFolder => "Choose folder",
            Self::Import => "Import",
            Self::MyComputer => "My computer",
            Self::Locations => "Locations",
            Self::Git => "Clone from Git",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Recents => "Collections you recently added to or removed from a workspace",
            Self::ChooseFolder => "Collections from any folder you pick or drop here",
            Self::Import => "Collections from export files and URLs",
            Self::MyComputer | Self::Locations => "",
            Self::Git => "Collections hosted in your GitHub repos or any remote repos",
        }
    }
    /// The page the menu shows as current (a sub-page's parent).
    fn host(self) -> Self {
        match self {
            Self::Locations => Self::MyComputer,
            page => page,
        }
    }
}

/// Bruno's CreateWorkspace form.
#[derive(Default, Clone, Debug)]
pub(super) struct CreateForm {
    pub(super) name: String,
    pub(super) folder: String,
    pub(super) location: String,
    /// The folder name is edited by hand rather than following the name.
    pub(super) editing: bool,
    pub(super) touched: bool,
}

/// A workspace dialog.
#[derive(Clone, Debug)]
pub(super) enum WsDialog {
    Create(CreateForm),
    Rename {
        path: PathBuf,
        old: String,
        name: String,
        touched: bool,
    },
    Remove(Known),
    /// The workspace to remove has unsaved work: remove it anyway?
    RemoveUnsaved(Known),
    ConnectRemote {
        collection: PathBuf,
        name: String,
        initial: Option<String>,
        url: String,
        touched: bool,
    },
    RemoveRemote(Member),
    /// Bruno's ImportWorkspace: a workspace ZIP and where to extract it.
    Import {
        file: Option<PathBuf>,
        location: String,
    },
    /// Bruno's DeleteWorkspaceFolder (TypeToConfirmDeleteModal).
    Delete {
        workspace: Known,
        typed: String,
    },
    /// Bruno's DeleteCollection (TypeToConfirmDeleteModal).
    DeleteCollection {
        root: PathBuf,
        name: String,
        typed: String,
    },
    /// Bruno's MoveToWorkspace, and its ConfirmMoveDrafts when the
    /// collection has unsaved changes.
    Move {
        root: PathBuf,
        name: String,
    },
}

/// The workspace's documentation being edited (Bruno's WorkspaceDocs):
/// the text in the editor, for that workspace only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DocsDraft {
    pub(super) workspace: PathBuf,
    pub(super) text: String,
}

/// The workspace screens' state.
#[derive(Default)]
pub(super) struct WorkspaceUi {
    pub(super) dialog: Option<WsDialog>,
    /// Manage Workspace replaces the main area while shown.
    pub(super) manage: bool,
    /// The workspace's own tab, shown over the collection's.
    pub(super) home: Option<Home>,
    /// The Open collection modal and its page; the page is remembered
    /// for the next open, as Bruno's openCollectionModalOnLastPage.
    pub(super) open_modal: bool,
    pub(super) open_page: OpenPage,
    pub(super) recents_selected: Vec<PathBuf>,
    pub(super) recents_search: String,
    /// The switcher's list, read again when it changes.
    pub(super) known: Option<Vec<Known>>,
    /// Each workspace's open collections as last written to or read from
    /// its workspace.yml: what a sync compares against, so only the
    /// collections opened or closed since are added or taken off.
    pub(super) synced: HashMap<PathBuf, Vec<PathBuf>>,
    /// The Overview's Git remotes by collection, read from workspace.yml
    /// again when the file changes or the app writes it.
    pub(super) overview: Option<OverviewCache>,
    /// The workspace a clone or an import was started in.
    pub(super) clone_origin: Option<PathBuf>,
    /// The Open collection modal's Git page: Bruno's inline clone form
    /// (GitPage › "From Git repo URL").
    pub(super) git_page: Option<bruno_git::CloneDialog>,
    pub(super) import_origin: Option<PathBuf>,
    /// What the main area showed at the end of the last frame.
    pub(super) last_view: Option<ViewKey>,
    /// The workspace's docs while being edited.
    pub(super) docs: Option<DocsDraft>,
    /// The Open collection modal's note about what was dropped on it.
    pub(super) open_note: Option<super::workspace_files::OpenNote>,
    /// Bruno's WelcomeModal while shown (B15b).
    pub(super) welcome: Option<super::welcome::Welcome>,
    /// A workspace import reading and extracting its ZIP off the UI
    /// thread: the new folder, or why it failed.
    pub(super) importing: Option<std::thread::JoinHandle<Result<PathBuf>>>,
    /// A collection's folder on its way to the trash (SH-138).
    pub(super) deleting: Option<(PathBuf, std::thread::JoinHandle<Result<()>>)>,
    /// That delete's outcome once it ended, until its dialog shows it.
    pub(super) deleted: Option<(PathBuf, Result<()>)>,
    /// B15c: the Choose folder search and My computer.
    pub(super) pages: super::open_pages::Pages,
}

/// workspace.yml as the Overview last read it.
pub(super) struct OverviewCache {
    workspace: PathBuf,
    stamp: Option<(std::time::SystemTime, u64)>,
    /// Remote URLs by [`wsm::path_key`] of the collection.
    remotes: HashMap<String, String>,
    /// The workspace's docs.
    docs: String,
}

impl OverviewCache {
    /// The remote of a collection, by [`wsm::path_key`].
    #[cfg(test)]
    pub(super) fn remote_of(&self, key: &str) -> Option<&str> {
        self.remotes.get(key).map(String::as_str)
    }
}

fn file_stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The active collection, its page and tabs: a change means the user went
/// to a collection's page, so the workspace's own tab and Manage
/// Workspace give way.
pub(super) type ViewKey = (u64, Page, usize, usize);

/// The default workspace folder for an app made by a test: one of its
/// own, under the test process's preference folder.
#[cfg(test)]
pub(super) fn test_default_workspace() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    Preferences::path()
        .and_then(|p| p.parent().map(Path::to_owned))
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("default-workspace-{n}"))
}

/// The default workspace folder of the app.
pub(super) fn default_workspace() -> PathBuf {
    #[cfg(test)]
    {
        test_default_workspace()
    }
    #[cfg(not(test))]
    {
        crate::globalenv::default_root()
            .unwrap_or_else(|| std::env::temp_dir().join("bruno-native-default-workspace"))
    }
}

/// A collection's name as its config file gives it, else its folder's.
pub(super) fn collection_name(root: &Path) -> String {
    let folder = || {
        root.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let small = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .filter(|m| m.is_file() && m.len() < 1024 * 1024)
            .and_then(|_| std::fs::read_to_string(p).ok())
    };
    if let Some(text) = small(&root.join("bruno.json")) {
        if let Some(name) = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v["name"].as_str().map(str::to_owned))
            .filter(|n| !n.trim().is_empty())
        {
            return name;
        }
    }
    if let Some(text) = small(&root.join("opencollection.yml")) {
        if let Some(name) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&text)
            .ok()
            .and_then(|v| v["info"]["name"].as_str().map(str::to_owned))
            .filter(|n| !n.trim().is_empty())
        {
            return name;
        }
    }
    folder()
}

/// Whether `event` belongs to `slot`'s collection.
pub(super) fn owns(slot: &CollectionState, event: &Event) -> bool {
    match event {
        Event::Files(id, _) => slot.checking(*id),
        Event::Scan(id, ..) => slot.scanning(*id),
        Event::Validity(id, ..) => slot.validating(*id),
        Event::Saved(id, _)
        | Event::StaleResolved(id, ..)
        | Event::Response(id, ..)
        | Event::Schema(id, ..) => slot.has_tab(*id),
        Event::TabsRefreshed(found) => found.iter().any(|(id, ..)| slot.has_tab(*id)),
        Event::Example(done) => done.root().is_some() && done.root() == slot.root.as_deref(),
        Event::ItemDeleted(done) => slot.root.as_deref() == Some(done.root.as_path()),
        Event::ItemsMoved(done) => slot.root.as_deref() == Some(done.root.as_path()),
        Event::RequestAdded(done) => slot.root.as_deref() == Some(done.root.as_path()),
        Event::VarJob(done) => slot.root.as_deref() == Some(done.root.as_path()),
        _ => false,
    }
}

impl App {
    pub(super) fn view_key(&self) -> ViewKey {
        (self.switches, self.c.page, self.c.active, self.c.tabs.len())
    }

    /// Leave the workspace's own tab once a collection's page comes up.
    pub(super) fn follow_view(&mut self) {
        let key = self.view_key();
        if self.workspace_ui.last_view.is_some_and(|last| last != key) {
            self.workspace_ui.home = None;
            self.workspace_ui.manage = false;
        }
        self.workspace_ui.last_view = Some(key);
    }

    /// Whether the active workspace is the default one.
    pub(super) fn default_active(&self) -> bool {
        self.workspace == self.default_workspace
    }

    /// The workspaces of the switcher, in Bruno's order.
    pub(super) fn known_workspaces(&mut self) -> Vec<Known> {
        if self.workspace_ui.known.is_none() {
            let list = wsm::known(&self.default_workspace, &self.prefs.workspaces);
            self.workspace_ui.known = Some(list);
        }
        let mut list = self.workspace_ui.known.clone().unwrap_or_default();
        // The active one shows even when its file went bad meanwhile.
        if !list.iter().any(|k| k.path == self.workspace) {
            list.push(Known {
                path: self.workspace.clone(),
                name: None,
                default: false,
            });
        }
        wsm::sort(&list, &self.prefs.workspaces)
    }

    pub(super) fn active_workspace(&mut self) -> Known {
        let ws = self.workspace.clone();
        self.known_workspaces()
            .into_iter()
            .find(|k| k.path == ws)
            .unwrap_or(Known {
                path: ws,
                name: None,
                default: false,
            })
    }

    /// The collections a workspace lists: those to open (cloned or not
    /// there any more) and those only known by their Git remote. The
    /// default workspace without a file yet uses the stored open list.
    pub(super) fn workspace_paths(&self, ws: &Path) -> (Vec<PathBuf>, Vec<Member>) {
        match wsm::read(ws) {
            Ok(config) => {
                let (ghosts, open): (Vec<Member>, Vec<Member>) = wsm::members(ws, &config)
                    .into_iter()
                    .partition(Member::not_cloned);
                (open.into_iter().map(|m| m.path).collect(), ghosts)
            }
            // Only the open list of the default workspace itself, from
            // before workspaces were kept.
            Err(_)
                if *ws == self.default_workspace
                    && self.prefs.workspaces.active_workspace_path.is_none() =>
            {
                (self.prefs.open.clone(), Vec::new())
            }
            Err(_) => (Vec::new(), Vec::new()),
        }
    }

    /// The first start with workspaces: the default workspace lists the
    /// collections open before (Bruno's initializeDefaultWorkspace), and
    /// the Bruno workspaces those collections are listed in join the
    /// switcher, since global environments now follow the active
    /// workspace rather than the collection's folder (B4 read them from
    /// there). A toast says where they went, once.
    pub(super) fn migrate_to_workspaces(&mut self) {
        let open = self.prefs.open.clone();
        let default = self.default_workspace.clone();
        if !matches!(wsm::ensure_default(&default, &open), Ok(true)) {
            return;
        }
        let mut found: Vec<PathBuf> = Vec::new();
        for path in &open {
            let Some(ws) = crate::workspace::workspace_dir(path) else {
                continue;
            };
            if wsm::path_key(&ws) == wsm::path_key(&default) || found.contains(&ws) {
                continue;
            }
            found.push(ws);
        }
        // `add` puts each first: keep the order of the open collections.
        for ws in found.iter().rev() {
            self.prefs.workspaces.add(ws);
        }
        self.workspace_ui.known = None;
        let with_globals: Vec<&PathBuf> = found
            .iter()
            .filter(|ws| !crate::globalenv::scan(ws).0.is_empty())
            .collect();
        if let Some(first) = with_globals.first() {
            let name = wsm::read(first)
                .ok()
                .and_then(|c| c.name)
                .unwrap_or_else(|| "Untitled Workspace".into());
            let text = if with_globals.len() == 1 {
                format!(
                    "Global environments now belong to the active workspace. Switch to \"{name}\" to use its global environments."
                )
            } else {
                "Global environments now belong to the active workspace. Switch workspace to use the ones of your collections' workspaces.".into()
            };
            self.toasts.info(text);
        }
        if let Err(e) = self.prefs.save() {
            self.error = Some(format!("Could not save preferences: {e}"));
        }
    }

    /// Write the open collections to the active workspace.yml, as Bruno
    /// adds a collection to its workspace when it is opened, takes it off
    /// when it is removed and reorders the file when the sidebar is
    /// reordered. Only what changed since the last sync is written, so
    /// entries added to the file meanwhile (a git pull) stay.
    pub(super) fn sync_workspace_file(&mut self) {
        let ws = self.workspace.clone();
        let paths = self.open_paths();
        if self.workspace_ui.synced.get(&ws) == Some(&paths) {
            return;
        }
        if self.default_active() {
            if wsm::ensure_default(&ws, &[]).is_err() {
                return;
            }
        } else if !wsm::has_file(&ws) {
            return;
        }
        // Not synced yet in this run: nothing is known to have closed.
        let before = self
            .workspace_ui
            .synced
            .get(&ws)
            .cloned()
            .unwrap_or_default();
        let named: Vec<(PathBuf, String)> = paths
            .iter()
            .map(|p| (p.clone(), collection_name(p)))
            .collect();
        match wsm::set_members(&ws, &before, &named) {
            Ok(changed) => {
                if changed {
                    self.workspace_ui.overview = None;
                }
                self.workspace_ui.synced.insert(ws, paths);
            }
            Err(error) => self.error = Some(format!("Could not update workspace.yml: {error:#}")),
        }
    }

    /// The Overview's Git remotes, by [`wsm::path_key`] of the collection.
    fn workspace_remotes(&mut self) -> &HashMap<String, String> {
        let ws = self.workspace.clone();
        let stamp = file_stamp(&ws.join(wsm::FILE));
        let fresh = self
            .workspace_ui
            .overview
            .as_ref()
            .is_some_and(|c| c.workspace == ws && c.stamp == stamp);
        if !fresh {
            let config = wsm::read(&ws).ok();
            let remotes = config
                .as_ref()
                .map(|config| {
                    wsm::members(&ws, config)
                        .into_iter()
                        .filter_map(|m| Some((wsm::path_key(&m.path), m.remote?)))
                        .collect()
                })
                .unwrap_or_default();
            self.workspace_ui.overview = Some(OverviewCache {
                workspace: ws,
                stamp,
                remotes,
                docs: config.map(|c| c.docs).unwrap_or_default(),
            });
        }
        &self
            .workspace_ui
            .overview
            .as_ref()
            .expect("just filled")
            .remotes
    }

    /// The active workspace's docs as its workspace.yml has them.
    pub(super) fn workspace_docs(&mut self) -> String {
        self.workspace_remotes();
        self.workspace_ui
            .overview
            .as_ref()
            .map(|c| c.docs.clone())
            .unwrap_or_default()
    }

    fn swap_workspace(&mut self, root: &mut PathBuf, set: &mut ParkedWorkspace) {
        // As `swap_slot`: never inside `with_space`, in release builds too.
        assert_eq!(self.env_space, env_space::Space::Collection);
        std::mem::swap(&mut self.workspace, root);
        std::mem::swap(&mut self.c, &mut set.c);
        std::mem::swap(&mut self.collections, &mut set.collections);
        std::mem::swap(&mut self.current, &mut set.current);
        std::mem::swap(&mut self.previous, &mut set.previous);
        std::mem::swap(&mut self.missing, &mut set.missing);
        std::mem::swap(&mut self.collection_sort, &mut set.sort);
        std::mem::swap(&mut self.ghosts, &mut set.ghosts);
    }

    /// Run `f` with parked workspace `i`'s collections in the app's fields.
    pub(super) fn with_workspace<R>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let (mut root, mut set) = self.parked_workspaces.remove(i);
        self.swap_workspace(&mut root, &mut set);
        let background = std::mem::replace(&mut self.workspace_background, true);
        // As with_parked: a panic inside `f` puts the workspaces back first.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.workspace_background = background;
        self.swap_workspace(&mut root, &mut set);
        self.parked_workspaces.insert(i, (root, set));
        result.unwrap_or_else(|payload| std::panic::resume_unwind(payload))
    }

    /// The parked workspace an event belongs to.
    pub(super) fn workspace_owner(&self, event: &Event) -> Option<usize> {
        self.parked_workspaces.iter().position(|(_, set)| {
            owns(&set.c, event)
                || set
                    .collections
                    .iter()
                    .any(|open| open.parked.as_deref().is_some_and(|s| owns(s, event)))
        })
    }

    /// Unsaved work in workspaces switched away from.
    pub(super) fn parked_workspace_drafts(&mut self) -> bool {
        let mut dirty = false;
        for i in 0..self.parked_workspaces.len() {
            dirty |= self.with_workspace(i, |app| app.collection_drafts());
        }
        dirty
    }

    /// Bruno's switchWorkspace: this workspace's collections are parked as
    /// they are, the other's come back as they were, or open from its
    /// workspace.yml with its last active collection.
    pub(super) fn switch_workspace(&mut self, ctx: &egui::Context, target: PathBuf) {
        // As the collections' list: checked in release builds too.
        assert!(
            !self.background && !self.workspace_background,
            "only the active workspace's own code switches workspaces"
        );
        if target == self.workspace || self.items_moving() {
            return;
        }
        self.adopt_current();
        self.remember_tabs();
        self.store();
        let mut empty = match CollectionState::new(self.next()) {
            Ok(slot) => Box::new(slot),
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                return;
            }
        };
        empty.page = Page::Overview;
        let mut root = target.clone();
        let mut set = ParkedWorkspace {
            c: empty,
            collections: Vec::new(),
            current: None,
            previous: None,
            missing: Vec::new(),
            sort: Default::default(),
            ghosts: Vec::new(),
        };
        // `set` now holds this workspace, and the app an empty one.
        self.swap_workspace(&mut root, &mut set);
        self.parked_workspaces.push((root, set));
        match self
            .parked_workspaces
            .iter()
            .position(|(r, _)| *r == target)
        {
            Some(i) => {
                // Its set comes in; the empty one goes.
                let (mut root, mut set) = self.parked_workspaces.remove(i);
                self.swap_workspace(&mut root, &mut set);
            }
            None => {
                let (paths, ghosts) = self.workspace_paths(&target);
                self.ghosts = ghosts;
                let active = self
                    .prefs
                    .workspaces
                    .last_active_collections
                    .get(&target)
                    .cloned();
                self.restore_collections(ctx, paths, active, None);
            }
        }
        self.switches += 1;
        self.workspace_ui.home = self.current.is_none().then_some(Home::Overview);
        self.workspace_ui.last_view = Some(self.view_key());
        if !self.default_active() {
            self.prefs.workspaces.add(&target);
        }
        self.workspace_ui.known = None;
        self.store();
    }

    /// Switch from the menu or Manage Workspace, with Bruno's toast.
    pub(super) fn switch_with_toast(&mut self, ctx: &egui::Context, target: &Known) {
        if target.path == self.workspace || self.items_moving() {
            return;
        }
        self.switch_workspace(ctx, target.path.clone());
        self.toasts
            .success(format!("Switched to {}", target.display_name()));
    }

    /// Bruno's open-workspace: a folder with a valid workspace.yml joins
    /// the list and becomes active.
    pub(super) fn open_workspace(&mut self, ctx: &egui::Context, path: &Path) -> Result<()> {
        let path = wsm::canonical(path);
        wsm::open(&path)?;
        if path != self.default_workspace {
            self.prefs.workspaces.add(&path);
        }
        self.workspace_ui.known = None;
        self.switch_workspace(ctx, path);
        Ok(())
    }

    /// The folder is asked for off the UI thread; it opens in
    /// [`App::picked`] ([`App::workspace_chosen`]).
    pub(super) fn open_workspace_dialog(&mut self, ctx: &egui::Context) {
        let dialog = rfd::FileDialog::new().set_title("Open Workspace");
        crate::picker::open(ctx, Self::open_workspace_id(), move || dialog.pick_folder());
    }

    pub(super) fn open_workspace_id() -> Id {
        Id::new("open-workspace")
    }

    pub(super) fn workspace_chosen(&mut self, ctx: &egui::Context, path: &Path) {
        match self.open_workspace(ctx, path) {
            Ok(()) => self.toasts.success("Workspace opened successfully"),
            Err(error) => self.toasts.error(error.to_string()),
        }
    }

    /// Bruno's createWorkspaceAction.
    pub(super) fn create_workspace(
        &mut self,
        ctx: &egui::Context,
        form: &CreateForm,
    ) -> Result<PathBuf> {
        let dir = wsm::create(form.name.trim(), &form.folder, Path::new(&form.location))?;
        let dir = wsm::canonical(&dir);
        self.prefs.workspaces.add(&dir);
        self.workspace_ui.known = None;
        self.switch_workspace(ctx, dir.clone());
        Ok(dir)
    }

    /// Bruno's renameWorkspaceAction.
    pub(super) fn rename_workspace(&mut self, path: &Path, name: &str) -> Result<()> {
        wsm::rename(path, name)?;
        self.workspace_ui.known = None;
        Ok(())
    }

    /// Whether the workspace Docs being edited are for `path` and differ
    /// from what its workspace.yml holds.
    pub(super) fn docs_draft_of(&self, path: &Path) -> bool {
        self.workspace_ui.docs.as_ref().is_some_and(|draft| {
            draft.workspace == path
                && wsm::read(&draft.workspace)
                    .map(|c| c.docs != draft.text)
                    .unwrap_or(true)
        })
    }

    /// Unsaved work of workspace `path`: request tabs, a Git conflict being
    /// edited, its global environment, .env drafts or its Docs.
    pub(super) fn workspace_drafts(&mut self, path: &Path) -> bool {
        let globals = self
            .parked_globals
            .get(path)
            .is_some_and(env_space::GlobalEnvs::dirty)
            || (self.global.root.as_deref() == Some(path) && self.global.dirty());
        if globals || self.docs_draft_of(path) {
            return true;
        }
        if self.workspace == path {
            return self.collection_drafts();
        }
        match self.parked_workspaces.iter().position(|(r, _)| r == path) {
            Some(i) => self.with_workspace(i, |app| app.collection_drafts()),
            None => false,
        }
    }

    /// Bruno's closeWorkspaceAction: the workspace leaves the list (its
    /// files stay); the default one comes up when it was active. With
    /// unsaved work in it, nothing happens until the user says to discard
    /// it (as quitting asks): `false` then, and the question is shown.
    pub(super) fn close_workspace(&mut self, ctx: &egui::Context, path: &Path) -> Result<bool> {
        if path == self.default_workspace {
            bail!("Cannot remove the default workspace");
        }
        if self.workspace_drafts(path) {
            let known = self
                .known_workspaces()
                .into_iter()
                .find(|k| k.path == path)
                .unwrap_or(Known {
                    path: path.to_owned(),
                    name: None,
                    default: false,
                });
            self.workspace_ui.dialog = Some(WsDialog::RemoveUnsaved(known));
            return Ok(false);
        }
        self.close_workspace_now(ctx, path)?;
        Ok(true)
    }

    /// Remove workspace `path` from the list, dropping its unsaved work.
    pub(super) fn close_workspace_now(&mut self, ctx: &egui::Context, path: &Path) -> Result<()> {
        if path == self.default_workspace {
            bail!("Cannot remove the default workspace");
        }
        if self.workspace == path {
            if self.side_state.move_jobs > 0 {
                bail!("Wait for the items to finish moving");
            }
            self.switch_workspace(ctx, self.default_workspace.clone());
        }
        self.parked_workspaces.retain(|(root, _)| root != path);
        self.parked_globals.remove(path);
        self.prefs.global_environments.remove(path);
        self.prefs.workspaces.remove(path);
        self.workspace_ui.known = None;
        self.store();
        Ok(())
    }

    /// Bruno's Recents: a collection the user opened or closed.
    pub(super) fn record_recent(&mut self, items: &[(PathBuf, String)]) {
        if wsm::record(&mut self.prefs.recent_collections, items, wsm::now_ms()) {
            if let Err(e) = self.prefs.save() {
                self.error = Some(format!("Could not save preferences: {e}"));
            }
        }
    }

    /// Open the system terminal at `dir`, as Bruno's "Open in Terminal"
    /// opens its own terminal there.
    pub(super) fn open_in_terminal(&mut self, dir: &Path) {
        if let Err(error) = wsm::open_terminal(dir) {
            self.toasts.error(format!("{error:#}"));
        }
    }

    /// Bruno's Open in Terminal shortcut: the focused sidebar folder, else
    /// the collection or folder whose settings are shown, else the
    /// workspace. A focused request does nothing.
    pub(super) fn terminal_shortcut(&mut self, ctx: &egui::Context) {
        match self.shell.focused(ctx) {
            Some((path, true)) => {
                self.open_in_terminal(&path);
                return;
            }
            Some((_, false)) => return,
            None => {}
        }
        let dir = match self.c.page {
            _ if self.workspace_ui.home.is_some() || self.workspace_ui.manage => None,
            Page::Overview => self.c.root.clone(),
            Page::Folder => self.c.folder.as_ref().map(|page| page.dir.clone()),
            _ => None,
        }
        .unwrap_or_else(|| self.workspace.clone());
        self.open_in_terminal(&dir);
    }

    /// Bruno's "Git (workspace)": the Git page at the workspace folder.
    pub(super) fn show_workspace_git(&mut self) {
        if self.default_active() {
            return;
        }
        let ws = self.workspace.clone();
        self.workspace_ui.home = None;
        if self.c.root.is_some() {
            self.show_git();
            if self.c.git.as_ref().is_some_and(|g| g.root() != ws) {
                let next = match self.c.other_git.take() {
                    Some(mut saved) if saved.root() == ws => {
                        saved.refresh();
                        saved
                    }
                    _ => GitPanel::new(ws),
                };
                self.c.other_git = self.c.git.replace(next);
            }
        } else {
            self.c.git = Some(GitPanel::new(ws));
            self.c.page = Page::Git;
        }
    }

    /// Bruno's Open collection modal, on `page` or the last one.
    pub(super) fn open_collection_modal(&mut self, page: Option<OpenPage>) {
        let page = page.unwrap_or(self.workspace_ui.open_page);
        match page {
            OpenPage::Import => {
                self.workspace_ui.open_page = page;
                self.workspace_ui.open_modal = false;
                self.open_collection_import();
            }
            OpenPage::Git => {
                self.cancel_folder_search();
                if self.workspace_ui.git_page.is_none() {
                    let location = self.prefs.app.general.default_location.clone();
                    self.workspace_ui.git_page = Some(bruno_git::CloneDialog::new(location));
                }
                if self.workspace_ui.open_page != page || !self.workspace_ui.open_modal {
                    self.workspace_ui.open_note = None;
                }
                self.workspace_ui.open_page = page;
                self.workspace_ui.open_modal = true;
            }
            _ => {
                if wsm::prune(&mut self.prefs.recent_collections) {
                    let _ = self.prefs.save();
                }
                // Another page stops a running folder search; the first
                // visit to My computer starts its scan (B15c).
                if page != OpenPage::ChooseFolder {
                    self.cancel_folder_search();
                }
                if page == OpenPage::MyComputer
                    && self.workspace_ui.pages.scan_state == super::open_pages::ScanState::Idle
                {
                    self.scan_my_computer();
                }
                if self.workspace_ui.open_page != page || !self.workspace_ui.open_modal {
                    self.workspace_ui.open_note = None;
                }
                self.workspace_ui.open_page = page;
                self.workspace_ui.open_modal = true;
                self.workspace_ui.recents_selected.clear();
                self.workspace_ui.recents_search.clear();
            }
        }
    }

    /// Import Collection, whose result opens in this workspace.
    pub(super) fn open_collection_import(&mut self) {
        self.workspace_ui.import_origin = Some(self.workspace.clone());
        self.transfer.open_import();
    }

    /// Open collections that a clone or an import started in workspace
    /// `origin` made: there, even when another workspace is active now
    /// (they come up when the user switches back), else here.
    pub(super) fn open_in_workspace(
        &mut self,
        ctx: &egui::Context,
        origin: Option<PathBuf>,
        paths: Vec<PathBuf>,
    ) {
        let parked = origin
            .filter(|ws| *ws != self.workspace)
            .and_then(|ws| self.parked_workspaces.iter().position(|(r, _)| *r == ws));
        match parked {
            Some(i) => {
                let ctx = ctx.clone();
                self.with_workspace(i, move |app| {
                    app.open_several_now(&ctx, paths);
                    app.store();
                });
                self.store();
            }
            None => self.request_open_several(ctx, paths),
        }
    }

    /// The ghost row's and the overview's "Clone from Git".
    pub(super) fn clone_remote(&mut self, remote: &str) {
        let location = self.prefs.app.general.default_location.clone();
        self.git_clone = Some(bruno_git::CloneDialog::new(location).with_url(remote));
    }

    /// The workspace menu (Bruno's AppTitleBar workspace dropdown).
    pub(super) fn workspace_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(220.);
        let list = self.known_workspaces();
        let mut chosen: Option<Known> = None;
        let mut pin: Option<PathBuf> = None;
        for workspace in &list {
            let active = workspace.path == self.workspace;
            ui.horizontal(|ui| {
                let response = ui
                    .add(
                        Button::new(workspace.display_name())
                            .selected(active)
                            .frame_when_inactive(false)
                            .min_size(vec2(150., 22.)),
                    )
                    .on_hover_text(workspace.path.display().to_string());
                if response.clicked() {
                    chosen = Some(workspace.clone());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if active {
                        let pos = ui.allocate_space(vec2(16., 16.)).1.center();
                        Icon::Check.paint(ui, pos, 15., accent());
                    }
                    if !workspace.default {
                        let pinned = self.prefs.workspaces.pinned(&workspace.path);
                        let (label, tip) = if pinned {
                            ("Unpin", "Unpin workspace")
                        } else {
                            ("Pin", "Pin workspace")
                        };
                        if ui
                            .add(Button::new(RichText::new(label).size(11.)).frame(false))
                            .on_hover_text(tip)
                            .clicked()
                        {
                            pin = Some(workspace.path.clone());
                        }
                    }
                });
            });
        }
        ui.separator();
        ui.label(RichText::new("Workspaces").size(11.).color(muted()));
        let ctx = ui.ctx().clone();
        if ui.button("Create workspace").clicked() {
            self.open_create_workspace();
            ui.close();
        }
        if ui.button("Open workspace").clicked() {
            ui.close();
            self.open_workspace_dialog(&ctx);
        }
        if ui.button("Import workspace").clicked() {
            ui.close();
            self.open_import_workspace(None);
        }
        if ui.button("Manage workspaces").clicked() {
            self.workspace_ui.manage = true;
            ui.close();
        }
        if let Some(path) = pin {
            self.prefs.workspaces.toggle_pin(&path);
            let _ = self.prefs.save();
        }
        if let Some(target) = chosen {
            ui.close();
            self.switch_with_toast(&ctx, &target);
        }
    }

    pub(super) fn open_create_workspace(&mut self) {
        self.workspace_ui.dialog = Some(WsDialog::Create(CreateForm {
            location: self.prefs.app.general.default_location.clone(),
            ..Default::default()
        }));
    }

    /// Bruno's ManageWorkspace page.
    pub(super) fn manage_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if ui
                .add(Button::new(RichText::new("←").size(16.)).frame(false))
                .on_hover_text("Back")
                .clicked()
            {
                self.workspace_ui.manage = false;
            }
            ui.label(RichText::new("Manage Workspace").font(bold(15.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("+ Create Workspace").clicked() {
                    self.open_create_workspace();
                }
            });
        });
        ui.add_space(12.);
        let list = self.known_workspaces();
        if list.is_empty() {
            ui.label(RichText::new("No workspaces found").color(muted()));
            return;
        }
        let mut action: Option<(&str, Known)> = None;
        ScrollArea::vertical().show(ui, |ui| {
            for workspace in &list {
                Frame::new()
                    .fill(lift())
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    let pos = ui.allocate_space(vec2(14., 14.)).1.center();
                                    if workspace.default {
                                        crate::theme::Glyph::Lock.paint_in(ui, pos, 13., muted());
                                    } else {
                                        Icon::Box.paint(ui, pos, 13., muted());
                                    }
                                    ui.label(RichText::new(workspace.display_name()).strong());
                                    if workspace.default {
                                        ui.label(RichText::new("Default").size(11.).color(muted()));
                                    }
                                });
                                ui.label(
                                    RichText::new(workspace.path.display().to_string())
                                        .size(11.)
                                        .color(muted()),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !workspace.default {
                                    let more = Icon::Dots.button(ui, "More actions");
                                    Popup::menu(&more).show(|ui| {
                                        for (id, label) in [
                                            ("terminal", "Open in Terminal"),
                                            ("rename", "Rename"),
                                            ("remove", "Remove"),
                                        ] {
                                            if ui.button(label).clicked() {
                                                action = Some((id, workspace.clone()));
                                            }
                                        }
                                    });
                                    if ui.button(crate::fsops::reveal_label()).clicked() {
                                        action = Some(("reveal", workspace.clone()));
                                    }
                                }
                                if ui.button("Open").clicked() {
                                    action = Some(("open", workspace.clone()));
                                }
                            });
                        });
                    });
                ui.add_space(6.);
            }
        });
        let Some((id, workspace)) = action else {
            return;
        };
        match id {
            "open" => {
                self.workspace_ui.manage = false;
                self.switch_with_toast(&ctx, &workspace);
            }
            "reveal" => {
                if crate::fsops::reveal(&workspace.path).is_err() {
                    self.toasts.error("Error opening the folder");
                }
            }
            "terminal" => self.open_in_terminal(&workspace.path.clone()),
            "rename" => {
                let name = workspace.name.clone().unwrap_or_default();
                self.workspace_ui.dialog = Some(WsDialog::Rename {
                    path: workspace.path.clone(),
                    old: name.clone(),
                    name,
                    touched: false,
                });
            }
            _ => {
                if workspace.default {
                    self.toasts.error("Cannot remove the default workspace");
                } else {
                    self.workspace_ui.dialog = Some(WsDialog::Remove(workspace));
                }
            }
        }
    }

    /// The workspace dialogs.
    pub(super) fn workspace_dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.workspace_ui.dialog.clone() else {
            return;
        };
        let mut next = Some(dialog);
        let mut close = false;
        let mut replace = None;
        match next.as_mut().unwrap() {
            WsDialog::Create(form) => {
                let mut submit = false;
                let mut browse = false;
                let modal = Modal::new(Id::new("create-workspace")).show(ctx, |ui| {
                    ui.set_width(460.);
                    ui.label(RichText::new("Create Workspace").size(15.).strong());
                    ui.label(
                        RichText::new(
                            "Give your new workspace a name and choose its type to get started.",
                        )
                        .size(12.)
                        .color(muted()),
                    );
                    ui.add_space(10.);
                    let errors = wsm::create_errors(&form.name, &form.folder, &form.location);
                    let error = |field: &str| {
                        errors
                            .iter()
                            .find(|(f, _)| *f == field)
                            .map(|(_, e)| e.clone())
                    };
                    ui.label(RichText::new("Name").strong());
                    let before = form.name.clone();
                    let input = ui.add(
                        TextEdit::singleline(&mut form.name)
                            .id(Id::new("workspace-name"))
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|m| m.focused().is_none()) && form.name.is_empty() {
                        input.request_focus();
                    }
                    if form.name != before && !form.editing {
                        form.folder = crate::fsops::sanitize_name(&form.name);
                    }
                    if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    if form.touched {
                        if let Some(e) = error("name") {
                            ui.colored_label(red(), e);
                        }
                    }
                    if !form.name.trim().is_empty() {
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Folder Name").strong()).on_hover_text(
                                "The name of the folder used to store the workspace.\n\nYou can choose a folder name different from your workspace's name or one compatible with filesystem rules.",
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (label, tip) = if form.editing {
                                    ("↺", "Follow the name")
                                } else {
                                    ("✎", "Edit")
                                };
                                if ui.add(Button::new(label).frame(false)).on_hover_text(tip).clicked() {
                                    form.editing = !form.editing;
                                    if !form.editing {
                                        form.folder = crate::fsops::sanitize_name(&form.name);
                                    }
                                }
                            });
                        });
                        if form.editing {
                            ui.add(
                                TextEdit::singleline(&mut form.folder)
                                    .desired_width(f32::INFINITY),
                            );
                        } else {
                            let shown = Path::new(&form.location).join(&form.folder);
                            ui.label(
                                RichText::new(shown.display().to_string())
                                    .size(12.)
                                    .color(muted()),
                            );
                        }
                        if form.touched {
                            if let Some(e) = error("folder") {
                                ui.colored_label(red(), e);
                            }
                        }
                    }
                    ui.add_space(8.);
                    ui.label(RichText::new("Location").strong()).on_hover_text(
                        "Bruno stores your workspaces on your computer's filesystem.\n\nChoose the location where you want to store this workspace.",
                    );
                    let mut location = form.location.clone();
                    if ui
                        .add(
                            TextEdit::singleline(&mut location)
                                .interactive(false)
                                .desired_width(f32::INFINITY),
                        )
                        .clicked()
                    {
                        browse = true;
                    }
                    if ui.link("Browse").clicked() {
                        browse = true;
                    }
                    if form.touched {
                        if let Some(e) = error("location") {
                            ui.colored_label(red(), e);
                        }
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new("Create Workspace").color(on_accent()).strong(),
                                    )
                                    .fill(accent())
                                    .stroke(Stroke::NONE)
                                    .corner_radius(4),
                                )
                                .clicked()
                            {
                                submit = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                if modal.should_close() {
                    close = true;
                }
                let browse_id = Id::new("create-workspace-location");
                if browse {
                    let dialog = rfd::FileDialog::new();
                    crate::picker::open(ctx, browse_id, move || dialog.pick_folder());
                }
                if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, browse_id) {
                    form.location = dir.to_string_lossy().into_owned();
                }
                if submit {
                    form.touched = true;
                    if wsm::create_errors(&form.name, &form.folder, &form.location).is_empty() {
                        let form = form.clone();
                        match self.create_workspace(ctx, &form) {
                            Ok(_) => {
                                self.toasts.success("Workspace created!");
                                close = true;
                            }
                            Err(error) => self.toasts.error(format!(
                                "An error occurred while creating the workspace\n{error:#}"
                            )),
                        }
                    }
                }
            }
            WsDialog::Rename {
                path,
                old,
                name,
                touched,
            } => {
                let mut submit = false;
                let modal = Modal::new(Id::new("rename-workspace")).show(ctx, |ui| {
                    ui.set_width(420.);
                    ui.label(RichText::new("Rename Workspace").size(15.).strong());
                    ui.add_space(10.);
                    ui.label(RichText::new("Workspace Name").strong());
                    let input = ui.add(
                        TextEdit::singleline(name)
                            .id(Id::new("rename-workspace-name"))
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|m| m.focused().is_none()) && !*touched && name == old {
                        input.request_focus();
                    }
                    if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    if *touched {
                        if let Some(e) = rename_error(name) {
                            ui.colored_label(red(), e);
                        }
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new("Rename").color(on_accent()).strong(),
                                    )
                                    .fill(accent())
                                    .stroke(Stroke::NONE)
                                    .corner_radius(4),
                                )
                                .clicked()
                            {
                                submit = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                if modal.should_close() {
                    close = true;
                }
                if submit {
                    *touched = true;
                    if rename_error(name).is_none() {
                        let new = name.trim().to_owned();
                        if new == *old {
                            close = true;
                        } else {
                            match self.rename_workspace(&path.clone(), &new) {
                                Ok(()) => close = true,
                                Err(error) => self.toasts.error(format!("{error:#}")),
                            }
                        }
                    }
                }
            }
            WsDialog::Remove(workspace) => {
                let mut confirm = false;
                let modal = Modal::new(Id::new("remove-workspace")).show(ctx, |ui| {
                    ui.set_width(380.);
                    ui.label(RichText::new("Remove Workspace").size(15.).strong());
                    ui.add_space(10.);
                    ui.horizontal(|ui| {
                        let pos = ui.allocate_space(vec2(18., 18.)).1.center();
                        Icon::Folder.paint(ui, pos, 17., ink());
                        ui.label(RichText::new(workspace.display_name()).strong());
                    });
                    ui.label(
                        RichText::new(workspace.path.display().to_string()).size(11.),
                    );
                    ui.add_space(10.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label("Are you sure you want to remove workspace ");
                        ui.label(RichText::new(workspace.display_name()).strong());
                        ui.label("?");
                    });
                    ui.add_space(10.);
                    ui.label(
                        "The workspace will still be available in the file system and can be re-opened later.",
                    );
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("Remove").color(on_accent()).strong())
                                        .fill(red())
                                        .stroke(Stroke::NONE)
                                        .corner_radius(4),
                                )
                                .clicked()
                            {
                                confirm = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                if modal.should_close() {
                    close = true;
                }
                if confirm {
                    close = true;
                    let path = workspace.path.clone();
                    match self.close_workspace(ctx, &path) {
                        Ok(true) => {}
                        // It asks about the unsaved work next.
                        Ok(false) => replace = self.workspace_ui.dialog.take(),
                        Err(error) => self.toasts.error(error.to_string()),
                    }
                }
            }
            WsDialog::RemoveUnsaved(workspace) => {
                let mut discard = false;
                let modal = Modal::new(Id::new("remove-workspace-unsaved")).show(ctx, |ui| {
                    ui.set_width(420.);
                    crate::theme::hold_on(ui, 26., accent());
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label(RichText::new(workspace.display_name()).strong());
                        ui.label(" has unsaved changes. Removing it closes them without saving.");
                    });
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                Button::new(
                                    RichText::new("Don't Save").color(on_accent()).strong(),
                                )
                                .fill(red())
                                .stroke(Stroke::NONE)
                                .corner_radius(4),
                            )
                            .clicked()
                        {
                            discard = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                if modal.should_close() {
                    close = true;
                }
                if discard {
                    close = true;
                    let path = workspace.path.clone();
                    if let Err(error) = self.close_workspace_now(ctx, &path) {
                        self.toasts.error(error.to_string());
                    }
                }
            }
            WsDialog::ConnectRemote {
                collection,
                name,
                initial,
                url,
                touched,
            } => {
                let mut submit = false;
                let title = if initial.is_some() {
                    "Update Git Remote"
                } else {
                    "Connect to Git"
                };
                let modal = Modal::new(Id::new("connect-git-remote")).show(ctx, |ui| {
                    ui.set_width(440.);
                    ui.label(RichText::new(title).size(15.).strong());
                    ui.add_space(8.);
                    if initial.is_none() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.label("Linking ");
                            ui.label(RichText::new(name.as_str()).strong());
                            ui.label(" to a remote Git repository.");
                        });
                        ui.label(
                            RichText::new(
                                "The URL is saved in workspace.yml only. Your collection files on disk are not modified.",
                            )
                            .size(12.)
                            .color(muted()),
                        );
                        ui.add_space(8.);
                    }
                    ui.label(RichText::new("Git Remote URL").strong());
                    let input = ui.add(
                        TextEdit::singleline(url)
                            .id(Id::new("git-remote-url"))
                            .hint_text("https://github.com/owner/repo")
                            .desired_width(f32::INFINITY),
                    );
                    if ui.memory(|m| m.focused().is_none()) && url.is_empty() {
                        input.request_focus();
                    }
                    if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    if *touched {
                        if let Some(e) = wsm::remote_error(url) {
                            ui.colored_label(red(), e);
                        }
                    }
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = if initial.is_some() { "Update" } else { "Connect" };
                            if ui
                                .add(
                                    Button::new(RichText::new(label).color(on_accent()).strong())
                                        .fill(accent())
                                        .stroke(Stroke::NONE)
                                        .corner_radius(4),
                                )
                                .clicked()
                            {
                                submit = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                if modal.should_close() {
                    close = true;
                }
                if submit {
                    *touched = true;
                    if wsm::remote_error(url).is_none() {
                        let ws = self.workspace.clone();
                        match wsm::set_remote(&ws, collection, url) {
                            Ok(()) => {
                                self.toasts.success("Git remote connected");
                                self.reload_ghosts();
                                close = true;
                            }
                            Err(error) => self.toasts.error(error.to_string()),
                        }
                    }
                }
            }
            other @ (WsDialog::Import { .. }
            | WsDialog::Delete { .. }
            | WsDialog::DeleteCollection { .. }
            | WsDialog::Move { .. }) => {
                if self.files_dialog(ctx, other) {
                    close = true;
                }
            }
            WsDialog::RemoveRemote(member) => {
                let mut confirm = false;
                let modal = Modal::new(Id::new("remove-git-remote")).show(ctx, |ui| {
                    ui.set_width(420.);
                    ui.label(RichText::new("Remove Git Remote").size(15.).strong());
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label("Disconnect ");
                        ui.label(RichText::new(member.name.as_str()).strong());
                        ui.label(" from its Git remote?");
                    });
                    if let Some(remote) = &member.remote {
                        ui.label(RichText::new(remote).monospace().size(11.).color(muted()));
                    }
                    ui.add_space(6.);
                    ui.label(
                        RichText::new(
                            "This only removes the remote URL from workspace.yml. Local collection files and any .git folder are left untouched.",
                        )
                        .size(11.)
                        .color(muted()),
                    );
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(RichText::new("Remove").color(on_accent()).strong())
                                        .fill(accent())
                                        .stroke(Stroke::NONE)
                                        .corner_radius(4),
                                )
                                .clicked()
                            {
                                confirm = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                if modal.should_close() {
                    close = true;
                }
                if confirm {
                    close = true;
                    let ws = self.workspace.clone();
                    match wsm::clear_remote(&ws, &member.path) {
                        Ok(()) => {
                            self.toasts.success("Git remote removed");
                            self.reload_ghosts();
                        }
                        Err(error) => self.toasts.error(error.to_string()),
                    }
                }
            }
        }
        self.workspace_ui.dialog = replace.or(if close { None } else { next });
    }

    /// Read the active workspace's ghost rows again after its file changed.
    pub(super) fn reload_ghosts(&mut self) {
        let ws = self.workspace.clone();
        self.ghosts = self.workspace_paths(&ws).1;
        self.workspace_ui.overview = None;
    }

    /// A ghost row's menu command.
    pub(super) fn ghost_command(
        &mut self,
        ctx: &egui::Context,
        member: &Member,
        command: GhostCommand,
    ) {
        let remote = member.remote.clone().unwrap_or_default();
        match command {
            GhostCommand::Clone => self.clone_remote(&remote),
            GhostCommand::CopyUrl => {
                ctx.copy_text(remote);
                self.toasts.success("Git URL copied");
            }
            GhostCommand::RemoveRemote => {
                self.workspace_ui.dialog = Some(WsDialog::RemoveRemote(member.clone()));
            }
        }
    }

    /// The workspace's Overview and Environments tabs.
    pub(super) fn workspace_home(&mut self, ui: &mut Ui, home: Home) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            for (tab_home, title) in [
                (Home::Overview, "Overview"),
                (Home::Environments, "Environments"),
            ] {
                if tab(ui, title, tab_home == home).clicked() {
                    self.workspace_ui.home = Some(tab_home);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Icon::X.button(ui, "Close").clicked() {
                    self.workspace_ui.home = None;
                }
                self.workspace_actions_menu(ui);
            });
        });
        ui.add_space(12.);
        match home {
            Home::Environments => {
                self.global.watch();
                self.with_space(env_space::Space::Global, |app| app.environments(ui));
            }
            Home::Overview => self.workspace_overview(ui),
        }
    }

    /// Bruno's WorkspaceOverview: counts, quick actions and the list.
    pub(super) fn workspace_overview_main(&mut self, ui: &mut Ui) {
        self.global.watch();
        let ctx = ui.ctx().clone();
        let count = self.collections.len() + self.ghosts.len();
        ui.horizontal(|ui| {
            for (value, label) in [
                (count, "Collections"),
                (self.global.files.len(), "Environments"),
            ] {
                Frame::new()
                    .fill(lift())
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(value.to_string()).font(bold(20.)));
                            ui.label(RichText::new(label).size(12.).color(muted()));
                        });
                    });
            }
        });
        ui.add_space(14.);
        ui.label(RichText::new("Quick Actions").font(bold(13.)));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.shell.creating.is_none(),
                    Button::new("Create Collection"),
                )
                .clicked()
            {
                self.start_inline_create();
            }
            if ui.button("Open Collection").clicked() {
                self.open_collection_modal(Some(OpenPage::ChooseFolder));
            }
            if ui.button("Import Collection").clicked() {
                self.open_collection_modal(Some(OpenPage::Import));
            }
        });
        ui.add_space(14.);
        ui.label(RichText::new("Collections").font(bold(13.)));
        ui.add_space(4.);
        let mut cards: Vec<Card> = self
            .sidebar_order()
            .into_iter()
            .map(|i| Card {
                name: self.collection_title(i),
                path: self.collections[i].root.clone(),
                state: CardState::Open(i),
                remote: None,
            })
            .collect();
        let remotes = self.workspace_remotes();
        for card in &mut cards {
            card.remote = remotes.get(&wsm::path_key(&card.path)).cloned();
        }
        cards.extend(self.missing.iter().map(|path| {
            Card {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path: path.clone(),
                state: CardState::Failed,
                remote: None,
            }
        }));
        cards.extend(self.ghosts.iter().map(|m| Card {
            name: m.name.clone(),
            path: m.path.clone(),
            state: CardState::NotCloned,
            remote: m.remote.clone(),
        }));
        if cards.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(16.);
                let pos = ui.allocate_space(vec2(32., 32.)).1.center();
                Icon::Box.paint(ui, pos, 30., muted());
                ui.label(RichText::new("No collections yet").font(bold(14.)));
                ui.label(
                    RichText::new(
                        "Create your first collection or open an existing one to get started.",
                    )
                    .color(muted()),
                );
            });
            return;
        }
        let default = self.default_active();
        let mut action: Option<(Card, CardAction)> = None;
        ScrollArea::vertical().show(ui, |ui| {
            for card in &cards {
                let frame = Frame::new()
                    .fill(lift())
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    let pos = ui.allocate_space(vec2(18., 18.)).1.center();
                                    Icon::Box.paint(ui, pos, 16., ink());
                                    ui.label(RichText::new(&card.name).strong());
                                    if !default && card.remote.is_some() {
                                        ui.label(RichText::new("Git").size(10.).color(muted()));
                                    }
                                    match card.state {
                                        CardState::Failed => {
                                            ui.label(
                                                RichText::new("Failed to open")
                                                    .size(10.)
                                                    .color(red()),
                                            );
                                        }
                                        CardState::NotCloned => {
                                            ui.label(
                                                RichText::new("Not cloned")
                                                    .size(10.)
                                                    .color(accent()),
                                            );
                                        }
                                        CardState::Open(_) => {}
                                    }
                                });
                                ui.label(
                                    RichText::new(card.path.display().to_string())
                                        .size(11.)
                                        .color(muted()),
                                );
                                if let (false, Some(remote)) = (default, &card.remote) {
                                    ui.label(RichText::new(remote).size(11.).color(muted()));
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let more = Icon::Dots.button(ui, "More actions");
                                Popup::menu(&more).width(170.).show(|ui| {
                                    for (label, what) in card_menu(card, default) {
                                        let enabled = what != CardAction::Delete
                                            || crate::wsops::TRASH_AVAILABLE;
                                        let button = ui.add_enabled(enabled, Button::new(label));
                                        if button.clicked() {
                                            action = Some((card.clone(), what));
                                        }
                                        button.on_disabled_hover_text(crate::wsops::NO_TRASH_HINT);
                                    }
                                });
                            });
                        });
                    });
                if frame.response.interact(Sense::click()).clicked() && action.is_none() {
                    action = Some((card.clone(), CardAction::Open));
                }
                ui.add_space(6.);
            }
        });
        if let Some((card, what)) = action {
            self.card_action(&ctx, card, what);
        }
    }

    fn card_action(&mut self, ctx: &egui::Context, card: Card, what: CardAction) {
        let member = Member {
            name: card.name.clone(),
            path: card.path.clone(),
            remote: card.remote.clone(),
        };
        match (what, card.state) {
            (
                CardAction::Open | CardAction::Rename | CardAction::Share | CardAction::Reveal,
                CardState::Open(i),
            ) if Some(i) != self.current && self.items_moving() => {}
            (CardAction::Open, CardState::Open(i)) => {
                self.workspace_ui.home = None;
                self.activate(i);
                self.c.sidebar.expand_collection();
            }
            (CardAction::Open, CardState::NotCloned) => self.toasts.error(format!(
                "Collection \"{}\" needs to be cloned first",
                card.name
            )),
            (CardAction::Open, CardState::Failed) => self.toasts.error(format!(
                "Collection \"{}\" does not exist on disk",
                card.name
            )),
            (CardAction::Rename | CardAction::Share | CardAction::Reveal, CardState::Open(i)) => {
                self.workspace_ui.home = None;
                self.activate(i);
                let command = match what {
                    CardAction::Rename => crate::sidebar::Command::Rename,
                    CardAction::Share => crate::sidebar::Command::Share,
                    _ => crate::sidebar::Command::Reveal,
                };
                self.root_command(ctx, command);
            }
            (CardAction::CopyUrl, _) => {
                self.ghost_command(ctx, &member, GhostCommand::CopyUrl);
            }
            (CardAction::Connect, CardState::Open(_)) => {
                self.workspace_ui.dialog = Some(WsDialog::ConnectRemote {
                    collection: card.path.clone(),
                    name: card.name.clone(),
                    initial: card.remote.clone(),
                    url: card.remote.clone().unwrap_or_default(),
                    touched: false,
                });
            }
            (CardAction::Connect, _) => self
                .toasts
                .error("Cannot connect a Git remote to a collection that is not present locally"),
            (CardAction::RemoveRemote, _) => {
                self.workspace_ui.dialog = Some(WsDialog::RemoveRemote(member));
            }
            (CardAction::Clone, _) => self.clone_remote(card.remote.as_deref().unwrap_or("")),
            (CardAction::Remove, CardState::Open(i)) => {
                let root = self.collections[i].root.clone();
                self.request_remove(vec![root]);
            }
            (CardAction::Delete, CardState::Open(_)) if !crate::wsops::TRASH_AVAILABLE => {
                self.toasts.error(crate::wsops::NO_TRASH_HINT);
            }
            (CardAction::Delete, CardState::Open(_)) => {
                self.workspace_ui.dialog = Some(WsDialog::DeleteCollection {
                    root: card.path.clone(),
                    name: card.name.clone(),
                    typed: String::new(),
                });
            }
            (CardAction::Remove, CardState::Failed) => {
                self.missing.retain(|p| *p != card.path);
                self.store();
                self.toasts.success("Collection removed from workspace");
            }
            (CardAction::Remove, CardState::NotCloned) => {
                self.ghosts.retain(|g| g.path != card.path);
                let ws = self.workspace.clone();
                // Take the entry off the file itself: it is not open.
                let key = wsm::path_key(&card.path);
                let result = wsm::read(&ws).and_then(|mut config| {
                    config.collections.retain(|e| {
                        e.path
                            .as_deref()
                            .is_none_or(|p| wsm::path_key(&wsm::resolve(&ws, p)) != key)
                    });
                    wsm::write(&ws, &config)
                });
                match result {
                    Ok(()) => self.toasts.success("Collection removed from workspace"),
                    Err(error) => self.toasts.error(format!(
                        "An error occurred while removing the collection: {error:#}"
                    )),
                }
                self.workspace_ui.overview = None;
            }
            _ => {}
        }
    }

    /// Bruno's StartPage, shown when no collection is active.
    pub(super) fn start_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(730.);
                ui.add_space(30.);
                ui.add(Image::new(egui::load::SizedTexture::new(
                    self.logo.id(),
                    vec2(64., 64.),
                )));
                ui.label(RichText::new("Bruno").font(bold(28.)));
                ui.label(
                    RichText::new(
                        "The open source local-first, git-native, lightweight API client.",
                    )
                    .color(muted()),
                );
                ui.add_space(24.);
                ui.columns(3, |columns| {
                    for (column, (title, text)) in columns.iter_mut().zip(VALUE_POINTS) {
                        Frame::new()
                            .fill(lift())
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(column, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(title).font(bold(13.)));
                                ui.label(RichText::new(text).size(12.).color(muted()));
                            });
                    }
                });
                ui.add_space(28.);
                ui.columns(2, |columns| {
                    let ui = &mut columns[0];
                    ui.label(RichText::new("Start").font(bold(12.)).color(muted()));
                    if ui.link("Workspace overview").clicked() {
                        self.workspace_ui.home = Some(Home::Overview);
                    }
                    let open = ui.link("Open or Import collection");
                    Popup::menu(&open).show(|ui| {
                        if ui.button("Open collection folder").clicked() {
                            self.open_collection_modal(Some(OpenPage::ChooseFolder));
                        }
                        if ui.button("Import collection").clicked() {
                            self.open_collection_modal(Some(OpenPage::Import));
                        }
                    });
                    if ui.link("Clone a collection from Git").clicked() {
                        self.clone_from_git();
                    }
                    let ui = &mut columns[1];
                    ui.label(RichText::new("Help").font(bold(12.)).color(muted()));
                    for (label, url) in HELP_LINKS {
                        if ui.link(label).clicked() {
                            let _ = webbrowser::open(url);
                        }
                    }
                });
                ui.add_space(28.);
                ui.label(
                    RichText::new("Or create new")
                        .font(bold(12.))
                        .color(muted()),
                );
                ui.horizontal(|ui| {
                    // Centre the row of buttons.
                    let width = 545.;
                    ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                    for (label, short) in [
                        ("New HTTP request", "HTTP"),
                        ("New GraphQL request", "GraphQL"),
                        ("New gRPC request", "gRPC"),
                        ("New WebSocket request", "WebSocket"),
                        ("New workspace", "Workspace"),
                        ("New collection", "Collection"),
                        ("New global environment", "Environment"),
                    ] {
                        if ui
                            .add(
                                Button::new(RichText::new(short).size(11.))
                                    .min_size(vec2(30., 28.)),
                            )
                            .on_hover_text(label)
                            .clicked()
                        {
                            self.start_create(&ctx, label);
                        }
                    }
                });
            });
        });
    }

    fn start_create(&mut self, _ctx: &egui::Context, label: &str) {
        match label {
            "New HTTP request" => self.new_tab(),
            "New GraphQL request" => self.new_tab_with(Request {
                name: "Untitled".into(),
                method: "POST".into(),
                body_type: "graphql".into(),
                ..Default::default()
            }),
            "New gRPC request" => self.c.page = Page::Grpc,
            "New WebSocket request" => self.c.page = Page::WebSocket,
            "New workspace" => self.open_create_workspace(),
            "New collection" => self.start_inline_create(),
            _ => {
                self.workspace_ui.home = Some(Home::Environments);
                self.with_space(env_space::Space::Global, |app| {
                    app.open_env_dialog(env_dialogs::EnvDialog::create());
                });
            }
        }
    }

    /// Bruno's Open collection modal: Recents and Choose folder, with
    /// Import and Git handing over to their dialogs.
    pub(super) fn open_modal(&mut self, ctx: &egui::Context) {
        if !self.workspace_ui.open_modal {
            return;
        }
        if self.modal_drop(ctx) {
            return;
        }
        self.poll_folder_search(ctx);
        self.poll_scan(ctx);
        if !self.workspace_ui.open_modal {
            return;
        }
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let page = self.workspace_ui.open_page;
        let mut note_action = None;
        let mut go: Option<OpenPage> = None;
        let mut close = false;
        let mut choose = false;
        let mut open: Vec<PathBuf> = Vec::new();
        let mut list_action = None;
        let mut git_event = None;
        let mut clear_result = false;
        let now = wsm::now_ms();
        // The found list's header (Bruno's "Selected folder").
        let home = self.workspace_ui.pages.home();
        let found = (page == OpenPage::ChooseFolder && self.workspace_ui.pages.search.is_none())
            .then_some(self.workspace_ui.pages.result.as_ref())
            .flatten()
            .map(|r| {
                let title = if r.folders.len() == 1 {
                    "Selected folder"
                } else {
                    "Selected folders"
                };
                let place = match r.folders.as_slice() {
                    [one] => crate::foldersearch::tildify(one, home.as_deref()),
                    many => crate::foldersearch::count_of(many.len(), "folder"),
                };
                (
                    title,
                    format!(
                        "{} found in {place}",
                        crate::foldersearch::count_of(r.rows.len(), "collection")
                    ),
                )
            });
        let modal = Modal::new(Id::new("open-collection-modal")).show(ctx, |ui| {
            ui.set_width(720.);
            ui.set_min_height(380.);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(170.);
                    ui.label(RichText::new("Open collection").font(bold(13.)));
                    ui.add_space(8.);
                    // Bruno locks the modal's pages while its Git page clones.
                    let locked = self
                        .workspace_ui
                        .git_page
                        .as_ref()
                        .is_some_and(|d| d.busy());
                    for item in OpenPage::ALL {
                        if item == OpenPage::MyComputer {
                            ui.add_space(8.);
                            ui.label(RichText::new("Sources").size(11.).color(muted()));
                        }
                        if ui
                            .add_enabled(
                                !locked || item == page.host(),
                                egui::Button::selectable(item == page.host(), item.label()),
                            )
                            .clicked()
                        {
                            go = Some(item);
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let back = found.is_some() || page == OpenPage::Locations;
                        if back && ui.button("←").on_hover_text("Back").clicked() {
                            if page == OpenPage::Locations {
                                go = Some(OpenPage::MyComputer);
                            } else {
                                clear_result = true;
                            }
                        }
                        let title = found.as_ref().map(|f| f.0).unwrap_or(page.title());
                        ui.label(RichText::new(title).font(bold(15.)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if Icon::X.button(ui, "Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    match (&found, page) {
                        (Some((_, description)), _) => {
                            ui.label(RichText::new(description).size(12.).color(muted()));
                        }
                        (None, OpenPage::MyComputer) => {
                            if let Some(page) = self.my_computer_subtitle(ui) {
                                go = Some(page);
                            }
                        }
                        _ => {
                            ui.label(RichText::new(page.description()).size(12.).color(muted()));
                        }
                    }
                    ui.add_space(10.);
                    if let Some(note) = &self.workspace_ui.open_note {
                        let mut note = note.clone();
                        if self.workspace_ui.pages.added {
                            note.add_folders.clear();
                        }
                        note_action = super::workspace_files::note_ui(ui, &note);
                        ui.add_space(8.);
                    }
                    match page {
                        OpenPage::ChooseFolder => self.choose_folder_page(ui, &mut list_action),
                        OpenPage::MyComputer => {
                            self.my_computer_page(ui, &mut list_action, &mut go)
                        }
                        OpenPage::Locations => self.locations_page(ui),
                        OpenPage::Git => git_event = self.git_page(ui),
                        _ => self.recents_page(ui, now, &mut choose, &mut open, &mut close),
                    }
                });
            });
        });
        if hovering {
            super::workspace_files::drop_overlay(ctx, modal.response.rect);
        }
        if modal.should_close() {
            close = true;
        }
        if let Some(action) = note_action {
            self.note_action(ctx, action);
            return;
        }
        if clear_result {
            self.workspace_ui.pages.result = None;
            self.workspace_ui.open_note = None;
        }
        if let Some(event) = git_event {
            self.git_page_event(ctx, event);
            return;
        }
        if let Some(page) = go {
            if page != OpenPage::Git {
                self.workspace_ui.git_page = None;
            }
            self.open_collection_modal(Some(page));
            return;
        }
        match list_action {
            Some(super::open_pages::ListAction::Open(paths)) => {
                self.open_from_modal(ctx, paths);
                return;
            }
            Some(super::open_pages::ListAction::Cancel) => close = true,
            Some(super::open_pages::ListAction::ChooseFolder) => {
                if page != OpenPage::ChooseFolder {
                    self.open_collection_modal(Some(OpenPage::ChooseFolder));
                }
                self.pick_collection_folders(ctx);
            }
            None => {}
        }
        if close {
            self.close_open_modal();
        }
        if choose {
            // Recents' "Open a collection folder…" and "Choose folder":
            // the Choose folder page with its folder picker (Bruno's
            // openCollectionModal(CHOOSE_FOLDER, { pickFolders: true })).
            self.open_collection_modal(Some(OpenPage::ChooseFolder));
            self.pick_collection_folders(ctx);
        }
        // A row whose folder went away meanwhile leaves Recents, as
        // Bruno's removeGoneRecentCollections.
        let (gone, open): (Vec<PathBuf>, Vec<PathBuf>) =
            open.into_iter().partition(|p| !wsm::is_collection_dir(p));
        if !gone.is_empty() && wsm::forget(&mut self.prefs.recent_collections, &gone) {
            let _ = self.prefs.save();
            self.toasts
                .error("The collection could not be found and was removed from Recents");
        }
        if !open.is_empty() {
            self.workspace_ui.open_modal = false;
            self.workspace_ui.home = None;
            self.request_open_several(ctx, open);
        }
    }

    /// The Git page's inline clone form (GT-140): its one tab, "From Git
    /// repo URL", with no tab header as Bruno shows none for one tab.
    fn git_page(&mut self, ui: &mut Ui) -> Option<bruno_git::CloneEvent> {
        if self.workspace_ui.clone_origin.is_none() {
            self.workspace_ui.clone_origin = Some(self.workspace.clone());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ui.ctx(), Id::new("clone-location")) {
            if let Some(dialog) = &mut self.workspace_ui.git_page {
                dialog.set_location(&dir);
            }
        }
        let dialog = self.workspace_ui.git_page.as_mut()?;
        let event = dialog.show_inline(ui);
        for text in dialog.take_toasts() {
            self.toasts.success(text);
        }
        event
    }

    fn git_page_event(&mut self, ctx: &egui::Context, event: bruno_git::CloneEvent) {
        match event {
            bruno_git::CloneEvent::Browse => {
                let picker = rfd::FileDialog::new().set_title("Clone to location");
                crate::picker::open(ctx, Id::new("clone-location"), move || picker.pick_folder());
            }
            bruno_git::CloneEvent::Close => {
                self.workspace_ui.git_page = None;
                self.workspace_ui.clone_origin = None;
                self.close_open_modal();
            }
            bruno_git::CloneEvent::Open(paths) => {
                self.workspace_ui.git_page = None;
                self.workspace_ui.open_modal = false;
                self.workspace_ui.home = None;
                let origin = self.workspace_ui.clone_origin.take();
                self.open_in_workspace(ctx, origin, paths);
            }
        }
    }

    fn recents_page(
        &mut self,
        ui: &mut Ui,
        now: u64,
        choose: &mut bool,
        open: &mut Vec<PathBuf>,
        close: &mut bool,
    ) {
        let rows = self.prefs.recent_collections.clone();
        if rows.is_empty() {
            ui.add_space(30.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No Recent collections here..").font(bold(14.)));
                ui.label(RichText::new("Start with a sample collection").color(muted()));
                ui.add_space(8.);
                if ui.button("Choose folder").clicked() {
                    *choose = true;
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.workspace_ui.recents_search)
                    .hint_text("Search")
                    .desired_width(ui.available_width() - 170.),
            );
            if primary(ui, "Open a collection folder…").clicked() {
                *choose = true;
            }
        });
        ui.add_space(6.);
        let query = self.workspace_ui.recents_search.to_lowercase();
        let shown: Vec<&wsm::Recent> = rows
            .iter()
            .filter(|r| {
                query.is_empty()
                    || r.label().to_lowercase().contains(&query)
                    || r.path.to_string_lossy().to_lowercase().contains(&query)
            })
            .collect();
        ScrollArea::vertical().max_height(250.).show(ui, |ui| {
            if shown.is_empty() {
                ui.label(
                    RichText::new(
                        "Recents only lists collections you have opened before. If it lives somewhere else, choose its folder.",
                    )
                    .color(muted()),
                );
            }
            for row in &shown {
                let opened = self.collection_index(&row.path).is_some();
                let mut ticked = self.workspace_ui.recents_selected.contains(&row.path);
                ui.horizontal(|ui| {
                    let changed = ui
                        .add_enabled(!opened, Checkbox::without_text(&mut ticked))
                        .changed();
                    if changed {
                        if ticked {
                            self.workspace_ui.recents_selected.push(row.path.clone());
                        } else {
                            self.workspace_ui.recents_selected.retain(|p| *p != row.path);
                        }
                    }
                    ui.vertical(|ui| {
                        let name = ui.add(
                            Label::new(RichText::new(row.label()).strong()).sense(Sense::click()),
                        );
                        if name.double_clicked() && !opened {
                            open.push(row.path.clone());
                        }
                        ui.label(
                            RichText::new(row.path.display().to_string())
                                .size(11.)
                                .color(muted()),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let meta = if opened {
                            "Opened".to_owned()
                        } else {
                            wsm::relative_time(row.updated_at, now)
                        };
                        ui.label(RichText::new(meta).size(11.).color(muted()));
                    });
                });
                ui.add_space(2.);
            }
        });
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let count = self.workspace_ui.recents_selected.len();
                let label = if count > 1 {
                    format!("Open {count} collections")
                } else {
                    "Open".to_owned()
                };
                if ui
                    .add_enabled(
                        count > 0,
                        Button::new(RichText::new(label).color(on_accent()).strong())
                            .fill(accent())
                            .stroke(Stroke::NONE)
                            .corner_radius(4),
                    )
                    .clicked()
                {
                    open.append(&mut self.workspace_ui.recents_selected);
                }
                if ui.button("Cancel").clicked() {
                    *close = true;
                }
            });
        });
    }
}

pub(super) fn primary(ui: &mut Ui, label: &str) -> Response {
    ui.add(crate::theme::primary_fill(label))
}

/// Bruno's RenameWorkspace check.
pub(super) fn rename_error(name: &str) -> Option<&'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Some("name is required")
    } else if crate::fsops::js_len(trimmed) > 255 {
        Some("must be 255 characters or less")
    } else {
        None
    }
}

const VALUE_POINTS: [(&str, &str); 3] = [
    (
        "Collections stored as files",
        "Each collection is a folder on your computer. Requests inside it are plain files, in an open format.",
    ),
    (
        "Collaborate through Git",
        "Branch, commit and review collections like code, with any Git provider your team already uses.",
    ),
    (
        "Private by design",
        "No sign-up, no login, no cloud. Your work isn't tied to an account, and your data never reaches us.",
    ),
];

const HELP_LINKS: [(&str, &str); 3] = [
    ("Documentation", "https://link.usebruno.com/docs"),
    (
        "Ask the community on Discord",
        "https://link.usebruno.com/discord",
    ),
    (
        "Suggest a feature or report an issue",
        "https://github.com/usebruno/bruno/issues/new/choose",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardState {
    Open(usize),
    Failed,
    NotCloned,
}

#[derive(Clone, Debug)]
struct Card {
    name: String,
    path: PathBuf,
    state: CardState,
    remote: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardAction {
    Open,
    Rename,
    Share,
    Reveal,
    CopyUrl,
    Connect,
    RemoveRemote,
    Clone,
    Remove,
    Delete,
}

/// Bruno's CollectionsList card menu for one card.
fn card_menu(card: &Card, default: bool) -> Vec<(&'static str, CardAction)> {
    let mut items = Vec::new();
    let present = matches!(card.state, CardState::Open(_));
    if present {
        items.push(("Rename", CardAction::Rename));
        items.push(("Share", CardAction::Share));
        items.push((crate::fsops::reveal_label(), CardAction::Reveal));
    }
    if card.state == CardState::NotCloned {
        items.push(("Clone from Git", CardAction::Clone));
    }
    if card.state != CardState::Failed && !default {
        if card.remote.is_some() {
            items.push(("Copy Git URL", CardAction::CopyUrl));
        }
        if present {
            items.push((
                if card.remote.is_some() {
                    "Update Git Remote"
                } else {
                    "Connect to Git"
                },
                CardAction::Connect,
            ));
        }
        if card.remote.is_some() {
            items.push(("Remove Git Remote", CardAction::RemoveRemote));
        }
    }
    items.push(("Remove", CardAction::Remove));
    if present {
        items.push(("Delete", CardAction::Delete));
    }
    items
}

#[cfg(test)]
pub(super) fn test_card_menu(state: &str, remote: bool, default: bool) -> Vec<&'static str> {
    let card = Card {
        name: "c".into(),
        path: "/c".into(),
        state: match state {
            "open" => CardState::Open(0),
            "failed" => CardState::Failed,
            _ => CardState::NotCloned,
        },
        remote: remote.then(|| "https://x/y".into()),
    };
    card_menu(&card, default)
        .into_iter()
        .map(|(l, _)| l)
        .collect()
}
