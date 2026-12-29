//! B22: Bruno's MigrateCollectionToYmlModal, its entries (the header's
//! "Migrate to YML" pill and the Overview's Migration section) and the
//! reload after the files are converted. The conversion itself is
//! `crate::migrate`, run off the UI thread.
use super::*;
use crate::fsops;
use crate::migrate::{self, Control, Migrated, Reports};
use std::sync::Arc;

/// At most this many unsaved items are listed (MAX_UNSAVED_ITEMS_TO_SHOW).
const SHOWN_DRAFTS: usize = 5;

type Outcome = Arc<std::sync::Mutex<Option<anyhow::Result<Migrated>>>>;

pub(super) struct Migration {
    pub(super) root: PathBuf,
    pub(super) name: String,
    /// The Unsaved changes step.
    drafts_step: bool,
    exporting: Option<Arc<std::sync::Mutex<Option<anyhow::Result<()>>>>>,
    running: Option<Running>,
}

struct Running {
    control: Control,
    outcome: Outcome,
    reports: Reports,
    cancelling: bool,
    /// The window asked to close while it ran: it closes when it ends.
    quit: bool,
}

// Test hooks for a migration the UI starts (cancel, panic or halt at a
// given file), injected per test thread.
#[cfg(test)]
thread_local! {
    static TEST_CONTROL: std::cell::RefCell<Control> = Default::default();
}

#[cfg(test)]
pub(super) fn set_test_control(control: Control) {
    TEST_CONTROL.with(|c| *c.borrow_mut() = control);
}

fn export_id() -> Id {
    Id::new("migrate-yml-export")
}

/// Bruno's `pluralizeWord`.
fn plural(word: &str, count: usize) -> String {
    if count == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(bg()).strong())
        .fill(accent())
        .stroke(Stroke::NONE)
        .corner_radius(4)
}

fn danger(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(on_accent()).strong())
        .fill(red())
        .stroke(Stroke::NONE)
        .corner_radius(4)
}

impl App {
    /// Whether the active collection is stored in .bru files.
    pub(super) fn collection_is_bru(&self) -> bool {
        self.c
            .root
            .as_deref()
            .is_some_and(|root| matches!(fsops::Format::of(root), fsops::Format::Bru))
    }

    /// Whether a migration is converting files now.
    pub(super) fn migration_running(&self) -> bool {
        self.migration.as_ref().is_some_and(|m| m.running.is_some())
    }

    /// The window asked to close while a migration runs: it waits, and
    /// closes once the migration has ended (and drafts are asked about).
    pub(super) fn close_after_migration(&mut self) {
        if let Some(run) = self.migration.as_mut().and_then(|m| m.running.as_mut()) {
            if !run.quit {
                run.quit = true;
                self.toasts
                    .info("Bruno closes once the migration to YML has finished");
            }
        }
    }

    /// An interrupted migration rolled back when its collection opened.
    pub(super) fn migration_recovered(&mut self, messages: Vec<String>) {
        let mut messages = messages.into_iter();
        if let Some(first) = messages.next() {
            self.toasts.warning(first);
        }
        for message in messages {
            self.toasts.error(message);
        }
    }

    /// Why a migration may not start now: other file work still running.
    fn migrate_blocked(&self) -> Option<&'static str> {
        let switching = self.c.git.as_ref().is_some_and(GitPanel::switching);
        (self.file_pending
            || self.side_state.jobs > 0
            || self.untitled.is_some()
            || switching
            || self
                .migration
                .as_ref()
                .is_some_and(|m| m.exporting.is_some()))
        .then_some("Wait for the files being saved or moved to finish, then migrate")
    }

    /// Run `f` for every copy of the collection at `root` open in a
    /// workspace switched away from, with that workspace's path.
    fn each_parked_copy(&mut self, root: &Path, mut f: impl FnMut(&mut Self, &Path)) {
        for w in 0..self.parked_workspaces.len() {
            let workspace = self.parked_workspaces[w].0.clone();
            self.with_workspace(w, |app| {
                app.each_collection(|app| {
                    if app.c.root.as_deref() == Some(root) {
                        f(app, &workspace);
                    }
                });
            });
        }
    }

    /// Bruno's `showMigrateToYmlModal` for the active collection.
    pub(super) fn open_migrate(&mut self) {
        if self.migration.is_some() || !self.collection_is_bru() {
            return;
        }
        let Some(root) = self.c.root.clone() else {
            return;
        };
        self.migration = Some(Migration {
            name: self.c.sidebar.tree.title.clone(),
            root,
            drafts_step: false,
            exporting: None,
            running: None,
        });
    }

    /// The header's pill: shown for a .bru collection until dismissed.
    pub(super) fn migrate_pill(&mut self, ui: &mut Ui) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        if !self.collection_is_bru() || self.prefs.migrate_pill_dismissed.contains(&root) {
            return;
        }
        let frame = Frame::new()
            .fill(lift())
            .stroke(Stroke::new(1.0_f32, edge()))
            .corner_radius(12)
            .inner_margin(Margin::symmetric(6, 1));
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            // Right to left: the dismiss button first.
            let dismiss = ui
                .add(Button::new(RichText::new("✕").size(10.).color(muted())).frame(false))
                .on_hover_text("Dismiss");
            if dismiss.clicked() {
                self.prefs.migrate_pill_dismissed.push(root.clone());
                self.store();
            }
            let main = ui
                .add(Button::new(RichText::new("Migrate to YML").size(12.)).frame(false))
                .on_hover_text("Migrate this collection to YML");
            if main.clicked() {
                self.open_migrate();
            }
        });
    }

    /// The Overview's Migration section (Overview/Migration).
    pub(super) fn migration_section(&mut self, ui: &mut Ui) {
        if !self.collection_is_bru() {
            return;
        }
        ui.add_space(16.);
        ui.label(RichText::new("Migration").size(15.).strong());
        ui.add_space(6.);
        ui.label(RichText::new("Migrate to YML file format").strong());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("This collection is stored in BRU format. Switch to YML.")
                    .size(12.)
                    .color(muted()),
            );
            if ui.link("Learn More ↗").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(
                    "https://blog.usebruno.com/making-yaml-the-default-in-bruno-v3.1",
                ));
            }
        });
        ui.add_space(4.);
        if ui.add(primary("Convert to YML")).clicked() {
            self.open_migrate();
        }
    }

    /// The modal, its drafts step and the running migration.
    pub(super) fn migrate_dialog(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.migration else { return };
        if m.running.is_some() {
            return self.migrate_running(ctx);
        }
        self.migrate_export_answer(ctx);
        let Some(m) = &self.migration else { return };
        if m.drafts_step {
            return self.migrate_drafts(ctx);
        }
        let name = m.name.clone();
        let exporting = m.exporting.is_some();
        let loading = self.c.scan.is_some() || self.c.root.as_ref() != Some(&m.root);
        let mut close = false;
        let mut migrate = false;
        let mut export = false;
        let modal = Modal::new(Id::new("migrate-to-yml")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Migrate to YML format").size(15.).strong());
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("This will convert all files in ");
                ui.label(RichText::new(&name).strong());
                ui.label(" from ");
                ui.code(".bru");
                ui.label(" format to ");
                ui.code(".yml");
                ui.label(" format.");
            });
            ui.add_space(10.);
            ui.label(RichText::new("What will happen:").strong().color(muted()));
            for line in [
                "All .bru request files will be converted to .yml",
                "Environment files will be converted to YML format",
                "bruno.json will be replaced with opencollection.yml",
                "Open tabs will be closed and the collection will be reloaded",
            ] {
                ui.label(RichText::new(format!("• {line}")).size(12.).color(muted()));
            }
            if loading {
                ui.add_space(6.);
                ui.label(
                    RichText::new(
                        "Waiting for the collection to finish loading before migration can start…",
                    )
                    .size(12.)
                    .color(muted()),
                );
            }
            ui.add_space(10.);
            Frame::new()
                .fill(lift())
                .corner_radius(6)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Backup").strong());
                    ui.label(
                        RichText::new(
                            "Export this collection as a ZIP archive before migrating, in case you want to restore it later.",
                        )
                        .size(12.)
                        .color(muted()),
                    );
                    ui.add_space(4.);
                    let label = if exporting { "Exporting…" } else { "Export Collection" };
                    if ui.add_enabled(!exporting, Button::new(label)).clicked() {
                        export = true;
                    }
                });
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(!exporting && !loading, primary("Migrate"))
                    .clicked()
                {
                    migrate = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if export {
            self.migrate_export(ctx);
        }
        let root = self.migration.as_ref().map(|m| m.root.clone());
        if migrate {
            if root.is_some_and(|root| self.migration_has_drafts(&root)) {
                if let Some(m) = &mut self.migration {
                    m.drafts_step = true;
                }
            } else {
                self.start_migration(ctx);
            }
        } else if close {
            self.migration = None;
        }
    }

    /// "Export Collection": a ZIP of the collection, as Share does.
    fn migrate_export(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.migration else { return };
        let default = format!("{}.zip", fsops::sanitize_name(&m.name));
        let dialog = rfd::FileDialog::new()
            .set_title("Export Collection as ZIP")
            .set_file_name(&default)
            .add_filter("Zip Files", &["zip"]);
        let pick = crate::picker::save_file(ctx, dialog);
        crate::picker::open(ctx, export_id(), pick);
    }

    fn migrate_export_answer(&mut self, ctx: &egui::Context) {
        let Some(m) = &mut self.migration else { return };
        if let Some(file) = crate::picker::answer::<PathBuf>(ctx, export_id()) {
            let slot = Arc::new(std::sync::Mutex::new(None));
            m.exporting = Some(slot.clone());
            let root = m.root.clone();
            let ctx = ctx.clone();
            self.runtime.spawn_blocking(move || {
                let result = crate::transfer::zip::archive_collection(&root)
                    .and_then(|bytes| fsops::export(&file, &bytes));
                *slot.lock().unwrap() = Some(result);
                ctx.request_repaint();
            });
        }
        let Some(m) = &mut self.migration else { return };
        let done = m
            .exporting
            .as_ref()
            .and_then(|slot| slot.lock().unwrap().take());
        if let Some(result) = done {
            m.exporting = None;
            match result {
                Ok(()) => self.toasts.success("Collection backup exported"),
                Err(e) => self.toasts.error(format!("Failed to export backup: {e:#}")),
            }
        }
    }

    /// The labels of the unsaved items of the collection in `c`
    /// (`collectCollectionDrafts` and `renderDraftLabel`), its unsaved new
    /// requests to save one by one, and whether something can't be saved
    /// from here.
    fn draft_labels_here(&self) -> (Vec<String>, Vec<(u64, String)>, bool) {
        let drafts = self.drafts();
        let mut labels = Vec::new();
        let title = &self.c.sidebar.tree.title;
        if self.c.settings.dirty() || self.c.config_page.dirty() || self.c.collection_auth.dirty() {
            labels.push(format!("Collection: {title}"));
        }
        if self.c.env_editor.dirty() {
            labels.push(format!("Environment: {}", self.draft_environment_name()));
        }
        if self.c.dotenv_pane.dirty() {
            labels.push(format!("Collection: {title}"));
        }
        if drafts.folders > 0 {
            let name = self
                .c
                .folder
                .as_ref()
                .map(|f| self.title_of(&f.dir))
                .unwrap_or_default();
            labels.push(format!("Folder: {name}"));
        }
        for (_, file) in &drafts.requests {
            labels.push(format!("Request: {file}"));
        }
        for name in drafts.sockets.iter().chain(&drafts.examples) {
            labels.push(format!("Request: {name}"));
        }
        for (_, name) in &drafts.transient {
            labels.push(format!("Request: {name}"));
        }
        for what in &drafts.unsaveable {
            labels.push(what.clone());
        }
        let blocked = !drafts.unsaveable.is_empty();
        (labels, drafts.transient, blocked)
    }

    /// The environment the Environments settings are editing, by name.
    fn draft_environment_name(&self) -> String {
        let file = self.c.env_editor.viewing().unwrap_or_default();
        Path::new(file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.to_owned())
    }

    /// The labels of the migrated collection's unsaved items, in the
    /// active workspace and in workspaces switched away from, and its
    /// unsaved new requests (here) to save one by one. A copy's new
    /// requests can't be saved from here, so they block Save All.
    fn migrate_draft_labels(&mut self, root: &Path) -> (Vec<String>, Vec<(u64, String)>, bool) {
        let (mut labels, transient, mut blocked) = self.draft_labels_here();
        self.each_parked_copy(root, |app, workspace| {
            let (more, unsaved, stuck) = app.draft_labels_here();
            let name = workspace
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            labels.extend(more.into_iter().map(|l| format!("{l} (workspace {name})")));
            blocked |= stuck || !unsaved.is_empty();
        });
        (labels, transient, blocked)
    }

    /// Bruno's Save All check: an environment draft with an invalid
    /// variable name is not saved, and the migration waits.
    fn invalid_environment_draft(&self) -> Option<String> {
        let doc = self
            .c
            .env_editor
            .doc
            .as_ref()
            .filter(|_| self.c.env_editor.dirty())?;
        let invalid: Vec<String> = doc
            .variables()
            .filter(|f| {
                !f.name.trim().is_empty() && crate::envmodel::variable_name_error(&f.name).is_some()
            })
            .map(|f| f.name.clone())
            .collect();
        (!invalid.is_empty()).then(|| {
            format!(
                "Cannot save environment \"{}\": invalid variable name(s) — {}",
                self.draft_environment_name(),
                invalid.join(", ")
            )
        })
    }

    /// Save All for the migrated collection here and in parked copies.
    fn save_migration_drafts(&mut self, root: &Path) -> bool {
        let mut invalid = self.invalid_environment_draft();
        self.each_parked_copy(root, |app, _| {
            if invalid.is_none() {
                invalid = app.invalid_environment_draft();
            }
        });
        if let Some(message) = invalid {
            self.toasts.error(message);
            return false;
        }
        let mut saved = self.save_collection_drafts() && self.drafts().count() == 0;
        self.each_parked_copy(root, |app, _| {
            saved = saved && app.save_collection_drafts() && app.drafts().count() == 0;
        });
        if !saved {
            self.toasts.error("Failed to save changes");
        }
        saved
    }

    /// Whether the migrated collection has unsaved items anywhere.
    fn migration_has_drafts(&mut self, root: &Path) -> bool {
        let mut any = self.drafts().count() > 0;
        self.each_parked_copy(root, |app, _| any |= app.drafts().count() > 0);
        any
    }

    fn migrate_drafts(&mut self, ctx: &egui::Context) {
        let Some(root) = self.migration.as_ref().map(|m| m.root.clone()) else {
            return;
        };
        let (labels, transient, unsaveable) = self.migrate_draft_labels(&root);
        if labels.is_empty() {
            // Everything was saved or closed meanwhile.
            if let Some(m) = &mut self.migration {
                m.drafts_step = false;
            }
            return;
        }
        let count = labels.len();
        let mut choice = None;
        Modal::new(Id::new("migration-drafts")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Unsaved changes").size(15.).strong());
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let pos = ui.allocate_space(vec2(28., 28.)).1.center();
                Icon::AlertTriangle.paint(ui, pos, 26., accent());
                ui.label(RichText::new("Hold on..").size(17.).strong());
            });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("You have unsaved changes in ");
                ui.label(RichText::new(count.to_string()).strong());
                ui.label(format!(
                    " {}. Save or discard them before migrating.",
                    plural("item", count)
                ));
            });
            ui.add_space(6.);
            for label in labels.iter().take(SHOWN_DRAFTS) {
                ui.label(RichText::new(format!("• {label}")).size(12.));
            }
            if count > SHOWN_DRAFTS {
                let more = count - SHOWN_DRAFTS;
                ui.label(
                    RichText::new(format!(
                        "...{more} additional {} not shown",
                        plural("item", more)
                    ))
                    .size(12.),
                );
            }
            if !transient.is_empty() {
                ui.add_space(8.);
                ui.label(
                    RichText::new(
                        "Transient requests need to be saved individually before migrating.",
                    )
                    .size(12.),
                );
                ScrollArea::vertical().max_height(160.).show(ui, |ui| {
                    for (id, name) in &transient {
                        ui.horizontal(|ui| {
                            ui.label(name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Save").clicked() {
                                    choice = Some(DraftChoice::SaveTransient(*id));
                                }
                            });
                        });
                    }
                });
            }
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui.add(danger("Discard All")).clicked() {
                    choice = Some(DraftChoice::Discard);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if count > 1 {
                        "Save All and Migrate"
                    } else {
                        "Save and Migrate"
                    };
                    let save = ui
                        .add_enabled(transient.is_empty() && !unsaveable, primary(label))
                        .on_disabled_hover_text("Save transient requests individually first");
                    if save.clicked() {
                        choice = Some(DraftChoice::SaveAll);
                    }
                    if ui.button("Back").clicked() {
                        choice = Some(DraftChoice::Back);
                    }
                });
            });
        });
        match choice {
            Some(DraftChoice::Back) => {
                if let Some(m) = &mut self.migration {
                    m.drafts_step = false;
                }
            }
            Some(DraftChoice::SaveTransient(id)) => {
                self.save_untitled(ctx, vec![id], untitled_save::Then::Draft, false);
            }
            Some(DraftChoice::Discard) => self.start_migration(ctx),
            Some(DraftChoice::SaveAll) if self.save_migration_drafts(&root) => {
                self.start_migration(ctx);
            }
            Some(DraftChoice::SaveAll) => {}
            None => {}
        }
    }

    /// Bruno's `migrateCollectionToYml`: close the collection's tabs (here
    /// and in workspaces switched away from; they open again when it
    /// ends), then convert its files on a worker thread.
    fn start_migration(&mut self, ctx: &egui::Context) {
        if let Some(why) = self.migrate_blocked() {
            self.toasts.error(why);
            return;
        }
        let Some(m) = &mut self.migration else { return };
        m.drafts_step = false;
        let root = m.root.clone();
        // The tabs close; their unsaved edits were saved or discarded.
        self.remember_tabs();
        self.store();
        let view = self.tab_view();
        self.reset_collection(&root);
        self.c.migration_tabs = view;
        self.each_parked_copy(&root, |app, _| {
            let view = app.tab_view();
            app.reset_collection(&root);
            app.c.migration_tabs = view;
        });
        let control = Control::default();
        #[cfg(test)]
        let control = {
            let hooks = TEST_CONTROL.with(|c| c.borrow().clone());
            Control {
                cancel_after: hooks.cancel_after,
                panic_after: hooks.panic_after,
                halt_after: hooks.halt_after,
                file_delay: hooks.file_delay,
                ..control
            }
        };
        let outcome: Outcome = Default::default();
        let reports = Reports::default();
        let spawned = {
            let (control, outcome, reports, ctx) = (
                control.clone(),
                outcome.clone(),
                reports.clone(),
                ctx.clone(),
            );
            let root = root.clone();
            let backups = migrate::backup_root();
            std::thread::Builder::new()
                .name("migrate-to-yml".into())
                .spawn(move || {
                    // migrate() rolls a panic back itself; this only keeps
                    // the modal from waiting forever.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        migrate::migrate(&root, &backups, &control, &reports)
                    }))
                    .unwrap_or_else(|_| {
                        Err(anyhow::anyhow!("Migration stopped by an internal error"))
                    });
                    *outcome.lock().unwrap() = Some(result);
                    ctx.request_repaint();
                })
        };
        if let Err(e) = spawned {
            *outcome.lock().unwrap() =
                Some(Err(anyhow::anyhow!("Could not start the migration: {e}")));
        }
        if let Some(m) = &mut self.migration {
            m.running = Some(Running {
                control,
                outcome,
                reports,
                cancelling: false,
                quit: false,
            });
        }
    }

    /// Read the collection at `root` again in `c` after a migration, with
    /// the tabs it closed: at their `.yml` paths and on the Overview when
    /// it succeeded, as they were when it did not.
    fn reload_after_migration(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        migrated: Option<&Migrated>,
    ) {
        let view = self.c.migration_tabs.take();
        self.reset_collection(root);
        if self.c.root.as_deref() != Some(root) {
            return;
        }
        let view = view.map(|mut view| {
            if let Some(map) = migrated {
                view.remap(root, map);
                view.show_overview();
            }
            view
        });
        self.c.root = None;
        // Expanded again, as it was before.
        self.c.expand = true;
        self.c.page = Page::Overview;
        self.c.collection_section = collection::Section::Overview;
        self.start_scan(ctx, root.to_owned(), view, None);
    }

    /// Drop everything the app holds for the collection at `root` (tabs,
    /// pages, settings drafts) and read it again, as Bruno re-opens it.
    fn reset_collection(&mut self, root: &Path) {
        if self.c.root.as_deref() != Some(root) {
            return;
        }
        let selection = self.c.selection.clone();
        match slots::CollectionState::new(self.next()) {
            Ok(fresh) => {
                *self.c = fresh;
                self.c.selection = selection;
                // Keep it listed (and drawn) while it is read again.
                self.c.root = Some(root.to_owned());
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    fn migrate_running(&mut self, ctx: &egui::Context) {
        let Some(m) = &mut self.migration else { return };
        let Some(run) = &mut m.running else { return };
        let done = run.outcome.lock().unwrap().take();
        if let Some(result) = done {
            let reports = run.reports.lock().unwrap().clone();
            let quit = run.quit;
            let root = m.root.clone();
            self.migration = None;
            for report in reports {
                self.toasts.error(report);
            }
            let migrated = match &result {
                Ok(map) => {
                    self.toasts
                        .success("Collection migrated to YML format successfully");
                    // The stored tabs follow the files (remapCollectionTabPaths).
                    if let Some(view) = self.prefs.tabs.get_mut(&root) {
                        view.remap(&root, map);
                        view.show_overview();
                    }
                    self.store();
                    Some(map)
                }
                Err(e) if migrate::was_cancelled(e) => {
                    self.toasts.info("Migration cancelled");
                    None
                }
                Err(e) => {
                    self.toasts.error(format!("Migration failed: {e:#}"));
                    None
                }
            };
            // Read the collection again, from its new files or the old
            // ones put back, here and in workspaces switched away from.
            self.reload_after_migration(ctx, &root, migrated);
            self.each_parked_copy(&root, |app, _| {
                app.reload_after_migration(ctx, &root, migrated);
            });
            if quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        let progress = run.control.progress.lock().unwrap().clone();
        let cancelling = run.cancelling;
        let percent = if progress.total == 0 {
            0.
        } else {
            progress.current as f32 / progress.total as f32
        };
        let label = if cancelling {
            "Cancelling and restoring the collection…".to_owned()
        } else {
            match progress.phase {
                Some(phase) => {
                    format!("{}: {}/{}", phase.label(), progress.current, progress.total)
                }
                None => "Preparing…".to_owned(),
            }
        };
        let name = m.name.clone();
        let mut cancel = false;
        Modal::new(Id::new("migrate-to-yml")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Migrate to YML format").size(15.).strong());
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("This will convert all files in ");
                ui.label(RichText::new(&name).strong());
                ui.label(" from ");
                ui.code(".bru");
                ui.label(" format to ");
                ui.code(".yml");
                ui.label(" format.");
            });
            ui.add_space(12.);
            ui.add(egui::ProgressBar::new(percent).desired_height(6.));
            ui.add_space(4.);
            ui.label(RichText::new(&label).size(12.).color(muted()));
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if cancelling {
                    "Cancelling…"
                } else {
                    "Cancel"
                };
                if ui.add_enabled(!cancelling, danger(text)).clicked() {
                    cancel = true;
                }
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        if cancel {
            if let Some(run) = self.migration.as_mut().and_then(|m| m.running.as_mut()) {
                run.cancelling = true;
                run.control
                    .cancel
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }
}

enum DraftChoice {
    Back,
    Discard,
    SaveAll,
    SaveTransient(u64),
}
