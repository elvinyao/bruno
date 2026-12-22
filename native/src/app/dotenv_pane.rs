//! The ".env Files" section of the environments settings and its details
//! pane, after Bruno's EnvironmentList, DotEnvFileDetails and
//! DotEnvFileEditor: inline create, Use / In use, Table and Raw views, Save,
//! Reset and Delete.
use super::{env_dialogs::EnvDialog, env_space::Space, *};
use crate::dotenvrows::{self, Doc};
use std::time::{Duration, Instant};

const ROW: f32 = 34.;

#[derive(Default)]
pub(super) struct Pane {
    pub(super) expanded: bool,
    /// The inline create row: name, focus request and error.
    creating: Option<(String, bool, Option<String>)>,
    /// The open file; the details pane shows it instead of an environment.
    pub(super) doc: Option<Doc>,
    /// Whether the open file exists on disk.
    exists: bool,
    /// The view the next file opens in.
    raw_view: bool,
    checked: Option<Instant>,
    error: Option<String>,
    revision: u64,
}

impl Pane {
    pub(super) fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(Doc::dirty)
    }

    pub(super) fn open_name(&self) -> Option<&str> {
        self.doc.as_ref().map(|d| d.name.as_str())
    }

    fn open(&mut self, name: &str, text: Option<String>) {
        self.exists = text.is_some();
        self.doc = Some(Doc::new(name, text.unwrap_or_default(), self.raw_view));
        self.error = None;
        self.checked = Some(Instant::now());
        self.revision += 1;
        self.expanded = true;
    }

    /// Back to the environment details.
    pub(super) fn close(&mut self) {
        self.doc = None;
        self.error = None;
    }
}

pub(super) enum DotAction {
    Open(String),
    Use(String),
    StartCreate,
    Create(String),
}

/// A count badge beside a section title.
fn badge(ui: &mut Ui, count: usize) {
    let text = ui
        .painter()
        .layout_no_wrap(count.to_string(), FontId::proportional(10.), muted());
    let size = vec2((text.size().x + 10.).max(18.), 16.);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 8, lift());
    ui.painter()
        .galley(rect.center() - text.size() / 2., text, muted());
}

/// The two-button Table / Raw switch.
fn view_toggle(ui: &mut Ui, raw: bool) -> Option<bool> {
    let mut choice = None;
    Frame::new()
        .fill(rail())
        .corner_radius(6)
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (label, value) in [("Table", false), ("Raw", true)] {
                let selected = raw == value;
                let text =
                    RichText::new(label)
                        .size(12.)
                        .color(if selected { ink() } else { muted() });
                let button = Button::new(text)
                    .fill(if selected { bg() } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .corner_radius(4)
                    .min_size(vec2(48., 22.));
                if ui.add(button).clicked() && !selected {
                    choice = Some(value);
                }
            }
        });
    choice
}

impl App {
    fn dotenv_in_use(&self) -> &str {
        self.c.selection.dotenv.as_deref().unwrap_or(".env")
    }

    /// The section in the list column. `width` is the column's width.
    pub(super) fn dotenv_section(&mut self, ui: &mut Ui, width: f32) -> Option<DotAction> {
        let mut action = None;
        let files = self.c.sidebar.tree.dotenv.clone();
        let collection = self.env_space == Space::Collection;
        let in_use = self.dotenv_in_use().to_owned();
        let pane = &mut self.c.dotenv_pane;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let (rect, header) = ui.allocate_exact_size(vec2(width - 24., 24.), Sense::click());
            let chevron = if pane.expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            chevron.paint(ui, rect.left_center() + vec2(6., 0.), 11., muted());
            let title = ui.painter().text(
                rect.left_center() + vec2(16., 0.),
                Align2::LEFT_CENTER,
                ".ENV FILES",
                bold(11.),
                muted(),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(title.right() + 6., rect.center().y - 8.),
                vec2(40., 16.),
            )));
            badge(&mut child, files.len());
            header.widget_info(|| {
                WidgetInfo::labeled(WidgetType::CollapsingHeader, true, ".env Files")
            });
            if header.clicked() {
                pane.expanded = !pane.expanded;
            }
            if Icon::Plus.button(ui, "Create .env file").clicked() {
                action = Some(DotAction::StartCreate);
            }
        });
        if !pane.expanded {
            return action;
        }
        let open = pane.open_name().map(str::to_owned);
        for name in &files {
            let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
            let is_open = open.as_deref() == Some(name.as_str());
            let inside = ui.rect_contains_pointer(rect);
            let fill = if is_open {
                lift()
            } else if inside {
                rail()
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 4, fill);
            let font = if is_open {
                bold(13.)
            } else {
                FontId::proportional(13.)
            };
            ui.painter_at(Rect::from_min_max(rect.min, rect.max - vec2(56., 0.)))
                .text(
                    rect.left_center() + vec2(9., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    font,
                    ink(),
                );
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, is_open, name)
            });
            if collection {
                let tag =
                    Rect::from_center_size(rect.right_center() - vec2(28., 0.), vec2(48., 20.));
                if *name == in_use {
                    ui.painter()
                        .rect_filled(tag, 10, green().gamma_multiply(0.14));
                    ui.painter().text(
                        tag.center(),
                        Align2::CENTER_CENTER,
                        "In use",
                        FontId::proportional(11.),
                        green(),
                    );
                } else if inside {
                    let id = ui.id().with(("dotenv-use", name));
                    let use_button = ui.interact(tag, id, Sense::click());
                    if use_button.hovered() {
                        ui.painter().rect_filled(tag, 10, edge());
                    }
                    ui.painter().text(
                        tag.center(),
                        Align2::CENTER_CENTER,
                        "Use",
                        FontId::proportional(11.),
                        accent(),
                    );
                    use_button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Use"));
                    let tip = format!("Use {name} for {{{{process.env.*}}}} in this collection");
                    if use_button.on_hover_text(tip).clicked() {
                        action = Some(DotAction::Use(name.clone()));
                        continue;
                    }
                }
            }
            if response.clicked() {
                action = Some(DotAction::Open(name.clone()));
            }
        }
        if let Some((text, focus, error)) = &mut pane.creating {
            let mut submit = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let id = ui.id().with("dotenv-name");
                let input = ui.add(TextEdit::singleline(text).id(id).desired_width(width - 52.));
                if std::mem::take(focus) {
                    input.request_focus();
                    // Start after the fixed prefix.
                    if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                        let end = text::CCursor::new(text.chars().count());
                        state
                            .cursor
                            .set_char_range(Some(text::CCursorRange::one(end)));
                        state.store(ui.ctx(), id);
                    }
                }
                if input.changed() {
                    dotenvrows::keep_prefix(text);
                    *error = None;
                }
                let save = Icon::Check.button(ui, "Create");
                let close = Icon::X.button(ui, "Cancel");
                let hovered = save.hovered() || close.hovered();
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                submit = save.clicked() || enter;
                // Escape or a click elsewhere cancels.
                cancel = close.clicked() || (input.lost_focus() && !enter && !hovered);
            });
            if let Some(error) = error {
                ui.colored_label(red(), error.as_str());
            }
            if cancel {
                pane.creating = None;
            } else if submit {
                action = Some(DotAction::Create(text.clone()));
            }
        } else if files.is_empty() {
            ui.add_space(4.);
            ui.weak("No .env files");
        }
        action
    }

    pub(super) fn dotenv_action(&mut self, action: DotAction) {
        let Some(root) = self.dotenv_root() else {
            return;
        };
        let busy = self.c.env_editor.dirty() || self.c.dotenv_pane.dirty();
        match action {
            DotAction::Open(name) => {
                if self.c.dotenv_pane.open_name() == Some(name.as_str()) {
                    return;
                }
                if busy {
                    self.open_env_dialog(EnvDialog::ConfirmSwitch);
                    return;
                }
                match crate::dotenv::read_file(&root, &name) {
                    Ok(text) => self.c.dotenv_pane.open(&name, Some(text)),
                    Err(error) => self.toasts.error(format!("{error:#}")),
                }
            }
            DotAction::Use(name) => {
                self.c.selection.dotenv = (name != ".env").then_some(name);
            }
            DotAction::StartCreate => {
                if busy {
                    self.open_env_dialog(EnvDialog::ConfirmSwitch);
                } else {
                    self.c.dotenv_pane.expanded = true;
                    self.c.dotenv_pane.creating = Some((".env".into(), true, None));
                }
            }
            DotAction::Create(name) => {
                let files = &self.c.sidebar.tree.dotenv;
                if let Some(error) = dotenvrows::file_name_error(&name, files) {
                    if let Some(creating) = &mut self.c.dotenv_pane.creating {
                        creating.2 = Some(error.into());
                    }
                    return;
                }
                match crate::dotenv::write_file(&root, &name, None, "") {
                    Ok(text) => {
                        self.toasts.success(format!("{name} file created!"));
                        self.c.dotenv_pane.creating = None;
                        self.dotenv_listed(&name, true);
                        self.c.dotenv_pane.open(&name, Some(text));
                    }
                    Err(error) => self.toasts.error(format!("{error:#}")),
                }
            }
        }
    }

    /// Keep the file list current after a create or delete here.
    fn dotenv_listed(&mut self, name: &str, present: bool) {
        let files = &mut self.c.sidebar.tree.dotenv;
        match (files.binary_search(&name.to_owned()), present) {
            (Err(i), true) => files.insert(i, name.to_owned()),
            (Ok(i), false) => {
                files.remove(i);
            }
            _ => {}
        }
        self.c.monitor.last = None;
        self.global.rescan();
    }

    pub(super) fn delete_dotenv(&mut self, name: &str) {
        let Some(root) = self.dotenv_root() else {
            return;
        };
        match crate::dotenv::delete_file(&root, name) {
            Ok(()) => {
                self.toasts.success(format!("{name} file deleted!"));
                self.dotenv_listed(name, false);
                if self.c.dotenv_pane.open_name() == Some(name) {
                    self.c.dotenv_pane.close();
                    if let Some(next) = self.c.sidebar.tree.dotenv.first().cloned() {
                        if let Ok(text) = crate::dotenv::read_file(&root, &next) {
                            self.c.dotenv_pane.open(&next, Some(text));
                        }
                    }
                }
            }
            Err(error) => self.toasts.error(format!("{error:#}")),
        }
    }

    /// Bruno's "Manage .env files": the settings page with the file in use
    /// open, or a new `.env` to fill in when there is none.
    pub(super) fn manage_dotenv(&mut self) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        self.c.page = Page::Overview;
        self.c.collection_section = collection::Section::Environments;
        let pane = &mut self.c.dotenv_pane;
        pane.expanded = true;
        if pane.dirty() || self.c.env_editor.dirty() {
            return;
        }
        let files = &self.c.sidebar.tree.dotenv;
        let in_use = self.c.selection.dotenv.as_deref().unwrap_or(".env");
        let name = files
            .iter()
            .find(|f| *f == in_use)
            .or(files.first())
            .cloned();
        match name {
            Some(name) => match crate::dotenv::read_file(&root, &name) {
                Ok(text) => pane.open(&name, Some(text)),
                Err(error) => self.toasts.error(format!("{error:#}")),
            },
            None => pane.open(".env", None),
        }
    }

    pub(super) fn save_dotenv(&mut self) {
        let Some(root) = self.dotenv_root() else {
            return;
        };
        let pane = &mut self.c.dotenv_pane;
        let Some(doc) = &mut pane.doc else {
            return;
        };
        let text = if doc.raw_view {
            doc.raw.clone()
        } else {
            match doc.table_text() {
                Some(text) => text,
                None => {
                    for row in &mut doc.rows {
                        row.touched = true;
                    }
                    self.toasts
                        .error("Please fix validation errors before saving");
                    return;
                }
            }
        };
        let original = pane.exists.then(|| doc.saved.clone());
        match crate::dotenv::write_file(&root, &doc.name, original.as_deref(), &text) {
            Ok(written) => {
                let created = !pane.exists;
                let name = doc.name.clone();
                doc.saved_as(written);
                pane.exists = true;
                pane.error = None;
                pane.revision += 1;
                self.toasts.success("Changes saved successfully");
                if created {
                    self.dotenv_listed(&name, true);
                }
                if self.env_space == Space::Collection && name == self.dotenv_in_use() {
                    if let Err(error) = self.reset_session() {
                        self.error = Some(error.to_string());
                    }
                }
            }
            Err(error) => {
                self.toasts
                    .error("An error occurred while saving the changes");
                pane.error = Some(format!("{error:#}"));
            }
        }
    }

    /// Reread the open file when it changed on disk and has no edits.
    fn reload_dotenv(&mut self, root: &Path) {
        let pane = &mut self.c.dotenv_pane;
        if pane.dirty() || !pane.exists {
            return;
        }
        if pane
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        pane.checked = Some(Instant::now());
        let Some(doc) = &mut pane.doc else {
            return;
        };
        match crate::dotenv::read_file(root, &doc.name) {
            Ok(text) if text != doc.saved => {
                doc.saved_as(text);
                pane.revision += 1;
            }
            Ok(_) => {}
            Err(_) => pane.close(),
        }
    }

    /// The details pane for the open .env file.
    pub(super) fn dotenv_details(&mut self, ui: &mut Ui) {
        let Some(root) = self.dotenv_root() else {
            return;
        };
        self.reload_dotenv(&root);
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        let pane = &mut self.c.dotenv_pane;
        let exists = pane.exists;
        let revision = pane.revision;
        let Some(doc) = &mut pane.doc else {
            return;
        };
        let mut delete = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&doc.name).font(bold(16.)));
            if doc.dirty() {
                ui.add_space(2.);
                let (r, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.5, accent());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if exists {
                    delete = Icon::Trash.button(ui, "Delete .env file").clicked();
                    ui.add_space(4.);
                    if let Some(raw) = view_toggle(ui, doc.raw_view) {
                        doc.set_raw_view(raw);
                    }
                }
            });
        });
        pane.raw_view = doc.raw_view;
        ui.add_space(10.);
        let mut save = false;
        let mut reset = false;
        let salt = ("dotenv", doc.name.clone(), revision);
        ui.push_id(salt, |ui| {
            if doc.raw_view {
                ScrollArea::vertical()
                    .id_salt("dotenv-raw")
                    .max_height((ui.available_height() - 56.).max(160.))
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut doc.raw)
                                .code_editor()
                                .desired_rows(14)
                                .desired_width(f32::INFINITY),
                        );
                    });
            } else {
                if !exists && doc.rows.len() == 1 {
                    ui.add_space(24.);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No .env File").font(bold(15.)));
                        ui.weak("Add a variable below to create a .env file in this location.");
                    });
                    ui.add_space(16.);
                }
                table(ui, doc);
            }
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                save = primary(ui, "Save").clicked();
                reset = ui.add_enabled(doc.dirty(), Button::new("Reset")).clicked();
            });
        });
        if reset {
            doc.reset();
            pane.revision += 1;
        }
        if let Some(error) = &pane.error {
            ui.colored_label(red(), error);
        }
        if delete {
            let name = doc.name.clone();
            self.open_env_dialog(EnvDialog::DeleteDotEnv { name });
        }
        let shortcut = ui.input_mut(|i| crate::prefs::keymap::consume(i, "save"));
        if save || shortcut {
            self.save_dotenv();
        }
    }
}

/// The Name / Value table with a trailing empty row.
fn table(ui: &mut Ui, doc: &mut Doc) {
    let width = ui.available_width().max(360.);
    let name_width = (width * 0.34).clamp(140., 320.);
    let (header, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(
        header,
        CornerRadius {
            nw: 5,
            ne: 5,
            ..Default::default()
        },
        rail(),
    );
    for (x, label) in [(10., "Name"), (name_width + 10., "Value")] {
        painter.text(
            pos2(header.left() + x, header.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            muted(),
        );
    }
    let mut area = header;
    let mut remove = None;
    let mut grew = None;
    let count = doc.rows.len();
    for index in 0..count {
        let error = doc.row_error(index);
        let last = index + 1 == count;
        let row = &mut doc.rows[index];
        let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
        area = area.union(rect);
        painter.hline(rect.x_range(), rect.top(), Stroke::new(1_f32, lift()));
        let room = if error.is_some() && row.touched {
            30.
        } else {
            12.
        };
        let name_rect =
            Rect::from_min_size(rect.min + vec2(6., 4.), vec2(name_width - room, ROW - 8.));
        let name = ui.put(
            name_rect,
            TextEdit::singleline(&mut row.name)
                .hint_text(if last { "Name" } else { "" })
                .frame(false)
                .vertical_align(Align::Center),
        );
        if name.changed() {
            grew = Some(index);
        }
        if name.lost_focus() {
            row.touched = true;
        }
        if let (Some(error), true) = (error, row.touched) {
            let at = pos2(rect.left() + name_width - 14., rect.center().y);
            let icon = ui.interact(
                Rect::from_center_size(at, vec2(18., 18.)),
                ui.id().with(("dotenv-error", index)),
                Sense::hover(),
            );
            Icon::AlertTriangle.paint(ui, at, 14., red());
            icon.on_hover_text(error);
        }
        let value_rect = Rect::from_min_max(
            pos2(rect.left() + name_width + 6., rect.top() + 4.),
            pos2(rect.right() - 36., rect.bottom() - 4.),
        );
        ui.put(
            value_rect,
            TextEdit::singleline(&mut row.value)
                .hint_text(if last { "Value" } else { "" })
                .frame(false)
                .vertical_align(Align::Center),
        );
        if !(last && row.name.trim().is_empty()) {
            let at = Rect::from_center_size(rect.right_center() - vec2(18., 0.), vec2(22., 22.));
            if ui
                .put(at, |ui: &mut Ui| Icon::Trash.button(ui, "Delete"))
                .clicked()
            {
                remove = Some(index);
            }
        }
    }
    painter.vline(
        area.left() + name_width,
        area.y_range(),
        Stroke::new(1_f32, lift()),
    );
    painter.rect_stroke(area, 6, Stroke::new(1_f32, lift()), StrokeKind::Inside);
    if let Some(index) = grew {
        doc.name_changed(index);
    }
    if let Some(index) = remove {
        doc.remove(index);
    }
}
