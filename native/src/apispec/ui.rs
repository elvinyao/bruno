//! B22: the API Specs UI: Bruno's ApiSpecsSection, ApiSpecItem and its
//! menu, CreateApiSpec, CloneApiSpec, RenameApiSpec, Remove/DeleteApiSpec,
//! ConfirmApiSpecClose and the API Spec page (SpecViewer).
use super::*;
use crate::theme::*;
use crate::toast::Kind;
use eframe::egui::{self, *};
use std::sync::mpsc::{channel, Receiver, Sender};

/// What the app does for the section (it owns the import and mock flows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outbound {
    /// "Generate Collection": Bruno's ImportCollectionLocation for the spec.
    GenerateCollection(PathBuf),
    /// "Create Mock Server" for the spec.
    CreateMock(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Blank,
    Url,
}

#[derive(Debug, Default)]
pub struct CreateForm {
    pub source: Option<Source>,
    pub url: String,
    pub fetching: bool,
    pub url_error: Option<String>,
    /// The spec read from `url`: its URL, text and extension.
    pub fetched: Option<(String, String, &'static str)>,
    pub name: String,
    pub name_edited: bool,
    pub location: String,
    pub location_edited: bool,
    pub touched: bool,
    /// Names typed per source, kept when switching (sourceMemoryRef).
    memory: HashMap<&'static str, (String, bool)>,
}

#[derive(Debug)]
pub struct NameForm {
    pub path: PathBuf,
    pub name: String,
    pub location: String,
    pub touched: bool,
}

#[derive(Debug)]
pub enum Dialog {
    Create(Box<CreateForm>),
    Clone(NameForm),
    Rename(NameForm),
    Remove(PathBuf),
    Delete(PathBuf),
    /// ConfirmApiSpecClose for the open spec.
    Close(PathBuf),
}

enum Work {
    Listed(
        PathBuf,
        Vec<Spec>,
        HashMap<PathBuf, std::result::Result<String, String>>,
    ),
    /// A finished action: its toast, the spec to open, whether the dialog
    /// closes.
    Done {
        toast: std::result::Result<String, String>,
        open: Option<PathBuf>,
        close: bool,
        /// A create refused for a taken name: the error goes on the field.
        taken: bool,
    },
    Fetched(
        String,
        std::result::Result<(String, &'static str, String), String>,
    ),
    /// A save: its path, text, and whether it failed and why (`true` for
    /// a file changed on disk).
    Saved(PathBuf, String, std::result::Result<(), (bool, String)>),
    Location(std::result::Result<PathBuf, String>),
    /// An outline parsed off the UI thread for this generation of the
    /// file.
    Outline(PathBuf, u64, OutlineResult),
}

/// Specs up to this size are outlined on the UI thread; larger ones in the
/// background, the page showing "Generating preview…" meanwhile.
pub const INLINE_OUTLINE_BYTES: usize = 64 * 1024;
/// How often the listed files are read again: while the page is shown,
/// and otherwise (Bruno's apiSpecsWatcher; also on window focus).
const POLL_SHOWN: std::time::Duration = std::time::Duration::from_secs(3);
const POLL_HIDDEN: std::time::Duration = std::time::Duration::from_secs(30);

pub struct ApiSpecs {
    pub specs: Vec<Spec>,
    pub files: HashMap<PathBuf, Loaded>,
    pub collapsed: bool,
    /// The spec on the page.
    pub open: Option<PathBuf>,
    /// The page takes the main area.
    pub shown: bool,
    pub dialog: Option<Dialog>,
    /// The left pane's width per spec (Bruno keeps it per tab).
    pub left: HashMap<PathBuf, f32>,
    pub toasts: Vec<(Kind, String)>,
    pub outbox: Vec<Outbound>,
    /// The workspace listed; `None` until the first list arrives.
    workspace: Option<PathBuf>,
    listing: bool,
    /// Actions running in the background.
    pub jobs: usize,
    default_location: Option<PathBuf>,
    /// Each spec's outline and the file generation it is for; `None` while
    /// it is parsed in the background.
    outlines: HashMap<PathBuf, (u64, Option<OutlineResult>)>,
    /// The editor's text for a spec without unsaved edits, and the file
    /// generation it holds (so a clean page does not copy the file each
    /// frame).
    view: Option<(PathBuf, u64, String)>,
    /// The next file generation.
    generation: u64,
    /// When the files were last read, and whether the window had focus.
    scanned: Option<std::time::Instant>,
    focused: bool,
    tx: Sender<Work>,
    rx: Receiver<Work>,
    notify: Option<egui::Context>,
}

impl Default for ApiSpecs {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            specs: vec![],
            files: HashMap::new(),
            collapsed: false,
            open: None,
            shown: false,
            dialog: None,
            left: HashMap::new(),
            toasts: vec![],
            outbox: vec![],
            workspace: None,
            listing: false,
            jobs: 0,
            default_location: None,
            outlines: HashMap::new(),
            view: None,
            generation: 0,
            scanned: None,
            focused: true,
            tx,
            rx,
            notify: None,
        }
    }
}

fn picker_id(what: &str) -> Id {
    Id::new(("api-spec-picker", what))
}

fn warning_banner(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(lift())
        .stroke(Stroke::new(1.0_f32, warning()))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(warning(), "⚠");
                ui.label(RichText::new(text).size(12.));
            });
        });
}

fn field_label(ui: &mut Ui, text: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(text).strong());
}

/// Bruno's SpecLocationField. Returns whether Browse was asked for.
fn location_field(ui: &mut Ui, location: &str, error: Option<&str>) -> bool {
    field_label(ui, "Location");
    let mut text = location.to_owned();
    let input = ui
        .add(
            TextEdit::singleline(&mut text)
                .interactive(false)
                .desired_width(f32::INFINITY),
        )
        .on_hover_text(location);
    let mut browse = ui
        .interact(
            input.rect,
            ui.id().with("api-spec-location"),
            Sense::click(),
        )
        .clicked();
    if let Some(error) = error {
        ui.colored_label(red(), error);
    }
    if ui.link("Browse").clicked() {
        browse = true;
    }
    browse
}

impl ApiSpecs {
    fn spawn(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Work + Send + 'static) {
        self.jobs += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("api-spec".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            })
            .ok();
    }

    /// Read the workspace's specs again.
    pub fn refresh(&mut self, ctx: &egui::Context, workspace: &Path) {
        self.listing = true;
        self.scanned = Some(std::time::Instant::now());
        let ws = workspace.to_owned();
        self.spawn(ctx, move || {
            let (specs, files) = list(&ws);
            Work::Listed(ws, specs, files)
        });
    }

    /// Each frame: list a newly active workspace's specs and take finished
    /// background work.
    pub fn tick(&mut self, ctx: &egui::Context, workspace: &Path) {
        self.notify.get_or_insert_with(|| ctx.clone());
        if self.workspace.as_deref() != Some(workspace) && !self.listing {
            self.workspace = Some(workspace.to_owned());
            self.default_location = None;
            if self
                .open
                .as_ref()
                .is_some_and(|p| !self.specs.iter().any(|s| &s.path == p))
            {
                self.shown = false;
            }
            self.refresh(ctx, workspace);
        }
        // Bruno watches each spec file; the files are read again when the
        // window gets focus and every few seconds.
        let focused = ctx.input(|i| i.focused);
        let refocused = focused && !self.focused;
        self.focused = focused;
        let every = if self.page_shown() {
            POLL_SHOWN
        } else {
            POLL_HIDDEN
        };
        let due = self.scanned.is_none_or(|at| at.elapsed() >= every);
        if !self.listing && self.workspace.is_some() && (refocused || due) {
            self.refresh(ctx, workspace);
        }
        if !self.listing {
            let wait = self
                .scanned
                .map_or(every, |at| every.saturating_sub(at.elapsed()));
            ctx.request_repaint_after(wait);
        }
        while let Ok(work) = self.rx.try_recv() {
            self.jobs = self.jobs.saturating_sub(1);
            self.receive(ctx, workspace, work);
        }
    }

    fn receive(&mut self, ctx: &egui::Context, workspace: &Path, work: Work) {
        match work {
            Work::Listed(ws, specs, files) => {
                self.listing = false;
                if ws != workspace {
                    self.workspace = None;
                    return;
                }
                for (path, raw) in files {
                    // Unsaved text stays, whatever the file holds now; a
                    // save then checks the file still holds what the edits
                    // started from.
                    self.set_raw(&path, raw);
                }
                self.specs = specs;
            }
            Work::Done {
                toast,
                open,
                close,
                taken,
            } => {
                match toast {
                    Ok(text) => self.toasts.push((Kind::Success, text)),
                    Err(text) if taken => {
                        if let Some(Dialog::Create(form)) = &mut self.dialog {
                            form.touched = true;
                            form.url_error = None;
                        }
                        self.toasts.push((Kind::Error, text));
                    }
                    Err(text) => self.toasts.push((Kind::Error, text)),
                }
                if close {
                    self.dialog = None;
                }
                if let Some(path) = open {
                    self.open_page(path);
                }
                self.refresh(ctx, workspace);
            }
            Work::Fetched(url, result) => {
                let Some(Dialog::Create(form)) = &mut self.dialog else {
                    return;
                };
                if form.url.trim() != url {
                    return;
                }
                form.fetching = false;
                match result {
                    Ok((raw, ext, name)) => {
                        form.fetched = Some((url, raw, ext));
                        form.url_error = None;
                        if !form.name_edited {
                            form.name = name;
                        }
                    }
                    Err(e) => {
                        form.fetched = None;
                        form.url_error = Some(e);
                        if !form.name_edited {
                            form.name.clear();
                        }
                    }
                }
            }
            Work::Saved(path, content, result) => match result {
                Ok(()) => {
                    self.set_raw(&path, Ok(content.clone()));
                    if let Some(loaded) = self.files.get_mut(&path) {
                        if loaded.draft.as_deref() == Some(content.as_str()) {
                            loaded.draft = None;
                        }
                        // The file holds what was written: the next save
                        // expects that.
                        loaded.base = None;
                    }
                    self.toasts
                        .push((Kind::Success, "Saved API spec successfully!".into()));
                    if matches!(&self.dialog, Some(Dialog::Close(p)) if *p == path) {
                        self.dialog = None;
                        self.close_page();
                    }
                }
                Err((true, _)) => {
                    // The next save replaces what is on disk now.
                    if let Some(loaded) = self.files.get_mut(&path) {
                        loaded.base = None;
                    }
                    self.toasts.push((Kind::Error, CHANGED_ON_DISK.into()));
                    self.refresh(ctx, workspace);
                }
                Err((false, _)) => self.toasts.push((Kind::Error, "Error saving file".into())),
            },
            Work::Outline(path, generation, result) => {
                if let Some(entry) = self.outlines.get_mut(&path) {
                    if entry.0 == generation {
                        entry.1 = Some(result);
                    }
                }
            }
            Work::Location(result) => match result {
                Ok(dir) => {
                    if let Some(Dialog::Create(form)) = &mut self.dialog {
                        if !form.location_edited && form.location.is_empty() {
                            form.location = dir.display().to_string();
                        }
                    }
                    if let Some(Dialog::Clone(form)) = &mut self.dialog {
                        if form.location.is_empty() {
                            form.location = dir.display().to_string();
                        }
                    }
                    self.default_location = Some(dir);
                }
                Err(e) => self.toasts.push((Kind::Error, e)),
            },
        }
    }

    /// The file's text as read now: a new generation when it changed.
    fn set_raw(&mut self, path: &Path, raw: std::result::Result<String, String>) {
        let next = self.generation + 1;
        match self.files.get_mut(path) {
            Some(loaded) if loaded.raw == raw => {}
            Some(loaded) => {
                if loaded.draft.is_some() && loaded.base.is_none() {
                    // The draft was started from the text read before.
                    loaded.base = loaded.raw.as_ref().ok().cloned();
                }
                loaded.raw = raw;
                loaded.generation = next;
                self.generation = next;
                if loaded.base.as_deref() == loaded.raw.as_deref().ok() {
                    loaded.base = None;
                }
            }
            None => {
                let mut loaded = Loaded::new(raw);
                loaded.generation = next;
                self.generation = next;
                self.files.insert(path.to_owned(), loaded);
            }
        }
    }

    /// The outline of the spec's saved text (Bruno previews the saved
    /// file): parsed once per change of the file, in the background when
    /// the file is large. `None` while that runs.
    pub fn outline_for(&mut self, ctx: &egui::Context, path: &Path) -> Option<&OutlineResult> {
        let loaded = self.files.get(path)?;
        let generation = loaded.generation;
        if self
            .outlines
            .get(path)
            .is_none_or(|(g, _)| *g != generation)
        {
            let text = loaded.raw.as_deref().unwrap_or_default();
            if text.len() <= INLINE_OUTLINE_BYTES {
                let result = outline(text);
                self.outlines
                    .insert(path.to_owned(), (generation, Some(result)));
            } else {
                let text = text.to_owned();
                let owned = path.to_owned();
                self.outlines.insert(path.to_owned(), (generation, None));
                self.spawn(ctx, move || {
                    Work::Outline(owned, generation, outline(&text))
                });
            }
        }
        self.outlines.get(path).and_then(|(_, r)| r.as_ref())
    }

    pub fn spec(&self, path: &Path) -> Option<&Spec> {
        self.specs.iter().find(|s| s.path == path)
    }

    pub fn dirty(&self, path: &Path) -> bool {
        self.files.get(path).is_some_and(Loaded::dirty)
    }

    /// Unsaved text in any spec.
    pub fn any_dirty(&self) -> bool {
        self.files.values().any(Loaded::dirty)
    }

    /// The names of the specs with unsaved edits, in the list's order
    /// (then any no longer listed, by file name).
    pub fn dirty_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .specs
            .iter()
            .filter(|spec| self.files.get(&spec.path).is_some_and(Loaded::dirty))
            .map(|spec| spec.name.clone())
            .collect();
        for (path, loaded) in &self.files {
            if loaded.dirty() && !self.specs.iter().any(|spec| &spec.path == path) {
                names.push(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        names
    }

    pub fn modal_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn page_shown(&self) -> bool {
        self.shown && self.open.is_some()
    }

    /// Bruno's openApiSpecTab.
    pub fn open_page(&mut self, path: PathBuf) {
        self.open = Some(path);
        self.shown = true;
    }

    /// Close the page, dropping its spec's unsaved text.
    pub fn close_page(&mut self) {
        if let Some(path) = self.open.take() {
            if let Some(loaded) = self.files.get_mut(&path) {
                loaded.draft = None;
                loaded.base = None;
            }
        }
        self.view = None;
        self.shown = false;
    }

    /// The page's close: Bruno's ConfirmApiSpecClose when it has changes.
    pub fn request_close(&mut self) {
        match &self.open {
            Some(path) if self.dirty(path) => self.dialog = Some(Dialog::Close(path.clone())),
            _ => self.close_page(),
        }
    }

    fn workspace(&self) -> Option<PathBuf> {
        self.workspace.clone()
    }

    fn ask_location(&mut self, ctx: &egui::Context, default_workspace: bool, preferred: &str) {
        if let Some(dir) = &self.default_location {
            let dir = dir.display().to_string();
            match &mut self.dialog {
                Some(Dialog::Create(form)) if form.location.is_empty() => form.location = dir,
                Some(Dialog::Clone(form)) if form.location.is_empty() => form.location = dir,
                _ => {}
            }
            return;
        }
        let Some(ws) = self.workspace() else { return };
        let preferred = preferred.to_owned();
        self.spawn(ctx, move || {
            Work::Location(
                default_location(&ws, default_workspace, &preferred).map_err(|e| format!("{e:#}")),
            )
        });
    }

    /// "Create API Spec".
    pub fn open_create(&mut self, ctx: &egui::Context, default_workspace: bool, preferred: &str) {
        self.dialog = Some(Dialog::Create(Box::new(CreateForm {
            source: Some(Source::Blank),
            ..Default::default()
        })));
        self.ask_location(ctx, default_workspace, preferred);
    }

    /// "Open API Spec": the system file dialog, off the UI thread.
    pub fn open_dialog(&mut self, ctx: &egui::Context) {
        crate::picker::open(ctx, picker_id("open"), || {
            rfd::FileDialog::new()
                .add_filter("OpenAPI Spec", &["yaml", "yml", "json"])
                .pick_file()
        });
    }

    /// Open a spec file (from the dialog, or in tests): list it in the
    /// workspace unless it is, then show it.
    pub fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some(ws) = self.workspace() else { return };
        self.spawn(ctx, move || match open_file(&ws, &path) {
            Ok(()) => Work::Done {
                toast: Ok(String::new()),
                open: Some(path),
                close: false,
                taken: false,
            },
            Err(e) => Work::Done {
                toast: Err(format!("{e:#}")),
                open: None,
                close: false,
                taken: false,
            },
        });
    }

    /// Bruno's ApiSpecsSection. Returns whether a row was opened.
    pub fn sidebar(&mut self, ui: &mut Ui, default_workspace: bool, preferred: &str) -> bool {
        let ctx = ui.ctx().clone();
        let mut opened = false;
        let header = ui.allocate_space(vec2(ui.available_width(), 28.)).1;
        let toggle = ui.interact(header, ui.id().with("api-specs-header"), Sense::click());
        let chevron = if self.collapsed {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        chevron.paint(ui, header.left_center() + vec2(10., 0.), 13., muted());
        ui.painter().text(
            header.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            "API Specs",
            bold(12.),
            ink(),
        );
        let plus_rect =
            Rect::from_center_size(header.right_center() - vec2(14., 0.), vec2(20., 20.));
        let plus = ui.interact(plus_rect, ui.id().with("api-specs-add"), Sense::click());
        if plus.hovered() {
            ui.painter().rect_filled(plus_rect, 4, edge());
        }
        Icon::Plus.paint(
            ui,
            plus_rect.center(),
            14.,
            if plus.hovered() { ink() } else { muted() },
        );
        let plus = plus.on_hover_text("Add new API Spec");
        let mut add = None;
        Popup::menu(&plus).show(|ui| {
            if ui.button("Create API Spec").clicked() {
                add = Some(true);
            }
            if ui.button("Open API Spec").clicked() {
                add = Some(false);
            }
        });
        match add {
            Some(true) => self.open_create(&ctx, default_workspace, preferred),
            Some(false) => self.open_dialog(&ctx),
            None => {}
        }
        if plus.clicked() {
            // Bruno's section actions open a folded section.
            self.collapsed = false;
        } else if toggle.clicked() {
            self.collapsed = !self.collapsed;
        }
        if let Some(path) = crate::picker::answer::<PathBuf>(&ctx, picker_id("open")) {
            match validate(&path) {
                Ok(()) => self.open_path(&ctx, path),
                Err(e) => self.toasts.push((Kind::Error, e.to_string())),
            }
        }
        if self.collapsed {
            return false;
        }
        if self.specs.is_empty() {
            ui.add_space(6.);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("No API Specs found.")
                        .size(12.)
                        .color(muted()),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    let w = 70.;
                    ui.add_space(((ui.available_width() - w) / 2.).max(0.));
                    if ui.link(RichText::new("Open").size(12.)).clicked() {
                        self.open_dialog(&ctx);
                    }
                    ui.label(RichText::new(" API Spec.").size(12.).color(muted()));
                });
            });
            ui.add_space(6.);
            return false;
        }
        let rows = self.specs.clone();
        for spec in rows {
            let active = self.page_shown() && self.open.as_ref() == Some(&spec.path);
            let row = ui.allocate_space(vec2(ui.available_width(), 26.)).1;
            let response = ui.interact(
                row,
                ui.id().with(("api-spec-row", &spec.path)),
                Sense::click(),
            );
            if active || response.hovered() {
                ui.painter().rect_filled(row, 4, lift());
            }
            let dots = Rect::from_center_size(row.right_center() - vec2(14., 0.), vec2(20., 20.));
            let clip = ui.clip_rect().intersect(row.with_max_x(dots.left() - 4.));
            ui.painter().with_clip_rect(clip).text(
                row.left_center() + vec2(12., 0.),
                Align2::LEFT_CENTER,
                &spec.name,
                FontId::proportional(13.),
                ink(),
            );
            let more = ui.interact(
                dots,
                ui.id().with(("api-spec-more", &spec.path)),
                Sense::click(),
            );
            if response.hovered() || more.hovered() {
                Icon::Dots.paint(ui, dots.center(), 15., muted());
            }
            let mut command = None;
            let menu = |ui: &mut Ui, command: &mut Option<&'static str>| {
                ui.set_min_width(180.);
                for (id, label) in [
                    ("generate", "Generate Collection"),
                    ("mock", "Create Mock Server"),
                    ("clone", "Clone"),
                    ("rename", "Rename"),
                    ("reveal", crate::fsops::reveal_label()),
                ] {
                    if ui.button(label).clicked() {
                        *command = Some(id);
                    }
                }
                ui.separator();
                if ui.button("Remove").clicked() {
                    *command = Some("remove");
                }
                if ui.button(RichText::new("Delete").color(red())).clicked() {
                    *command = Some("delete");
                }
            };
            Popup::menu(&more).show(|ui| menu(ui, &mut command));
            response.context_menu(|ui| menu(ui, &mut command));
            if response.clicked() {
                self.open_page(spec.path.clone());
                opened = true;
            }
            if let Some(command) = command {
                self.command(&ctx, &spec, command, default_workspace, preferred);
            }
        }
        opened
    }

    fn command(
        &mut self,
        ctx: &egui::Context,
        spec: &Spec,
        command: &str,
        default_workspace: bool,
        preferred: &str,
    ) {
        match command {
            "generate" => {
                let ok = self
                    .files
                    .get(&spec.path)
                    .and_then(|l| l.raw.as_ref().ok())
                    .and_then(|raw| parse(raw))
                    .is_some_and(|d| is_openapi(&d));
                if ok {
                    self.outbox
                        .push(Outbound::GenerateCollection(spec.path.clone()));
                } else {
                    self.toasts.push((
                        Kind::Error,
                        "This file is not a valid OpenAPI document".into(),
                    ));
                }
            }
            "mock" => self.outbox.push(Outbound::CreateMock(spec.path.clone())),
            "clone" => {
                self.dialog = Some(Dialog::Clone(NameForm {
                    path: spec.path.clone(),
                    name: crate::fsops::sanitize_name(&format!("{} copy", spec.name)),
                    location: String::new(),
                    touched: false,
                }));
                self.ask_location(ctx, default_workspace, preferred);
            }
            "rename" => {
                self.dialog = Some(Dialog::Rename(NameForm {
                    path: spec.path.clone(),
                    name: spec.name.clone(),
                    location: String::new(),
                    touched: false,
                }));
            }
            "reveal" => {
                if crate::fsops::reveal(&spec.path).is_err() {
                    self.toasts
                        .push((Kind::Error, "Error revealing the API spec".into()));
                }
            }
            "remove" => self.dialog = Some(Dialog::Remove(spec.path.clone())),
            "delete" => self.dialog = Some(Dialog::Delete(spec.path.clone())),
            _ => {}
        }
    }

    /// Bruno's API Spec tab: the text with its save icon, a drag bar and
    /// the outline.
    pub fn page_ui(&mut self, ui: &mut Ui, modal: bool) {
        let Some(path) = self.open.clone() else {
            return;
        };
        let name = self
            .spec(&path)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| display_name(None, &path));
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).size(14.).strong());
            if self.dirty(&path) {
                ui.colored_label(accent(), "●");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(Button::new("✕").frame(false))
                    .on_hover_text("Close")
                    .clicked()
                {
                    close = true;
                }
            });
        });
        ui.add_space(6.);
        let Some(loaded) = self.files.get(&path) else {
            ui.vertical_centered(|ui| {
                ui.add_space(40.);
                ui.label(RichText::new("Loading API spec...").color(muted()));
            });
            if close {
                self.request_close();
            }
            return;
        };
        let dirty = loaded.dirty();
        let generation = loaded.generation;
        let unreadable = loaded.raw.as_ref().err().cloned();
        let area = ui.available_rect_before_wrap();
        let total = area.width();
        let stored = self.left.get(&path).copied();
        let max_left = (total - MIN_RIGHT).max(MIN_LEFT);
        let left_w = stored
            .unwrap_or(total / 2.)
            .clamp(MIN_LEFT.min(max_left), max_left);
        let left_rect = Rect::from_min_size(area.min, vec2(left_w, area.height()));
        let bar_rect =
            Rect::from_min_size(pos2(left_rect.right(), area.top()), vec2(8., area.height()));
        let right_rect = Rect::from_min_max(pos2(bar_rect.right() + 4., area.top()), area.max);
        let mut save = false;
        let mut edited = false;
        // The editor works on the draft, or on a copy of the saved text made
        // once per change of the file.
        let from_view = loaded.draft.is_none();
        if from_view
            && self
                .view
                .as_ref()
                .is_none_or(|(p, g, _)| *p != path || *g != generation)
        {
            let text = loaded.raw.as_deref().unwrap_or_default().to_owned();
            self.view = Some((path.clone(), generation, text));
        }
        let text: &mut String = if from_view {
            &mut self.view.as_mut().expect("set above").2
        } else {
            self.files
                .get_mut(&path)
                .and_then(|l| l.draft.as_mut())
                .expect("a draft")
        };
        ui.scope_builder(UiBuilder::new().max_rect(left_rect), |ui| {
            if let Some(error) = &unreadable {
                ui.colored_label(red(), error);
            }
            ScrollArea::vertical()
                .id_salt(("api-spec-text", &path))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    edited = crate::codeedit::code(ui, text, "", crate::codeedit::Mode::Plain);
                });
            let icon =
                Rect::from_center_size(left_rect.right_top() + vec2(-24., 22.), vec2(24., 24.));
            let r = ui.interact(icon, ui.id().with("api-spec-save"), Sense::click());
            Icon::DeviceFloppy.paint(
                ui,
                icon.center(),
                20.,
                if dirty {
                    accent()
                } else {
                    muted().gamma_multiply(0.5)
                },
            );
            if r.on_hover_text("Save").clicked() && dirty {
                save = true;
            }
        });
        if edited {
            self.edited(&path, from_view);
        }
        // The drag bar: drag to resize, double-click for half and half.
        let bar = ui.interact(
            bar_rect,
            ui.id().with(("api-spec-bar", &path)),
            Sense::click_and_drag(),
        );
        ui.painter().line_segment(
            [bar_rect.center_top(), bar_rect.center_bottom()],
            Stroke::new(
                if bar.hovered() || bar.dragged() {
                    2.0_f32
                } else {
                    1.0_f32
                },
                edge(),
            ),
        );
        if bar.hovered() || bar.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if bar.dragged() {
            let x = bar
                .interact_pointer_pos()
                .map(|p| p.x - area.left())
                .unwrap_or(left_w);
            self.left
                .insert(path.clone(), x.clamp(MIN_LEFT.min(max_left), max_left));
        }
        if bar.double_clicked() {
            self.left.remove(&path);
        }
        let ctx = ui.ctx().clone();
        let outline = self.outline_for(&ctx, &path);
        ui.scope_builder(UiBuilder::new().max_rect(right_rect), |ui| {
            ui.push_id(("api-spec-outline", &path), |ui| outline_ui(ui, outline));
        });
        ui.allocate_rect(area, Sense::hover());
        if !modal && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            save = true;
        }
        if save && self.dirty(&path) {
            self.save(ui.ctx(), &path);
        }
        if close {
            self.request_close();
        }
    }

    /// The editor changed the text: a clean spec's copy becomes its draft,
    /// and a draft that matches the file again is no draft.
    fn edited(&mut self, path: &Path, from_view: bool) {
        let Some(loaded) = self.files.get_mut(path) else {
            return;
        };
        if from_view {
            let Some((_, _, text)) = self.view.take() else {
                return;
            };
            if loaded.raw.as_deref() != Ok(text.as_str()) {
                loaded.base = loaded.raw.as_ref().ok().cloned();
                loaded.draft = Some(text);
            } else {
                self.view = Some((path.to_owned(), loaded.generation, text));
            }
        } else if loaded.draft.as_deref() == loaded.raw.as_deref().ok() {
            let text = loaded.draft.take().unwrap_or_default();
            loaded.base = None;
            self.view = Some((path.to_owned(), loaded.generation, text));
        }
    }

    /// Bruno's saveApiSpecToFile.
    pub fn save(&mut self, ctx: &egui::Context, path: &Path) {
        let Some(loaded) = self.files.get(path) else {
            return;
        };
        let content = loaded.text().to_owned();
        let expected = loaded.expected().map(str::to_owned);
        let path = path.to_owned();
        self.spawn(ctx, move || {
            let result = super::save(&path, expected.as_deref(), &content)
                .map_err(|e| (super::is_stale(&e), format!("{e:#}")));
            Work::Saved(path, content, result)
        });
    }

    fn name_taken(&self, name: &str, location: &str) -> bool {
        if name.is_empty() || location.is_empty() {
            return false;
        }
        let key = |p: &Path| crate::workspaces::path_key(p);
        let loc = key(Path::new(location));
        self.specs.iter().any(|s| {
            s.path.parent().map(key) == Some(loc.clone())
                && s.path
                    .file_stem()
                    .map(|f| f.to_string_lossy().into_owned())
                    .as_deref()
                    .map(|f| {
                        if cfg!(windows) {
                            f.to_lowercase() == name.to_lowercase()
                        } else {
                            f == name
                        }
                    })
                    == Some(true)
        })
    }

    /// The dialogs of the section.
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        self.dialog = match dialog {
            Dialog::Create(form) => self.create_dialog(ctx, form),
            Dialog::Clone(form) => self.clone_dialog(ctx, form),
            Dialog::Rename(form) => self.rename_dialog(ctx, form),
            Dialog::Remove(path) => self.confirm_dialog(ctx, path, false),
            Dialog::Delete(path) => self.confirm_dialog(ctx, path, true),
            Dialog::Close(path) => self.close_dialog(ctx, path),
        };
    }

    fn fetch(&mut self, ctx: &egui::Context, form: &mut CreateForm) {
        let url = form.url.trim().to_owned();
        if !crate::transfer::detect::is_http_url(&url) {
            form.fetching = false;
            form.url_error = Some(INVALID_URL.into());
            return;
        }
        if form.fetched.as_ref().is_some_and(|(u, _, _)| *u == url) {
            return;
        }
        form.fetching = true;
        form.url_error = None;
        let tx = self.tx.clone();
        let repaint = ctx.clone();
        self.jobs += 1;
        std::thread::Builder::new()
            .name("api-spec-fetch".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let result = match runtime {
                    Ok(rt) => rt
                        .block_on(crate::transfer::ui::fetch_configured(&url))
                        .map_err(|e| format!("{e:#}"))
                        .and_then(|source| {
                            let openapi = source.kind == crate::transfer::detect::Kind::OpenApi;
                            if let Some(reason) = rejection(&source.data, openapi) {
                                return Err(reason);
                            }
                            let raw = source.raw.as_deref().unwrap_or_default().to_owned();
                            let ext = extension_of(&raw);
                            Ok((raw, ext, name_from_url(&source.data, &url)))
                        }),
                    Err(e) => Err(e.to_string()),
                };
                let _ = tx.send(Work::Fetched(url, result));
                repaint.request_repaint();
            })
            .ok();
    }

    fn create_dialog(&mut self, ctx: &egui::Context, mut form: Box<CreateForm>) -> Option<Dialog> {
        let source = form.source.unwrap_or(Source::Blank);
        let ext = match (source, &form.fetched) {
            (Source::Url, Some((_, _, ext))) => *ext,
            _ => ".yaml",
        };
        let name_error = if form.name.is_empty() {
            Some("Name is required".to_owned())
        } else if let Some(e) = crate::fsops::name_error(&form.name) {
            Some(e)
        } else if self.name_taken(&form.name, &form.location) {
            Some(NAME_TAKEN.to_owned())
        } else {
            None
        };
        let location_error = form.location.is_empty().then_some("location is required");
        let url_error = (source == Source::Url && form.url_error.is_none())
            .then(|| {
                if form.url.trim().is_empty() {
                    Some("Spec URL is required")
                } else if !crate::transfer::detect::is_http_url(form.url.trim()) {
                    Some(INVALID_URL)
                } else {
                    None
                }
            })
            .flatten();
        let mut keep = true;
        let mut create = false;
        let mut browse = false;
        let mut switch = None;
        let mut resolve = false;
        let modal = Modal::new(Id::new("create-api-spec")).show(ctx, |ui| {
            ui.set_width(500.);
            ui.label(RichText::new("Create API Spec").size(15.).strong());
            field_label(ui, "Source");
            ui.horizontal(|ui| {
                // Bruno's "Bruno Collection" source needs an OpenAPI
                // exporter, which is not ported (D45): not offered.
                for (value, label) in [(Source::Blank, "Blank Spec"), (Source::Url, "Spec URL")] {
                    if ui.radio(source == value, label).clicked() {
                        switch = Some(value);
                    }
                }
            });
            match source {
                Source::Url => {
                    ui.add_space(8.);
                    let before = form.url.clone();
                    let input = ui.add(
                        TextEdit::singleline(&mut form.url)
                            .hint_text("https://api.example.com/openapi.json")
                            .desired_width(f32::INFINITY),
                    );
                    if form.url != before {
                        form.fetched = None;
                        form.url_error = None;
                        form.fetching = false;
                        if form.url.trim().is_empty() && !form.name_edited {
                            form.name.clear();
                        }
                    }
                    if input.lost_focus() && !form.url.trim().is_empty() {
                        resolve = true;
                    }
                    if form.fetching {
                        ui.label(
                            RichText::new("Fetching specification…")
                                .size(11.)
                                .color(muted()),
                        );
                    }
                    if let Some(e) = &form.url_error {
                        ui.colored_label(red(), e);
                    } else if form.touched && !form.fetching {
                        if let Some(e) = url_error {
                            ui.colored_label(red(), e);
                        }
                    }
                }
                Source::Blank => {}
            }
            field_label(ui, "Name");
            ui.horizontal(|ui| {
                let w = ui.available_width() - 44.;
                let before = form.name.clone();
                ui.add(TextEdit::singleline(&mut form.name).desired_width(w));
                if form.name != before {
                    form.name_edited = !form.name.trim().is_empty();
                }
                ui.label(RichText::new(ext).color(muted()));
            });
            if form.touched {
                if let Some(e) = &name_error {
                    ui.colored_label(red(), e);
                }
            }
            browse = location_field(
                ui,
                &form.location,
                form.touched.then_some(location_error).flatten(),
            );
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let busy = form.fetching;
                if ui.add_enabled(!busy, primary_fill("Create")).clicked() {
                    create = true;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(next) = switch {
            if next != source {
                let key = |s: Source| match s {
                    Source::Blank => "blank",
                    Source::Url => "url",
                };
                form.memory
                    .insert(key(source), (form.name.clone(), form.name_edited));
                let (name, edited) = form.memory.get(key(next)).cloned().unwrap_or_default();
                form.name = name;
                form.name_edited = edited;
                form.source = Some(next);
                form.touched = false;
            }
        }
        if resolve {
            self.fetch(ctx, &mut form);
        }
        if browse {
            crate::picker::open(ctx, picker_id("create-location"), || {
                rfd::FileDialog::new().pick_folder()
            });
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, picker_id("create-location")) {
            form.location = dir.display().to_string();
            form.location_edited = true;
        }
        if create {
            form.touched = true;
            if source == Source::Url
                && form.fetched.is_none()
                && form.url_error.is_none()
                && url_error.is_none()
            {
                self.fetch(ctx, &mut form);
                return Some(Dialog::Create(form));
            }
            let ready = name_error.is_none()
                && location_error.is_none()
                && (source != Source::Url || (url_error.is_none() && form.fetched.is_some()));
            if ready {
                if let Some(ws) = self.workspace() {
                    let content = match (&form.fetched, source) {
                        (Some((_, raw, _)), Source::Url) => raw.clone(),
                        _ => String::new(),
                    };
                    let filename = format!("{}{ext}", form.name);
                    let location = PathBuf::from(&form.location);
                    self.spawn(ctx, move || {
                        match super::create(&ws, &filename, &location, &content) {
                            Ok(path) => Work::Done {
                                toast: Ok("ApiSpec created".into()),
                                open: Some(path),
                                close: true,
                                taken: false,
                            },
                            Err(e) => {
                                let message = format!("{e:#}");
                                let taken = message.contains("already exists");
                                Work::Done {
                                    toast: Err(if taken { NAME_TAKEN.into() } else { message }),
                                    open: None,
                                    close: false,
                                    taken,
                                }
                            }
                        }
                    });
                }
            }
        }
        keep.then_some(Dialog::Create(form))
    }

    fn clone_dialog(&mut self, ctx: &egui::Context, mut form: NameForm) -> Option<Dialog> {
        let ext_len = form
            .path
            .extension()
            .map_or(0, |e| e.to_string_lossy().chars().count() + 1);
        let max = 255 - ext_len;
        let trimmed = form.name.trim().to_owned();
        let name_error = if trimmed.is_empty() {
            Some("name is required".to_owned())
        } else if trimmed.chars().count() > max {
            Some(format!("must be {max} characters or less"))
        } else {
            crate::fsops::name_error(&trimmed)
        };
        let location_error = form.location.is_empty().then_some("location is required");
        let unsaved = self.dirty(&form.path);
        let mut keep = true;
        let mut confirm = false;
        let mut browse = false;
        let modal = Modal::new(Id::new("clone-api-spec")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Clone API Spec").size(15.).strong());
            field_label(ui, "Name");
            let r = ui.add(TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                confirm = true;
            }
            if form.touched {
                if let Some(e) = &name_error {
                    ui.colored_label(red(), e);
                }
            }
            browse = location_field(ui, &form.location, form.touched.then_some(location_error).flatten());
            if unsaved {
                ui.add_space(8.);
                warning_banner(
                    ui,
                    "You have unsaved changes in this spec. The clone is made from the saved file, so those changes will not be included.",
                );
            }
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary_fill("Clone")).clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if browse {
            crate::picker::open(ctx, picker_id("clone-location"), || {
                rfd::FileDialog::new().pick_folder()
            });
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, picker_id("clone-location")) {
            form.location = dir.display().to_string();
        }
        if confirm {
            form.touched = true;
            if name_error.is_none() && location_error.is_none() {
                if let Some(ws) = self.workspace() {
                    let (source, location) = (form.path.clone(), PathBuf::from(&form.location));
                    self.spawn(ctx, move || {
                        match super::clone(&ws, &source, &trimmed, &location) {
                            Ok(path) => Work::Done {
                                toast: Ok("API Spec cloned".into()),
                                open: Some(path),
                                close: true,
                                taken: false,
                            },
                            Err(e) => Work::Done {
                                toast: Err(format!("{e:#}")),
                                open: None,
                                close: false,
                                taken: false,
                            },
                        }
                    });
                }
            }
        }
        keep.then_some(Dialog::Clone(form))
    }

    fn rename_dialog(&mut self, ctx: &egui::Context, mut form: NameForm) -> Option<Dialog> {
        let trimmed = form.name.trim().to_owned();
        let mut keep = true;
        let mut confirm = false;
        let modal = Modal::new(Id::new("rename-api-spec")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.label(RichText::new("Rename API Spec").size(15.).strong());
            field_label(ui, "Name");
            let r = ui.add(TextEdit::singleline(&mut form.name).desired_width(f32::INFINITY));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                confirm = true;
            }
            if form.touched && trimmed.is_empty() {
                ui.colored_label(red(), "name is required");
            }
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary_fill("Rename")).clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if confirm {
            form.touched = true;
            if !trimmed.is_empty() {
                if let Some(ws) = self.workspace() {
                    let path = form.path.clone();
                    self.spawn(ctx, move || {
                        match crate::workspaces::rename_spec(&ws, &path, &trimmed) {
                            Ok(()) => Work::Done {
                                toast: Ok("API Spec renamed".into()),
                                open: None,
                                close: true,
                                taken: false,
                            },
                            Err(e) => Work::Done {
                                toast: Err(format!("{e:#}")),
                                open: None,
                                close: false,
                                taken: false,
                            },
                        }
                    });
                }
            }
        }
        keep.then_some(Dialog::Rename(form))
    }

    /// Bruno's ConfirmApiSpecAction for Remove and Delete.
    fn confirm_dialog(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        delete: bool,
    ) -> Option<Dialog> {
        let name = self.spec(&path).map(|s| s.name.clone()).unwrap_or_default();
        let unsaved = self.dirty(&path);
        let (title, question, note, unsaved_text, button) = if delete {
            (
                "Delete API Spec",
                "Are you sure you want to delete the following API Spec?",
                "The file will be moved to the trash from the above location.",
                "You have unsaved changes in this spec. Deleting it will discard them.",
                "Delete",
            )
        } else {
            (
                "Remove API Spec",
                "Are you sure you want to remove the following API Spec from this workspace?",
                "The file stays on disk at the above location and can be opened again later.",
                "You have unsaved changes in this spec. Removing it from the workspace will discard them.",
                "Remove",
            )
        };
        let trash = !delete || crate::wsops::TRASH_AVAILABLE;
        let mut keep = true;
        let mut confirm = false;
        let modal = Modal::new(Id::new(("confirm-api-spec", delete))).show(ctx, |ui| {
            ui.set_width(420.);
            ui.label(RichText::new(title).size(15.).strong());
            ui.add_space(8.);
            ui.label(question);
            ui.add_space(8.);
            Frame::new()
                .fill(lift())
                .corner_radius(4)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&name).strong());
                    ui.label(
                        RichText::new(path.display().to_string())
                            .size(11.)
                            .color(muted()),
                    );
                });
            ui.add_space(8.);
            ui.label(RichText::new(note).size(12.).color(muted()));
            if unsaved {
                ui.add_space(8.);
                warning_banner(ui, unsaved_text);
            }
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui
                    .add_enabled(trash, danger_fill(button))
                    .on_disabled_hover_text(
                        "Moving files to the Recycle Bin is not available in this version",
                    );
                if r.clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        });
        if modal.should_close() {
            keep = false;
        }
        if confirm {
            if let Some(ws) = self.workspace() {
                if self.open.as_ref() == Some(&path) {
                    self.close_page();
                }
                if let Some(l) = self.files.get_mut(&path) {
                    l.draft = None;
                }
                let target = path.clone();
                self.spawn(ctx, move || {
                    let toast = if delete {
                        match super::delete(&ws, &target) {
                            Ok(true) => Ok("API Spec deleted".into()),
                            Ok(false) => {
                                Err("API Spec deleted, but workspace.yml could not be updated"
                                    .into())
                            }
                            Err(e) => Err(format!("{e:#}")),
                        }
                    } else {
                        crate::workspaces::remove_spec(&ws, &target)
                            .map(|_| "API Spec removed from workspace".into())
                            .map_err(|_| "An error occurred while removing the API Spec".into())
                    };
                    Work::Done {
                        toast,
                        open: None,
                        close: true,
                        taken: false,
                    }
                });
            }
        }
        keep.then_some(if delete {
            Dialog::Delete(path)
        } else {
            Dialog::Remove(path)
        })
    }

    fn close_dialog(&mut self, ctx: &egui::Context, path: PathBuf) -> Option<Dialog> {
        let name = self.spec(&path).map(|s| s.name.clone()).unwrap_or_default();
        let mut choice = None;
        Modal::new(Id::new("api-spec-close")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.label(RichText::new("Unsaved changes").size(15.).strong());
            ui.add_space(8.);
            crate::theme::hold_on(ui, 26., warning());
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("You have unsaved changes in the API spec ");
                ui.label(RichText::new(&name).strong());
                ui.label(".");
            });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                if ui.add(danger_fill("Don't Save")).clicked() {
                    choice = Some(0);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary_fill("Save")).clicked() {
                        choice = Some(2);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(1);
                    }
                });
            });
        });
        match choice {
            Some(0) => {
                self.close_page();
                None
            }
            Some(1) => None,
            Some(2) => {
                // Closes once the save lands.
                self.save(ctx, &path);
                Some(Dialog::Close(path))
            }
            _ => Some(Dialog::Close(path)),
        }
    }
}

/// The right pane: the spec's title, version, servers and operations
/// (Bruno shows Swagger UI here, which needs a web engine, D3).
fn outline_ui(ui: &mut Ui, outline: Option<&OutlineResult>) {
    match outline {
        None => {
            ui.add_space(20.);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Generating preview…").color(muted()));
            });
        }
        Some(Err(message)) => {
            ui.add_space(20.);
            ui.label(RichText::new(*message).color(muted()));
        }
        Some(Ok(outline)) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&outline.title).size(18.).strong());
                if !outline.version.is_empty() {
                    ui.label(RichText::new(&outline.version).size(11.).color(muted()));
                }
            });
            if !outline.servers.is_empty() {
                ui.add_space(8.);
                ui.label(RichText::new("Servers").strong());
                for (url, about) in &outline.servers {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(url).monospace());
                        if !about.is_empty() {
                            ui.label(RichText::new(about).color(muted()));
                        }
                    });
                }
            }
            ui.add_space(10.);
            let row = 20.;
            ScrollArea::vertical()
                .id_salt("api-spec-operations")
                .auto_shrink([false, false])
                .show_rows(ui, row, outline.ops.len(), |ui, range| {
                    for op in &outline.ops[range] {
                        ui.horizontal(|ui| {
                            let colour = method_color(&op.method);
                            ui.add_sized(
                                vec2(60., 18.),
                                Label::new(
                                    RichText::new(&op.method).monospace().strong().color(colour),
                                ),
                            );
                            ui.label(RichText::new(&op.path).monospace());
                            if !op.summary.is_empty() {
                                ui.label(RichText::new(&op.summary).color(muted()));
                            }
                        });
                    }
                });
        }
    }
}
