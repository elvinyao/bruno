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
    /// The rows a draw lays out: a tree row, or example `n` of one.
    shown: Vec<(usize, Option<usize>)>,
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
    filter: String,
    searching: bool,
    focus: bool,
    /// The row that last took keyboard focus, for the row shortcuts.
    focused: Option<(Id, PathBuf, bool)>,
    /// Bruno's InlineCollectionCreator while shown (B15c).
    pub creating: Option<InlineCreate>,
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
    Choose,
    /// Bruno's Import collection page (B12).
    Import,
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
    Move(PathBuf, usize),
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
}

/// The payload of a dragged collection row: its root.
struct DraggedCollection(PathBuf);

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
    if generates_code(row) {
        add(ui, "Generate Code", None, Command::GenerateCode);
    }
    if takes_examples(row) {
        add(ui, "Create Example", None, Command::CreateExample);
    }
    add(ui, crate::fsops::reveal_label(), None, Command::Reveal);
    let terminal = directory && terminal_entry(ui);
    ui.separator();
    if directory {
        add(ui, "Settings", None, Command::Settings);
    }
    add(ui, "Info", None, Command::Info);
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
        self.refilter()
    }
    fn refilter(&mut self) {
        self.indices = self.tree.visible(&self.filter, &self.closed);
        // Example rows follow their request: always while searching, else
        // once its chevron opened them.
        let searching = !self.filter.is_empty();
        self.shown = Vec::with_capacity(self.indices.len());
        for &i in &self.indices {
            self.shown.push((i, None));
            let row = &self.tree.rows[i];
            if searching || self.examples_open.contains(&row.path) {
                self.shown
                    .extend((0..row.examples.len()).map(|n| (i, Some(n))));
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
    /// The rows a draw lays out, example rows included.
    pub fn shown_entries(&self) -> &[(usize, Option<usize>)] {
        if self.hides_rows() {
            &[]
        } else {
            &self.shown
        }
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
        let bar = ui.horizontal(|ui| {
            ui.set_height(29.);
            ui.add_space(11.);
            let pos = ui.allocate_space(vec2(15., 15.)).1.center();
            Icon::Box.paint(ui, pos, 15., muted());
            ui.add_space(5.);
            ui.label(RichText::new("Collections").font(bold(12.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(5.);
                let more = Icon::Dots.button(ui, "More actions");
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
                    ui.separator();
                    if ui.button("Open collection…").clicked() {
                        action = Some(Action::Choose);
                    }
                    if ui.button("Import collection…").clicked() {
                        action = Some(Action::Import);
                    }
                    if refresh && ui.button("Refresh").clicked() {
                        action = Some(Action::Refresh);
                    }
                });
                if Icon::FolderPlus
                    .button(ui, "Open or Import collection")
                    .clicked()
                {
                    action = Some(Action::OpenModal);
                }
                if Icon::Plus.button(ui, "New collection").clicked() {
                    action = Some(Action::NewCollection);
                }
                if Icon::Search.button(ui, "Search requests").clicked() {
                    if self.searching {
                        self.clear_search()
                    } else {
                        self.search()
                    }
                }
            });
        });
        rule(ui, bar.response.rect);
        ui.add_space(8.);
        if entries.is_empty() {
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
        if self.searching {
            ui.horizontal(|ui| {
                ui.add_space(8.);
                let input = ui.add(
                    TextEdit::singleline(&mut self.filter)
                        .desired_width(ui.available_width() - 40.)
                        .hint_text("Search requests"),
                );
                if std::mem::take(&mut self.focus) {
                    input.request_focus();
                }
                if Icon::X.button(ui, "Close search").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.clear_search();
                }
            });
            ui.add_space(6.);
        }
        if self.creating.is_some() {
            if let Some(chosen) = self.inline_creator(ui) {
                action = Some(chosen);
            }
        }
        for entry in entries.iter_mut() {
            entry.view.follow(&self.filter);
        }
        let mut focus = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in entries.iter_mut() {
                    if entry.view.hidden_by_search(entry.fallback) {
                        continue;
                    }
                    if let Some(chosen) = self.collection(ui, entry, &mut focus) {
                        action = Some(chosen);
                    }
                }
                if self.filter.is_empty() {
                    failed_rows(ui, missing, &mut action);
                    ghost_rows(ui, ghosts, &mut action);
                }
            });
        if focus.is_some() {
            self.focused = focus;
        }
        action
    }

    /// One collection: its header row and, unless collapsed, its tree.
    fn collection(
        &mut self,
        ui: &mut Ui,
        entry: &mut Entry,
        focus: &mut Option<(Id, PathBuf, bool)>,
    ) -> Option<Action> {
        let mut action = None;
        let index = entry.index;
        let view = &mut *entry.view;
        let rect = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
        let root_id = Id::new(("collection-root", entry.root));
        let searching = !self.filter.is_empty();
        let r = ui.interact(rect, root_id, Sense::click_and_drag());
        let chevron = Rect::from_min_size(rect.min, vec2(28., rect.height()));
        let on_chevron = r
            .interact_pointer_pos()
            .is_some_and(|pos| chevron.contains(pos));
        if r.clicked() {
            if on_chevron {
                if searching {
                    view.search_collapsed = !view.search_collapsed;
                } else {
                    view.collapsed = !view.collapsed;
                }
            } else {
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
            r.dnd_set_drag_payload(DraggedCollection(entry.root.to_owned()));
            if let Some(dragged) = r.dnd_hover_payload::<DraggedCollection>() {
                if dragged.0 != entry.root {
                    ui.painter()
                        .hline(rect.x_range(), rect.top(), Stroke::new(2_f32, accent()));
                }
            }
            if let Some(dragged) = r.dnd_release_payload::<DraggedCollection>() {
                if dragged.0 != entry.root {
                    action = Some(Action::Move(dragged.0.clone(), index));
                }
            }
        }
        let focused = r.has_focus();
        if r.contains_pointer() || focused {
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
        ui.painter_at(rect).text(
            p + vec2(28., 0.),
            Align2::LEFT_CENTER,
            title,
            if entry.active {
                bold(13.)
            } else {
                FontId::proportional(13.)
            },
            ink(),
        );
        let more = more_button(ui, rect, root_id, r.contains_pointer());
        let mut command = None;
        let external = entry.external;
        Popup::menu(&more).show(|ui| command = root_menu(ui, self.can_paste, external));
        r.context_menu(|ui| command = command.or(root_menu(ui, self.can_paste, external)));
        r.on_hover_text(entry.root.display().to_string());
        match command {
            Some(Command::Collapse) => view.collapse_all(),
            Some(command) => action = Some(Action::Root(index, command)),
            None => {}
        }
        if let Some(command) = self.shortcut(ui, root_id) {
            if command != Command::Clone && command != Command::Copy {
                action = Some(Action::Root(index, command));
            }
        }
        let mut toggle = None;
        let can_paste = self.can_paste;
        let filtered = searching;
        // Only the rows in view are laid out (like ScrollArea::show_rows);
        // the others take their height in one space above and below.
        let rows = view.shown_entries();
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
        skip(ui, first);
        let mut toggle_examples = None;
        for &(row_index, example) in &rows[first..last] {
            let row = &view.tree.rows[row_index];
            let rect = ui.allocate_space(vec2(ui.available_width(), 25.)).1;
            if let Some(n) = example {
                let current = entry.active
                    && entry.current == Some(&row.path)
                    && entry.current_example == Some(n);
                let r = example_row(ui, rect, row, n, current, filtered);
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
            let r = tree_row(
                ui,
                rect,
                row,
                if chevron {
                    !view.examples_open.contains(&row.path)
                } else {
                    view.closed.contains(&row.path)
                },
                entry.active && entry.current == Some(&row.path) && entry.current_example.is_none(),
                filtered,
            );
            let more = more_button(ui, r.rect, r.id, r.contains_pointer());
            let mut command = None;
            Popup::menu(&more).show(|ui| command = item_menu(ui, row, can_paste));
            r.context_menu(|ui| command = command.or(item_menu(ui, row, can_paste)));
            if let Some(command) = command {
                action = Some(Action::Item(
                    index,
                    command,
                    row.path.clone(),
                    row.directory,
                ));
            }
            if r.clicked() || r.secondary_clicked() || more.clicked() {
                r.request_focus();
                *focus = Some((r.id, row.path.clone(), row.directory));
            }
            if r.clicked() {
                let on_chevron = chevron
                    && r.interact_pointer_pos()
                        .is_some_and(|pos| chevron_rect(r.rect, row, filtered).contains(pos));
                if row.directory {
                    toggle = Some(row.path.clone())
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
        action
    }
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

fn tree_row(
    ui: &mut Ui,
    rect: Rect,
    row: &Row,
    closed: bool,
    active: bool,
    filtered: bool,
) -> Response {
    // Stable ids keep focus and open menus while rows scroll in and out.
    let r = ui.interact(rect, Id::new(("sidebar-row", &row.path)), Sense::click());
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
    let depth = if filtered { 0 } else { row.depth.min(8) };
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
    painter.text(
        p + vec2(offset, 0.),
        Align2::LEFT_CENTER,
        &row.title,
        FontId::proportional(13.),
        ink(),
    );
    r.on_hover_text(row.path.to_string_lossy())
}

/// Where a request row draws its examples chevron.
fn chevron_rect(rect: Rect, row: &Row, filtered: bool) -> Rect {
    let depth = if filtered { 0 } else { row.depth.min(8) };
    let center = rect.left_center() + vec2(30. + depth as f32 * 16., 0.);
    Rect::from_center_size(center, vec2(18., rect.height()))
}

/// Bruno's ExampleItem row: one level below its request, the example
/// icon and the example's name.
fn example_row(
    ui: &mut Ui,
    rect: Rect,
    row: &Row,
    n: usize,
    active: bool,
    filtered: bool,
) -> Response {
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
    let depth = if filtered { 1 } else { row.depth.min(8) + 1 };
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
