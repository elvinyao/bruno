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
    Variables,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Introspection,
    File,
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

impl Panel {
    pub fn take_fetch(&mut self) -> bool {
        let fetch = std::mem::take(&mut self.fetch);
        if fetch {
            self.loading = true;
        }
        fetch
    }

    /// Bruno's `useGraphqlSchema` loadSchema outcome for introspection,
    /// with its toasts.
    pub fn loaded(&mut self, result: anyhow::Result<Schema>) {
        self.loading = false;
        self.apply(result, Source::Introspection);
    }

    /// A load's outcome: the schema and where it came from are kept only
    /// when it succeeded, so a failed load leaves the last schema's source.
    fn apply(&mut self, result: anyhow::Result<Schema>, source: Source) {
        match result {
            Ok(schema) => {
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
                self.explorer.reset();
            }
            Err(error) => {
                self.toasts.push((
                    Toast::Error,
                    format!("Error occurred while loading GraphQL Schema: {error:#}"),
                ));
                self.failed = self.schema.is_none();
            }
        }
    }

    fn load_file(&mut self, ctx: &Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("GraphQL schema", &["graphql", "graphqls", "gql", "json"])
            .add_filter("All files", &["*"])
            .pick_file()
        else {
            return;
        };
        self.load_path(ctx, path);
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
        self.apply(result, Source::File);
        false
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
            if self.source == Some(Source::Introspection) {
                self.schema = None;
                self.source = None;
                self.failed = false;
            }
        }
        if !running {
            self.loading = false;
        }
        let reading = self.poll_file();
        for (kind, text) in self.toasts.drain(..) {
            toast::post(ui.ctx(), kind, text);
        }
        let mut edited = false;
        for (page, label) in [(Page::Query, "Query"), (Page::Variables, "Variables")] {
            ui.selectable_value(&mut self.page, page, label);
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
            let load = if self.schema.is_some() && self.source == Some(Source::Introspection) {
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
        let prettify = ui.input_mut(|i| crate::prefs::keymap::consume(i, "prettify"));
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
        CentralPanel::default()
            .frame(Frame::new())
            .show_inside(ui, |ui| {
                ui.push_id(("graphql", self.page), |ui| {
                    ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.page == Page::Variables {
                                code(
                                    ui,
                                    &mut req.graphql.variables,
                                    r#"{"id": "{{id}}"}"#,
                                    crate::codeedit::Mode::Json,
                                )
                            } else {
                                code(
                                    ui,
                                    &mut req.graphql.query,
                                    "query Example {\n  __typename\n}",
                                    crate::codeedit::Mode::GraphQl,
                                )
                            }
                        })
                        .inner
                })
                .inner
            })
            .inner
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
}
