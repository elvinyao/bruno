//! B24: Bruno's Save Request modal (SaveTransientRequest). Saving an
//! untitled request asks here where it goes: its name, then a folder of
//! its collection, reached through the folder list and breadcrumbs, with
//! "New Folder" made in place. With no collection open (Bruno's scratch
//! collection) it first lists the workspace's collections ("Select
//! Collection"), where "New collection" makes one in place. Every write
//! runs off the UI thread.
use super::untitled_save::Outcome;
use super::*;
use crate::transfer::write::FileFormat;

/// The inline "New Folder" row.
#[derive(Clone, Debug, Default)]
pub(super) struct NewFolder {
    pub(super) name: String,
    /// The folder's name on disk; follows the name until edited.
    pub(super) dirname: String,
    pub(super) show_filesystem: bool,
    pub(super) editing_filename: bool,
    focus: bool,
}

impl NewFolder {
    /// Bruno's handleNewFolderNameChange.
    pub(super) fn set_name(&mut self, name: &str) {
        self.name = name.to_owned();
        if !self.editing_filename {
            self.dirname = crate::fsops::sanitize_name(name);
        }
    }
}

/// The inline "New collection" form.
#[derive(Clone, Debug, Default)]
pub(super) struct NewCollection {
    pub(super) name: String,
    pub(super) location: String,
    pub(super) format: FileFormat,
    focus: bool,
}

/// What runs in the background for the modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Busy {
    Saving,
    Folder,
    Collection,
}

/// The modal's state while it asks about one untitled request.
#[derive(Clone, Debug)]
pub(super) struct SaveForm {
    /// "Request name".
    pub(super) name: String,
    /// The collection the request goes into; None while one is chosen.
    pub(super) target: Option<PathBuf>,
    /// No collection was open (Bruno's scratch collection): the
    /// collections are listed first, under a "Collections" breadcrumb.
    pub(super) scratch: bool,
    /// The list of collections is shown ("Select Collection").
    pub(super) selecting: bool,
    /// The folders gone into, below the collection, with their names.
    pub(super) crumbs: Vec<(PathBuf, String)>,
    /// "Search for folder".
    pub(super) search: String,
    pub(super) new_folder: Option<NewFolder>,
    pub(super) new_collection: Option<NewCollection>,
    pub(super) busy: Option<Busy>,
    /// A folder just made, to go into (with its name).
    pending: Option<(PathBuf, String)>,
    focus: bool,
}

impl SaveForm {
    pub(super) fn new(name: &str, root: Option<&Path>) -> Self {
        Self {
            name: name.to_owned(),
            target: root.map(Path::to_owned),
            scratch: root.is_none(),
            selecting: root.is_none(),
            crumbs: Vec::new(),
            search: String::new(),
            new_folder: None,
            new_collection: None,
            busy: None,
            pending: None,
            focus: true,
        }
    }

    /// The folder a Save writes into: the last breadcrumb, else the
    /// collection's root.
    pub(super) fn dir(&self) -> Option<PathBuf> {
        self.crumbs
            .last()
            .map(|(dir, _)| dir.clone())
            .or_else(|| self.target.clone())
    }

    /// Put the focus back in the request name (a window close waits for
    /// the modal).
    pub(super) fn refocus(&mut self) {
        if self.new_folder.is_none() && self.new_collection.is_none() {
            self.focus = true;
        }
    }

    /// Bruno's handleShowNewFolder.
    pub(super) fn show_new_folder(&mut self) {
        self.new_folder = Some(NewFolder {
            focus: true,
            ..Default::default()
        });
    }
}

/// What the modal's widgets asked for this frame.
enum Act {
    Cancel,
    Save,
    Select(PathBuf),
    Into(PathBuf, String),
    /// Back to the breadcrumb at this index (`None`: the collection).
    Crumb(Option<usize>),
    Collections,
    ShowFolder,
    CancelFolder,
    CreateFolder,
    ShowCollection,
    CancelCollection,
    CreateCollection,
    Browse,
}

/// The ids the modal's background work answers under.
fn folder_job() -> Id {
    Id::new("save-request-new-folder")
}
fn collection_job() -> Id {
    Id::new("save-request-new-collection")
}
fn browse_job() -> Id {
    Id::new("save-request-browse")
}

/// Write `request` as `name` into `dir` of the collection at `root`
/// (runs off the UI thread): Bruno's save-transient-request, which numbers
/// a taken file name rather than replacing it.
pub(super) fn write_into(root: &Path, dir: &Path, name: &str, mut request: Request) -> Outcome {
    request.name = name.to_owned();
    let written = crate::fsops::create_request_from(root, dir, name, request)
        .and_then(|path| Ok(Document::open(&path)?));
    Outcome::Saved(written.map(Box::new).map_err(|e| format!("{e:#}")))
}

impl App {
    /// Run `f` in the open collection at `root`.
    fn in_open<R>(&mut self, root: &Path, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.c.root.as_deref() == Some(root) {
            Some(f(self))
        } else {
            self.in_collection(root, f)
        }
    }

    /// The folders right inside `dir` of the collection at `root`, in
    /// sidebar order, with their display names.
    fn save_folders(&mut self, root: &Path, dir: &Path) -> Vec<(PathBuf, String)> {
        self.in_open(root, |app| {
            app.c
                .sidebar
                .tree
                .rows
                .iter()
                .filter(|row| row.directory && row.path.parent() == Some(dir))
                .map(|row| (row.path.clone(), row.title.clone()))
                .collect()
        })
        .unwrap_or_default()
    }

    /// The workspace's open collections with their names and whether they
    /// are still being read.
    fn save_collections(&mut self) -> Vec<(PathBuf, String, bool)> {
        let roots: Vec<PathBuf> = self.collections.iter().map(|o| o.root.clone()).collect();
        roots
            .into_iter()
            .filter_map(|root| {
                let (title, loading) = self.in_open(&root, |app| {
                    let title = if app.c.sidebar.tree.title.is_empty() {
                        super::workspace_ui::collection_name(&root)
                    } else {
                        app.c.title().to_owned()
                    };
                    (title, app.c.scan.is_some())
                })?;
                Some((root, title, loading))
            })
            .collect()
    }

    fn save_collection_title(&mut self, root: &Path) -> String {
        self.in_open(root, |app| app.c.title().to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| super::workspace_ui::collection_name(root))
    }

    /// The modal, while it asks about an untitled request.
    pub(super) fn save_request_modal(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.untitled.as_mut().and_then(|flow| flow.form.take()) else {
            return;
        };
        self.save_request_jobs(ctx, &mut form);
        // A collection being read stays in the list (with a spinner) until
        // it is, as Bruno's CollectionListItem.
        let collections = if form.selecting {
            self.save_collections()
        } else {
            Vec::new()
        };
        if form.selecting {
            if let Some(target) = &form.target {
                if collections
                    .iter()
                    .any(|(root, _, loading)| root == target && !loading)
                {
                    form.selecting = false;
                    form.focus = true;
                }
            }
        }
        let (title, folders) = match (&form.target, form.selecting) {
            (Some(root), false) => {
                let root = root.clone();
                let dir = form.dir().unwrap_or_else(|| root.clone());
                (
                    self.save_collection_title(&root),
                    self.save_folders(&root, &dir),
                )
            }
            _ => (String::new(), Vec::new()),
        };
        // A folder just made is gone into once it is listed (Bruno's
        // pendingFolderNavigation); until then by its typed name.
        if let Some((dir, name)) = form.pending.take() {
            let listed = folders
                .iter()
                .find(|(path, _)| *path == dir)
                .map_or(name, |(_, title)| title.clone());
            form.crumbs.push((dir, listed));
            form.search.clear();
            return self.save_request_modal_again(form);
        }
        // Bruno trims only to see whether there is a search; the filter
        // keeps the spaces.
        let query = form.search.to_lowercase();
        let shown: Vec<&(PathBuf, String)> = folders
            .iter()
            .filter(|(_, name)| query.trim().is_empty() || name.to_lowercase().contains(&query))
            .collect();
        let busy = form.busy.is_some();
        let mut acts = Vec::new();
        let modal = Modal::new(Id::new("save-transient-request")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.add_enabled_ui(!busy, |ui| {
                form_ui(ui, &mut form, &collections, &title, &shown, &mut acts);
            });
        });
        if modal.should_close()
            && !busy
            && form.new_folder.is_none()
            && form.new_collection.is_none()
        {
            acts.push(Act::Cancel);
        }
        for act in acts {
            self.save_request_act(ctx, &mut form, act);
        }
        if let Some(flow) = &mut self.untitled {
            if !flow.cancelled {
                flow.form = Some(form);
            }
        }
    }

    fn save_request_modal_again(&mut self, form: SaveForm) {
        if let Some(flow) = &mut self.untitled {
            flow.form = Some(form);
        }
    }

    /// Answers of the folder, collection and Browse work.
    fn save_request_jobs(&mut self, ctx: &egui::Context, form: &mut SaveForm) {
        if let Some(made) = crate::picker::answer::<Result<PathBuf, String>>(ctx, folder_job()) {
            form.busy = None;
            match made {
                Ok(dir) => {
                    self.toasts.success("New folder created!");
                    let name = form
                        .new_folder
                        .take()
                        .map(|f| f.name.trim().to_owned())
                        .unwrap_or_default();
                    form.pending = Some((dir, name));
                    if let Some(root) = form.target.clone() {
                        self.in_open(&root, |app| {
                            if let Some(root) = app.c.root.clone() {
                                app.scan(ctx, root);
                            }
                        });
                    }
                }
                Err(error) => self.toasts.error(error),
            }
        }
        if let Some(made) = crate::picker::answer::<Result<PathBuf, String>>(ctx, collection_job())
        {
            form.busy = None;
            match made {
                Ok(dir) => {
                    // Bruno's createCollection opens it in the workspace.
                    let dir = crate::workspaces::canonical(&dir);
                    // With no collection open it takes over the app's state,
                    // the untitled requests included.
                    if self.c.root.is_none() {
                        self.adopt_drafts = Some(dir.clone());
                    }
                    self.open_collection(ctx, dir, None);
                    self.toasts.success("Collection created!");
                    form.new_collection = None;
                }
                Err(error) => self.toasts.error(error),
            }
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, browse_job()) {
            if let Some(new) = &mut form.new_collection {
                new.location = dir.to_string_lossy().into_owned();
            }
        }
    }

    /// The modal's Cancel.
    pub(super) fn save_request_cancel(&mut self) {
        if let Some(flow) = &mut self.untitled {
            flow.cancelled = true;
        }
    }

    /// The modal's Save, pressed (the tests' stand-in for the user).
    #[cfg(test)]
    pub(super) fn save_request_press_save(&mut self, ctx: &egui::Context, form: &mut SaveForm) {
        self.save_request_act(ctx, form, Act::Save);
    }

    fn save_request_act(&mut self, ctx: &egui::Context, form: &mut SaveForm, act: Act) {
        match act {
            Act::Cancel => self.save_request_cancel(),
            Act::Select(root) => {
                form.target = Some(root);
                form.crumbs.clear();
                form.search.clear();
            }
            Act::Into(dir, name) => {
                form.crumbs.push((dir, name));
                form.search.clear();
            }
            Act::Crumb(index) => {
                form.crumbs.truncate(index.map_or(0, |i| i + 1));
                form.search.clear();
            }
            Act::Collections => {
                form.selecting = true;
                form.target = None;
                form.crumbs.clear();
                form.search.clear();
                form.new_folder = None;
            }
            Act::ShowFolder => form.show_new_folder(),
            Act::CancelFolder => form.new_folder = None,
            Act::CancelCollection => form.new_collection = None,
            Act::CreateFolder => self.save_request_new_folder(ctx, form),
            Act::ShowCollection => {
                form.new_collection = Some(NewCollection {
                    location: self.new_collection_location(),
                    focus: true,
                    ..Default::default()
                });
            }
            Act::CreateCollection => self.save_request_new_collection(ctx, form),
            Act::Browse => {
                let dialog = rfd::FileDialog::new();
                crate::picker::open(ctx, browse_job(), move || dialog.pick_folder());
            }
            Act::Save => self.save_request_confirm(ctx, form),
        }
    }

    /// Bruno's handleCreateNewFolder.
    fn save_request_new_folder(&mut self, ctx: &egui::Context, form: &mut SaveForm) {
        let (Some(new), Some(root), Some(parent)) =
            (form.new_folder.as_ref(), form.target.clone(), form.dir())
        else {
            return;
        };
        let name = new.name.trim().to_owned();
        if name.is_empty() {
            self.toasts.error("Folder name is required");
            return;
        }
        if let Some(error) = crate::fsops::name_error(&name) {
            self.toasts.error(error);
            return;
        }
        let dirname = match new.dirname.trim() {
            "" => crate::fsops::sanitize_name(&name),
            typed => typed.to_owned(),
        };
        form.busy = Some(Busy::Folder);
        crate::picker::open(ctx, folder_job(), move || {
            Some(
                crate::fsops::create_folder(&root, &parent, &name, &dirname)
                    .map_err(|e| format!("{e:#}")),
            )
        });
    }

    /// Bruno's handleCreateNewCollection.
    fn save_request_new_collection(&mut self, ctx: &egui::Context, form: &mut SaveForm) {
        let Some(new) = form.new_collection.as_ref() else {
            return;
        };
        let name = new.name.trim().to_owned();
        if name.is_empty() {
            self.toasts.error("Collection name is required");
            return;
        }
        if let Some(error) = crate::fsops::name_error(&name) {
            self.toasts.error(error);
            return;
        }
        if new.location.is_empty() {
            self.toasts.error("Location is required");
            return;
        }
        let (location, format) = (PathBuf::from(&new.location), new.format);
        form.busy = Some(Busy::Collection);
        crate::picker::open(ctx, collection_job(), move || {
            let folder = crate::fsops::sanitize_name(&name);
            Some(
                crate::collnew::create(&name, &folder, &location, format)
                    .map_err(|e| format!("An error occurred while creating the collection\n{e:#}")),
            )
        });
    }

    /// Bruno's handleConfirm: the request goes into the folder shown.
    fn save_request_confirm(&mut self, ctx: &egui::Context, form: &mut SaveForm) {
        let (Some(root), Some(dir)) = (form.target.clone(), form.dir()) else {
            return;
        };
        let trimmed = form.name.trim();
        if trimmed.is_empty() {
            self.toasts.error("Request name is required");
            return;
        }
        if let Some(error) = crate::fsops::name_error(trimmed) {
            self.toasts.error(error);
            return;
        }
        let name = crate::fsops::sanitize_name(trimmed);
        let Some(id) = self
            .untitled
            .as_ref()
            .and_then(|f| f.asking.as_ref())
            .map(|a| a.0)
        else {
            return;
        };
        let flow_root = self.untitled.as_ref().and_then(|f| f.root.clone());
        let request = self
            .in_flow_tab(flow_root.as_deref(), id, Self::prepared)
            .flatten();
        let Some(request) = request else {
            return;
        };
        form.busy = Some(Busy::Saving);
        crate::picker::open(ctx, Self::untitled_id(), move || {
            Some(write_into(&root, &dir, &name, request))
        });
    }
}

/// The modal's content (no app state, so it can be drawn while the app's
/// lists are borrowed).
fn form_ui(
    ui: &mut Ui,
    form: &mut SaveForm,
    collections: &[(PathBuf, String, bool)],
    title: &str,
    folders: &[&(PathBuf, String)],
    acts: &mut Vec<Act>,
) {
    ui.horizontal(|ui| {
        let heading = if form.selecting {
            "Select Collection"
        } else {
            "Save Request"
        };
        ui.label(RichText::new(heading).font(bold(15.)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if Icon::X.button(ui, "Close").clicked() {
                acts.push(Act::Cancel);
            }
        });
    });
    ui.add_space(10.);
    ui.label(RichText::new("Request name").strong());
    let id = Id::new("save-transient-request-name");
    let input = TextEdit::singleline(&mut form.name)
        .id(id)
        .desired_width(f32::INFINITY)
        .show(ui);
    if std::mem::take(&mut form.focus) && !form.selecting {
        input.response.request_focus();
        let mut state = input.state.clone();
        state.cursor.set_char_range(Some(text::CCursorRange::two(
            text::CCursor::new(0),
            text::CCursor::new(form.name.chars().count()),
        )));
        state.store(ui.ctx(), id);
    }
    // Enter in the name saves, as the form's submit.
    if input.response.lost_focus()
        && ui.input(|i| i.key_pressed(Key::Enter))
        && !form.selecting
        && form.busy.is_none()
    {
        acts.push(Act::Save);
    }
    ui.add_space(10.);
    ui.label(
        RichText::new(if form.selecting {
            "Select a collection to save to"
        } else {
            "Save to Collections"
        })
        .size(12.)
        .color(muted()),
    );
    ui.add_space(4.);
    if form.scratch || !form.selecting {
        breadcrumbs(ui, form, title, acts);
    }
    if form.selecting {
        collection_list(ui, form, collections, acts);
    } else {
        folder_list(ui, form, folders, acts);
    }
    ui.add_space(10.);
    ui.horizontal(|ui| {
        let new_folder_footer = form.new_folder.is_none()
            && !form.selecting
            && !folders.is_empty()
            && form.search.trim().is_empty();
        if new_folder_footer && folder_button(ui, "New Folder").clicked() {
            acts.push(Act::ShowFolder);
        }
        if form.selecting
            && form.new_collection.is_none()
            && !collections.is_empty()
            && folder_button(ui, "New collection").clicked()
        {
            acts.push(Act::ShowCollection);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !form.selecting && super::workspace_ui::primary(ui, "Save").clicked() {
                acts.push(Act::Save);
            }
            if ui.button("Cancel").clicked() {
                acts.push(Act::Cancel);
            }
            if form.busy.is_some() {
                ui.spinner();
            }
        });
    });
}

/// A ghost button with Bruno's folder icon.
fn folder_button(ui: &mut Ui, label: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
        Icon::Folder.paint(ui, rect.center(), 15., accent());
        ui.add(Button::new(RichText::new(label).color(accent())).frame(false))
    })
    .inner
}

/// "Collections" › collection › … › folder (FolderBreadcrumbs).
fn breadcrumbs(ui: &mut Ui, form: &SaveForm, title: &str, acts: &mut Vec<Act>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let chevron = |ui: &mut Ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
            Icon::ChevronRight.paint(ui, rect.center(), 14., muted());
        };
        if form.scratch {
            if form.selecting {
                ui.label(RichText::new("Collections").strong());
                return;
            }
            if ui.link("Collections").clicked() {
                acts.push(Act::Collections);
            }
            chevron(ui);
        }
        let at_root = form.crumbs.is_empty();
        if at_root {
            ui.add(Label::new(RichText::new(title).strong()).truncate())
                .on_hover_text(title);
        } else if ui.link(title).on_hover_text(title).clicked() {
            acts.push(Act::Crumb(None));
        }
        let count = form.crumbs.len();
        if count > 1 {
            chevron(ui);
            ui.menu_button(RichText::new("…").strong(), |ui| {
                for (i, (_, name)) in form.crumbs[..count - 1].iter().enumerate() {
                    if ui.button(name).clicked() {
                        acts.push(Act::Crumb(Some(i)));
                        ui.close();
                    }
                }
            });
        }
        if let Some((_, name)) = form.crumbs.last() {
            chevron(ui);
            if ui.link(name).on_hover_text(name).clicked() {
                acts.push(Act::Crumb(Some(count - 1)));
            }
        }
    });
    ui.add_space(4.);
}

/// One row of the folder or collection lists.
fn list_row(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    selected: bool,
    trailing: Option<bool>,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.), Sense::click());
    if selected || response.hovered() {
        ui.painter().rect_filled(rect, 4, edge());
    }
    icon.paint(ui, pos2(rect.left() + 14., rect.center().y), 15., muted());
    ui.painter().text(
        pos2(rect.left() + 28., rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.),
        ink(),
    );
    match trailing {
        // A chevron: the row goes into the folder.
        Some(false) => {
            Icon::ChevronRight.paint(ui, pos2(rect.right() - 12., rect.center().y), 14., muted())
        }
        // A spinner: the collection is being read.
        Some(true) => {
            let spin =
                Rect::from_center_size(pos2(rect.right() - 12., rect.center().y), vec2(14., 14.));
            ui.put(spin, Spinner::new().size(14.));
        }
        None => {}
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    response
}

fn collection_list(
    ui: &mut Ui,
    form: &mut SaveForm,
    collections: &[(PathBuf, String, bool)],
    acts: &mut Vec<Act>,
) {
    if collections.is_empty() && form.new_collection.is_none() {
        ui.vertical_centered(|ui| {
            ui.add_space(16.);
            ui.label(RichText::new("No Collections Yet").strong());
            ui.label(
                RichText::new("Collections help you organize your requests. Create your first one to save this request.")
                    .size(12.)
                    .color(muted()),
            );
            ui.add_space(12.);
            if folder_button(ui, "New collection").clicked() {
                acts.push(Act::ShowCollection);
            }
            ui.add_space(16.);
        });
        return;
    }
    ScrollArea::vertical()
        .id_salt("save-request-collections")
        .max_height(300.)
        .show(ui, |ui| {
            for (root, name, loading) in collections {
                let selected = form.target.as_ref() == Some(root);
                let spinning = selected && *loading;
                let row = list_row(ui, Icon::Box, name, selected, spinning.then_some(true));
                if row.clicked() && !spinning {
                    acts.push(Act::Select(root.clone()));
                }
            }
            if let Some(new) = &mut form.new_collection {
                new_collection_ui(ui, new, acts);
            }
        });
}

fn new_collection_ui(ui: &mut Ui, new: &mut NewCollection, acts: &mut Vec<Act>) {
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Collection name").strong());
        let input = ui.add(
            TextEdit::singleline(&mut new.name)
                .hint_text("Enter collection name")
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut new.focus) {
            input.request_focus();
        }
        if input.has_focus() || input.lost_focus() {
            let (enter, escape) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::Enter),
                    i.consume_key(Modifiers::NONE, Key::Escape),
                )
            });
            if enter {
                acts.push(Act::CreateCollection);
            }
            if escape {
                acts.push(Act::CancelCollection);
            }
        }
        ui.add_space(6.);
        ui.label(RichText::new("Location").strong()).on_hover_text(
            "Bruno stores your collections on your computer's filesystem.\n\nChoose the location where you want to store this collection.",
        );
        ui.horizontal(|ui| {
            let mut location = new.location.clone();
            let field = ui
                .add(
                    TextEdit::singleline(&mut location)
                        .hint_text("Select location")
                        .interactive(false)
                        .desired_width(ui.available_width() - 70.),
                )
                .interact(Sense::click());
            if field.clicked() || ui.button("Browse").clicked() {
                acts.push(Act::Browse);
            }
        });
        ui.add_space(6.);
        ui.label(RichText::new("File Format").strong()).on_hover_text(
            "Choose the file format for storing requests in this collection.\n\nOpenCollection (YAML): Industry-standard YAML format (.yml files)\n\nBRU: Bruno's native file format (.bru files)",
        );
        ComboBox::from_id_salt("save-request-collection-format")
            .width(ui.available_width())
            .selected_text(new.format.label())
            .show_ui(ui, |ui| {
                for format in [FileFormat::Yml, FileFormat::Bru] {
                    ui.selectable_value(&mut new.format, format, format.label());
                }
            });
        ui.add_space(6.);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if super::workspace_ui::primary(ui, "Create").clicked() {
                acts.push(Act::CreateCollection);
            }
            if ui.button("Cancel").clicked() {
                acts.push(Act::CancelCollection);
            }
        });
    });
}

fn folder_list(
    ui: &mut Ui,
    form: &mut SaveForm,
    folders: &[&(PathBuf, String)],
    acts: &mut Vec<Act>,
) {
    ui.add(
        TextEdit::singleline(&mut form.search)
            .hint_text("Search for folder")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(6.);
    if folders.is_empty() && form.new_folder.is_none() {
        ui.vertical_centered(|ui| {
            ui.add_space(12.);
            ui.label(
                RichText::new(if form.search.trim().is_empty() {
                    "No folders available"
                } else {
                    "No folders found"
                })
                .color(muted()),
            );
            if folder_button(ui, "New Folder").clicked() {
                acts.push(Act::ShowFolder);
            }
            ui.add_space(12.);
        });
        return;
    }
    ScrollArea::vertical()
        .id_salt("save-request-folders")
        .max_height(300.)
        .show(ui, |ui| {
            for (dir, name) in folders {
                if list_row(ui, Icon::Folder, name, false, Some(false)).clicked() {
                    acts.push(Act::Into(dir.clone(), name.clone()));
                }
            }
            if let Some(new) = &mut form.new_folder {
                new_folder_ui(ui, new, acts);
            }
        });
}

fn new_folder_ui(ui: &mut Ui, new: &mut NewFolder, acts: &mut Vec<Act>) {
    let mut cancel = false;
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
            Icon::Folder.paint(ui, rect.center(), 15., muted());
            ui.label(
                RichText::new(if new.show_filesystem {
                    "New Folder name (in bruno)"
                } else {
                    "New Folder name"
                })
                .strong(),
            );
        });
        let keys = |ui: &mut Ui, field: &Response, acts: &mut Vec<Act>, cancel: &mut bool| {
            if field.has_focus() || field.lost_focus() {
                let (enter, escape) = ui.input_mut(|i| {
                    (
                        i.consume_key(Modifiers::NONE, Key::Enter),
                        i.consume_key(Modifiers::NONE, Key::Escape),
                    )
                });
                if enter {
                    acts.push(Act::CreateFolder);
                }
                *cancel |= escape;
            }
        };
        ui.horizontal(|ui| {
            let mut name = new.name.clone();
            let input = ui.add(
                TextEdit::singleline(&mut name)
                    .hint_text("Untitled new folder")
                    .desired_width(ui.available_width() - 54.),
            );
            if name != new.name {
                new.set_name(&name);
            }
            if std::mem::take(&mut new.focus) {
                input.request_focus();
            }
            keys(ui, &input, acts, &mut cancel);
            cancel |= Icon::X.button(ui, "Cancel").clicked();
            if Icon::Check.button(ui, "Create folder").clicked() {
                acts.push(Act::CreateFolder);
            }
        });
        if new.show_filesystem {
            ui.add_space(4.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Folder Name").strong());
                ui.label(RichText::new("(on filesystem)").size(11.).color(muted()))
                    .on_hover_text("You can choose to save the folder as a different name on your file system versus what is displayed in the app.");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (label, tip) = if new.editing_filename {
                        ("↺", "Follow the name")
                    } else {
                        ("✎", "Edit")
                    };
                    if ui.add(Button::new(label).frame(false)).on_hover_text(tip).clicked() {
                        new.editing_filename = !new.editing_filename;
                    }
                });
            });
            if new.editing_filename {
                let field = ui.add(
                    TextEdit::singleline(&mut new.dirname)
                        .hint_text("Folder Name")
                        .desired_width(f32::INFINITY),
                );
                keys(ui, &field, acts, &mut cancel);
            } else {
                // Bruno's PathDisplay: the folder name alone.
                ui.label(RichText::new(&new.dirname).size(12.).color(muted()));
            }
        }
        let toggle = if new.show_filesystem {
            "Hide filesystem name"
        } else {
            "Show filesystem name"
        };
        if ui
            .add(Button::new(RichText::new(toggle).size(12.).color(muted())).frame(false))
            .clicked()
        {
            new.show_filesystem = !new.show_filesystem;
            new.dirname = crate::fsops::sanitize_name(&new.name);
            new.editing_filename = false;
        }
    });
    if cancel {
        // Only the row closes (Bruno's handleCancelNewFolder).
        acts.push(Act::CancelFolder);
    }
}
