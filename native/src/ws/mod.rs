mod document;
use crate::app::FileAction;
pub(crate) use document::Document;
#[cfg(test)]
mod tests;
mod transport;

use crate::{theme::*, workspace::Selection};
use bruno_files::Field;
use document::{Payload, Request};
use eframe::egui::*;
use std::{path::Path, sync::Arc};
use tokio::runtime::Runtime;
use transport::{Direction, Event as SocketEvent, History, Session, State, HISTORY_SIZE};

enum Action {
    New,
    Open(Box<Document>),
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    Message,
    Headers,
    Auth,
    Settings,
    PreRequest,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum ResponseTab {
    #[default]
    Messages,
    Headers,
}

#[derive(Default)]
pub struct Workspace {
    pub(crate) doc: Document,
    pub(crate) file_action: Option<FileAction>,
    session: Option<Session>,
    tab: Tab,
    pending: Option<Action>,
    error: Option<String>,
    detail: Option<Arc<SocketEvent>>,
    revision: u64,
    response_tab: ResponseTab,
}

impl Workspace {
    pub fn open(&mut self, doc: Box<Document>) {
        self.request_action(Action::Open(doc));
    }

    pub fn is_dirty(&self) -> bool {
        self.doc.dirty()
    }

    /// Also call this when the selected collection or environment changes
    /// while another panel is visible.
    pub fn reset_session(&mut self) {
        self.session = None;
        self.detail = None;
        self.error = None;
    }

    fn request_action(&mut self, action: Action) {
        if self.is_dirty() {
            self.pending = Some(action);
        } else {
            self.perform(action);
        }
    }

    fn perform(&mut self, action: Action) {
        let doc = match action {
            Action::New => Document::default(),
            Action::Open(doc) => *doc,
        };
        self.reset_session();
        self.doc = doc;
        self.tab = Tab::Message;
        self.revision += 1;
    }

    fn save(&mut self, root: Option<&Path>) {
        let path = self.doc.path.clone().or_else(|| {
            let yaml = root.is_some_and(|p| {
                p.join("opencollection.yml").exists() || p.join("opencollection.yaml").exists()
            });
            let ext = if yaml { "yml" } else { "bru" };
            let name = self
                .doc
                .request
                .name
                .replace(['/', '\\', ':', '<', '>', '"', '|', '?', '*'], "-");
            let mut path = dialog(root)
                .set_file_name(format!("{name}.{ext}"))
                .save_file()?;
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            Some(path)
        });
        if let Some(path) = path {
            self.file_action = Some(FileAction::Save(path));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rt: &Runtime, root: Option<&Path>, selection: &Selection) {
        ui.push_id(("ws", self.revision), |ui| {
            self.draw(ui, rt, root, selection);
        });
        if self.pending.is_some() {
            Modal::new(Id::new("ws-discard")).show(ui.ctx(), |ui| {
                ui.heading("Discard WebSocket changes?");
                ui.horizontal(|ui| {
                    if ui.button("Keep editing").clicked() {
                        self.pending = None;
                    }
                    if ui.button("Discard").clicked() {
                        if let Some(action) = self.pending.take() {
                            self.perform(action);
                        }
                    }
                });
            });
        }
    }

    fn draw(&mut self, ui: &mut Ui, rt: &Runtime, root: Option<&Path>, selection: &Selection) {
        let shortcut = |action| {
            self.pending.is_none() && ui.input_mut(|i| crate::prefs::keymap::consume(i, action))
        };
        let save = shortcut("save");
        let execute = shortcut("sendRequest");
        ui.horizontal(|ui| {
            if ui.button("+ New").clicked() {
                self.request_action(Action::New);
            }
            if ui.button("Open…").clicked() {
                if let Some(path) = dialog(root).pick_file() {
                    self.file_action = Some(FileAction::Open(path));
                }
            }
            ui.add(
                TextEdit::singleline(&mut self.doc.request.name)
                    .hint_text("Request name")
                    .desired_width(176.),
            );
            if ui.button("Save").clicked() || save {
                self.save(root);
            }
            if self.is_dirty() {
                ui.colored_label(accent(), "Edited");
            }
            if let Some(path) = &self.doc.path {
                ui.add(
                    Label::new(
                        RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                            .color(muted()),
                    )
                    .truncate(),
                )
                .on_hover_text(path.display().to_string());
            }
        });

        let history = self.session.as_ref().map(Session::snapshot);
        let state = history.as_ref().map_or(State::Closed, |h| h.state);
        let idle = state == State::Closed;
        let connected = state == State::Connected;
        ui.horizontal(|ui| {
            let (label, color, button) = match state {
                State::Closed => ("Offline", muted(), "Connect"),
                State::Connecting => ("Connecting", accent(), "Cancel"),
                State::Connected => ("Connected", green(), "Disconnect"),
                State::Closing => ("Closing", muted(), "Closing"),
            };
            ui.label(RichText::new("WS").strong().color(accent()));
            ui.colored_label(color, label);
            let width = (ui.available_width() - 121.).max(80.);
            let url = url_field(ui, &mut self.doc.request.url, width, idle);
            let enter = url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if idle {
                if primary(ui, button).clicked() || execute || enter {
                    self.reset_session();
                    self.session = Some(Session::start(
                        rt,
                        ui.ctx(),
                        &self.doc.request,
                        root.filter(|dir| {
                            self.doc
                                .path
                                .as_ref()
                                .is_none_or(|path| path.starts_with(dir))
                        }),
                        self.doc.path.as_deref(),
                        selection,
                    ));
                }
            } else if ui
                .add_enabled(state != State::Closing, Button::new(button))
                .clicked()
            {
                if let Some(session) = &self.session {
                    session.disconnect();
                }
            }
        });
        if let Some(error) = self.error.clone() {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Dismiss").clicked() {
                    self.error = None;
                }
                ui.colored_label(red(), error);
            });
        }

        let height = ui.available_height();
        TopBottomPanel::bottom("ws-events")
            .resizable(true)
            .default_height(height * 0.46)
            .height_range(110.0..=(height - 158.).max(110.))
            .frame(Frame::new().fill(bg()).inner_margin(6))
            .show_inside(ui, |ui| self.events(ui, history.as_ref()));
        CentralPanel::default()
            .frame(Frame::new())
            .show_inside(ui, |ui| {
                let req = &mut self.doc.request;
                ui.horizontal_wrapped(|ui| {
                    let headings = [
                        (Tab::Message, "Message"),
                        (Tab::Headers, &format!("Headers · {}", req.headers.len())),
                        (Tab::Auth, &format!("Auth · {}", req.auth_type)),
                        (Tab::Settings, "Settings"),
                        (
                            Tab::PreRequest,
                            if req.pre_script.is_empty() {
                                "Pre-request"
                            } else {
                                "Pre-request · 1"
                            },
                        ),
                    ];
                    for (id, label) in headings {
                        if tab(ui, label, self.tab == id).clicked() {
                            self.tab = id;
                        }
                    }
                    if !transport::supported_auth(&req.auth_type) {
                        ui.colored_label(red(), "Unsupported auth")
                            .on_hover_text(&req.auth_type);
                    }
                    if self.tab == Tab::Message {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let prettify =
                                ui.input_mut(|i| crate::prefs::keymap::consume(i, "prettify"));
                            if (ui.small_button("Prettify All").clicked() || prettify)
                                && !prettify_all(&mut req.messages)
                            {
                                crate::toast::post(
                                    ui.ctx(),
                                    crate::toast::Kind::Error,
                                    "Nothing to prettify",
                                );
                            }
                            let send = ui.add_enabled_ui(connected, |ui| primary(ui, "Send")).inner;
                            if connected && (send.clicked() || execute) {
                                if let Some(session) = &self.session {
                                    self.error = session
                                        .send(&req.messages[req.selected])
                                        .err()
                                        .map(|e| e.to_string());
                                }
                            }
                        });
                    }
                });
                if self.tab == Tab::Message {
                    composer(ui, req);
                } else {
                    if !idle {
                        ui.colored_label(muted(), "Disconnect to edit the handshake.");
                    }
                    ui.add_enabled_ui(idle, |ui| {
                        ScrollArea::vertical()
                            .id_salt(self.tab)
                            .show(ui, |ui| match self.tab {
                                Tab::Headers => headers(ui, &mut req.headers),
                                Tab::Auth => auth_panel(ui, req),
                                Tab::Settings => settings(ui, req),
                                Tab::PreRequest => {
                                    crate::codeedit::script(
                                        ui,
                                        &mut req.pre_script,
                                        "req.setHeader('X-Client', 'Ruff');",
                                        crate::codeedit::Script::PreRequest,
                                    );
                                }
                                Tab::Message => unreachable!(),
                            });
                    });
                }
            });
        if let Some(event) = &self.detail {
            let mut open = true;
            Window::new("Event preview")
                .open(&mut open)
                .default_size([530., 300.])
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(&event.label);
                        if ui.button("Copy preview").clicked() {
                            ui.ctx().copy_text(event.text.clone());
                        }
                    });
                    ScrollArea::both().show(ui, |ui| {
                        ui.monospace(&event.text);
                    });
                });
            if !open {
                self.detail = None;
            }
        }
    }

    fn events(&mut self, ui: &mut Ui, history: Option<&History>) {
        ui.horizontal(|ui| {
            section(ui, "EVENTS");
            for (id, label) in [
                (ResponseTab::Messages, "Messages"),
                (ResponseTab::Headers, "Headers"),
            ] {
                if tab(ui, label, self.response_tab == id).clicked() {
                    self.response_tab = id;
                }
            }
            if let Some(code) = history.and_then(|h| h.close_code) {
                let color = if code == 1000 { green() } else { red() };
                let phrase = transport::close_phrase(code).unwrap_or_default();
                ui.colored_label(color, format!("{code} {phrase}").trim_end());
            }
            let count = history.map_or(0, |h| h.events.len());
            ui.colored_label(muted(), format!("{count} / {HISTORY_SIZE}"));
            if let Some(history) = history {
                if history.removed > 0 {
                    ui.colored_label(muted(), format!("{} older removed", history.removed));
                }
                if ui.small_button("Clear").clicked() {
                    if let Some(session) = &self.session {
                        session.clear();
                    }
                    self.detail = None;
                }
            }
        });
        if self.response_tab == ResponseTab::Headers {
            response_headers(ui, history.map_or(&[][..], |h| &h.headers));
            return;
        }
        let Some(history) = history else { return };
        if history.events.is_empty() {
            ui.colored_label(muted(), "No messages yet.");
            return;
        }
        ScrollArea::vertical().stick_to_bottom(true).show_rows(
            ui,
            26.,
            history.events.len(),
            |ui, rows| {
                for i in rows {
                    let event = &history.events[i];
                    let (kind, color) = match event.direction {
                        Direction::In => ("RECV", green()),
                        Direction::Out => ("SENT", blue()),
                        Direction::Info => ("INFO", muted()),
                        Direction::Error => ("ERROR", red()),
                    };
                    ui.horizontal(|ui| {
                        ui.monospace(format!("{:7.2}s", event.elapsed.as_secs_f32()));
                        ui.colored_label(color, kind);
                        if !event.label.is_empty() {
                            ui.colored_label(muted(), &event.label);
                        }
                        let text = event
                            .text
                            .chars()
                            .take(180)
                            .collect::<String>()
                            .replace(['\n', '\r'], " ");
                        if ui
                            .add(
                                Label::new(
                                    RichText::new(if text.is_empty() { "(empty)" } else { &text })
                                        .monospace(),
                                )
                                .truncate()
                                .sense(Sense::click()),
                            )
                            .on_hover_text("View event · up to 8 KiB")
                            .clicked()
                        {
                            self.detail = Some(event.clone());
                        }
                    });
                }
            },
        );
    }
}

/// Bruno's `WSResponseHeaders`: the handshake response's headers.
fn response_headers(ui: &mut Ui, headers: &[(String, String)]) {
    ScrollArea::vertical()
        .id_salt("ws-response-headers")
        .show(ui, |ui| {
            Grid::new("ws-response-headers-grid")
                .striped(true)
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("Value").strong());
                    ui.end_row();
                    for (name, value) in headers {
                        ui.add(Label::new(RichText::new(name).monospace()).selectable(true));
                        ui.add(
                            Label::new(RichText::new(value).monospace())
                                .selectable(true)
                                .wrap(),
                        );
                        ui.end_row();
                    }
                });
            if headers.is_empty() {
                ui.colored_label(muted(), "No headers received");
            }
        });
}

/// Bruno's Prettify All: JSON (comments kept, as jsonc-parser does) and
/// XML messages; false when none changed.
fn prettify_all(messages: &mut [Payload]) -> bool {
    let mut changed = false;
    for message in messages {
        let pretty = match message.kind.as_str() {
            "json" => crate::prettify::jsonc(&message.data),
            "xml" => crate::prettify::xml(&message.data),
            _ => None,
        };
        if let Some(pretty) = pretty.filter(|p| *p != message.data) {
            message.data = pretty;
            changed = true;
        }
    }
    changed
}

/// Bruno's `WSSettingsPane`.
fn settings(ui: &mut Ui, req: &mut Request) {
    const INVALID: &str = "Timeout needs to be a valid number";
    Grid::new("ws-settings")
        .num_columns(2)
        .spacing([24., 12.])
        .show(ui, |ui| {
            let rows: [(&str, &str, &mut Option<String>, String); 2] = [
                (
                    "Timeout",
                    "Timeout in milliseconds",
                    &mut req.timeout,
                    crate::network::inherited_timeout_ms().to_string(),
                ),
                (
                    "Keep Alive Interval",
                    "Keep the websocket alive by sending ping requests to the server at every interval (in millseconds)\n\n0 (zero) = off",
                    &mut req.keep_alive,
                    "0".into(),
                ),
            ];
            for (label, info, value, fallback) in rows {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).strong());
                    info_tip(ui, info);
                });
                let mut text = value.clone().unwrap_or(fallback);
                let invalid = transport::millis(&text).is_none();
                let mut edit = TextEdit::singleline(&mut text)
                    .desired_width(240.)
                    .font(TextStyle::Monospace);
                if invalid {
                    edit = edit.text_color(red());
                }
                let response = ui.add(edit);
                let response = if invalid {
                    response.on_hover_text(INVALID)
                } else {
                    response
                };
                if response.changed() {
                    *value = Some(text);
                }
                ui.end_row();
            }
        });
}

fn dialog(root: Option<&Path>) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().add_filter("WebSocket request", &["bru", "yml", "yaml"]);
    if let Some(root) = root {
        dialog.set_directory(root)
    } else {
        dialog
    }
}

fn auth_panel(ui: &mut Ui, req: &mut Request) {
    if !transport::supported_auth(&req.auth_type) {
        ui.colored_label(
            red(),
            "This authorization type is read-only and cannot connect.",
        );
        return;
    }
    ComboBox::from_id_salt("ws-auth")
        .selected_text(&req.auth_type)
        .show_ui(ui, |ui| {
            for (mode, label) in [
                ("none", "None"),
                ("inherit", "Inherit"),
                ("basic", "Basic"),
                ("bearer", "Bearer"),
                ("apikey", "API key"),
            ] {
                let active =
                    req.auth_type == mode || (mode == "apikey" && req.auth_type == "apiKey");
                if ui.selectable_label(active, label).clicked() && !active {
                    req.select_auth(mode);
                }
            }
        });
    if req.auth_type == "inherit" {
        ui.colored_label(
            muted(),
            "Uses the nearest folder or collection authorization.",
        );
    }
    // Missing fields in older requests stay absent until the user edits them.
    Grid::new(("ws-auth-fields", &req.auth_type)).show(ui, |ui| {
        for &name in document::auth_keys(&req.auth_type) {
            ui.label(name);
            let mut missing = Field {
                data_type: String::new(),
                description: String::new(),
                name: name.into(),
                value: String::new(),
                enabled: true,
            };
            let field = req
                .auth
                .iter_mut()
                .find(|f| f.enabled && f.name == name)
                .unwrap_or(&mut missing);
            if name == "placement" {
                ui.horizontal(|ui| {
                    let current = match field.value.as_str() {
                        "" | "headers" => "header",
                        "queryparams" => "query",
                        value => value,
                    };
                    let header = ui.selectable_label(current == "header", "Header");
                    let query = ui.selectable_label(current == "query", "Query");
                    if !matches!(current, "header" | "query") {
                        ui.colored_label(red(), "Unsupported placement");
                    }
                    if header.clicked() {
                        field.value = "header".into();
                    } else if query.clicked() {
                        field.value = "query".into();
                    }
                });
            } else {
                if matches!(name, "password" | "token" | "value") {
                    crate::theme::secret_edit(
                        ui,
                        ("ws-auth", name),
                        &mut field.value,
                        "Value or {{variable}}",
                        350.,
                    );
                } else {
                    crate::codeedit::var_field(
                        ui,
                        crate::codeedit::VarText::new(&mut field.value)
                            .id(ui.id().with(("ws-auth", name)))
                            .hint("Value or {{variable}}"),
                        350.,
                    );
                }
            }
            if !missing.value.is_empty() {
                req.auth.push(missing);
            }
            ui.end_row();
        }
    });
}

fn headers(ui: &mut Ui, headers: &mut Vec<Field>) {
    let mut remove = None;
    for (i, h) in headers.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 84.).max(150.);
                ui.checkbox(&mut h.enabled, "");
                crate::codeedit::var_field(
                    ui,
                    crate::codeedit::VarText::new(&mut h.name)
                        .id(ui.id().with("ws-header-name"))
                        .hint("Header"),
                    width * 0.36,
                );
                crate::codeedit::var_field(
                    ui,
                    crate::codeedit::VarText::new(&mut h.value)
                        .id(ui.id().with("ws-header-value"))
                        .hint("Value or {{variable}}"),
                    width * 0.64,
                );
                if ui
                    .small_button("×")
                    .on_hover_text("Remove header")
                    .clicked()
                {
                    remove = Some(i);
                }
            })
        });
    }
    if let Some(i) = remove {
        headers.remove(i);
    }
    if ui.button("+ Header").clicked() {
        headers.push(Field::default());
    }
}

fn composer(ui: &mut Ui, req: &mut Request) {
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_id_salt("ws-message")
            .selected_text(format!("{} / {}", req.selected + 1, req.messages.len()))
            .show_ui(ui, |ui| {
                for (i, p) in req.messages.iter().enumerate() {
                    ui.selectable_value(&mut req.selected, i, format!("{}  {}", i + 1, p.name));
                }
            });
        if ui.small_button("+").on_hover_text("Add message").clicked() {
            req.selected = req.messages.len();
            req.messages.push(Payload {
                name: format!("message {}", req.selected + 1),
                ..Default::default()
            });
        }
        if ui
            .add_enabled(req.messages.len() > 1, Button::new("−").small())
            .on_hover_text("Remove message")
            .clicked()
        {
            req.messages.remove(req.selected);
            req.selected = req.selected.min(req.messages.len() - 1);
        }
        let msg = &mut req.messages[req.selected];
        ui.push_id(req.selected, |ui| {
            ui.add(
                TextEdit::singleline(&mut msg.name)
                    .desired_width(145.)
                    .hint_text("Message name"),
            );
        });
        ComboBox::from_id_salt("ws-kind")
            .selected_text(&msg.kind)
            .show_ui(ui, |ui| {
                for kind in ["text", "json", "xml", "binary"] {
                    ui.selectable_value(&mut msg.kind, kind.to_owned(), kind);
                }
            });
        if msg.kind == "binary" {
            ui.colored_label(muted(), "Base64");
        }
    });
    let msg = &mut req.messages[req.selected];
    let hint = if msg.kind == "binary" {
        "Base64 bytes, e.g. AAH/"
    } else {
        "Message or {{variable}}"
    };
    let mode = match msg.kind.as_str() {
        "json" => crate::codeedit::Mode::Json,
        "xml" => crate::codeedit::Mode::Xml,
        _ => crate::codeedit::Mode::Plain,
    };
    ScrollArea::vertical()
        .id_salt(("ws-body", req.selected))
        .show(ui, |ui| {
            crate::codeedit::code(ui, &mut msg.data, hint, mode);
        });
}

/// The connection URL: Bruno's single-line editor (variables coloured,
/// hover card, `{{` completion) in a field frame.
fn url_field(ui: &mut Ui, url: &mut String, width: f32, enabled: bool) -> Response {
    let id = ui.id().with("ws-url");
    ui.add_enabled_ui(enabled, |ui| {
        crate::codeedit::var_field(
            ui,
            crate::codeedit::VarText::new(url)
                .id(id)
                .hint("ws://localhost:8080 or wss://example.com")
                .monospace(),
            width,
        )
    })
    .inner
}
