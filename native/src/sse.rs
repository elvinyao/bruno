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
                    }
                    text.push_str(value);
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
        self.history_bytes += text.len();
        self.rows.push_back(text.into());
        while self.rows.len() > MAX_EVENTS || self.history_bytes > MAX_HISTORY {
            self.history_bytes -= self.rows.pop_front().unwrap().len();
        }
    }
}

impl Stream {
    pub fn started(&self) -> bool {
        self.shared.lock().unwrap().started.is_some()
    }

    pub fn stop(&self) {
        self.shared.lock().unwrap().stopped = Some(Instant::now());
    }

    pub fn observer(&self, ctx: Context) -> bruno_http::StreamObserver {
        let shared = self.shared.clone();
        Arc::new(move |status, bytes| {
            shared.lock().unwrap().push(status, bytes);
            ctx.request_repaint_after(Duration::from_millis(32));
        })
    }

    pub fn show(&self, ui: &mut Ui, running: bool) -> bool {
        let feed = self.shared.lock().unwrap();
        let Some(start) = feed.started else {
            return false;
        };
        let elapsed = feed
            .stopped
            .unwrap_or_else(Instant::now)
            .duration_since(start);
        let (status, count, size) = (feed.status, feed.count, feed.received);
        let rows = feed.rows.clone();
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
        ScrollArea::vertical()
            .stick_to_bottom(true)
            .show_rows(ui, 20., rows.len(), |ui, range| {
                for i in range {
                    ui.horizontal(|ui| {
                        ui.colored_label(accent(), (first + i as u64).to_string());
                        ui.add(
                            egui::Label::new(egui::RichText::new(rows[i].as_ref()).monospace())
                                .truncate()
                                .selectable(true),
                        );
                    });
                }
            });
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
        assert_eq!(feed.history_bytes, MAX_EVENTS * 4);
    }
}
