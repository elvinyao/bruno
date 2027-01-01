mod document;
pub(crate) use document::{auth_keys as editor_auth_keys, bru_to_yml};
mod messages;
use crate::app::FileAction;
pub(crate) use document::{replace_saved, set_yaml_docs, yaml_docs, yaml_scalar, Document};
pub(crate) use messages::Views;
#[cfg(test)]
mod tests;
mod transport;

use crate::{theme::*, workspace::Selection};
use bruno_files::Field;
use document::{Payload, Request};
use eframe::egui::*;
use std::{path::Path, sync::Arc, time::Instant};
use tokio::runtime::Runtime;
#[cfg(test)]
use transport::Direction;
use transport::{Event as SocketEvent, History, Session, State, HISTORY_SIZE};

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
    Docs,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum ResponseTab {
    #[default]
    Messages,
    Headers,
    Timeline,
}

#[derive(Default)]
pub struct Workspace {
    pub(crate) doc: Document,
    pub(crate) file_action: Option<FileAction>,
    /// The sidebar's "Run" (B19): connect on the next frame.
    pub(crate) run: bool,
    session: Option<Session>,
    tab: Tab,
    pending: Option<Action>,
    error: Option<String>,
    detail: Option<Arc<SocketEvent>>,
    revision: u64,
    response_tab: ResponseTab,
    list: messages::ListState,
    composer: messages::ComposerState,
    /// A message Send asked for before the connection was up: sent once
    /// it is (Bruno's `ensureWsConnection`).
    queued: Option<Payload>,
    /// Watches the interpolated URL while connected: a change disconnects.
    url_watch: UrlWatch,
    /// Every connection's events; Clear Timeline empties it.
    timeline: crate::response::events::Timeline,
    /// The next history event the timeline has not taken, the handshake
    /// headers and the close it recorded.
    timeline_seen: (u64, bool, bool),
    /// The events beside the request instead of below it.
    side_by_side: bool,
    /// The Docs tab shows its editor rather than the preview.
    docs_editing: bool,
    /// The collection's engine, for OAuth 2.0 (set by the app each frame).
    pub(crate) engine: Option<crate::engine::Engine>,
    oauth: crate::oauth2::Panel,
}

/// Bruno's `useDebounce(interpolatedURL, 400)` and its disconnect: the
/// interpolated URL, worked out off the UI thread, compared with the one
/// the connection was made for.
#[derive(Default)]
struct UrlWatch {
    /// A connection is up (or coming up) that a change ends.
    connected: bool,
    /// The interpolated URL at connect (the first one seen).
    baseline: Option<String>,
    /// The latest interpolated URL and since when it has held.
    latest: Option<(String, Instant)>,
    /// The raw URL last interpolated, and when.
    checked: Option<(String, Instant)>,
    job: Option<std::sync::mpsc::Receiver<Option<String>>>,
}

/// How long the interpolated URL must hold before it counts.
const URL_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(400);
/// How often variable values are looked at again while connected.
const URL_RECHECK: std::time::Duration = std::time::Duration::from_millis(250);

impl UrlWatch {
    /// True when the connection should end: the interpolated URL changed
    /// from the connected one, held for 400 ms and is not empty.
    fn check(
        &mut self,
        ctx: &Context,
        request: &Request,
        root: Option<&Path>,
        path: Option<&Path>,
        selection: &Selection,
    ) -> bool {
        let now = Instant::now();
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(found) => {
                    self.job = None;
                    if let Some(url) = found {
                        if self.baseline.is_none() {
                            self.baseline = Some(url.clone());
                        }
                        if self.latest.as_ref().is_none_or(|(u, _)| *u != url) {
                            self.latest = Some((url, now));
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        let due = self
            .checked
            .as_ref()
            .is_none_or(|(raw, at)| *raw != request.url || now.duration_since(*at) >= URL_RECHECK);
        if self.job.is_none() && due {
            self.checked = Some((request.url.clone(), now));
            let (tx, rx) = std::sync::mpsc::channel();
            let (request, root, path, selection, ctx) = (
                request.clone(),
                root.map(Path::to_owned),
                path.map(Path::to_owned),
                selection.clone(),
                ctx.clone(),
            );
            std::thread::spawn(move || {
                let url = transport::interpolated_url(
                    &request,
                    root.as_deref(),
                    path.as_deref(),
                    &selection,
                );
                let _ = tx.send(url);
                ctx.request_repaint();
            });
            self.job = Some(rx);
        }
        ctx.request_repaint_after(URL_RECHECK);
        match (&self.baseline, &self.latest) {
            (Some(baseline), Some((url, since))) => {
                !url.is_empty() && url != baseline && now.duration_since(*since) >= URL_DEBOUNCE
            }
            _ => false,
        }
    }
}

impl Workspace {
    /// Whether the Discard changes question is up.
    pub fn discard_open(&self) -> bool {
        self.pending.is_some()
    }

    pub fn open(&mut self, doc: Box<Document>) {
        self.request_action(Action::Open(doc));
    }

    /// The page's file was read again (Reload, or a refresh of a page
    /// with no edits): its editors show the new request.
    pub(crate) fn reloaded(&mut self, doc: Document) {
        self.doc = doc;
        self.revision += 1;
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
        self.queued = None;
        self.url_watch = UrlWatch::default();
        self.list = Default::default();
    }

    fn connect(&mut self, ui: &Ui, rt: &Runtime, root: Option<&Path>, selection: &Selection) {
        use crate::response::events::{Block, Event, Kind};
        self.reset_session();
        self.url_watch.connected = true;
        self.timeline_seen = (0, false, false);
        self.timeline.push(Event::new(
            Kind::Request,
            vec![
                Block::Line(self.doc.request.url.clone()),
                Block::Pairs(
                    "Headers".into(),
                    self.doc
                        .request
                        .headers
                        .iter()
                        .filter(|h| h.enabled && !h.name.is_empty())
                        .map(|h| (h.name.clone(), h.value.clone()))
                        .collect(),
                    String::new(),
                ),
            ],
        ));
        self.session = Some(Session::start_with(
            rt,
            ui.ctx(),
            self.engine
                .as_ref()
                .map(crate::engine::Engine::oauth_tokens),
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

    /// Bruno's Send: connect first when not connected, then send the
    /// message; an empty URL is refused.
    fn send(
        &mut self,
        ui: &Ui,
        rt: &Runtime,
        root: Option<&Path>,
        selection: &Selection,
        index: usize,
        state: State,
    ) {
        let Some(message) = self.doc.request.messages.get(index).cloned() else {
            return;
        };
        if self.doc.request.url.trim().is_empty() {
            crate::toast::post(
                ui.ctx(),
                crate::toast::Kind::Error,
                "Please enter a valid WebSocket URL",
            );
            return;
        }
        match state {
            State::Connected => {
                if let Some(session) = &self.session {
                    if let Err(e) = session.send(&message) {
                        crate::toast::post(
                            ui.ctx(),
                            crate::toast::Kind::Error,
                            "Failed to send message",
                        );
                        self.error = Some(e.to_string());
                    }
                }
            }
            State::Connecting => self.queued = Some(message),
            State::Closed | State::Closing => {
                self.connect(ui, rt, root, selection);
                self.queued = Some(message);
            }
        }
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
        self.composer = Default::default();
        self.timeline_seen = (0, false, false);
        self.tab = Tab::Message;
        self.revision += 1;
    }

    /// Save to the request's file, or ask where (off the UI thread; the
    /// answer arrives in [`Self::picked`]).
    fn save(&mut self, ctx: &Context, root: Option<&Path>) {
        if let Some(path) = self.doc.path.clone() {
            self.file_action = Some(FileAction::Save(path));
            return;
        }
        let yaml = root.is_some_and(|p| {
            p.join("opencollection.yml").exists() || p.join("opencollection.yaml").exists()
        });
        let ext = if yaml { "yml" } else { "bru" };
        let name = self
            .doc
            .request
            .name
            .replace(['/', '\\', ':', '<', '>', '"', '|', '?', '*'], "-");
        let dialog = dialog(root).set_file_name(format!("{name}.{ext}"));
        // Through the picker's save_file, which tests answer.
        let save = crate::picker::save_file(ctx, dialog);
        crate::picker::open(ctx, Id::new("ws-save-request"), move || {
            let mut path = save()?;
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            Some(FileAction::Save(path))
        });
    }

    /// Save as the page's Save does (Remove Collection's transient Save).
    pub fn request_save(&mut self, ctx: &Context, root: Option<&Path>) {
        self.save(ctx, root);
    }

    /// The Save and Open… dialogs' answers.
    fn picked(&mut self, ctx: &Context) {
        for id in ["ws-save-request", "ws-open-request"] {
            if let Some(action) = crate::picker::answer::<FileAction>(ctx, Id::new(id)) {
                self.file_action = Some(action);
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, rt: &Runtime, root: Option<&Path>, selection: &Selection) {
        self.picked(ui.ctx());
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
        let run = std::mem::take(&mut self.run);
        let execute = shortcut("sendRequest");
        ui.horizontal(|ui| {
            if ui.button("+ New").clicked() {
                self.request_action(Action::New);
            }
            if ui.button("Open…").clicked() {
                let dialog = dialog(root);
                crate::picker::open(ui.ctx(), Id::new("ws-open-request"), move || {
                    dialog.pick_file().map(FileAction::Open)
                });
            }
            ui.add(
                TextEdit::singleline(&mut self.doc.request.name)
                    .hint_text("Request name")
                    .desired_width(176.),
            );
            if ui.button("Save").clicked() || save {
                self.save(ui.ctx(), root);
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

        let mut history = self.session.as_ref().map(Session::snapshot);
        let mut state = history.as_ref().map_or(State::Closed, |h| h.state);
        // A queued message goes once the connection is up; a failed
        // connection drops it.
        match state {
            State::Connected => {
                if let (Some(message), Some(session)) = (self.queued.take(), &self.session) {
                    if let Err(e) = session.send(&message) {
                        self.error = Some(e.to_string());
                    }
                    history = self.session.as_ref().map(Session::snapshot);
                    state = history.as_ref().map_or(State::Closed, |h| h.state);
                }
            }
            State::Closed => self.queued = None,
            _ => {}
        }
        // Bruno disconnects when the interpolated URL changes under a
        // connection (typing or a variable's value), once it has held for
        // 400 ms, and never for an empty URL.
        if state == State::Closed {
            self.url_watch.connected = false;
        } else if self.url_watch.connected {
            let root = root.filter(|dir| {
                self.doc
                    .path
                    .as_ref()
                    .is_none_or(|path| path.starts_with(dir))
            });
            let changed = self.url_watch.check(
                ui.ctx(),
                &self.doc.request,
                root,
                self.doc.path.as_deref(),
                selection,
            );
            if changed {
                if let Some(session) = &self.session {
                    session.disconnect();
                }
                self.url_watch.connected = false;
                self.queued = None;
            }
        }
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
            let url = url_field(ui, &mut self.doc.request.url, width, true);
            let enter = url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if idle {
                if primary(ui, button).clicked() || execute || enter || run {
                    self.connect(ui, rt, root, selection);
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
        if self.side_by_side {
            let width = ui.available_width();
            SidePanel::right("ws-events-side")
                .resizable(true)
                .default_width(width * 0.46)
                .width_range(240.0..=(width - 240.).max(240.))
                .frame(Frame::new().fill(bg()).inner_margin(6))
                .show_inside(ui, |ui| self.events(ui, history.as_ref()));
        } else {
            TopBottomPanel::bottom("ws-events")
                .resizable(true)
                .default_height(height * 0.46)
                .height_range(110.0..=(height - 158.).max(110.))
                .frame(Frame::new().fill(bg()).inner_margin(6))
                .show_inside(ui, |ui| self.events(ui, history.as_ref()));
        }
        let mut send_index = None;
        CentralPanel::default()
            .frame(Frame::new())
            .show_inside(ui, |ui| {
                let req = &mut self.doc.request;
                let oauth = &mut self.oauth;
                let engine = self.engine.as_ref();
                let doc_path = self.doc.path.clone();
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
                        (Tab::Docs, "Docs"),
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
                    if self.tab == Tab::Docs {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            crate::editor::docs_toggle(ui, &mut self.docs_editing);
                        });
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
                            let enabled = !req.messages.is_empty();
                            let send = ui.add_enabled_ui(enabled, |ui| primary(ui, "Send")).inner;
                            if enabled && (send.clicked() || (execute && connected)) {
                                send_index = Some(req.selected);
                            }
                        });
                    }
                });
                if self.tab == Tab::Message {
                    ScrollArea::vertical()
                        .id_salt("ws-messages")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let out = messages::composer(ui, req, &mut self.composer);
                            if out.send.is_some() {
                                send_index = out.send;
                            }
                        });
                } else if self.tab == Tab::Docs {
                    // Docs do not touch the handshake: editable while open.
                    ScrollArea::vertical()
                        .id_salt("ws-docs")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            crate::editor::docs_editor(ui, &mut req.docs, &mut self.docs_editing);
                        });
                } else {
                    if !idle {
                        ui.colored_label(muted(), "Disconnect to edit the handshake.");
                    }
                    ui.add_enabled_ui(idle, |ui| {
                        ScrollArea::vertical()
                            .id_salt(self.tab)
                            .show(ui, |ui| match self.tab {
                                Tab::Headers => headers(ui, &mut req.headers),
                                Tab::Auth => {
                                    auth_panel(ui, req);
                                    if req.auth_type == "oauth2" {
                                        let vars = req.vars.clone();
                                        crate::oauth2::protocol_settings(
                                            ui,
                                            oauth,
                                            engine,
                                            rt,
                                            root,
                                            doc_path.as_deref(),
                                            selection,
                                            &mut req.auth,
                                            vars,
                                        );
                                    }
                                }
                                Tab::Settings => settings(ui, req),
                                Tab::PreRequest => {
                                    crate::codeedit::script(
                                        ui,
                                        &mut req.pre_script,
                                        "req.setHeader('X-Client', 'Ruff');",
                                        crate::codeedit::Script::PreRequest,
                                    );
                                }
                                Tab::Message | Tab::Docs => unreachable!(),
                            });
                    });
                }
            });
        if let Some(index) = send_index {
            self.send(ui, rt, root, selection, index, state);
        }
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

    /// Take the history's new events into the timeline.
    fn follow_timeline(&mut self, history: Option<&History>) {
        use crate::response::events::{Block, Event, Kind};
        let Some(history) = history else { return };
        let (seen, headers, closed) = &mut self.timeline_seen;
        if !*headers && !history.headers.is_empty() {
            *headers = true;
            self.timeline.push(Event::new(
                Kind::Metadata,
                vec![Block::Pairs(
                    "Response Headers".into(),
                    history.headers.clone(),
                    "No headers received".into(),
                )],
            ));
        }
        let from = *seen;
        for event in history.events.iter().filter(|e| e.seq >= from) {
            *seen = event.seq + 1;
            let entry = match event.direction {
                transport::Direction::In => Event::new(
                    Kind::Response,
                    vec![Block::Text(event.label.clone(), event.text.clone())],
                ),
                transport::Direction::Out => Event::new(
                    Kind::Message,
                    vec![Block::Text(event.label.clone(), event.text.clone())],
                ),
                transport::Direction::Error => {
                    Event::new(Kind::Error, vec![Block::Line(event.text.clone())])
                }
                transport::Direction::Info => continue,
            };
            self.timeline.push(entry);
        }
        if !*closed && history.state == State::Closed && *seen > 0 {
            *closed = true;
            let code = history.close_code.map(|code| {
                format!(
                    "{code} {}",
                    transport::close_phrase(code).unwrap_or_default()
                )
                .trim_end()
                .to_owned()
            });
            let mut entry = Event::new(Kind::End, vec![Block::Line("Connection closed".into())]);
            if let Some(code) = code {
                entry = entry.badge(code);
            }
            self.timeline.push(entry);
        }
    }

    fn events(&mut self, ui: &mut Ui, history: Option<&History>) {
        self.follow_timeline(history);
        ui.horizontal(|ui| {
            section(ui, "EVENTS");
            for (id, label) in [
                (ResponseTab::Messages, "Messages"),
                (ResponseTab::Headers, "Headers"),
                (ResponseTab::Timeline, "Timeline"),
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
            if let Some(last) = history.and_then(|h| h.events.back()) {
                ui.colored_label(muted(), format!("{} ms", last.elapsed.as_millis()))
                    .on_hover_text("Time since connecting, at the last event");
            }
            let (icon, tip) = if self.side_by_side {
                (Icon::LayoutRows, "Events below the request")
            } else {
                (Icon::LayoutColumns, "Events beside the request")
            };
            if icon.button(ui, tip).clicked() {
                self.side_by_side = !self.side_by_side;
            }
            if self.response_tab == ResponseTab::Timeline {
                if !self.timeline.is_empty() && ui.small_button("Clear Timeline").clicked() {
                    self.timeline.clear();
                }
                return;
            }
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
        if self.response_tab == ResponseTab::Timeline {
            self.timeline.show(ui);
            return;
        }
        let Some(history) = history else { return };
        if history.events.is_empty() {
            ui.colored_label(muted(), "No messages yet.");
            return;
        }
        ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for event in &history.events {
                    messages::event_row(ui, event, &mut self.list);
                }
            });
        self.list.prune(history.events.front().map(|e| e.seq));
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
                ("oauth2", "OAuth 2.0"),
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
    if req.auth_type == "oauth2" {
        // The OAuth 2.0 pane draws its own settings.
        return;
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

/// A new request file at `path` (New Request › WebSocket).
/// The name and URL a WebSocket request file reads back with.
#[cfg(test)]
pub(crate) fn open_document_for_tests(path: &std::path::Path) -> (String, String) {
    let doc = Document::open(path).unwrap();
    (doc.request.name.clone(), doc.request.url.clone())
}

pub(crate) fn create_request_file(
    path: &std::path::Path,
    name: &str,
    url: &str,
) -> anyhow::Result<()> {
    document::Document::create_file(path, name, url)
}
