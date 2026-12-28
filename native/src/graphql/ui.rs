use super::{
    docs::{Explorer, Status},
    format, operations, Schema,
};
use crate::{
    editor::code,
    theme::*,
    toast::{self, Kind as Toast},
};
use bruno_files::{Graphql, Request};
use eframe::egui::*;

#[derive(Default, Copy, Clone, Hash, PartialEq, Eq)]
enum Page {
    #[default]
    Query,
}

/// Bruno's Variables section under the query: closed at first, 150 px
/// when opened.
pub const VARIABLES_HEIGHT: f32 = 150.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Introspection,
    File,
    /// Restored from the schema cache for this URL.
    Cache,
}

/// Schema files over this size are refused rather than parsed.
const MAX_SCHEMA_FILE: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub struct Panel {
    page: Page,
    fetch: bool,
    endpoint: String,
    schema: Option<Schema>,
    /// The last load failed.
    failed: bool,
    loading: bool,
    source: Option<Source>,
    docs: bool,
    explorer: Explorer,
    toasts: Vec<(Toast, String)>,
    /// A schema file being read and parsed off the UI thread.
    file_load: Option<std::sync::mpsc::Receiver<anyhow::Result<Schema>>>,
    /// The last load's error, for the Query Builder's failed state.
    error: Option<String>,
    /// A cached schema being read for this URL.
    cache_load: Option<std::sync::mpsc::Receiver<Option<Schema>>>,
    /// Counts the schemas this panel has held.
    generation: u64,
    builder: super::builder_ui::Builder,
    /// The URL the running introspection was started for.
    fetching: Option<String>,
    /// The query editor had the keyboard focus last frame.
    query_focused: bool,
    /// Bruno's `variablesPaneOpen` and `variablesPaneHeight` for the tab.
    pub variables_open: bool,
    pub variables_height: Option<f32>,
}

fn operation_picker(ui: &mut Ui, body: &mut Graphql) -> bool {
    let mut edited = false;
    let selected = &mut body.operation_name;
    section(ui, "OPERATION");
    ComboBox::from_id_salt("graphql-operation")
        .width(124.)
        .selected_text(if selected.is_empty() {
            "Auto"
        } else {
            selected.as_str()
        })
        .show_ui(ui, |ui| {
            edited |= ui
                .selectable_value(selected, String::new(), "Auto")
                .changed();
            match operations(&body.query) {
                Ok(ops) => {
                    for op in ops.into_iter().filter(|op| !op.name.is_empty()) {
                        let label = format!("{} {}", op.kind, op.name);
                        edited |= ui.selectable_value(selected, op.name, label).changed();
                    }
                }
                Err(error) => {
                    if body.query.contains("{{") {
                        // A templated document may only parse after substitution.
                        edited |= ui
                            .add(TextEdit::singleline(selected).hint_text("Operation name"))
                            .changed();
                    } else {
                        ui.colored_label(red(), format!("{error:#}"));
                    }
                }
            }
        });
    edited
}

/// Where Load from File's dialog answers.
fn schema_file_id() -> Id {
    Id::new("graphql-schema-file")
}

impl Panel {
    pub fn take_fetch(&mut self) -> bool {
        let fetch = std::mem::take(&mut self.fetch);
        if fetch {
            self.loading = true;
            self.fetching = Some(self.endpoint.clone());
        }
        fetch
    }

    /// Bruno's `useGraphqlSchema` loadSchema outcome for introspection,
    /// with its toasts. A reply for a URL the request no longer has is
    /// dropped; a kept schema is cached under the URL it was fetched for.
    pub fn loaded(&mut self, result: anyhow::Result<Schema>) {
        self.loading = false;
        let endpoint = self
            .fetching
            .take()
            .unwrap_or_else(|| self.endpoint.clone());
        if endpoint != self.endpoint {
            return;
        }
        self.apply(result, Source::Introspection, &endpoint);
    }

    /// The running introspection will not report (its request changed).
    pub fn dropped(&mut self) {
        self.loading = false;
        self.fetching = None;
    }

    /// A load's outcome: the schema and where it came from are kept only
    /// when it succeeded, so a failed load leaves the last schema's source.
    fn apply(&mut self, result: anyhow::Result<Schema>, source: Source, endpoint: &str) {
        match result {
            Ok(schema) if source == Source::Cache => {
                self.schema = Some(schema);
                self.source = Some(source);
                self.failed = false;
                self.error = None;
                self.generation += 1;
                self.explorer.reset();
            }
            Ok(schema) => {
                if let (Some(raw), Some(dir)) = (schema.raw.clone(), super::cache::dir()) {
                    let endpoint = endpoint.to_owned();
                    std::thread::spawn(move || {
                        let _ = super::cache::save(&dir, &endpoint, &raw);
                    });
                }
                if schema.warnings.is_empty() {
                    self.toasts
                        .push((Toast::Success, "GraphQL Schema loaded successfully".into()));
                } else {
                    self.toasts.push((
                        Toast::Info,
                        format!("Schema validation issues: {}", schema.warnings.join("; ")),
                    ));
                }
                self.schema = Some(schema);
                self.source = Some(source);
                self.failed = false;
                self.error = None;
                self.generation += 1;
                self.explorer.reset();
            }
            Err(error) => {
                self.toasts.push((
                    Toast::Error,
                    format!("Error occurred while loading GraphQL Schema: {error:#}"),
                ));
                self.error = Some(format!("{error:#}"));
                self.failed = self.schema.is_none();
            }
        }
    }

    /// Ask for a schema file off the UI thread; [`Self::poll_file`] reads
    /// the one picked.
    fn load_file(&mut self, ctx: &Context) {
        let dialog = rfd::FileDialog::new()
            .add_filter("GraphQL schema", &["graphql", "graphqls", "gql", "json"])
            .add_filter("All files", &["*"]);
        crate::picker::open(ctx, schema_file_id(), move || dialog.pick_file());
    }

    /// Read and parse a schema file on a worker thread; [`Self::poll_file`]
    /// picks the outcome up.
    fn load_path(&mut self, ctx: &Context, path: std::path::PathBuf) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = std::fs::metadata(&path)
                .map_err(anyhow::Error::from)
                .and_then(|meta| {
                    anyhow::ensure!(
                        meta.len() <= MAX_SCHEMA_FILE,
                        "The schema file is over 64 MiB"
                    );
                    Ok(std::fs::read_to_string(&path)?)
                })
                .and_then(|text| Schema::from_file(&text));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.file_load = Some(rx);
    }

    /// Take a finished file load; true while one is still running.
    fn poll_file(&mut self) -> bool {
        let Some(rx) = &self.file_load else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("The schema file could not be read"))
            }
        };
        self.file_load = None;
        let endpoint = self.endpoint.clone();
        self.apply(result, Source::File, &endpoint);
        false
    }

    /// Read the cached schema of the current URL off the UI thread.
    fn load_cached(&mut self, ctx: &Context) {
        self.cache_load = None;
        let Some(dir) = super::cache::dir() else {
            return;
        };
        let endpoint = self.endpoint.clone();
        if endpoint.trim().is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let schema =
                super::cache::load(&dir, &endpoint).and_then(|text| {
                    match Schema::from_file(&text) {
                        Ok(schema) => Some(schema),
                        Err(_) => {
                            super::cache::forget(&dir, &endpoint);
                            None
                        }
                    }
                });
            let _ = tx.send(schema);
            ctx.request_repaint();
        });
        self.cache_load = Some(rx);
    }

    /// Take a finished cache read: a schema only when none was loaded
    /// meanwhile.
    fn poll_cache(&mut self) {
        let Some(rx) = &self.cache_load else { return };
        match rx.try_recv() {
            Ok(found) => {
                self.cache_load = None;
                if let Some(schema) = found.filter(|_| self.schema.is_none()) {
                    let endpoint = self.endpoint.clone();
                    self.apply(Ok(schema), Source::Cache, &endpoint);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.cache_load = None,
        }
    }

    /// Bruno's Prettify: the query, and the variables when they are JSON.
    fn prettify(&mut self, body: &mut Graphql) -> bool {
        if body.query.trim().is_empty() {
            return false;
        }
        let pretty = format::bruno(&body.query);
        let mut edited = false;
        match pretty {
            Some(pretty) => {
                edited |= pretty != body.query;
                body.query = pretty;
                self.toasts
                    .push((Toast::Success, "Query prettified".into()));
            }
            None => self.toasts.push((
                Toast::Error,
                "Error occurred while prettifying GraphQL query".into(),
            )),
        }
        if let Some(variables) = crate::prettify::json(&body.variables) {
            edited |= variables != body.variables;
            body.variables = variables;
        }
        edited
    }

    pub fn toolbar(&mut self, ui: &mut Ui, req: &mut Request, running: bool) -> bool {
        if self.endpoint != req.url {
            self.endpoint.clone_from(&req.url);
            if matches!(self.source, Some(Source::Introspection | Source::Cache)) {
                self.schema = None;
                self.source = None;
                self.failed = false;
                self.error = None;
                self.generation += 1;
            }
            if self.schema.is_none() {
                self.load_cached(ui.ctx());
            }
        }
        self.poll_cache();
        if !running {
            self.loading = false;
        }
        if let Some(path) = crate::picker::answer::<std::path::PathBuf>(ui.ctx(), schema_file_id())
        {
            self.load_path(ui.ctx(), path);
        }
        let reading = self.poll_file();
        for (kind, text) in self.toasts.drain(..) {
            toast::post(ui.ctx(), kind, text);
        }
        let mut edited = false;
        if self.page == Page::Query
            && ui
                .selectable_label(self.builder.open, "Query Builder")
                .on_hover_text(if self.builder.open {
                    "Hide Query Builder"
                } else {
                    "Show Query Builder"
                })
                .clicked()
        {
            self.builder.open = !self.builder.open;
        }
        if ui
            .selectable_label(self.docs, "Docs")
            .on_hover_text("Documentation Explorer")
            .clicked()
        {
            self.docs = !self.docs;
        }
        let busy = self.loading || reading;
        let label = if busy { "Schema…" } else { "Schema" };
        let menu = ui.add_enabled(!running && !reading, Button::new(label));
        Popup::menu(&menu).width(200.).show(|ui| {
            let load = if self.schema.is_some()
                && matches!(self.source, Some(Source::Introspection | Source::Cache))
            {
                "Refresh from Introspection"
            } else {
                "Load from Introspection"
            };
            if ui
                .button(load)
                .on_hover_text("Run introspection with current headers and auth, skipping scripts")
                .clicked()
            {
                self.fetch = true;
                ui.close();
            }
            if ui.button("Load from File").clicked() {
                ui.close();
                self.load_file(ui.ctx());
            }
        });
        if busy {
            ui.spinner();
        }
        // The query editor's own Shift-Ctrl-P and Shift-Ctrl-F, only while
        // it has the focus.
        let editor_keys = self.page == Page::Query
            && self.query_focused
            && ui.input_mut(|i| {
                i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::P)
                    || i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::F)
            });
        let prettify =
            editor_keys || ui.input_mut(|i| crate::prefs::keymap::consume(i, "prettify"));
        if ui.button("Prettify").clicked() || prettify {
            edited |= self.prettify(&mut req.graphql);
        }
        if req.graphql.query.contains("subscription") {
            ui.weak("HTTP for SSE · ws:// or wss:// for WebSocket")
                .on_hover_text("Default graphql-transport-ws. For legacy servers, set Sec-WebSocket-Protocol to graphql-ws.");
        }
        edited | operation_picker(ui, &mut req.graphql)
    }

    pub fn show(&mut self, ui: &mut Ui, req: &mut Request) -> bool {
        if self.docs {
            let width = (ui.available_width() * 0.42).clamp(220., 520.);
            SidePanel::right(ui.id().with("graphql-docs"))
                .resizable(true)
                .default_width(width)
                .frame(Frame::new().inner_margin(Margin::symmetric(8, 4)))
                .show_inside(ui, |ui| {
                    let status = if self.loading || self.file_load.is_some() {
                        Status::Loading
                    } else if let Some(schema) = &self.schema {
                        Status::Ready(schema)
                    } else if self.failed {
                        Status::Error
                    } else {
                        Status::Missing
                    };
                    if self.explorer.show(ui, status) {
                        self.docs = false;
                    }
                });
        }
        let mut edited = false;
        if self.builder.open && self.page == Page::Query {
            let max = (ui.available_width() * 0.5)
                .clamp(super::builder_ui::MIN_WIDTH, super::builder_ui::MAX_WIDTH);
            let panel = SidePanel::left(self.builder.panel_id())
                .resizable(true)
                .default_width(self.builder.width.clamp(super::builder_ui::MIN_WIDTH, max))
                .width_range(super::builder_ui::MIN_WIDTH..=max)
                .frame(Frame::new().inner_margin(Margin::symmetric(4, 4)))
                .show_inside(ui, |ui| {
                    let loading = self.loading || self.file_load.is_some();
                    let schema = self.schema.as_ref().map(|s| (s, self.generation));
                    let error = if self.failed {
                        self.error.as_deref()
                    } else {
                        None
                    };
                    self.builder
                        .show(ui, schema, loading, error, &mut req.graphql)
                });
            self.builder.width = panel.response.rect.width();
            let (changed, request) = panel.inner;
            edited |= changed;
            match request {
                Some(super::builder_ui::Request::Introspection) => self.fetch = true,
                Some(super::builder_ui::Request::File) => self.load_file(ui.ctx()),
                None => {}
            }
        }
        edited |= self.variables_section(ui, req);
        edited
            | CentralPanel::default()
                .frame(Frame::new())
                .show_inside(ui, |ui| {
                    ui.push_id(("graphql", self.page), |ui| {
                        ScrollArea::both()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                {
                                    let service = super::service::GraphqlService {
                                        schema: self.schema.as_ref(),
                                        generation: self.generation,
                                    };
                                    let editor = ui.id().with("code");
                                    let (changed, jump) = crate::codeedit::code_service(
                                        ui,
                                        &mut req.graphql.query,
                                        "query Example {\n  __typename\n}",
                                        crate::codeedit::Mode::GraphQl,
                                        &service,
                                    );
                                    self.query_focused = ui.memory(|m| m.has_focus(editor));
                                    if let Some(jump) = jump {
                                        // Bruno's onClickReference: open the docs there.
                                        self.docs = true;
                                        self.explorer.open(super::service::nav_of(&jump));
                                    }
                                    changed
                                }
                            })
                            .inner
                    })
                    .inner
                })
                .inner
    }
}

impl Panel {
    /// Bruno's Variables section below the query: a drag bar (dragged
    /// under 40 px it closes; else 80 px to 60 % of the pane), the
    /// "Variables" header that opens and closes it, and the JSON editor.
    fn variables_section(&mut self, ui: &mut Ui, req: &mut Request) -> bool {
        let container = ui.max_rect();
        let header = 26.;
        let open_height = self.variables_height.unwrap_or(VARIABLES_HEIGHT);
        let height = if self.variables_open {
            open_height + header + 4.
        } else {
            header + 4.
        };
        let mut edited = false;
        TopBottomPanel::bottom(ui.id().with("graphql-variables"))
            .resizable(false)
            .exact_height(height)
            .frame(Frame::new())
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                // The drag bar along the section's top edge.
                let top = ui.max_rect().top();
                let bar = Rect::from_min_max(
                    pos2(ui.max_rect().left(), top - 2.),
                    pos2(ui.max_rect().right(), top + 3.),
                );
                let drag = ui
                    .interact(bar, ui.id().with("variables-dragbar"), Sense::drag())
                    .on_hover_cursor(CursorIcon::ResizeVertical);
                ui.painter()
                    .hline(bar.x_range(), top, Stroke::new(1_f32, edge()));
                if drag.dragged() {
                    if let Some(pointer) = drag.interact_pointer_pos() {
                        let wanted = container.bottom() - pointer.y - 30.;
                        let (open, height) = variables_drag(wanted, container.height());
                        self.variables_open = open;
                        if let Some(height) = height {
                            self.variables_height = Some(height);
                        }
                    }
                }
                ui.add_space(4.);
                let chevron = if self.variables_open { "⏷" } else { "⏵" };
                if ui
                    .add(
                        Button::new(RichText::new(format!("{chevron} Variables")).size(12.))
                            .frame(false),
                    )
                    .clicked()
                {
                    self.variables_open = !self.variables_open;
                }
                if self.variables_open {
                    ui.push_id("graphql-variables-editor", |ui| {
                        ScrollArea::both()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                edited |= code(
                                    ui,
                                    &mut req.graphql.variables,
                                    r#"{"id": "{{id}}"}"#,
                                    crate::codeedit::Mode::Json,
                                );
                            });
                    });
                }
            });
        edited
    }
}

/// Bruno's Variables drag: whether the section stays open and its new
/// height, for a wanted height in a pane `container` high.
pub fn variables_drag(wanted: f32, container: f32) -> (bool, Option<f32>) {
    if wanted < 40. {
        (false, None)
    } else {
        (true, Some(wanted.min(container * 0.6).max(80.)))
    }
}

#[cfg(test)]
impl Panel {
    pub fn schema(&self) -> Option<&Schema> {
        self.schema.as_ref()
    }

    pub fn take_toasts(&mut self) -> Vec<(Toast, String)> {
        std::mem::take(&mut self.toasts)
    }

    pub fn prettify_for_test(&mut self, body: &mut Graphql) -> bool {
        self.prettify(body)
    }

    pub fn load_path_for_test(&mut self, ctx: &Context, path: std::path::PathBuf) {
        self.load_path(ctx, path);
    }

    pub fn poll_file_for_test(&mut self) -> bool {
        self.poll_file()
    }

    pub fn source_is_file(&self) -> bool {
        self.source == Some(Source::File)
    }

    pub fn open_docs(&mut self) -> &mut Explorer {
        self.docs = true;
        &mut self.explorer
    }

    pub fn request_fetch_for_test(&mut self) {
        self.fetch = true;
    }

    pub fn has_schema_for_test(&self) -> bool {
        self.schema.is_some()
    }

    pub fn loading_for_test(&self) -> bool {
        self.loading
    }

    pub fn set_query_focused_for_test(&mut self, focused: bool) {
        self.query_focused = focused;
    }
}

#[cfg(test)]
mod b21_tests {
    #[test]
    fn variables_drag_follows_bruno() {
        use super::variables_drag;
        assert_eq!(variables_drag(39., 500.), (false, None));
        assert_eq!(variables_drag(50., 500.), (true, Some(80.)));
        assert_eq!(variables_drag(200., 500.), (true, Some(200.)));
        assert_eq!(variables_drag(450., 500.), (true, Some(300.)));
        assert_eq!(super::VARIABLES_HEIGHT, 150.);
    }
}
