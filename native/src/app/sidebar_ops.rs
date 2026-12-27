//! B19: the sidebar's newer actions — "+ Add request", preview tabs kept
//! by a double click, drag and drop of requests and folders, the bulk
//! menu's Remove and Delete, folder Ignore, Clone Collection and Run on a
//! WebSocket or gRPC request. File work for moves and clones runs off the
//! UI thread; open tabs follow moved files.
use super::*;
use crate::fsops::{self, Drop, RequestKind};

/// The sidebar's state kept by the app between frames (B19).
#[derive(Default)]
pub(super) struct SidebarState {
    /// A drag of the sidebar's handle in progress.
    pub(super) drag: Option<super::side_layout::SidebarDrag>,
    /// A request [`App::open_preview`] is opening: its tab opens as a
    /// preview. Every other open gives a kept tab.
    pub(super) preview_pending: Option<PathBuf>,
    /// Sidebar drops and collection clones on their way: quitting waits
    /// for them.
    pub(super) jobs: usize,
    /// Sidebar drops on their way: another drop, a collection or
    /// workspace switch waits for them.
    pub(super) move_jobs: usize,
    /// A WebSocket or gRPC request the sidebar's Run is opening.
    pub(super) run_pending: Option<PathBuf>,
    /// Ignore Folder, the bulk Delete and Clone Collection.
    pub(super) dialog: Option<SidebarDialog>,
}

/// A sidebar drop, done off the UI thread.
pub(super) struct ItemsMoved {
    pub(super) root: PathBuf,
    /// Each move made: (old path, new path).
    moves: Vec<(PathBuf, PathBuf)>,
    result: std::result::Result<(), String>,
}

/// "+ Add request"'s new file, made off the UI thread.
pub(super) struct RequestAdded {
    pub(super) root: PathBuf,
    dir: PathBuf,
    result: std::result::Result<PathBuf, String>,
}

/// The Clone Collection form (Bruno's CloneCollection).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CloneForm {
    pub(super) name: String,
    pub(super) folder: String,
    pub(super) location: String,
    pub(super) editing: bool,
    pub(super) touched: bool,
    focus: bool,
}

impl CloneForm {
    fn error(&self, field: &str) -> Option<String> {
        if !self.touched {
            return None;
        }
        crate::collnew::clone_errors(&self.name, &self.folder, &self.location)
            .into_iter()
            .find(|(f, _)| *f == field)
            .map(|(_, e)| e)
    }
}

/// The dialogs the sidebar's B19 actions open.
pub(super) enum SidebarDialog {
    /// Bruno's "Ignore Folder" confirmation.
    Ignore {
        root: PathBuf,
        path: PathBuf,
        name: String,
        yaml: bool,
    },
    /// Bruno's DeleteCollectionItems for several items: (collection root,
    /// path, is a folder, name).
    DeleteMany {
        entries: Vec<(PathBuf, PathBuf, bool, String)>,
    },
    /// Bruno's "Clone Collection" of the collection at `source`; `busy`
    /// while the copy runs.
    CloneCollection {
        source: PathBuf,
        form: CloneForm,
        busy: bool,
    },
}

/// Bruno's pluralizeWord.
fn plural(word: &str, count: usize) -> String {
    if count == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

/// DeleteCollectionItems' title and description for `entries`.
pub(super) fn delete_wording(entries: &[(PathBuf, PathBuf, bool, String)]) -> (String, String) {
    let folders = entries.iter().filter(|e| e.2).count();
    let requests = entries.len() - folders;
    let mut types = Vec::new();
    if folders > 0 {
        types.push(format!("{folders} {}", plural("folder", folders)));
    }
    if requests > 0 {
        types.push(format!("{requests} {}", plural("request", requests)));
    }
    let title = if types.len() > 1 {
        "Delete Items".to_owned()
    } else if folders > 0 {
        format!("Delete {}", plural("Folder", folders))
    } else {
        format!("Delete {}", plural("Request", requests))
    };
    let description = match entries {
        [(_, _, _, name)] => name.clone(),
        _ => types.join(" and "),
    };
    (title, description)
}

impl App {
    /// "+ Add request" › a type: Bruno's createRequest, an "Untitled"
    /// request (numbered when taken) in `dir`, made off the UI thread and
    /// then opened. The URL comes from the collection's presets, unsaved
    /// ones included.
    pub(super) fn add_request(&mut self, ctx: &egui::Context, dir: PathBuf, kind: RequestKind) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        let draft_url = self.c.config_page.draft_request_url();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.runtime.spawn_blocking(move || {
            let name = fsops::unique_request_name(&dir, "Untitled");
            let url = draft_url.unwrap_or_else(|| crate::collconfig::new_request_preset(&root).1);
            let method = match kind {
                RequestKind::Graphql => "POST",
                _ => "GET",
            };
            let filename = fsops::sanitize_name(&name);
            let result = fsops::create_request(&root, &dir, &name, &filename, kind, method, &url)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::RequestAdded(Box::new(RequestAdded {
                root,
                dir,
                result,
            })));
            ctx.request_repaint();
        });
    }

    /// "+ Add request" finished: the new request shows and opens.
    pub(super) fn request_added(&mut self, ctx: &egui::Context, added: RequestAdded) {
        match added.result {
            Ok(path) => {
                if added.dir != added.root {
                    self.c.sidebar.expand(&added.dir);
                }
                self.c.sidebar.reveal(&path);
                self.rescan(ctx);
                // Bruno's OPEN_REQUEST task: a preview tab (preview ?? true).
                if !self.background && !self.workspace_background {
                    self.open_preview(ctx, &path);
                }
            }
            // Bruno's formatIpcError(err) || 'An error occurred …'.
            Err(error) if error.trim().is_empty() => self
                .toasts
                .error("An error occurred while adding the request"),
            Err(error) => self.toasts.error(error),
        }
    }

    /// Open a request as Bruno's addTab default does, in a preview tab
    /// that the next one opened replaces: the sidebar's single click and
    /// the OPEN_REQUEST task of a new or cloned request.
    pub(super) fn open_preview(&mut self, ctx: &egui::Context, path: &Path) {
        let path = crate::workspaces::canonical(path);
        self.open(ctx, &path);
        // `open` reads the file only when nothing shows it yet.
        let shown = self.c.tabs.iter().any(|t| t.path() == Some(&path))
            || self.c.ws.doc.path.as_ref() == Some(&path)
            || self.c.grpc.doc.path.as_ref() == Some(&path);
        if !shown {
            self.side_state.preview_pending = Some(path);
        }
    }

    /// A double click on a request row: its tab stays (Bruno's
    /// makeTabPermanent); a tab still opening opens kept.
    pub(super) fn pin_tab(&mut self, ctx: &egui::Context, path: &Path) {
        let path = crate::workspaces::canonical(path);
        match self.c.tabs.iter_mut().find(|t| t.path() == Some(&path)) {
            Some(tab) => tab.preview = false,
            None if self.side_state.preview_pending.as_ref() == Some(&path) => {
                self.side_state.preview_pending = None
            }
            None => self.open(ctx, &path),
        }
    }

    /// Requests and folders dropped on a row: moved and renumbered off the
    /// UI thread; [`App::items_moved`] takes the outcome.
    pub(super) fn drop_items(
        &mut self,
        ctx: &egui::Context,
        items: Vec<PathBuf>,
        target: PathBuf,
        target_is_dir: bool,
        drop: Drop,
    ) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        if self.items_moving() {
            return;
        }
        // Unsaved folder settings of a moving folder would lose their file.
        if let Some(folder) = self.c.folder.as_ref().filter(|f| f.dirty()) {
            if items.iter().any(|item| folder.dir.starts_with(item)) {
                self.toasts
                    .error("Save or discard the folder's settings before moving it");
                return;
            }
        }
        self.side_state.jobs += 1;
        self.side_state.move_jobs += 1;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.runtime.spawn_blocking(move || {
            let (moves, result) = fsops::drop_items(&root, &items, &target, target_is_dir, drop);
            let _ = tx.send(Event::ItemsMoved(Box::new(ItemsMoved {
                root,
                moves,
                result: result.map_err(|e| format!("{e:#}")),
            })));
            ctx.request_repaint();
        });
    }

    /// Whether a drop's files are still moving; says so when they are.
    pub(super) fn items_moving(&mut self) -> bool {
        if self.side_state.move_jobs > 0 {
            self.toasts.info("Wait for the items to finish moving");
        }
        self.side_state.move_jobs > 0
    }

    /// A drop finished: open tabs and pages follow the moved files in
    /// every open copy of the collection (the active workspace's and the
    /// ones switched away from), then the tree is read again (which
    /// rebases the tabs on the new bytes).
    pub(super) fn items_moved(&mut self, ctx: &egui::Context, moved: ItemsMoved) {
        self.side_state.jobs = self.side_state.jobs.saturating_sub(1);
        self.side_state.move_jobs = self.side_state.move_jobs.saturating_sub(1);
        let follow = |app: &mut App| {
            if app.c.root.as_deref() == Some(moved.root.as_path()) {
                for (old, new) in &moved.moves {
                    app.relocate(old, new);
                    app.c.sidebar.reveal(new);
                }
                app.rescan(ctx);
            }
        };
        self.each_collection(follow);
        for i in 0..self.parked_workspaces.len() {
            self.with_workspace(i, |app| app.each_collection(follow));
        }
        if let Err(error) = moved.result {
            self.toasts.error(error);
        }
    }

    /// Point everything open under `old` at `new` after a move, without
    /// reading the files: tabs keep their edits and their file's text.
    pub(super) fn relocate(&mut self, old: &Path, new: &Path) {
        let moved = |path: &Path| -> Option<PathBuf> {
            let rest = path.strip_prefix(old).ok()?;
            Some(if rest.as_os_str().is_empty() {
                new.to_owned()
            } else {
                new.join(rest)
            })
        };
        self.retarget_examples(old, new);
        for tab in &mut self.c.tabs {
            let Some((path, doc)) = &mut tab.file else {
                continue;
            };
            if let Some(target) = moved(path) {
                doc.relocate(&target);
                *path = target;
            }
        }
        if let Some(path) = self.c.ws.doc.path.as_deref().and_then(moved) {
            self.c.ws.doc.path = Some(path);
        }
        if let Some(path) = self.c.grpc.doc.path.as_deref().and_then(moved) {
            self.c.grpc.doc.path = Some(path);
        }
        if let Some(path) = self.clipboard.as_deref().and_then(moved) {
            self.clipboard = Some(path);
        }
        for path in &mut self.closed_tabs {
            if let Some(target) = moved(path) {
                *path = target;
            }
        }
        if let Some(folder) = &self.c.folder {
            if let Some(dir) = moved(&folder.dir) {
                let tab = folder.tab;
                self.c.folder = Some(folder::FolderPage::new(dir, tab));
            }
        }
    }

    /// Whether anything open under `path` has unsaved edits: request
    /// tabs, the WebSocket and gRPC pages, example tabs and the folder
    /// settings page.
    pub(super) fn unsaved_under(&self, path: &Path) -> bool {
        let under = |p: Option<&Path>| p.is_some_and(|p| p.starts_with(path));
        self.c.tabs.iter().any(|tab| tab.dirty && under(tab.path()))
            || (self.c.ws.is_dirty() && under(self.c.ws.doc.path.as_deref()))
            || (self.c.grpc.dirty() && under(self.c.grpc.doc.path.as_deref()))
            || self
                .c
                .examples
                .iter()
                .any(|page| page.dirty() && under(Some(&page.path)))
            || self
                .c
                .folder
                .as_ref()
                .is_some_and(|f| f.dirty() && f.dir.starts_with(path))
    }

    /// The folder menu's "Ignore": Bruno's Ignore Folder confirmation.
    pub(super) fn ignore_dialog(&mut self, path: PathBuf) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        let yaml = matches!(fsops::Format::of(&root), fsops::Format::Yml);
        self.side_state.dialog = Some(SidebarDialog::Ignore {
            name: self.title_of(&path),
            root,
            path,
            yaml,
        });
    }

    /// Bruno's ignoreFolder: the folder joins the collection's ignore list,
    /// its tabs close and it leaves the sidebar.
    fn ignore_folder(&mut self, ctx: &egui::Context, root: &Path, path: &Path) {
        if self.unsaved_under(path) {
            self.toasts
                .error("Save or discard the folder's unsaved changes first");
            return;
        }
        match crate::collconfig::ignore_folder(root, path) {
            Ok(_) => {
                self.forget(path);
                if self
                    .c
                    .folder
                    .as_ref()
                    .is_some_and(|f| f.dir.starts_with(path))
                {
                    self.c.folder = None;
                    if self.c.page == Page::Folder {
                        self.c.page = Page::Overview;
                    }
                }
                self.toasts.success("Folder ignored");
                self.rescan(ctx);
            }
            Err(error) => self.toasts.error(format!("{error:#}")),
        }
    }

    /// The collection menu's "Clone" (Cmd/Ctrl+D on its row): Bruno's
    /// Clone Collection with the next free copy name.
    pub(super) fn clone_collection_dialog(&mut self) {
        let Some(source) = self.c.root.clone() else {
            return;
        };
        let names: Vec<String> = (0..self.collections.len())
            .map(|i| self.collection_title(i))
            .collect();
        let title = self.c.sidebar.tree.title.clone();
        let name = fsops::next_copy_name(&title, &names);
        self.side_state.dialog = Some(SidebarDialog::CloneCollection {
            source,
            form: CloneForm {
                folder: fsops::sanitize_name(&name),
                name,
                location: self.new_collection_location(),
                focus: true,
                ..Default::default()
            },
            busy: false,
        });
    }

    /// The clone finished: open it as Bruno's main:collection-opened does.
    pub(super) fn collection_cloned(
        &mut self,
        ctx: &egui::Context,
        result: std::result::Result<PathBuf, String>,
    ) {
        self.side_state.jobs = self.side_state.jobs.saturating_sub(1);
        match result {
            Ok(dir) => {
                if matches!(
                    self.side_state.dialog,
                    Some(SidebarDialog::CloneCollection { .. })
                ) {
                    self.side_state.dialog = None;
                }
                self.toasts.success("Collection created!");
                self.request_open(ctx, crate::workspaces::canonical(&dir));
            }
            Err(error) => {
                if let Some(SidebarDialog::CloneCollection { busy, .. }) =
                    &mut self.side_state.dialog
                {
                    *busy = false;
                }
                self.toasts.error(format!(
                    "An error occurred while creating the collection - {error}"
                ));
            }
        }
    }

    /// "Run" on a WebSocket or gRPC request: its page opens and connects
    /// (or starts the call once a method is known).
    pub(super) fn run_item(&mut self, ctx: &egui::Context, path: PathBuf) {
        let path = crate::workspaces::canonical(&path);
        if self.c.ws.doc.path.as_ref() == Some(&path) {
            self.c.ws.run = true;
            self.c.page = Page::WebSocket;
        } else if self.c.grpc.doc.path.as_ref() == Some(&path) {
            self.c.grpc.run = true;
            self.c.page = Page::Grpc;
        } else {
            self.side_state.run_pending = Some(path.clone());
            self.open(ctx, &path);
        }
    }

    /// The sidebar's Run waits for its page: it connects once the page
    /// shows that request (after a Discard prompt too), and is dropped
    /// when the open failed, was cancelled or opened something else.
    pub(super) fn follow_run(&mut self) {
        let Some(path) = self.side_state.run_pending.clone() else {
            return;
        };
        let held = self.c.ws.discard_open() || self.c.grpc.discard_open();
        if held {
            return;
        }
        if self.c.ws.doc.path.as_ref() == Some(&path) {
            self.c.ws.run = true;
        } else if self.c.grpc.doc.path.as_ref() == Some(&path) {
            self.c.grpc.run = true;
        } else if self.file_pending {
            return;
        }
        self.side_state.run_pending = None;
    }

    pub(super) fn sidebar_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.side_state.dialog.take() else {
            return;
        };
        let mut keep = true;
        let mut ignore = None;
        let mut delete = None;
        let mut clone = None;
        let mut browse = false;
        let modal = Modal::new(Id::new("sidebar-dialog")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.spacing_mut().item_spacing.y = 6.;
            match &mut dialog {
                SidebarDialog::Ignore {
                    root,
                    path,
                    name,
                    yaml,
                } => {
                    ui.label(RichText::new("Ignore Folder").size(16.).strong());
                    ui.add_space(4.);
                    let (kind, file) = if *yaml {
                        ("opencollection (YAML)", "opencollection.yml")
                    } else {
                        ("Bruno (JSON)", "bruno.json")
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label("Ignoring ");
                        ui.label(RichText::new(name.as_str()).strong());
                        ui.label(format!(
                            " will hide it from this {kind} collection by adding it to the "
                        ));
                        ui.label(RichText::new("ignore").strong());
                        ui.label(" list in ");
                        ui.label(RichText::new(file).strong());
                        ui.label(". The folder and its files are not deleted. To restore it later, remove the entry from the ");
                        ui.label(RichText::new("ignore").strong());
                        ui.label(" list in ");
                        ui.label(RichText::new(file).strong());
                        ui.label(".");
                    });
                    ui.add_space(14.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if workspace_ui::primary(ui, "Ignore").clicked() {
                                ignore = Some((root.clone(), path.clone()));
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                }
                SidebarDialog::DeleteMany { entries } => {
                    let (title, description) = delete_wording(entries);
                    ui.label(RichText::new(title).size(16.).strong());
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label("Are you sure you want to delete ");
                        if entries.len() == 1 {
                            ui.label(RichText::new(description).strong());
                        } else {
                            ui.label(description);
                        }
                        ui.label("?");
                    });
                    ui.add_space(14.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let delete_button = Button::new(RichText::new("Delete").color(bg()).strong())
                                .fill(red())
                                .stroke(Stroke::NONE)
                                .corner_radius(4);
                            if ui.add(delete_button).clicked() {
                                delete = Some(std::mem::take(entries));
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                }
                SidebarDialog::CloneCollection { source, form, busy } => {
                    ui.label(RichText::new("Clone Collection").size(16.).strong());
                    ui.add_space(6.);
                    ui.label(RichText::new("Name").strong());
                    let mut name = form.name.clone();
                    let input = ui.add(
                        TextEdit::singleline(&mut name)
                            .id(Id::new("clone-collection-name"))
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(&mut form.focus) {
                        input.request_focus();
                    }
                    if name != form.name {
                        form.name = name;
                        if !form.editing {
                            form.folder = fsops::sanitize_name(&form.name);
                        }
                    }
                    let mut submit =
                        input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if let Some(e) = form.error("name") {
                        ui.colored_label(red(), e);
                    }
                    ui.add_space(6.);
                    ui.label(RichText::new("Location").strong());
                    let mut location = form.location.clone();
                    if ui
                        .add(
                            TextEdit::singleline(&mut location)
                                .interactive(false)
                                .desired_width(f32::INFINITY),
                        )
                        .interact(Sense::click())
                        .clicked()
                    {
                        browse = true;
                    }
                    if let Some(e) = form.error("location") {
                        ui.colored_label(red(), e);
                    }
                    if ui.link("Browse").clicked() {
                        browse = true;
                    }
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Folder Name").strong()).on_hover_text(
                            "The name of the folder used to store the collection.\n\nYou can choose a folder name different from your collection's name or one compatible with filesystem rules.",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = if form.editing { "↺" } else { "✎" };
                            if ui.add(Button::new(label).frame(false)).clicked() {
                                // Bruno's toggleEditing only switches the
                                // mode: a typed folder name stays.
                                form.editing = !form.editing;
                            }
                        });
                    });
                    if form.editing {
                        let folder = ui.add(
                            TextEdit::singleline(&mut form.folder)
                                .id(Id::new("clone-collection-folder"))
                                .desired_width(f32::INFINITY),
                        );
                        submit |= folder.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    } else {
                        ui.label(RichText::new(&form.folder).size(12.).color(muted()));
                    }
                    if let Some(e) = form.error("folder") {
                        ui.colored_label(red(), e);
                    }
                    ui.add_space(14.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let create = ui.add_enabled_ui(!*busy, |ui| {
                                workspace_ui::primary(ui, "Create").clicked()
                            });
                            submit |= create.inner;
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                    if submit && !*busy {
                        form.touched = true;
                        if crate::collnew::clone_errors(&form.name, &form.folder, &form.location)
                            .is_empty()
                        {
                            *busy = true;
                            clone = Some((source.clone(), form.clone()));
                        }
                    }
                }
            }
        });
        if modal.should_close()
            && !matches!(dialog, SidebarDialog::CloneCollection { busy: true, .. })
        {
            keep = false;
        }
        let browse_id = Id::new("clone-collection-location");
        if browse {
            let picker = rfd::FileDialog::new();
            crate::picker::open(ctx, browse_id, move || picker.pick_folder());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, browse_id) {
            if let SidebarDialog::CloneCollection { form, .. } = &mut dialog {
                form.location = dir.to_string_lossy().into_owned();
            }
        }
        if keep && self.side_state.dialog.is_none() {
            self.side_state.dialog = Some(dialog);
        }
        if let Some((root, path)) = ignore {
            self.ignore_folder(ctx, &root, &path);
        }
        if let Some(entries) = delete {
            let items = entries
                .into_iter()
                .map(|(root, path, _, name)| (root, path, name))
                .collect();
            self.delete_all_in_background(ctx, items);
        }
        if let Some((source, form)) = clone {
            self.side_state.jobs += 1;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            self.runtime.spawn_blocking(move || {
                let result = crate::collnew::clone(
                    &form.name,
                    &form.folder,
                    Path::new(&form.location),
                    &source,
                )
                .map_err(|e| format!("{e:#}"));
                let _ = tx.send(Event::CollectionCloned(result));
                ctx.request_repaint();
            });
        }
    }
}
