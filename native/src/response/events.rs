//! Bruno's Timeline for gRPC and WebSocket requests
//! (`Timeline/GrpcTimelineItem`): one row per call event (Request,
//! Message, Metadata, Response Message, Status, Error, Stream Ended,
//! Cancelled), each opening into its details.
use crate::theme::*;
use eframe::egui::*;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

/// Events a timeline keeps; older ones drop off.
pub const MAX_EVENTS: usize = 500;

/// The most of a message's text an event keeps (the response pane keeps
/// the whole message); a longer one is cut with a note.
pub const PREVIEW: usize = 64 * 1024;

/// The most of a metadata value or a line an event keeps.
const SHORT: usize = 4 * 1024;

/// `text` cut to `max` bytes (at a character boundary) with a note of
/// what was left out.
fn bounded(mut text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let left = text.len() - end;
    text.truncate(end);
    text.push_str(&format!("\n… {left} more bytes not shown"));
    text
}

impl Block {
    /// The block with its text bounded, so a huge message costs the
    /// timeline only its preview.
    fn bounded(self) -> Self {
        match self {
            Block::Text(title, text) => Block::Text(title, bounded(text, PREVIEW)),
            Block::Line(text) => Block::Line(bounded(text, SHORT)),
            Block::Pairs(title, rows, empty) => Block::Pairs(
                title,
                rows.into_iter()
                    .map(|(name, value)| (bounded(name, SHORT), bounded(value, SHORT)))
                    .collect(),
                empty,
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Request,
    Message,
    Metadata,
    Response,
    Status,
    Error,
    End,
    Cancel,
}

impl Kind {
    /// Bruno's `EventTypeNames`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Request => "Request",
            Kind::Message => "Message",
            Kind::Metadata => "Metadata",
            Kind::Response => "Response Message",
            Kind::Status => "Status",
            Kind::Error => "Error",
            Kind::End => "Stream Ended",
            Kind::Cancel => "Cancelled",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Kind::Request | Kind::Message => blue(),
            Kind::Metadata => palette().purple,
            Kind::Response | Kind::Status => green(),
            Kind::Error => red(),
            Kind::End | Kind::Cancel => muted(),
        }
    }
}

/// A part of an event's details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A titled name/value grid; `empty` shows when it has no rows.
    Pairs(String, Vec<(String, String)>, String),
    /// A titled text box.
    Text(String, String),
    /// A plain line.
    Line(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub time: SystemTime,
    pub kind: Kind,
    /// The method type of a request, the status of a status event.
    pub badge: Option<String>,
    pub blocks: Vec<Block>,
}

impl Event {
    pub fn new(kind: Kind, blocks: Vec<Block>) -> Self {
        Self {
            time: SystemTime::now(),
            kind,
            badge: None,
            blocks,
        }
    }

    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }
}

#[derive(Default)]
pub struct Timeline {
    pub events: Vec<Arc<Event>>,
    /// Opened rows, by event id.
    open: BTreeSet<u64>,
    /// The id of `events[0]`.
    first: u64,
}

impl Timeline {
    pub fn push(&mut self, mut event: Event) {
        event.blocks = event.blocks.into_iter().map(Block::bounded).collect();
        self.events.push(Arc::new(event));
        if self.events.len() > MAX_EVENTS {
            let extra = self.events.len() - MAX_EVENTS;
            self.events.drain(..extra);
            self.first += extra as u64;
            // Rows that dropped off are no longer open.
            let first = self.first;
            self.open.retain(|id| *id >= first);
        }
    }

    /// Bruno's Clear Timeline.
    pub fn clear(&mut self) {
        self.first += self.events.len() as u64;
        self.events.clear();
        self.open.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.events.is_empty() {
            ui.colored_label(muted(), "No events yet");
            return;
        }
        let now = SystemTime::now();
        ScrollArea::vertical()
            .id_salt("event-timeline")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, event) in self.events.iter().enumerate() {
                    let id = self.first + i as u64;
                    let open = self.open.contains(&id);
                    let header = ui
                        .horizontal(|ui| {
                            let icon = if open {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            };
                            let (rect, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
                            icon.paint(ui, rect.center(), 14., muted());
                            let (dot, _) = ui.allocate_exact_size(vec2(10., 18.), Sense::hover());
                            ui.painter()
                                .circle_filled(dot.center(), 4., event.kind.color());
                            ui.label(RichText::new(event.kind.name()).strong());
                            if let Some(badge) = &event.badge {
                                Frame::new()
                                    .fill(lift())
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(badge).size(11.).color(muted()));
                                    });
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(super::timeline::relative_time(event.time, now))
                                        .size(11.)
                                        .color(muted()),
                                )
                                .on_hover_text(bruno_http::trace::iso8601(event.time));
                            });
                        })
                        .response;
                    let click =
                        ui.interact(header.rect, ui.id().with(("event", id)), Sense::click());
                    if click.clicked() && !self.open.remove(&id) {
                        self.open.insert(id);
                    }
                    if open {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 28,
                                right: 4,
                                top: 2,
                                bottom: 6,
                            })
                            .show(ui, |ui| blocks(ui, id, &event.blocks));
                    }
                    ui.separator();
                }
            });
    }
}

fn blocks(ui: &mut Ui, id: u64, blocks: &[Block]) {
    for (b, block) in blocks.iter().enumerate() {
        match block {
            Block::Line(text) => {
                ui.label(text);
            }
            Block::Text(title, text) => {
                ui.label(RichText::new(title).size(11.).color(muted()));
                Frame::new()
                    .fill(lift())
                    .corner_radius(4)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ScrollArea::both()
                            .id_salt(("event-text", id, b))
                            .max_height(200.)
                            .show(ui, |ui| {
                                ui.add(
                                    Label::new(RichText::new(text).monospace().size(12.))
                                        .selectable(true),
                                );
                            });
                    });
            }
            Block::Pairs(title, rows, empty) => {
                ui.label(RichText::new(title).size(11.).color(muted()));
                if rows.is_empty() {
                    ui.label(RichText::new(empty).color(muted()).italics());
                    continue;
                }
                Frame::new()
                    .fill(lift())
                    .corner_radius(4)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        Grid::new(("event-pairs", id, b))
                            .num_columns(2)
                            .show(ui, |ui| {
                                for (name, value) in rows {
                                    ui.label(
                                        RichText::new(format!("{name}:")).monospace().size(12.),
                                    );
                                    ui.add(
                                        Label::new(RichText::new(value).monospace().size(12.))
                                            .truncate()
                                            .selectable(true),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_keep_a_bounded_preview_and_forget_dropped_rows() {
        let mut timeline = Timeline::default();
        let big = "é".repeat(PREVIEW);
        timeline.push(Event::new(
            Kind::Response,
            vec![
                Block::Text("Message".into(), big.clone()),
                Block::Pairs(
                    "H".into(),
                    vec![("k".into(), "v".repeat(SHORT * 2))],
                    String::new(),
                ),
                Block::Line("x".repeat(SHORT + 1)),
            ],
        ));
        let Block::Text(_, kept) = &timeline.events[0].blocks[0] else {
            panic!()
        };
        assert!(kept.len() < PREVIEW + 64);
        assert!(kept.ends_with(&format!("{} more bytes not shown", big.len() - PREVIEW)));
        let Block::Pairs(_, rows, _) = &timeline.events[0].blocks[1] else {
            panic!()
        };
        assert!(rows[0].1.len() < SHORT + 64);
        // Small text stays as it is.
        timeline.push(Event::new(
            Kind::Message,
            vec![Block::Text("m".into(), "{}".into())],
        ));
        assert_eq!(
            timeline.events[1].blocks[0],
            Block::Text("m".into(), "{}".into())
        );
        // Open rows that drop off the end are forgotten.
        timeline.open.insert(0);
        timeline.open.insert(1);
        for _ in 0..MAX_EVENTS {
            timeline.push(Event::new(Kind::End, Vec::new()));
        }
        assert!(timeline.open.is_empty());
        assert_eq!(timeline.events.len(), MAX_EVENTS);
    }
}
