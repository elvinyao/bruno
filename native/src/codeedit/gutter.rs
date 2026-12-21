//! The code editor's gutter: line numbers (red and underlined on a JSON
//! lint error, whose message shows on hover), fold arrows, and the marker
//! after a folded block that opens it again.
use super::fold::{self, Block, Folds};
use super::layout::{Mode, SYNTAX_LIMIT};
use super::lint;
use super::marks;
use crate::theme::*;
use eframe::egui::text::CCursor;
use eframe::egui::*;
use std::sync::Arc;

/// Room for the line numbers and the fold arrows.
pub const WIDTH: f32 = 50.;
/// Where the line numbers end, from the gutter's left edge.
const NUMBERS: f32 = 33.;
/// The centre of the fold arrows.
const ARROWS: f32 = 42.;

/// The gutter's state, kept per editor between frames.
#[derive(Clone, Default)]
pub struct Gutter {
    pub folds: Folds,
    blocks: Option<(u64, Arc<Vec<Block>>)>,
    lint: Option<(u64, Option<lint::Error>)>,
    /// The line of every row of the last galley drawn.
    rows: Option<(Arc<Galley>, Arc<Vec<u32>>)>,
    /// The markers of folded blocks, by opening bracket, for one text:
    /// counting a JSON block's entries parses it, so once per edit.
    markers: (u64, Vec<(usize, String)>),
}

fn key(text: &str, mode: Mode) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    marks::fingerprint(text.as_bytes()).hash(&mut hasher);
    mode.hash(&mut hasher);
    hasher.finish()
}

impl Gutter {
    /// The foldable blocks of `text`, found again only when it changed.
    pub fn blocks(&mut self, text: &str, mode: Mode) -> Arc<Vec<Block>> {
        if !fold::folds(mode) || text.len() > SYNTAX_LIMIT {
            return Default::default();
        }
        let key = key(text, mode);
        match &self.blocks {
            Some((at, blocks)) if *at == key => blocks.clone(),
            _ => {
                let blocks = Arc::new(fold::blocks(text, mode));
                self.blocks = Some((key, blocks.clone()));
                blocks
            }
        }
    }

    /// The JSON lint error of `text`, found again only when it changed.
    pub fn lint(&mut self, text: &str, mode: Mode) -> Option<lint::Error> {
        // Very large text is not linted, as Bruno's degraded editor.
        if mode != Mode::Json || text.len() > SYNTAX_LIMIT {
            return None;
        }
        let key = key(text, mode);
        match &self.lint {
            Some((at, error)) if *at == key => error.clone(),
            _ => {
                let error = lint::json(text);
                self.lint = Some((key, error.clone()));
                error
            }
        }
    }

    /// A language service's lint error of `text`, found again only when
    /// the text or the service changed.
    pub fn lint_service(
        &mut self,
        text: &str,
        mode: Mode,
        service: &dyn super::service::Service,
    ) -> Option<lint::Error> {
        if text.len() > SYNTAX_LIMIT {
            return None;
        }
        let key = key(text, mode) ^ service.stamp().rotate_left(17);
        match &self.lint {
            Some((at, error)) if *at == key => error.clone(),
            _ => {
                let error = service.lint(text);
                self.lint = Some((key, error.clone()));
                error
            }
        }
    }

    /// The marker of a folded block, counted once per text.
    fn marker(&mut self, key: u64, text: &str, block: &Block, mode: Mode) -> String {
        if self.markers.0 != key {
            self.markers = (key, Vec::new());
        }
        if let Some((_, label)) = self.markers.1.iter().find(|(at, _)| *at == block.open) {
            return label.clone();
        }
        let label = fold::marker(text, block, mode);
        self.markers.1.push((block.open, label.clone()));
        label
    }

    fn row_lines(&mut self, galley: &Arc<Galley>) -> Arc<Vec<u32>> {
        if let Some((cached, lines)) = &self.rows {
            if Arc::ptr_eq(cached, galley) {
                return lines.clone();
            }
        }
        let mut line = 0u32;
        let lines: Vec<u32> = galley
            .rows
            .iter()
            .map(|row| {
                let this = line;
                if row.row.ends_with_newline {
                    line += 1;
                }
                this
            })
            .collect();
        let lines = Arc::new(lines);
        self.rows = Some((galley.clone(), lines.clone()));
        lines
    }

    /// Paint the gutter left of the drawn text edit and answer its clicks.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &Ui,
        id: Id,
        left: f32,
        text: &str,
        mode: Mode,
        output: &text_edit::TextEditOutput,
        blocks: &[Block],
        lint: Option<&lint::Error>,
    ) {
        let galley = output.galley.clone();
        let origin = output.galley_pos;
        let lines = self.row_lines(&galley);
        let clip = ui.clip_rect();
        let painter = ui.painter();
        let font = TextStyle::Monospace.resolve(ui.style());
        let rect = Rect::from_x_y_ranges(left..=left + WIDTH, output.response.rect.y_range());
        let response = ui.interact(rect, id, Sense::click());
        let pointer = response.hover_pos();
        let first = galley
            .rows
            .partition_point(|r| origin.y + r.rect().max.y < clip.top());
        let mut pointed_line = None;
        for (i, row) in galley.rows.iter().enumerate().skip(first) {
            let rect = row.rect().translate(origin.to_vec2());
            if rect.min.y > clip.bottom() {
                break;
            }
            let starts_line = i == 0 || galley.rows[i - 1].row.ends_with_newline;
            if rect.height() < 0.5 || !starts_line {
                continue;
            }
            let line = lines[i] as usize;
            if pointer.is_some_and(|p| p.y >= rect.min.y && p.y < rect.max.y) {
                pointed_line = Some(line);
            }
            let error = lint.is_some_and(|e| e.line == line);
            let color = if error { red() } else { muted() };
            let number = painter.text(
                pos2(left + NUMBERS, rect.min.y),
                Align2::RIGHT_TOP,
                (line + 1).to_string(),
                font.clone(),
                color,
            );
            if error {
                painter.hline(
                    number.x_range(),
                    number.bottom() - 1.,
                    Stroke::new(1.0_f32, red()),
                );
            }
            if let Ok(b) = blocks.binary_search_by_key(&line, |b| b.line) {
                let folded = self.folds.open.contains(&blocks[b].open);
                let c = pos2(left + ARROWS, rect.center().y);
                let s = 3.5;
                let points = if folded {
                    vec![
                        c + vec2(-s * 0.6, -s),
                        c + vec2(s * 0.8, 0.),
                        c + vec2(-s * 0.6, s),
                    ]
                } else {
                    vec![
                        c + vec2(-s, -s * 0.6),
                        c + vec2(s, -s * 0.6),
                        c + vec2(0., s * 0.8),
                    ]
                };
                painter.add(Shape::convex_polygon(points, muted(), Stroke::NONE));
            }
        }
        if let (Some(line), Some(error)) = (pointed_line, lint) {
            if error.line == line {
                response.clone().on_hover_ui_at_pointer(|ui| {
                    ui.label(RichText::new(&error.message).size(12.).color(red()));
                });
            }
        }
        if response.clicked() {
            if let Some(line) = pointed_line {
                if let Ok(b) = blocks.binary_search_by_key(&line, |b| b.line) {
                    self.folds.toggle(blocks[b].open, text);
                }
            }
        }
        // The marker after each folded block's opening bracket.
        let folded: Vec<Block> = blocks
            .iter()
            .filter(|b| self.folds.open.contains(&b.open))
            .copied()
            .collect();
        let text_key = if folded.is_empty() {
            0
        } else {
            key(text, mode)
        };
        for block in &folded {
            let Some(nl) = text[block.open..].find('\n').map(|i| block.open + i) else {
                continue;
            };
            let at = galley
                .pos_from_cursor(CCursor::new(marks::char_of_byte(text, nl)))
                .translate(origin.to_vec2());
            if at.max.y < clip.top() || at.min.y > clip.bottom() {
                continue;
            }
            let label = self.marker(text_key, text, block, mode);
            let galley = painter.layout_no_wrap(label, font.clone(), accent());
            let marker = Rect::from_min_size(at.left_top() + vec2(4., 0.), galley.size());
            painter.galley(marker.min, galley, accent());
            let click = ui
                .interact(marker, id.with(("marker", block.open)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if click.clicked() {
                self.folds.toggle(block.open, text);
            }
        }
    }
}

impl Folds {
    /// Open every folded block that hides byte `at`.
    pub fn open_at(&mut self, text: &str, blocks: &[Block], at: usize) {
        let hiding: Vec<usize> = blocks
            .iter()
            .filter(|b| self.open.contains(&b.open))
            .filter(|b| {
                fold::hidden(text, b)
                    .iter()
                    .any(|r| r.start < at && at < r.end)
            })
            .map(|b| b.open)
            .collect();
        self.open.retain(|o| !hiding.contains(o));
        self.remember(text);
    }
}
