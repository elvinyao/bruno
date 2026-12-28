//! B15c: the Open collection modal's Choose folder search and its found
//! list, the My computer page and its Locations sub-page (Bruno's
//! ChooseFolderPage, MyComputerPage, LocationsPage and CollectionList).
use super::workspace_files::OpenNote;
use super::workspace_ui::{primary, OpenPage};
use super::*;
use crate::foldersearch::{self as fs_search, count_of, Found, Outcome};
use crate::mycomputer::{self as mc, Kind, LocStatus, Location, Scanned};
use std::sync::{atomic::AtomicBool, Arc};
use std::thread::JoinHandle;

/// Work running off the UI thread that a Cancel can stop.
pub(super) struct Running<T> {
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) handle: JoinHandle<Option<T>>,
}

impl<T: Send + 'static> Running<T> {
    pub(super) fn spawn(work: impl FnOnce(&AtomicBool) -> Option<T> + Send + 'static) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        Self {
            cancel,
            handle: std::thread::spawn(move || work(&flag)),
        }
    }
    fn stop(&self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// CollectionList's own state: the search, the ticked rows and the rows
/// the search keeps (worked out again only when the search changes).
#[derive(Default)]
pub(super) struct ListState {
    pub(super) search: String,
    pub(super) selected: Vec<PathBuf>,
    shown: Vec<usize>,
    shown_for: Option<(String, usize)>,
}

/// A row of a CollectionList.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ListRow {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) meta: String,
}

/// A Choose folder search's list of found collections.
pub(super) struct FolderList {
    pub(super) rows: Vec<ListRow>,
    pub(super) folders: Vec<PathBuf>,
    pub(super) list: ListState,
}

/// My computer's scan state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ScanState {
    #[default]
    Idle,
    Scanning,
    Done,
}

#[derive(Default)]
pub(super) struct Pages {
    pub(super) search: Option<Running<Found>>,
    pub(super) search_label: String,
    pub(super) dropped_files: usize,
    pub(super) result: Option<FolderList>,
    /// The found list's folders were added to the search locations.
    pub(super) added: bool,
    pub(super) scan: Option<Running<Scanned>>,
    pub(super) scan_state: ScanState,
    pub(super) locations: Option<Vec<Location>>,
    pub(super) statuses: Vec<LocStatus>,
    pub(super) computer_rows: Vec<ListRow>,
    pub(super) computer: ListState,
    home: Option<Option<PathBuf>>,
}

impl Pages {
    pub(super) fn home(&mut self) -> Option<PathBuf> {
        self.home
            .get_or_insert_with(|| directories::BaseDirs::new().map(|d| d.home_dir().to_owned()))
            .clone()
    }
}

/// What a CollectionList's buttons ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ListAction {
    Open(Vec<PathBuf>),
    Cancel,
    ChooseFolder,
}

/// Bruno's CollectionList.
#[allow(clippy::too_many_arguments)]
pub(super) fn collection_list(
    ui: &mut Ui,
    rows: &[ListRow],
    state: &mut ListState,
    home: Option<&Path>,
    placeholder: &str,
    select_all: bool,
    no_match: Option<&str>,
    choose_folder: bool,
    opened: &dyn Fn(&Path) -> bool,
) -> Option<ListAction> {
    let mut action = None;
    let key = (state.search.trim().to_lowercase(), rows.len());
    if state.shown_for.as_ref() != Some(&key) {
        state.shown = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| fs_search::matches(&r.name, &r.path, &state.search, home))
            .map(|(i, _)| i)
            .collect();
        state.shown_for = Some(key);
    }
    ui.horizontal(|ui| {
        let extra = if select_all { 90. } else { 0. } + if choose_folder { 110. } else { 0. };
        ui.add(
            TextEdit::singleline(&mut state.search)
                .hint_text(placeholder)
                .desired_width((ui.available_width() - extra - 30.).max(80.)),
        );
        if !state.search.is_empty() && Icon::X.button(ui, "Clear search").clicked() {
            state.search.clear();
        }
        if select_all {
            let shown: Vec<&PathBuf> = state.shown.iter().map(|&i| &rows[i].path).collect();
            let ticked = shown.iter().filter(|p| state.selected.contains(p)).count();
            let mut all = !shown.is_empty() && ticked == shown.len();
            let checkbox = Checkbox::new(&mut all, "Select all")
                .indeterminate(ticked > 0 && ticked < shown.len());
            if ui.add_enabled(!shown.is_empty(), checkbox).changed() {
                if all {
                    for p in shown {
                        if !state.selected.contains(p) {
                            state.selected.push(p.clone());
                        }
                    }
                } else {
                    state.selected.retain(|p| !shown.contains(&p));
                }
            }
        }
        if choose_folder && ui.button("Choose folder").clicked() {
            action = Some(ListAction::ChooseFolder);
        }
    });
    ui.add_space(6.);
    let query = state.search.trim().to_owned();
    if state.shown.is_empty() && !query.is_empty() {
        ui.add_space(20.);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(format!("No collection matches “{query}”")).font(bold(13.)));
            if let Some(text) = no_match {
                ui.label(RichText::new(text).size(12.).color(muted()));
            }
            if choose_folder && ui.button("Choose folder").clicked() {
                action = Some(ListAction::ChooseFolder);
            }
        });
    } else {
        let row_height = 38.;
        ScrollArea::vertical()
            .max_height(230.)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, state.shown.len(), |ui, range| {
                for &i in &state.shown[range] {
                    let row = &rows[i];
                    let mut ticked = state.selected.contains(&row.path);
                    ui.horizontal(|ui| {
                        ui.set_height(row_height - 4.);
                        if ui.add(Checkbox::without_text(&mut ticked)).changed() {
                            if ticked {
                                state.selected.push(row.path.clone());
                            } else {
                                state.selected.retain(|p| *p != row.path);
                            }
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&row.name).strong());
                            ui.label(
                                RichText::new(fs_search::tildify(&row.path, home))
                                    .size(11.)
                                    .color(muted()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .button("Open")
                                .on_hover_text(format!("Open {}", row.name))
                                .clicked()
                            {
                                action = Some(ListAction::Open(vec![row.path.clone()]));
                            }
                            let meta = if opened(&row.path) {
                                "Opened"
                            } else {
                                row.meta.as_str()
                            };
                            ui.label(RichText::new(meta).size(11.).color(muted()));
                        });
                    });
                }
            });
    }
    ui.add_space(8.);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let selected: Vec<PathBuf> = rows
                .iter()
                .filter(|r| state.selected.contains(&r.path))
                .map(|r| r.path.clone())
                .collect();
            let label = format!("Open {}", count_of(selected.len(), "collection"));
            if ui
                .add_enabled(
                    !selected.is_empty(),
                    Button::new(RichText::new(label).color(on_accent()).strong())
                        .fill(accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(4),
                )
                .clicked()
            {
                action = Some(ListAction::Open(selected));
            }
            if ui.button("Cancel").clicked() {
                action = Some(ListAction::Cancel);
            }
        });
    });
    action
}

fn drop_zone(ui: &mut Ui, title: &str, hint: &str, shortcut: &str, link: &str) -> bool {
    let mut clicked = false;
    Frame::new()
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(16, 26))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let pos = ui.allocate_space(vec2(26., 26.)).1.center();
                Icon::Folder.paint(ui, pos, 26., muted());
                ui.label(RichText::new(title).font(bold(14.)));
                ui.horizontal(|ui| {
                    let width = 160.;
                    ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                    ui.label("Or");
                    clicked |= ui.link(link).clicked();
                    if !shortcut.is_empty() {
                        ui.label(RichText::new(shortcut).size(11.).color(muted()));
                    }
                });
                ui.label(RichText::new(hint).size(11.).color(muted()));
            });
        });
    clicked
}

impl App {
    /// Open keys of the active workspace's collections.
    fn open_keys(&self) -> std::collections::HashSet<String> {
        self.collections
            .iter()
            .map(|o| fs_search::path_key(&o.root))
            .collect()
    }

    /// Bruno's `findCollectionsInFolders`: search the folders off the UI
    /// thread, on the Choose folder page.
    pub(super) fn start_folder_search(
        &mut self,
        ctx: &egui::Context,
        folders: Vec<PathBuf>,
        dropped_files: usize,
    ) {
        if let Some(running) = self.workspace_ui.pages.search.take() {
            running.stop();
        }
        let pages = &mut self.workspace_ui.pages;
        pages.search_label = fs_search::search_label(&folders);
        pages.dropped_files = dropped_files;
        pages.result = None;
        pages.added = false;
        self.workspace_ui.open_note = None;
        self.workspace_ui.open_page = OpenPage::ChooseFolder;
        self.workspace_ui.open_modal = true;
        let ctx = ctx.clone();
        self.workspace_ui.pages.search = Some(Running::spawn(move |cancel| {
            let found = fs_search::find_in_folders(&folders, cancel, fs_search::MAX_FOLDERS);
            ctx.request_repaint();
            found
        }));
    }

    /// The "choose folders" link: several folders at once.
    pub(super) fn pick_collection_folders(&mut self, ctx: &egui::Context) {
        if self.workspace_ui.pages.search.is_some() {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title("Open Bruno collection");
        let location = &self.prefs.app.general.default_location;
        if !location.is_empty() && Path::new(location).is_dir() {
            dialog = dialog.set_directory(location);
        }
        crate::picker::open(ctx, Self::collection_folders_id(), move || {
            dialog.pick_folders()
        });
    }

    /// Where the "choose folders" dialog answers ([`App::picked`]).
    pub(super) fn collection_folders_id() -> Id {
        Id::new("choose-collection-folders")
    }

    pub(super) fn collection_folders_chosen(&mut self, ctx: &egui::Context, folders: Vec<PathBuf>) {
        if self.workspace_ui.pages.search.is_none() && !folders.is_empty() {
            self.start_folder_search(ctx, folders, 0);
        }
    }

    pub(super) fn cancel_folder_search(&mut self) {
        if let Some(running) = self.workspace_ui.pages.search.take() {
            running.stop();
        }
    }

    /// Close the modal, stopping its searches (Bruno's
    /// closeOpenCollectionModal).
    pub(super) fn close_open_modal(&mut self) {
        self.workspace_ui.open_modal = false;
        // Closing the modal stops a clone on its Git page (the dialog's
        // drop cancels Git and removes the half-made folder).
        self.workspace_ui.git_page = None;
        self.cancel_folder_search();
        if let Some(running) = self.workspace_ui.pages.scan.take() {
            running.stop();
            self.workspace_ui.pages.scan_state = ScanState::Idle;
        }
    }

    /// A finished search: what the page does with it.
    pub(super) fn poll_folder_search(&mut self, ctx: &egui::Context) {
        let pages = &mut self.workspace_ui.pages;
        let Some(running) = pages.search.as_ref() else {
            return;
        };
        if !running.handle.is_finished() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let running = pages.search.take().unwrap();
        let Ok(Some(found)) = running.handle.join() else {
            return;
        };
        let dropped = pages.dropped_files;
        let outcome = fs_search::outcome(&found, &self.open_keys(), dropped);
        self.apply_search(ctx, outcome);
    }

    pub(super) fn apply_search(&mut self, ctx: &egui::Context, outcome: Outcome) {
        let skipped_toast = |app: &mut Self, skipped: &str| {
            if !skipped.is_empty() {
                app.toasts.info(skipped);
            }
        };
        match outcome {
            Outcome::List {
                collections,
                folders,
                preselect,
                note,
            } => {
                let mut open_note = OpenNote::from_search(&note);
                open_note.over_list = !collections.is_empty();
                if note.workspace.is_none() {
                    open_note.add_folders = folders.clone();
                }
                self.workspace_ui.open_note = (!note.text.is_empty()).then_some(open_note);
                self.workspace_ui.pages.result = Some(FolderList {
                    rows: collections
                        .into_iter()
                        .map(|(path, name)| ListRow {
                            path,
                            name,
                            meta: String::new(),
                        })
                        .collect(),
                    folders,
                    list: ListState {
                        selected: preselect,
                        ..Default::default()
                    },
                });
            }
            Outcome::Message(note) => {
                self.workspace_ui.open_note = Some(OpenNote::from_search(&note));
            }
            Outcome::Open { paths, skipped } => {
                skipped_toast(self, &skipped);
                self.open_from_modal(ctx, paths);
            }
            Outcome::Switch {
                path,
                name,
                skipped,
            } => {
                skipped_toast(self, &skipped);
                self.toasts.success(format!("{name} is already open"));
                self.open_from_modal(ctx, vec![path]);
            }
            Outcome::Import { files, skipped } => {
                skipped_toast(self, &skipped);
                self.close_open_modal();
                self.workspace_ui.import_origin = Some(self.workspace.clone());
                let paths = files.into_iter().map(|f| f.path).collect();
                self.transfer.import_files(&self.runtime, ctx, paths);
            }
            Outcome::AlreadyOpen { paths, skipped } => {
                skipped_toast(self, &skipped);
                self.toasts.success("Those collections are already open");
                self.open_from_modal(ctx, paths);
            }
        }
    }

    /// Bruno's openCollectionsFromModal: open the ones not open yet, then
    /// bring the first up.
    pub(super) fn open_from_modal(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let (gone, paths): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|p| !wsm_is_collection(p));
        let open = self.open_keys();
        let opened = paths
            .iter()
            .filter(|p| !open.contains(&fs_search::path_key(p)))
            .count();
        if opened > 0 {
            self.toasts.success(if opened == 1 {
                "Collection added to workspace"
            } else {
                "Collections added to workspace"
            });
        }
        match gone.as_slice() {
            [] => {}
            [one] => self.toasts.error(format!(
                "Failed to open {}. The folder doesn’t exist anymore.",
                fs_search::folder_name(one)
            )),
            many => self.toasts.error(format!(
                "Failed to open {}",
                count_of(many.len(), "collection")
            )),
        }
        if !gone.is_empty() {
            let pages = &mut self.workspace_ui.pages;
            pages.computer_rows.retain(|r| !gone.contains(&r.path));
        }
        if paths.is_empty() {
            return;
        }
        self.close_open_modal();
        self.workspace_ui.home = None;
        self.request_open_several(ctx, paths);
    }

    /// "Add to search locations" on a found list (addFolderResultToSearch).
    pub(super) fn add_result_to_search(&mut self, folders: &[PathBuf]) {
        let names: Vec<String> = folders.iter().map(|f| fs_search::folder_name(f)).collect();
        self.add_search_folders(folders);
        self.workspace_ui.pages.added = true;
        self.workspace_ui.open_note = Some(OpenNote {
            text: format!(
                "Bruno now also searches {}. Its collections show up in My computer too.",
                names.join(", ")
            ),
            danger: false,
            workspace: None,
            warning: false,
            import_file: None,
            add_folders: Vec::new(),
            over_list: false,
        });
    }

    /// Bruno's addSearchFolders: the new ones are saved and a scan that
    /// ran before runs again.
    pub(super) fn add_search_folders(&mut self, folders: &[PathBuf]) {
        let new = mc::added_folders(&self.prefs.app.open_collection.search_folders, folders);
        if new.is_empty() {
            return;
        }
        self.prefs.app.open_collection.search_folders.extend(new);
        self.save_preferences();
        self.rescan_if_scanned();
    }

    pub(super) fn remove_search_folder(&mut self, folder: &Path) {
        let key = fs_search::path_key(folder);
        let before = self.prefs.app.open_collection.search_folders.len();
        self.prefs
            .app
            .open_collection
            .search_folders
            .retain(|f| fs_search::path_key(Path::new(f)) != key && Path::new(f) != folder);
        if self.prefs.app.open_collection.search_folders.len() != before {
            self.save_preferences();
            self.rescan_if_scanned();
        }
    }

    fn rescan_if_scanned(&mut self) {
        if self.workspace_ui.pages.scan_state != ScanState::Idle {
            self.scan_my_computer();
        }
    }

    /// The locations My computer searches.
    pub(super) fn search_locations(&self) -> Vec<Location> {
        let documents =
            directories::UserDirs::new().and_then(|d| d.document_dir().map(Path::to_owned));
        let documents = if cfg!(test) { None } else { documents };
        let mut workspaces = vec![self.default_workspace.clone()];
        workspaces.extend(self.prefs.workspaces.last_opened_workspaces.iter().cloned());
        mc::locations(
            &self.prefs.app.general.default_location,
            documents.as_deref(),
            &workspaces,
            &self.prefs.app.open_collection.search_folders,
        )
    }

    /// Bruno's scanMyComputer.
    pub(super) fn scan_my_computer(&mut self) {
        if let Some(running) = self.workspace_ui.pages.scan.take() {
            running.stop();
        }
        let locations = self.search_locations();
        let pages = &mut self.workspace_ui.pages;
        pages.statuses = vec![LocStatus::Scanning; locations.len()];
        pages.locations = Some(locations.clone());
        pages.scan_state = ScanState::Scanning;
        pages.scan = Some(Running::spawn(move |cancel| mc::scan(&locations, cancel)));
    }

    pub(super) fn poll_scan(&mut self, ctx: &egui::Context) {
        let pages = &mut self.workspace_ui.pages;
        let Some(running) = pages.scan.as_ref() else {
            return;
        };
        if !running.handle.is_finished() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let running = pages.scan.take().unwrap();
        let Ok(Some(scanned)) = running.handle.join() else {
            pages.scan_state = ScanState::Idle;
            return;
        };
        let now = wsm_now();
        pages.statuses = scanned.statuses;
        pages.computer_rows = scanned
            .rows
            .into_iter()
            .map(|r| ListRow {
                meta: if r.mtime > 0 {
                    format!(
                        "Modified {}",
                        crate::workspaces::relative_time(r.mtime, now)
                    )
                } else {
                    String::new()
                },
                path: r.path,
                name: r.name,
            })
            .collect();
        pages.scan_state = ScanState::Done;
    }

    /// The Choose folder page.
    pub(super) fn choose_folder_page(&mut self, ui: &mut Ui, list_action: &mut Option<ListAction>) {
        let home = self.workspace_ui.pages.home();
        if let Some(running) = &self.workspace_ui.pages.search {
            let mut cancel = false;
            ui.add_space(40.);
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - 260.) / 2.).max(0.));
                    ui.add(Spinner::new());
                    ui.label(format!(
                        "Looking for collections in {}…",
                        self.workspace_ui.pages.search_label
                    ));
                    cancel = ui.link("Cancel").clicked();
                });
            });
            if cancel {
                running.stop();
                self.workspace_ui.pages.search = None;
            }
            return;
        }
        let open_keys = self.open_keys();
        if let Some(result) = &mut self.workspace_ui.pages.result {
            if result.rows.is_empty() {
                ui.add_space(40.);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No collections found in this folder").font(bold(14.)));
                });
                return;
            }
            let placeholder = format!("Search {}", count_of(result.rows.len(), "collection"));
            *list_action = collection_list(
                ui,
                &result.rows,
                &mut result.list,
                home.as_deref(),
                &placeholder,
                true,
                None,
                false,
                &|p| open_keys.contains(&fs_search::path_key(p)),
            );
            return;
        }
        ui.add_space(10.);
        let shortcut = crate::prefs::keymap::shortcut_text("openCollection");
        if drop_zone(
            ui,
            "Drop Bruno collection folders here",
            "Bruno Collection folder has opencollection.yml or bruno.json at the root",
            &shortcut,
            "choose folders",
        ) {
            *list_action = Some(ListAction::ChooseFolder);
        }
    }

    /// My computer's subtitle: the scan's state, "Manage" and "Rescan
    /// locations".
    pub(super) fn my_computer_subtitle(&mut self, ui: &mut Ui) -> Option<OpenPage> {
        let mut go = None;
        let pages = &self.workspace_ui.pages;
        let Some(locations) = &pages.locations else {
            return None;
        };
        let count = count_of(mc::count_locations(locations), "location");
        let scanning = pages.scan_state == ScanState::Scanning;
        let mut rescan = false;
        ui.horizontal(|ui| {
            let text = if scanning {
                format!("Searching {count}…")
            } else {
                format!("Collections found in {count} ·")
            };
            ui.label(RichText::new(text).size(12.).color(muted()));
            if ui.link(RichText::new("Manage").size(12.)).clicked() {
                go = Some(OpenPage::Locations);
            }
            rescan = ui
                .add_enabled(
                    !scanning,
                    Button::new(RichText::new("⟳").size(12.)).frame(false),
                )
                .on_hover_text("Rescan locations")
                .clicked();
        });
        if rescan {
            self.scan_my_computer();
        }
        go
    }

    /// The My computer page.
    pub(super) fn my_computer_page(
        &mut self,
        ui: &mut Ui,
        list_action: &mut Option<ListAction>,
        go: &mut Option<OpenPage>,
    ) {
        let home = self.workspace_ui.pages.home();
        let pages = &mut self.workspace_ui.pages;
        let Some(locations) = &pages.locations else {
            ui.add_space(40.);
            ui.vertical_centered(|ui| ui.label("Loading…"));
            return;
        };
        let open_folder = |ui: &mut Ui, action: &mut Option<ListAction>| {
            let shortcut = crate::prefs::keymap::shortcut_text("openCollection");
            let hint = if shortcut.is_empty() {
                "Select a Bruno collection folder manually".to_owned()
            } else {
                format!("Select a Bruno collection folder manually ({shortcut})")
            };
            if primary(ui, "Open a collection folder…")
                .on_hover_text(hint)
                .clicked()
            {
                *action = Some(ListAction::ChooseFolder);
            }
        };
        if pages.scan_state == ScanState::Done && pages.computer_rows.is_empty() {
            let count = mc::count_locations(locations);
            let places = if count > 0 {
                count_of(count, "location")
            } else {
                "its default locations".into()
            };
            ui.add_space(24.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No collections found on this computer").font(bold(14.)));
                ui.label(
                    RichText::new(format!(
                        "Bruno searched {places}. Open a collection folder from anywhere, or add more places to search."
                    ))
                    .size(12.)
                    .color(muted()),
                );
                ui.add_space(8.);
                open_folder(ui, list_action);
                if ui.button("Manage search locations").clicked() {
                    *go = Some(OpenPage::Locations);
                }
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - 260.) / 2.).max(0.));
                    ui.label(
                        RichText::new("Have a .yml, .zip or a Postman export?")
                            .size(12.)
                            .color(muted()),
                    );
                    if ui.link(RichText::new("Import it").size(12.)).clicked() {
                        *go = Some(OpenPage::Import);
                    }
                });
            });
            return;
        }
        if !self.prefs.app.open_collection.my_computer_banner_dismissed {
            let mut dismiss = false;
            Frame::new()
                .fill(accent().gamma_multiply(0.08))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(
                                    "Showing collections from default and workspace folders",
                                )
                                .font(bold(12.)),
                            );
                            ui.label(
                                RichText::new(
                                    "Add more folders to find other collections on this computer.",
                                )
                                .size(11.)
                                .color(muted()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            dismiss = Icon::X.button(ui, "Dismiss").clicked();
                            if ui.link("Manage locations").clicked() {
                                *go = Some(OpenPage::Locations);
                            }
                        });
                    });
                });
            ui.add_space(6.);
            if dismiss {
                self.prefs.app.open_collection.my_computer_banner_dismissed = true;
                self.save_preferences();
            }
        }
        let open_keys = self.open_keys();
        let pages = &mut self.workspace_ui.pages;
        if pages.computer_rows.is_empty() {
            ui.add_space(30.);
            ui.vertical_centered(|ui| {
                ui.add(Spinner::new());
                ui.label(RichText::new("Looking for collections…").color(muted()));
            });
            return;
        }
        let placeholder = format!(
            "Search {}",
            count_of(pages.computer_rows.len(), "collection")
        );
        *list_action = collection_list(
            ui,
            &pages.computer_rows,
            &mut pages.computer,
            home.as_deref(),
            &placeholder,
            false,
            Some("Bruno may not search the folder it lives in. Choose its folder to open it, or add the folder to your search locations."),
            true,
            &|p| open_keys.contains(&fs_search::path_key(p)),
        );
    }

    /// The Locations sub-page.
    pub(super) fn locations_page(&mut self, ui: &mut Ui) {
        if self.workspace_ui.pages.locations.is_none() {
            self.workspace_ui.pages.locations = Some(self.search_locations());
        }
        let home = self.workspace_ui.pages.home();
        let pages = &self.workspace_ui.pages;
        let rows = mc::location_rows(pages.locations.as_deref().unwrap_or(&[]), &pages.statuses);
        let mut add = false;
        let mut remove = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search locations").font(bold(13.)));
            ui.label(RichText::new("ⓘ").color(muted()))
                .on_hover_text(mc::SKIPS_TEXT);
        });
        ui.label(
            RichText::new("Folders Bruno searches for collections.")
                .size(12.)
                .color(muted()),
        );
        ui.add_space(6.);
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if rows.is_empty() {
                    ui.label(RichText::new("No search locations yet.").color(muted()));
                }
                for row in &rows {
                    ui.horizontal(|ui| {
                        let pos = ui.allocate_space(vec2(15., 15.)).1.center();
                        Icon::Folder.paint(ui, pos, 15., muted());
                        let label = match &row.path {
                            Some(path) => fs_search::tildify(path, home.as_deref()),
                            None => row.kind.label().to_owned(),
                        };
                        ui.label(label);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let (Kind::User, Some(path)) = (row.kind, &row.path) {
                                if Icon::X
                                    .button(ui, &format!("Stop looking in {}", path.display()))
                                    .clicked()
                                {
                                    remove = Some(path.clone());
                                }
                            } else {
                                ui.add_space(22.);
                            }
                            let color = if row.status.problem() { red() } else { muted() };
                            ui.label(RichText::new(row.status.text()).size(11.).color(color));
                        });
                    });
                }
                ui.add_space(4.);
                add = ui.link("+ Add folder").clicked();
            });
        if let Some(path) = remove {
            self.remove_search_folder(&path);
            self.workspace_ui.pages.locations = Some(self.search_locations());
        }
        let add_id = Id::new("add-search-folder");
        if add {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ui.ctx(), add_id, move || dialog.pick_folder());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ui.ctx(), add_id) {
            self.add_search_folders(&[dir]);
            self.workspace_ui.pages.locations = Some(self.search_locations());
        }
    }
}

fn wsm_is_collection(path: &Path) -> bool {
    crate::workspaces::is_collection_dir(path)
}

fn wsm_now() -> u64 {
    crate::workspaces::now_ms()
}
