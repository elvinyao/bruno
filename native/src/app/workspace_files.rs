//! B15b: the workspace's files. Export and Import as a ZIP, Delete (the
//! folder to the trash, after typing "delete"), the workspace's Docs on
//! its Overview, the workspace header's actions menu and Move into
//! Workspace for a collection opened from outside the workspace folder.
use super::workspace_ui::{DocsDraft, Home, WsDialog};
use super::*;
use crate::{
    workspaces::{self as wsm, Known},
    wsops,
};
use anyhow::bail;

/// A note of the Open collection modal about a dropped folder (Bruno's
/// Note with its action).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OpenNote {
    pub(super) text: String,
    /// A warning (red) rather than information.
    pub(super) danger: bool,
    /// "Open workspace": the dropped folder is a workspace.
    pub(super) workspace: Option<PathBuf>,
    /// B15c: a caution (Bruno's `warning` tone).
    pub(super) warning: bool,
    /// B15c: "Import it": an export file in the picked folder.
    pub(super) import_file: Option<PathBuf>,
    /// B15c: "Add to search locations": the folders of a found list.
    pub(super) add_folders: Vec<PathBuf>,
    /// B15c: the note stands over a list ("Open as workspace").
    pub(super) over_list: bool,
}

impl OpenNote {
    /// A Choose folder search's note (B15c).
    pub(super) fn from_search(note: &crate::foldersearch::Note) -> Self {
        use crate::foldersearch::Tone;
        Self {
            text: note.text.clone(),
            danger: note.tone == Tone::Danger,
            warning: note.tone == Tone::Warning,
            workspace: note.workspace.clone(),
            import_file: note.import_file.as_ref().map(|f| f.path.clone()),
            add_folders: Vec::new(),
            over_list: false,
        }
    }
}

/// What the note's buttons ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum NoteAction {
    OpenWorkspace(PathBuf),
    /// B15c: "Import it".
    Import(PathBuf),
    /// B15c: "Add to search locations".
    AddToSearch(Vec<PathBuf>),
    Dismiss,
}

/// Bruno's DropOverlay texts.
pub(super) const DROP_TITLE: &str = "Drop to open";
pub(super) const DROP_TEXT: &str = "Collection folders open in place. Files (.yml, .zip, Postman, Insomnia, OpenAPI, WSDL) go to Import, where you choose where the new collections go.";
/// Bruno's COLLECTION_FOLDER_HINT.
pub(super) const COLLECTION_FOLDER_HINT: &str =
    "A collection folder has a bruno.json or opencollection.yml at its top level.";

/// What dropping `paths` on the Open collection modal does (Bruno's
/// openDroppedItems, without its folder search): collection folders open;
/// a workspace folder or another folder gets a note; files go to Import.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Dropped {
    Open(Vec<PathBuf>),
    Note(OpenNote),
    Import(Vec<PathBuf>),
    Nothing,
}

pub(super) fn classify_drop(paths: &[PathBuf]) -> Dropped {
    let (folders, files): (Vec<&PathBuf>, Vec<&PathBuf>) = paths.iter().partition(|p| p.is_dir());
    if folders.is_empty() {
        return if files.is_empty() {
            Dropped::Nothing
        } else {
            Dropped::Import(files.into_iter().cloned().collect())
        };
    }
    let collections: Vec<PathBuf> = folders
        .iter()
        .filter(|f| wsm::is_collection_dir(f))
        .map(|f| (*f).clone())
        .collect();
    if !collections.is_empty() {
        return Dropped::Open(collections);
    }
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string())
    };
    if let [folder] = folders.as_slice() {
        if wsm::open(folder).is_ok() {
            return Dropped::Note(OpenNote {
                text: format!("{} is a Bruno workspace, not a collection.", name(folder)),
                danger: false,
                workspace: Some((*folder).clone()),
                ..note()
            });
        }
        return Dropped::Note(OpenNote {
            text: format!(
                "{} isn’t a Bruno collection. {COLLECTION_FOLDER_HINT}",
                name(folder)
            ),
            danger: true,
            workspace: None,
            ..note()
        });
    }
    Dropped::Note(OpenNote {
        text: format!(
            "None of the dropped folders is a Bruno collection. {COLLECTION_FOLDER_HINT}"
        ),
        danger: true,
        workspace: None,
        ..note()
    })
}

fn note() -> OpenNote {
    OpenNote {
        text: String::new(),
        danger: false,
        workspace: None,
        warning: false,
        import_file: None,
        add_folders: Vec::new(),
        over_list: false,
    }
}

/// The note under the modal's header; returns what its buttons asked.
pub(super) fn note_ui(ui: &mut Ui, note: &OpenNote) -> Option<NoteAction> {
    let mut action = None;
    let tone = if note.danger {
        red()
    } else if note.warning {
        Color32::from_rgb(0xd9, 0x77, 0x06)
    } else {
        accent()
    };
    Frame::new()
        .fill(tone.gamma_multiply(0.08))
        .stroke(Stroke::new(1_f32, tone.gamma_multiply(0.4)))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(Label::new(RichText::new(&note.text).size(12.)).wrap());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Icon::X.button(ui, "Dismiss").clicked() {
                        action = Some(NoteAction::Dismiss);
                    }
                    // Bruno's getNoteAction: one action, in this order.
                    if let Some(file) = &note.import_file {
                        if ui.link("Import it").clicked() {
                            action = Some(NoteAction::Import(file.clone()));
                        }
                    } else if let Some(ws) = &note.workspace {
                        let label = if note.over_list {
                            "Open as workspace"
                        } else {
                            "Open workspace"
                        };
                        if ui.button(label).clicked() {
                            action = Some(NoteAction::OpenWorkspace(ws.clone()));
                        }
                    } else if !note.add_folders.is_empty()
                        && ui.link("Add to search locations").clicked()
                    {
                        action = Some(NoteAction::AddToSearch(note.add_folders.clone()));
                    }
                });
            });
        });
    action
}

/// Bruno's DropOverlay over the modal.
pub(super) fn drop_overlay(ctx: &egui::Context, rect: Rect) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::new("open-collection-drop-overlay"),
    ));
    painter.rect_filled(rect, 8, bg().gamma_multiply(0.92));
    painter.rect_stroke(
        rect.shrink(4.),
        8,
        Stroke::new(2_f32, accent()),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center() - vec2(0., 14.),
        Align2::CENTER_CENTER,
        DROP_TITLE,
        bold(16.),
        ink(),
    );
    let galley = painter.layout(
        DROP_TEXT.to_owned(),
        FontId::proportional(12.),
        muted(),
        (rect.width() - 80.).max(120.),
    );
    let at = pos2(rect.center().x - galley.size().x / 2., rect.center().y + 6.);
    painter.galley(at, galley, muted());
}

/// Bruno's TypeToConfirmDeleteModal keyword.
pub(super) const CONFIRM_KEYWORD: &str = "delete";

/// Whether the typed text confirms a delete (case is ignored, as Bruno's
/// `toLowerCase() === 'delete'`).
pub(super) fn confirmed(typed: &str) -> bool {
    typed.to_lowercase() == CONFIRM_KEYWORD
}

/// Bruno's DeleteWorkspaceFolder warning.
pub(super) const DELETE_WARNING: &str = "The whole workspace folder will be moved to the trash, including every file in it and any collections stored inside it. Collections stored outside the folder are not affected.";

/// The DeleteCollection warning. Bruno deletes the files for good; the
/// native app moves the folder to the trash, and says so.
pub(super) const DELETE_COLLECTION_WARNING: &str =
    "The collection folder will be moved to the trash, with every file in it.";

/// Shown before moving a collection whose `.git` is a file.
pub(super) const GIT_LINK_WARNING: &str = "This collection's .git is a file (a Git worktree or submodule). It may point to its repository by a relative path, which the move breaks.";

/// The workspace header's actions (Bruno's CollectionHeader for the
/// workspace), in menu order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum WsAction {
    Overview,
    Rename,
    Reveal,
    Terminal,
    Export,
    Remove,
    Delete,
}

impl WsAction {
    pub(super) const ALL: [Self; 7] = [
        Self::Overview,
        Self::Rename,
        Self::Reveal,
        Self::Terminal,
        Self::Export,
        Self::Remove,
        Self::Delete,
    ];
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Overview => "Workspace Overview",
            Self::Rename => "Rename",
            Self::Reveal => crate::fsops::reveal_label(),
            Self::Terminal => "Open in Terminal",
            Self::Export => "Export",
            Self::Remove => "Remove",
            Self::Delete => "Delete",
        }
    }
}

/// How a delete ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Deleted {
    /// The folder is in the trash.
    Trashed,
    /// The workspace left the list, but its folder stayed (why).
    Kept(String),
}

impl App {
    /// Files or folders dropped on the Open collection modal. Returns
    /// whether the modal gave way.
    pub(super) fn modal_drop(&mut self, ctx: &egui::Context) -> bool {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        // B15c: dropped folders go through the Choose folder search, as
        // Bruno's openDroppedItems; files alone go to Import.
        let (folders, files): (Vec<PathBuf>, Vec<PathBuf>) =
            dropped.iter().cloned().partition(|p| p.is_dir());
        if !folders.is_empty() {
            self.start_folder_search(ctx, folders, files.len());
            return false;
        }
        match classify_drop(&dropped) {
            Dropped::Nothing => false,
            Dropped::Open(paths) => {
                self.workspace_ui.open_modal = false;
                self.workspace_ui.open_note = None;
                self.workspace_ui.home = None;
                self.request_open_several(ctx, paths);
                true
            }
            Dropped::Note(note) => {
                self.workspace_ui.open_page = super::workspace_ui::OpenPage::ChooseFolder;
                self.workspace_ui.open_note = Some(note);
                false
            }
            Dropped::Import(files) => {
                self.workspace_ui.open_modal = false;
                self.workspace_ui.open_note = None;
                self.workspace_ui.import_origin = Some(self.workspace.clone());
                self.transfer.import_files(&self.runtime, ctx, files);
                true
            }
        }
    }

    pub(super) fn note_action(&mut self, ctx: &egui::Context, action: NoteAction) {
        match action {
            NoteAction::OpenWorkspace(path) => {
                self.workspace_ui.open_note = None;
                match self.open_workspace(ctx, &path) {
                    Ok(()) => {
                        self.close_open_modal();
                        self.toasts.success("Workspace opened successfully");
                    }
                    Err(error) => self.toasts.error(error.to_string()),
                }
            }
            NoteAction::Import(file) => {
                self.workspace_ui.open_note = None;
                self.close_open_modal();
                self.workspace_ui.import_origin = Some(self.workspace.clone());
                self.transfer.import_files(&self.runtime, ctx, vec![file]);
            }
            NoteAction::AddToSearch(folders) => self.add_result_to_search(&folders),
            NoteAction::Dismiss => self.workspace_ui.open_note = None,
        }
    }

    /// Bruno's Export: the workspace folder as a ZIP where the user saves it.
    /// The dialog, the ZIP and its write run off the UI thread; the
    /// outcome arrives in [`App::picked`].
    pub(super) fn export_workspace(&mut self, ctx: &egui::Context, workspace: &Known) {
        let dialog = rfd::FileDialog::new()
            .set_title("Export Workspace")
            .set_file_name(wsops::export_file_name(workspace.display_name()))
            .add_filter("Zip Files", &["zip"]);
        let path = workspace.path.clone();
        crate::picker::open(ctx, Self::export_workspace_id(), move || {
            let target = dialog.save_file()?;
            Some(export_workspace_to(&path, &target).map_err(|e| format!("{e:#}")))
        });
    }

    pub(super) fn export_workspace_id() -> Id {
        Id::new("export-workspace")
    }

    /// Open Bruno's ImportWorkspace, with a file already chosen when the
    /// Import collection page handed a workspace ZIP over.
    pub(super) fn open_import_workspace(&mut self, file: Option<PathBuf>) {
        self.workspace_ui.dialog = Some(WsDialog::Import {
            file,
            location: self.prefs.app.general.default_location.clone(),
        });
    }

    /// Bruno's importWorkspaceAction: extract, list and switch to it, all
    /// at once (the dialog uses [`Self::start_import_workspace`]).
    #[cfg(test)]
    pub(super) fn import_workspace(
        &mut self,
        ctx: &egui::Context,
        file: &Path,
        location: &Path,
    ) -> Result<PathBuf> {
        let dir = read_and_import(file, location)?;
        self.finish_import_workspace(ctx, dir.clone());
        Ok(dir)
    }

    /// The Import dialog's import: the ZIP (up to 512 MiB) is read and
    /// extracted on a thread of its own, so the window keeps drawing;
    /// [`Self::poll_import_workspace`] picks the result up.
    pub(super) fn start_import_workspace(&mut self, file: PathBuf, location: PathBuf) {
        if self.workspace_ui.importing.is_some() {
            return;
        }
        self.workspace_ui.importing = Some(std::thread::spawn(move || {
            read_and_import(&file, &location)
        }));
    }

    /// The background import's result once it is done: `None` while it
    /// runs (or none was started).
    pub(super) fn poll_import_workspace(&mut self, ctx: &egui::Context) -> Option<Result<PathBuf>> {
        if !self
            .workspace_ui
            .importing
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            return None;
        }
        let job = self.workspace_ui.importing.take()?;
        let result = job
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("The import stopped unexpectedly")));
        if let Ok(dir) = &result {
            self.finish_import_workspace(ctx, dir.clone());
        }
        Some(result)
    }

    fn finish_import_workspace(&mut self, ctx: &egui::Context, dir: PathBuf) {
        self.prefs.workspaces.add(&dir);
        self.workspace_ui.known = None;
        self.switch_workspace(ctx, dir);
    }

    /// The open collections of every workspace inside `folder`, by
    /// workspace: `None` for the active one, else the parked index.
    fn collections_inside(&mut self, folder: &Path) -> Vec<(Option<usize>, PathBuf)> {
        let mut found: Vec<(Option<usize>, PathBuf)> = self
            .collections
            .iter()
            .filter(|o| wsops::inside(folder, &o.root))
            .map(|o| (None, o.root.clone()))
            .collect();
        for (i, (_, set)) in self.parked_workspaces.iter().enumerate() {
            found.extend(
                set.collections()
                    .filter(|root| wsops::inside(folder, root))
                    .map(|root| (Some(i), root.to_owned())),
            );
        }
        found
    }

    /// The first of `found` (as [`Self::collections_inside`] lists them)
    /// with unsaved work in the workspace that has it open, and that
    /// workspace's name (`None` for the active one).
    fn unsaved_among(
        &mut self,
        found: &[(Option<usize>, PathBuf)],
    ) -> Option<(PathBuf, Option<String>)> {
        for (owner, root) in found {
            let dirty = match owner {
                None => self.drafts_of(root).count() > 0,
                Some(i) => {
                    let root = root.clone();
                    self.with_workspace(*i, move |app| app.drafts_of(&root).count() > 0)
                }
            };
            if dirty {
                let name = owner.map(|i| {
                    let path = self.parked_workspaces[i].0.clone();
                    self.known_workspaces()
                        .into_iter()
                        .find(|k| k.path == path)
                        .map(|k| k.display_name().to_owned())
                        .unwrap_or_else(|| path.display().to_string())
                });
                return Some((root.clone(), name));
            }
        }
        None
    }

    /// Refuse while any of `found` has unsaved work, saying where.
    fn refuse_unsaved(&mut self, found: &[(Option<usize>, PathBuf)], what: &str) -> Result<()> {
        match self.unsaved_among(found) {
            None => Ok(()),
            Some((root, None)) => bail!(
                "{what} has unsaved changes: {}. Save or discard them first.",
                root.display()
            ),
            Some((root, Some(workspace))) => bail!(
                "{what} has unsaved changes in the workspace \"{workspace}\": {}. Switch there and save or discard them first.",
                root.display()
            ),
        }
    }

    /// Close each of `found` in the workspace that has it open.
    fn close_everywhere(&mut self, found: Vec<(Option<usize>, PathBuf)>) {
        for (owner, root) in found {
            match owner {
                None => self.remove_now(&root),
                Some(i) => self.with_workspace(i, move |app| {
                    app.remove_now(&root);
                    app.store();
                }),
            }
        }
    }

    /// Close each of `found` in the parked workspace that has it open, as
    /// a folder that is not there any more (Bruno leaves the other
    /// workspaces' workspace.yml as it is: there the old path then shows as
    /// missing). The workspace's file is not written.
    fn close_as_missing(&mut self, found: Vec<(Option<usize>, PathBuf)>) {
        for (owner, root) in found {
            let Some(i) = owner else { continue };
            self.with_workspace(i, move |app| {
                // What the list is once it is closed, marked as synced
                // first: the close's own sync then writes nothing.
                let mut after: Vec<PathBuf> = app
                    .collections
                    .iter()
                    .map(|o| o.root.clone())
                    .filter(|r| *r != root)
                    .collect();
                if !app.missing.contains(&root) {
                    app.missing.push(root.clone());
                }
                for path in &app.missing {
                    if !after.contains(path) {
                        after.push(path.clone());
                    }
                }
                app.workspace_ui.synced.insert(app.workspace.clone(), after);
                app.remove_now(&root);
            });
        }
    }

    /// Bruno's closeWorkspaceAction with deleteFiles: the workspace leaves
    /// the list, the collections inside its folder close in every
    /// workspace and the folder goes to the trash. Nothing happens while
    /// any of them has unsaved work or the folder cannot go to the trash
    /// (never deleted for good).
    pub(super) fn delete_workspace(&mut self, ctx: &egui::Context, path: &Path) -> Result<Deleted> {
        let home = directories::BaseDirs::new().map(|d| d.home_dir().to_owned());
        let real = wsops::delete_check(
            path,
            &self.prefs.workspaces.last_opened_workspaces,
            &self.default_workspace,
            home.as_deref(),
        )?;
        if self.workspace_drafts(path) {
            bail!("The workspace has unsaved changes. Save or discard them first.");
        }
        let inner = self.collections_inside(&real);
        self.refuse_unsaved(&inner, "A collection inside the folder")?;
        wsops::trash_check(&real).context("The workspace's folder can't be moved to the trash")?;
        self.close_workspace_now(ctx, path)?;
        // The collections stored inside the folder go from the others too.
        let inner = self.collections_inside(&real);
        self.close_everywhere(inner);
        self.store();
        Ok(match wsops::move_to_trash(&real) {
            Ok(_) => Deleted::Trashed,
            Err(error) => Deleted::Kept(format!("{error:#}")),
        })
    }

    /// Bruno's DeleteCollection: the collection closes in every workspace
    /// that has it open, leaves the workspace and Recents, and its folder
    /// goes to the trash (Bruno deletes it for good). Refused while it has
    /// unsaved work in any workspace or cannot go to the trash; when the
    /// move to the trash still fails the collection opens again.
    /// Delete a collection and wait for its folder to reach the trash.
    #[cfg(test)]
    pub(super) fn delete_collection(&mut self, ctx: &egui::Context, root: &Path) -> Result<()> {
        let job = self.start_delete_collection(root)?;
        let result = job
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("The delete stopped unexpectedly")));
        self.finish_delete_collection(ctx, root, result)
    }

    /// The checks, the closing in every workspace, then the move to the
    /// trash off the UI thread (Bruno's "Deleting...", SH-138).
    pub(super) fn start_delete_collection(
        &mut self,
        root: &Path,
    ) -> Result<std::thread::JoinHandle<Result<()>>> {
        let home = directories::BaseDirs::new().map(|d| d.home_dir().to_owned());
        wsops::collection_delete_check(
            root,
            &self.workspace,
            &self.default_workspace,
            home.as_deref(),
            &self.prefs.workspaces.last_opened_workspaces,
        )?;
        if self.collection_index(root).is_none() {
            bail!("Collection or workspace not found");
        }
        let open = self.collections_inside(root);
        self.refuse_unsaved(&open, "The collection")?;
        wsops::trash_check(root)
            .context("The collection's folder couldn't be moved to the trash")?;
        let trash = wsops::trash_location()?;
        self.close_everywhere(open);
        let folder = root.to_owned();
        Ok(std::thread::spawn(move || {
            wsops::move_to_trash_at(&folder, &trash).map(|_| ())
        }))
    }

    /// After the move: forget it, or open it again where it was.
    pub(super) fn finish_delete_collection(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        result: Result<()>,
    ) -> Result<()> {
        match result {
            Ok(()) => {
                if wsm::forget(&mut self.prefs.recent_collections, &[root.to_owned()]) {
                    let _ = self.prefs.save();
                }
                self.sync_workspace_file();
                Ok(())
            }
            Err(error) => {
                self.open_collection(ctx, root.to_owned(), None);
                Err(error.context("The collection's folder couldn't be moved to the trash"))
            }
        }
    }

    /// Finish a collection's delete once its job ended, every frame (the
    /// error page's too), whether or not its dialog is drawn: quit and
    /// other work wait for it. The outcome waits for the dialog, or shows
    /// as a toast when the dialog is gone.
    pub(super) fn poll_delete_collection(&mut self, ctx: &egui::Context) {
        let done = self
            .workspace_ui
            .deleting
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished());
        if !done {
            if self.workspace_ui.deleting.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            return;
        }
        let Some((root, job)) = self.workspace_ui.deleting.take() else {
            return;
        };
        let result = job
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("The delete stopped unexpectedly")));
        let result = self.finish_delete_collection(ctx, &root, result);
        let shown = matches!(
            &self.workspace_ui.dialog,
            Some(WsDialog::DeleteCollection { root: r, .. }) if *r == root
        );
        if shown {
            self.workspace_ui.deleted = Some((root, result));
        } else if let Err(error) = result {
            self.toasts.error(format!("{error:#}"));
        }
    }

    /// Bruno's "Move into Workspace" from a collection's menu.
    pub(super) fn request_move(&mut self, root: PathBuf) {
        let Some(i) = self.collection_index(&root) else {
            return;
        };
        if !wsops::is_external(&self.workspace, &root) {
            self.toasts
                .error("Collection is already inside the workspace");
            return;
        }
        self.workspace_ui.dialog = Some(WsDialog::Move {
            name: self.collection_title(i),
            root,
        });
    }

    /// Bruno's moveCollectionToWorkspace: the collection closes (its
    /// drafts in this workspace are gone, saved or discarded by the
    /// caller), its folder moves into the workspace's collections folder
    /// and opens from there; the next sync puts the new path in
    /// workspace.yml and takes the old one off. Other workspaces that have
    /// it open close it after the move (their workspace.yml untouched, the
    /// old path shown as missing), and while one of them has unsaved work
    /// in it nothing happens. When the move fails the collection opens
    /// where it was.
    pub(super) fn move_into_workspace(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
    ) -> Result<PathBuf> {
        let ws = self.workspace.clone();
        if !wsops::is_external(&ws, root) {
            bail!("Collection is already inside the workspace");
        }
        if self.default_active() {
            wsm::ensure_default(&ws, &[])?;
        }
        if !wsm::has_file(&ws) {
            bail!("No active workspace found");
        }
        if !root.is_dir() {
            bail!("Collection: {} does not exist", root.display());
        }
        let elsewhere: Vec<(Option<usize>, PathBuf)> = self
            .collections_inside(root)
            .into_iter()
            .filter(|(owner, _)| owner.is_some())
            .collect();
        self.refuse_unsaved(&elsewhere, "The collection")?;
        self.remove_now(root);
        match wsops::move_collection(&ws, root) {
            Ok(new) => {
                self.close_as_missing(elsewhere);
                wsops::move_recent(&mut self.prefs.recent_collections, root, &new);
                self.open_collection(ctx, new.clone(), None);
                self.sync_workspace_file();
                Ok(new)
            }
            Err(error) => {
                self.open_collection(ctx, root.to_owned(), None);
                Err(error)
            }
        }
    }

    /// Save every draft of the collection at `root`, as ConfirmMoveDrafts'
    /// "Save All and Move" does; an error says what is in the way.
    fn save_before_move(&mut self, root: &Path) -> Result<()> {
        let drafts = self.drafts_of(root);
        if !drafts.transient.is_empty() {
            bail!("Please save or discard transient requests first");
        }
        if !drafts.unsaveable.is_empty() {
            bail!("Save or discard the remaining changes on their own pages first");
        }
        if self.in_collection(root, App::save_collection_drafts) != Some(true) {
            bail!("Failed to save requests!");
        }
        Ok(())
    }

    fn finish_move(&mut self, ctx: &egui::Context, root: &Path) -> bool {
        match self.move_into_workspace(ctx, root) {
            Ok(_) => {
                self.toasts.success("Collection moved into workspace");
                true
            }
            Err(error) => {
                self.toasts.error(format!("{error:#}"));
                false
            }
        }
    }

    /// Save the workspace's docs being edited (Bruno's saveWorkspaceDocs).
    pub(super) fn save_workspace_docs(&mut self) -> Result<()> {
        let Some(draft) = self.workspace_ui.docs.clone() else {
            return Ok(());
        };
        wsops::set_docs(&draft.workspace, &draft.text)?;
        self.workspace_ui.docs = None;
        self.workspace_ui.overview = None;
        Ok(())
    }

    /// A workspace header action.
    pub(super) fn workspace_action(&mut self, ctx: &egui::Context, action: WsAction) {
        let workspace = self.active_workspace();
        match action {
            WsAction::Overview => self.workspace_ui.home = Some(Home::Overview),
            WsAction::Rename => {
                let name = workspace.name.clone().unwrap_or_default();
                self.workspace_ui.dialog = Some(WsDialog::Rename {
                    path: workspace.path.clone(),
                    old: name.clone(),
                    name,
                    touched: false,
                });
            }
            WsAction::Reveal => {
                if crate::fsops::reveal(&workspace.path).is_err() {
                    self.toasts.error("Error opening the folder");
                }
            }
            WsAction::Terminal => self.open_in_terminal(&workspace.path),
            WsAction::Export => self.export_workspace(ctx, &workspace),
            WsAction::Remove if workspace.default => {
                self.toasts.error("Cannot remove the default workspace")
            }
            WsAction::Remove => self.workspace_ui.dialog = Some(WsDialog::Remove(workspace)),
            WsAction::Delete if workspace.default => {
                self.toasts.error("Cannot delete the default workspace")
            }
            WsAction::Delete if !wsops::TRASH_AVAILABLE => self.toasts.error(wsops::NO_TRASH_HINT),
            WsAction::Delete => {
                self.workspace_ui.dialog = Some(WsDialog::Delete {
                    workspace,
                    typed: String::new(),
                })
            }
        }
        let _ = ctx;
    }

    /// The workspace header's "⋯" menu, for a workspace other than the
    /// default one (Bruno shows it then only).
    pub(super) fn workspace_actions_menu(&mut self, ui: &mut Ui) {
        if self.default_active() {
            return;
        }
        let more = Icon::Dots.button(ui, "Workspace actions");
        let mut chosen = None;
        Popup::menu(&more).width(190.).show(|ui| {
            for action in WsAction::ALL {
                let text = if action == WsAction::Delete {
                    RichText::new(action.label()).color(red())
                } else {
                    RichText::new(action.label())
                };
                let enabled = action != WsAction::Delete || wsops::TRASH_AVAILABLE;
                let button = ui.add_enabled(enabled, Button::new(text));
                if button.clicked() {
                    chosen = Some(action);
                }
                button.on_disabled_hover_text(wsops::NO_TRASH_HINT);
            }
        });
        if let Some(action) = chosen {
            let ctx = ui.ctx().clone();
            self.workspace_action(&ctx, action);
        }
    }

    /// Bruno's WorkspaceOverview: the main column, with WorkspaceDocs
    /// beside it (below it when the window is narrow).
    pub(super) fn workspace_overview(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        if width < 720. {
            self.workspace_overview_main(ui);
            ui.add_space(16.);
            self.workspace_docs_panel(ui);
            return;
        }
        let docs = (width * 0.36).clamp(260., 440.);
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width - docs - 20., height),
                Layout::top_down(Align::Min),
                |ui| self.workspace_overview_main(ui),
            );
            ui.add_space(8.);
            ui.separator();
            ui.allocate_ui_with_layout(vec2(docs, height), Layout::top_down(Align::Min), |ui| {
                self.workspace_docs_panel(ui)
            });
        });
    }

    /// Bruno's WorkspaceDocs.
    pub(super) fn workspace_docs_panel(&mut self, ui: &mut Ui) {
        let ws = self.workspace.clone();
        // A draft belongs to its workspace (Bruno remounts on a switch).
        if self
            .workspace_ui
            .docs
            .as_ref()
            .is_some_and(|d| d.workspace != ws)
        {
            self.workspace_ui.docs = None;
        }
        let saved = self.workspace_docs();
        let editing = self.workspace_ui.docs.is_some();
        let has_docs = !saved.trim().is_empty();
        let mut start = false;
        let mut discard = false;
        let mut save = false;
        ui.horizontal(|ui| {
            let pos = ui.allocate_space(vec2(16., 16.)).1.center();
            crate::theme::Glyph::File.paint_in(ui, pos, 14., muted());
            ui.label(RichText::new("Documentation").font(bold(13.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if editing {
                    discard = Icon::X.button(ui, "Discard changes").clicked();
                } else if has_docs {
                    let pencil = ui
                        .add(Button::new(RichText::new("✎").color(muted())).frame(false))
                        .on_hover_text("Edit");
                    start = pencil.clicked();
                }
            });
        });
        ui.add_space(8.);
        if let Some(draft) = self.workspace_ui.docs.as_mut() {
            let mut on = true;
            ScrollArea::vertical()
                .id_salt("workspace-docs-editor")
                .max_height((ui.available_height() - 40.).max(120.))
                .show(ui, |ui| {
                    crate::editor::docs_editor(ui, &mut draft.text, &mut on)
                });
            ui.add_space(6.);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                save = super::workspace_ui::primary(ui, "Save").clicked();
            });
        } else if has_docs {
            let mut text = saved.clone();
            let mut on = false;
            ScrollArea::vertical()
                .id_salt("workspace-docs-view")
                .show(ui, |ui| crate::editor::docs_editor(ui, &mut text, &mut on));
            start |= on;
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(20.);
                let pos = ui.allocate_space(vec2(54., 54.)).1.center();
                crate::theme::Glyph::File.paint_in(ui, pos, 48., muted());
                ui.add_space(6.);
                ui.label("Add documentation to help your team work smoothly.");
                ui.label(RichText::new("You can include:").size(12.).color(muted()));
                for item in [
                    "Project overview",
                    "Setup instructions",
                    "Key workflows",
                    "Resources & FAQs",
                ] {
                    ui.label(RichText::new(format!("• {item}")).size(12.).color(muted()));
                }
                ui.add_space(8.);
                start |= ui.button("+ Add Documentation").clicked();
            });
        }
        if start {
            self.workspace_ui.docs = Some(DocsDraft {
                workspace: ws,
                text: saved,
            });
        } else if discard {
            self.workspace_ui.docs = None;
        } else if save {
            match self.save_workspace_docs() {
                Ok(()) => self.toasts.success("Documentation saved successfully"),
                Err(_) => self.toasts.error("Failed to save documentation"),
            }
        }
    }

    /// The dialogs of this module, called from the workspace dialogs.
    /// Returns whether the dialog closes.
    pub(super) fn files_dialog(&mut self, ctx: &egui::Context, dialog: &mut WsDialog) -> bool {
        match dialog {
            WsDialog::Import { file, location } => self.import_dialog(ctx, file, location),
            WsDialog::Delete { workspace, typed } => {
                let workspace = workspace.clone();
                match type_to_confirm(
                    ctx,
                    "delete-workspace-modal",
                    "Delete Workspace",
                    workspace.display_name(),
                    &workspace.path.display().to_string(),
                    DELETE_WARNING,
                    typed,
                ) {
                    None => false,
                    Some(false) => true,
                    Some(true) => {
                        let name = workspace.display_name().to_owned();
                        match self.delete_workspace(ctx, &workspace.path) {
                            Ok(Deleted::Trashed) => self
                                .toasts
                                .success(format!("Moved \"{name}\" workspace to the trash")),
                            Ok(Deleted::Kept(why)) => self.toasts.error(format!(
                                "Removed \"{name}\", but its folder couldn't be moved to the trash\n{why}"
                            )),
                            Err(error) => {
                                self.toasts.error(format!("{error:#}"));
                                return false;
                            }
                        }
                        true
                    }
                }
            }
            WsDialog::DeleteCollection { root, name, typed } => {
                let (root, name) = (root.clone(), name.clone());
                self.poll_delete_collection(ctx);
                if let Some((_, result)) = self.workspace_ui.deleted.take() {
                    return match result {
                        Ok(()) => {
                            self.toasts
                                .success(format!("Deleted \"{name}\" collection"));
                            true
                        }
                        Err(error) => {
                            self.toasts.error(format!("{error:#}"));
                            false
                        }
                    };
                }
                let busy = self.workspace_ui.deleting.is_some();
                match type_to_confirm_busy(
                    ctx,
                    "delete-collection-modal",
                    "Delete Collection",
                    &name,
                    &root.display().to_string(),
                    DELETE_COLLECTION_WARNING,
                    typed,
                    busy,
                ) {
                    None => false,
                    Some(false) => true,
                    Some(true) => {
                        match self.start_delete_collection(&root) {
                            Ok(job) => self.workspace_ui.deleting = Some((root, job)),
                            Err(error) => self.toasts.error(format!("{error:#}")),
                        }
                        false
                    }
                }
            }
            WsDialog::Move { root, name } => {
                let (root, name) = (root.clone(), name.clone());
                self.move_dialog(ctx, &root, &name)
            }
            _ => true,
        }
    }

    fn import_dialog(
        &mut self,
        ctx: &egui::Context,
        file: &mut Option<PathBuf>,
        location: &mut String,
    ) -> bool {
        let mut close = false;
        let mut submit = false;
        let mut browse = false;
        let mut choose = false;
        match self.poll_import_workspace(ctx) {
            Some(Ok(_)) => {
                self.toasts.success("Workspace imported successfully!");
                return true;
            }
            Some(Err(error)) => self
                .toasts
                .error(format!("Failed to import workspace\n{error:#}")),
            None => {}
        }
        let busy = self.workspace_ui.importing.is_some();
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        // A file dropped on the window while the dialog is up.
        let (dropped, hovering) = ctx.input(|i| {
            (
                i.raw.dropped_files.iter().find_map(|f| f.path.clone()),
                !i.raw.hovered_files.is_empty(),
            )
        });
        if let Some(path) = dropped {
            if is_zip_path(&path) {
                *file = Some(path);
            } else {
                self.toasts.error("Please select a valid zip file");
            }
        }
        let modal = Modal::new(Id::new("import-workspace")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Import Workspace").size(15.).strong());
            ui.add_space(10.);
            ui.label(RichText::new("Workspace File").strong());
            ui.add_space(4.);
            match file.clone() {
                Some(path) => {
                    Frame::new()
                        .fill(lift())
                        .corner_radius(6)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let pos = ui.allocate_space(vec2(18., 18.)).1.center();
                                Icon::Box.paint(ui, pos, 16., muted());
                                ui.label(
                                    path.file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .into_owned(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.link("Remove").clicked() {
                                        *file = None;
                                    }
                                });
                            });
                        });
                }
                None => {
                    let stroke = if hovering { accent() } else { edge() };
                    Frame::new()
                        .stroke(Stroke::new(1.5_f32, stroke))
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(16, 18))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                let pos = ui.allocate_space(vec2(28., 28.)).1.center();
                                Icon::Box.paint(ui, pos, 26., muted());
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.;
                                    ui.label("Drop workspace zip file here or ");
                                    choose = ui.link("choose a file").clicked();
                                });
                                ui.label(
                                    RichText::new("Supports exported Bruno workspace zip files")
                                        .size(11.)
                                        .color(muted()),
                                );
                            });
                        });
                }
            }
            ui.add_space(12.);
            ui.label(RichText::new("Extract Location").strong()).on_hover_text(
                "Choose the location where you want to extract this workspace.\n\nThe workspace folder will be created at this location.",
            );
            let mut shown = location.clone();
            if ui
                .add(
                    TextEdit::singleline(&mut shown)
                        .interactive(false)
                        .desired_width(f32::INFINITY),
                )
                .clicked()
            {
                browse = true;
            }
            if location.is_empty() {
                ui.colored_label(red(), "location is required");
            }
            browse |= ui.link("Browse").clicked();
            ui.add_space(12.);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = file.is_some() && !location.is_empty() && !busy;
                    let label = if busy { "Importing…" } else { "Import" };
                    if ui
                        .add_enabled(
                            ready,
                            Button::new(RichText::new(label).color(on_accent()).strong())
                                .fill(accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(4),
                        )
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.add_enabled(!busy, Button::new("Cancel")).clicked() {
                        close = true;
                    }
                });
            });
        });
        if modal.should_close() && !busy {
            close = true;
        }
        let (choose_id, browse_id) = (
            Id::new("import-workspace-zip"),
            Id::new("import-workspace-location"),
        );
        if choose {
            let dialog = rfd::FileDialog::new().add_filter("Zip Files", &["zip"]);
            crate::picker::open(ctx, choose_id, move || dialog.pick_file());
        }
        if let Some(path) = crate::picker::answer::<PathBuf>(ctx, choose_id) {
            if is_zip_path(&path) {
                *file = Some(path);
            } else {
                self.toasts.error("Please select a valid zip file");
            }
        }
        if browse {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ctx, browse_id, move || dialog.pick_folder());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, browse_id) {
            *location = dir.to_string_lossy().into_owned();
        }
        if submit {
            if let Some(path) = file.clone() {
                self.start_import_workspace(path, PathBuf::from(location.as_str()));
                ctx.request_repaint();
            }
        }
        close && self.workspace_ui.importing.is_none()
    }

    fn move_dialog(&mut self, ctx: &egui::Context, root: &Path, name: &str) -> bool {
        if self.collection_index(root).is_none() {
            return true;
        }
        let drafts = self.drafts_of(root);
        let git_link = wsops::git_is_link(root);
        let destination = wsops::collections_dir(&self.workspace);
        let ws_name = self.active_workspace().display_name().to_owned();
        let mut close = false;
        let mut go = false;
        let mut save = false;
        let mut save_one: Option<u64> = None;
        let modal = Modal::new(Id::new("move-to-workspace")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Move into Workspace").size(15.).strong());
            ui.add_space(10.);
            if drafts.count() == 0 {
                ui.label(format!(
                    "This will move the following collection's files into {ws_name} workspace."
                ));
                ui.add_space(8.);
                card(ui, None, name, &root.display().to_string());
                ui.add_space(6.);
                card(ui, Some("Destination"), "", &destination.display().to_string());
                ui.add_space(8.);
                ui.label(
                    RichText::new(
                        "The collection reloads from its new location, so any open request tabs will close.",
                    )
                    .size(12.)
                    .color(muted()),
                );
                if git_link {
                    ui.add_space(6.);
                    ui.colored_label(red(), GIT_LINK_WARNING);
                }
                ui.add_space(12.);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    go = super::workspace_ui::primary(ui, "Move").clicked();
                    close = ui.button("Cancel").clicked();
                });
                return;
            }
            crate::theme::hold_on(ui, 26., accent());
            ui.add_space(6.);
            let saved: Vec<String> = drafts
                .requests
                .iter()
                .map(|(_, n)| n.clone())
                .chain(drafts.sockets.iter().cloned())
                .chain(drafts.examples.iter().cloned())
                .collect();
            let total = saved.len() + drafts.transient.len();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("You have unsaved changes in ");
                ui.label(RichText::new(total.to_string()).strong());
                ui.label(format!(" {}.", if total == 1 { "request" } else { "requests" }));
            });
            if !saved.is_empty() {
                ui.add_space(6.);
                ui.label(
                    RichText::new(format!(
                        "Saved {} ({})",
                        if saved.len() == 1 { "Request" } else { "Requests" },
                        saved.len()
                    ))
                    .strong(),
                );
                for item in saved.iter().take(5) {
                    ui.label(RichText::new(format!("• {item}")).size(11.));
                }
                if saved.len() > 5 {
                    let more = saved.len() - 5;
                    ui.label(
                        RichText::new(format!(
                            "...{more} additional {} not shown",
                            if more == 1 { "request" } else { "requests" }
                        ))
                        .size(11.),
                    );
                }
            }
            if !drafts.transient.is_empty() {
                ui.add_space(6.);
                ui.label(
                    RichText::new(format!(
                        "Transient {} ({})",
                        if drafts.transient.len() == 1 { "Request" } else { "Requests" },
                        drafts.transient.len()
                    ))
                    .strong(),
                );
                ui.label(
                    RichText::new(
                        "These requests need to be saved individually before moving the collection.",
                    )
                    .size(11.)
                    .color(muted()),
                );
                for (id, title) in &drafts.transient {
                    ui.horizontal(|ui| {
                        ui.label(title);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Save").clicked() {
                                save_one = Some(*id);
                            }
                        });
                    });
                }
            }
            for other in &drafts.unsaveable {
                ui.label(RichText::new(format!("Also unsaved: {other}")).size(11.).color(muted()));
            }
            if git_link {
                ui.add_space(6.);
                ui.colored_label(red(), GIT_LINK_WARNING);
            }
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new(
                            RichText::new("Discard All and Move").color(on_accent()).strong(),
                        )
                        .fill(red())
                        .stroke(Stroke::NONE)
                        .corner_radius(4),
                    )
                    .clicked()
                {
                    go = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if saved.len() > 1 {
                        "Save All and Move"
                    } else {
                        "Save and Move"
                    };
                    let blocked = !drafts.transient.is_empty();
                    let button = ui.add_enabled(
                        !blocked,
                        Button::new(RichText::new(label).color(on_accent()).strong())
                            .fill(accent())
                            .stroke(Stroke::NONE)
                            .corner_radius(4),
                    );
                    if blocked {
                        button.clone().on_disabled_hover_text(
                            "Please save or discard transient requests first",
                        );
                    }
                    save = button.clicked();
                    close = ui.button("Cancel").clicked();
                });
            });
        });
        if modal.should_close() && drafts.count() == 0 {
            close = true;
        }
        if let Some(id) = save_one {
            // Where it goes is asked off the UI thread; the dialog stays.
            self.in_collection(root, |app| {
                app.save_untitled(ctx, vec![id], untitled_save::Then::Draft, false)
            });
        }
        if save {
            match self.save_before_move(root) {
                Ok(()) => go = true,
                Err(error) => self.toasts.error(format!("{error:#}")),
            }
        }
        if go {
            self.finish_move(ctx, root);
            return true;
        }
        close
    }
}

/// Read a workspace ZIP and extract it into `location` (no app state:
/// runs on the import's own thread).
fn read_and_import(file: &Path, location: &Path) -> Result<PathBuf> {
    let meta = std::fs::metadata(file).context("Zip file does not exist")?;
    if meta.len() > crate::transfer::zip::MAX_EXPANDED {
        bail!("The file is too large to import");
    }
    let bytes = std::fs::read(file)?;
    wsops::import(&bytes, location, wsm::now_ms())
}

fn is_zip_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// A name and path card, as Bruno's dialogs show the item.
fn card(ui: &mut Ui, label: Option<&str>, name: &str, path: &str) {
    Frame::new()
        .fill(lift())
        .corner_radius(6)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(label) = label {
                ui.label(RichText::new(label).size(11.).color(muted()));
            }
            if !name.is_empty() {
                ui.label(RichText::new(name).strong());
            }
            ui.label(RichText::new(path).size(11.).color(muted()));
        });
}

/// Bruno's TypeToConfirmDeleteModal: `Some(true)` once "delete" is typed
/// and Delete pressed, `Some(false)` on Cancel or Escape.
pub(super) fn type_to_confirm(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    name: &str,
    path: &str,
    warning: &str,
    typed: &mut String,
) -> Option<bool> {
    type_to_confirm_busy(ctx, id, title, name, path, warning, typed, false)
}

/// [`type_to_confirm`] whose delete may be running: then its button reads
/// "Deleting..." and neither button nor Escape answers (Bruno's
/// TypeToConfirmDeleteModal `isDeleting`).
#[allow(clippy::too_many_arguments)]
pub(super) fn type_to_confirm_busy(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    name: &str,
    path: &str,
    warning: &str,
    typed: &mut String,
    busy: bool,
) -> Option<bool> {
    let mut answer = None;
    let modal = Modal::new(Id::new(id)).show(ctx, |ui| {
        ui.set_width(420.);
        ui.label(RichText::new(title).size(15.).strong());
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.label("Are you sure you want to delete ");
            ui.label(RichText::new(format!("\"{name}\"")).strong());
            ui.label("? It goes to the trash.");
        });
        ui.add_space(8.);
        card(ui, None, name, path);
        ui.add_space(8.);
        ui.label(RichText::new(warning).color(red()).size(12.));
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.label("Type ");
            ui.label(RichText::new(CONFIRM_KEYWORD).strong().monospace());
            ui.label(" to confirm");
        });
        let input = ui.add(
            TextEdit::singleline(typed)
                .id(Id::new(id).with("confirm-input"))
                .hint_text(CONFIRM_KEYWORD)
                .desired_width(f32::INFINITY),
        );
        if ui.memory(|m| m.focused().is_none()) && typed.is_empty() {
            input.request_focus();
        }
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(12.);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let ok = confirmed(typed) && !busy;
            let label = if busy { "Deleting..." } else { "Delete" };
            if ui
                .add_enabled(
                    ok,
                    Button::new(RichText::new(label).color(on_accent()).strong())
                        .fill(red())
                        .stroke(Stroke::NONE)
                        .corner_radius(4),
                )
                .clicked()
                || (enter && ok)
            {
                answer = Some(true);
            }
            if ui.add_enabled(!busy, Button::new("Cancel")).clicked() {
                answer = Some(false);
            }
        });
    });
    if answer.is_none() && modal.should_close() && !busy {
        answer = Some(false);
    }
    answer
}

/// Bruno's Export: the workspace folder as a ZIP at `target`.
pub(super) fn export_workspace_to(workspace: &Path, target: &Path) -> Result<()> {
    let bytes = wsops::export(workspace)?;
    crate::fsops::export(target, &bytes)
}
