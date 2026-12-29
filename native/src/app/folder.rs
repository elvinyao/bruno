//! Bruno's Folder Settings tab: the headers, scripts, tests, variables,
//! authentication, docs and tags of one folder, saved to its folder.bru or
//! folder.yml. Requests in the folder use them at send time.
use super::*;
use crate::folderconfig::{self, Ancestor, AuthSource, FolderTab, Inherited, FOLDER_TABS};
use bruno_files::FolderSettings;

pub(super) struct FolderPage {
    pub(super) dir: PathBuf,
    doc: Option<FolderSettings>,
    error: Option<String>,
    pub(super) tab: FolderTab,
    /// The Script tab shows Post Response.
    post: bool,
    /// The headers as Bulk Edit text, while in bulk mode.
    bulk: Option<crate::editor::bulk::Bulk>,
    editing_docs: bool,
    oauth: crate::oauth2::Panel,
    /// Where an inheriting folder takes its authentication from; read again
    /// after each rescan.
    inherited: Option<Inherited>,
    /// Bruno's ConfirmFolderClose: what to do once the unsaved changes
    /// are saved or dropped.
    leave: Option<Leave>,
    /// Plain Vars rows a sensitive field sends (B20).
    warned: Vec<String>,
}

/// Leaving a folder's settings with unsaved changes.
#[derive(Clone)]
enum Leave {
    Close,
    Open(PathBuf, Option<FolderTab>),
}

enum LeaveChoice {
    Save,
    DontSave,
    Cancel,
}

impl FolderPage {
    /// Whether ConfirmFolderClose is up.
    pub(super) fn leave_open(&self) -> bool {
        self.leave.is_some()
    }

    pub(super) fn new(dir: PathBuf, tab: FolderTab) -> Self {
        Self {
            dir,
            doc: None,
            error: None,
            tab,
            post: false,
            bulk: None,
            editing_docs: false,
            oauth: Default::default(),
            inherited: None,
            leave: None,
            warned: Vec::new(),
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(FolderSettings::is_dirty)
    }

    /// Save All and Remove: write the draft without the page.
    pub(super) fn save_draft(&mut self) -> bool {
        let Some(doc) = &mut self.doc else {
            return true;
        };
        match doc.save() {
            Ok(()) => {
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(format!("Save failed — {error}"));
                false
            }
        }
    }

    /// Load the folder's settings and change its docs, as typing would.
    #[cfg(test)]
    pub(super) fn draft_docs(&mut self, root: &Path, docs: &str) {
        self.load(root);
        if let Some(doc) = &mut self.doc {
            doc.scope_mut().docs = docs.into();
        }
    }

    /// Change the variables of the draft for a save off the UI thread
    /// (B20): the edited draft's copy to save, or None when the page has
    /// not read its file. The draft keeps the edit; [Self::rebase] takes
    /// the saved file state once written.
    pub(super) fn edit_for_save(
        &mut self,
        root: &Path,
        edit: impl FnOnce(&mut Vec<bruno_files::Field>) -> bool,
    ) -> Option<(FolderSettings, bool)> {
        self.load(root);
        let doc = self.doc.as_mut()?;
        let existed = edit(&mut doc.scope_mut().vars);
        Some((doc.clone(), existed))
    }

    /// A copy of the draft was saved: take its file state.
    pub(super) fn rebase(&mut self, saved: &FolderSettings) {
        if let Some(doc) = &mut self.doc {
            if doc.rebase(saved) {
                self.error = None;
            }
        }
    }

    /// Reload after a rescan unless there are unsaved changes.
    pub(super) fn scanned(&mut self) {
        self.inherited = None;
        if !self.dirty() {
            self.doc = None;
            self.error = None;
            self.bulk = None;
        }
    }

    fn load(&mut self, root: &Path) {
        if self.doc.is_some() || self.error.is_some() {
            return;
        }
        let opened = crate::fsops::folder_seed(root, &self.dir)
            .and_then(|seed| Ok(FolderSettings::open(&self.dir, seed)?));
        match opened {
            Ok(doc) => {
                self.post =
                    doc.scope().pre_script.is_empty() && !doc.scope().post_script.is_empty();
                self.doc = Some(doc);
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
    }

    fn discard(&mut self) {
        self.doc = None;
        self.error = None;
        self.bulk = None;
        self.editing_docs = false;
        self.oauth = Default::default();
    }
}

/// What the page asks the app to do after drawing.
enum After {
    Saved { auth: bool },
    OpenCollectionAuth,
    OpenFolderAuth(PathBuf),
}

fn description(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(muted()).size(12.));
    ui.add_space(12.);
}

impl App {
    /// The folder's display name: its `meta`/`info` name, or its directory.
    pub(super) fn folder_title(&self, dir: &Path) -> String {
        self.c
            .sidebar
            .tree
            .rows
            .iter()
            .find(|row| row.directory && row.path == dir)
            .map(|row| row.title.clone())
            .unwrap_or_else(|| {
                dir.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
    }

    /// Open the Folder Settings tab of `dir`, on `tab` or the tab last used
    /// for that folder. Unsaved changes of another folder keep their tab.
    pub(super) fn open_folder_settings(&mut self, dir: PathBuf, tab: Option<FolderTab>) {
        if let Some(open) = &mut self.c.folder {
            if open.dir != dir && open.dirty() {
                open.leave = Some(Leave::Open(dir, tab));
                self.c.page = Page::Folder;
                return;
            }
            if open.dir == dir {
                if let Some(tab) = tab {
                    open.tab = tab;
                }
                self.c.page = Page::Folder;
                return;
            }
        }
        let tab = tab
            .or_else(|| self.c.folder_tabs.get(&dir).copied())
            .unwrap_or_default();
        self.c.folder = Some(FolderPage::new(dir, tab));
        self.c.page = Page::Folder;
    }

    /// Close the Folder Settings tab; with unsaved changes, ask first.
    pub(super) fn close_folder_settings(&mut self) {
        if let Some(page) = self.c.folder.as_mut().filter(|page| page.dirty()) {
            page.leave = Some(Leave::Close);
            self.c.page = Page::Folder;
            return;
        }
        self.c.folder = None;
        if self.c.page == Page::Folder {
            self.c.page = if self.c.tabs[self.c.active].empty() {
                Page::Overview
            } else {
                Page::Requests
            };
        }
    }

    /// The source an inheriting folder takes its authentication from.
    fn folder_inherited(&self, root: &Path, dir: &Path) -> Inherited {
        let ancestors: Vec<Ancestor> = folderconfig::parent_dirs(root, dir)
            .into_iter()
            .map(|parent| {
                let mode = ["folder.bru", "folder.yml", "folder.yaml"]
                    .iter()
                    .map(|name| parent.join(name))
                    .find(|path| path.is_file())
                    .and_then(|path| bruno_files::read_scope(&path).ok())
                    .map(|scope| scope.auth_type)
                    .unwrap_or_default();
                Ancestor {
                    name: self.folder_title(&parent),
                    dir: parent,
                    mode,
                }
            })
            .collect();
        folderconfig::inherited_auth(&self.c.sidebar.tree.scope.auth_type, &ancestors)
    }

    /// Bruno's ConfirmFolderClose: Save, Don't Save or Cancel before the
    /// tab closes or another folder's settings open.
    fn folder_leave_dialog(&mut self, ctx: &egui::Context) {
        let Some(page) = &mut self.c.folder else {
            return;
        };
        let Some(leave) = page.leave.clone() else {
            return;
        };
        if !page.dirty() {
            page.leave = None;
            self.finish_leave(leave);
            return;
        }
        let dir = page.dir.clone();
        let name = self.folder_title(&dir);
        let mut choice = None;
        Modal::new(Id::new("unsaved-folder-settings")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.horizontal(|ui| {
                let pos = ui.allocate_space(vec2(28., 28.)).1.center();
                Icon::AlertTriangle.paint(ui, pos, 26., accent());
                ui.label(RichText::new("Hold on..").size(17.).strong());
            });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("You have unsaved changes in ");
                ui.label(RichText::new(&name).strong());
                ui.label(" folder settings.");
            });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new(RichText::new("Don't Save").color(on_accent()).strong())
                            .fill(red())
                            .stroke(Stroke::NONE)
                            .corner_radius(4),
                    )
                    .clicked()
                {
                    choice = Some(LeaveChoice::DontSave);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(RichText::new("Save").color(on_accent()).strong())
                                .fill(accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(4),
                        )
                        .clicked()
                    {
                        choice = Some(LeaveChoice::Save);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(LeaveChoice::Cancel);
                    }
                });
            });
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                choice = Some(LeaveChoice::Cancel);
            }
        });
        let Some(choice) = choice else { return };
        let Some(page) = &mut self.c.folder else {
            return;
        };
        page.leave = None;
        match choice {
            LeaveChoice::Cancel => {}
            LeaveChoice::DontSave => {
                page.discard();
                self.finish_leave(leave);
            }
            LeaveChoice::Save => {
                let Some(doc) = &mut page.doc else { return };
                let auth = doc.scope().auth_type != doc.saved_scope().auth_type
                    || doc.scope().auth != doc.saved_scope().auth;
                match doc.save() {
                    Ok(()) => {
                        page.error = None;
                        self.toasts.success("Folder settings saved successfully");
                        if auth {
                            if let Err(error) = self.reset_session() {
                                self.error = Some(error.to_string());
                            }
                        }
                        self.after_save(ctx, Ok(()));
                        self.finish_leave(leave);
                    }
                    Err(error) => {
                        self.toasts.error("Failed to save folder settings!");
                        page.error = Some(format!("Save failed — {error}"));
                    }
                }
            }
        }
    }

    fn finish_leave(&mut self, leave: Leave) {
        match leave {
            Leave::Close => self.close_folder_settings(),
            Leave::Open(dir, tab) => self.open_folder_settings(dir, tab),
        }
    }

    pub(super) fn folder_settings(&mut self, ui: &mut Ui) {
        self.folder_leave_dialog(ui.ctx());
        // The editors colour the variables in scope in this folder, its
        // own as edited (as they stood last frame).
        if let Some(page) = &self.c.folder {
            let file = page.dir.join("folder.bru");
            let own = page
                .doc
                .as_ref()
                .map(|doc| doc.scope().vars.clone())
                .unwrap_or_default();
            self.settings_known(ui.ctx(), file, &own);
        }
        if let Some(dir) = self.c.folder.as_ref().map(|p| p.dir.clone()) {
            let environment = self.active_environment_fields(ui.ctx());
            let warned = self.sensitive_used(
                ui.ctx(),
                &crate::sensitive_scan::Target::Folder(dir),
                environment,
                None,
            );
            if let Some(page) = &mut self.c.folder {
                page.warned = warned.into_iter().collect();
            }
        }
        let (Some(root), Some(page)) = (self.c.root.clone(), self.c.folder.as_ref()) else {
            self.c.page = Page::Overview;
            return;
        };
        if page.inherited.is_none() {
            let inherited = self.folder_inherited(&root, &page.dir.clone());
            if let Some(page) = &mut self.c.folder {
                page.inherited = Some(inherited);
            }
        }
        let bru = crate::fsops::Format::of(&root) == crate::fsops::Format::Bru;
        let all_tags = self.c.sidebar.tree.all_tags();
        let Some(page) = &mut self.c.folder else {
            return;
        };
        let inherited_tags = self.c.sidebar.tree.inherited_tags(&page.dir);
        page.load(&root);
        let inherited = page.inherited.clone().expect("read above");

        // The tab bar, with Bruno's counts and dots, and Edit/Preview on Docs.
        let marks: Vec<Mark> = match &page.doc {
            Some(doc) => {
                let auth = folderconfig::has_effective_auth(&doc.scope().auth_type, &inherited);
                FOLDER_TABS
                    .iter()
                    .map(|(tab, _)| folderconfig::tab_mark(*tab, doc.scope(), doc.tags(), auth))
                    .collect()
            }
            None => vec![Mark::None; FOLDER_TABS.len()],
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.;
            for ((tab, title), mark) in FOLDER_TABS.iter().zip(marks) {
                if tab_marked(ui, title, page.tab == *tab, mark).clicked() {
                    page.tab = *tab;
                }
            }
            if page.tab == FolderTab::Docs && page.doc.is_some() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if page.editing_docs { "Preview" } else { "Edit" };
                    let response = ui.add(
                        Button::new(RichText::new(label).color(muted()))
                            .frame(false)
                            .min_size(vec2(0., 26.)),
                    );
                    let icon = ui.cursor().right_center() + vec2(-6., 0.);
                    if page.editing_docs {
                        paint_eye(ui, icon, 13., muted(), true);
                    } else {
                        paint_glyph(ui, Glyph::Pencil, icon, 13., muted());
                    }
                    ui.add_space(16.);
                    if response.clicked() {
                        page.editing_docs = !page.editing_docs;
                    }
                });
            }
        });
        self.c.folder_tabs.insert(page.dir.clone(), page.tab);
        ui.add_space(12.);

        if let Some(error) = &page.error {
            ui.colored_label(red(), error);
            if ui.link("Reload").clicked() {
                page.discard();
            }
            ui.add_space(8.);
        }
        let Some(doc) = &mut page.doc else { return };
        let mut after = None;
        let footer = 64.;
        let mut show_footer = true;
        ui.push_id(("folder-settings", &page.dir, page.tab), |ui| match page.tab {
            FolderTab::Headers => {
                description(
                    ui,
                    "Request headers that will be sent with every request inside this folder.",
                );
                ScrollArea::vertical()
                    .max_height((ui.available_height() - footer).max(160.))
                    .show(ui, |ui| {
                        editor::headers_inline(ui, &mut doc.scope_mut().headers, &mut page.bulk);
                    });
            }
            FolderTab::Script => {
                description(
                    ui,
                    "Pre and post-request scripts that will run before and after any request inside this folder is sent.",
                );
                let scope = doc.scope_mut();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.;
                    for (post, title, text) in [
                        (false, "Pre Request", &scope.pre_script),
                        (true, "Post Response", &scope.post_script),
                    ] {
                        let mark = if text.trim().is_empty() {
                            Mark::None
                        } else {
                            Mark::Dot
                        };
                        if tab_marked(ui, title, page.post == post, mark).clicked() {
                            page.post = post;
                        }
                    }
                });
                ui.add_space(8.);
                ui.push_id(page.post, |ui| {
                    ScrollArea::vertical()
                        .max_height((ui.available_height() - footer).max(160.))
                        .show(ui, |ui| {
                            let (text, script) = if page.post {
                                (&mut scope.post_script, crate::codeedit::Script::PostResponse)
                            } else {
                                (&mut scope.pre_script, crate::codeedit::Script::PreRequest)
                            };
                            crate::codeedit::script(ui, text, "", script);
                        });
                });
            }
            FolderTab::Test => {
                description(
                    ui,
                    "These tests will run any time a request in this folder is sent.",
                );
                ScrollArea::vertical()
                    .max_height((ui.available_height() - footer).max(160.))
                    .show(ui, |ui| {
                        crate::codeedit::script(ui, &mut doc.scope_mut().tests, "", crate::codeedit::Script::Tests);
                    });
            }
            FolderTab::Vars => {
                ScrollArea::vertical()
                    .max_height((ui.available_height() - footer).max(160.))
                    .show(ui, |ui| {
                        let scope = doc.scope_mut();
                        editor::variables_warned(
                            ui,
                            &mut scope.vars,
                            &mut scope.post_vars,
                            &page.warned,
                            "folder",
                        );
                    });
            }
            FolderTab::Auth => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    let text = |t: &str| RichText::new(t).color(muted()).size(12.);
                    ui.label(text(
                        "Configures authentication for the entire folder. This applies to all requests using the ",
                    ));
                    ui.label(text("Inherit").strong());
                    ui.label(text(" option in the "));
                    ui.label(text("Auth").strong());
                    ui.label(text(" tab."));
                });
                ui.add_space(10.);
                let supported = matches!(
                    doc.scope().auth_type.as_str(),
                    "none" | "inherit" | "basic" | "bearer" | "apikey" | "oauth1" | "oauth2" | "digest" | "ntlm" | "wsse" | "awsv4" | "akamai-edgegrid"
                );
                if !supported {
                    ui.label(format!(
                        "Unsupported authentication mode: {}",
                        doc.scope().auth_type
                    ));
                    return;
                }
                ScrollArea::both()
                    .max_height((ui.available_height() - footer).max(160.))
                    .show(ui, |ui| {
                        let scope = doc.scope();
                        let mut draft = bruno_files::Request {
                            auth_type: scope.auth_type.clone(),
                            auth: scope.auth.clone(),
                            ..Default::default()
                        };
                        let path = doc.path().to_owned();
                        let mut controls = crate::oauth2::Controls {
                            with_params: false,
                            panel: &mut page.oauth,
                            runtime: &self.runtime,
                            engine: &self.c.engine,
                            root: Some(&root),
                            path: Some(&path),
                            selection: &self.c.selection,
                        };
                        // The form may fill in omitted fields for display; keep the
                        // result only when the user changes something.
                        if editor::auth_form(ui, &mut draft, &mut controls, editor::AuthOwner::Folder)
                        {
                            let scope = doc.scope_mut();
                            scope.auth_type = draft.auth_type;
                            scope.auth = draft.auth;
                            page.oauth = Default::default();
                        }
                        if doc.scope().auth_type == "inherit" {
                            ui.add_space(8.);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Auth inherited from {}:", inherited.name))
                                        .color(muted())
                                        .size(12.5),
                                );
                                let label = editor::auth_mode_label(&inherited.mode).to_owned();
                                let response = ui
                                    .add(
                                        Label::new(RichText::new(&label).color(accent()).size(12.5))
                                            .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text(format!(
                                        "Open {label} auth in {}",
                                        inherited.name
                                    ));
                                let icon = ui.allocate_space(vec2(14., 14.)).1;
                                paint_glyph(ui, Glyph::External, icon.center(), 12., accent());
                                if response.clicked() {
                                    after = Some(match &inherited.source {
                                        AuthSource::Collection => After::OpenCollectionAuth,
                                        AuthSource::Folder(dir) => After::OpenFolderAuth(dir.clone()),
                                    });
                                }
                            });
                        }
                    });
            }
            FolderTab::Docs => {
                if page.editing_docs {
                    ScrollArea::vertical()
                        .max_height((ui.available_height() - footer).max(160.))
                        .show(ui, |ui| {
                            editor::code(ui, &mut doc.scope_mut().docs, "Markdown", crate::codeedit::Mode::Plain);
                        });
                } else {
                    show_footer = false;
                    let area = ui.available_rect_before_wrap();
                    ScrollArea::vertical().show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        crate::markdown::view(ui, &doc.scope().docs);
                    });
                    // A double click on the preview starts editing, as in Bruno.
                    let double = ui.input(|i| {
                        i.pointer.button_double_clicked(PointerButton::Primary)
                            && i.pointer.interact_pos().is_some_and(|p| area.contains(p))
                    });
                    if double {
                        page.editing_docs = true;
                    }
                }
            }
            FolderTab::Settings => {
                description(ui, "Configure settings for this folder.");
                ui.label(RichText::new("Tags").font(bold(13.)));
                ui.add_space(6.);
                ui.spacing_mut().item_spacing.y = 8.;
                editor::tag_list(ui, doc.tags_mut(), &all_tags, &inherited_tags, bru);
            }
        });
        let dirty = doc.is_dirty();
        let mut save = ui.input_mut(|i| crate::prefs::keymap::consume(i, "save"));
        let mut discard = false;
        if show_footer {
            ui.add_space(12.);
            ui.horizontal(|ui| {
                save |= primary(ui, "Save").clicked();
                if dirty {
                    ui.add_space(8.);
                    discard = ui
                        .link(RichText::new("Discard changes").color(muted()))
                        .clicked();
                }
            });
        }
        if discard {
            page.discard();
            return;
        }
        if save && dirty {
            let auth = doc.scope().auth_type != doc.saved_scope().auth_type
                || doc.scope().auth != doc.saved_scope().auth;
            match doc.save() {
                Ok(()) => {
                    page.error = None;
                    page.editing_docs = false;
                    self.toasts.success("Folder settings saved successfully");
                    after = Some(After::Saved { auth });
                }
                Err(error) => {
                    self.toasts.error("Failed to save folder settings!");
                    page.error = Some(format!("Save failed — {error}"));
                }
            }
        }
        match after {
            Some(After::Saved { auth }) => {
                if auth {
                    if let Err(error) = self.reset_session() {
                        self.error = Some(error.to_string());
                    }
                }
                self.after_save(ui.ctx(), Ok(()));
            }
            Some(After::OpenCollectionAuth) => {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Auth;
            }
            Some(After::OpenFolderAuth(dir)) => {
                self.open_folder_settings(dir, Some(FolderTab::Auth));
            }
            None => {}
        }
    }
}
