//! B16: a request's response example as its own tab (Bruno's
//! ResponseExample): the top bar with the title, description and the
//! Generate Code, Edit Example and Try buttons (Cancel and Save while
//! editing), the request the example was made with and the response it
//! expects. Everything is read-only until Edit Example.
use crate::editor;
use crate::theme::*;
use bruno_files::{Example, ExampleBody, ExampleResponse, Field};
use eframe::egui::{self, *};
use std::path::{Path, PathBuf};

/// The response side's tabs.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ResponseTab {
    #[default]
    Response,
    Headers,
}

/// What the top bar asks the app to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageAction {
    Save,
    Cancel,
    Try,
    GenerateCode,
}

pub struct ExamplePage {
    /// The request file and the example's index in it.
    pub path: PathBuf,
    pub index: usize,
    pub request_name: String,
    /// The example as stored, and as edited.
    pub saved: Example,
    pub draft: Example,
    pub editing: bool,
    pub response_tab: ResponseTab,
    /// "View More" opened the whole description.
    description_open: bool,
    pane: editor::Pane,
    response_bulk: Option<editor::bulk::Bulk>,
    uploads: crate::uploads::Uploads,
}

impl ExamplePage {
    pub fn new(
        path: PathBuf,
        index: usize,
        request_name: String,
        example: Example,
        editing: bool,
    ) -> Self {
        Self {
            path,
            index,
            request_name,
            saved: example.clone(),
            draft: example,
            editing,
            response_tab: ResponseTab::default(),
            description_open: false,
            pane: Default::default(),
            response_bulk: None,
            uploads: Default::default(),
        }
    }

    /// Unsaved edits (Bruno's `hasExampleChanges`).
    pub fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// Bruno's Cancel: back to the stored example, out of edit mode.
    pub fn cancel(&mut self) {
        self.draft = self.saved.clone();
        self.editing = false;
        self.pane = Default::default();
        self.response_bulk = None;
    }

    /// The tab's title: the example's name.
    pub fn title(&self) -> &str {
        self.draft.shown_name()
    }

    pub fn show(&mut self, ui: &mut Ui, root: Option<&Path>, stacked: bool) -> Option<PageAction> {
        if let Some(error) = &self.saved.error {
            ui.add_space(16.);
            ui.colored_label(red(), format!("This example cannot be read: {error}"));
            return None;
        }
        // A reopened example with unsaved changes is back in edit mode.
        if self.dirty() {
            self.editing = true;
        }
        let mut action = self.top_bar(ui);
        if self.editing && ui.input_mut(|i| crate::prefs::keymap::consume(i, "save")) {
            action = Some(PageAction::Save);
        }
        ui.add_space(8.);
        let height = ui.available_height();
        let width = ui.available_width();
        let editing = self.editing;
        if stacked || width < 730. {
            TopBottomPanel::bottom("example-response")
                .resizable(true)
                .default_height(height * 0.5)
                .height_range(150.0..=(height - 150.).max(150.))
                .frame(Frame::new().fill(bg()).inner_margin(6))
                .show_inside(ui, |ui| self.response_pane(ui, editing));
        } else {
            SidePanel::right("example-response-side")
                .resizable(true)
                .default_width(width * 0.54)
                .width_range(350.0..=(width - 300.).max(350.))
                .frame(Frame::new().fill(bg()).inner_margin(Margin {
                    left: 16,
                    ..Default::default()
                }))
                .show_inside(ui, |ui| self.response_pane(ui, editing));
        }
        CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin {
                right: 16,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("example-request")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        editor::example_url_bar(ui, &mut self.draft.request, editing);
                        editor::example_request(
                            ui,
                            &mut self.draft.request,
                            editing,
                            &mut self.pane,
                            &mut self.uploads,
                            root,
                        );
                    });
            });
        action
    }

    /// Bruno's ResponseExampleTopBar.
    fn top_bar(&mut self, ui: &mut Ui) -> Option<PageAction> {
        let mut action = None;
        ui.add_space(12.);
        if self.editing {
            ui.horizontal(|ui| {
                let buttons = 150.;
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - buttons).max(200.));
                    ui.add(
                        TextEdit::singleline(&mut self.draft.name)
                            .hint_text("Enter example name")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add(
                        TextEdit::multiline(&mut self.draft.description)
                            .hint_text("Enter example description")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if primary(ui, "Save")
                        .on_hover_text(editor::save_tip())
                        .clicked()
                    {
                        action = Some(PageAction::Save);
                    }
                    if ui.add_sized([66., 34.], Button::new("Cancel")).clicked() {
                        action = Some(PageAction::Cancel);
                    }
                });
            });
            return action;
        }
        ui.horizontal(|ui| {
            let buttons = 260.;
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - buttons).max(160.));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label(
                        RichText::new(&self.request_name)
                            .font(bold(15.))
                            .color(muted()),
                    );
                    ui.label(RichText::new(" / ").font(bold(15.)));
                    ui.label(RichText::new(&self.draft.name).font(bold(15.)));
                });
                if !self.draft.description.trim().is_empty() {
                    self.description(ui);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                let tip = "Open this example as a new request and send it";
                // The request starts in its own tab at once, so the button
                // has no busy state (D28).
                let try_button = ui.add(
                    Button::new(RichText::new("Try").color(on_accent()))
                        .fill(accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(6)
                        .min_size(vec2(66., 30.)),
                );
                if try_button.on_hover_text(tip).clicked() {
                    action = Some(PageAction::Try);
                }
                if ui
                    .add(Button::new("Edit Example").min_size(vec2(0., 30.)))
                    .clicked()
                {
                    self.editing = true;
                }
                if editor::code_button(ui, "Generate Code").clicked() {
                    action = Some(PageAction::GenerateCode);
                }
            });
        });
        action
    }

    /// Bruno's TruncatedText: two lines, then "View More" / "View Less".
    fn description(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let mut job = text::LayoutJob::simple(
            self.draft.description.clone(),
            FontId::proportional(13.),
            muted(),
            width,
        );
        if !self.description_open {
            job.wrap.max_rows = 2;
        }
        let galley = ui.fonts(|f| f.layout_job(job));
        let elided = galley.elided;
        ui.add(Label::new(galley));
        if elided || self.description_open {
            let label = if self.description_open {
                "View Less"
            } else {
                "View More"
            };
            if ui
                .link(RichText::new(label).size(12.).color(blue()))
                .clicked()
            {
                self.description_open = !self.description_open;
            }
        }
    }

    /// Bruno's ResponseExampleResponsePane: Response and Headers, the
    /// status (a selector while editing).
    fn response_pane(&mut self, ui: &mut Ui, editing: bool) {
        // Viewing never changes the draft: edits go to a copy that is kept
        // only when it differs.
        let before = self.draft.response.clone();
        let mut res = before.clone().unwrap_or_default();
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            let count = res.headers.len();
            for (tab, title, mark) in [
                (ResponseTab::Response, "Response", Mark::None),
                (
                    ResponseTab::Headers,
                    "Headers",
                    if count > 0 {
                        Mark::Count(count)
                    } else {
                        Mark::None
                    },
                ),
            ] {
                if tab_marked(ui, title, self.response_tab == tab, mark).clicked() {
                    self.response_tab = tab;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if editing {
                    status_input(ui, &mut res);
                } else if let Some(code) = res.status.as_deref().filter(|c| !c.is_empty()) {
                    let text = match res.status_text.as_deref().filter(|t| !t.is_empty()) {
                        Some(phrase) => format!("{code} {phrase}"),
                        None => code.to_owned(),
                    };
                    ui.label(
                        RichText::new(text)
                            .font(bold(12.))
                            .color(status_color(code)),
                    );
                }
            });
        });
        rule(ui, header.response.rect);
        ui.add_space(6.);
        match self.response_tab {
            ResponseTab::Response => {
                let kind = res.body.as_ref().map_or("text", |b| b.kind.as_str());
                let mode = match kind {
                    "json" => crate::codeedit::Mode::Json,
                    "xml" | "html" => crate::codeedit::Mode::Xml,
                    _ => crate::codeedit::Mode::Plain,
                };
                let mut content = res
                    .body
                    .as_ref()
                    .and_then(|b| b.content.clone())
                    .unwrap_or_default();
                let changed = ui
                    .push_id("example-response-body", |ui| {
                        ScrollArea::both()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add_enabled_ui(editing, |ui| {
                                    editor::code(ui, &mut content, "", mode)
                                })
                                .inner
                            })
                            .inner
                    })
                    .inner;
                if changed && editing {
                    // Bruno's onResponseEdit: the type stays, text by default.
                    let kind = res
                        .body
                        .as_ref()
                        .map(|b| b.kind.clone())
                        .filter(|k| !k.is_empty())
                        .unwrap_or_else(|| "text".into());
                    res.body = Some(ExampleBody {
                        kind,
                        content: Some(content),
                    });
                }
            }
            ResponseTab::Headers => {
                ui.push_id("example-response-headers", |ui| {
                    if editing {
                        editor::headers_inline(ui, &mut res.headers, &mut self.response_bulk);
                    } else {
                        headers_view(ui, &res.headers);
                    }
                });
            }
        }
        if editing
            && before.as_ref() != Some(&res)
            && !(before.is_none() && res == ExampleResponse::default())
        {
            self.draft.response = Some(res);
        }
    }
}

/// The colour Bruno gives a status: 2xx green, 3xx amber, 4xx and up red.
fn status_color(code: &str) -> Color32 {
    match code.trim().parse::<u16>() {
        Ok(300..=399) => warning(),
        Ok(400..) => red(),
        _ => green(),
    }
}

/// Bruno's ResponseExampleStatusInput: "Select status" and every known
/// code with its phrase; the stored phrase for the current code, and the
/// current code first when it is not a known one.
fn status_input(ui: &mut Ui, res: &mut ExampleResponse) {
    let current = res.status.clone().unwrap_or_default();
    let stored_text = res.status_text.clone().unwrap_or_default();
    let mut options: Vec<(String, String)> = (100u16..600)
        .filter_map(|code| {
            let phrase = crate::response::format::status_phrase(code)?;
            let label = if code.to_string() == current && !stored_text.is_empty() {
                stored_text.clone()
            } else {
                phrase.to_owned()
            };
            Some((code.to_string(), label))
        })
        .collect();
    if !current.is_empty() && !options.iter().any(|(code, _)| *code == current) {
        options.insert(0, (current.clone(), stored_text.clone()));
    }
    let shown = if current.is_empty() {
        "Select status".to_owned()
    } else {
        options
            .iter()
            .find(|(code, _)| *code == current)
            .map(|(code, phrase)| format!("{code} {phrase}").trim_end().to_owned())
            .unwrap_or_default()
    };
    ComboBox::from_id_salt("example-status")
        .width(200.)
        .selected_text(RichText::new(shown).color(status_color(&current)))
        .show_ui(ui, |ui| {
            for (code, phrase) in &options {
                let text = format!("{code} {phrase}").trim_end().to_owned();
                if ui.selectable_label(*code == current, text).clicked() {
                    res.status = Some(code.clone());
                    res.status_text = Some(phrase.clone());
                }
            }
        });
}

/// Response headers, read-only.
fn headers_view(ui: &mut Ui, rows: &[Field]) {
    if rows.is_empty() {
        ui.weak("No headers");
        return;
    }
    egui::Grid::new("example-headers-view")
        .num_columns(2)
        .striped(true)
        .spacing([16., 6.])
        .show(ui, |ui| {
            ui.label(RichText::new("Key").font(bold(11.)));
            ui.label(RichText::new("Value").font(bold(11.)));
            ui.end_row();
            for row in rows {
                ui.label(&row.name);
                ui.label(&row.value);
                ui.end_row();
            }
        });
}

/// What an example built from a request holds: its method, URL, rows and
/// every body (Bruno's addResponseExample copies the request's body).
pub fn request_part(request: &bruno_files::Request) -> bruno_files::Request {
    bruno_files::Request {
        method: request.method.clone(),
        url: request.url.clone(),
        params: request.params.clone(),
        path_params: request.path_params.clone(),
        headers: request.headers.clone(),
        body_type: if request.body_type.is_empty() {
            "none".into()
        } else {
            request.body_type.clone()
        },
        body: request.body.clone(),
        inactive_bodies: request.inactive_bodies.clone(),
        graphql: request.graphql.clone(),
        form: request.form.clone(),
        multipart: request.multipart.clone(),
        binary: request.binary.clone(),
        ..Default::default()
    }
}

/// Bruno's handleCreateExample: an example of `request` with a blank 200
/// response, as the request menu's Create Example makes it.
pub fn blank_example(request: &bruno_files::Request, name: &str, description: &str) -> Example {
    Example {
        name: name.into(),
        description: description.into(),
        request: request_part(request),
        response: Some(ExampleResponse {
            status: Some("200".into()),
            status_text: Some("OK".into()),
            headers: vec![],
            body: Some(ExampleBody {
                kind: "text".into(),
                content: Some(String::new()),
            }),
        }),
        error: None,
        source: None,
    }
}

/// Bruno's ResponseBookmark: the response as an example of `request`. The
/// body type follows the content type (or the bytes, for binary media),
/// a binary body is kept as base64 and JSON is pretty-printed.
pub fn response_example(
    request: &bruno_files::Request,
    reply: &crate::response::Reply,
    name: &str,
    description: &str,
) -> Example {
    let headers: Vec<Field> = reply
        .headers
        .iter()
        .map(|(name, value)| Field {
            name: name.clone(),
            value: value.clone(),
            ..Field::default()
        })
        .collect();
    let content_type = reply
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.to_ascii_lowercase())
        .unwrap_or_default();
    let sniffed = crate::response::format::detect(&reply.raw);
    let kind = example_body_type(&content_type, sniffed);
    let content = if kind == "binary" {
        {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&reply.raw)
        }
    } else {
        let text = String::from_utf8_lossy(&reply.raw).into_owned();
        if kind == "json" {
            crate::response::indent_json(&text).unwrap_or(text)
        } else {
            text
        }
    };
    let status = if reply.status == 0 { 200 } else { reply.status };
    let status_text = reply
        .reason
        .clone()
        .or_else(|| crate::response::format::status_phrase(status).map(str::to_owned))
        .unwrap_or_default();
    Example {
        name: name.into(),
        description: description.into(),
        request: request_part(request),
        response: Some(ExampleResponse {
            status: Some(status.to_string()),
            status_text: Some(status_text),
            headers,
            body: Some(ExampleBody {
                kind: kind.into(),
                content: Some(content),
            }),
        }),
        error: None,
        source: None,
    }
}

/// Bruno's `isBinaryContentType`.
fn binary_mime(mime: &str) -> bool {
    let mime = mime.split(';').next().unwrap_or_default().trim();
    !mime.ends_with("+xml")
        && (mime.starts_with("image/")
            || mime.starts_with("audio/")
            || mime.starts_with("video/")
            || mime == "application/pdf"
            || mime == "application/octet-stream")
}

/// Bruno's `getExampleBodyType`.
pub fn example_body_type(content_type: &str, sniffed: Option<&str>) -> &'static str {
    if sniffed.is_some_and(binary_mime) {
        return "binary";
    }
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("application/json") {
        "json"
    } else if ct.contains("text/xml") || ct.contains("application/xml") {
        "xml"
    } else if ct.contains("text/html") {
        "html"
    } else if binary_mime(&ct) {
        "binary"
    } else {
        "text"
    }
}

/// The request a Try opens and sends: the example's method, URL, rows and
/// body (Bruno's tryResponseExample), on a new unsaved tab.
pub fn try_request(example: &Example, item_method: &str) -> Result<bruno_files::Request, String> {
    let r = &example.request;
    if r.url.trim().is_empty() {
        return Err("The example has no request URL to try".into());
    }
    let mut request = request_part(r);
    request.method = if !r.method.trim().is_empty() {
        r.method.trim().to_ascii_uppercase()
    } else if !item_method.is_empty() {
        item_method.to_owned()
    } else {
        "GET".into()
    };
    Ok(request)
}
