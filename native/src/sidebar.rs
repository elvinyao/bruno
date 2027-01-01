use crate::{
    theme::*,
    workspace::{Row, Tree},
};
use eframe::egui::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// One open collection's tree in the sidebar (B14: one per collection).
#[derive(Default)]
pub struct Sidebar {
    pub tree: Tree,
    closed: HashSet<PathBuf>,
    collapsed: bool,
    /// The search the visible rows were picked for.
    filter: String,
    /// Collapsed by its chevron while searching; cleared when the search
    /// text changes, like Bruno.
    search_collapsed: bool,
    indices: Vec<usize>,
    /// HTTP requests whose example rows are shown (Bruno's request
    /// chevron; requests start collapsed).
    examples_open: HashSet<PathBuf>,
    /// The rows a draw lays out.
    shown: Vec<Shown>,
    /// The tree came from a scan (before that, no "+ Add request" row).
    scanned: bool,
}

/// A row a draw lays out: a tree row, example `n` of one, or Bruno's
/// "+ Add request" row (EmptyCtaRow) of an empty folder (`Some`, by its
/// row) or of an empty collection (`None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Row(usize),
    Example(usize, usize),
    Cta(Option<usize>),
}

/// What the sidebar shares across collections: the search, the row with
/// keyboard focus and the clipboard state.
#[derive(Default)]
pub struct Shell {
    /// Whether the internal item clipboard holds something to paste.
    pub can_paste: bool,
    /// Whether any open collection has unsaved request changes (Save all).
    pub has_drafts: bool,
    /// Whether More actions offers "Git (workspace)": a workspace other
    /// than the default one is active (B14b).
    pub workspace_git: bool,
    /// A dialog is up: its Escape is its own, not the sidebar's.
    pub held: bool,
    filter: String,
    searching: bool,
    focus: bool,
    /// The row that last took keyboard focus, for the row shortcuts.
    focused: Option<(Id, PathBuf, bool)>,
    /// Bruno's InlineCollectionCreator while shown (B15c).
    pub creating: Option<InlineCreate>,
    /// Bruno's sidebar multi-selection (B19): selected collection roots
    /// and items, in the order they were picked.
    pub selected: Vec<PathBuf>,
    /// The row last clicked, where a Shift+click range starts.
    anchor: Option<PathBuf>,
    /// The row the last click landed on: a double click counts only on
    /// the same row.
    last_click: Option<PathBuf>,
    /// A row to scroll into view on the next draw (Bruno's sidebar reveal
    /// request, RQ-006).
    pub reveal: Option<PathBuf>,
    /// The Collections section is folded (Bruno's sidebar accordion).
    pub section_collapsed: bool,
    /// The selected collections, in sidebar order, while the selection
    /// holds nothing else: a drag of one of them moves them all.
    drag_roots: Vec<PathBuf>,
    /// Every open collection's root, for the drag preview's count.
    roots: Vec<PathBuf>,
}

/// A folded section's height: Collections' header and rule, and the API
/// Specs and Mock Servers headers with their margins.
pub const SECTION_HEADERS: [f32; 3] = [30., 36., 36.];

/// Bruno's SidebarContent layout: the open sections split what the
/// folded ones' headers leave; with none open, the headers stack at the
/// top.
pub fn section_heights(total: f32, open: [bool; 3]) -> [f32; 3] {
    let count = open.iter().filter(|o| **o).count();
    let folded: f32 = (0..3)
        .filter(|&i| !open[i])
        .map(|i| SECTION_HEADERS[i])
        .sum();
    let share = if count == 0 {
        0.
    } else {
        ((total - folded) / count as f32).max(SECTION_HEADERS[0])
    };
    std::array::from_fn(|i| if open[i] { share } else { SECTION_HEADERS[i] })
}

/// What a draw collects to act on once every collection is laid out.
#[derive(Default)]
struct Pending {
    /// A Shift+click: select from the anchor to this row.
    range: Option<PathBuf>,
    /// A bulk menu choice.
    bulk: Option<BulkCommand>,
}

/// The bulk menu's commands (Bruno's BulkActionsDropdown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BulkCommand {
    Remove,
    Toggle,
    Delete,
}

/// What the bulk menu offers for the selection (Bruno's
/// getBulkActionsSelection).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Bulk {
    pure_collections: bool,
    can_collapse: bool,
    can_delete: bool,
    all_collapsed: bool,
}

/// Items dragged in the sidebar (B19): their collection and the items in
/// sidebar order, with the preview's label.
#[derive(Clone, Debug)]
pub struct DraggedItems {
    pub root: PathBuf,
    pub items: Vec<PathBuf>,
    label: String,
    /// The preview's icon for one item: a folder or a file (Bruno's
    /// getSingleDragIcon); none for a selection's summary.
    folder: Option<bool>,
    /// A selection that cannot move together (collections, several
    /// collections): every drop is refused.
    disabled: bool,
}

/// The inline creator's name box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineCreate {
    pub name: String,
    /// Focus the box and select its text on the next frame.
    focus: bool,
}

/// One collection of the sidebar for a draw.
pub struct Entry<'a> {
    /// The collection's index in the app's list.
    pub index: usize,
    pub root: &'a Path,
    pub view: &'a mut Sidebar,
    /// Whether it is the active collection.
    pub active: bool,
    /// Whether it is being scanned (Bruno's isLoading spinner).
    pub loading: bool,
    /// The open request of the active collection.
    pub current: Option<&'a Path>,
    /// The title until the first scan.
    pub fallback: &'a str,
    /// The collection is outside the workspace folder: its menu offers
    /// "Move into Workspace".
    pub external: bool,
    /// The active tab shows this example of `current` (B16).
    pub current_example: Option<usize>,
}

/// Commands of the collection and item context menus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    NewRequest,
    NewFolder,
    Run,
    Git,
    Clone,
    Copy,
    Paste,
    Rename,
    Collapse,
    Reveal,
    Info,
    Settings,
    Delete,
    /// Bruno's "Generate Code" on an HTTP or GraphQL request.
    GenerateCode,
    /// The collection's Share dialog (B12).
    Share,
    /// The collection's Generate Docs dialog (B12).
    GenerateDocs,
    /// Bruno's "Remove": close the collection (B14).
    Remove,
    /// Bruno's "Open in Terminal" (B14b).
    OpenInTerminal,
    /// Bruno's "Move into Workspace", for a collection outside the
    /// workspace folder (B15b).
    MoveToWorkspace,
    /// Bruno's "Create Example" on an HTTP request (B16).
    CreateExample,
    /// Bruno's "Create Mock server": Create Mock Server linked to the
    /// collection (B17).
    CreateMockServer,
    /// Bruno's "OpenAPI": the collection's OpenAPI sync tab (B18).
    OpenApiSync,
    /// Bruno's folder "Ignore": the Ignore Folder confirmation (B19).
    Ignore,
}

/// What an example row asks for (Bruno's ExampleItem, B16).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExampleCommand {
    Open,
    Rename,
    Clone,
    GenerateCode,
    Delete,
}

/// A ghost row's menu: a collection the workspace lists with a Git remote
/// that is not cloned here (B14b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhostCommand {
    Clone,
    CopyUrl,
    RemoveRemote,
}

pub enum Action {
    /// Open a request of collection `usize`.
    Open(usize, PathBuf),
    Refresh,
    /// The section's "New collection" (+): the inline creator (B15c).
    NewCollection,
    /// The inline creator submitted its name; `true` when a click
    /// elsewhere submitted it.
    CreateCollection(String, bool),
    /// The inline creator's "Advanced options": the Create Collection
    /// dialog with the name typed so far.
    AdvancedCreate(String),
    /// The empty state's "Open": the Open collection modal's Choose
    /// folder page.
    OpenChooseFolder,
    /// A menu command or row shortcut on collection `usize`'s root.
    Root(usize, Command),
    /// A menu command or row shortcut on a request (`false`) or folder.
    Item(usize, Command, PathBuf, bool),
    /// Example `usize` (by its index in the file) of a request of
    /// collection `usize`.
    Example(usize, PathBuf, usize, ExampleCommand),
    /// More actions › Sort A-Z / Sort Z-A / Clear sort.
    Sort,
    /// More actions › Close all.
    CloseAll,
    /// More actions › Save all.
    SaveAll,
    /// A collection dragged onto another: the dragged one's root (which
    /// stays right if the list changes during the drag) and the target's
    /// index.
    Move(Vec<PathBuf>, usize),
    /// A collection of the last session whose folder could not be opened:
    /// try again.
    Retry(PathBuf),
    /// Take such a collection off the list.
    Forget(PathBuf),
    /// More actions › Open in Terminal, at the workspace (B14b).
    Terminal,
    /// More actions › Git (workspace).
    WorkspaceGit,
    /// The Open collection modal on its last page.
    OpenModal,
    /// A ghost row, by its index in the list given to `draw`.
    Ghost(usize, GhostCommand),
    /// "+ Add request" › a type, in a folder (or the root) of collection
    /// `usize` (B19).
    AddRequest(usize, PathBuf, crate::fsops::RequestKind),
    /// A request or folder row double-clicked: make its tab permanent.
    Pin(usize, PathBuf),
    /// Items dropped on a row of collection `usize`: the dragged items,
    /// the target row, whether it is a folder (or the collection), and
    /// where on it they went.
    DropItems {
        index: usize,
        items: Vec<PathBuf>,
        target: PathBuf,
        target_is_dir: bool,
        drop: crate::fsops::Drop,
    },
    /// An InvalidFilesBadge's "See here" in collection `usize`: its
    /// Overview, scrolled to "Following requests were not loaded" (B23).
    InvalidFiles(usize),
    /// The bulk menu's "Remove Selected": close these collections.
    RemoveCollections(Vec<PathBuf>),
    /// The bulk menu's "Delete": these items (collection root, path, is a
    /// folder), in sidebar order.
    DeleteItems(Vec<(PathBuf, PathBuf, bool)>),
}

/// The payload of a dragged collection row: its root, or every selected
/// collection in sidebar order when it is one of several selected
/// collections (Bruno's multiDragCollections), with the preview's label.
#[derive(Clone, Debug)]
struct DraggedCollection {
    roots: Vec<PathBuf>,
    label: String,
}

fn shortcut(ui: &Ui, key: Key) -> String {
    ui.ctx()
        .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
}

fn entry(ui: &mut Ui, label: &str, key: Option<Key>) -> bool {
    let mut button = Button::new(label);
    if let Some(key) = key {
        button = button.shortcut_text(shortcut(ui, key));
    }
    ui.add(button).clicked()
}

/// "Open in Terminal" with its key binding.
fn terminal_entry(ui: &mut Ui) -> bool {
    ui.add(
        Button::new("Open in Terminal")
            .shortcut_text(crate::prefs::keymap::shortcut_text("openTerminal")),
    )
    .clicked()
}

fn root_menu(ui: &mut Ui, can_paste: bool, external: bool) -> Option<Command> {
    ui.set_min_width(190.);
    let mut chosen = None;
    let mut add = |ui: &mut Ui, label: &str, key, command| {
        if entry(ui, label, key) {
            chosen = Some(command);
        }
    };
    add(ui, "New Request", Some(Key::N), Command::NewRequest);
    add(ui, "New Folder", None, Command::NewFolder);
    add(ui, "Run", None, Command::Run);
    add(ui, "Clone", Some(Key::D), Command::Clone);
    add(ui, "OpenAPI", None, Command::OpenApiSync);
    add(ui, "Git", None, Command::Git);
    if can_paste {
        add(ui, "Paste", Some(Key::V), Command::Paste);
    }
    add(ui, "Rename", Some(Key::R), Command::Rename);
    add(ui, "Share", None, Command::Share);
    add(ui, "Generate Docs", None, Command::GenerateDocs);
    add(ui, "Collapse", None, Command::Collapse);
    add(ui, crate::fsops::reveal_label(), None, Command::Reveal);
    add(ui, "Create Mock server", None, Command::CreateMockServer);
    ui.separator();
    add(ui, "Settings", None, Command::Settings);
    let terminal = terminal_entry(ui);
    if external {
        add(ui, "Move into Workspace", None, Command::MoveToWorkspace);
    }
    add(ui, "Remove", None, Command::Remove);
    if terminal {
        chosen = Some(Command::OpenInTerminal);
    }
    chosen
}

/// Whether a row is an HTTP or GraphQL request, which Generate Code takes.
pub fn generates_code(row: &Row) -> bool {
    !row.directory && !matches!(row.method.as_str(), "WS" | "GRPC")
}

/// Whether a row is an HTTP request, which Bruno gives examples.
pub fn takes_examples(row: &Row) -> bool {
    !row.directory && !matches!(row.method.as_str(), "WS" | "GRPC" | "GQL")
}

/// Bruno's ExampleItem menu.
fn example_menu(ui: &mut Ui) -> Option<ExampleCommand> {
    ui.set_min_width(170.);
    let mut chosen = None;
    for (label, command) in [
        ("Rename", ExampleCommand::Rename),
        ("Clone", ExampleCommand::Clone),
        ("Generate Code", ExampleCommand::GenerateCode),
    ] {
        if ui.button(label).clicked() {
            chosen = Some(command);
        }
    }
    ui.separator();
    if ui
        .add(Button::new(RichText::new("Delete").color(red())))
        .clicked()
    {
        chosen = Some(ExampleCommand::Delete);
    }
    chosen
}

fn item_menu(ui: &mut Ui, row: &Row, can_paste: bool) -> Option<Command> {
    let directory = row.directory;
    ui.set_min_width(190.);
    let mut chosen = None;
    let mut add = |ui: &mut Ui, label: &str, key, command| {
        if entry(ui, label, key) {
            chosen = Some(command);
        }
    };
    if directory {
        add(ui, "New Request", Some(Key::N), Command::NewRequest);
        add(ui, "New Folder", None, Command::NewFolder);
        add(ui, "Run", None, Command::Run);
    }
    add(ui, "Clone", Some(Key::D), Command::Clone);
    add(ui, "Copy", Some(Key::C), Command::Copy);
    if directory && can_paste {
        add(ui, "Paste", Some(Key::V), Command::Paste);
    }
    add(ui, "Rename", Some(Key::R), Command::Rename);
    // Bruno runs a WebSocket or gRPC request from its menu.
    if !directory && !generates_code(row) {
        add(ui, "Run", None, Command::Run);
    }
    if generates_code(row) {
        add(ui, "Generate Code", None, Command::GenerateCode);
    }
    if takes_examples(row) {
        add(ui, "Create Example", None, Command::CreateExample);
    }
    add(ui, crate::fsops::reveal_label(), None, Command::Reveal);
    if directory {
        add(ui, "Ignore", None, Command::Ignore);
    }
    ui.separator();
    add(ui, "Info", None, Command::Info);
    let terminal = if directory {
        add(ui, "Settings", None, Command::Settings);
        terminal_entry(ui)
    } else {
        false
    };
    if ui
        .add(Button::new(RichText::new("Delete").color(red())))
        .clicked()
    {
        chosen = Some(Command::Delete);
    }
    if terminal {
        chosen = Some(Command::OpenInTerminal);
    }
    chosen
}

/// The item menu, for tests of its entries.
#[cfg(test)]
pub fn item_menu_for_tests(ui: &mut Ui, row: &Row, can_paste: bool) -> Option<Command> {
    item_menu(ui, row, can_paste)
}

/// A "…" button at the right end of a row, shown while the row is hovered or
/// its menu is open. Returns the button's response.
fn more_button(ui: &mut Ui, rect: Rect, id: Id, row_hovered: bool) -> Response {
    let button = Rect::from_center_size(rect.right_center() - vec2(16., 0.), vec2(20., 20.));
    let id = id.with("more");
    // The same id that `Popup::default_response_id` gives the response.
    let open = Popup::is_id_open(ui.ctx(), id.with("popup"));
    // While hidden, the button must not take clicks meant for the row.
    let sense = if row_hovered || open {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(button, id, sense);
    debug_assert_eq!(Popup::default_response_id(&response), id.with("popup"));
    if row_hovered || open {
        if response.hovered() || open {
            ui.painter().rect_filled(button, 4, edge());
        }
        Icon::Dots.paint(
            ui,
            button.center(),
            15.,
            if response.hovered() { ink() } else { muted() },
        );
    }
    if row_hovered || open {
        response.on_hover_text("More actions")
    } else {
        response
    }
}

impl Sidebar {
    pub fn replace(&mut self, tree: Tree) {
        self.tree = tree;
        self.scanned = true;
        self.refilter()
    }
    fn refilter(&mut self) {
        let query = self.filter.trim().to_owned();
        self.indices = self.tree.visible(&query, &self.closed);
        // Example rows follow their request: always while searching, else
        // once its chevron opened them.
        let searching = !query.is_empty();
        self.shown = Vec::with_capacity(self.indices.len() + 1);
        if !searching && self.scanned && self.tree.rows.is_empty() {
            self.shown.push(Shown::Cta(None));
        }
        let rows = &self.tree.rows;
        for &i in &self.indices {
            self.shown.push(Shown::Row(i));
            let row = &rows[i];
            if row.directory {
                // Bruno's empty-folder row, under an open folder.
                let empty = rows.get(i + 1).is_none_or(|next| next.depth <= row.depth);
                if !searching && empty && !self.closed.contains(&row.path) {
                    self.shown.push(Shown::Cta(Some(i)));
                }
            } else if searching || self.examples_open.contains(&row.path) {
                self.shown
                    .extend((0..row.examples.len()).map(|n| Shown::Example(i, n)));
            }
        }
    }
    /// A request's example names after its examples changed.
    pub fn set_examples(&mut self, path: &Path, names: Vec<String>) {
        if let Some(row) = self.tree.rows.iter_mut().find(|r| r.path == path) {
            row.examples = names;
            self.refilter();
        }
    }
    /// Show or hide a request's example rows.
    pub fn toggle_examples(&mut self, path: &Path) {
        if !self.examples_open.remove(path) {
            self.examples_open.insert(path.to_owned());
        }
        self.refilter();
    }
    /// Show a request's example rows.
    pub fn show_examples(&mut self, path: &Path) {
        if self.examples_open.insert(path.to_owned()) {
            self.refilter();
        }
    }
    /// Whether a request's example rows are shown.
    #[cfg(test)]
    pub fn examples_shown(&self, path: &Path) -> bool {
        self.examples_open.contains(path)
    }
    /// Follow the shared search text.
    fn follow(&mut self, filter: &str) {
        if self.filter != filter {
            self.filter = filter.to_owned();
            self.search_collapsed = false;
            self.refilter();
        }
    }
    /// Expand every folder above `path` so that it is visible.
    pub fn reveal(&mut self, path: &Path) {
        self.collapsed = false;
        let before = self.closed.len();
        self.closed
            .retain(|closed| !path.starts_with(closed) || closed == path);
        if self.closed.len() != before {
            self.refilter();
        }
    }
    /// Whether a folder is collapsed.
    #[cfg(test)]
    pub fn is_closed(&self, path: &Path) -> bool {
        self.closed.contains(path)
    }
    /// Expand a folder.
    pub fn expand(&mut self, path: &Path) {
        self.reveal(path);
        if self.closed.remove(path) {
            self.refilter();
        }
    }
    /// Expand the collection's own row; its folders stay as they are.
    pub fn expand_collection(&mut self) {
        self.collapsed = false;
    }
    /// Collapse the collection and every folder in it.
    pub fn collapse_all(&mut self) {
        self.collapsed = true;
        self.closed = self
            .tree
            .rows
            .iter()
            .filter(|row| row.directory)
            .map(|row| row.path.clone())
            .collect();
        self.refilter();
    }
    /// Whether a search hides the whole collection: neither its name
    /// (`fallback` before the first scan) nor anything in it matches, as
    /// Bruno's doesCollectionHaveItemsMatchingSearchText.
    fn hidden_by_search(&self, fallback: &str) -> bool {
        let name = if self.tree.title.is_empty() {
            fallback
        } else {
            &self.tree.title
        };
        !self.filter.is_empty()
            && self.indices.is_empty()
            && !name
                .to_lowercase()
                .contains(&self.filter.trim().to_lowercase())
    }
    /// The rows a draw shows, as indices into the tree's rows.
    #[cfg(test)]
    pub fn shown_rows(&self) -> &[usize] {
        if self.hides_rows() {
            &[]
        } else {
            &self.indices
        }
    }
    fn hides_rows(&self) -> bool {
        self.filter.is_empty() && self.collapsed || !self.filter.is_empty() && self.search_collapsed
    }
    /// The tree and example rows a draw lays out, as (row, example).
    #[cfg(test)]
    pub fn shown_entries(&self) -> Vec<(usize, Option<usize>)> {
        self.layout()
            .iter()
            .filter_map(|shown| match *shown {
                Shown::Row(i) => Some((i, None)),
                Shown::Example(i, n) => Some((i, Some(n))),
                Shown::Cta(_) => None,
            })
            .collect()
    }
    /// The rows a draw lays out.
    pub fn layout(&self) -> &[Shown] {
        if self.hides_rows() {
            &[]
        } else {
            &self.shown
        }
    }
    /// Bruno's match count: the requests and folders the search found.
    pub fn matches(&self) -> usize {
        self.tree.match_count(&self.filter)
    }
    /// The open-or-closed state of a folder row, a request's examples or
    /// the collection itself (`None`), for the bulk menu.
    fn is_collapsed(&self, row: Option<&Row>) -> bool {
        match row {
            None => self.collapsed,
            Some(row) if row.directory => self.closed.contains(&row.path),
            Some(row) => !self.examples_open.contains(&row.path),
        }
    }
    fn set_collapsed(&mut self, path: Option<&Path>, collapse: bool) {
        let Some(path) = path else {
            self.collapsed = collapse;
            return;
        };
        let directory = self
            .tree
            .rows
            .iter()
            .find(|row| row.path == path)
            .map(|row| row.directory);
        match directory {
            Some(true) if collapse => {
                self.closed.insert(path.to_owned());
            }
            Some(true) => {
                self.closed.remove(path);
            }
            Some(false) if collapse => {
                self.examples_open.remove(path);
            }
            Some(false) => {
                self.examples_open.insert(path.to_owned());
            }
            None => return,
        }
        self.refilter();
    }
}

impl Shell {
    /// The row with keyboard focus: (path, is a folder or the root).
    pub fn focused(&self, ctx: &Context) -> Option<(PathBuf, bool)> {
        let (id, path, directory) = self.focused.as_ref()?;
        ctx.memory(|m| m.has_focus(*id))
            .then(|| (path.clone(), *directory))
    }
    pub fn search(&mut self) {
        self.searching = true;
        self.focus = true;
    }
    /// Bruno's toggleSidebarSearch (Search Sidebar, Cmd/Ctrl+F): show
    /// and focus the search box, or close it.
    pub fn toggle_search(&mut self) {
        if self.searching {
            self.clear_search();
        } else {
            self.search();
        }
    }
    #[cfg(test)]
    pub fn is_searching(&self) -> bool {
        self.searching
    }
    /// Search for `text`, as typed in the search box.
    #[cfg(test)]
    pub fn set_filter(&mut self, text: &str) {
        self.searching = true;
        self.filter = text.into();
    }
    /// Show the inline creator with `name` selected.
    pub fn start_create(&mut self, name: String) {
        self.creating = Some(InlineCreate { name, focus: true });
    }

    /// Bruno's InlineCollectionCreator: the name box, "Advanced options",
    /// "Create" and "Cancel". Enter or a click elsewhere submits, Escape
    /// cancels.
    fn inline_creator(&mut self, ui: &mut Ui) -> Option<Action> {
        let creating = self.creating.as_mut()?;
        let mut action = None;
        let mut cancel = false;
        let id = Id::new("inline-collection-input");
        let row = ui.horizontal(|ui| {
            ui.add_space(8.);
            let input = TextEdit::singleline(&mut creating.name)
                .id(id)
                .desired_width((ui.available_width() - 82.).max(60.))
                .show(ui);
            if std::mem::take(&mut creating.focus) {
                input.response.request_focus();
                let mut state = input.state.clone();
                let end = creating.name.chars().count();
                state.cursor.set_char_range(Some(text::CCursorRange::two(
                    text::CCursor::new(0),
                    text::CCursor::new(end),
                )));
                state.store(ui.ctx(), id);
            }
            if Icon::Settings.button(ui, "Advanced options").clicked() {
                action = Some(Action::AdvancedCreate(creating.name.trim().to_owned()));
            }
            if Icon::Check.button(ui, "Create").clicked() {
                action = Some(Action::CreateCollection(creating.name.clone(), false));
            }
            if Icon::X.button(ui, "Cancel").clicked() {
                cancel = true;
            }
            input.response
        });
        let input = row.inner;
        if action.is_none() && !cancel && input.lost_focus() {
            let (enter, escape) =
                ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            let pointer = ui.input(|i| i.pointer.interact_pos());
            let on_row = pointer.is_some_and(|p| row.response.rect.contains(p));
            if escape {
                cancel = true;
            } else if enter {
                action = Some(Action::CreateCollection(creating.name.clone(), false));
            } else if on_row {
                // A press on the row's own buttons keeps the box going.
                input.request_focus();
            } else {
                action = Some(Action::CreateCollection(creating.name.clone(), true));
            }
        }
        ui.add_space(6.);
        if cancel {
            self.creating = None;
        }
        action
    }

    fn clear_search(&mut self) {
        self.searching = false;
        self.filter.clear();
    }
    /// Cmd/Ctrl + C, V, D and R on the focused row (Cmd/Ctrl + N is handled
    /// by the app through `focused`). On a request row, Paste goes into the
    /// request's folder.
    fn shortcut(&self, ui: &Ui, id: Id) -> Option<Command> {
        if !ui.memory(|m| m.has_focus(id)) {
            return None;
        }
        ui.input_mut(|i| {
            let copy = i.events.iter().any(|e| matches!(e, Event::Copy));
            let paste = i.events.iter().any(|e| matches!(e, Event::Paste(_)));
            if copy {
                i.events.retain(|e| !matches!(e, Event::Copy));
                Some(Command::Copy)
            } else if paste && self.can_paste {
                i.events.retain(|e| !matches!(e, Event::Paste(_)));
                Some(Command::Paste)
            } else if crate::prefs::keymap::consume(i, "cloneItem") {
                Some(Command::Clone)
            } else if crate::prefs::keymap::consume(i, "renameItem") {
                Some(Command::Rename)
            } else {
                None
            }
        })
    }

    /// The Collections section: its header, the search and every open
    /// collection in `entries` (in the sidebar's order).
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        entries: &mut [Entry],
        missing: &[PathBuf],
        ghosts: &[(String, String)],
        sort: (&str, Glyph),
        refresh: bool,
    ) -> Option<Action> {
        let mut action = None;
        ui.spacing_mut().item_spacing = vec2(2., 0.);
        // Bruno's SidebarSection header: a click folds or opens the
        // section; its buttons (laid over it) keep their own clicks.
        let header = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 29.));
        let toggle = ui.interact(
            header,
            Id::new("collections-section-header"),
            Sense::click(),
        );
        let mut pressed = false;
        let bar = ui.horizontal(|ui| {
            ui.set_height(29.);
            ui.add_space(6.);
            let chevron = if self.section_collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            let pos = ui.allocate_space(vec2(12., 12.)).1.center();
            chevron.paint(ui, pos, 12., muted());
            ui.add_space(3.);
            let pos = ui.allocate_space(vec2(15., 15.)).1.center();
            Icon::Box.paint(ui, pos, 15., muted());
            ui.add_space(5.);
            // Not selectable: the header takes the click.
            ui.add(Label::new(RichText::new("Collections").font(bold(12.))).selectable(false));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(5.);
                let more = Icon::Dots.button(ui, "More actions");
                pressed |= more.clicked();
                Popup::menu(&more).width(190.).show(|ui| {
                    let some = !entries.is_empty();
                    // Bruno's sort entry carries the icon of the next order.
                    let (label, glyph) = sort;
                    let entry = ui.add_enabled(some, Button::new(format!("      {label}")));
                    let color = if some { ink() } else { muted() };
                    glyph.paint_in(ui, entry.rect.left_center() + vec2(11., 0.), 14., color);
                    if entry.clicked() {
                        action = Some(Action::Sort);
                    }
                    if ui.add_enabled(some, Button::new("Close all")).clicked() {
                        action = Some(Action::CloseAll);
                    }
                    if terminal_entry(ui) {
                        action = Some(Action::Terminal);
                    }
                    let save = Button::new("Save all")
                        .shortcut_text(crate::prefs::keymap::shortcut_text("saveAllWorkspace"));
                    if ui.add_enabled(self.has_drafts, save).clicked() {
                        action = Some(Action::SaveAll);
                    }
                    if self.workspace_git && ui.button("Git (workspace)").clicked() {
                        action = Some(Action::WorkspaceGit);
                    }
                    // Rust has no file watcher: Refresh rescans (D53).
                    if refresh {
                        ui.separator();
                        if ui.button("Refresh").clicked() {
                            action = Some(Action::Refresh);
                        }
                    }
                });
                // Bruno names the import shortcut in the tooltip.
                let keys = crate::prefs::keymap::shortcut_text("importCollection");
                let tip = if keys.is_empty() {
                    "Open or Import collection".to_owned()
                } else {
                    format!("Open or Import collection ({keys})")
                };
                if Icon::FolderPlus.button(ui, &tip).clicked() {
                    pressed = true;
                    action = Some(Action::OpenModal);
                }
                if Icon::Plus.button(ui, "New collection").clicked() {
                    pressed = true;
                    action = Some(Action::NewCollection);
                }
                if Icon::Search.button(ui, "Search requests").clicked() {
                    pressed = true;
                    if self.searching {
                        self.clear_search()
                    } else {
                        self.search()
                    }
                }
            });
        });
        rule(ui, bar.response.rect);
        if toggle.clicked() {
            self.section_collapsed = !self.section_collapsed;
        } else if pressed || action.is_some() || self.creating.is_some() || self.focus {
            // Bruno's section actions open a folded section.
            self.section_collapsed = false;
        }
        if self.section_collapsed {
            return action;
        }
        ui.add_space(8.);
        if entries.is_empty() {
            self.selected.clear();
            if self.creating.is_some() {
                if let Some(chosen) = self.inline_creator(ui) {
                    action = Some(chosen);
                }
            } else {
                // Bruno's CreateOrOpenCollection.
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No collections found.").size(12.));
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        let words = 110.;
                        ui.add_space(((ui.available_width() - words) / 2.).max(0.));
                        ui.spacing_mut().item_spacing.x = 3.;
                        if ui.link(RichText::new("Create").size(12.)).clicked() {
                            action = Some(Action::NewCollection);
                        }
                        ui.label(RichText::new("or").size(12.));
                        if ui.link(RichText::new("Open").size(12.)).clicked() {
                            action = Some(Action::OpenChooseFolder);
                        }
                        ui.label(RichText::new("Collection.").size(12.));
                    });
                });
            }
            ui.add_space(8.);
            failed_rows(ui, missing, &mut action);
            ghost_rows(ui, ghosts, &mut action);
            return action;
        }
        // An Escape that a dialog or a text field takes (Bruno's
        // e.defaultPrevented) is not the sidebar's.
        let escape = !self.held && ui.input(|i| i.key_pressed(Key::Escape));
        let search_id = Id::new("sidebar-search");
        let search_focused = ui.memory(|m| m.has_focus(search_id));
        // Bruno's useClearSidebarSelectionOnEscape.
        if !self.selected.is_empty()
            && escape
            && !search_focused
            && !ui.ctx().wants_keyboard_input()
        {
            self.selected.clear();
        }
        if self.searching {
            ui.horizontal(|ui| {
                ui.add_space(8.);
                let input = ui.add(
                    TextEdit::singleline(&mut self.filter)
                        .id(search_id)
                        .desired_width(ui.available_width() - 40.)
                        .hint_text("Search requests..."),
                );
                if std::mem::take(&mut self.focus) {
                    input.request_focus();
                }
                // Bruno's clear icon empties the box and keeps it open.
                if !self.filter.is_empty() && Icon::X.button(ui, "Clear search").clicked() {
                    self.filter.clear();
                    input.request_focus();
                }
            });
        }
        for entry in entries.iter_mut() {
            entry.view.follow(&self.filter);
        }
        if self.searching {
            if !self.filter.trim().is_empty() {
                // Bruno's match count: the requests and folders found.
                let count: usize = entries
                    .iter()
                    .filter(|entry| !entry.view.hidden_by_search(entry.fallback))
                    .map(|entry| entry.view.matches())
                    .sum();
                let text = if count == 1 {
                    "1 match".to_owned()
                } else {
                    format!("{count} matches")
                };
                ui.add_space(3.);
                ui.horizontal(|ui| {
                    ui.add_space(10.);
                    ui.label(RichText::new(text).size(11.).color(muted()));
                });
            }
            ui.add_space(6.);
        }
        if self.creating.is_some() {
            if let Some(chosen) = self.inline_creator(ui) {
                action = Some(chosen);
            }
        }
        let bulk = if self.selected.len() > 1 {
            bulk_info(&self.selected, entries).0
        } else {
            Bulk::default()
        };
        self.roots = entries.iter().map(|entry| entry.root.to_owned()).collect();
        self.drag_roots = if bulk.pure_collections {
            entries
                .iter()
                .filter(|entry| self.selected.iter().any(|p| p == entry.root))
                .map(|entry| entry.root.to_owned())
                .collect()
        } else {
            vec![]
        };
        let mut focus = None;
        let mut pending = Pending::default();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // A click on the list's bare background clears the
                // selection (Bruno's handleContainerClick); rows above it
                // take their own clicks.
                let background = ui.interact(
                    ui.max_rect(),
                    Id::new("sidebar-collections-background"),
                    Sense::click(),
                );
                for entry in entries.iter_mut() {
                    if entry.view.hidden_by_search(entry.fallback) {
                        continue;
                    }
                    if let Some(chosen) = self.collection(ui, entry, &mut focus, bulk, &mut pending)
                    {
                        action = Some(chosen);
                    }
                }
                // A reveal no collection shows is dropped.
                self.reveal = None;
                if self.filter.is_empty() {
                    failed_rows(ui, missing, &mut action);
                    ghost_rows(ui, ghosts, &mut action);
                }
                if background.clicked() {
                    self.selected.clear();
                }
            });
        if focus.is_some() {
            self.focused = focus;
        }
        if let Some(target) = pending.range {
            self.select_range(entries, &target);
        }
        if let Some(command) = pending.bulk {
            if let Some(chosen) = self.bulk(entries, command) {
                action = Some(chosen);
            }
        }
        drag_preview(ui.ctx());
        action
    }

    /// Bruno's selectSidebarRange: the visible rows from the anchor to
    /// `target`, collections included, become the selection.
    fn select_range(&mut self, entries: &[Entry], target: &Path) {
        let mut order: Vec<&Path> = Vec::new();
        for entry in entries {
            if entry.view.hidden_by_search(entry.fallback) {
                continue;
            }
            order.push(entry.root);
            for shown in entry.view.layout() {
                if let Shown::Row(i) = *shown {
                    order.push(&entry.view.tree.rows[i].path);
                }
            }
        }
        let Some(end) = order.iter().position(|p| *p == target) else {
            return;
        };
        let start = self
            .anchor
            .as_deref()
            .and_then(|anchor| order.iter().position(|p| *p == anchor))
            .unwrap_or(end);
        let (from, to) = (start.min(end), start.max(end));
        self.selected = order[from..=to].iter().map(|p| p.to_path_buf()).collect();
    }

    /// Carry out a bulk menu choice on the selection.
    fn bulk(&mut self, entries: &mut [Entry], command: BulkCommand) -> Option<Action> {
        let (bulk, effective) = bulk_info(&self.selected, entries);
        self.selected.clear();
        self.anchor = None;
        match command {
            BulkCommand::Remove => Some(Action::RemoveCollections(
                effective
                    .iter()
                    .filter(|(_, row)| row.is_none())
                    .map(|&(e, _)| entries[e].root.to_owned())
                    .collect(),
            )),
            BulkCommand::Delete => Some(Action::DeleteItems(
                effective
                    .iter()
                    .filter_map(|&(e, row)| {
                        let row = &entries[e].view.tree.rows[row?];
                        Some((entries[e].root.to_owned(), row.path.clone(), row.directory))
                    })
                    .collect(),
            )),
            BulkCommand::Toggle => {
                // Bruno's toggleCollections: expand all when every one is
                // collapsed, else collapse all.
                let collapse = !bulk.all_collapsed;
                for (e, row) in effective {
                    let view = &mut *entries[e].view;
                    let (target, can, collapsed) = match row {
                        None => (None, true, view.is_collapsed(None)),
                        Some(i) => {
                            let row = &view.tree.rows[i];
                            (
                                Some(row.path.clone()),
                                collapsible(Some(row)),
                                view.is_collapsed(Some(row)),
                            )
                        }
                    };
                    if can && collapsed != collapse {
                        view.set_collapsed(target.as_deref(), collapse);
                    }
                }
                None
            }
        }
    }

    /// A click on a row (`path`) with the selection's modifiers: Cmd/Ctrl
    /// toggles it, Shift selects a range; true when the click was taken.
    /// A plain click clears the selection.
    fn select_click(&mut self, ui: &Ui, path: &Path, pending: &mut Pending) -> bool {
        let modifiers = ui.input(|i| i.modifiers);
        if modifiers.command {
            match self.selected.iter().position(|p| p == path) {
                Some(at) => {
                    self.selected.remove(at);
                }
                None => self.selected.push(path.to_owned()),
            }
            self.anchor = Some(path.to_owned());
            return true;
        }
        if modifiers.shift {
            pending.range = Some(path.to_owned());
            return true;
        }
        self.selected.clear();
        self.anchor = Some(path.to_owned());
        false
    }

    /// The payload a drag of `row` carries: the selection's items when the
    /// row is part of a multi-selection, else the row alone.
    fn dragged(&self, entry: EntryRef, row: &Row) -> DraggedItems {
        let multi = self.selected.len() > 1 && self.selected.contains(&row.path);
        if !multi {
            return DraggedItems {
                root: entry.root.to_owned(),
                items: vec![row.path.clone()],
                label: row.title.clone(),
                folder: Some(row.directory),
                disabled: false,
            };
        }
        // Bruno's parent-wins selection, in sidebar order.
        let rows = &entry.view.tree.rows;
        let disabled = self
            .selected
            .iter()
            .any(|p| !p.starts_with(entry.root) || p == entry.root);
        let chosen: Vec<&Row> = rows
            .iter()
            .filter(|r| self.selected.contains(&r.path))
            .collect();
        let items: Vec<&Row> = chosen
            .iter()
            .filter(|r| {
                !chosen.iter().any(|other| {
                    other.directory && other.path != r.path && r.path.starts_with(&other.path)
                })
            })
            .copied()
            .collect();
        let folders = items.iter().filter(|r| r.directory).count();
        let requests = items.len() - folders;
        // Bruno's getMultiDragLabel counts selected collections first.
        let collections = self
            .selected
            .iter()
            .filter(|p| self.roots.iter().any(|root| root == *p))
            .count();
        let mut parts = Vec::new();
        for (count, word) in [
            (collections, "collection"),
            (folders, "folder"),
            (requests, "request"),
        ] {
            if count > 0 {
                parts.push(format!(
                    "{count} {word}{}",
                    if count > 1 { "s" } else { "" }
                ));
            }
        }
        let label = match parts.split_last() {
            None => format!("{} items", self.selected.len()),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        };
        DraggedItems {
            root: entry.root.to_owned(),
            items: items.iter().map(|r| r.path.clone()).collect(),
            label,
            folder: None,
            disabled,
        }
    }

    /// One collection: its header row and, unless collapsed, its tree.
    fn collection(
        &mut self,
        ui: &mut Ui,
        entry: &mut Entry,
        focus: &mut Option<(Id, PathBuf, bool)>,
        bulk: Bulk,
        pending: &mut Pending,
    ) -> Option<Action> {
        let mut action = None;
        let index = entry.index;
        let rect = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
        let root_id = Id::new(("collection-root", entry.root));
        let searching = !self.filter.is_empty();
        let r = ui.interact(rect, root_id, Sense::click_and_drag());
        let chevron = Rect::from_min_size(rect.min, vec2(28., rect.height()));
        let on_chevron = r
            .interact_pointer_pos()
            .is_some_and(|pos| chevron.contains(pos));
        let root_selected = self.selected.iter().any(|p| p == entry.root);
        // A double click's second click is Bruno's makeTabPermanent; the
        // Collection tab here is always permanent.
        let second = r.clicked()
            && (r.double_clicked() || r.triple_clicked())
            && self.last_click.as_deref() == Some(entry.root);
        if r.clicked() {
            self.last_click = Some(entry.root.to_owned());
        }
        if r.clicked() && !(second && !on_chevron) {
            let view = &mut *entry.view;
            if on_chevron {
                if searching {
                    view.search_collapsed = !view.search_collapsed;
                } else {
                    view.collapsed = !view.collapsed;
                }
            } else if !self.select_click(ui, entry.root, pending) {
                // Bruno's collection row: expand and open its settings.
                if searching {
                    view.search_collapsed = false;
                } else {
                    view.collapsed = false;
                }
                action = Some(Action::Root(index, Command::Settings));
            }
        }
        if r.clicked() || r.secondary_clicked() {
            r.request_focus();
            *focus = Some((root_id, entry.root.to_owned(), true));
        }
        if r.has_focus() && r.clicked_elsewhere() {
            r.surrender_focus();
        }
        if !searching {
            let payload = if self.drag_roots.iter().any(|p| p == entry.root) {
                DraggedCollection {
                    roots: self.drag_roots.clone(),
                    label: format!("{} collections", self.drag_roots.len()),
                }
            } else {
                let name = if entry.view.tree.title.is_empty() {
                    entry.fallback
                } else {
                    &entry.view.tree.title
                };
                DraggedCollection {
                    roots: vec![entry.root.to_owned()],
                    label: name.to_owned(),
                }
            };
            r.dnd_set_drag_payload(payload);
            if let Some(dragged) = r.dnd_hover_payload::<DraggedCollection>() {
                if !dragged.roots.iter().any(|p| p == entry.root) {
                    ui.painter()
                        .hline(rect.x_range(), rect.top(), Stroke::new(2_f32, accent()));
                }
            }
            if let Some(dragged) = r.dnd_release_payload::<DraggedCollection>() {
                if !dragged.roots.iter().any(|p| p == entry.root) {
                    action = Some(Action::Move(dragged.roots.clone(), index));
                    if dragged.roots.len() > 1 {
                        self.selected.clear();
                    }
                }
            }
            // Requests and folders dropped on the collection go into its
            // root (Bruno's 'inside' drop).
            if let Some(dragged) = r.dnd_hover_payload::<DraggedItems>() {
                let ok = !dragged.disabled && dragged.root == entry.root;
                if ok {
                    ui.painter().rect_stroke(
                        rect.shrink(1.),
                        2,
                        Stroke::new(1.5_f32, accent()),
                        StrokeKind::Inside,
                    );
                } else {
                    ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
                }
                if ok && ui.input(|i| i.pointer.any_released()) {
                    if let Some(dragged) = r.dnd_release_payload::<DraggedItems>() {
                        action = Some(Action::DropItems {
                            index,
                            items: dragged.items.clone(),
                            target: entry.root.to_owned(),
                            target_is_dir: true,
                            drop: crate::fsops::Drop::Inside,
                        });
                        self.selected.clear();
                    }
                }
            }
        }
        let view = &mut *entry.view;
        let focused = r.has_focus();
        if root_selected {
            ui.painter().rect_filled(rect, 0, tint(accent(), 0.16));
        } else if r.contains_pointer() || focused {
            ui.painter().rect_filled(rect, 0, edge());
        }
        let p = rect.left_center();
        let closed = if searching {
            view.search_collapsed
        } else {
            view.collapsed
        };
        let arrow = if closed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        arrow.paint(ui, p + vec2(16., 0.), 14., muted());
        let title = if view.tree.title.is_empty() {
            entry.fallback
        } else {
            &view.tree.title
        };
        let font = if entry.active {
            bold(13.)
        } else {
            FontId::proportional(13.)
        };
        let end = paint_title(ui, rect, p + vec2(28., 0.), title, &self.filter, font);
        let invalid = view.tree.invalid_count(entry.root);
        if invalid_badge(ui, rect, end, invalid, root_id) {
            action = Some(Action::InvalidFiles(index));
        }
        if entry.loading {
            // Bruno's IconLoader2, at the right before the row's actions.
            let at =
                Rect::from_center_size(pos2(rect.right() - 40., rect.center().y), vec2(14., 14.));
            Spinner::new().size(14.).color(muted()).paint_at(ui, at);
        }
        let multi = root_selected && self.selected.len() > 1;
        let more = if multi {
            None
        } else {
            Some(more_button(ui, rect, root_id, r.contains_pointer()))
        };
        let mut command = None;
        let external = entry.external;
        if let Some(more) = &more {
            Popup::menu(more).show(|ui| command = root_menu(ui, self.can_paste, external));
        }
        if multi {
            r.context_menu(|ui| pending.bulk = pending.bulk.or(bulk_menu(ui, bulk)));
        } else {
            r.context_menu(|ui| command = command.or(root_menu(ui, self.can_paste, external)));
        }
        // Bruno's title={collection.name}.
        let name = title.to_owned();
        r.on_hover_text(name);
        match command {
            Some(Command::Collapse) => view.collapse_all(),
            Some(command) => action = Some(Action::Root(index, command)),
            None => {}
        }
        if let Some(command) = self.shortcut(ui, root_id) {
            if command != Command::Copy {
                action = Some(Action::Root(index, command));
            }
        }
        let mut toggle = None;
        let mut expand = None;
        let can_paste = self.can_paste;
        let filtered = searching;
        // Only the rows in view are laid out (like ScrollArea::show_rows);
        // the others take their height in one space above and below.
        let rows = view.layout();
        let gap = ui.spacing().item_spacing.y;
        let stride = 25. + gap;
        let top = ui.cursor().top();
        let clip = ui.clip_rect();
        let first = (((clip.top() - top) / stride).floor().max(0.) as usize).min(rows.len());
        let last = ((((clip.bottom() - top) / stride).ceil().max(0.) as usize) + 1)
            .clamp(first, rows.len());
        let skip = |ui: &mut Ui, count: usize| {
            if count > 0 {
                ui.allocate_space(vec2(ui.available_width(), count as f32 * stride - gap));
            }
        };
        // Bruno's sidebar reveal: scroll the row into view, laid out or not.
        if let Some(target) = self.reveal.as_deref().filter(|t| t.starts_with(entry.root)) {
            let at = rows.iter().position(
                |shown| matches!(*shown, Shown::Row(i) if view.tree.rows[i].path == target),
            );
            if let Some(at) = at {
                let rect = Rect::from_min_size(
                    pos2(ui.max_rect().left(), top + at as f32 * stride),
                    vec2(ui.available_width(), 25.),
                );
                ui.scroll_to_rect(rect, Some(Align::Center));
                self.reveal = None;
            }
        }
        skip(ui, first);
        let mut toggle_examples = None;
        let dragging = crate::sidebar::dragging(ui.ctx());
        for &shown in &rows[first..last] {
            let rect = ui.allocate_space(vec2(ui.available_width(), 25.)).1;
            let (row_index, example) = match shown {
                Shown::Cta(folder) => {
                    let dir = folder.map(|i| &view.tree.rows[i]);
                    let depth = dir.map_or(0, |row| row.depth.min(8) + 1);
                    if let Some(kind) = cta_row(ui, rect, depth, entry.root, dir) {
                        let path =
                            dir.map_or_else(|| entry.root.to_owned(), |row| row.path.clone());
                        action = Some(Action::AddRequest(index, path, kind));
                    }
                    continue;
                }
                Shown::Row(i) => (i, None),
                Shown::Example(i, n) => (i, Some(n)),
            };
            let row = &view.tree.rows[row_index];
            if let Some(n) = example {
                let current = entry.active
                    && entry.current == Some(&row.path)
                    && entry.current_example == Some(n);
                let r = example_row(ui, rect, row, n, current);
                let more = more_button(ui, r.rect, r.id, r.contains_pointer());
                let mut chosen = None;
                Popup::menu(&more).show(|ui| chosen = example_menu(ui));
                r.context_menu(|ui| chosen = chosen.or(example_menu(ui)));
                if r.clicked() {
                    chosen = Some(ExampleCommand::Open);
                }
                if let Some(command) = chosen {
                    action = Some(Action::Example(index, row.path.clone(), n, command));
                }
                continue;
            }
            let chevron = !filtered && !row.examples.is_empty();
            let selected = self.selected.contains(&row.path);
            let r = tree_row(
                ui,
                rect,
                row,
                if chevron {
                    !view.examples_open.contains(&row.path)
                } else {
                    // Searching opens every folder (Bruno's isExpanded).
                    !filtered && view.closed.contains(&row.path)
                },
                entry.active && entry.current == Some(&row.path) && entry.current_example.is_none(),
                filtered,
                selected,
                &self.filter,
            );
            let (r, end) = r;
            let invalid = if row.directory {
                view.tree.invalid_count(&row.path)
            } else {
                0
            };
            if invalid_badge(ui, r.rect, end, invalid, r.id) {
                action = Some(Action::InvalidFiles(index));
            }
            let multi = selected && self.selected.len() > 1;
            let mut command = None;
            if !multi && dragging.is_none() {
                let more = more_button(ui, r.rect, r.id, r.contains_pointer());
                Popup::menu(&more).show(|ui| command = item_menu(ui, row, can_paste));
                if more.clicked() {
                    r.request_focus();
                    *focus = Some((r.id, row.path.clone(), row.directory));
                }
            }
            if multi {
                r.context_menu(|ui| pending.bulk = pending.bulk.or(bulk_menu(ui, bulk)));
            } else {
                r.context_menu(|ui| command = command.or(item_menu(ui, row, can_paste)));
            }
            if let Some(command) = command {
                action = Some(Action::Item(
                    index,
                    command,
                    row.path.clone(),
                    row.directory,
                ));
            }
            if r.clicked() || r.secondary_clicked() {
                r.request_focus();
                *focus = Some((r.id, row.path.clone(), row.directory));
            }
            // Bruno's drag and drop (B19): not while searching.
            if !filtered {
                if r.drag_started() {
                    let payload = self.dragged(entry_ref(entry.root, view), row);
                    DragAndDrop::set_payload(ui.ctx(), payload);
                }
                if let Some(dragged) = r.dnd_hover_payload::<DraggedItems>() {
                    let y = ui
                        .input(|i| i.pointer.latest_pos())
                        .map_or(r.rect.center().y, |p| p.y);
                    let drop =
                        crate::fsops::Drop::at(row.directory, r.rect.top(), r.rect.height(), y);
                    let ok = !dragged.disabled
                        && dragged.root == entry.root
                        && dragged.items.iter().any(|item| {
                            crate::fsops::can_drop(item, &row.path, row.directory, drop)
                        });
                    if ok {
                        paint_drop(ui, r.rect, drop);
                    } else {
                        ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
                    }
                    if ok && ui.input(|i| i.pointer.any_released()) {
                        if let Some(dragged) = r.dnd_release_payload::<DraggedItems>() {
                            action = Some(Action::DropItems {
                                index,
                                items: dragged
                                    .items
                                    .iter()
                                    .filter(|item| {
                                        crate::fsops::can_drop(item, &row.path, row.directory, drop)
                                    })
                                    .cloned()
                                    .collect(),
                                target: row.path.clone(),
                                target_is_dir: row.directory,
                                drop,
                            });
                            self.selected.clear();
                        }
                    }
                }
            }
            let on_chevron = (chevron || row.directory)
                && r.interact_pointer_pos()
                    .is_some_and(|pos| chevron_rect(r.rect, row).contains(pos));
            if r.clicked() {
                // The chevrons take every click; a double click's second
                // click on the name keeps the tab instead (Bruno's
                // makeTabPermanent).
                let second = (r.double_clicked() || r.triple_clicked())
                    && self.last_click.as_ref() == Some(&row.path);
                // Only clicks on the name count towards a double click.
                self.last_click = (!on_chevron).then(|| row.path.clone());
                if self.select_click(ui, &row.path, pending) {
                } else if row.directory && on_chevron {
                    // Bruno's handleFolderCollapse.
                    toggle = Some(row.path.clone())
                } else if row.directory {
                    // Bruno's folder click: open the Folder Settings tab
                    // and expand the folder (never collapse it). A double
                    // click does the same again (its makeTabPermanent has
                    // nothing to keep: folder settings are never a preview).
                    expand = Some(row.path.clone());
                    action = Some(Action::Item(
                        index,
                        Command::Settings,
                        row.path.clone(),
                        true,
                    ));
                } else if second && !on_chevron {
                    action = Some(Action::Pin(index, row.path.clone()));
                } else if on_chevron {
                    toggle_examples = Some(row.path.clone());
                } else {
                    action = Some(Action::Open(index, row.path.clone()))
                }
            }
        }
        skip(ui, rows.len() - last);
        if let Some(path) = toggle_examples {
            view.toggle_examples(&path);
        }
        if let Some((id, path, directory)) = self.focused.clone() {
            if id != root_id && path.starts_with(entry.root) {
                if let Some(command) = self.shortcut(ui, id) {
                    action = Some(Action::Item(index, command, path, directory));
                }
            }
        }
        if let Some(path) = toggle {
            if !view.closed.remove(&path) {
                view.closed.insert(path);
            }
            view.refilter();
        }
        if let Some(path) = expand {
            if view.closed.remove(&path) {
                view.refilter();
            }
        }
        action
    }
}

/// A read-only stand-in for an entry while its view is borrowed.
struct EntryRef<'a> {
    root: &'a Path,
    view: &'a Sidebar,
}

fn entry_ref<'a>(root: &'a Path, view: &'a Sidebar) -> EntryRef<'a> {
    EntryRef { root, view }
}

/// The items being dragged, while a drag of sidebar rows is on.
pub fn dragging(ctx: &Context) -> Option<std::sync::Arc<DraggedItems>> {
    DragAndDrop::payload::<DraggedItems>(ctx)
}

/// Bruno's CollectionItemDragPreview: the dragged item's name (or the
/// selection's summary) beside the pointer; a selection that cannot move
/// together shows the not-allowed cursor.
fn drag_preview(ctx: &Context) {
    let (label, icon) = match (
        dragging(ctx),
        DragAndDrop::payload::<DraggedCollection>(ctx),
    ) {
        (Some(dragged), _) => {
            if dragged.disabled {
                ctx.set_cursor_icon(CursorIcon::NotAllowed);
            }
            let icon = dragged.folder.map(|folder| {
                if folder {
                    PreviewIcon::Folder
                } else {
                    PreviewIcon::File
                }
            });
            (dragged.label.clone(), icon)
        }
        (None, Some(dragged)) => {
            let icon = (dragged.roots.len() == 1).then_some(PreviewIcon::Book);
            (dragged.label.clone(), icon)
        }
        (None, None) => return,
    };
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    Area::new(Id::new("sidebar-drag-preview"))
        .fixed_pos(pos + vec2(12., 8.))
        .order(Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    if let Some(icon) = icon {
                        let center = ui.allocate_space(vec2(16., 16.)).1.center();
                        match icon {
                            PreviewIcon::Folder => Icon::Folder.paint(ui, center, 16., ink()),
                            PreviewIcon::File => Icon::File.paint(ui, center, 16., ink()),
                            PreviewIcon::Book => Glyph::Book.paint_in(ui, center, 16., ink()),
                        }
                    }
                    ui.label(RichText::new(&label).size(12.));
                });
            });
        });
}

/// Bruno's drag preview icons: IconFolder, IconFile, IconBook.
#[derive(Clone, Copy)]
enum PreviewIcon {
    Folder,
    File,
    Book,
}

/// The line or box that shows where a drop lands.
fn paint_drop(ui: &Ui, rect: Rect, drop: crate::fsops::Drop) {
    let stroke = Stroke::new(2_f32, accent());
    match drop {
        crate::fsops::Drop::Above => {
            ui.painter().hline(rect.x_range(), rect.top() + 1., stroke);
        }
        crate::fsops::Drop::Below => {
            ui.painter()
                .hline(rect.x_range(), rect.bottom() - 1., stroke);
        }
        crate::fsops::Drop::Inside => {
            ui.painter().rect_stroke(
                rect.shrink(1.),
                2,
                Stroke::new(1.5_f32, accent()),
                StrokeKind::Inside,
            );
        }
    }
}

/// Whether a selected entry can be collapsed or expanded: a collection
/// (`None`), a folder or a request with examples.
fn collapsible(row: Option<&Row>) -> bool {
    row.is_none_or(|row| row.directory || !row.examples.is_empty())
}

/// Bruno's getBulkActionsSelection over the selection: what the bulk menu
/// offers, and the effective selection (parent wins) as (entry, row; `None`
/// for the collection itself) in sidebar order.
fn bulk_info(selected: &[PathBuf], entries: &[Entry]) -> (Bulk, Vec<(usize, Option<usize>)>) {
    let mut resolved = Vec::new();
    for (e, entry) in entries.iter().enumerate() {
        if selected.iter().any(|p| p == entry.root) {
            resolved.push((e, None));
        }
        for (i, row) in entry.view.tree.rows.iter().enumerate() {
            if selected.contains(&row.path) {
                resolved.push((e, Some(i)));
            }
        }
    }
    let path = |&(e, row): &(usize, Option<usize>)| -> &Path {
        match row {
            None => entries[e].root,
            Some(i) => &entries[e].view.tree.rows[i].path,
        }
    };
    let effective: Vec<(usize, Option<usize>)> = resolved
        .iter()
        .filter(|item| {
            let (e, row) = **item;
            let Some(i) = row else { return true };
            let own = &entries[e].view.tree.rows[i].path;
            !resolved.iter().any(|other| {
                let (oe, orow) = *other;
                let folder = orow.is_none_or(|j| entries[oe].view.tree.rows[j].directory);
                folder && path(other) != own && own.starts_with(path(other))
            })
        })
        .copied()
        .collect();
    let has_collection = effective.iter().any(|(_, row)| row.is_none());
    let has_item = effective.iter().any(|(_, row)| row.is_some());
    let collapsible: Vec<(usize, Option<usize>)> = effective
        .iter()
        .filter(|&&(e, row)| collapsible(row.map(|i| &entries[e].view.tree.rows[i])))
        .copied()
        .collect();
    let bulk = Bulk {
        pure_collections: has_collection && !has_item,
        can_collapse: !collapsible.is_empty(),
        can_delete: !has_collection && has_item,
        all_collapsed: !collapsible.is_empty()
            && collapsible.iter().all(|&(e, row)| {
                entries[e]
                    .view
                    .is_collapsed(row.map(|i| &entries[e].view.tree.rows[i]))
            }),
    };
    (bulk, effective)
}

/// Bruno's BulkActionsDropdown.
fn bulk_menu(ui: &mut Ui, bulk: Bulk) -> Option<BulkCommand> {
    ui.set_min_width(190.);
    let toggle = if bulk.all_collapsed {
        "Expand Selected"
    } else {
        "Collapse Selected"
    };
    let mut chosen = None;
    if bulk.pure_collections {
        if ui.button("Remove Selected").clicked() {
            chosen = Some(BulkCommand::Remove);
        }
        if ui.button(toggle).clicked() {
            chosen = Some(BulkCommand::Toggle);
        }
        return chosen;
    }
    if bulk.can_collapse && ui.button(toggle).clicked() {
        chosen = Some(BulkCommand::Toggle);
    }
    if bulk.can_delete
        && ui
            .add(Button::new(RichText::new("Delete").color(red())))
            .clicked()
    {
        chosen = Some(BulkCommand::Delete);
    }
    chosen
}

/// Bruno's EmptyCtaRow: "+ Add request" under an empty folder (`dir`) or
/// collection, with its HTTP / GraphQL / gRPC / WebSocket menu.
fn cta_row(
    ui: &mut Ui,
    rect: Rect,
    depth: usize,
    root: &Path,
    dir: Option<&Row>,
) -> Option<crate::fsops::RequestKind> {
    use crate::fsops::RequestKind;
    let painter = ui.painter_at(rect);
    for level in 0..depth {
        painter.vline(
            rect.left() + 18. + level as f32 * 16.,
            rect.y_range(),
            Stroke::new(1_f32, edge()),
        );
    }
    let start = rect.left_center() + vec2(26. + depth as f32 * 16., 0.);
    let galley =
        painter.layout_no_wrap("+ Add request".into(), FontId::proportional(12.), accent());
    let link = Rect::from_min_size(start - vec2(0., galley.size().y / 2.), galley.size());
    let key = dir.map_or(root, |row| row.path.as_path());
    let response = ui.interact(link, Id::new(("sidebar-add-request", key)), Sense::click());
    painter.galley(link.min, galley, accent());
    if response.hovered() {
        painter.hline(link.x_range(), link.bottom(), Stroke::new(1_f32, accent()));
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let mut chosen = None;
    Popup::menu(&response).width(150.).show(|ui| {
        for (label, kind) in [
            ("HTTP", RequestKind::Http),
            ("GraphQL", RequestKind::Graphql),
            ("gRPC", RequestKind::Grpc),
            ("WebSocket", RequestKind::WebSocket),
        ] {
            if ui.button(label).clicked() {
                chosen = Some(kind);
            }
        }
    });
    chosen
}

/// Bruno's highlightSearchMatch: `title` with each case-insensitive match
/// of the trimmed search marked.
pub fn highlight_job(title: &str, filter: &str, font: FontId, color: Color32) -> text::LayoutJob {
    let mut job = text::LayoutJob::default();
    let plain = text::TextFormat::simple(font.clone(), color);
    let marked = text::TextFormat {
        background: tint(accent(), 0.35),
        ..text::TextFormat::simple(font, color)
    };
    let needle: Vec<char> = filter.trim().chars().collect();
    if needle.is_empty() {
        job.append(title, 0., plain);
        return job;
    }
    let same = |a: char, b: char| a == b || simple_fold(a) == simple_fold(b);
    let chars: Vec<(usize, char)> = title.char_indices().collect();
    let mut plain_from = 0;
    let mut i = 0;
    while i + needle.len() <= chars.len() {
        if chars[i..i + needle.len()]
            .iter()
            .zip(&needle)
            .all(|(&(_, a), &b)| same(a, b))
        {
            let start = chars[i].0;
            let end = chars
                .get(i + needle.len())
                .map_or(title.len(), |&(at, _)| at);
            if start > plain_from {
                job.append(&title[plain_from..start], 0., plain.clone());
            }
            job.append(&title[start..end], 0., marked.clone());
            plain_from = end;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    if plain_from < title.len() {
        job.append(&title[plain_from..], 0., plain);
    }
    job
}

/// Unicode simple case folding, as a JavaScript `/…/iu` RegExp compares
/// characters: the lowercase form when it is one character, plus the
/// lowercase letters that fold to another (final sigma, Greek symbol
/// forms, long s, …). A character whose lowercase is longer stays.
fn simple_fold(c: char) -> char {
    // Lowercase letters that CaseFolding.txt folds further.
    let further = |c: char| match c {
        'ς' => Some('σ'),
        'ϐ' => Some('β'),
        'ϑ' => Some('θ'),
        'ϕ' => Some('φ'),
        'ϖ' => Some('π'),
        'ϰ' => Some('κ'),
        'ϱ' => Some('ρ'),
        'ϵ' => Some('ε'),
        'ſ' => Some('s'),
        'µ' => Some('μ'),
        '\u{1E9B}' => Some('\u{1E61}'),
        '\u{1FBE}' | '\u{0345}' => Some('ι'),
        _ => None,
    };
    let mut lower = c.to_lowercase();
    let one = match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => c,
    };
    further(one).unwrap_or(one)
}

/// A row's name, left-centred at `pos`, with search matches marked.
/// Paint a row's title; returns where it ends.
fn paint_title(ui: &Ui, rect: Rect, pos: Pos2, title: &str, filter: &str, font: FontId) -> f32 {
    let job = highlight_job(title, filter, font, ink());
    let galley = ui.fonts(|f| f.layout_job(job));
    let end = pos.x + galley.size().x;
    ui.painter_at(rect)
        .galley(pos - vec2(0., galley.size().y / 2.), galley, ink());
    end
}

/// Bruno's InvalidFilesBadge (B23): a red count after the name of a
/// collection or folder with request files that failed to load. Its
/// tooltip reads "You have N invalid file(s). See here"; "See here" (and,
/// here, a click on the badge itself) asks for the Overview's list.
fn invalid_badge(ui: &mut Ui, row: Rect, x: f32, count: usize, id: Id) -> bool {
    if count == 0 {
        return false;
    }
    let color = red();
    let galley = ui
        .painter()
        .layout_no_wrap(count.to_string(), FontId::proportional(10.), color);
    let size = vec2((galley.size().x + 8.).max(16.), 16.);
    let left = (x + 6.).min(row.right() - size.x - 28.).max(row.left());
    let rect = Rect::from_center_size(pos2(left + size.x / 2., row.center().y), size);
    let painter = ui.painter_at(row);
    painter.rect_filled(rect, 8, crate::theme::palette().danger_bg);
    painter.galley(rect.center() - galley.size() / 2., galley, color);
    let badge = ui.interact(rect, id.with("invalid-files"), Sense::click());
    let mut see = badge.clicked();
    let noun = if count == 1 { "file" } else { "files" };
    badge.on_hover_ui(|ui| {
        ui.horizontal(|ui| {
            ui.label(format!("You have {count} invalid {noun}."));
            if ui.link("See here").clicked() {
                see = true;
            }
        });
    });
    see
}

/// Collections of the last session whose folder is gone, as Bruno's
/// "Failed to open" badge: a click tries again, the cross removes it.
/// Bruno's GitRemoteCollectionRow: (name, remote) of each collection the
/// workspace lists with a remote but that is not cloned here.
fn ghost_rows(ui: &mut Ui, ghosts: &[(String, String)], action: &mut Option<Action>) {
    for (index, (name, remote)) in ghosts.iter().enumerate() {
        let rect = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
        let id = Id::new(("collection-ghost", index, remote));
        let r = ui.interact(rect, id, Sense::click());
        if r.contains_pointer() {
            ui.painter().rect_filled(rect, 0, edge());
        }
        let p = rect.left_center();
        Icon::GitBranch.paint(ui, p + vec2(16., 0.), 13., muted());
        ui.painter_at(rect).text(
            p + vec2(28., 0.),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(13.),
            muted(),
        );
        let more = more_button(ui, rect, id, r.contains_pointer());
        let mut pick = |ui: &mut Ui| {
            for (label, command) in [
                ("Clone from Git", GhostCommand::Clone),
                ("Copy Git URL", GhostCommand::CopyUrl),
                ("Remove Git Remote", GhostCommand::RemoveRemote),
            ] {
                if ui.button(label).clicked() {
                    *action = Some(Action::Ghost(index, command));
                }
            }
        };
        Popup::menu(&more).show(&mut pick);
        Popup::context_menu(&r).show(&mut pick);
        if r.on_hover_text(format!("{name} — click to clone from {remote}"))
            .clicked()
            && action.is_none()
        {
            *action = Some(Action::Ghost(index, GhostCommand::Clone));
        }
    }
}

fn failed_rows(ui: &mut Ui, missing: &[PathBuf], action: &mut Option<Action>) {
    for path in missing {
        let rect = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
        let id = Id::new(("collection-failed", path));
        let r = ui.interact(rect, id, Sense::click());
        if r.contains_pointer() {
            ui.painter().rect_filled(rect, 0, edge());
        }
        let p = rect.left_center();
        let painter = ui.painter_at(rect);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let text = painter.text(
            p + vec2(28., 0.),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(13.),
            muted(),
        );
        painter.text(
            pos2(text.right() + 8., p.y),
            Align2::LEFT_CENTER,
            "Failed to open",
            FontId::proportional(11.),
            red(),
        );
        let close = Rect::from_center_size(pos2(rect.right() - 16., p.y), vec2(20., 20.));
        let x = ui.interact(close, id.with("remove"), Sense::click());
        Icon::X.paint(
            ui,
            close.center(),
            13.,
            if x.hovered() { ink() } else { muted() },
        );
        if x.on_hover_text("Remove").clicked() {
            *action = Some(Action::Forget(path.clone()));
        } else if r.on_hover_text(path.display().to_string()).clicked() {
            *action = Some(Action::Retry(path.clone()));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tree_row(
    ui: &mut Ui,
    rect: Rect,
    row: &Row,
    closed: bool,
    active: bool,
    filtered: bool,
    selected: bool,
    filter: &str,
) -> (Response, f32) {
    // Stable ids keep focus and open menus while rows scroll in and out.
    let r = ui.interact(
        rect,
        Id::new(("sidebar-row", &row.path)),
        Sense::click_and_drag(),
    );
    if r.has_focus() && r.clicked_elsewhere() {
        r.surrender_focus();
    }
    let painter = ui.painter_at(rect);
    if r.has_focus() && !active {
        painter.rect_stroke(
            rect.shrink(1.),
            2,
            Stroke::new(1_f32, edge()),
            StrokeKind::Inside,
        );
    }
    if selected {
        painter.rect_filled(rect, 0, tint(accent(), 0.16));
    } else if active || r.contains_pointer() {
        painter.rect_filled(
            rect,
            0,
            if active {
                crate::theme::palette().surface1
            } else {
                lift()
            },
        );
    }
    let depth = row.depth.min(8);
    for level in 0..=depth {
        painter.vline(
            rect.left() + 18. + level as f32 * 16.,
            rect.y_range(),
            Stroke::new(1_f32, edge()),
        );
    }
    let p = rect.left_center() + vec2(30. + depth as f32 * 16., 0.);
    let offset = if row.directory {
        let arrow = if closed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        arrow.paint(ui, p, 13., muted());
        Icon::Folder.paint(ui, p + vec2(17., 0.), 15., muted());
        30.
    } else {
        // Bruno's request chevron, when the request has examples.
        let chevron = !filtered && !row.examples.is_empty();
        let p = if chevron {
            let arrow = if closed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            arrow.paint(ui, p, 13., muted());
            p + vec2(14., 0.)
        } else {
            p
        };
        let method = match row.method.as_str() {
            "DELETE" => "DEL",
            "OPTIONS" => "OPT",
            "PATCH" => "PATCH",
            other => other,
        };
        painter.text(
            p,
            Align2::LEFT_CENTER,
            method,
            FontId::proportional(10.5),
            method_color(&row.method),
        );
        let shift = if chevron { 14. } else { 0. };
        if method.len() > 4 {
            43. + shift
        } else {
            35. + shift
        }
    };
    let end = paint_title(
        ui,
        rect,
        p + vec2(offset, 0.),
        &row.title,
        filter,
        FontId::proportional(13.),
    );
    (r.on_hover_text(row.path.to_string_lossy()), end)
}

/// Where a row draws its chevron: a folder's, or a request's examples.
fn chevron_rect(rect: Rect, row: &Row) -> Rect {
    let depth = row.depth.min(8);
    let center = rect.left_center() + vec2(30. + depth as f32 * 16., 0.);
    Rect::from_center_size(center, vec2(18., rect.height()))
}

/// Bruno's ExampleItem row: one level below its request, the example
/// icon and the example's name.
fn example_row(ui: &mut Ui, rect: Rect, row: &Row, n: usize, active: bool) -> Response {
    let r = ui.interact(
        rect,
        Id::new(("sidebar-example", &row.path, n)),
        Sense::click(),
    );
    let painter = ui.painter_at(rect);
    if active || r.contains_pointer() {
        painter.rect_filled(
            rect,
            0,
            if active {
                crate::theme::palette().surface1
            } else {
                lift()
            },
        );
    }
    let depth = row.depth.min(8) + 1;
    for level in 0..=depth {
        painter.vline(
            rect.left() + 18. + level as f32 * 16.,
            rect.y_range(),
            Stroke::new(1_f32, edge()),
        );
    }
    let p = rect.left_center() + vec2(30. + depth as f32 * 16., 0.);
    crate::theme::paint_example_icon(ui, p + vec2(4., 0.), 15., muted());
    let name = row.examples.get(n).map_or("", String::as_str);
    painter.text(
        p + vec2(16., 0.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.),
        ink(),
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(names: &[&str]) -> (tempfile::TempDir, Sidebar) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("bruno.json"), r#"{"name":"c"}"#).unwrap();
        for (i, name) in names.iter().enumerate() {
            std::fs::write(
                dir.path().join(format!("{name}.bru")),
                format!(
                    "meta {{\n  name: {name}\n  seq: {}\n}}\n\nget {{\n  url: x\n}}\n",
                    i + 1
                ),
            )
            .unwrap();
        }
        let mut view = Sidebar::default();
        view.replace(Tree::scan(dir.path()).unwrap());
        (dir, view)
    }

    #[test]
    fn the_collection_menu_offers_openapi_between_run_and_git() {
        let ctx = Context::default();
        let mut labels = Vec::new();
        let output = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| root_menu(ui, false, false));
        });
        for shape in &output.shapes {
            if let epaint::Shape::Text(t) = &shape.shape {
                labels.push(t.galley.job.text.clone());
            }
        }
        let at = |l: &str| labels.iter().position(|x| x == l).unwrap();
        assert!(
            at("Run") < at("OpenAPI") && at("OpenAPI") < at("Git"),
            "{labels:?}"
        );
    }

    #[test]
    fn a_search_hides_collections_without_matches_and_resets_search_collapse() {
        let (_a, mut a) = view(&["users", "orders"]);
        let (_b, mut b) = view(&["health"]);
        a.collapse_all();
        assert!(a.shown_rows().is_empty());
        for view in [&mut a, &mut b] {
            view.follow("user");
        }
        // A search shows matches even in a collapsed collection.
        assert_eq!(a.shown_rows().len(), 1);
        assert!(!a.hidden_by_search(""));
        assert!(b.hidden_by_search(""));
        a.search_collapsed = true;
        assert!(a.shown_rows().is_empty());
        a.follow("users");
        assert!(!a.search_collapsed);
        assert_eq!(a.shown_rows().len(), 1);
        // Clearing the search brings back the collapsed state.
        a.follow("");
        assert!(a.shown_rows().is_empty());
        // The collection's own name matches too (its title is "c").
        b.follow("C");
        assert!(!b.hidden_by_search(""));
        assert!(b.shown_rows().is_empty());
        b.follow("");
        assert!(!b.hidden_by_search(""));
        assert_eq!(b.shown_rows().len(), 1);
    }
}
