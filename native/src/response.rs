use crate::theme::*;
use eframe::egui::*;
use std::{
    ops::Range,
    sync::{mpsc, Arc},
    time::Duration,
};

pub struct Reply {
    pub status: u16,
    pub elapsed: Duration,
    pub headers: Vec<(String, String)>,
    pub raw: Vec<u8>,
    pub report: String,
    pub failed: bool,
    pub view: Arc<Body>,
}

#[derive(Default)]
pub struct Viewer {
    section: usize,
    filter: String,
    matches: Vec<usize>,
    current: usize,
    jump: bool,
    pending: Option<mpsc::Receiver<(String, Vec<usize>)>>,
    searched: String,
}

pub struct Body {
    text: String,
    offsets: Vec<usize>,
}

// Insert whitespace only. Parsing to a JSON map would lose duplicate keys,
// significant digits and property order. Cap expansion for deep documents.
fn indent_json(source: &str) -> Option<String> {
    let src = source.trim();
    if !src.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(src).is_err() {
        return None;
    }
    let mut out = String::with_capacity(src.len());
    let mut quoted = false;
    let mut escape = false;
    let mut depth = 0usize;
    let mut last = ' ';
    for c in src.chars() {
        if out.len() > 64 * 1024 * 1024 {
            return None;
        }
        if quoted {
            out.push(c);
            if escape {
                escape = false
            } else if c == '\\' {
                escape = true
            } else if c == '"' {
                quoted = false
            }
            last = c;
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let close = matches!(c, ']' | '}');
        if close {
            depth = depth.checked_sub(1)?
        }
        if last == ',' || (matches!(last, '{' | '[') != close) {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', depth * 2));
        }
        out.push(c);
        match c {
            '{' | '[' => depth += 1,
            ':' => out.push(' '),
            '"' => quoted = true,
            _ => {}
        }
        last = c;
    }
    Some(out)
}

impl Body {
    pub fn new(raw: &[u8]) -> Self {
        let source = String::from_utf8_lossy(raw);
        let text = indent_json(&source).unwrap_or_else(|| source.into_owned());
        let mut offsets = vec![0];
        for (i, ch) in text.char_indices() {
            if ch == '\n' {
                offsets.push(i + 1);
            } else if i - offsets.last().unwrap() >= 1024 {
                offsets.push(i);
            }
        }
        Self { text, offsets }
    }
    fn line(&self, i: usize) -> &str {
        self.text[self.offsets[i]..self.offsets.get(i + 1).copied().unwrap_or(self.text.len())]
            .trim_end_matches(['\r', '\n'])
    }
    fn draw(&self, ui: &mut Ui, range: Range<usize>, matches: &[usize], cursor: usize) {
        for i in range {
            let line = self.line(i);
            let color = match line.trim_start().chars().next() {
                Some('"') => GREEN,
                Some('0'..='9' | '-') => ACCENT,
                Some('t' | 'f' | 'n') => BLUE,
                _ => INK,
            };
            let galley =
                ui.painter()
                    .layout_no_wrap(line.to_owned(), FontId::monospace(13.), color);
            let size = vec2(ui.available_width().max(86. + galley.size().x), 19.);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            if let Ok(pos) = matches.binary_search(&i) {
                ui.painter().rect_filled(
                    rect,
                    0,
                    if pos == cursor {
                        Color32::from_rgb(255, 239, 179)
                    } else {
                        LIFT
                    },
                );
            }
            ui.painter().text(
                rect.left_center() + vec2(58., 0.),
                Align2::RIGHT_CENTER,
                (i + 1).to_string(),
                FontId::monospace(11.),
                MUTED,
            );
            let text_rect = Rect::from_min_max(rect.min + vec2(74., 0.), rect.max);
            let mut row = ui.new_child(
                UiBuilder::new()
                    .id_salt(i)
                    .max_rect(text_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            row.add(Label::new(galley).selectable(true).extend());
        }
    }
}

impl Viewer {
    fn search(&mut self, ctx: &Context, body: &Arc<Body>) {
        // Coalesce edits while scanning a large response. The channel belongs
        // to this viewer, so replacing a reply also drops stale results.
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((query, rows)) => {
                    self.pending = None;
                    if query == self.filter {
                        self.searched = query;
                        self.matches = rows;
                        self.current = 0;
                        self.jump = true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        if self.searched == self.filter || self.filter.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let body = body.clone();
        let ctx = ctx.clone();
        let query = self.filter.clone();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let rows = (0..body.offsets.len())
                .filter(|i| body.line(*i).contains(&query))
                .collect();
            let _ = tx.send((query, rows));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut Ui, reply: &Reply) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            for (i, title) in ["Body", "Headers", "Tests & log"].iter().enumerate() {
                if tab(ui, title, self.section == i).clicked() {
                    self.section = i
                }
            }
            if reply.failed {
                ui.colored_label(RED, "Failed");
            }
            ui.horizontal(|ui| {
                ui.label(format!("{:.1} KiB", reply.raw.len() as f64 / 1024.));
                ui.separator();
                ui.label(format!("{} ms", reply.elapsed.as_millis()));
                ui.separator();
                ui.colored_label(
                    if reply.status < 400 { GREEN } else { RED },
                    format!("HTTP {}", reply.status),
                );
            });
        });
        ui.separator();
        if self.section != 0 {
            ScrollArea::both().id_salt(self.section).show(ui, |ui| {
                if self.section == 1 {
                    Grid::new("response-headers").striped(true).show(ui, |ui| {
                        for (name, value) in &reply.headers {
                            ui.colored_label(MUTED, name);
                            ui.monospace(value);
                            ui.end_row();
                        }
                    });
                } else if reply.report.is_empty() {
                    ui.weak("No tests or console output");
                } else {
                    ui.monospace(&reply.report);
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            let search = ui.add(
                TextEdit::singleline(&mut self.filter)
                    .hint_text("Find in response")
                    .desired_width(142.),
            );
            if search.changed() {
                self.matches.clear();
                self.searched.clear();
                self.current = 0;
                self.jump = true;
            }
            self.search(ui.ctx(), &reply.view);
            if !self.filter.is_empty() {
                let count = self.matches.len();
                if self.pending.is_some() {
                    ui.spinner();
                } else if count > 0 {
                    if ui.small_button("<").clicked() {
                        self.current = (self.current + count - 1) % count;
                        self.jump = true
                    }
                    if ui.small_button(">").clicked()
                        || (search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        self.current = (self.current + 1) % count;
                        self.jump = true;
                        search.request_focus();
                    }
                    ui.label(format!("{}/{}", self.current + 1, count));
                } else {
                    ui.weak("No match");
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Copy raw").clicked() {
                    ui.ctx()
                        .copy_text(String::from_utf8_lossy(&reply.raw).into_owned());
                }
            });
        });
        ui.spacing_mut().item_spacing.y = 0.;
        let mut scroll = ScrollArea::both().auto_shrink([false, false]);
        if std::mem::take(&mut self.jump) {
            scroll = scroll.vertical_scroll_offset(
                self.matches.get(self.current).copied().unwrap_or(0) as f32 * 19.,
            );
        }
        scroll.show_rows(ui, 19., reply.view.offsets.len(), |ui, range| {
            reply.view.draw(ui, range, &self.matches, self.current)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pretty_preserves_keys_and_number_lexemes() {
        let json = r#"{"a":[{},true],"a":1.2000000000000000001,"b":"\\\"{"}"#;
        assert_eq!(indent_json(json).unwrap().replace(['\n', ' '], ""), json);
        assert!(indent_json("[oops").is_none());
        assert_eq!(Body::new("文".repeat(1600).as_bytes()).offsets.len(), 5);
    }
    #[test]
    #[ignore = "release-only headless drawing benchmark"]
    fn scroll_10_mib() {
        let row = r#"{"name":"Bruno","latency":123,"ok":true},"#;
        let count = 10 * 1024 * 1024 / row.len() + 1;
        let json = format!("[{}null]", row.repeat(count));
        let start = std::time::Instant::now();
        let body = Body::new(json.as_bytes());
        let preparation = start.elapsed();
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let mut samples = Vec::new();
        for frame in 0..220 {
            let now = std::time::Instant::now();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 650.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::both()
                        .vertical_scroll_offset(frame as f32 * 114.)
                        .show_rows(ui, 19., body.offsets.len(), |ui, r| {
                            body.draw(ui, r, &[], 0)
                        });
                });
            });
            std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
            if frame >= 20 {
                samples.push(now.elapsed())
            }
        }
        samples.sort();
        println!(
            "{} bytes, {} rows, preparation {:?}, drawing p95 {:?} (CPU, no window or GPU)",
            json.len(),
            body.offsets.len(),
            preparation,
            samples[189]
        );
    }
}
