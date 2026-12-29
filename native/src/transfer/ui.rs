//! The Import, Import Collection, Share Collection, Export to Postman and
//! Generate Documentation dialogs. Work that touches the disk or the
//! network runs off the UI thread; the dialogs only report what the app
//! should do next.
use super::detect::{self, ImportOptions, Kind, Source};
use super::write::{FileFormat, Written};
use crate::theme::*;
use eframe::egui::{self, *};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

pub const IMPORT_DOCS_URL: &str =
    "https://docs.usebruno.com/get-started/import-export-data/import-collections";
pub const OPENCOLLECTION_URL: &str = "https://opencollection.com";
pub const FORMAT_HINT: &str = "Postman · Insomnia · OpenAPI · WSDL · OpenCollection · Bruno";
pub const FILE_EXISTS: &str = "Name already exists in this location.";
pub const ACCEPTED_EXTENSIONS: [&str; 6] = ["json", "yaml", "yml", "wsdl", "zip", "xml"];

/// What the app does after a dialog step.
#[derive(Debug)]
pub enum Event {
    Success(String),
    Error(String),
    /// Open the imported collection.
    Imported(Box<Written>),
    /// Open a page in the system browser (D3).
    OpenUrl(String),
    /// A workspace export was picked: open Import Workspace with it.
    WorkspaceZip(PathBuf),
    /// A plain toast (Bruno's `toast(...)`).
    Info(String),
    /// Bulk Import finished: open these collections.
    ImportedSeveral(Vec<PathBuf>),
}

enum Work {
    Read(anyhow::Result<Source>),
    /// Several files for Bulk Import, and the names of those skipped.
    ReadSeveral(anyhow::Result<(Vec<Source>, Vec<String>)>),
    /// One Bulk Import row is done, with its name after renaming.
    BulkRow(usize, anyhow::Result<Written>, Option<String>),
    BulkDone,
    Imported(anyhow::Result<Written>),
    /// The outcome, the failure toast's prefix and a page to open after.
    Exported(anyhow::Result<String>, &'static str, Option<String>),
}

/// The import page ("Import" in Bruno's Open collection modal).
#[derive(Default)]
pub struct ImportPage {
    pub text: String,
    pub loading: bool,
    pub error: Option<String>,
}

impl ImportPage {
    /// Bruno's hint under the box: Enter, or the ZIP URL warning.
    pub fn hint(&self) -> Option<&'static str> {
        let trimmed = self.text.trim();
        if detect::is_zip_url(trimmed) {
            Some("Bruno collection (.zip) from a URL · not supported yet. Download it and drop it here.")
        } else if !trimmed.is_empty() && !self.loading {
            Some("Enter to import")
        } else {
            None
        }
    }

    /// Whether Enter imports what is in the box now.
    pub fn can_load(&self) -> bool {
        let t = self.text.trim();
        !t.is_empty() && !detect::is_zip_url(t) && !self.loading
    }
}

/// The Import Collection dialog's choices.
pub struct Location {
    pub source: Source,
    pub name: String,
    pub location: String,
    pub show_format: bool,
    pub options: ImportOptions,
    pub advanced: bool,
    pub touched: bool,
    pub importing: bool,
}

impl Location {
    pub fn new(source: Source, default_location: &str) -> Self {
        let name = detect::collection_name(&source);
        Self {
            source,
            name,
            location: default_location.to_owned(),
            show_format: false,
            options: ImportOptions {
                openapi: super::openapi::Options {
                    auth_placement: "request".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
            advanced: false,
            touched: false,
            importing: false,
        }
    }

    /// The Location field's error, as Bruno's form shows it.
    pub fn location_error(&self) -> Option<&'static str> {
        let l = self.location.trim();
        if l.is_empty() {
            Some("Location is required")
        } else if l.chars().count() > 500 {
            Some("must be 500 characters or less")
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ShareFormat {
    #[default]
    Zip,
    Yaml,
    Postman,
}

pub struct Share {
    pub root: PathBuf,
    pub name: String,
    pub format: ShareFormat,
    /// Request kinds Postman cannot take ("gRPC", "WebSocket").
    pub skipped: Vec<String>,
    pub exporting: bool,
}

/// `Note: {types} requests in this collection will not be exported`.
pub fn non_exportable_note(skipped: &[String]) -> Option<String> {
    (!skipped.is_empty()).then(|| {
        format!(
            "Note: {} requests in this collection will not be exported",
            skipped.join(", ")
        )
    })
}

/// A paste (not typing, however fast) into the empty Import box, which
/// imports at once as Bruno's onPaste does.
pub fn pasted_into_empty(before: &str, after: &str, paste: bool) -> bool {
    paste && before.trim().is_empty() && after != before && !after.trim().is_empty()
}

pub struct PostmanExport {
    pub root: PathBuf,
    pub file_name: String,
    pub location: String,
    pub advanced: bool,
    pub preserve_scripts: bool,
    /// The file an export found in the way. Replace applies only while the
    /// name and location still point at it: any change of either (typed or
    /// browsed) asks again.
    pub found: Option<PathBuf>,
    pub touched: bool,
    pub exporting: bool,
}

impl PostmanExport {
    /// The target exists and the dialog offers to replace it.
    pub fn exists(&self) -> bool {
        self.found.as_deref() == Some(self.target().as_path())
    }

    /// The Name field's error (Bruno's `validateName` rules).
    pub fn name_error(&self) -> Option<String> {
        let n = self.file_name.trim();
        if n.is_empty() {
            return Some("Name is required".into());
        }
        if n.chars().count() > 255 {
            return Some("must be 255 characters or less".into());
        }
        if self.exists() {
            return Some(FILE_EXISTS.into());
        }
        crate::fsops::name_error(n)
    }

    pub fn target(&self) -> PathBuf {
        Path::new(self.location.trim()).join(format!("{}.json", self.file_name.trim()))
    }
}

pub struct Docs {
    pub root: PathBuf,
    pub name: String,
    pub environments: Vec<String>,
    pub selected: Vec<bool>,
    pub tags: Vec<String>,
    pub advanced: bool,
    pub filter_by_tags: bool,
    pub include: String,
    pub exclude: String,
    pub include_git: bool,
    pub git_url: Option<String>,
    pub generating: bool,
    /// The Include / Exclude TagPickers' input (B22).
    pub pickers: [crate::runner::tagpicker::Picker; 2],
}

/// Tags typed as a comma-separated list.
pub fn split_tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !out.iter().any(|o| o == t) {
            out.push(t.to_owned());
        }
    }
    out
}

enum Dialog {
    Import(ImportPage),
    Location(Box<Location>),
    Bulk(Box<super::bulk::Bulk>),
    Share(Share),
    Postman(PostmanExport),
    Docs(Box<Docs>),
}

/// The dialogs, one at a time.
pub struct Transfer {
    dialog: Option<Dialog>,
    /// The names of the open collections, for Bulk Import's renaming
    /// (set by the app while Bulk Import waits for Import).
    pub open_names: Vec<String>,
    /// Collections Bulk Import wrote so far.
    bulk_opened: Vec<PathBuf>,
    tx: Sender<Work>,
    rx: Receiver<Work>,
}

/// How long Import from URL waits for the whole response.
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

impl Default for Transfer {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            dialog: None,
            open_names: vec![],
            bulk_opened: vec![],
            tx,
            rx,
        }
    }
}

fn label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong());
}

fn link(ui: &mut Ui, text: &str) -> Response {
    ui.add(Button::new(RichText::new(text).color(accent())).frame(false))
}

fn switch(ui: &mut Ui, on: &mut bool, enabled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(26., 15.),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if response.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(response.id, *on);
    let fill = palette().edge_strong.lerp_to_gamma(accent(), t);
    let fill = if enabled {
        fill
    } else {
        fill.gamma_multiply(0.5)
    };
    ui.painter().rect_filled(rect, 8, fill);
    let x = egui::lerp(rect.left() + 7.5..=rect.right() - 7.5, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 5.5, on_accent());
    response
}

fn setting_row(
    ui: &mut Ui,
    title: &str,
    description: &str,
    enabled: bool,
    control: impl FnOnce(&mut Ui),
) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 120.);
                label(ui, title);
                ui.label(RichText::new(description).color(muted()).size(11.));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        });
    });
}

fn choice(ui: &mut Ui, id: &str, current: &mut String, options: &[(&str, &str)]) {
    let shown = options
        .iter()
        .find(|(v, _)| v == current)
        .map_or(options[0].1, |o| o.1);
    let trigger = dropdown(ui, shown, 110., true);
    Popup::menu(&trigger).id(Id::new(id)).show(|ui| {
        for (value, text) in options {
            if ui.selectable_label(current == value, *text).clicked() {
                *current = (*value).to_owned();
            }
        }
    });
}

fn modal_frame<R>(
    ctx: &Context,
    id: &str,
    title: &str,
    width: f32,
    body: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let mut closed = false;
    let modal = Modal::new(Id::new(id)).show(ctx, |ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(15.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Icon::X.button(ui, "Close").clicked() {
                    closed = true;
                }
            });
        });
        ui.add_space(10.);
        body(ui)
    });
    let should_close = modal.should_close();
    (modal.inner, closed || should_close)
}

impl Transfer {
    pub fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Bulk Import is open and not started: it needs `open_names`.
    pub fn wants_open_names(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::Bulk(b)) if !b.started)
    }

    /// The Bulk Import dialog, for tests.
    #[cfg(test)]
    pub fn bulk(&mut self) -> Option<&mut super::bulk::Bulk> {
        match &mut self.dialog {
            Some(Dialog::Bulk(b)) => Some(b),
            _ => None,
        }
    }

    /// Wait for the work in flight, for tests.
    #[cfg(test)]
    pub fn wait(&mut self, default_location: &str) -> Vec<Event> {
        let mut events = vec![];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let busy = match &self.dialog {
                Some(Dialog::Import(p)) => p.loading,
                Some(Dialog::Bulk(b)) => b.running,
                Some(Dialog::Location(l)) => l.importing,
                _ => false,
            };
            if !busy || std::time::Instant::now() > deadline {
                return events;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.receive(default_location, &mut events);
        }
    }

    /// Start Bulk Import's import, as the Import button does.
    pub fn start_bulk(&mut self, runtime: &tokio::runtime::Runtime, ctx: &Context) -> bool {
        let Some(Dialog::Bulk(b)) = &mut self.dialog else {
            return false;
        };
        b.touched = true;
        if b.started || b.selected_count() == 0 || b.location_error().is_some() {
            return false;
        }
        let jobs = b.plan();
        b.start(&jobs);
        let location = PathBuf::from(b.location.trim());
        let open_names = self.open_names.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        runtime.spawn_blocking(move || {
            super::bulk::run(&jobs, &open_names, &location, |row, result, renamed| {
                let _ = tx.send(Work::BulkRow(row, result, renamed));
                ctx.request_repaint();
            });
            let _ = tx.send(Work::BulkDone);
            ctx.request_repaint();
        });
        true
    }

    /// Open the Import page (Cmd/Ctrl+O).
    pub fn open_import(&mut self) {
        self.dialog = Some(Dialog::Import(ImportPage::default()));
    }

    /// Open the import page reading `paths` (files dropped elsewhere, as
    /// Bruno's Open collection modal hands them to Import).
    pub fn import_files(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        ctx: &Context,
        paths: Vec<PathBuf>,
    ) {
        self.open_import();
        self.read_paths(runtime, ctx, paths);
    }

    /// The open Import Collection dialog's form, for tests.
    #[cfg(test)]
    pub fn location_for_test(&mut self) -> Option<&mut Location> {
        match &mut self.dialog {
            Some(Dialog::Location(l)) => Some(l),
            _ => None,
        }
    }

    /// The open Generate Documentation dialog's Include / Exclude Tags,
    /// for tests.
    #[cfg(test)]
    pub fn docs_tags_for_test(&self) -> Option<(&str, &str)> {
        match &self.dialog {
            Some(Dialog::Docs(d)) => Some((&d.include, &d.exclude)),
            _ => None,
        }
    }

    /// The open dialog's kind, for tests.
    #[cfg(test)]
    pub fn dialog_kind(&self) -> Option<&'static str> {
        self.dialog.as_ref().map(|d| match d {
            Dialog::Import(_) => "import",
            Dialog::Location(_) => "location",
            Dialog::Bulk(_) => "bulk",
            Dialog::Share(_) => "share",
            Dialog::Postman(_) => "postman",
            Dialog::Docs(_) => "docs",
        })
    }

    /// Close the open dialog, for tests.
    #[cfg(test)]
    pub fn close_for_test(&mut self) {
        self.dialog = None;
    }

    pub fn open_share(&mut self, root: &Path, name: &str) {
        let skipped = super::export::read_collection(root)
            .map(|r| r.skipped)
            .unwrap_or_default();
        self.dialog = Some(Dialog::Share(Share {
            root: root.to_owned(),
            name: name.to_owned(),
            format: ShareFormat::Zip,
            skipped,
            exporting: false,
        }));
    }

    pub fn open_docs(
        &mut self,
        root: &Path,
        name: &str,
        environments: Vec<String>,
        tags: Vec<String>,
    ) {
        let git_url = super::docs::git_remote(root);
        let selected = vec![false; environments.len()];
        self.dialog = Some(Dialog::Docs(Box::new(Docs {
            root: root.to_owned(),
            name: name.to_owned(),
            environments,
            selected,
            tags,
            advanced: false,
            filter_by_tags: false,
            include: String::new(),
            exclude: String::new(),
            include_git: true,
            git_url,
            generating: false,
            pickers: Default::default(),
        })));
    }

    fn spawn<F: FnOnce() -> Work + Send + 'static>(
        &self,
        runtime: &tokio::runtime::Runtime,
        ctx: &Context,
        f: F,
    ) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        runtime.spawn_blocking(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    fn read_paths(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        ctx: &Context,
        paths: Vec<PathBuf>,
    ) {
        if let Some(Dialog::Import(page)) = &mut self.dialog {
            page.loading = true;
            page.error = None;
        }
        let several = paths.len() > 1
            && !paths
                .iter()
                .any(|p| detect::is_zip_name(&p.to_string_lossy()));
        if several {
            self.spawn(runtime, ctx, move || {
                Work::ReadSeveral(super::bulk::read_several(&paths))
            });
        } else {
            self.spawn(runtime, ctx, move || Work::Read(detect::read_files(&paths)));
        }
    }

    fn read_text(&mut self, runtime: &tokio::runtime::Runtime, ctx: &Context, text: String) {
        if let Some(Dialog::Import(page)) = &mut self.dialog {
            page.loading = true;
            page.error = None;
        }
        if detect::is_http_url(text.trim()) {
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            runtime.spawn(async move {
                let _ = tx.send(Work::Read(fetch_configured(text.trim()).await));
                ctx.request_repaint();
            });
        } else {
            self.spawn(runtime, ctx, move || Work::Read(detect::read_text(&text)));
        }
    }

    fn receive(&mut self, default_location: &str, events: &mut Vec<Event>) {
        while let Ok(work) = self.rx.try_recv() {
            match work {
                Work::Read(Ok(source)) => {
                    if source.kind == Kind::Wsdl {
                        events.push(Event::Error(detect::WSDL_UNSUPPORTED.into()));
                        continue;
                    }
                    self.dialog = Some(Dialog::Location(Box::new(Location::new(
                        source,
                        default_location,
                    ))));
                }
                Work::ReadSeveral(Ok((sources, skipped))) => {
                    if let Some(text) = super::bulk::skipped_toast(&skipped) {
                        events.push(Event::Info(text));
                    }
                    self.dialog = Some(Dialog::Bulk(Box::new(super::bulk::Bulk::new(
                        sources,
                        default_location,
                    ))));
                }
                Work::ReadSeveral(Err(e)) => {
                    if let Some(Dialog::Import(page)) = &mut self.dialog {
                        page.loading = false;
                        page.error = Some(format!("{e:#}"));
                    }
                    events.push(Event::Error(format!("{e:#}")));
                }
                Work::BulkRow(row, result, renamed) => {
                    if let Some(Dialog::Bulk(b)) = &mut self.dialog {
                        b.finish(row, &result, renamed);
                        if let Ok(written) = result {
                            self.bulk_opened.push(written.root);
                        }
                    }
                }
                Work::BulkDone => {
                    let mut succeeded = 0;
                    let mut failed = 0;
                    let mut report = None;
                    if let Some(Dialog::Bulk(b)) = &mut self.dialog {
                        b.running = false;
                        report = super::bulk::issues_report(&b.rows);
                        for r in b.rows.iter().filter(|r| r.selected) {
                            match r.status {
                                Some(super::bulk::Status::Success) => succeeded += 1,
                                Some(super::bulk::Status::Error) => failed += 1,
                                _ => {}
                            }
                        }
                    }
                    events.push(Event::Success(super::bulk::done_message(succeeded, failed)));
                    if let Some(report) = report {
                        let mut store = crate::devtools::store();
                        let now = std::time::SystemTime::now();
                        for (level, text) in report.logs {
                            store.log(level, text, now);
                        }
                        drop(store);
                        events.push(Event::Info(report.toast));
                    }
                    let opened = std::mem::take(&mut self.bulk_opened);
                    if !opened.is_empty() {
                        events.push(Event::ImportedSeveral(opened));
                    }
                }
                Work::Read(Err(e)) => {
                    if let Some(found) = e.downcast_ref::<detect::WorkspaceZip>() {
                        self.dialog = None;
                        events.push(Event::WorkspaceZip(found.0.clone()));
                        continue;
                    }
                    if let Some(Dialog::Import(page)) = &mut self.dialog {
                        page.loading = false;
                        page.error = Some(format!("{e:#}"));
                    }
                    events.push(Event::Error(format!("{e:#}")));
                }
                Work::Imported(Ok(written)) => {
                    self.dialog = None;
                    events.push(Event::Imported(Box::new(written)));
                }
                Work::Imported(Err(e)) => {
                    if let Some(Dialog::Location(l)) = &mut self.dialog {
                        l.importing = false;
                    }
                    events.push(Event::Error(format!(
                        "Failed to import the collection: {e:#}"
                    )));
                }
                Work::Exported(Ok(message), _, open) => {
                    self.dialog = None;
                    events.push(Event::Success(message));
                    if let Some(url) = open {
                        // Generated docs open in the system browser (D3).
                        events.push(Event::OpenUrl(url));
                    }
                }
                Work::Exported(Err(e), what, _) => {
                    match &mut self.dialog {
                        Some(Dialog::Postman(p)) if e.to_string().contains("already exists") => {
                            p.exporting = false;
                            p.found = Some(p.target());
                            continue;
                        }
                        Some(Dialog::Postman(p)) => p.exporting = false,
                        Some(Dialog::Share(s)) => s.exporting = false,
                        Some(Dialog::Docs(d)) => d.generating = false,
                        _ => {}
                    }
                    events.push(Event::Error(format!("{what}: {e:#}")));
                }
            }
        }
    }

    /// Draw the open dialog; returns what the app should do.
    pub fn show(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        default_location: &str,
    ) -> Vec<Event> {
        let mut events = vec![];
        self.receive(default_location, &mut events);
        let Some(dialog) = self.dialog.take() else {
            return events;
        };
        self.dialog = match dialog {
            Dialog::Import(page) => self.import_page(ctx, runtime, page, &mut events),
            Dialog::Location(l) => self.location(ctx, runtime, *l, &mut events),
            Dialog::Bulk(b) => self.bulk_dialog(ctx, runtime, b, &mut events),
            Dialog::Share(s) => self.share(ctx, runtime, s, &mut events),
            Dialog::Postman(p) => self.postman(ctx, runtime, p, &mut events),
            Dialog::Docs(d) => self.docs(ctx, runtime, d, &mut events),
        };
        events
    }

    fn import_page(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        mut page: ImportPage,
        events: &mut Vec<Event>,
    ) -> Option<Dialog> {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let mut load_text = None;
        let mut pick = false;
        let ((), closed) = modal_frame(ctx, "import-page", "Import collection", 520., |ui| {
            let before = page.text.clone();
            let enter = ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);
            let paste = ui.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Paste(t) if !t.is_empty()))
            });
            let edit = TextEdit::multiline(&mut page.text)
                .hint_text("Paste a URL or raw JSON/YAML")
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .interactive(!page.loading);
            let response = ui.add(edit);
            if response.has_focus() && enter && page.can_load() {
                // Enter imports; Shift+Enter keeps the new line.
                if page.text.ends_with('\n') && !before.ends_with('\n') {
                    page.text.pop();
                }
                load_text = Some(page.text.clone());
            }
            if pasted_into_empty(&before, &page.text, paste) && !page.loading {
                // Pasting into an empty box imports at once.
                let pasted = detect::tidy_pasted(&page.text);
                page.text = pasted.clone();
                if !pasted.is_empty() && !detect::is_zip_url(&pasted) {
                    load_text = Some(pasted);
                }
            }
            ui.horizontal(|ui| {
                if page.loading {
                    ui.spinner();
                }
                if let Some(hint) = page.hint() {
                    let color = if hint.starts_with("Bruno collection") {
                        warning()
                    } else {
                        muted()
                    };
                    ui.label(RichText::new(hint).color(color).size(11.));
                }
            });
            if let Some(error) = &page.error {
                ui.colored_label(red(), error);
            }
            ui.add_space(8.);
            let fill = if hovering {
                tint(accent(), 0.12)
            } else {
                rail()
            };
            Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1_f32, if hovering { accent() } else { edge() }))
                .corner_radius(8)
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Drop anywhere to import").strong());
                        ui.label(RichText::new(FORMAT_HINT).color(muted()).size(11.));
                        ui.label(
                            RichText::new(crate::prefs::keymap::shortcut_text("importCollection"))
                                .color(muted())
                                .size(11.),
                        );
                        ui.horizontal(|ui| {
                            ui.add_space((ui.available_width() - 110.).max(0.) / 2.);
                            ui.label("Or");
                            if link(ui, "select files").clicked() {
                                pick = true;
                            }
                        });
                    });
                });
            ui.add_space(8.);
            if link(ui, "Migrating from other tools? ↗").clicked() {
                events.push(Event::OpenUrl(IMPORT_DOCS_URL.into()));
            }
        });
        if closed && !page.loading {
            return None;
        }
        if let Some(text) = load_text {
            self.dialog = Some(Dialog::Import(page));
            self.read_text(runtime, ctx, text);
            return self.dialog.take();
        }
        if !dropped.is_empty() && !page.loading {
            self.dialog = Some(Dialog::Import(page));
            self.read_paths(runtime, ctx, dropped);
            return self.dialog.take();
        }
        if pick && !page.loading {
            let picker = rfd::FileDialog::new()
                .set_title("Import collection")
                .add_filter("Collections", &ACCEPTED_EXTENSIONS);
            crate::picker::open(ctx, Id::new("transfer-import-files"), move || {
                picker.pick_files()
            });
        }
        if let Some(files) =
            crate::picker::answer::<Vec<PathBuf>>(ctx, Id::new("transfer-import-files"))
        {
            self.dialog = Some(Dialog::Import(page));
            self.read_paths(runtime, ctx, files);
            return self.dialog.take();
        }
        Some(Dialog::Import(page))
    }

    fn location(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        mut l: Location,
        _events: &mut Vec<Event>,
    ) -> Option<Dialog> {
        let mut submit = false;
        let mut browse = false;
        let mut cancel = false;
        let ((), closed) = modal_frame(ctx, "import-collection", "Import Collection", 500., |ui| {
            label(ui, "Name");
            ui.label(&l.name);
            ui.add_space(10.);
            ui.horizontal(|ui| {
                label(ui, "Location");
                info_tip(ui, "Bruno stores your collections on your computer's filesystem.\n\nChoose the location where you want to store this collection.");
            });
            let field = ui.add(TextEdit::singleline(&mut l.location).desired_width(f32::INFINITY));
            if field.clicked() && l.location.trim().is_empty() {
                browse = true;
            }
            if l.touched {
                if let Some(e) = l.location_error() {
                    ui.colored_label(red(), e);
                }
            }
            if link(ui, "Browse").clicked() {
                browse = true;
            }
            let zip = l.source.kind == Kind::BrunoZip;
            if l.show_format && !zip {
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    label(ui, "File Format");
                    info_tip(ui, "Choose the file format for storing requests in this collection.\n\nOpenCollection (YAML): Industry-standard YAML format (.yml files)\nBRU: Bruno's native file format (.bru files)");
                });
                let trigger = dropdown(ui, l.options.format.label(), ui.available_width(), true);
                Popup::menu(&trigger)
                    .id(Id::new("import-format"))
                    .show(|ui| {
                        for f in [FileFormat::Yml, FileFormat::Bru] {
                            if ui
                                .selectable_label(l.options.format == f, f.label())
                                .clicked()
                            {
                                l.options.format = f;
                            }
                        }
                    });
            }
            let openapi = l.source.kind == Kind::OpenApi;
            if openapi {
                ui.add_space(10.);
                setting_row(
                    ui,
                    "Folder arrangement",
                    "Select whether to create folders according to the spec's paths or tags.",
                    true,
                    |ui| {
                        choice(
                            ui,
                            "import-grouping",
                            &mut l.options.openapi.group_by,
                            &[("tags", "Tags"), ("path", "Paths")],
                        );
                    },
                );
                let (show, swagger2) = detect::spec_updates(&l.source);
                if show {
                    ui.add_space(8.);
                    let description = if swagger2 {
                        "OpenAPI Sync is not supported for Swagger 2.0 specs."
                    } else {
                        "Stay notified of spec changes and sync your collection with the spec."
                    };
                    if swagger2 {
                        l.options.check_spec_updates = false;
                    }
                    setting_row(ui, "Check for Spec Updates", description, !swagger2, |ui| {
                        switch(ui, &mut l.options.check_spec_updates, !swagger2);
                    });
                }
            }
            if openapi || l.source.kind == Kind::Postman {
                ui.add_space(8.);
                let arrow = if l.advanced {
                    "▾ Advanced"
                } else {
                    "▸ Advanced"
                };
                if ui
                    .add(Button::new(RichText::new(arrow).color(muted())).frame(false))
                    .clicked()
                {
                    l.advanced = !l.advanced;
                }
                if l.advanced && openapi {
                    setting_row(
                        ui,
                        "Naming requests",
                        "How requests in the generated collection are named.",
                        true,
                        |ui| {
                            choice(
                                ui,
                                "import-naming",
                                &mut l.options.openapi.request_name_source,
                                &[
                                    ("summary", "Summary"),
                                    ("operationId", "OperationId"),
                                    ("description", "Description"),
                                    ("path", "Path"),
                                ],
                            );
                            info_tip(ui, "If an operation doesn't have the selected option, Bruno tries the others in this order: Summary → OperationId → Description → Path.");
                        },
                    );
                    let mut collection = l.options.openapi.auth_placement == "collection";
                    setting_row(
                        ui,
                        "Inherit authentication from collection folder",
                        "Requests inherit auth from collection instead of getting their own copy.",
                        true,
                        |ui| {
                            if switch(ui, &mut collection, true).clicked() {}
                        },
                    );
                    l.options.openapi.auth_placement = if collection {
                        "collection".into()
                    } else {
                        "request".into()
                    };
                }
                if l.advanced && l.source.kind == Kind::Postman {
                    setting_row(
                        ui,
                        "Preserve scripts",
                        "Import Postman scripts without translating them.",
                        true,
                        |ui| {
                            switch(ui, &mut l.options.preserve_scripts, true);
                        },
                    );
                }
            }
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if !zip {
                    let trigger = ui
                        .add(Button::new(RichText::new("Options ▾").color(accent())).frame(false));
                    Popup::menu(&trigger)
                        .id(Id::new("import-options"))
                        .show(|ui| {
                            let text = if l.show_format {
                                "Hide file format"
                            } else {
                                "Show file format"
                            };
                            if ui.button(text).clicked() {
                                l.show_format = !l.show_format;
                            }
                        });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!l.importing, |ui| {
                        if primary(
                            ui,
                            if l.importing {
                                "Importing…"
                            } else {
                                "Import"
                            },
                        )
                        .clicked()
                        {
                            submit = true;
                        }
                    });
                    if flat(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if (closed || cancel) && !l.importing {
            return None;
        }
        if browse {
            let picker = rfd::FileDialog::new().set_title("Select a location");
            crate::picker::open(ctx, Id::new("transfer-import-location"), move || {
                picker.pick_folder()
            });
        }
        if let Some(dir) =
            crate::picker::answer::<PathBuf>(ctx, Id::new("transfer-import-location"))
        {
            l.location = dir.display().to_string();
        }
        if submit && !l.importing {
            l.touched = true;
            if l.location_error().is_none() {
                l.importing = true;
                let source = l.source.clone();
                let options = l.options.clone();
                let location = PathBuf::from(l.location.trim());
                self.spawn(runtime, ctx, move || {
                    Work::Imported(super::write::import(&source, &options, &location))
                });
            }
        }
        Some(Dialog::Location(Box::new(l)))
    }

    fn bulk_dialog(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        mut b: Box<super::bulk::Bulk>,
        events: &mut Vec<Event>,
    ) -> Option<Dialog> {
        use super::bulk::Status;
        let mut submit = false;
        let mut browse = false;
        let mut cancel = false;
        let ((), closed) = modal_frame(ctx, "bulk-import", "Bulk Import", 520., |ui| {
            if b.started {
                ui.horizontal(|ui| {
                    label(ui, "Location");
                    let shown = if b.location.trim().is_empty() {
                        "No location selected".to_owned()
                    } else {
                        b.location.clone()
                    };
                    Frame::new()
                        .stroke(Stroke::new(1_f32, edge()))
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(shown).size(12.));
                        });
                });
                ui.add_space(14.);
                let total = b.selected_count();
                let failed = b.failed_count();
                ui.horizontal(|ui| {
                    label(ui, &format!("Importing Collections ({total})"));
                    if failed > 0 && total > 0 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("({failed}/{total} failed)"))
                                    .color(red())
                                    .size(12.),
                            );
                        });
                    }
                });
                ui.add_space(4.);
                Frame::new()
                    .stroke(Stroke::new(1_f32, edge()))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                            for i in b.sorted() {
                                let row = &b.rows[i];
                                if !row.selected {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    match row.status {
                                        Some(Status::Loading) => {
                                            ui.add(Spinner::new().size(14.).color(blue()));
                                        }
                                        Some(Status::Success) => {
                                            ui.label(RichText::new("✓").color(green()));
                                        }
                                        Some(Status::Error) => {
                                            ui.label(RichText::new("✕").color(red()));
                                        }
                                        None => {
                                            ui.add_space(14.);
                                        }
                                    }
                                    ui.label(row.renamed.as_deref().unwrap_or(&row.name));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if row.status == Some(Status::Error)
                                            && ui
                                                .add(
                                                    Button::new(
                                                        RichText::new("See error")
                                                            .color(red())
                                                            .size(12.),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                        {
                                            b.error_details = Some(row.error.clone());
                                        }
                                        if row.status == Some(Status::Success)
                                            && !row.issues.is_empty()
                                        {
                                            if ui
                                                .add(
                                                    Button::new(
                                                        RichText::new("Copy")
                                                            .color(warning())
                                                            .size(11.),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                ui.ctx().copy_text(super::bulk::issues_text(
                                                    &row.issues,
                                                ));
                                                events.push(Event::Success(
                                                    "Copied to clipboard".into(),
                                                ));
                                            }
                                            ui.label(
                                                RichText::new(super::bulk::skipped_label(
                                                    &row.issues,
                                                ))
                                                .color(warning())
                                                .size(11.),
                                            );
                                        }
                                    });
                                });
                            }
                        });
                    });
                ui.add_space(14.);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!b.running, |ui| {
                        if primary(ui, "Close").clicked() {
                            cancel = true;
                        }
                    });
                });
                return;
            }
            // Bruno's SelectionList: heading with a count, search and
            // Select all, the rows, and "x of n selected".
            ui.horizontal(|ui| {
                label(ui, "Collections");
                ui.label(
                    RichText::new(b.rows.len().to_string())
                        .size(11.)
                        .color(muted())
                        .background_color(lift()),
                );
            });
            ui.add_space(4.);
            let shown = b.filtered();
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut b.search)
                        .hint_text("Search Collections")
                        .desired_width((ui.available_width() - 100.).max(80.)),
                );
                let (mut all, some) = b.select_all_state();
                let checkbox = Checkbox::new(&mut all, "Select all").indeterminate(some);
                if ui.add_enabled(!shown.is_empty(), checkbox).changed() {
                    b.select_all(all);
                }
            });
            ui.add_space(4.);
            Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if b.rows.is_empty() {
                        ui.label(RichText::new("No collections found").color(muted()));
                    } else if shown.is_empty() {
                        ui.label(RichText::new("No matching collections found").color(muted()));
                    }
                    let mut toggle = None;
                    ScrollArea::vertical().max_height(5. * 44.).show(ui, |ui| {
                        for &i in &shown {
                            let row = &b.rows[i];
                            let mut ticked = row.selected;
                            ui.horizontal(|ui| {
                                if ui.add(Checkbox::without_text(&mut ticked)).changed() {
                                    toggle = Some(i);
                                }
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&row.name).strong());
                                    if !row.file_name.is_empty() {
                                        ui.label(
                                            RichText::new(&row.file_name).size(11.).color(muted()),
                                        );
                                    }
                                });
                            });
                        }
                    });
                    if let Some(i) = toggle {
                        b.toggle(i);
                    }
                });
            ui.label(
                RichText::new(format!(
                    "{} of {} selected",
                    b.selected_count(),
                    b.rows.len()
                ))
                .size(12.)
                .color(muted()),
            );
            ui.add_space(12.);
            label(ui, "Location");
            let field = ui.add(
                TextEdit::singleline(&mut b.location)
                    .hint_text("Select a location to save the collection")
                    .desired_width(f32::INFINITY),
            );
            // JS: every click on the Location input opens the picker.
            if field.clicked() {
                browse = true;
            }
            if b.touched {
                if let Some(e) = b.location_error() {
                    ui.colored_label(red(), e);
                }
            }
            if link(ui, "Browse").clicked() {
                browse = true;
            }
            if b.show_format {
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    label(ui, "File Format");
                    info_tip(ui, "Choose the file format for storing requests in this collection.\n\nOpenCollection (YAML): Industry-standard YAML format (.yml files)\nBRU: Bruno's native file format (.bru files)");
                });
                let trigger = dropdown(ui, b.format.label(), ui.available_width(), true);
                Popup::menu(&trigger)
                    .id(Id::new("bulk-import-format"))
                    .show(|ui| {
                        for f in [FileFormat::Yml, FileFormat::Bru] {
                            if ui.selectable_label(b.format == f, f.label()).clicked() {
                                b.format = f;
                            }
                        }
                    });
            }
            if b.show_openapi() {
                ui.add_space(10.);
                let arrow = if b.advanced { "▾" } else { "▸" };
                if ui
                    .add(
                        Button::new(
                            RichText::new(format!("{arrow} OpenAPI Import configuration"))
                                .color(muted()),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    b.advanced = !b.advanced;
                }
                if b.advanced {
                    let enabled = b.openapi_enabled();
                    setting_row(
                        ui,
                        "Folder arrangement",
                        "Select whether to create folders according to the spec's paths or tags.",
                        enabled,
                        |ui| {
                            choice(
                                ui,
                                "bulk-import-grouping",
                                &mut b.openapi.group_by,
                                &[("tags", "Tags"), ("path", "Paths")],
                            );
                        },
                    );
                    ui.add_space(8.);
                    let can_sync = b.can_check_updates();
                    let description = if b.swagger2_reason() {
                        "OpenAPI Sync is not supported for Swagger 2.0 specs."
                    } else {
                        "Stay notified of spec changes and sync your collection with the spec."
                    };
                    setting_row(ui, "Check for Spec Updates", description, can_sync, |ui| {
                        switch(ui, &mut b.check_spec_updates, can_sync);
                    });
                    if b.swagger2_note() {
                        ui.label(
                            RichText::new("Swagger 2.0 specs are not supported in OpenAPI sync.")
                                .color(warning())
                                .size(11.),
                        );
                    }
                    ui.add_space(8.);
                    setting_row(
                        ui,
                        "Naming requests",
                        "How requests in the generated collection are named.",
                        enabled,
                        |ui| {
                            choice(
                                ui,
                                "bulk-import-naming",
                                &mut b.openapi.request_name_source,
                                &[
                                    ("summary", "Summary"),
                                    ("operationId", "OperationId"),
                                    ("description", "Description"),
                                    ("path", "Path"),
                                ],
                            );
                            info_tip(ui, "If an operation doesn't have the selected option, Bruno tries the others in this order: Summary → OperationId → Description → Path.");
                        },
                    );
                    ui.add_space(8.);
                    let mut collection = b.openapi.auth_placement == "collection";
                    setting_row(
                        ui,
                        "Inherit authentication from collection folder",
                        "Requests inherit auth from collection instead of getting their own copy.",
                        enabled,
                        |ui| {
                            switch(ui, &mut collection, enabled);
                        },
                    );
                    b.openapi.auth_placement = if collection {
                        "collection".into()
                    } else {
                        "request".into()
                    };
                }
            }
            ui.add_space(14.);
            ui.horizontal(|ui| {
                let trigger =
                    ui.add(Button::new(RichText::new("Options ▾").color(accent())).frame(false));
                Popup::menu(&trigger)
                    .id(Id::new("bulk-import-options"))
                    .show(|ui| {
                        let text = if b.show_format {
                            "Hide file format"
                        } else {
                            "Show file format"
                        };
                        if ui.button(text).clicked() {
                            b.show_format = !b.show_format;
                        }
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(b.selected_count() > 0, |ui| {
                        if primary(ui, "Import").clicked() {
                            submit = true;
                        }
                    });
                    if flat(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if let Some(message) = b.error_details.clone() {
            let modal = Modal::new(Id::new("bulk-import-error")).show(ctx, |ui| {
                ui.set_width(380.);
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Error Details").size(15.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Icon::X.button(ui, "Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.);
                ui.label(RichText::new(message).color(red()).monospace().size(12.));
                close
            });
            // JS `disableCloseOnOutsideClick`: Escape or ✕ close it, a
            // click outside does not.
            if modal.inner || (modal.should_close() && !modal.backdrop_response.clicked()) {
                b.error_details = None;
            }
            return Some(Dialog::Bulk(b));
        }
        if (closed || cancel) && !b.running {
            return None;
        }
        if browse {
            let picker = rfd::FileDialog::new().set_title("Select a location");
            crate::picker::open(ctx, Id::new("transfer-bulk-location"), move || {
                picker.pick_folder()
            });
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, Id::new("transfer-bulk-location"))
        {
            b.location = dir.display().to_string();
        }
        self.dialog = Some(Dialog::Bulk(b));
        if submit {
            self.start_bulk(runtime, ctx);
        }
        self.dialog.take()
    }

    fn share(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        mut s: Share,
        events: &mut Vec<Event>,
    ) -> Option<Dialog> {
        let mut proceed = false;
        let ((), closed) = modal_frame(ctx, "share-collection", "Share Collection", 560., |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("Bruno uses ");
                if ui.link("OpenCollection").clicked() {
                    events.push(Event::OpenUrl(OPENCOLLECTION_URL.into()));
                }
                ui.label(" - An open format for API collections");
            });
            ui.add_space(10.);
            section(ui, "Bruno Format");
            ui.columns(2, |cols| {
                card(
                    &mut cols[0],
                    &mut s.format,
                    ShareFormat::Zip,
                    "Bruno Collection (ZIP)",
                    true,
                    "OpenCollection format organized as folders and files",
                    &[
                        "Folder structure with individual .yml files",
                        "Collaborate with your team via pull requests",
                        "Extract and open directly in Bruno",
                    ],
                    "Best for: Team collaboration, version control, publishing",
                    !s.exporting,
                );
                card(
                    &mut cols[1],
                    &mut s.format,
                    ShareFormat::Yaml,
                    "Single File (YAML)",
                    false,
                    "OpenCollection format bundled into one .yml file",
                    &[
                        "Everything in a single YAML file",
                        "Paste in a gist or attach to an issue",
                    ],
                    "Best for: Quick sharing as a single file",
                    !s.exporting,
                );
            });
            ui.add_space(10.);
            section(ui, "Other Format");
            card(
                ui,
                &mut s.format,
                ShareFormat::Postman,
                "Postman",
                false,
                "Export for Postman",
                &[],
                "",
                !s.exporting,
            );
            if s.format == ShareFormat::Postman {
                if let Some(note) = non_exportable_note(&s.skipped) {
                    ui.add_space(6.);
                    ui.colored_label(warning(), note);
                }
            }
            ui.add_space(12.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!s.exporting, |ui| {
                    if primary(
                        ui,
                        if s.exporting {
                            "Exporting..."
                        } else {
                            "Proceed"
                        },
                    )
                    .clicked()
                    {
                        proceed = true;
                    }
                });
            });
        });
        if closed && !s.exporting {
            return None;
        }
        if proceed && !s.exporting {
            match s.format {
                ShareFormat::Postman => {
                    return Some(Dialog::Postman(PostmanExport {
                        root: s.root.clone(),
                        file_name: crate::fsops::sanitize_name(&s.name),
                        location: String::new(),
                        advanced: false,
                        preserve_scripts: false,
                        found: None,
                        touched: false,
                        exporting: false,
                    }));
                }
                ShareFormat::Zip => {
                    let default = format!("{}.zip", crate::fsops::sanitize_name(&s.name));
                    let picker = rfd::FileDialog::new()
                        .set_title("Export Collection as ZIP")
                        .set_file_name(&default)
                        .add_filter("Zip Files", &["zip"]);
                    crate::picker::open(ctx, share_id(), move || {
                        picker.save_file().map(|file| (ShareFormat::Zip, file))
                    });
                }
                ShareFormat::Yaml => {
                    let picker = rfd::FileDialog::new()
                        .set_title("Export Collection as YAML")
                        .set_file_name(super::export::yaml_file_name(&s.name))
                        .add_filter("YAML Files", &["yml", "yaml"]);
                    crate::picker::open(ctx, share_id(), move || {
                        picker.save_file().map(|file| (ShareFormat::Yaml, file))
                    });
                }
            }
        }
        // The save dialog runs off the UI thread; its file arrives here.
        match crate::picker::answer::<(ShareFormat, PathBuf)>(ctx, share_id()) {
            Some((ShareFormat::Zip, file)) => {
                s.exporting = true;
                let root = s.root.clone();
                self.spawn(runtime, ctx, move || {
                    let bytes = super::zip::archive_collection(&root);
                    Work::Exported(
                        bytes
                            .and_then(|b| crate::fsops::export(&file, &b))
                            .map(|_| "Collection exported successfully".into()),
                        "Failed to export collection",
                        None,
                    )
                });
            }
            Some((ShareFormat::Yaml, file)) => {
                s.exporting = true;
                let root = s.root.clone();
                self.spawn(runtime, ctx, move || {
                    let result = super::export::opencollection(&root, &|_| true, None)
                        .and_then(|v| Ok(serde_yaml_ng::to_string(&v)?))
                        .and_then(|text| crate::fsops::export(&file, text.as_bytes()))
                        .map(|_| "Collection exported successfully".to_owned());
                    Work::Exported(result, "Failed to export collection", None)
                });
            }
            _ => {}
        }
        Some(Dialog::Share(s))
    }

    fn postman(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        mut p: PostmanExport,
        _events: &mut Vec<Event>,
    ) -> Option<Dialog> {
        let mut submit = false;
        let mut browse = false;
        let mut cancel = false;
        let ((), closed) = modal_frame(ctx, "export-postman", "Export to Postman", 480., |ui| {
            label(ui, "Name");
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut p.file_name)
                        .desired_width(ui.available_width() - 44.),
                );
                ui.label(RichText::new(".json").color(muted()));
            });
            if p.touched || p.exists() {
                if let Some(e) = p.name_error() {
                    ui.colored_label(red(), e);
                }
            }
            ui.add_space(8.);
            label(ui, "Location");
            let field = ui.add(TextEdit::singleline(&mut p.location).desired_width(f32::INFINITY));
            if field.clicked() && p.location.trim().is_empty() {
                browse = true;
            }
            if p.touched && p.location.trim().is_empty() {
                ui.colored_label(red(), "Location is required");
            }
            if link(ui, "Browse").clicked() {
                browse = true;
            }
            if p.advanced {
                ui.add_space(8.);
                ui.checkbox(
                    &mut p.preserve_scripts,
                    RichText::new("Preserve scripts").strong(),
                );
                ui.label(
                    RichText::new("Export Bruno scripts without translating them.")
                        .color(muted())
                        .size(11.),
                );
            }
            ui.add_space(12.);
            ui.horizontal(|ui| {
                let trigger =
                    ui.add(Button::new(RichText::new("Options ▾").color(accent())).frame(false));
                Popup::menu(&trigger)
                    .id(Id::new("postman-options"))
                    .show(|ui| {
                        let text = if p.advanced {
                            "Hide Advanced Options"
                        } else {
                            "Show Advanced Options"
                        };
                        if ui.button(text).clicked() {
                            p.advanced = !p.advanced;
                        }
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!p.exporting, |ui| {
                        let text = if p.exists() { "Replace" } else { "Export" };
                        let button = if p.exists() {
                            Button::new(RichText::new(text).color(on_accent()))
                                .fill(red())
                                .corner_radius(6)
                        } else {
                            Button::new(RichText::new(text).color(on_accent()))
                                .fill(accent())
                                .corner_radius(6)
                        };
                        if ui.add_sized([72., 34.], button).clicked() {
                            submit = true;
                        }
                    });
                    if flat(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if (closed || cancel) && !p.exporting {
            return None;
        }
        if browse {
            let picker = rfd::FileDialog::new().set_title("Select a location");
            crate::picker::open(ctx, Id::new("transfer-postman-location"), move || {
                picker.pick_folder()
            });
        }
        if let Some(dir) =
            crate::picker::answer::<PathBuf>(ctx, Id::new("transfer-postman-location"))
        {
            p.location = dir.display().to_string();
        }
        if submit && !p.exporting {
            p.touched = true;
            let name_ok = p.name_error().is_none() || p.exists();
            if name_ok && !p.location.trim().is_empty() {
                let overwrite = p.exists();
                let target = p.target();
                let root = p.root.clone();
                let preserve = p.preserve_scripts;
                p.exporting = true;
                self.spawn(runtime, ctx, move || {
                    Work::Exported(
                        export_postman(&root, &target, preserve, overwrite),
                        "Failed to export collection",
                        None,
                    )
                });
            }
        }
        Some(Dialog::Postman(p))
    }

    fn docs(
        &mut self,
        ctx: &Context,
        runtime: &tokio::runtime::Runtime,
        mut d: Box<Docs>,
        _events: &mut Vec<Event>,
    ) -> Option<Dialog> {
        let mut generate = false;
        let mut cancel = false;
        let ((), closed) = modal_frame(
            ctx,
            "generate-docs",
            "Generate Documentation",
            500.,
            |ui| {
                label(ui, "Interactive API Documentation");
                ui.label(RichText::new("Generate a standalone HTML file that can be hosted anywhere or shared with your team.").color(muted()));
                ui.add_space(6.);
                for f in super::docs::FEATURES {
                    ui.label(format!("✓ {f}"));
                }
                ui.add_space(8.);
                let arrow = if d.advanced {
                    "▾ Advanced"
                } else {
                    "▸ Advanced"
                };
                if ui
                    .add(Button::new(RichText::new(arrow).color(muted())).frame(false))
                    .clicked()
                {
                    d.advanced = !d.advanced;
                }
                if d.advanced {
                    ui.horizontal(|ui| {
                        label(ui, "Requests to include");
                        info_tip(
                            ui,
                            "Pick which requests go into the documentation by their tags.",
                        );
                    });
                    ui.radio_value(&mut d.filter_by_tags, false, "All requests");
                    ui.radio_value(&mut d.filter_by_tags, true, "Filter by Tags");
                    if d.filter_by_tags {
                        // Bruno's IncludeExcludeTags, as the Runner shows it.
                        let mut tags = crate::runner::plan::Tags {
                            include: split_tags(&d.include),
                            exclude: split_tags(&d.exclude),
                        };
                        if crate::runner::tagpicker::include_exclude(
                            ui,
                            &mut tags,
                            &d.tags,
                            &mut d.pickers,
                        ) {
                            d.include = tags.include.join(", ");
                            d.exclude = tags.exclude.join(", ");
                        }
                    }
                    if d.git_url.is_some() {
                        setting_row(ui, "Include Git repo URL", "Show", true, |ui| {
                            switch(ui, &mut d.include_git, true);
                        });
                    }
                }
                if !d.environments.is_empty() {
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        label(ui, "Environments");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let all = d.selected.iter().all(|s| *s);
                            if link(ui, if all { "Deselect All" } else { "Select All" }).clicked() {
                                d.selected.iter_mut().for_each(|s| *s = !all);
                            }
                        });
                    });
                    for (env, on) in d.environments.iter().zip(d.selected.iter_mut()) {
                        ui.checkbox(on, env);
                    }
                }
                ui.add_space(12.);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!d.generating, |ui| {
                        if primary(
                            ui,
                            if d.generating {
                                "Loading..."
                            } else {
                                "Generate"
                            },
                        )
                        .clicked()
                        {
                            generate = true;
                        }
                    });
                    if flat(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            },
        );
        if (closed || cancel) && !d.generating {
            return None;
        }
        if generate && !d.generating {
            let picker = rfd::FileDialog::new()
                .set_title("Save documentation")
                .set_file_name(super::docs::file_name(&d.name))
                .add_filter("HTML", &["html"]);
            crate::picker::open(ctx, Id::new("transfer-docs-file"), move || {
                picker.save_file()
            });
        }
        if let Some(file) = crate::picker::answer::<PathBuf>(ctx, Id::new("transfer-docs-file")) {
            d.generating = true;
            let options = super::docs::DocsOptions {
                include_tags: if d.filter_by_tags {
                    split_tags(&d.include)
                } else {
                    vec![]
                },
                exclude_tags: if d.filter_by_tags {
                    split_tags(&d.exclude)
                } else {
                    vec![]
                },
                environments: d
                    .environments
                    .iter()
                    .zip(&d.selected)
                    .filter(|(_, s)| **s)
                    .map(|(e, _)| e.clone())
                    .collect(),
                git_url: d.git_url.clone().filter(|_| d.include_git),
                version: crate::collconfig::read(&d.root)
                    .map(|c| c.version)
                    .unwrap_or_default(),
                exported_at: crate::envio::iso8601(std::time::SystemTime::now()),
            };
            let root = d.root.clone();
            let open = Some(file.display().to_string());
            self.spawn(runtime, ctx, move || {
                let result = super::docs::generate(&root, &options)
                    .and_then(|html| crate::fsops::export(&file, html.as_bytes()));
                Work::Exported(
                    result.map(|_| "Documentation generated successfully".to_owned()),
                    "Failed to generate documentation",
                    open,
                )
            });
        }
        Some(Dialog::Docs(d))
    }
}

#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    current: &mut ShareFormat,
    value: ShareFormat,
    title: &str,
    recommended: bool,
    description: &str,
    features: &[&str],
    best: &str,
    enabled: bool,
) {
    let selected = *current == value;
    let response = Frame::new()
        .fill(if selected {
            tint(accent(), 0.08)
        } else {
            rail()
        })
        .stroke(Stroke::new(
            if selected { 1.5_f32 } else { 1. },
            if selected { accent() } else { edge() },
        ))
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).strong());
                if recommended {
                    ui.label(RichText::new("Recommended").color(accent()).size(10.));
                }
            });
            ui.label(RichText::new(description).color(muted()).size(11.));
            for f in features {
                ui.label(RichText::new(format!("✓ {f}")).size(11.));
            }
            if !best.is_empty() {
                ui.label(RichText::new(best).color(muted()).size(10.));
            }
        })
        .response
        .interact(Sense::click());
    if enabled && response.clicked() {
        *current = value;
    }
}

/// Export the collection at `root` as a Postman v2.1 file at `target`.
pub fn export_postman(
    root: &Path,
    target: &Path,
    preserve_scripts: bool,
    overwrite: bool,
) -> anyhow::Result<String> {
    let dir = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Export location does not exist"))?;
    if !dir.is_dir() {
        anyhow::bail!("Export location does not exist");
    }
    let dir = bruno_files::paths::canonical(dir)?;
    let name = target
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Invalid file name"))?;
    if Path::new(name).components().count() != 1 {
        anyhow::bail!("Invalid file name");
    }
    let target = dir.join(name);
    if !overwrite && std::fs::symlink_metadata(&target).is_ok() {
        anyhow::bail!("path: {} already exists", target.display());
    }
    let read = super::export::read_collection(root)?;
    let collection =
        super::postman_export::to_postman_with(&read.collection, preserve_scripts, true)?;
    crate::fsops::export(
        &target,
        crate::transfer::js::stringify(&collection, 2).as_bytes(),
    )?;
    Ok("Collection exported successfully".into())
}

/// Where Share Collection's save dialog answers.
fn share_id() -> Id {
    Id::new("transfer-share-file")
}

/// Import from URL with the app's network settings (Preferences > Proxy
/// and Certificates, the same client single requests use outside a
/// collection), within [`FETCH_TIMEOUT`].
pub(crate) async fn fetch_configured(url: &str) -> anyhow::Result<Source> {
    let configured =
        tokio::task::spawn_blocking(|| crate::network::interactive(None, &Default::default()))
            .await;
    let client = match configured {
        Ok(Ok(client)) => client,
        Ok(Err(e)) => return Err(e.context("Could not apply the network settings")),
        Err(e) => return Err(anyhow::anyhow!(e)),
    };
    match tokio::time::timeout(FETCH_TIMEOUT, detect::fetch_url(client.inner(), url)).await {
        Ok(result) => result,
        Err(_) => {
            let host = url::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_else(|| "that URL".to_owned());
            Err(anyhow::anyhow!(detect::fetch_error(
                "timed out",
                &host,
                true,
                false
            )))
        }
    }
}
