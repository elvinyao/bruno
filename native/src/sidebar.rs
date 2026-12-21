use crate::{
    theme::*,
    workspace::{Row, Tree},
};
use eframe::egui::*;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Sidebar {
    pub tree: Tree,
    /// Whether the internal item clipboard holds something to paste.
    pub can_paste: bool,
    closed: HashSet<PathBuf>,
    collapsed: bool,
    filter: String,
    searching: bool,
    focus: bool,
    indices: Vec<usize>,
    /// The row that last took keyboard focus, for the row shortcuts.
    focused: Option<(Id, PathBuf, bool)>,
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
}

pub enum Action {
    Open(PathBuf),
    Refresh,
    New,
    Choose,
    /// Bruno's Import collection page (B12).
    Import,
    /// A menu command or row shortcut on the collection root.
    Root(Command),
    /// A menu command or row shortcut on a request (`false`) or folder.
    Item(Command, PathBuf, bool),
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

fn root_menu(ui: &mut Ui, can_paste: bool) -> Option<Command> {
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
    add(ui, "Git", None, Command::Git);
    if can_paste {
        add(ui, "Paste", Some(Key::V), Command::Paste);
    }
    add(ui, "Rename", Some(Key::R), Command::Rename);
    add(ui, "Share", None, Command::Share);
    add(ui, "Generate Docs", None, Command::GenerateDocs);
    add(ui, "Collapse", None, Command::Collapse);
    add(ui, crate::fsops::reveal_label(), None, Command::Reveal);
    ui.separator();
    add(ui, "Settings", None, Command::Settings);
    chosen
}

/// Whether a row is an HTTP or GraphQL request, which Generate Code takes.
pub fn generates_code(row: &Row) -> bool {
    !row.directory && !matches!(row.method.as_str(), "WS" | "GRPC")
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
    add(ui, crate::fsops::reveal_label(), None, Command::Reveal);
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
    fn clear_search(&mut self) {
        self.searching = false;
        self.filter.clear();
        self.refilter();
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
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        root: Option<&Path>,
        active: Option<&Path>,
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
                let more = Icon::Dots.button(ui, "Collection actions");
                Popup::menu(&more).show(|ui| {
                    if ui.button("Open collection…").clicked() {
                        action = Some(Action::Choose);
                    }
                    if ui.button("Import collection…").clicked() {
                        action = Some(Action::Import);
                    }
                    if root.is_some() && ui.button("Refresh").clicked() {
                        action = Some(Action::Refresh);
                    }
                });
                if Icon::FolderPlus.button(ui, "Open collection").clicked() {
                    action = Some(Action::Choose);
                }
                if Icon::Plus.button(ui, "New request").clicked() {
                    action = Some(Action::New);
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
        let Some(root) = root else {
            ui.vertical_centered(|ui| {
                if ui.button("Open collection").clicked() {
                    action = Some(Action::Choose);
                }
                if ui.button("Import collection").clicked() {
                    action = Some(Action::Import);
                }
            });
            return action;
        };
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
                if input.changed() {
                    self.refilter();
                }
                if Icon::X.button(ui, "Close search").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.clear_search();
                }
            });
            ui.add_space(6.);
        }
        let rect = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
        let root_id = Id::new("collection-root");
        let r = ui.interact(rect, root_id, Sense::click());
        if r.clicked() {
            self.collapsed = !self.collapsed;
        }
        if r.clicked() || r.secondary_clicked() {
            r.request_focus();
            self.focused = Some((root_id, root.to_owned(), true));
        }
        if r.has_focus() && r.clicked_elsewhere() {
            r.surrender_focus();
        }
        let focused = r.has_focus();
        if r.contains_pointer() || focused {
            ui.painter().rect_filled(rect, 0, edge());
        }
        let p = rect.left_center();
        let arrow = if self.collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        arrow.paint(ui, p + vec2(16., 0.), 14., muted());
        ui.painter_at(rect).text(
            p + vec2(28., 0.),
            Align2::LEFT_CENTER,
            &self.tree.title,
            FontId::proportional(13.),
            ink(),
        );
        let more = more_button(ui, rect, root_id, r.contains_pointer());
        let mut command = None;
        Popup::menu(&more).show(|ui| command = root_menu(ui, self.can_paste));
        r.context_menu(|ui| command = command.or(root_menu(ui, self.can_paste)));
        r.on_hover_text(root.display().to_string());
        match command {
            Some(Command::Collapse) => self.collapse_all(),
            Some(command) => action = Some(Action::Root(command)),
            None => {}
        }
        if let Some(command) = self.shortcut(ui, root_id) {
            if command != Command::Clone && command != Command::Copy {
                action = Some(Action::Root(command));
            }
        }
        if self.collapsed && self.filter.is_empty() {
            return action;
        }
        let mut toggle = None;
        let mut focus = None;
        let can_paste = self.can_paste;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, 25., self.indices.len(), |ui, range| {
                for idx in range {
                    let row = &self.tree.rows[self.indices[idx]];
                    let r = tree_row(
                        ui,
                        row,
                        self.closed.contains(&row.path),
                        active == Some(&row.path),
                        !self.filter.is_empty(),
                    );
                    let more = more_button(ui, r.rect, r.id, r.contains_pointer());
                    let mut command = None;
                    Popup::menu(&more).show(|ui| command = item_menu(ui, row, can_paste));
                    r.context_menu(|ui| command = command.or(item_menu(ui, row, can_paste)));
                    if let Some(command) = command {
                        action = Some(Action::Item(command, row.path.clone(), row.directory));
                    }
                    if r.clicked() || r.secondary_clicked() || more.clicked() {
                        r.request_focus();
                        focus = Some((r.id, row.path.clone(), row.directory));
                    }
                    if r.clicked() {
                        if row.directory {
                            toggle = Some(row.path.clone())
                        } else {
                            action = Some(Action::Open(row.path.clone()))
                        }
                    }
                }
            });
        if focus.is_some() {
            self.focused = focus;
        }
        if let Some((id, path, directory)) = self.focused.clone() {
            if id != root_id {
                if let Some(command) = self.shortcut(ui, id) {
                    action = Some(Action::Item(command, path, directory));
                }
            }
        }
        if let Some(path) = toggle {
            if !self.closed.remove(&path) {
                self.closed.insert(path);
            }
            self.refilter();
        }
        action
    }
}

fn tree_row(ui: &mut Ui, row: &Row, closed: bool, active: bool, filtered: bool) -> Response {
    let rect = ui.allocate_space(vec2(ui.available_width(), 25.)).1;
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
        if method.len() > 4 {
            43.
        } else {
            35.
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
