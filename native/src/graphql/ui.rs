use super::{operations, Schema};
use crate::{editor::code, theme::*};
use bruno_files::{Graphql, Request};
use eframe::egui::*;

#[derive(Default, Copy, Clone, Hash, PartialEq, Eq)]
enum Page {
    #[default]
    Query,
    Variables,
    Schema,
}

#[derive(Default)]
pub struct Panel {
    page: Page,
    fetch: bool,
    endpoint: String,
    schema: Option<anyhow::Result<Schema>>,
    search: String,
    matches: Vec<usize>,
    selected: usize,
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
        std::mem::take(&mut self.fetch)
    }

    pub fn loaded(&mut self, result: anyhow::Result<Schema>) {
        self.search.clear();
        self.matches.clear();
        self.selected = 0;
        if let Ok(schema) = &result {
            self.matches.extend(0..schema.types.len());
        }
        self.schema = Some(result);
    }

    pub fn toolbar(&mut self, ui: &mut Ui, req: &mut Request, running: bool) -> bool {
        if self.endpoint != req.url {
            self.endpoint.clone_from(&req.url);
            self.schema = None;
        }
        for (page, label) in [
            (Page::Query, "Query"),
            (Page::Variables, "Variables"),
            (Page::Schema, "Schema"),
        ] {
            ui.selectable_value(&mut self.page, page, label);
        }
        if self.page == Page::Schema {
            let label = if self.schema.is_some() {
                "Refresh"
            } else {
                "Fetch schema"
            };
            self.fetch = ui
                .add_enabled(!running, Button::new(label))
                .on_hover_text("Run introspection with current headers and auth, skipping scripts")
                .clicked();
            false
        } else {
            if req.graphql.query.contains("subscription") {
                ui.weak("HTTP for SSE · ws:// or wss:// for WebSocket")
                    .on_hover_text("Default graphql-transport-ws. For legacy servers, set Sec-WebSocket-Protocol to graphql-ws.");
            }
            operation_picker(ui, &mut req.graphql)
        }
    }

    pub fn show(&mut self, ui: &mut Ui, req: &mut Request) -> bool {
        ui.push_id(("graphql", self.page), |ui| {
            if self.page == Page::Schema {
                self.explorer(ui);
                return false;
            }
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
    }

    fn explorer(&mut self, ui: &mut Ui) {
        let schema = match &self.schema {
            None => {
                ui.weak("Fetch the schema to browse types and fields.");
                return;
            }
            Some(Err(error)) => {
                ui.colored_label(red(), format!("{error:#}"));
                return;
            }
            Some(Ok(schema)) => schema,
        };
        let mut filter_changed = false;
        ui.horizontal(|ui| {
            filter_changed = ui
                .add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Find type or field")
                        .desired_width(220.),
                )
                .changed();
            if !self.search.is_empty() && ui.small_button("Clear").clicked() {
                self.search.clear();
                filter_changed = true;
            }
        });
        if filter_changed {
            let needle = self.search.to_ascii_lowercase();
            self.matches = schema
                .types
                .iter()
                .enumerate()
                .filter_map(|(index, ty)| {
                    let matched = ty.name.to_ascii_lowercase().contains(&needle)
                        || ty
                            .members
                            .iter()
                            .any(|field| field.signature.to_ascii_lowercase().contains(&needle));
                    matched.then_some(index)
                })
                .collect();
            if let Some(first) = self.matches.first() {
                self.selected = *first;
            }
        }
        if self.matches.is_empty() {
            ui.weak("No matching types");
            return;
        }
        let mut follow = None;
        ui.horizontal_top(|ui| {
            let row_height = ui.spacing().interact_size.y;
            let width = (ui.available_width() * 0.32).min(240.);
            ui.allocate_ui_with_layout(
                vec2(width, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    let mut list = ScrollArea::vertical().id_salt("type-list");
                    if filter_changed {
                        list = list.vertical_scroll_offset(0.);
                    }
                    list.show_rows(ui, row_height, self.matches.len(), |ui, range| {
                        for &index in &self.matches[range] {
                            let ty = &schema.types[index];
                            let button =
                                Button::selectable(self.selected == index, &ty.name).truncate();
                            if ui
                                .add_sized([width, row_height], button)
                                .on_hover_text(&ty.name)
                                .clicked()
                            {
                                self.selected = index;
                            }
                        }
                    });
                },
            );
            ui.separator();
            ui.vertical(|ui| {
                let ty = &schema.types[self.selected];
                ScrollArea::vertical()
                    .id_salt(("type", self.selected))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{} {}", ty.kind, ty.name))
                                .strong()
                                .color(accent()),
                        );
                        if !ty.description.is_empty() {
                            ui.label(&ty.description);
                        }
                        for field in &ty.members {
                            ui.separator();
                            if let Some(name) = &field.target {
                                if ui
                                    .link(RichText::new(&field.signature).monospace())
                                    .on_hover_text(format!("Go to {name}"))
                                    .clicked()
                                {
                                    follow = Some(name);
                                }
                            } else {
                                ui.monospace(&field.signature);
                            }
                            if !field.description.is_empty() {
                                ui.weak(&field.description);
                            }
                        }
                    });
            });
        });
        if let Some(index) =
            follow.and_then(|name| schema.types.iter().position(|ty| &ty.name == name))
        {
            self.search.clear();
            self.matches = (0..schema.types.len()).collect();
            self.selected = index;
        }
    }
}
