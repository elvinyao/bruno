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

impl Response {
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

    fn tests_view(&self, ui: &mut Ui) {
        if self.passed + self.failed_tests + self.script_errors > 0 {
            let color = if self.failed_tests + self.script_errors > 0 {
                red()
            } else {
                green()
            };
            ui.colored_label(
                color,
                format!(
                    "Tests    {} passed    {} failed    {} script errors",
                    self.passed, self.failed_tests, self.script_errors
                ),
            );
        } else if self.lines.is_empty() {
            ui.colored_label(muted(), "No tests found");
            return;
        }
        let height = ui.text_style_height(&egui::TextStyle::Monospace);
        ScrollArea::both()
            .id_salt("grpc-script-log")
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
