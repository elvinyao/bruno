//! Several open collections (B14, D16). The active collection's state is
//! the app's `c`, so every page, dialog and editor keeps reading one set of
//! fields; every other open collection's `CollectionState` is parked in its
//! `Open` and the boxes are swapped whole when it becomes active, or briefly
//! while its background events (a scan, a response, a file check) are
//! handled.
use super::*;

/// Everything that belongs to one open collection. The active one is the
/// app's `c`; every other open collection's is parked in its `Open`.
pub(super) struct CollectionState {
    /// The tabs a Migrate to YML closed, to open again when it ends (B22).
    pub(super) migration_tabs: Option<Snapshot>,
    /// Bruno's File Mode (`collection.fileMode`): request tabs edit their
    /// file as plain text. Not kept between runs, as in Bruno.
    pub(super) file_mode: bool,
    pub(super) collection_section: collection::Section,
    /// The Settings tab's section, remembered per collection.
    pub(super) settings_section: crate::collconfig::SettingsSection,
    pub(super) settings: collection::Editor,
    pub(super) config_page: collection::ConfigPage,
    pub(super) collection_auth: auth_editor::Editor,
    /// The open Folder Settings tab.
    pub(super) folder: Option<folder::FolderPage>,
    /// The open response example tabs (B16) and the one shown.
    pub(super) examples: Vec<crate::example_page::ExamplePage>,
    pub(super) active_example: usize,
    /// The Folder Settings tab last shown for each folder.
    pub(super) folder_tabs: HashMap<PathBuf, crate::folderconfig::FolderTab>,
    pub(super) env_editor: env_editor::Editor,
    pub(super) viewed_environment: Option<String>,
    pub(super) env_list: env_dialogs::EnvList,
    pub(super) env_dialog: Option<env_dialogs::EnvDialog>,
    /// The environments `env_dialog` acts on.
    pub(super) env_dialog_space: env_space::Space,
    pub(super) env_io: Option<env_io::EnvIo>,
    pub(super) dotenv_pane: dotenv_pane::Pane,
    /// The environment selector's tab.
    pub(super) selector_tab: env_space::Space,
    /// Saved environment colors by file name.
    pub(super) env_colors: HashMap<String, String>,
    /// Success and failure toasts of the next environment selection.
    pub(super) env_toast: Option<(String, String)>,
    /// The environment selector's search.
    pub(super) env_search: String,
    pub(super) system_key: String,
    pub(super) monitor: environment::Monitor,
    pub(super) manager: Option<crate::dotenv::Manager>,
    pub(super) engine: Engine,
    pub(super) tabs: Vec<Tab>,
    pub(super) active: usize,
    pub(super) root: Option<PathBuf>,
    pub(super) selection: Selection,
    pub(super) sidebar: Sidebar,
    pub(super) git: Option<GitPanel>,
    pub(super) other_git: Option<GitPanel>,
    /// The OpenAPI tab and the API Spec tab (B18).
    pub(super) openapi: Option<crate::openapi_sync::ui::SyncTab>,
    pub(super) api_spec: Option<crate::openapi_sync::ui::SpecTab>,
    pub(super) page: Page,
    pub(super) ws: crate::ws::Workspace,
    pub(super) grpc: crate::grpc::Workspace,
    /// The open collection's runner, made when first used.
    pub(super) runner: Option<Runner>,
    /// Whether the Runner tab is open.
    pub(super) runner_tab: bool,
    pub(super) scan: Option<u64>,
    /// The scan running is the collection's first load (its root is not
    /// read yet): only that one holds the app back (D53②). Rescans after
    /// a save, a Refresh or a file change leave the UI live, as Bruno's
    /// watcher does.
    pub(super) scan_first: bool,
    /// The request validity check after the last scan, while it runs: its
    /// id and the flag that cancels it (B23). Unlike `scan` it holds
    /// nothing back.
    pub(super) validity: Option<(u64, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    /// The check's answers for unchanged files.
    pub(super) validity_cache: std::sync::Arc<crate::workspace::ValidityCache>,
    /// How many files the last finished check parsed.
    pub(super) validity_parsed: usize,
    /// While the collection's first check runs: the files read so far and
    /// how many there are (B24, ST-020).
    pub(super) loading: Option<(std::sync::Arc<std::sync::atomic::AtomicUsize>, usize)>,
    /// The collection's first check finished.
    pub(super) loaded: bool,
    /// Whether the first scan expands the collection's row: Bruno expands
    /// a collection the user opens, while restored ones start collapsed.
    pub(super) expand: bool,
}

impl CollectionState {
    /// A collection's state before its first scan: one empty tab, a
    /// session of its own.
    pub(super) fn new(tab: u64) -> Result<Self> {
        Ok(Self {
            file_mode: false,
            collection_section: Default::default(),
            settings_section: Default::default(),
            settings: Default::default(),
            migration_tabs: None,
            config_page: Default::default(),
            collection_auth: Default::default(),
            folder: None,
            examples: Vec::new(),
            active_example: 0,
            folder_tabs: HashMap::new(),
            env_editor: Default::default(),
            viewed_environment: None,
            env_list: Default::default(),
            env_dialog: None,
            env_dialog_space: Default::default(),
            env_io: None,
            dotenv_pane: Default::default(),
            selector_tab: Default::default(),
            env_colors: HashMap::new(),
            env_toast: None,
            env_search: String::new(),
            system_key: String::new(),
            monitor: Default::default(),
            manager: None,
            engine: Engine::new()?,
            tabs: vec![Tab::new(tab)],
            active: 0,
            root: None,
            selection: Selection::default(),
            sidebar: Sidebar::default(),
            git: None,
            other_git: None,
            openapi: None,
            api_spec: None,
            page: Page::Requests,
            ws: Default::default(),
            grpc: Default::default(),
            runner: None,
            runner_tab: false,
            scan: None,
            scan_first: false,
            validity: None,
            validity_cache: Default::default(),
            validity_parsed: 0,
            loading: None,
            loaded: false,
            expand: false,
        })
    }

    /// Whether `check_files` would look at this collection's files now;
    /// asks for a repaint when the next look is due later.
    pub(super) fn file_check_due(&self, ctx: &egui::Context) -> bool {
        if self.root.is_none() || self.monitor.busy() {
            return false;
        }
        let interval = std::time::Duration::from_secs(1);
        match self.monitor.last.map(|at| at.elapsed()) {
            Some(age) if age < interval => {
                ctx.request_repaint_after(interval - age);
                false
            }
            _ => true,
        }
    }
    /// Whether `auto_save` has anything to do: a tab with unsaved changes
    /// and a file, or one whose edit time is still set.
    pub(super) fn auto_save_pending(&self) -> bool {
        self.tabs
            .iter()
            .any(|tab| tab.edited_at.is_some() || tab.dirty && tab.file.is_some())
    }
    /// Whether the collection has a tab open: a request tab that is not
    /// the empty placeholder, the runner or a folder's settings.
    pub(super) fn has_open_tabs(&self) -> bool {
        self.tabs.iter().any(|tab| !tab.empty()) || self.runner_tab || self.folder.is_some()
    }
    pub(super) fn has_tab(&self, id: u64) -> bool {
        self.tabs.iter().any(|tab| tab.id == id)
    }
    pub(super) fn scanning(&self, id: u64) -> bool {
        self.scan == Some(id)
    }
    pub(super) fn validating(&self, id: u64) -> bool {
        self.validity.as_ref().is_some_and(|(v, _)| *v == id)
    }
    pub(super) fn checking(&self, id: u64) -> bool {
        self.monitor.pending_is(id)
    }
    /// Whether anything of the collection has unsaved changes (Bruno's
    /// hasWorkspaceDrafts, for Save all).
    pub(super) fn has_drafts(&self) -> bool {
        self.manager.as_ref().is_some_and(crate::dotenv::Manager::dirty)
            || self.settings.dirty()
            || self.config_page.dirty()
            || self.collection_auth.dirty()
            || self.folder.as_ref().is_some_and(super::folder::FolderPage::dirty)
            || self.env_editor.dirty()
            || self.dotenv_pane.dirty()
            || self.ws.is_dirty()
            || self.grpc.dirty()
            || self.tabs.iter().any(|tab| tab.dirty)
            // Bruno's hasUnsavedItemChanges counts hasAnyExampleChanges.
            || self
                .examples
                .iter()
                .any(crate::example_page::ExamplePage::dirty)
    }
    pub(super) fn sidebar_mut(&mut self) -> &mut Sidebar {
        &mut self.sidebar
    }
    pub(super) fn title(&self) -> &str {
        &self.sidebar.tree.title
    }
}

/// An open collection in the sidebar's order.
pub(super) struct Open {
    pub(super) root: PathBuf,
    /// `None` for the active collection, whose state is in the app.
    pub(super) parked: Option<Box<CollectionState>>,
}

/// Bruno's collection sort order: Sort A-Z, Sort Z-A, Clear sort. Like
/// Bruno it lasts for the session.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum SortOrder {
    #[default]
    Default,
    Alphabetical,
    ReverseAlphabetical,
}

impl SortOrder {
    /// The next order of the More actions entry.
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Default => Self::Alphabetical,
            Self::Alphabetical => Self::ReverseAlphabetical,
            Self::ReverseAlphabetical => Self::Default,
        }
    }
    /// The entry's icon, Bruno's getSortIcon.
    pub(crate) fn glyph(self) -> crate::theme::Glyph {
        use crate::theme::Glyph;
        match self {
            Self::Default => Glyph::SortAscending,
            Self::Alphabetical => Glyph::SortDescending,
            Self::ReverseAlphabetical => Glyph::ArrowsSort,
        }
    }
    /// The entry's label, which names the next order.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Default => "Sort A-Z",
            Self::Alphabetical => "Sort Z-A",
            Self::ReverseAlphabetical => "Clear sort",
        }
    }
}

/// The base letter of a Latin letter with an accent, as a collator with
/// sensitivity "base" compares it ("é" as "e"); other characters as they are.
fn base_letter(c: char) -> char {
    const FOLDS: [(&str, char); 26] = [
        ("àáâãäåāăą", 'a'),
        ("ÀÁÂÃÄÅĀĂĄ", 'A'),
        ("çćĉċč", 'c'),
        ("ÇĆĈĊČ", 'C'),
        ("ďđ", 'd'),
        ("ĎĐ", 'D'),
        ("èéêëēĕėęě", 'e'),
        ("ÈÉÊËĒĔĖĘĚ", 'E'),
        ("ìíîïĩīĭįı", 'i'),
        ("ÌÍÎÏĨĪĬĮİ", 'I'),
        ("ñńņňŉ", 'n'),
        ("ÑŃŅŇ", 'N'),
        ("òóôõöøōŏő", 'o'),
        ("ÒÓÔÕÖØŌŎŐ", 'O'),
        ("ŕŗř", 'r'),
        ("ŔŖŘ", 'R'),
        ("śŝşšș", 's'),
        ("ŚŜŞŠȘ", 'S'),
        ("ţťțŧ", 't'),
        ("ŢŤȚŦ", 'T'),
        ("ùúûüũūŭůűų", 'u'),
        ("ÙÚÛÜŨŪŬŮŰŲ", 'U'),
        ("ýÿŷ", 'y'),
        ("ÝŸŶ", 'Y'),
        ("źżž", 'z'),
        ("ŹŻŽ", 'Z'),
    ];
    if c.is_ascii() {
        return c;
    }
    FOLDS
        .iter()
        .find(|(from, _)| from.contains(c))
        .map_or(c, |&(_, to)| to)
}

/// Bruno's collator: case- and accent-insensitive, numbers by value
/// ("api 2" before "api 10").
pub(crate) fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let (tx, ty) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let (lx, ly) = (base_letter(x).to_lowercase(), base_letter(y).to_lowercase());
                let order = lx.cmp(ly);
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The sidebar's order of `names` (in open order) under `sort`: indices
/// into `names`.
pub(crate) fn display_order(names: &[&str], sort: SortOrder) -> Vec<usize> {
    let mut order: Vec<usize> = (0..names.len()).collect();
    match sort {
        SortOrder::Default => {}
        SortOrder::Alphabetical => order.sort_by(|&a, &b| natural_cmp(names[a], names[b])),
        SortOrder::ReverseAlphabetical => order.sort_by(|&a, &b| natural_cmp(names[b], names[a])),
    }
    order
}

/// Bruno's collection drag and drop: the dragged collection goes above
/// the target. Returns the new position of every old index.
pub(crate) fn reorder<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from == to || from >= items.len() || to >= items.len() {
        return;
    }
    let item = items.remove(from);
    // The target's index once the dragged item is out of the list.
    let target = if to > from { to - 1 } else { to };
    items.insert(target, item);
}

/// What a collection has unsaved, for Remove Collection.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(super) struct Drafts {
    /// Request tabs with a file: (tab id, file name).
    pub(super) requests: Vec<(u64, String)>,
    /// Unsaved new requests: (tab id, name).
    pub(super) transient: Vec<(u64, String)>,
    /// WebSocket and gRPC requests with a file and changes: their names.
    /// Bruno lists them with the requests.
    pub(super) sockets: Vec<String>,
    /// Folder settings with changes.
    pub(super) folders: usize,
    /// Collection settings, environment or .env pages with changes.
    pub(super) collections: usize,
    /// Changes Save All cannot write here (a WebSocket or gRPC request
    /// without a file, the .env manager's draft): what each is.
    pub(super) unsaveable: Vec<String>,
    /// Requests with unsaved example tabs: their file names, once each
    /// (Bruno's hasAnyExampleChanges makes the request unsaved).
    pub(super) examples: Vec<String>,
    /// The WebSocket and gRPC requests without a file among `unsaveable`:
    /// their page and name, for Remove's transient list (SH-087).
    pub(super) new_sockets: Vec<(Page, String)>,
}

impl Drafts {
    pub(super) fn count(&self) -> usize {
        self.requests.len()
            + self.sockets.len()
            + self.transient.len()
            + self.folders
            + self.collections
            + self.unsaveable.len()
            + self.examples.len()
    }
}

/// Close one collection, or every collection (Bruno's RemoveCollections).
pub(super) struct Removal {
    pub(super) roots: Vec<PathBuf>,
}

impl App {
    /// Only the active collection's own code changes the open
    /// collections' list, never code running for a parked collection
    /// (that would swap the wrong collection's state in): checked in
    /// release builds too.
    pub(super) fn assert_list_owner(&self) {
        assert!(
            !self.background,
            "only the active collection's own code changes the list"
        );
    }

    /// Swap the active collection's state with a parked one: one move of
    /// a box, whatever the collection holds.
    fn swap_slot(&mut self, slot: &mut Box<CollectionState>) {
        // Swapping inside `with_space` would hand one collection's
        // environments to another: never, in release builds too.
        assert_eq!(self.env_space, env_space::Space::Collection);
        std::mem::swap(&mut self.c, slot);
    }

    /// A collection the app's fields hold but the list does not know yet
    /// (one set up directly, as tests do) joins the list as the active one.
    pub(super) fn adopt_current(&mut self) {
        if self.current.is_none() {
            if let Some(root) = self.c.root.clone() {
                self.collections.push(Open { root, parked: None });
                self.current = Some(self.collections.len() - 1);
            }
        }
    }

    pub(super) fn collection_index(&self, root: &Path) -> Option<usize> {
        self.collections.iter().position(|open| open.root == root)
    }

    /// The open collection that holds `path`: the deepest root above it.
    pub(super) fn owner_of_path(&self, path: &Path) -> Option<usize> {
        self.collections
            .iter()
            .enumerate()
            .filter(|(_, open)| path.starts_with(&open.root))
            .max_by_key(|(_, open)| open.root.components().count())
            .map(|(i, _)| i)
    }

    /// The active collection's root in the list.
    pub(super) fn current_root(&self) -> Option<&Path> {
        self.current
            .and_then(|i| self.collections.get(i))
            .map(|open| open.root.as_path())
    }

    /// Run `f` with parked collection `i`'s state in the app's fields.
    pub(super) fn with_parked<R>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut slot = self.collections[i]
            .parked
            .take()
            .expect("with_parked on the active collection");
        self.swap_slot(&mut slot);
        let background = std::mem::replace(&mut self.background, true);
        // A panic inside `f` (the frame's catch_unwind shows the error
        // page) still puts the active collection back first, so Return to
        // App finds its tabs and drafts where they were.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.background = background;
        self.swap_slot(&mut slot);
        self.collections[i].parked = Some(slot);
        result.unwrap_or_else(|payload| std::panic::resume_unwind(payload))
    }

    /// Indices of the parked collections.
    pub(super) fn parked_indices(&self) -> Vec<usize> {
        (0..self.collections.len())
            .filter(|&i| self.collections[i].parked.is_some())
            .collect()
    }

    /// Run `f` for every open collection, the active one included.
    pub(super) fn each_collection(&mut self, mut f: impl FnMut(&mut Self)) {
        f(self);
        for i in self.parked_indices() {
            self.with_parked(i, &mut f);
        }
    }

    /// Make collection `i` the active one: its tabs, environment, runner,
    /// Git panel and settings pages come on screen; the previous one's
    /// state is parked as it was.
    pub(super) fn activate(&mut self, i: usize) {
        self.assert_list_owner();
        self.adopt_current();
        if self.current == Some(i) || i >= self.collections.len() {
            return;
        }
        let Some(mut slot) = self.collections[i].parked.take() else {
            return;
        };
        self.swap_slot(&mut slot);
        if let Some(previous) = self.current {
            self.previous = Some(self.collections[previous].root.clone());
            self.collections[previous].parked = Some(slot);
        }
        self.current = Some(i);
        self.switches += 1;
        self.store();
    }

    /// Bruno's "Open Collection": add the collection to the sidebar, or
    /// go to it when it is already open. `requested` is a file to open
    /// once it is scanned.
    pub(super) fn open_collection(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        requested: Option<PathBuf>,
    ) {
        self.adopt_current();
        self.assert_list_owner();
        let root = crate::workspaces::canonical(&path);
        // Bruno records every open the user starts in Recents.
        let name = super::workspace_ui::collection_name(&root);
        self.record_recent(&[(root.clone(), name)]);
        if let Some(i) = self.collection_index(&root) {
            self.activate(i);
            if let Some(file) = requested {
                self.open(ctx, &file);
            }
            return;
        }
        if self.current.is_some() {
            let slot = match CollectionState::new(self.next()) {
                Ok(slot) => slot,
                Err(error) => {
                    self.error = Some(format!("{error:#}"));
                    return;
                }
            };
            self.collections.push(Open {
                root: root.clone(),
                parked: Some(Box::new(slot)),
            });
            self.activate(self.collections.len() - 1);
        } else {
            // The first collection takes over the app's own (empty) state.
            self.collections.push(Open {
                root: root.clone(),
                parked: None,
            });
            self.current = Some(self.collections.len() - 1);
            self.switches += 1;
        }
        self.c.expand = true;
        match requested {
            Some(file) => self.scan_with_tabs(ctx, root, Some(file)),
            None => self.scan(ctx, root),
        }
        self.store();
    }

    /// Open a collection, asking first only when the app holds unsaved
    /// work that belongs to no collection (an opened collection takes the
    /// app's empty state).
    pub(super) fn request_open(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.request_open_several(ctx, vec![path]);
    }

    /// Open several collections (Clone Git Repository's ticked ones), the
    /// first coming up. One question covers them all, so a confirmation
    /// on the first does not drop the rest.
    pub(super) fn request_open_several(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.adopt_current();
        if paths.is_empty() {
            return;
        }
        if self.current.is_none() && self.has_drafts() {
            self.confirm = Some(Confirm::Switch(paths));
        } else {
            self.open_several_now(ctx, paths);
        }
    }

    pub(super) fn open_several_now(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let first = paths.first().map(|p| crate::workspaces::canonical(p));
        for path in paths {
            self.open_collection(ctx, path, None);
        }
        if let Some(i) = first.and_then(|root| self.collection_index(&root)) {
            self.activate(i);
        }
    }

    /// A scan that failed for a collection that never opened takes it off
    /// the list again.
    pub(super) fn drop_unopened(&mut self) {
        let failed: Vec<PathBuf> = self
            .collections
            .iter()
            .enumerate()
            .filter(|(i, open)| match &open.parked {
                Some(slot) => slot.root.is_none() && slot.scan.is_none(),
                None => Some(*i) == self.current && self.c.root.is_none() && self.c.scan.is_none(),
            })
            .map(|(_, open)| open.root.clone())
            .collect();
        for root in failed {
            // A collection that took over the app's own state (opened with
            // no collection open, as the Save Request modal's New
            // collection does) leaves that state, and its unsaved work, as
            // it was.
            if let Some(i) = self.current.filter(|&i| {
                self.collections[i].root == root
                    && self.collections[i].parked.is_none()
                    && self.c.root.is_none()
                    && self.has_collection_drafts()
            }) {
                self.collections.remove(i);
                self.current = None;
                self.switches += 1;
                self.store();
                continue;
            }
            // A collection that never opened gives the screen back to the
            // one shown before it.
            let back = self
                .previous
                .clone()
                .filter(|previous| *previous != root)
                .and_then(|previous| self.collection_index(&previous));
            if self.current_root() == Some(root.as_path()) {
                if let Some(back) = back {
                    self.activate(back);
                }
            }
            self.remove_now(&root);
        }
    }

    /// Drafts of the collection in the app's fields.
    pub(super) fn drafts(&self) -> Drafts {
        let mut drafts = Drafts::default();
        for tab in self.c.tabs.iter().filter(|tab| tab.dirty) {
            match tab.path() {
                Some(path) => drafts.requests.push((
                    tab.id,
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )),
                None => drafts.transient.push((tab.id, tab.request.name.clone())),
            }
        }
        for page in self.c.examples.iter().filter(|page| page.dirty()) {
            let name = page
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let listed = drafts.requests.iter().any(|(_, n)| *n == name);
            if !listed && !drafts.examples.contains(&name) {
                drafts.examples.push(name);
            }
        }
        if self
            .c
            .folder
            .as_ref()
            .is_some_and(folder::FolderPage::dirty)
        {
            drafts.folders += 1;
        }
        drafts.collections += [
            self.c.settings.dirty() || self.c.config_page.dirty() || self.c.collection_auth.dirty(),
            self.c.env_editor.dirty(),
            self.c.dotenv_pane.dirty(),
        ]
        .iter()
        .filter(|dirty| **dirty)
        .count();
        let sockets = [
            (
                self.c.ws.is_dirty(),
                &self.c.ws.doc.path,
                self.c.ws.doc.name(),
                "WebSocket",
            ),
            (
                self.c.grpc.dirty(),
                &self.c.grpc.doc.path,
                self.c.grpc.doc.name(),
                "gRPC",
            ),
        ];
        for (dirty, path, name, kind) in sockets {
            match (dirty, path) {
                (false, _) => {}
                (true, Some(path)) => drafts.sockets.push(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ),
                (true, None) => {
                    let page = if kind == "gRPC" {
                        Page::Grpc
                    } else {
                        Page::WebSocket
                    };
                    drafts.new_sockets.push((page, name.to_owned()));
                    drafts
                        .unsaveable
                        .push(format!("the new {kind} request \"{name}\""));
                }
            }
        }
        if self
            .c
            .manager
            .as_ref()
            .is_some_and(crate::dotenv::Manager::dirty)
        {
            drafts.unsaveable.push("the .env file being edited".into());
        }
        drafts
    }

    /// Save All and Remove for the collection in `c`: every request,
    /// WebSocket and gRPC request with a file, folder settings, collection
    /// settings, environment and .env draft, as Bruno's saveMultipleRequests
    /// and the settings slices do. Stops at the first that fails.
    pub(super) fn save_collection_drafts(&mut self) -> bool {
        self.save_drafts(None)
    }

    /// Save this collection's drafts. With `background` (Save all, quit's
    /// Save All) the request files are written off the UI thread (quit and
    /// the steps after it wait for them, a failure shows as the save's
    /// error) and a WebSocket or gRPC request without a file is left as it
    /// is; without (Remove, Move) every write is done when this returns
    /// and such a request fails it.
    pub(super) fn save_drafts(&mut self, background: Option<&egui::Context>) -> bool {
        let strict = background.is_none();
        let ids: Vec<u64> = self.drafts().requests.iter().map(|(id, _)| *id).collect();
        match background {
            Some(ctx) => {
                for id in ids {
                    if let Some(index) = self.c.tabs.iter().position(|tab| tab.id == id) {
                        self.save_at(ctx, index);
                    }
                }
            }
            None => {
                if !ids
                    .into_iter()
                    .all(|id| matches!(self.save_now(id), Ok(true)))
                {
                    return false;
                }
            }
        }
        if !self.save_example_drafts() {
            return false;
        }
        if self.c.ws.is_dirty() {
            match self.c.ws.doc.path.clone() {
                Some(path) if self.c.ws.doc.save(&path).is_err() => return false,
                None if strict => return false,
                _ => {}
            }
        }
        if self.c.grpc.dirty() {
            match self.c.grpc.doc.path.clone() {
                Some(path) if self.c.grpc.doc.save(&path).is_err() => return false,
                None if strict => return false,
                _ => {}
            }
        }
        if let Some(page) = self.c.folder.as_mut().filter(|page| page.dirty()) {
            if !page.save_draft() {
                return false;
            }
        }
        if self.c.settings.dirty() && !self.c.settings.save_draft() {
            return false;
        }
        if self.c.config_page.dirty() {
            self.c.config_page.save(&mut self.toasts);
            if self.c.config_page.dirty() {
                return false;
            }
        }
        if self.c.collection_auth.dirty() && !self.c.collection_auth.save_draft() {
            return false;
        }
        if self.c.env_editor.dirty() && !self.c.env_editor.save(&mut self.toasts) {
            return false;
        }
        if self.c.dotenv_pane.dirty() {
            self.save_dotenv();
            if self.c.dotenv_pane.dirty() {
                return false;
            }
        }
        true
    }

    /// Drafts of the open collection at `root`.
    pub(super) fn drafts_of(&mut self, root: &Path) -> Drafts {
        match self.collection_index(root) {
            Some(i) if Some(i) != self.current => self.with_parked(i, |app| app.drafts()),
            Some(_) => self.drafts(),
            None => Drafts::default(),
        }
    }

    /// Unsaved work anywhere: every open collection, the global
    /// environments and the workspace's Docs.
    pub(super) fn any_drafts(&mut self) -> bool {
        let mut dirty = self
            .parked_globals
            .values()
            .any(env_space::GlobalEnvs::dirty);
        dirty |= self.global.dirty() || self.collection_drafts();
        // The workspace's Docs being edited (B15b).
        dirty |= self.docs_draft_of(&self.workspace);
        // The open mock response being edited (B17).
        dirty |= self.mocks.any_page_dirty();
        // An API spec being edited (B22).
        dirty |= self.api_specs.any_dirty();
        // Workspaces switched away from keep their drafts (B14b).
        dirty || self.parked_workspace_drafts()
    }

    /// Unsaved work in the open collections of the fields' workspace.
    pub(super) fn collection_drafts(&mut self) -> bool {
        let mut dirty = false;
        self.each_collection(|app| {
            dirty |= app.has_collection_drafts()
                || app.c.git.as_ref().is_some_and(GitPanel::editing_conflict);
        });
        dirty
    }

    /// Close an open collection now: its tabs, runs and pages go; its
    /// runner keeps its settings for a later open, as when switching.
    pub(super) fn remove_now(&mut self, root: &Path) {
        self.assert_list_owner();
        let Some(i) = self.collection_index(root) else {
            return;
        };
        if self.current == Some(i) {
            // Bruno's focusNeighbourOfClosedCollection: the next collection
            // down that has tabs open, else the nearest one above; with none,
            // the start page (Bruno's workspace overview).
            let order = self.sidebar_order();
            let position = order.iter().position(|&j| j == i).unwrap_or(0);
            let has_tabs = |j: usize| {
                self.collections[j]
                    .parked
                    .as_deref()
                    .is_some_and(CollectionState::has_open_tabs)
            };
            let after = order[position + 1..].iter().copied().find(|&j| has_tabs(j));
            let before = order[..position]
                .iter()
                .rev()
                .copied()
                .find(|&j| has_tabs(j));
            match after.or(before) {
                Some(next) => {
                    self.activate(next);
                    // Its first tab when below, its last when above.
                    let shown: Vec<usize> = (0..self.c.tabs.len())
                        .filter(|&t| !self.c.tabs[t].empty())
                        .collect();
                    let pick = if after.is_some() {
                        shown.first()
                    } else {
                        shown.last()
                    };
                    if let Some(&t) = pick {
                        self.c.active = t;
                        if self.c.page == Page::Overview {
                            self.c.page = Page::Requests;
                        }
                    }
                }
                None => {
                    let mut empty = match CollectionState::new(self.next()) {
                        Ok(slot) => Box::new(slot),
                        Err(error) => {
                            self.error = Some(format!("{error:#}"));
                            return;
                        }
                    };
                    empty.page = Page::Overview;
                    self.swap_slot(&mut empty);
                    self.collections[i].parked = Some(empty);
                    self.current = None;
                    self.switches += 1;
                }
            }
        }
        let open = self.collections.remove(i);
        if let Some(current) = self.current.as_mut() {
            if *current > i {
                *current -= 1;
            }
        }
        if let Some(mut slot) = open.parked {
            if let (Some(root), Some(runner)) = (slot.root.clone(), slot.runner.take()) {
                self.park_runner(root, runner);
            }
            for tab in &mut slot.tabs {
                tab.viewer.clear();
            }
        }
        self.surroundings
            .retain(|(root, _, _), _| *root != open.root);
        self.store();
    }

    /// Bruno's "Remove" and "Close all": ask, then close.
    pub(super) fn request_remove(&mut self, roots: Vec<PathBuf>) {
        let roots: Vec<PathBuf> = roots
            .into_iter()
            .filter(|root| self.collection_index(root).is_some())
            .collect();
        if !roots.is_empty() {
            self.removal = Some(Removal { roots });
        }
    }

    /// The sidebar's order: indices into `collections`.
    pub(super) fn sidebar_order(&self) -> Vec<usize> {
        let names: Vec<String> = (0..self.collections.len())
            .map(|i| self.collection_title(i))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        display_order(&names, self.collection_sort)
    }

    /// A collection's name: its title once scanned, else its folder name.
    pub(super) fn collection_title(&self, i: usize) -> String {
        let open = &self.collections[i];
        let title = match &open.parked {
            Some(slot) => slot.title(),
            None => &self.c.sidebar.tree.title,
        };
        if title.is_empty() {
            open.root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            title.to_owned()
        }
    }

    /// Bruno's collection drag and drop.
    pub(super) fn move_collection(&mut self, from: usize, to: usize) {
        self.assert_list_owner();
        let current = self.current.map(|i| self.collections[i].root.clone());
        reorder(&mut self.collections, from, to);
        self.current = current.and_then(|root| self.collection_index(&root));
        self.store();
    }

    /// The paths that open on the next start, in the sidebar's order.
    pub(super) fn open_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.collections.iter().map(|o| o.root.clone()).collect();
        if paths.is_empty() {
            paths.extend(self.c.root.clone());
        }
        // A folder that could not be opened stays listed until removed.
        for path in &self.missing {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        paths
    }

    /// Open the collections that were open at the last exit. The one that
    /// was active comes up active; the others scan in the background.
    pub(super) fn restore_collections(
        &mut self,
        ctx: &egui::Context,
        paths: Vec<PathBuf>,
        active: Option<PathBuf>,
        requested: Option<PathBuf>,
    ) {
        let (paths, missing): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|path| path.is_dir());
        for path in missing {
            if !self.missing.contains(&path) {
                self.missing.push(path);
            }
        }
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|path| crate::workspaces::canonical(&path))
            .fold(Vec::new(), |mut seen, path| {
                if !seen.contains(&path) {
                    seen.push(path);
                }
                seen
            });
        let active = active
            .map(|path| crate::workspaces::canonical(&path))
            .filter(|path| paths.contains(path))
            .or_else(|| paths.first().cloned());
        let Some(active) = active else { return };
        for path in &paths {
            if *path == active {
                continue;
            }
            let slot = match CollectionState::new(self.next()) {
                Ok(slot) => slot,
                Err(error) => {
                    self.error = Some(format!("{error:#}"));
                    continue;
                }
            };
            self.collections.push(Open {
                root: path.clone(),
                parked: Some(Box::new(slot)),
            });
            let i = self.collections.len() - 1;
            self.with_parked(i, |app| app.scan(ctx, path.clone()));
        }
        self.collections.push(Open {
            root: active.clone(),
            parked: None,
        });
        self.current = Some(self.collections.len() - 1);
        // Back in the order they were in.
        self.collections.sort_by_key(|open| {
            paths
                .iter()
                .position(|path| *path == open.root)
                .unwrap_or(usize::MAX)
        });
        self.current = self.collection_index(&active);
        self.c.expand = true;
        match requested {
            Some(file) => self.scan_with_tabs(ctx, active, Some(file)),
            None => self.scan(ctx, active),
        }
    }

    /// Bruno's Save all: every request tab with changes and a file, in
    /// every open collection.
    /// Bruno's saveAllWorkspaceDrafts (Save all, Save All in Workspace):
    /// in every open collection of the workspace the request, WebSocket
    /// and gRPC requests with a file, examples, folder and collection
    /// settings, environment and .env drafts; "Changes saved
    /// successfully" once all of them are written; then each unsaved new
    /// request of the active collection asks where to go.
    pub(super) fn save_all_collections(&mut self, ctx: &egui::Context) {
        let (mut saved, mut failed) = (false, false);
        self.each_collection(|app| {
            let drafts = app.drafts();
            let savable = drafts.count() - drafts.transient.len() - drafts.unsaveable.len();
            if savable == 0 {
                return;
            }
            if app.save_drafts(Some(ctx)) {
                saved = true;
            } else {
                failed = true;
            }
            if let Some(root) = app.c.root.clone() {
                app.scan(ctx, root);
            }
        });
        if saved && !failed {
            self.toasts.success("Changes saved successfully");
        } else if failed {
            self.toasts.error("Failed to save drafts!");
        }
        let transient: Vec<u64> = self
            .c
            .tabs
            .iter()
            .filter(|tab| tab.dirty && tab.file.is_none())
            .map(|tab| tab.id)
            .collect();
        if !transient.is_empty() {
            self.save_untitled(ctx, transient, super::untitled_save::Then::Save, false);
        }
    }
}

/// What the user chose in Remove Collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RemovalChoice {
    Cancel,
    /// Remove, or Discard All and Remove.
    Remove,
    /// Save All and Remove.
    SaveAll,
    /// Save one unsaved new request of a collection.
    SaveTransient(PathBuf, u64),
    /// Save a collection's new WebSocket or gRPC request (on its page).
    SaveSocket(PathBuf, Page),
}

/// Bruno's `pluralizeWord`.
fn plural(word: &str, count: usize) -> String {
    if count == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

impl App {
    /// Bruno's RemoveCollections, and ConfirmCollectionCloseDrafts when a
    /// collection has unsaved changes.
    pub(super) fn removal_dialog(&mut self, ctx: &egui::Context) {
        let Some(removal) = &self.removal else { return };
        let roots = removal.roots.clone();
        let items: Vec<(PathBuf, String, Drafts)> = roots
            .iter()
            .filter_map(|root| {
                let i = self.collection_index(root)?;
                let title = self.collection_title(i);
                Some((root.clone(), title, self.drafts_of(root)))
            })
            .collect();
        if items.is_empty() {
            self.removal = None;
            return;
        }
        let count: usize = items.iter().map(|(_, _, d)| d.count()).sum();
        let mut choice = None;
        let several = items.len() > 1;
        let title = format!("Remove {}", plural("Collection", items.len()));
        let modal = Modal::new(Id::new("remove-collections")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.label(RichText::new(&title).size(15.).strong());
            ui.add_space(8.);
            if count == 0 {
                ui.label(if several {
                    format!(
                        "Are you sure you want to close all {} collections from this workspace?",
                        items.len()
                    )
                } else {
                    "Are you sure you want to close the following collection in Bruno?".into()
                });
                ui.add_space(8.);
                ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                    for (root, name, _) in &items {
                        Frame::new()
                            .fill(lift())
                            .corner_radius(4)
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(name).strong());
                                ui.label(
                                    RichText::new(root.display().to_string())
                                        .size(11.)
                                        .color(muted()),
                                );
                            });
                        ui.add_space(4.);
                    }
                });
                ui.add_space(8.);
                ui.label(
                    RichText::new(format!(
                        "{} will still be available in the filesystem at the above location and can be re-opened later.",
                        if several { "They" } else { "It" }
                    ))
                    .size(12.)
                    .color(muted()),
                );
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if several { "Remove All" } else { "Remove" };
                        if ui
                            .add(
                                Button::new(RichText::new(label).color(on_accent()).strong())
                                    .fill(red())
                                    .stroke(Stroke::NONE)
                                    .corner_radius(4),
                            )
                            .clicked()
                        {
                            choice = Some(RemovalChoice::Remove);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(RemovalChoice::Cancel);
                        }
                    });
                });
                return;
            }
            crate::theme::hold_on(ui, 26., accent());
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("You have unsaved changes in ");
                ui.label(RichText::new(count.to_string()).strong());
                ui.label(format!(" {}.", plural("item", count)));
            });
            let requests: Vec<&String> = items
                .iter()
                .flat_map(|(_, _, d)| {
                    d.requests
                        .iter()
                        .map(|(_, name)| name)
                        .chain(d.sockets.iter())
                })
                .collect();
            if !requests.is_empty() {
                ui.add_space(8.);
                ui.label(
                    RichText::new(format!(
                        "Saved {} ({})",
                        plural("Request", requests.len()),
                        requests.len()
                    ))
                    .strong(),
                );
                for name in requests.iter().take(5) {
                    ui.label(RichText::new(format!("• {name}")).size(12.));
                }
                if requests.len() > 5 {
                    let more = requests.len() - 5;
                    ui.label(
                        RichText::new(format!(
                            "...{more} additional {} not shown",
                            plural("request", more)
                        ))
                        .size(12.),
                    );
                }
            }
            let folders: usize = items.iter().map(|(_, _, d)| d.folders).sum();
            let collections: usize = items.iter().map(|(_, _, d)| d.collections).sum();
            if folders + collections > 0 {
                ui.add_space(8.);
                ui.label(RichText::new(format!("Other Changes ({})", folders + collections)).strong());
                let mut parts = Vec::new();
                if folders > 0 {
                    parts.push(format!("{folders} {}", plural("folder", folders)));
                }
                if collections > 0 {
                    parts.push(format!("{collections} {}", plural("collection", collections)));
                }
                ui.label(
                    RichText::new(format!("{} with unsaved changes.", parts.join(" and ")))
                        .size(12.)
                        .color(muted()),
                );
            }
            let unsaveable: Vec<&String> =
                items.iter().flat_map(|(_, _, d)| &d.unsaveable).collect();
            let transient: Vec<(PathBuf, u64, String)> = items
                .iter()
                .flat_map(|(root, _, d)| {
                    d.transient
                        .iter()
                        .map(move |(id, name)| (root.clone(), *id, name.clone()))
                })
                .collect();
            // Bruno lists a new WebSocket or gRPC request as transient too.
            let sockets: Vec<(PathBuf, Page, String)> = items
                .iter()
                .flat_map(|(root, _, d)| {
                    d.new_sockets
                        .iter()
                        .map(move |(page, name)| (root.clone(), *page, name.clone()))
                })
                .collect();
            let unsaved_new = transient.len() + sockets.len();
            if unsaved_new > 0 {
                ui.add_space(8.);
                ui.label(
                    RichText::new(format!(
                        "Transient {} ({})",
                        plural("Request", unsaved_new),
                        unsaved_new
                    ))
                    .strong(),
                );
                ui.label(
                    RichText::new(
                        "These requests need to be saved individually before closing the collection.",
                    )
                    .size(12.)
                    .color(muted()),
                );
                ScrollArea::vertical().max_height(160.).show(ui, |ui| {
                    for (root, id, name) in &transient {
                        ui.horizontal(|ui| {
                            ui.label(name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Save").clicked() {
                                    choice = Some(RemovalChoice::SaveTransient(root.clone(), *id));
                                }
                            });
                        });
                    }
                    for (i, (root, page, name)) in sockets.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.push_id(("socket", i), |ui| ui.button("Save")).inner.clicked() {
                                    choice = Some(RemovalChoice::SaveSocket(root.clone(), *page));
                                }
                            });
                        });
                    }
                });
            }
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new(
                            RichText::new("Discard All and Remove")
                                .color(on_accent())
                                .strong(),
                        )
                        .fill(red())
                        .stroke(Stroke::NONE)
                        .corner_radius(4),
                    )
                    .clicked()
                {
                    choice = Some(RemovalChoice::Remove);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if count > 1 {
                        "Save All and Remove"
                    } else {
                        "Save and Remove"
                    };
                    let hint = if unsaved_new > 0 {
                        "Please save or discard transient requests first".to_owned()
                    } else {
                        let names: Vec<&str> = unsaveable.iter().map(|s| s.as_str()).collect();
                        format!("Save or discard {} on its own page first", names.join(" and "))
                    };
                    let save = ui
                        .add_enabled(
                            transient.is_empty() && unsaveable.is_empty(),
                            Button::new(RichText::new(label).color(bg()).strong())
                                .fill(accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(4),
                        )
                        .on_disabled_hover_text(hint);
                    if save.clicked() {
                        choice = Some(RemovalChoice::SaveAll);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(RemovalChoice::Cancel);
                    }
                });
            });
        });
        // Bruno keeps the drafts dialog open on Escape and outside clicks.
        if count == 0 && modal.should_close() && choice.is_none() {
            choice = Some(RemovalChoice::Cancel);
        }
        if let Some(choice) = choice {
            self.removal_choice(ctx, choice);
        }
    }

    /// Act on a Remove Collection choice.
    pub(super) fn removal_choice(&mut self, ctx: &egui::Context, choice: RemovalChoice) {
        let Some(removal) = &self.removal else { return };
        let roots = removal.roots.clone();
        match choice {
            RemovalChoice::Cancel => self.removal = None,
            RemovalChoice::Remove => {
                let drafts = roots.iter().any(|root| self.drafts_of(root).count() > 0);
                self.finish_removal(&roots, drafts);
            }
            RemovalChoice::SaveTransient(root, id) => {
                // Where it goes is asked off the UI thread; the dialog stays.
                self.in_collection(&root, |app| {
                    app.save_untitled(ctx, vec![id], untitled_save::Then::Draft, false)
                });
            }
            RemovalChoice::SaveSocket(root, page) => {
                // Its page asks where it goes and writes it; the dialog
                // stays and the request leaves the list once saved.
                if let Some(i) = self.collection_index(&root) {
                    self.activate(i);
                }
                if self.c.root.as_deref() == Some(root.as_path()) {
                    self.c.page = page;
                    if page == Page::Grpc {
                        self.c.grpc.request_save(ctx, Some(&root));
                    } else {
                        self.c.ws.request_save(ctx, Some(&root));
                    }
                }
            }
            RemovalChoice::SaveAll => {
                let mut transient = 0;
                let mut unsaveable = 0;
                for root in &roots {
                    let drafts = self.drafts_of(root);
                    transient += drafts.transient.len();
                    unsaveable += drafts.unsaveable.len();
                }
                // The button is disabled then; this guards a press that
                // raced a new draft.
                if transient > 0 {
                    self.toasts
                        .error("Please save or discard transient requests first");
                    return;
                }
                if unsaveable > 0 {
                    self.toasts
                        .error("Save or discard the remaining changes on their own pages first");
                    return;
                }
                let mut failed = false;
                for root in &roots {
                    let ok = self.in_collection(root, App::save_collection_drafts);
                    failed |= ok != Some(true);
                }
                if failed {
                    self.toasts.error("Failed to save drafts!");
                    return;
                }
                self.finish_removal(&roots, true);
            }
        }
    }

    /// Close the collections, with Bruno's toast: from the drafts dialog
    /// it counts them.
    pub(super) fn finish_removal(&mut self, roots: &[PathBuf], from_drafts: bool) {
        self.removal = None;
        // Recents lists closed collections too.
        let closed: Vec<(PathBuf, String)> = roots
            .iter()
            .filter_map(|root| {
                Some((
                    root.clone(),
                    self.collection_title(self.collection_index(root)?),
                ))
            })
            .collect();
        self.record_recent(&closed);
        for root in roots {
            self.remove_now(root);
            self.openapi_forget(root);
        }
        let word = plural("Collection", roots.len());
        if from_drafts {
            self.toasts
                .success(format!("{} {word} removed from workspace", roots.len()));
        } else {
            self.toasts
                .success(format!("{word} removed from workspace"));
        }
    }

    /// Run `f` in the open collection at `root`, active or parked.
    pub(super) fn in_collection<R>(
        &mut self,
        root: &Path,
        f: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        let i = self.collection_index(root)?;
        if Some(i) == self.current {
            Some(f(self))
        } else {
            Some(self.with_parked(i, f))
        }
    }
}
