//! A language service for one code editor (GraphQL's, from the schema):
//! a completion list with the details of the highlighted entry, an
//! information card on hover whose Ctrl/Cmd+click opens the docs, a lint
//! error in the gutter, auto-closed and matched brackets, and paste that
//! turns unusual spaces into plain ones.
use super::layout::{Mode, SYNTAX_LIMIT};
use super::{marks, set_cursor, take_exact, Keys};
use crate::theme::*;
use eframe::egui::text::CCursor;
use eframe::egui::*;
use std::ops::Range;
use std::sync::Arc;

pub use super::lint::Error as LintError;

/// One entry of the completion list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub label: String,
    /// A type, shown beside the label.
    pub detail: String,
    pub doc: String,
    pub deprecated: Option<String>,
}

impl Hint {
    pub fn plain(label: &str) -> Self {
        Self {
            label: label.to_owned(),
            detail: String::new(),
            doc: String::new(),
            deprecated: None,
        }
    }
}

/// The completion list at a position and the text a pick replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HintList {
    pub replace: Range<usize>,
    pub hints: Vec<Hint>,
}

/// The card of the name under the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub range: Range<usize>,
    pub title: String,
    pub doc: String,
    pub deprecated: Option<String>,
    /// What a Ctrl/Cmd+click on the name hands back.
    pub jump: Option<String>,
}

pub trait Service {
    fn complete(&self, text: &str, at: usize) -> Option<HintList>;
    fn info(&self, text: &str, at: usize) -> Option<Info>;
    fn lint(&self, text: &str) -> Option<LintError>;
    /// Whether typing `typed` opens the list.
    fn opens_on(&self, typed: &str) -> bool;
    /// Changes when what the service knows changes.
    fn stamp(&self) -> u64;
}

#[derive(Clone, Default)]
pub(super) struct State {
    open: bool,
    selected: usize,
    /// Esc closed the list at this start; typing elsewhere reopens it.
    dismissed: Option<usize>,
    /// Ctrl+Space asked for the list.
    manual: bool,
    popup: Option<Rect>,
    /// The list found for (text, caret, stamp).
    cache: Option<(u64, Option<Arc<HintList>>)>,
    hover: Option<(u64, Option<Arc<Info>>)>,
    card: Option<Rect>,
}

impl State {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(test)]
    pub(super) fn card_shown(&self) -> bool {
        self.card.is_some()
    }
}

fn key(text: &str, at: usize, stamp: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    marks::fingerprint(text.as_bytes()).hash(&mut hasher);
    (text.len(), at, stamp).hash(&mut hasher);
    hasher.finish()
}

/// codemirror-graphql's `_onBeforeChange`: pasted en/em spaces, line and
/// paragraph separators and no-break spaces become plain spaces.
pub fn normalize_paste(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{a0}' => ' ',
            c => c,
        })
        .collect()
}

const PAIRS: [(char, char); 5] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];

/// CodeMirror's `autoCloseBrackets` for one typed character at the
/// selection `select`: the new text's caret (or selection), or `None` when
/// the character goes in as usual.
pub fn auto_close(text: &mut String, select: Range<usize>, typed: char) -> Option<Range<usize>> {
    let (start, end) = (select.start.min(text.len()), select.end.min(text.len()));
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return None;
    }
    let next = text[end..].chars().next();
    let prev = text[..start].chars().next_back();
    if let Some((open, close)) = PAIRS.iter().find(|(o, _)| *o == typed) {
        if start != end {
            // Wrap the selection.
            text.insert(end, *close);
            text.insert(start, *open);
            return Some(start + open.len_utf8()..end + open.len_utf8());
        }
        let quote = open == close;
        if quote && next == Some(typed) {
            // Step over the closing quote.
            return Some(start + 1..start + 1);
        }
        if quote && prev.is_some_and(|p| p.is_alphanumeric() || p == '_' || p == '\\') {
            return None;
        }
        if quote && next.is_some_and(|n| n.is_alphanumeric() || n == '_') {
            return None;
        }
        // CodeMirror's closebrackets: a bracket closes only at the end of
        // the line, before whitespace or before one of `closeBefore`.
        if !quote && next.is_some_and(|n| !n.is_whitespace() && !")]}'\":;>".contains(n)) {
            return None;
        }
        text.insert(start, *close);
        text.insert(start, *open);
        return Some(start + 1..start + 1);
    }
    if PAIRS.iter().any(|(o, c)| *c == typed && o != c) && start == end && next == Some(typed) {
        return Some(start + typed.len_utf8()..start + typed.len_utf8());
    }
    None
}

fn pair_around(text: &str, at: usize) -> bool {
    if at == 0 || at >= text.len() || !text.is_char_boundary(at) {
        return false;
    }
    let prev = text[..at].chars().next_back();
    let next = text[at..].chars().next();
    PAIRS
        .iter()
        .any(|(o, c)| prev == Some(*o) && next == Some(*c))
}

/// Backspace between an empty pair deletes both.
pub fn delete_pair(text: &mut String, at: usize) -> Option<usize> {
    if !pair_around(text, at) {
        return None;
    }
    // Every pair character is one byte.
    text.replace_range(at - 1..at + 1, "");
    Some(at - 1)
}

/// The bracket matching the one at byte `at`, skipping strings and `#`
/// comments. `None` when `at` is no bracket or it has no match.
pub fn matching(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let b = *bytes.get(at)?;
    let (open, close, forward) = match b {
        b'(' => (b'(', b')', true),
        b'[' => (b'[', b']', true),
        b'{' => (b'{', b'}', true),
        b')' => (b'(', b')', false),
        b']' => (b'[', b']', false),
        b'}' => (b'{', b'}', false),
        _ => return None,
    };
    // Mark which bytes are code (not inside strings or comments).
    let mut code = vec![true; bytes.len()];
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                let end = (i + 1).min(bytes.len());
                code[start..end].iter_mut().for_each(|c| *c = false);
                i = end;
            }
            b'#' => {
                let start = i;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                code[start..i].iter_mut().for_each(|c| *c = false);
            }
            _ => i += 1,
        }
    }
    if !code[at] {
        return None;
    }
    let mut depth = 0i64;
    if forward {
        for j in at..bytes.len() {
            if !code[j] {
                continue;
            }
            if bytes[j] == open {
                depth += 1;
            } else if bytes[j] == close {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
        }
    } else {
        for j in (0..=at).rev() {
            if !code[j] {
                continue;
            }
            if bytes[j] == close {
                depth += 1;
            } else if bytes[j] == open {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
        }
    }
    None
}

/// Before the text edit sees the keys: auto-closed brackets, a pair
/// deleted together, pasted spaces cleaned up and Shift+Space for the
/// list. Returns whether the text changed.
pub(super) fn before_edit(
    ui: &Ui,
    id: Id,
    text: &mut String,
    mode: Mode,
    state: &mut State,
) -> bool {
    if !ui.memory(|m| m.has_focus(id)) {
        return false;
    }
    let mut changed = false;
    ui.input_mut(|i| {
        if take_exact(i, Modifiers::SHIFT, Key::Space)
            || take_exact(i, Modifiers::SHIFT | Modifiers::ALT, Key::Space)
            || take_exact(i, Modifiers::MAC_CMD, Key::Space)
        {
            state.manual = true;
            state.dismissed = None;
            i.events
                .retain(|e| !matches!(e, Event::Text(t) if t == " " || t == "\u{a0}"));
        }
    });
    if mode != Mode::GraphQl {
        return false;
    }
    ui.input_mut(|i| {
        for event in &mut i.events {
            if let Event::Paste(pasted) = event {
                *pasted = normalize_paste(pasted);
            }
        }
    });
    let Some(select) = super::selection(ui.ctx(), id, text) else {
        return false;
    };
    // One typed bracket or quote, nothing else this frame.
    let typed = ui.input(|i| {
        let texts: Vec<&String> = i
            .events
            .iter()
            .filter_map(|e| match e {
                Event::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        match texts.as_slice() {
            [t] if t.chars().count() == 1 => t.chars().next(),
            _ => None,
        }
    });
    if let Some(c) = typed.filter(|c| "()[]{}\"'".contains(*c)) {
        if let Some(caret) = auto_close(text, select.clone(), c) {
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
            set_cursor(ui.ctx(), id, text, caret);
            changed = true;
        }
    } else if select.is_empty() && pair_around(text, select.start) {
        let backspace = ui.input_mut(|i| take_exact(i, Modifiers::NONE, Key::Backspace));
        if backspace {
            if let Some(at) = delete_pair(text, select.start) {
                set_cursor(ui.ctx(), id, text, at..at);
                changed = true;
            }
        }
    }
    changed
}

/// The matching bracket of the one beside the caret, outlined; one with
/// no match is marked red.
pub(super) fn paint_brackets(ui: &Ui, text: &str, output: &text_edit::TextEditOutput) {
    if !output.response.has_focus() || text.len() > SYNTAX_LIMIT {
        return;
    }
    let Some(range) = output.cursor_range.filter(|r| r.is_empty()) else {
        return;
    };
    let at = marks::byte_of_char(text, range.primary.index);
    let bracket = |b: usize| {
        text.as_bytes()
            .get(b)
            .is_some_and(|c| b"()[]{}".contains(c))
    };
    let here = if at > 0 && bracket(at - 1) {
        Some(at - 1)
    } else if bracket(at) {
        Some(at)
    } else {
        None
    };
    let Some(here) = here else { return };
    let rect_of = |b: usize| {
        let galley = &output.galley;
        let a = galley.pos_from_cursor(CCursor::new(marks::char_of_byte(text, b)));
        let z = galley.pos_from_cursor(CCursor::new(marks::char_of_byte(text, b + 1)));
        Rect::from_min_max(a.min, pos2(z.min.x.max(a.min.x + 4.), a.max.y))
            .translate(output.galley_pos.to_vec2())
    };
    let painter = ui.painter().with_clip_rect(output.text_clip_rect);
    match matching(text, here) {
        Some(other) => {
            for b in [here, other] {
                painter.rect_filled(rect_of(b), 2, tint(accent(), 0.18));
            }
        }
        None => {
            painter.rect_filled(rect_of(here), 2, tint(red(), 0.3));
        }
    }
}

/// The completion list: opened by typing (letters, `_`, `@`, `(`) or
/// Ctrl/Alt/Shift+Space, with the highlighted entry's type and
/// description beside it. Returns the keys the variable list may use.
#[allow(clippy::too_many_arguments)]
pub(super) fn complete(
    ui: &Ui,
    id: Id,
    text: &mut String,
    output: &mut text_edit::TextEditOutput,
    service: &dyn Service,
    state: &mut State,
    keys: Keys,
    manual: bool,
) -> Keys {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let held = state
        .popup
        .zip(pointer)
        .is_some_and(|(r, p)| state.open && r.contains(p));
    let focused = output.response.has_focus();
    let caret = output
        .cursor_range
        .filter(|r| r.is_empty())
        .map(|r| marks::byte_of_char(text, r.primary.index));
    // Past the syntax limit the editor is plain text: no schema lookups.
    let Some(at) = caret.filter(|_| (focused || held) && text.len() <= SYNTAX_LIMIT) else {
        state.open = false;
        state.popup = None;
        return keys;
    };
    // Every manual trigger (Ctrl/Alt/Shift/Cmd+Space) takes a single
    // entry at once (Bruno's `completeSingle: true`).
    let asked = manual || state.manual;
    if asked {
        state.manual = false;
        state.open = true;
        state.dismissed = None;
    } else if output.response.changed() {
        let typed = ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Text(t) if service.opens_on(t)))
        });
        if typed {
            state.open = true;
        } else if ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Text(t) if !t.chars().all(|c| c.is_alphanumeric() || c == '_')))
        }) {
            state.open = false;
        }
    }
    if !state.open {
        state.popup = None;
        return keys;
    }
    let k = key(text, at, service.stamp());
    let found = match &state.cache {
        Some((at_key, found)) if *at_key == k => found.clone(),
        _ => {
            let found = service.complete(text, at).map(Arc::new);
            state.cache = Some((k, found.clone()));
            found
        }
    };
    let Some(found) = found.filter(|f| state.dismissed != Some(f.replace.start)) else {
        state.open = false;
        state.popup = None;
        return keys;
    };
    let count = found.hints.len();
    state.selected = state.selected.min(count.saturating_sub(1));
    if keys.down {
        state.selected = (state.selected + 1) % count;
    }
    if keys.up {
        state.selected = (state.selected + count - 1) % count;
    }
    if keys.escape {
        state.open = false;
        state.dismissed = Some(found.replace.start);
        state.popup = None;
        return Keys::default();
    }
    if focused {
        let filter = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    }
    // Ctrl+Space with a single entry takes it (completeSingle).
    let mut chosen = keys
        .accept
        .then_some(state.selected)
        .or_else(|| (asked && count == 1).then_some(0));
    let anchor = output
        .galley
        .pos_from_cursor(CCursor::new(marks::char_of_byte(text, found.replace.start)))
        .translate(output.galley_pos.to_vec2());
    let scroll_to = keys.up || keys.down;
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let area = Area::new(id.with("svc-complete"))
        .order(Order::Foreground)
        .fixed_pos(anchor.left_bottom() + vec2(-4., 2.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).inner_margin(4).show(ui, |ui| {
                ui.set_width(320.);
                ScrollArea::vertical()
                    .max_height(220.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, hint) in found.hints.iter().enumerate() {
                            let selected = i == state.selected;
                            let row = ui
                                .horizontal(|ui| {
                                    ui.set_min_height(20.);
                                    let mut label = RichText::new(&hint.label)
                                        .monospace()
                                        .size(12.)
                                        .color(if selected { accent() } else { ink() });
                                    if hint.deprecated.is_some() {
                                        label = label.strikethrough();
                                    }
                                    ui.add(Label::new(label).selectable(false));
                                    if !hint.detail.is_empty() {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.add(
                                                    Label::new(
                                                        RichText::new(&hint.detail)
                                                            .size(11.)
                                                            .color(muted()),
                                                    )
                                                    .selectable(false),
                                                );
                                            },
                                        );
                                    }
                                })
                                .response;
                            let row =
                                ui.interact(row.rect, id.with(("svc-hint", i)), Sense::click());
                            if selected {
                                ui.painter().rect_filled(
                                    row.rect,
                                    3,
                                    accent().gamma_multiply(0.08),
                                );
                                if scroll_to {
                                    row.scroll_to_me(None);
                                }
                            }
                            if pressed && row.contains_pointer() {
                                chosen = Some(i);
                            }
                        }
                    });
                if let Some(hint) = found.hints.get(state.selected) {
                    ui.separator();
                    ui.set_max_width(320.);
                    let doc = if hint.doc.trim().is_empty() {
                        "Self descriptive."
                    } else {
                        hint.doc.trim()
                    };
                    ui.label(RichText::new(doc).size(12.).color(ink()));
                    if let Some(reason) = &hint.deprecated {
                        ui.label(
                            RichText::new(format!("Deprecated: {reason}"))
                                .size(12.)
                                .color(palette().warning),
                        );
                    }
                }
            });
        });
    state.popup = Some(area.response.rect);
    if let Some(i) = chosen {
        let label = &found.hints[i].label;
        let replace = found.replace.start.min(text.len())..found.replace.end.min(text.len());
        if text.is_char_boundary(replace.start) && text.is_char_boundary(replace.end) {
            text.replace_range(replace.clone(), label);
            let cursor = replace.start + label.len();
            set_cursor(ui.ctx(), id, text, cursor..cursor);
            output.response.mark_changed();
        }
        ui.memory_mut(|m| m.request_focus(id));
        state.open = false;
        state.popup = None;
    }
    Keys::default()
}

/// The information card of the name under the pointer; a Ctrl/Cmd+click
/// on it hands back its jump.
pub(super) fn hover(
    ui: &Ui,
    id: Id,
    text: &str,
    output: &text_edit::TextEditOutput,
    service: &dyn Service,
    state: &mut State,
) -> Option<String> {
    if state.open || text.len() > SYNTAX_LIMIT {
        state.card = None;
        return None;
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let over_card = pointer
        .zip(state.card)
        .is_some_and(|(p, r)| r.expand(2.).contains(p));
    let pos = pointer
        .filter(|p| output.text_clip_rect.contains(*p) && output.response.contains_pointer());
    let Some(pos) = pos else {
        if !over_card {
            state.card = None;
        }
        return None;
    };
    let galley = &output.galley;
    let char_index = galley.cursor_from_pos(pos - output.galley_pos).index;
    let byte = marks::byte_of_char(text, char_index);
    let k = key(text, byte, service.stamp());
    let info = match &state.hover {
        Some((at, info)) if *at == k => info.clone(),
        _ => {
            let found = service
                .info(text, byte)
                .or_else(|| service.info(text, marks::prev_boundary(text, byte)))
                .map(Arc::new);
            state.hover = Some((k, found.clone()));
            found
        }
    };
    let Some(info) = info else {
        state.card = None;
        return None;
    };
    let at = |b: usize| {
        galley
            .pos_from_cursor(CCursor::new(marks::char_of_byte(text, b)))
            .translate(output.galley_pos.to_vec2())
    };
    let rect = at(info.range.start).union(at(info.range.end));
    if !rect.expand2(vec2(0., 1.)).contains(pos) {
        state.card = None;
        return None;
    }
    let jump_click = ui.input(|i| i.pointer.primary_clicked() && i.modifiers.command);
    if info.jump.is_some() {
        ui.ctx()
            .set_cursor_icon(if ui.input(|i| i.modifiers.command) {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Text
            });
    }
    let area = Area::new(id.with("svc-card"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_bottom() + vec2(0., 4.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).inner_margin(10).show(ui, |ui| {
                ui.set_max_width(360.);
                ui.label(
                    RichText::new(&info.title)
                        .monospace()
                        .size(12.)
                        .color(accent()),
                );
                if !info.doc.trim().is_empty() {
                    ui.add_space(4.);
                    ui.label(RichText::new(info.doc.trim()).size(12.).color(ink()));
                }
                if let Some(reason) = &info.deprecated {
                    ui.label(
                        RichText::new(format!("Deprecated: {reason}"))
                            .size(12.)
                            .color(palette().warning),
                    );
                }
                if info.jump.is_some() {
                    ui.add_space(4.);
                    ui.label(
                        RichText::new("Ctrl/Cmd+click to open in Docs")
                            .size(11.)
                            .color(muted()),
                    );
                }
            });
        });
    state.card = Some(area.response.rect);
    if jump_click {
        return info.jump.clone();
    }
    None
}
