//! Bruno's WebSocket message views: the request's messages as an
//! accordion (`WsBody` / `SingleWSMessage`) and the connection's events as
//! an accordion of messages with a hexdump view (`WSMessagesList`).
use super::document::{Payload, Request};
use super::transport::{Direction, Event};
use crate::theme::*;
use eframe::egui::*;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

/// The `hexy` dump Bruno shows: an 8-digit offset, sixteen bytes as eight
/// groups of four hex digits, and the printable ASCII.
pub fn hexdump(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 + 16);
    for (line, chunk) in bytes.chunks(16).enumerate() {
        out.push_str(&format!("{:08x}: ", line * 16));
        let mut hex = String::with_capacity(40);
        for pair in chunk.chunks(2) {
            for b in pair {
                hex.push_str(&format!("{b:02x}"));
            }
            hex.push(' ');
        }
        out.push_str(&format!("{hex:<40}"));
        out.push(' ');
        out.extend(chunk.iter().map(|&b| {
            if (0x20..0x7f).contains(&b) {
                b as char
            } else {
                '.'
            }
        }));
        out.push('\n');
    }
    out
}

/// Bruno's `parseContent`: JSON as two-space JSON, anything else raw.
pub fn parse_content(text: &str) -> (bool, String) {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) => (
            true,
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| text.to_owned()),
        ),
        Err(_) => (false, text.to_owned()),
    }
}

/// The most bytes an open hexdump shows.
pub const HEX_PREVIEW: usize = 64 * 1024;

/// A message's open view, worked out once rather than on every frame:
/// whether it is JSON, its JSON or raw text and, once asked for, its
/// hexdump.
#[derive(Clone)]
pub struct View {
    pub json: bool,
    pub pretty: Arc<str>,
    hex: Option<Arc<str>>,
}

/// Open views by message number.
#[derive(Clone, Default)]
pub struct Views(HashMap<u64, View>);

impl Views {
    /// The view of message `seq` (`text`, or `raw` bytes for the hexdump).
    pub fn get(&mut self, seq: u64, text: &str) -> &mut View {
        self.0.entry(seq).or_insert_with(|| {
            let (json, pretty) = parse_content(text);
            View {
                json,
                pretty: pretty.into(),
                hex: None,
            }
        })
    }

    /// Keep the views of these messages only.
    pub fn retain(&mut self, keep: impl Fn(u64) -> bool) {
        self.0.retain(|seq, _| keep(*seq));
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.0.len()
    }
}

impl View {
    /// The hexdump of `bytes`, the first [`HEX_PREVIEW`] of them.
    pub fn hex(&mut self, bytes: &[u8]) -> Arc<str> {
        self.hex
            .get_or_insert_with(|| {
                let shown = &bytes[..bytes.len().min(HEX_PREVIEW)];
                let mut dump = hexdump(shown);
                if bytes.len() > shown.len() {
                    dump.push_str(&format!(
                        "… {} more bytes not shown\n",
                        bytes.len() - shown.len()
                    ));
                }
                dump.into()
            })
            .clone()
    }
}

/// How long a new message stays highlighted.
pub const NEW_FOR: Duration = Duration::from_millis(2500);

/// What the response list keeps between frames.
#[derive(Default)]
pub struct ListState {
    /// Opened messages, by sequence number.
    pub open: BTreeSet<u64>,
    /// Messages showing their hexdump.
    pub hex: BTreeSet<u64>,
    /// The open messages' views.
    pub views: Views,
}

impl ListState {
    /// Forget messages before `first` (dropped from the history) and the
    /// views of closed ones.
    pub fn prune(&mut self, first: Option<u64>) {
        let first = first.unwrap_or(u64::MAX);
        self.open.retain(|seq| *seq >= first);
        self.hex.retain(|seq| *seq >= first);
        let open = &self.open;
        self.views.retain(|seq| open.contains(&seq));
    }
}

fn kind_label(direction: Direction) -> (&'static str, Color32) {
    match direction {
        Direction::In => ("↙", green()),
        Direction::Out => ("↗", blue()),
        Direction::Info => ("ⓘ", muted()),
        Direction::Error => ("!", red()),
    }
}

/// One event of the list: the direction, its content on one line, the
/// time and, for messages, a chevron that opens the content with its
/// hexdump / JSON or raw tabs. New messages are tinted for 2.5 s.
pub fn event_row(ui: &mut Ui, event: &Event, state: &mut ListState) {
    let openable = matches!(event.direction, Direction::In | Direction::Out);
    let open = openable && state.open.contains(&event.seq);
    let age = event.at.elapsed();
    let fresh = openable && age < NEW_FOR;
    let fill = if fresh {
        ui.ctx().request_repaint_after(NEW_FOR.saturating_sub(age));
        tint(accent(), 0.10)
    } else if open {
        lift()
    } else {
        Color32::TRANSPARENT
    };
    let (glyph, color) = kind_label(event.direction);
    let frame = Frame::new()
        .fill(fill)
        .corner_radius(4)
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            let header = ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(glyph).color(color).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if openable {
                        let icon = if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        };
                        let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        icon.paint(ui, rect.center(), 14., muted());
                    } else {
                        ui.add_space(16.);
                    }
                    ui.label(
                        RichText::new(bruno_http::trace::iso8601(event.time))
                            .monospace()
                            .size(11.)
                            .color(muted()),
                    )
                    .on_hover_text(format!("+{:.2}s", event.elapsed.as_secs_f32()));
                    if !event.label.is_empty() {
                        ui.label(RichText::new(&event.label).size(11.).color(muted()));
                    }
                    let line: String = event
                        .text
                        .chars()
                        .take(240)
                        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                        .collect();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(if line.is_empty() { "(empty)" } else { &line })
                                    .monospace()
                                    .color(if event.direction == Direction::Error {
                                        red()
                                    } else {
                                        ink()
                                    }),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    });
                });
            });
            let toggle = ui.interact(
                header.response.rect,
                ui.id().with(("ws-event", event.seq)),
                if openable {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if openable && toggle.clicked() && !state.open.remove(&event.seq) {
                state.open.insert(event.seq);
            }
            if open {
                let hex = state.hex.contains(&event.seq);
                let view = state.views.get(event.seq, &event.text);
                let json = view.json;
                let shown = if hex {
                    view.hex(event.raw.as_deref().unwrap_or(event.text.as_bytes()))
                } else {
                    view.pretty.clone()
                };
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .selectable_label(!hex, if json { "json" } else { "raw" })
                            .clicked()
                        {
                            state.hex.remove(&event.seq);
                        }
                        if ui.selectable_label(hex, "hexdump").clicked() {
                            state.hex.insert(event.seq);
                        }
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(event.text.clone());
                        }
                    });
                });
                let mode = if json && !hex {
                    crate::codeedit::Mode::Json
                } else {
                    crate::codeedit::Mode::Plain
                };
                ScrollArea::both()
                    .id_salt(("ws-event-body", event.seq))
                    .max_height(300.)
                    .show(ui, |ui| crate::codeedit::view(ui, &shown, mode));
            }
        });
    let _ = frame;
}

/// What the request's message list keeps between frames.
#[derive(Default)]
pub struct ComposerState {
    /// Open messages, by index; the selected one opens by default.
    pub open: Option<BTreeSet<usize>>,
    /// The message being renamed and its draft name.
    pub renaming: Option<(usize, String)>,
    /// Focus the rename field of a new message.
    pub focus_new: bool,
}

/// What the message list asks for.
#[derive(Default, PartialEq, Eq, Debug)]
pub struct ComposerOutput {
    pub changed: bool,
    /// Send this message.
    pub send: Option<usize>,
    /// This message was clicked: it becomes the selected one.
    pub select: Option<usize>,
}

/// Bruno's `WsBody`: every message, each with its name (double-click to
/// rename), type, Send and delete buttons, opened and closed with its
/// header (Enter or Space when focused); a click selects it.
pub fn composer(ui: &mut Ui, req: &mut Request, state: &mut ComposerState) -> ComposerOutput {
    let mut out = ComposerOutput::default();
    if req.messages.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(20.);
            ui.label(RichText::new("No WebSocket messages available").color(muted()));
            ui.add_space(6.);
            if ui.button("Add message").clicked() {
                add_message(req, state);
                out.changed = true;
            }
        });
        return out;
    }
    req.selected = req.selected.min(req.messages.len() - 1);
    let open = state
        .open
        .get_or_insert_with(|| [req.selected].into_iter().collect());
    let mut remove = None;
    let mut toggle = None;
    let count = req.messages.len();
    for i in 0..count {
        let selected = i == req.selected;
        let is_open = open.contains(&i);
        let message = &mut req.messages[i];
        ui.push_id(("ws-message", i), |ui| {
            let fill = if selected {
                lift()
            } else {
                Color32::TRANSPARENT
            };
            Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1_f32, if selected { accent() } else { edge() }))
                .corner_radius(4)
                .inner_margin(Margin::symmetric(6, 4))
                .show(ui, |ui| {
                    let header = ui.horizontal(|ui| {
                        let icon = if is_open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        };
                        let (rect, chevron) =
                            ui.allocate_exact_size(vec2(16., 18.), Sense::click());
                        icon.paint(ui, rect.center(), 14., muted());
                        if chevron.clicked() {
                            toggle = Some(i);
                        }
                        let display = if message.name.is_empty() {
                            format!("message {}", i + 1)
                        } else {
                            message.name.clone()
                        };
                        match &mut state.renaming {
                            Some((at, draft)) if *at == i => {
                                let field = ui.add(
                                    TextEdit::singleline(draft)
                                        .desired_width(180.)
                                        .hint_text("Message name"),
                                );
                                if std::mem::take(&mut state.focus_new) {
                                    field.request_focus();
                                }
                                let (enter, escape) = ui.input(|i| {
                                    (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape))
                                });
                                if escape {
                                    state.renaming = None;
                                } else if enter || field.lost_focus() {
                                    if let Some((_, draft)) = state.renaming.take() {
                                        let name = draft.trim().to_owned();
                                        if !name.is_empty() && name != message.name {
                                            message.name = name;
                                            out.changed = true;
                                        }
                                    }
                                }
                            }
                            _ => {
                                let color = if selected { ink() } else { muted() };
                                let label = ui
                                    .add(
                                        Label::new(RichText::new(&display).color(color).strong())
                                            .truncate()
                                            .sense(Sense::click()),
                                    )
                                    .on_hover_text(&display);
                                if label.double_clicked() {
                                    state.renaming = Some((i, display.clone()));
                                    state.focus_new = true;
                                } else if label.clicked() {
                                    out.select = Some(i);
                                }
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if Icon::Trash.button(ui, "Delete message").clicked() {
                                remove = Some(i);
                            }
                            if Icon::Send.button(ui, "Send message").clicked() {
                                out.send = Some(i);
                            }
                            ComboBox::from_id_salt(("ws-kind", i))
                                .width(70.)
                                .selected_text(&message.kind)
                                .show_ui(ui, |ui| {
                                    for kind in ["text", "json", "xml", "binary"] {
                                        out.changed |= ui
                                            .selectable_value(
                                                &mut message.kind,
                                                kind.to_owned(),
                                                kind,
                                            )
                                            .changed();
                                    }
                                });
                        });
                    });
                    let header_click =
                        ui.interact(header.response.rect, ui.id().with("header"), Sense::click());
                    if header_click.clicked() {
                        out.select = Some(i);
                    }
                    if header_click.has_focus()
                        && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space))
                    {
                        toggle = Some(i);
                    }
                    if is_open {
                        let hint = if message.kind == "binary" {
                            "Base64 bytes, e.g. AAH/"
                        } else {
                            "Message or {{variable}}"
                        };
                        let mode = match message.kind.as_str() {
                            "json" => crate::codeedit::Mode::Json,
                            "xml" => crate::codeedit::Mode::Xml,
                            _ => crate::codeedit::Mode::Plain,
                        };
                        ui.allocate_ui(vec2(ui.available_width(), 160.), |ui| {
                            ScrollArea::vertical()
                                .id_salt(("ws-body", i))
                                .max_height(220.)
                                .show(ui, |ui| {
                                    out.changed |=
                                        crate::codeedit::code(ui, &mut message.data, hint, mode);
                                });
                        });
                    }
                });
        });
        ui.add_space(4.);
    }
    if let Some(i) = out.send.or(out.select) {
        out.changed |= req.selected != i;
        req.selected = i;
    }
    if let Some(i) = toggle {
        let open = state.open.get_or_insert_with(BTreeSet::new);
        if !open.remove(&i) {
            open.insert(i);
        }
    }
    if let Some(i) = remove {
        req.messages.remove(i);
        out.changed = true;
        if let Some(open) = &mut state.open {
            *open = open
                .iter()
                .filter(|&&o| o != i)
                .map(|&o| if o > i { o - 1 } else { o })
                .collect();
        }
        if req.selected > i || req.selected >= req.messages.len() {
            req.selected = req.selected.saturating_sub(1);
        }
        state.renaming = None;
        if out.send == Some(i) {
            out.send = None;
        }
    }
    if ui.button("+ Add message").clicked() {
        add_message(req, state);
        out.changed = true;
    }
    out
}

/// Add a message after the last, select and open it, and start renaming
/// it (Bruno focuses a new message's name).
fn add_message(req: &mut Request, state: &mut ComposerState) {
    let index = req.messages.len();
    req.messages.push(Payload {
        name: format!("message {}", index + 1),
        ..Default::default()
    });
    req.selected = index;
    state.open.get_or_insert_with(BTreeSet::new).insert(index);
    state.renaming = Some((index, format!("message {}", index + 1)));
    state.focus_new = true;
}

#[cfg(test)]
pub fn tests_add(req: &mut Request, state: &mut ComposerState) {
    add_message(req, state);
}

#[cfg(test)]
mod view_tests {
    use super::*;

    #[test]
    fn views_are_worked_out_once_and_pruned_with_their_rows() {
        let mut state = ListState::default();
        let view = state.views.get(3, "{\"a\":1}");
        assert!(view.json);
        assert_eq!(&*view.pretty, "{\n  \"a\": 1\n}");
        let first = view.hex(b"ab");
        // The same message's view is kept, not worked out again.
        let again = state.views.get(3, "changed").hex(b"other");
        assert!(Arc::ptr_eq(&first, &again));
        // A large message's hexdump shows its first 64 KiB.
        let big = vec![0u8; HEX_PREVIEW + 10];
        let dump = state.views.get(4, "").hex(&big);
        assert!(dump.ends_with("… 10 more bytes not shown\n"));
        assert_eq!(dump.lines().count(), HEX_PREVIEW / 16 + 1);
        // Pruning drops dropped-off rows and the views of closed ones.
        state.open.extend([1, 3, 4]);
        state.hex.extend([1, 4]);
        state.prune(Some(3));
        assert_eq!(state.open.iter().copied().collect::<Vec<_>>(), [3, 4]);
        assert_eq!(state.hex.iter().copied().collect::<Vec<_>>(), [4]);
        assert_eq!(state.views.count(), 2);
        state.open.remove(&4);
        state.prune(Some(3));
        assert_eq!(state.views.count(), 1);
    }
}
