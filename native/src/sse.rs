//! A live, bounded SSE preview. The HTTP client keeps the original bytes for
//! post-response scripts and the normal response viewer when the stream ends.
use crate::theme::{accent, green, muted, red};
use eframe::egui::{self, Context, ScrollArea, Ui};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_EVENTS: usize = 2048;
const MAX_HISTORY: usize = 2 * 1024 * 1024;
const MAX_FRAME: usize = 64 * 1024;

/// A row's height, and what an open row adds.
const ROW: f32 = 20.;
const OPEN: f32 = 300.;

/// Opened rows (by event number) and those showing their hexdump.
#[derive(Clone, Default)]
struct Open {
    rows: std::collections::BTreeSet<u64>,
    hex: std::collections::BTreeSet<u64>,
    /// The open rows' views, worked out once.
    views: crate::ws::Views,
}

/// One event: its number and line; a click opens its data as JSON or
/// raw text, or as a hexdump (Bruno's `WSMessagesList` for streams).
fn row(ui: &mut Ui, number: u64, line: &str, data: &str, open: &mut Open) {
    let is_open = open.rows.contains(&number);
    let header = ui
        .horizontal(|ui| {
            ui.set_height(ROW);
            let icon = if is_open {
                crate::theme::Icon::ChevronDown
            } else {
                crate::theme::Icon::ChevronRight
            };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(14., 14.), egui::Sense::hover());
            icon.paint(ui, rect.center(), 12., muted());
            ui.colored_label(accent(), number.to_string());
            ui.add(
                egui::Label::new(egui::RichText::new(line).monospace())
                    .truncate()
                    .selectable(false),
            );
        })
        .response;
    let click = ui.interact(
        header.rect,
        ui.id().with(("sse-row", number)),
        egui::Sense::click(),
    );
    if click.clicked() && !open.rows.remove(&number) {
        open.rows.insert(number);
    }
    if !is_open {
        return;
    }
    let hex = open.hex.contains(&number);
    let view = open.views.get(number, data);
    let json = view.json;
    let text = if hex {
        view.hex(data.as_bytes())
    } else {
        view.pretty.clone()
    };
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .selectable_label(!hex, if json { "json" } else { "raw" })
                .clicked()
            {
                open.hex.remove(&number);
            }
            if ui.selectable_label(hex, "hexdump").clicked() {
                open.hex.insert(number);
            }
        });
    });
    let mode = if json && !hex {
        crate::codeedit::Mode::Json
    } else {
        crate::codeedit::Mode::Plain
    };
    ScrollArea::both()
        .id_salt(("sse-open", number))
        .max_height(OPEN - 30.)
        .show(ui, |ui| crate::codeedit::view(ui, &text, mode));
}

#[derive(Default)]
pub struct Stream {
    shared: Arc<Mutex<Feed>>,
}

#[derive(Default)]
struct Feed {
    started: Option<Instant>,
    stopped: Option<Instant>,
    status: u16,
    received: u64,
    count: u64,
    history_bytes: usize,
    rows: VecDeque<Arc<str>>,
    /// Each row's data lines, joined by line breaks, for its open view.
    data: VecDeque<Arc<str>>,
    frame: Vec<u8>,
    overflow: bool,
    last_cr: bool,
    line_empty: bool,
}

impl Feed {
    fn push(&mut self, status: u16, bytes: &[u8]) {
        if self.stopped.is_some() {
            return;
        }
        if self.started.is_none() {
            self.started = Some(Instant::now());
            self.status = status;
            self.line_empty = true;
        }
        self.received += bytes.len() as u64;
        // A CRLF can straddle two HTTP chunks, as can any UTF-8 character.
        for &byte in bytes {
            let skip = self.last_cr && byte == b'\n';
            self.last_cr = byte == b'\r';
            if skip {
                continue;
            }
            let newline = matches!(byte, b'\r' | b'\n');
            if newline && self.line_empty {
                self.finish_frame();
                continue;
            }
            self.line_empty = newline;
            if self.frame.len() < MAX_FRAME {
                self.frame.push(if newline { b'\n' } else { byte });
            } else {
                self.overflow = true;
            }
        }
    }

    fn finish_frame(&mut self) {
        let frame = String::from_utf8_lossy(&self.frame);
        let mut text = String::new();
        let mut data = false;
        let mut payload = String::new();
        for line in frame.trim_start_matches('\u{feff}').lines() {
            if line.starts_with(':') {
                continue;
            }
            let (key, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match key {
                "id" if !value.contains('\0') => text.push_str(&format!("#{value}   ")),
                "event" => text.push_str(&format!("{value}   ")),
                "data" => {
                    if data {
                        text.push_str(" ↵ ");
                        payload.push('\n');
                    }
                    text.push_str(value);
                    payload.push_str(value);
                    data = true;
                }
                _ => {}
            }
        }
        self.frame.clear();
        if std::mem::take(&mut self.overflow) {
            text.push_str(" … [preview truncated]");
        } else if !data {
            return;
        }
        self.count += 1;
        self.history_bytes += text.len() + payload.len();
        self.rows.push_back(text.into());
        self.data.push_back(payload.into());
        while self.rows.len() > MAX_EVENTS || self.history_bytes > MAX_HISTORY {
            let line = self.rows.pop_front().unwrap().len();
            let data = self.data.pop_front().map_or(0, |d| d.len());
            self.history_bytes -= line + data;
        }
    }
}

impl Stream {
    pub fn started(&self) -> bool {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .started
            .is_some()
    }

    pub fn stop(&self) {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stopped = Some(Instant::now());
    }

    pub fn observer(&self, ctx: Context) -> bruno_http::StreamObserver {
        let shared = self.shared.clone();
        Arc::new(move |status, bytes| {
            shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(status, bytes);
            ctx.request_repaint_after(Duration::from_millis(32));
        })
    }

    pub fn show(&self, ui: &mut Ui, running: bool) -> bool {
        let feed = self
            .shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(start) = feed.started else {
            return false;
        };
        let elapsed = feed
            .stopped
            .unwrap_or_else(Instant::now)
            .duration_since(start);
        let (status, count, size) = (feed.status, feed.count, feed.received);
        let rows = feed.rows.clone();
        let data = feed.data.clone();
        drop(feed);
        if running {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                if running { green() } else { muted() },
                match (status, running) {
                    (101, true) => "GraphQL WS • Live",
                    (101, false) => "GraphQL WS • Stopped",
                    (_, true) => "SSE • Live",
                    (_, false) => "SSE • Stopped",
                },
            );
            if status != 101 {
                let tint = match crate::response::status_ok(status) {
                    Some(true) => green(),
                    Some(false) => red(),
                    None => muted(),
                };
                ui.colored_label(tint, crate::response::status_text(status, running));
            }
            ui.label(format!(
                "{:.1}s   ·   {}   ·   {count} events",
                elapsed.as_secs_f32(),
                crate::response::format_size(size, 2)
            ));
            if count > rows.len() as u64 {
                ui.weak(format!("Latest {}", rows.len()));
            }
            if ui.small_button("Copy events").clicked() {
                ui.ctx().copy_text(
                    rows.iter()
                        .map(AsRef::as_ref)
                        .collect::<Vec<&str>>()
                        .join("\n"),
                );
            }
        });
        ui.separator();
        let first = count - rows.len() as u64 + 1;
        let open_id = ui.id().with("sse-open");
        let mut open: Open = ui.data(|d| d.get_temp(open_id)).unwrap_or_default();
        // Rows that dropped off the history are no longer open.
        open.rows.retain(|n| *n >= first);
        open.hex.retain(|n| *n >= first);
        let rows_open = open.rows.clone();
        open.views.retain(|n| rows_open.contains(&n));
        // Row tops: a row opened shows its data below its line.
        let mut tops = Vec::with_capacity(rows.len() + 1);
        let mut y = 0.;
        for i in 0..rows.len() {
            tops.push(y);
            y += if open.rows.contains(&(first + i as u64)) {
                ROW + OPEN
            } else {
                ROW
            };
        }
        tops.push(y);
        ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let origin = ui.min_rect().min;
                let width = ui.available_width();
                ui.set_height(y);
                let start = tops.partition_point(|t| *t + OPEN + ROW < viewport.min.y);
                for i in start..rows.len() {
                    if tops[i] > viewport.max.y {
                        break;
                    }
                    let number = first + i as u64;
                    let height = tops[i + 1] - tops[i];
                    let rect = egui::Rect::from_min_size(
                        origin + egui::vec2(0., tops[i]),
                        egui::vec2(width, height),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        row(ui, number, &rows[i], &data[i], &mut open);
                    });
                }
            });
        ui.data_mut(|d| d.insert_temp(open_id, open));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_survive_split_utf8_crlf_comments_and_empty_data() {
        let mut feed = Feed::default();
        let stream="\u{feff}: hello\r\n\r\nid: 7\r\nevent: demo\r\ndata: 你好\r\ndata: world\r\n\r\ndata\r\rdata: mid";
        for b in stream.as_bytes() {
            feed.push(200, &[*b]);
        }
        assert_eq!(feed.count, 2);
        assert_eq!(feed.rows[0].as_ref(), "#7   demo   你好 ↵ world");
        assert_eq!(feed.rows[1].as_ref(), "");
        feed.push(200, b"dle\n\n");
        assert_eq!(feed.rows[2].as_ref(), "middle");
    }

    #[test]
    fn preview_is_bounded_and_recovers_from_large_events() {
        let mut feed = Feed::default();
        feed.push(200, &vec![b'x'; MAX_FRAME * 2]);
        assert_eq!(feed.frame.len(), MAX_FRAME);
        feed.push(200, b"\n\ndata: next\n\n");
        assert!(feed.rows[0].contains("truncated"));
        assert_eq!(feed.rows[1].as_ref(), "next");
        feed.push(200, &b"data: tick\n\n".repeat(MAX_EVENTS));
        assert_eq!(feed.rows.len(), MAX_EVENTS);
        // The line and its data are both kept.
        assert_eq!(feed.history_bytes, MAX_EVENTS * 8);
    }

    #[test]
    fn events_keep_their_data_and_open_headless() {
        let mut feed = Feed::default();
        feed.push(200, b"event: a\ndata: {\"x\": 1}\ndata: \xc3\xbc\n\n");
        assert_eq!(feed.data[0].as_ref(), "{\"x\": 1}\n\u{fc}");
        feed.push(200, &b"data: tick\n\n".repeat(MAX_EVENTS + 5));
        assert_eq!(feed.data.len(), feed.rows.len());
        let stream = Stream::default();
        stream
            .shared
            .lock()
            .unwrap()
            .push(200, b"data: {\"a\": [1]}\n\ndata: plain\n\n");
        let ctx = eframe::egui::Context::default();
        crate::theme::install(&ctx);
        let open_all = |ctx: &eframe::egui::Context| {
            let mut open = Open::default();
            open.rows.extend([1, 2]);
            open.hex.insert(2);
            ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new("x"), open));
        };
        open_all(&ctx);
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.id().with("sse-open");
                    let mut open = Open::default();
                    open.rows.extend([1, 2]);
                    open.hex.insert(2);
                    ui.data_mut(|d| d.insert_temp(id, open));
                    assert!(stream.show(ui, false));
                });
            });
        }
    }
}
