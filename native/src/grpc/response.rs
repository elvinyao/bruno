//! Bruno's `GrpcResponsePane`: Response, Metadata, Trailers and Tests
//! tabs, the status code with its phrase, and the server error banner.
use super::{sample::status_phrase, wire::Output};
use crate::response::events::{Block, Event as TimelineEvent, Kind as EventKind, Timeline};
use crate::theme::{self, green, muted, red, Icon, Mark};
use anyhow::Result;
use eframe::egui::{self, RichText, ScrollArea, Ui};
use std::{ops::Range, time::Duration};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    #[default]
    Response,
    Metadata,
    Trailers,
    Tests,
    Timeline,
}

/// Bruno's `buildGrpcTestSections`, by hook phase, and a section for the
/// request's tests script (kept by Bruno Native's gRPC requests).
pub(super) const SECTIONS: [(&str, &str); 5] = [
    ("grpc:before-call-start", "Before Call Start Tests"),
    ("grpc:before-message-send", "Before Message Send Tests"),
    ("grpc:after-message-receive", "After Message Receive Tests"),
    ("grpc:after-call-end", "After Call End Tests"),
    ("tests", "Tests"),
];

/// The static key of a hook phase.
pub(super) fn phase_key(phase: &str) -> &'static str {
    SECTIONS
        .iter()
        .find(|(key, _)| *key == phase)
        .map_or("tests", |(key, _)| key)
}

/// `{title} ({n}), Passed: {x}, Failed: {y}`.
pub(super) fn section_title(title: &str, results: &[bruno_script::TestResult]) -> String {
    let passed = results.iter().filter(|r| r.passed).count();
    format!(
        "{title} ({}), Passed: {passed}, Failed: {}",
        results.len(),
        results.len() - passed
    )
}

/// One row of the Tests tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TestLine {
    /// A hook's collapsible header (`SECTIONS` index).
    Section(usize),
    /// `Message N` above its results.
    Message(usize),
    /// Result `.1` of section `.0`.
    Result(usize, usize),
    /// Line `.2` of that result's error.
    Error(usize, usize, usize),
    /// The space after an open section.
    Gap,
}

/// `groupResultsByMessage`: runs of results for the same message.
pub(super) fn message_groups(messages: &[Option<usize>]) -> Vec<(Option<usize>, Range<usize>)> {
    let mut groups: Vec<(Option<usize>, Range<usize>)> = Vec::new();
    for (i, message) in messages.iter().enumerate() {
        match groups.last_mut() {
            Some((last, range)) if last == message => range.end = i + 1,
            _ => groups.push((*message, i..i + 1)),
        }
    }
    groups
}

#[derive(Default)]
pub(super) struct Response {
    pub tab: Tab,
    /// Messages in arrival order, as two-space JSON.
    pub messages: Vec<String>,
    pub headers: Vec<(String, String)>,
    pub trailers: Vec<(String, String)>,
    pub passed: usize,
    pub failed_tests: usize,
    pub script_errors: usize,
    /// Each section's test results ([`SECTIONS`] order).
    pub results: [Vec<bruno_script::TestResult>; 5],
    /// The 0-based message each result ran for, beside `results`.
    pub result_messages: [Vec<Option<usize>>; 5],
    /// Sections the user opened or closed (Bruno opens those with results).
    pub toggled: [Option<bool>; 5],
    /// Script output for the Tests tab, indexed by row.
    log: String,
    lines: Vec<Range<usize>>,
    /// `PENDING` or `STREAMING` while a call runs, then the status code.
    pub status: Option<Status>,
    pub elapsed: Option<Duration>,
    /// The server error and whether its banner was closed.
    pub error: Option<String>,
    pub dismissed: bool,
    /// The open response, counted from the newest; `None` collapses all.
    pub expanded: Option<usize>,
    /// Row ranges of each message at least [`LARGE_MESSAGE`] long (empty
    /// for smaller ones), built once when the message is first shown.
    large_rows: Vec<Vec<Range<usize>>>,
    /// Every call's events; kept when the response is cleared.
    pub timeline: Timeline,
    /// Response below the request instead of beside it.
    pub vertical: bool,
    /// Bruno's ResponseAlertsSection: the call's script errors.
    pub alerts: crate::response::alerts::Alerts,
}

/// Messages this long are shown as plain rows that only lay out what is
/// on screen, instead of the highlighted editor view (which would copy,
/// hash and lay out the whole text every frame).
pub(super) const LARGE_MESSAGE: usize = 256 * 1024;

/// Bytes a row holds at most before it is cut, so one huge line stays
/// cheap to lay out.
const ROW_BYTES: usize = 1024;

/// Line ranges of `text` (no newline included), each at most
/// [`ROW_BYTES`] long, cut on character boundaries.
pub(super) fn row_ranges(text: &str) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for (pos, ch) in text.char_indices() {
        if ch == '\n' {
            rows.push(start..pos);
            start = pos + 1;
        } else if pos - start >= ROW_BYTES {
            rows.push(start..pos);
            start = pos;
        }
    }
    rows.push(start..text.len());
    rows
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Status {
    Pending,
    Streaming,
    Code(i32),
    /// A failure with no gRPC status, such as a refused connection.
    Failed,
}

/// Bruno's status label: `0 OK`, `3 Invalid Argument`, `PENDING`.
pub(super) fn status_label(status: &Status) -> String {
    match status {
        Status::Pending => "PENDING".into(),
        Status::Streaming => "STREAMING".into(),
        Status::Code(code) => format!("{code} {}", status_phrase(*code))
            .trim_end()
            .to_owned(),
        Status::Failed => "Call failed".into(),
    }
}

/// The errors card's kind of a hook phase: each gRPC hook is its own
/// (Bruno's SCRIPT_ERROR_LABELS), and the tests are "test".
pub(super) fn error_kind(phase: &str) -> &'static str {
    match phase {
        "grpc:before-call-start" => "grpc:before-call-start",
        "grpc:before-message-send" => "grpc:before-message-send",
        "grpc:after-message-receive" => "grpc:after-message-receive",
        "grpc:after-call-end" => "grpc:after-call-end",
        _ => "test",
    }
}

impl Response {
    /// A script failed during the call: it joins the errors card.
    pub fn script_error(&mut self, phase: &str, message: &str) {
        self.alerts
            .add_error(crate::response::timeline::PaneError::script(
                error_kind(phase),
                message,
            ));
    }

    pub fn started(streaming: bool) -> Self {
        Self {
            status: Some(if streaming {
                Status::Streaming
            } else {
                Status::Pending
            }),
            expanded: Some(0),
            ..Default::default()
        }
    }

    /// A new response that keeps the timeline and layout of this one.
    pub fn carry(&mut self, next: Response) -> Response {
        Response {
            timeline: std::mem::take(&mut self.timeline),
            vertical: self.vertical,
            toggled: self.toggled,
            tab: if self.tab == Tab::Timeline {
                Tab::Timeline
            } else {
                next.tab
            },
            ..next
        }
    }

    pub fn is_empty(&self) -> bool {
        self.status.is_none() && self.log.is_empty()
    }

    /// A hook's test results (`grpcTestResults`): the call's hooks replace
    /// theirs, per-message hooks add theirs with the message number.
    pub fn add_tests(
        &mut self,
        phase: &str,
        message: Option<usize>,
        tests: Vec<bruno_script::TestResult>,
    ) {
        let Some(i) = SECTIONS.iter().position(|(key, _)| *key == phase) else {
            return;
        };
        if message.is_none() {
            self.results[i].clear();
            self.result_messages[i].clear();
        }
        self.result_messages[i].extend(std::iter::repeat_n(message, tests.len()));
        self.results[i].extend(tests);
    }

    /// Whether a section shows its results.
    pub fn section_open(&self, i: usize) -> bool {
        self.toggled[i].unwrap_or(!self.results[i].is_empty())
    }

    pub fn test_count(&self) -> usize {
        self.results.iter().map(Vec::len).sum()
    }

    /// Index only the newly delivered chunk. Bound each row so even a
    /// single large line stays cheap to lay out while scrolling.
    pub fn append(&mut self, text: &str) {
        let base = self.log.len();
        self.log.push_str(text);
        self.log.push('\n');
        self.lines.extend(
            row_ranges(text)
                .into_iter()
                .map(|r| base + r.start..base + r.end),
        );
    }

    pub fn output(&mut self, output: Output) {
        match output {
            Output::Headers(rows) => {
                self.timeline.push(TimelineEvent::new(
                    EventKind::Metadata,
                    vec![Block::Pairs(
                        "Metadata Headers".into(),
                        rows.clone(),
                        "No metadata headers".into(),
                    )],
                ));
                self.headers = rows;
            }
            Output::Message(number, json) => {
                self.timeline.push(TimelineEvent::new(
                    EventKind::Response,
                    vec![Block::Text(
                        format!("Response Message #{number}"),
                        json.clone(),
                    )],
                ));
                self.messages.push(json);
                // Keep the newest open, as Bruno opens the latest.
                if self.expanded.is_some() {
                    self.expanded = Some(0);
                }
            }
            Output::Trailers(rows) => self.trailers = rows,
        }
    }

    pub fn finish(&mut self, result: Result<()>, elapsed: Duration) {
        self.elapsed = Some(elapsed);
        self.status = Some(match result {
            Ok(()) => Status::Code(0),
            Err(e) => {
                if let Some(status) = e.downcast_ref::<tonic::Status>() {
                    if self.trailers.is_empty() {
                        self.trailers = super::wire::metadata_rows(status.metadata());
                    }
                    self.error = Some(status.message().to_owned());
                    Status::Code(status.code() as i32)
                } else {
                    self.error = Some(format!("{e:#}"));
                    Status::Failed
                }
            }
        });
        self.dismissed = false;
        let trailers =
            |title: &str| Block::Pairs(title.into(), self.trailers.clone(), String::new());
        let event = match &self.status {
            Some(Status::Code(1)) => TimelineEvent::new(
                EventKind::Cancel,
                vec![Block::Line(
                    self.error
                        .clone()
                        .unwrap_or_else(|| "The gRPC stream was cancelled".into()),
                )],
            ),
            Some(status @ Status::Code(0)) => {
                let mut blocks = Vec::new();
                if !self.trailers.is_empty() {
                    blocks.push(trailers("Trailers"));
                }
                TimelineEvent::new(EventKind::Status, blocks).badge(status_label(status))
            }
            Some(status) => {
                let mut blocks = vec![Block::Text(
                    "Error".into(),
                    self.error.clone().unwrap_or_else(|| "Unknown error".into()),
                )];
                if !self.trailers.is_empty() {
                    blocks.push(trailers("Error Metadata"));
                }
                TimelineEvent::new(EventKind::Error, blocks).badge(status_label(status))
            }
            None => return,
        };
        self.timeline.push(event);
    }

    /// The client ended its stream: Bruno's Stream Ended event.
    pub fn stream_ended(&mut self) {
        self.timeline.push(TimelineEvent::new(
            EventKind::End,
            vec![
                Block::Line("Stream Ended".into()),
                Block::Line(format!("Total messages: {}", self.messages.len())),
            ],
        ));
    }

    fn failed(&self) -> bool {
        matches!(self.status, Some(Status::Failed))
            || matches!(self.status, Some(Status::Code(code)) if code != 0)
    }

    /// Returns true when Clear response was pressed.
    pub fn show(&mut self, ui: &mut Ui) -> bool {
        let mut clear = false;
        ui.horizontal(|ui| {
            let count = |n: usize| if n > 0 { Mark::Count(n) } else { Mark::None };
            let tests = if self.failed_tests + self.script_errors > 0 {
                Mark::Tinted(self.failed_tests + self.script_errors, red())
            } else if self.passed > 0 {
                Mark::Tinted(self.passed, green())
            } else {
                Mark::None
            };
            for (tab, label, mark) in [
                (Tab::Response, "Response", count(self.messages.len())),
                (Tab::Metadata, "Metadata", count(self.headers.len())),
                (Tab::Trailers, "Trailers", count(self.trailers.len())),
                (Tab::Tests, "Tests", tests),
                (Tab::Timeline, "Timeline", count(self.timeline.events.len())),
            ] {
                if theme::tab_marked(ui, label, self.tab == tab, mark).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Bruno's ResponseErrorsIcon while the card is closed.
                if self.alerts.card_closed(self.tab == Tab::Response) && self.alerts.icon(ui) {
                    self.tab = Tab::Response;
                }
                let (icon, tip) = if self.vertical {
                    (Icon::LayoutColumns, "Response beside the request")
                } else {
                    (Icon::LayoutRows, "Response below the request")
                };
                if icon.button(ui, tip).clicked() {
                    self.vertical = !self.vertical;
                }
                if self.tab == Tab::Timeline {
                    if !self.timeline.is_empty() && ui.small_button("Clear Timeline").clicked() {
                        self.timeline.clear();
                    }
                } else if !self.is_empty() && Icon::Trash.button(ui, "Clear response").clicked() {
                    clear = true;
                }
                if !self.messages.is_empty() && ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(self.messages.join("\n"));
                }
                if let Some(elapsed) = self.elapsed {
                    ui.colored_label(muted(), format!("{} ms", elapsed.as_millis()));
                }
                if let Some(status) = &self.status {
                    let color = match status {
                        Status::Pending | Status::Streaming => theme::accent(),
                        _ if self.failed() => red(),
                        _ => green(),
                    };
                    ui.colored_label(color, status_label(status));
                }
            });
        });
        ui.separator();
        match self.tab {
            Tab::Response => self.messages_view(ui),
            Tab::Metadata => table(ui, &self.headers, "No metadata received"),
            Tab::Trailers => table(ui, &self.trailers, "No trailers received"),
            Tab::Tests => self.tests_view(ui),
            Tab::Timeline => self.timeline.show(ui),
        }
        clear
    }

    fn messages_view(&mut self, ui: &mut Ui) {
        self.alerts.show(ui, false);
        if self.alerts.full_pane(true) {
            return;
        }
        if let Some(error) = self.error.clone().filter(|_| !self.dismissed) {
            egui::Frame::new()
                .fill(red().gamma_multiply(0.12))
                .corner_radius(4)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("gRPC Server Error").strong().color(red()));
                            ui.add(egui::Label::new(error).selectable(true).wrap());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if Icon::X.button(ui, "Close").clicked() {
                                self.dismissed = true;
                            }
                        });
                    });
                });
        }
        if self.messages.is_empty() {
            let text = if self.error.is_some() && self.dismissed {
                "No messages received. A server error occurred but has been dismissed."
            } else {
                "No messages received"
            };
            if self.status.is_some() {
                ui.colored_label(muted(), text);
            }
            return;
        }
        while self.large_rows.len() < self.messages.len() {
            let message = &self.messages[self.large_rows.len()];
            let rows = if message.len() >= LARGE_MESSAGE {
                row_ranges(message)
            } else {
                Vec::new()
            };
            self.large_rows.push(rows);
        }
        if self.messages.len() == 1 && !self.large_rows[0].is_empty() {
            large_view(ui, &self.messages[0], &self.large_rows[0], f32::INFINITY);
            return;
        }
        ScrollArea::vertical()
            .id_salt("grpc-responses")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.messages.len() == 1 {
                    json_view(ui, &self.messages[0]);
                    return;
                }
                let total = self.messages.len();
                for index in 0..total {
                    let original = total - 1 - index;
                    let open = self.expanded == Some(index);
                    let header = ui.horizontal(|ui| {
                        let mut text = RichText::new(format!("Response {}", original + 1)).strong();
                        if !open {
                            text = text.color(muted());
                        }
                        let response = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                        if index == 0 {
                            ui.label(RichText::new("Latest").small().color(theme::accent()));
                        }
                        response
                    });
                    if header.inner.clicked() {
                        self.expanded = if open { None } else { Some(index) };
                    }
                    if open {
                        ui.push_id(("grpc-response", original), |ui| {
                            let rows = &self.large_rows[original];
                            if rows.is_empty() {
                                json_view(ui, &self.messages[original]);
                            } else {
                                large_view(ui, &self.messages[original], rows, 480.);
                            }
                        });
                    }
                    ui.separator();
                }
            });
    }

    /// The Tests tab as rows of one line each, so only the rows on screen
    /// are laid out however long a stream's results grow.
    pub(super) fn test_lines(&self) -> Vec<TestLine> {
        let mut lines = vec![];
        for i in 0..SECTIONS.len() {
            if self.results[i].is_empty() {
                continue;
            }
            lines.push(TestLine::Section(i));
            if !self.section_open(i) {
                continue;
            }
            for (message, range) in message_groups(&self.result_messages[i]) {
                if let Some(m) = message {
                    lines.push(TestLine::Message(m));
                }
                for r in range {
                    lines.push(TestLine::Result(i, r));
                    if let Some(error) = &self.results[i][r].error {
                        let count = error.lines().count().max(1);
                        lines.extend((0..count).map(|k| TestLine::Error(i, r, k)));
                    }
                }
            }
            lines.push(TestLine::Gap);
        }
        lines
    }

    fn tests_view(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .id_salt("grpc-tests")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                if self.test_count() == 0 {
                    ui.label("No tests found");
                } else {
                    let origin = ui.min_rect().top();
                    let lines = self.test_lines();
                    let height = ui.text_style_height(&egui::TextStyle::Body) + 6.;
                    let width = ui.available_width();
                    let (block, _) = ui.allocate_exact_size(
                        egui::vec2(width, height * lines.len() as f32),
                        egui::Sense::hover(),
                    );
                    let offset = block.top() - origin;
                    let first = ((viewport.min.y - offset) / height).floor().max(0.) as usize;
                    let last = (((viewport.max.y - offset) / height).ceil().max(0.) as usize + 1)
                        .min(lines.len());
                    for (row, line) in lines.iter().enumerate().take(last).skip(first) {
                        let indent = match line {
                            TestLine::Section(_) | TestLine::Gap => 0.,
                            TestLine::Message(_) | TestLine::Result(..) => 18.,
                            TestLine::Error(..) => 36.,
                        };
                        let rect = egui::Rect::from_min_size(
                            block.min + egui::vec2(indent, row as f32 * height),
                            egui::vec2((width - indent).max(0.), height),
                        );
                        match *line {
                            TestLine::Section(i) => {
                                let arrow = if self.section_open(i) { "▾" } else { "▸" };
                                let text = format!(
                                    "{arrow}  {}",
                                    section_title(SECTIONS[i].1, &self.results[i])
                                );
                                let header = ui.put(
                                    rect,
                                    egui::Button::new(RichText::new(text).strong()).frame(false),
                                );
                                if header.clicked() {
                                    self.toggled[i] = Some(!self.section_open(i));
                                }
                            }
                            TestLine::Message(m) => {
                                ui.put(
                                    rect,
                                    egui::Label::new(
                                        RichText::new(format!("Message {}", m + 1))
                                            .color(muted())
                                            .size(11.),
                                    )
                                    .truncate(),
                                );
                            }
                            TestLine::Result(i, r) => {
                                let result = &self.results[i][r];
                                let (icon, color) = if result.passed {
                                    ("✓", green())
                                } else {
                                    ("✕", red())
                                };
                                ui.put(
                                    rect,
                                    egui::Label::new(
                                        RichText::new(format!("{icon} {}", result.name))
                                            .color(color),
                                    )
                                    .truncate(),
                                );
                            }
                            TestLine::Error(i, r, k) => {
                                let error = self.results[i][r].error.as_deref().unwrap_or("");
                                let text = error.lines().nth(k).unwrap_or("");
                                ui.put(
                                    rect,
                                    egui::Label::new(RichText::new(text).color(red()).size(12.))
                                        .truncate(),
                                );
                            }
                            TestLine::Gap => {}
                        }
                    }
                }
                if self.script_errors > 0 || !self.lines.is_empty() {
                    ui.add_space(8.);
                    let color = if self.script_errors > 0 {
                        red()
                    } else {
                        muted()
                    };
                    ui.colored_label(
                        color,
                        format!("Script output    {} script errors", self.script_errors),
                    );
                    let height = ui.text_style_height(&egui::TextStyle::Monospace);
                    ScrollArea::both()
                        .id_salt("grpc-script-log")
                        .max_height(320.)
                        .stick_to_bottom(true)
                        .show_rows(ui, height, self.lines.len(), |ui, rows| {
                            for range in &self.lines[rows] {
                                let line = &self.log[range.clone()];
                                ui.add(
                                    egui::Label::new(RichText::new(line).monospace())
                                        .selectable(true)
                                        .extend(),
                                );
                            }
                        });
                }
            });
    }
}

/// A large message as plain monospace rows; only the rows on screen are
/// laid out.
fn large_view(ui: &mut Ui, text: &str, rows: &[Range<usize>], max_height: f32) {
    let height = ui.text_style_height(&egui::TextStyle::Monospace);
    ScrollArea::both()
        .id_salt("grpc-large-message")
        .max_height(max_height)
        .auto_shrink([false, max_height.is_finite()])
        .show_rows(ui, height, rows.len(), |ui, shown| {
            for range in &rows[shown] {
                ui.add(
                    egui::Label::new(RichText::new(&text[range.clone()]).monospace())
                        .selectable(true)
                        .extend(),
                );
            }
        });
}

/// A read-only JSON view in the editor's colours.
fn json_view(ui: &mut Ui, json: &str) {
    crate::codeedit::view(ui, json, crate::codeedit::Mode::Json);
}

fn table(ui: &mut Ui, rows: &[(String, String)], empty: &str) {
    ScrollArea::vertical()
        .id_salt(("grpc-table", empty))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new(("grpc-table-grid", empty))
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("Value").strong());
                    ui.end_row();
                    for (name, value) in rows {
                        ui.add(egui::Label::new(RichText::new(name).monospace()).selectable(true));
                        ui.add(
                            egui::Label::new(RichText::new(value).monospace())
                                .selectable(true)
                                .wrap(),
                        );
                        ui.end_row();
                    }
                });
            if rows.is_empty() {
                ui.colored_label(muted(), empty);
            }
        });
}
