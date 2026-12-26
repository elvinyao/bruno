//! Bruno's gRPC URL-bar dropdowns (`MethodDropdown`, `ProtoFileDropdown`
//! with its Proto Files and Import Paths tabs) and the message list of
//! `GrpcBody`.
use super::{collection::Collection, document::Row, sample, wire::Method, Workspace};
use crate::{
    theme::{muted, palette, red, Icon},
    toast::Kind as Toast,
};
use eframe::egui::{
    self, Color32, Key, Popup, PopupCloseBehavior, RichText, ScrollArea, Sense, TextEdit, Ui,
};
use std::path::Path;
use tokio::runtime::Runtime;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ProtoTab {
    #[default]
    Files,
    Imports,
}

/// A collection proto file: stored path, file name, whether it exists.
pub(super) type ProtoFile = (String, String, bool);
/// A collection import path: stored path, enabled, whether it exists.
pub(super) type ImportPath = (String, bool, bool);

#[derive(Default)]
pub(super) struct State {
    /// Toasts raised where no context was at hand.
    pub toasts: Vec<(Toast, String)>,
    search: String,
    focus: Option<usize>,
    focus_search: bool,
    pub proto_tab: ProtoTab,
    /// The collection's lists, read once each time the dropdown opens.
    lists: Option<(Vec<ProtoFile>, Vec<ImportPath>)>,
    /// A message was just added: scroll the list to its end next frame,
    /// as Bruno's Add Message does.
    pub scroll_to_end: bool,
    /// The message list's scroll offset after the last frame.
    pub messages_offset: f32,
}

pub(super) fn read_lists(root: &Path) -> (Vec<ProtoFile>, Vec<ImportPath>) {
    let protobuf = crate::collconfig::read(root)
        .map(|config| config.protobuf)
        .unwrap_or_default();
    let files = protobuf
        .proto_files
        .into_iter()
        .map(|path| {
            let exists = crate::collconfig::proto_file_exists(root, &path);
            let name = crate::collconfig::resolved_name(root, &path);
            (path, name, exists)
        })
        .collect();
    let imports = protobuf
        .import_paths
        .into_iter()
        .map(|p| {
            let exists = crate::collconfig::import_path_exists(root, &p.path);
            (p.path, p.enabled, exists)
        })
        .collect();
    (files, imports)
}

/// What the method trigger shows: Bruno's `path.split('.').at(-1)`.
pub(super) fn short_name(path: &str) -> &str {
    path.rsplit('.')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

/// Service and method name of a path such as `/pkg.Svc/Call`.
fn split_path(path: &str) -> (&str, &str) {
    let rest = path.strip_prefix('/').unwrap_or(path);
    let mut parts = rest.split('/');
    let service = parts.next().filter(|s| !s.is_empty()).unwrap_or("Default");
    let method = parts.next().unwrap_or(path);
    (service, method)
}

/// fast-fuzzy's `normalize` (ignoreCase, ignoreSymbols,
/// normalizeWhitespace): lower case, ASCII symbols dropped, whitespace runs
/// as one space, no space at either end.
fn fuzzy_normal(text: &str) -> Vec<char> {
    const SYMBOLS: &str = "`~!@#$%^&*()-=_+{}[]|\\;':\",./<>?";
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    let mut last_space = true;
    for c in text.to_lowercase().chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else if !SYMBOLS.contains(c) {
            out.push(c);
            last_space = false;
        }
    }
    while out.last() == Some(&' ') {
        out.pop();
    }
    out
}

/// fast-fuzzy's Sellers search with Damerau edits: the fewest edits that
/// turn `term` into some substring of `text`, and where that substring
/// starts (the earliest among the best).
fn sellers(term: &[char], text: &[char]) -> (usize, usize) {
    let n = term.len();
    // Column-major rows: rows[j][i] = edits for term[..i] ending at text[..j].
    let mut prev2: Vec<(usize, usize)> = Vec::new();
    let mut prev: Vec<(usize, usize)> = (0..=n).map(|i| (i, 0)).collect();
    let mut best = (prev[n].0, 0);
    for j in 1..=text.len() {
        let mut row = vec![(0, j); n + 1];
        for i in 1..=n {
            let cost = usize::from(term[i - 1] != text[j - 1]);
            let mut cell = (prev[i - 1].0 + cost, prev[i - 1].1);
            if prev[i].0 + 1 < cell.0 {
                cell = (prev[i].0 + 1, prev[i].1);
            }
            if row[i - 1].0 + 1 < cell.0 {
                cell = (row[i - 1].0 + 1, row[i - 1].1);
            }
            if i > 1
                && j > 1
                && term[i - 1] == text[j - 2]
                && term[i - 2] == text[j - 1]
                && prev2[i - 2].0 + 1 < cell.0
            {
                cell = (prev2[i - 2].0 + 1, prev2[i - 2].1);
            }
            row[i] = cell;
        }
        if row[n].0 < best.0 || (row[n].0 == best.0 && row[n].1 < best.1) {
            best = row[n];
        }
        prev2 = std::mem::replace(&mut prev, row);
    }
    best
}

/// Bruno's method search: fast-fuzzy's `search(query, methods, { keySelector:
/// path })` with its defaults. Query and path are normalised (case,
/// symbols such as `/` and `.`, spaces), a method matches when the query
/// is within a few edits of some part of its path (score `1 - edits /
/// query length` at least 0.6), and results come best score first, then
/// earliest match, then shortest path.
pub(super) fn filter<'a>(methods: &'a [Method], query: &str) -> Vec<&'a Method> {
    let keys: Vec<&str> = methods.iter().map(|m| m.path.as_str()).collect();
    fuzzy_search(query, &keys)
        .into_iter()
        .map(|i| &methods[i])
        .collect()
}

/// fast-fuzzy's `search(query, items, { keySelector })` with its defaults,
/// over each item's key: the indices of the keys within a few edits of
/// the query (score at least 0.6), best score first, then earliest match,
/// then shortest key. An empty query keeps every item in order.
pub(crate) fn fuzzy_search(query: &str, keys: &[&str]) -> Vec<usize> {
    const THRESHOLD: f64 = 0.6;
    let term = fuzzy_normal(query);
    if term.is_empty() {
        return (0..keys.len()).collect();
    }
    let mut scored: Vec<(f64, usize, usize, usize)> = keys
        .iter()
        .enumerate()
        .filter_map(|(index, key)| {
            let (edits, start) = sellers(&term, &fuzzy_normal(key));
            let score = 1. - edits as f64 / term.len() as f64;
            (score >= THRESHOLD).then_some((score, start, key.len(), index))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    scored.into_iter().map(|s| s.3).collect()
}

/// Methods grouped by service, in first-seen order.
pub(super) fn group<'a>(methods: &[&'a Method]) -> Vec<(&'a str, Vec<&'a Method>)> {
    let mut groups: Vec<(&str, Vec<&Method>)> = Vec::new();
    for &method in methods {
        let (service, _) = split_path(&method.path);
        match groups.iter_mut().find(|(name, _)| *name == service) {
            Some((_, list)) => list.push(method),
            None => groups.push((service, vec![method])),
        }
    }
    groups
}

fn kind_color(kind: &str) -> Color32 {
    let p = palette();
    match kind {
        "client-streaming" => p.post,
        "server-streaming" => p.put,
        "bidi-streaming" => p.gql,
        _ => p.get,
    }
}

fn kind_dot(ui: &mut Ui, kind: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10., 10.), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), 4., kind_color(kind));
}

impl Workspace {
    /// Bruno's `MethodDropdown`; returns the method path picked.
    pub(super) fn method_picker(&mut self, ui: &mut Ui) -> Option<String> {
        if self.methods.is_empty() {
            return None;
        }
        let selected = self.method().map(|m| (m.path.clone(), m.kind()));
        let label = match &selected {
            Some((path, _)) => format!("{}  ⏷", short_name(path)),
            None => "Select Method  ⏷".into(),
        };
        let trigger = ui
            .horizontal(|ui| {
                if let Some((_, kind)) = &selected {
                    kind_dot(ui, kind);
                }
                ui.button(label)
            })
            .inner;
        if trigger.clicked() {
            self.picker.search.clear();
            self.picker.focus = None;
            self.picker.focus_search = true;
        }
        let popup_id = Popup::default_response_id(&trigger);
        let mut picked = None;
        Popup::from_toggle_button_response(&trigger)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .width(320.)
            .show(|ui| {
                let search = ui.add(
                    TextEdit::singleline(&mut self.picker.search)
                        .hint_text("Search")
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.picker.focus_search) {
                    search.request_focus();
                }
                if search.changed() {
                    self.picker.focus = (!self.picker.search.trim().is_empty()).then_some(0);
                }
                let filtered = filter(&self.methods, &self.picker.search);
                let groups = group(&filtered);
                let flat: Vec<&Method> = groups.iter().flat_map(|(_, list)| list.clone()).collect();
                if search.has_focus() && !flat.is_empty() {
                    let (down, up, enter) = ui.input_mut(|i| {
                        (
                            i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                            i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                            i.key_pressed(Key::Enter),
                        )
                    });
                    let focus = &mut self.picker.focus;
                    if down {
                        *focus = Some(focus.map_or(0, |i| (i + 1).min(flat.len() - 1)));
                    }
                    if up {
                        *focus = focus.and_then(|i| i.checked_sub(1));
                    }
                    if enter {
                        if let Some(method) = self.picker.focus.and_then(|i| flat.get(i)) {
                            picked = Some(method.path.clone());
                        }
                    }
                }
                if search.lost_focus()
                    && picked.is_none()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    if let Some(method) = self.picker.focus.and_then(|i| flat.get(i)) {
                        picked = Some(method.path.clone());
                    }
                }
                ui.add_space(4.);
                ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                    let mut index = 0;
                    for (service, list) in &groups {
                        ui.label(RichText::new(*service).small().strong().color(muted()));
                        for method in list {
                            let (_, name) = split_path(&method.path);
                            let is_selected =
                                selected.as_ref().is_some_and(|(p, _)| *p == method.path);
                            let focused = self.picker.focus == Some(index);
                            let row = ui
                                .horizontal(|ui| {
                                    kind_dot(ui, method.kind());
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(name).strong());
                                        ui.label(
                                            RichText::new(method.kind()).small().color(muted()),
                                        );
                                    });
                                })
                                .response
                                .interact(Sense::click());
                            if is_selected || focused || row.hovered() {
                                ui.painter().rect_filled(
                                    row.rect,
                                    4,
                                    ui.visuals().selection.bg_fill.gamma_multiply(0.35),
                                );
                            }
                            if focused {
                                row.scroll_to_me(None);
                            }
                            if row.clicked() {
                                picked = Some(method.path.clone());
                            }
                            index += 1;
                        }
                    }
                    if filtered.is_empty() {
                        ui.colored_label(muted(), "No methods found for the search term");
                    }
                });
            });
        if picked.is_some() {
            Popup::close_id(ui.ctx(), popup_id);
        }
        picked
    }

    /// Bruno's `ProtoFileDropdown`: the Mode switch, and the collection's
    /// proto files and import paths.
    pub(super) fn proto_picker(&mut self, ui: &mut Ui, rt: &Runtime, collection: &Collection) {
        let proto = self.doc.request.proto.trim().to_owned();
        let label = if self.reflection {
            "Using Reflection".to_owned()
        } else if proto.is_empty() {
            "Select Proto File".to_owned()
        } else {
            Path::new(&proto)
                .file_name()
                .map_or(proto.clone(), |n| n.to_string_lossy().into_owned())
        };
        let trigger = ui.button(format!("{label}  ⏷"));
        let popup_id = Popup::default_response_id(&trigger);
        let mut close = false;
        let shown = Popup::from_toggle_button_response(&trigger)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .width(340.)
            .show(|ui| {
                ui.horizontal(|ui| {
                    ui.label("Mode");
                    let mut reflection = self.reflection;
                    ui.selectable_value(&mut reflection, false, "Proto File");
                    ui.selectable_value(&mut reflection, true, "Reflection");
                    if reflection != self.reflection {
                        self.toggle_mode(rt, collection);
                    }
                });
                ui.separator();
                if self.reflection {
                    ui.colored_label(muted(), "Using server reflection to discover gRPC methods.");
                    return;
                }
                let root = collection.root.clone();
                let (files, imports) = self
                    .picker
                    .lists
                    .get_or_insert_with(|| root.as_deref().map(read_lists).unwrap_or_default())
                    .clone();
                ui.horizontal(|ui| {
                    let tab = &mut self.picker.proto_tab;
                    ui.selectable_value(
                        tab,
                        ProtoTab::Files,
                        format!("Proto Files ({})", files.len()),
                    );
                    ui.selectable_value(
                        tab,
                        ProtoTab::Imports,
                        format!("Import Paths ({})", imports.len()),
                    );
                });
                ui.add_space(4.);
                match self.picker.proto_tab {
                    ProtoTab::Files => {
                        close |= self.proto_files_tab(ui, rt, collection, &files);
                    }
                    ProtoTab::Imports => self.import_paths_tab(ui, collection, &imports),
                }
            });
        if shown.is_none() {
            self.picker.lists = None;
        }
        if close {
            Popup::close_id(ui.ctx(), popup_id);
        }
    }

    fn toggle_mode(&mut self, rt: &Runtime, collection: &Collection) {
        self.reflection = !self.reflection;
        if self.reflection {
            self.doc.request.proto.clear();
            self.methods.clear();
            if !self.doc.request.url.trim().is_empty() {
                self.reflect(rt, collection.clone(), false);
            }
        } else {
            self.methods.clear();
            self.doc.request.method.clear();
            self.doc.request.kind.clear();
        }
    }

    /// The header row of both tabs; true when the settings icon is pressed.
    fn settings_header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("From Collection Settings").small().strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Icon::Settings.button(ui, "Collection settings").clicked() {
                    self.open_protobuf_settings = true;
                }
            });
        });
    }

    fn warning(&mut self, ui: &mut Ui, text: &str, link: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(red(), text);
            if ui.link(link).clicked() {
                self.open_protobuf_settings = true;
            }
        });
    }

    /// Returns true when the dropdown should close.
    fn proto_files_tab(
        &mut self,
        ui: &mut Ui,
        rt: &Runtime,
        collection: &Collection,
        files: &[ProtoFile],
    ) -> bool {
        let mut close = false;
        if files.is_empty() {
            ui.colored_label(muted(), "No proto files configured in collection settings");
        } else {
            self.settings_header(ui);
            if files.iter().any(|(_, _, exists)| !exists) {
                self.warning(
                    ui,
                    "Some proto files could not be found.",
                    "Manage proto files",
                );
            }
            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                for (path, name, exists) in files {
                    let selected = self.doc.request.proto == *path;
                    let mut title = RichText::new(name).strong();
                    if !exists {
                        title = title.color(red());
                    }
                    let row = ui
                        .vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(title);
                                if !exists {
                                    ui.colored_label(red(), "⚠");
                                }
                            });
                            ui.label(RichText::new(path).small().color(muted()));
                        })
                        .response
                        .interact(if *exists {
                            Sense::click()
                        } else {
                            Sense::hover()
                        });
                    if selected || (row.hovered() && *exists) {
                        ui.painter().rect_filled(
                            row.rect,
                            4,
                            ui.visuals().selection.bg_fill.gamma_multiply(0.35),
                        );
                    }
                    if row.clicked() {
                        self.doc.request.proto.clone_from(path);
                        self.reflection = false;
                        self.methods.clear();
                        self.load(rt, collection.clone(), false);
                        close = true;
                    }
                }
            });
        }
        ui.add_space(4.);
        if ui.button("Browse for Proto File").clicked() {
            // The dialog runs off the UI thread; the file picked arrives
            // in [`Workspace::protobuf_picked`].
            self.browse_proto(ui.ctx(), collection);
            close = true;
        }
        close
    }

    /// The folder the proto file dialog starts in.
    fn proto_base(collection: &Collection) -> Option<std::path::PathBuf> {
        collection.root.clone().or_else(|| {
            collection
                .path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_owned)
        })
    }

    fn browse_proto(&mut self, ctx: &egui::Context, collection: &Collection) {
        let mut dialog = rfd::FileDialog::new().add_filter("Protocol Buffers", &["proto"]);
        if let Some(dir) = Self::proto_base(collection) {
            dialog = dialog.set_directory(dir);
        }
        crate::picker::open(ctx, proto_id(), move || dialog.pick_file());
    }

    /// The proto file and import path dialogs' answers.
    pub(super) fn protobuf_picked(
        &mut self,
        ctx: &egui::Context,
        rt: &Runtime,
        collection: &Collection,
    ) {
        if let Some(file) = crate::picker::answer::<std::path::PathBuf>(ctx, proto_id()) {
            self.proto_chosen(rt, collection, file);
        }
        if let Some(dir) = crate::picker::answer::<std::path::PathBuf>(ctx, import_id()) {
            self.import_chosen(collection, dir);
        }
    }

    fn proto_chosen(&mut self, rt: &Runtime, collection: &Collection, file: std::path::PathBuf) {
        let base = Self::proto_base(collection);
        // Picked here: allowed even outside the collection, on this machine.
        if let Some(dir) = &base {
            let _ = super::picked::remember(dir, &file);
        }
        let stored = match &collection.root {
            Some(root) => match add_to_collection(root, |protobuf| {
                let path = crate::collconfig::relative_path(root, &file);
                let added = protobuf.add_proto_file(path.clone());
                (path, added)
            }) {
                Ok((path, added)) => {
                    if added {
                        self.toast_later(Toast::Success, "Added proto file to collection");
                    } else {
                        self.toast_later(
                            Toast::Error,
                            "Proto file already exists in collection settings",
                        );
                    }
                    path
                }
                Err(e) => {
                    self.toast_later(Toast::Error, format!("Failed to add proto file: {e:#}"));
                    return;
                }
            },
            None => {
                let file = bruno_files::paths::canonical(&file).unwrap_or(file);
                base.as_deref()
                    .and_then(|dir| bruno_files::paths::relative_to(&file, dir))
                    .unwrap_or(file)
                    .to_string_lossy()
                    .into_owned()
            }
        };
        self.doc.request.proto = stored;
        self.reflection = false;
        self.methods.clear();
        self.picker.lists = None;
        self.load(rt, collection.clone(), false);
    }

    fn import_paths_tab(&mut self, ui: &mut Ui, collection: &Collection, imports: &[ImportPath]) {
        if imports.is_empty() {
            ui.colored_label(muted(), "No import paths configured in collection settings");
        } else {
            self.settings_header(ui);
            if imports.iter().any(|(_, _, exists)| !exists) {
                self.warning(
                    ui,
                    "Some import paths could not be found.",
                    "Manage import paths",
                );
            }
            let mut toggled = None;
            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                for (index, (path, enabled, exists)) in imports.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let mut on = *enabled;
                        let tip = if on {
                            "Import path enabled"
                        } else {
                            "Import path disabled"
                        };
                        if ui
                            .add_enabled(*exists, egui::Checkbox::without_text(&mut on))
                            .on_hover_text(tip)
                            .changed()
                        {
                            toggled = Some((index, on));
                        }
                        let mut text = RichText::new(path).monospace();
                        if !exists {
                            text = text.color(red());
                        }
                        ui.label(text);
                        if !exists {
                            ui.colored_label(red(), "⚠");
                        }
                    });
                }
            });
            if let (Some((index, on)), Some(root)) = (toggled, &collection.root) {
                match add_to_collection(root, |protobuf| {
                    if let Some(row) = protobuf.import_paths.get_mut(index) {
                        row.enabled = on;
                    }
                }) {
                    Ok(()) => {
                        let state = if on { "enabled" } else { "disabled" };
                        self.toast_later(Toast::Success, format!("Import path {state}"));
                    }
                    Err(e) => {
                        self.toast_later(
                            Toast::Error,
                            format!("Failed to toggle import path: {e:#}"),
                        );
                    }
                }
                self.picker.lists = None;
            }
        }
        ui.add_space(4.);
        if ui.button("Browse for Import Path").clicked() {
            self.browse_import(ui.ctx(), collection);
        }
    }

    fn browse_import(&mut self, ctx: &egui::Context, collection: &Collection) {
        let Some(root) = &collection.root else {
            self.toast_later(
                Toast::Error,
                "Failed to add import path: Open the request in a collection",
            );
            return;
        };
        let dialog = rfd::FileDialog::new().set_directory(root);
        crate::picker::open(ctx, import_id(), move || dialog.pick_folder());
    }

    fn import_chosen(&mut self, collection: &Collection, dir: std::path::PathBuf) {
        let Some(root) = &collection.root else {
            return;
        };
        let _ = super::picked::remember(root, &dir);
        match add_to_collection(root, |protobuf| {
            protobuf.add_import_path(crate::collconfig::relative_path(root, &dir))
        }) {
            Ok(true) => self.toast_later(Toast::Success, "Added import path to collection"),
            Ok(false) => self.toast_later(
                Toast::Error,
                "Failed to add import path: Import path already exists",
            ),
            Err(e) => self.toast_later(Toast::Error, format!("Failed to add import path: {e:#}")),
        }
        self.picker.lists = None;
    }

    /// Bruno's `GrpcBody`: one message for unary and server-streaming
    /// methods, a list with Add Message for client and bidi streaming.
    pub(super) fn edit_messages(&mut self, ui: &mut Ui) {
        let streaming = self.client_streaming();
        let active = self.job.as_ref().and_then(|job| job.input.clone());
        let input = self.method().map(|m| m.descriptor.input());
        let prettify = ui.input_mut(|i| crate::prefs::keymap::consume(i, "prettify"));
        let rows = &mut self.doc.request.messages;
        if rows.is_empty() {
            ui.colored_label(muted(), "No gRPC messages available");
            if ui.button("Add Message").clicked() {
                rows.push(Row::message(1));
            }
            return;
        }
        let scroll_to_end = std::mem::take(&mut self.picker.scroll_to_end);
        let mut added = false;
        let shown = if streaming { rows.len() } else { 1 };
        let mut delete = None;
        let mut toasts = Vec::new();
        let height = if shown > 1 {
            (ui.available_height() / shown as f32).clamp(120., 260.)
        } else {
            ui.available_height() - 28.
        };
        let focused = &mut self.focused_message;
        if prettify {
            let index = (*focused).min(shown - 1);
            prettify_message(&mut rows[index], &mut toasts);
        }
        let scroll = ScrollArea::vertical()
            .id_salt("grpc-messages")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, row) in rows.iter_mut().enumerate().take(shown) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Message {}", index + 1)).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if index > 0 && Icon::Trash.button(ui, "Delete message").clicked() {
                                delete = Some(index);
                            }
                            if streaming {
                                let tip = if active.is_some() {
                                    "Send message"
                                } else {
                                    "Connection not active"
                                };
                                let send = ui
                                    .add_enabled_ui(active.is_some(), |ui| {
                                        Icon::Send.button(ui, tip)
                                    })
                                    .inner;
                                if send.clicked() {
                                    if let Some(input) = &active {
                                        if let Err(e) = input.try_send(row.value.clone()) {
                                            toasts.push((
                                                Toast::Error,
                                                format!("Message not sent: {e}"),
                                            ));
                                        }
                                    }
                                }
                            }
                            if Icon::Refresh.button(ui, "Generate sample").clicked() {
                                match &input {
                                    Some(input) => {
                                        row.value = sample::message(input, &mut sample::Rng::new());
                                        toasts.push((
                                            Toast::Success,
                                            "Sample message generated".into(),
                                        ));
                                    }
                                    None => toasts.push((
                                        Toast::Error,
                                        "Method path not found in request".into(),
                                    )),
                                }
                            }
                            if ui.small_button("Format JSON").clicked() {
                                prettify_message(row, &mut toasts);
                            }
                        });
                    });
                    let editor = ui
                        .push_id(("grpc-body", index), |ui| {
                            ui.set_min_height(height.max(80.));
                            crate::codeedit::code(
                                ui,
                                &mut row.value,
                                "",
                                crate::codeedit::Mode::Json,
                            );
                        })
                        .response;
                    if ui.rect_contains_pointer(editor.rect)
                        && ui.input(|i| i.pointer.any_pressed())
                    {
                        *focused = index;
                    }
                    ui.separator();
                }
                if streaming && ui.button("Add Message").clicked() {
                    rows.push(Row::message(rows.len() + 1));
                    added = true;
                }
                if scroll_to_end {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            });
        self.picker.messages_offset = scroll.state.offset.y;
        if added {
            self.picker.scroll_to_end = true;
            ui.ctx().request_repaint();
        }
        if let Some(index) = delete {
            rows.remove(index);
            *focused = (*focused).min(rows.len().saturating_sub(1));
        }
        self.picker.toasts.extend(toasts);
    }
}

pub(super) fn prettify_message(row: &mut Row, toasts: &mut Vec<(Toast, String)>) {
    match crate::prettify::json(&row.value) {
        Some(pretty) => row.value = pretty,
        None => toasts.push((
            Toast::Error,
            "Unable to prettify. Invalid JSON format.".into(),
        )),
    }
}

/// Change the collection's Protobuf settings and save them.
fn add_to_collection<T>(
    root: &Path,
    change: impl FnOnce(&mut crate::collconfig::Protobuf) -> T,
) -> anyhow::Result<T> {
    let mut file = crate::collconfig::ConfigFile::open(root)?;
    let result = change(&mut file.config.protobuf);
    file.save()?;
    Ok(result)
}

/// Where Browse for Proto File answers.
fn proto_id() -> egui::Id {
    egui::Id::new("grpc-browse-proto")
}

/// Where Browse for Import Path answers.
fn import_id() -> egui::Id {
    egui::Id::new("grpc-browse-import")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn methods() -> Vec<Method> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("m.proto"),
            r#"syntax = "proto3";
package demo.v1;
message M {}
service Users { rpc GetUser(M) returns (M); rpc ListUsers(M) returns (stream M); }
service Chat { rpc Talk(stream M) returns (stream M); rpc Upload(stream M) returns (M); }
"#,
        )
        .unwrap();
        let pool = protox::Compiler::new([dir.path()])
            .unwrap()
            .open_files(["m.proto"])
            .unwrap()
            .descriptor_pool();
        pool.services()
            .flat_map(|s| s.methods().collect::<Vec<_>>())
            .map(Method::new)
            .collect()
    }

    #[test]
    fn methods_group_by_service_and_filter() {
        let methods = methods();
        let all = filter(&methods, "");
        let groups = group(&all);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "demo.v1.Users");
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(short_name("/demo.v1.Users/GetUser"), "Users/GetUser");
        assert_eq!(split_path("/demo.v1.Chat/Talk"), ("demo.v1.Chat", "Talk"));
        let found = filter(&methods, "talk");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind(), "bidi-streaming");
        // Loose matches follow substring ones.
        let loose = filter(&methods, "usrs");
        assert!(loose.iter().all(|m| m.path.contains("Users")));
        assert!(filter(&methods, "zzz").is_empty());
        assert_eq!(filter(&methods, "界").len(), 0);
    }

    #[test]
    fn collection_lists_and_toggles() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("bruno.json"),
            r#"{"version":"1","name":"c","type":"collection"}"#,
        )
        .unwrap();
        std::fs::create_dir(root.join("protos")).unwrap();
        std::fs::write(root.join("protos/a.proto"), "syntax = \"proto3\";").unwrap();
        add_to_collection(root, |p| {
            assert!(p.add_proto_file("protos/a.proto".into()));
            assert!(p.add_proto_file("gone.proto".into()));
            assert!(!p.add_proto_file("gone.proto".into()));
            assert!(p.add_import_path("protos".into()));
        })
        .unwrap();
        let (files, imports) = read_lists(root);
        assert_eq!(
            files,
            vec![
                ("protos/a.proto".into(), "a.proto".into(), true),
                ("gone.proto".into(), "gone.proto".into(), false)
            ]
        );
        assert_eq!(imports, vec![("protos".into(), true, true)]);
        add_to_collection(root, |p| p.import_paths[0].enabled = false).unwrap();
        assert!(!read_lists(root).1[0].1);
    }
}
