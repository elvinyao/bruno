//! B23: a Markdown toolbar over the Docs editors, in place of Bruno's
//! Rich Text toolbar (ui/RichTextEditor, D50): the same controls in the
//! same order — heading level, the "Table" menu while in a table, Bold,
//! Italic, Strikethrough, Link, Bullet list, Numbered list, Task list,
//! Table, Inline code, Code block, Quote, Undo, Redo and "More formatting
//! options" — each edits the Markdown text around the editor's selection.
use eframe::egui::{
    self, text::CCursor, text::CCursorRange, text_edit::TextEditState, Button, Id, Key, Popup,
    RichText, TextEdit, Ui,
};
use std::ops::Range;

/// Bruno's HEADING_OPTIONS.
pub const HEADINGS: [&str; 7] = [
    "Normal",
    "Heading 1",
    "Heading 2",
    "Heading 3",
    "Heading 4",
    "Heading 5",
    "Heading 6",
];

/// A formatting command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Heading(usize),
    Bold,
    Italic,
    Strike,
    /// Replace the selection (or the link it is in) with `[text](url)`.
    Link {
        text: String,
        url: String,
    },
    Bullet,
    Numbered,
    Task,
    Table,
    Code,
    CodeBlock,
    Quote,
    Table2(TableOp),
}

/// Bruno's EditorTableMenu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableOp {
    DeleteTable,
    AddRowAbove,
    AddRowBelow,
    DeleteRow,
    AddColumnLeft,
    AddColumnRight,
    DeleteColumn,
}

impl TableOp {
    pub const ALL: [(TableOp, &'static str); 7] = [
        (TableOp::DeleteTable, "Delete table"),
        (TableOp::AddRowAbove, "Add row above"),
        (TableOp::AddRowBelow, "Add row below"),
        (TableOp::DeleteRow, "Delete row"),
        (TableOp::AddColumnLeft, "Add column left"),
        (TableOp::AddColumnRight, "Add column right"),
        (TableOp::DeleteColumn, "Delete column"),
    ];
}

/// The toolbar's buttons after the heading dropdown: (tooltip, label).
pub const BUTTONS: [(&str, &str); 13] = [
    ("Bold", "B"),
    ("Italic", "I"),
    ("Strikethrough", "S"),
    ("Link", "Link"),
    ("Bullet list", "•"),
    ("Numbered list", "1."),
    ("Task list", "[x]"),
    ("Table", "Table"),
    ("Inline code", "</>"),
    ("Code block", "{ }"),
    ("Quote", "\u{201c}"),
    ("Undo", "\u{21a9}"),
    ("Redo", "\u{21aa}"),
];

fn byte_of(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(at, _)| at)
}

fn char_of(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// The lines a selection touches, as a byte range from the first line's
/// start to the last line's end (a selection ending at a line start
/// leaves that line out).
fn lines_of(text: &str, sel: &Range<usize>) -> Range<usize> {
    let start = line_start(text, sel.start);
    let mut end_at = sel.end;
    if sel.end > sel.start && sel.end > 0 && text.as_bytes().get(sel.end - 1) == Some(&b'\n') {
        end_at -= 1;
    }
    let end = line_end(text, end_at.max(start));
    start..end
}

/// The heading level of the line holding `char_at` (0: Normal).
pub fn heading_at(text: &str, char_at: usize) -> usize {
    let at = byte_of(text, char_at);
    let line = &text[line_start(text, at)..line_end(text, at)];
    heading_level(line).map_or(0, |(level, _)| level)
}

fn heading_level(line: &str) -> Option<(usize, usize)> {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with(' ')).then_some((hashes, hashes + 1))
}

/// How many `c` end `text` (`end`) or start it.
fn run_of(text: &str, c: char, end: bool) -> usize {
    if end {
        text.chars().rev().take_while(|x| *x == c).count()
    } else {
        text.chars().take_while(|x| *x == c).count()
    }
}

/// Whether a run of `n` asterisks around text holds the mark `m` asterisks
/// long: bold (2) in `**` and `***`, italic (1) in `*` and `***`.
fn star_has(n: usize, m: usize) -> bool {
    match m {
        2 => n >= 2,
        _ => n % 2 == 1,
    }
}

/// Toggle an inline marker around the selection. Spaces at the selection's
/// ends stay outside the new marks (Markdown does not close `**` after a
/// space), and a selection over blank lines marks each paragraph.
fn toggle_inline(text: &mut String, sel: Range<usize>, mark: &str) -> Range<usize> {
    let m = mark.len();
    let (s, e) = (sel.start, sel.end);
    let star = mark.starts_with('*');
    let outside = |text: &str| {
        if star {
            let n = run_of(&text[..s], '*', true).min(run_of(&text[e..], '*', false));
            star_has(n, m)
        } else {
            s >= m && text[..s].ends_with(mark) && text[e..].starts_with(mark)
        }
    };
    if outside(text) {
        text.replace_range(e..e + m, "");
        text.replace_range(s - m..s, "");
        return s - m..e - m;
    }
    let inner = &text[s..e];
    let inside = if star {
        let n = run_of(inner, '*', false).min(run_of(inner, '*', true));
        star_has(n, m) && inner.len() > 2 * n
    } else {
        inner.len() >= 2 * m && inner.starts_with(mark) && inner.ends_with(mark)
    };
    if inside {
        text.replace_range(e - m..e, "");
        text.replace_range(s..s + m, "");
        return s..e - 2 * m;
    }
    // Each paragraph of the selection gets its own pair.
    let inner = text[s..e].to_owned();
    let mut parts = vec![];
    let mut at = 0;
    for piece in inner.split_inclusive('\n') {
        parts.push((at, piece));
        at += piece.len();
    }
    let paragraphs: Vec<Range<usize>> = {
        let mut out = vec![];
        let mut current: Option<Range<usize>> = None;
        for (at, piece) in parts {
            if piece.trim().is_empty() && current.is_some() {
                out.extend(current.take());
            } else if !piece.trim().is_empty() {
                let r = current.get_or_insert(at..at);
                r.end = at + piece.len();
            }
        }
        out.extend(current);
        out
    };
    if paragraphs.len() > 1 {
        let mut added = 0;
        for p in paragraphs {
            let piece = &inner[p.clone()];
            let lead = piece.len() - piece.trim_start().len();
            let trail = piece.len() - piece.trim_end().len();
            let (a, b) = (s + added + p.start + lead, s + added + p.end - trail);
            text.insert_str(b, mark);
            text.insert_str(a, mark);
            added += 2 * m;
        }
        return s..e + added;
    }
    let lead = inner.len() - inner.trim_start().len();
    let trail = inner.len() - inner.trim_end().len();
    let (s, e) = if lead + trail >= inner.len() {
        (s, s)
    } else {
        (s + lead, e - trail)
    };
    text.insert_str(e, mark);
    text.insert_str(s, mark);
    s + m..e + m
}

/// Prefix every touched line (`prefix(i)` for the i-th), or take the
/// prefix off when every non-empty line has one (`has` says how long it
/// is on a line).
fn toggle_lines(
    text: &mut String,
    sel: Range<usize>,
    prefix: impl Fn(usize) -> String,
    has: impl Fn(&str) -> Option<usize>,
    list: bool,
) -> Range<usize> {
    let block = lines_of(text, &sel);
    let lines: Vec<&str> = text[block.clone()].split('\n').collect();
    let all = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| has(l).is_some())
        && lines.iter().any(|l| !l.trim().is_empty());
    let mut n = 0;
    let new: Vec<String> = lines
        .iter()
        .map(|line| {
            if all {
                match has(line) {
                    Some(len) => line[len..].to_owned(),
                    None => (*line).to_owned(),
                }
            } else if line.trim().is_empty() && lines.len() > 1 {
                (*line).to_owned()
            } else {
                // A line that has another list marker gets this one
                // instead; a quote keeps the list it wraps.
                let rest = if list { strip_list(line) } else { line };
                let out = format!("{}{rest}", prefix(n));
                n += 1;
                out
            }
        })
        .collect();
    let joined = new.join("\n");
    let start = block.start;
    text.replace_range(block, &joined);
    start..start + joined.len()
}

fn task_marker(line: &str) -> Option<usize> {
    ["- [ ] ", "- [x] ", "- [X] "]
        .iter()
        .find(|m| line.starts_with(**m))
        .map(|m| m.len())
}

fn bullet_marker(line: &str) -> Option<usize> {
    if task_marker(line).is_some() {
        return None;
    }
    ["- ", "* ", "+ "]
        .iter()
        .find(|m| line.starts_with(**m))
        .map(|m| m.len())
}

fn number_marker(line: &str) -> Option<usize> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0 && line[digits..].starts_with(". ")).then_some(digits + 2)
}

fn quote_marker(line: &str) -> Option<usize> {
    let line = line.trim_end_matches('\r');
    if line.starts_with("> ") {
        Some(2)
    } else if line == ">" {
        Some(1)
    } else {
        None
    }
}

fn strip_list(line: &str) -> &str {
    let len = task_marker(line)
        .or_else(|| bullet_marker(line))
        .or_else(|| number_marker(line))
        .unwrap_or(0);
    &line[len..]
}

/// Whether byte `at` is in a fenced code block (its fence lines too).
fn in_code_block(text: &str, at: usize) -> bool {
    let mut open: Option<(char, usize)> = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let indent = trimmed.len() - trimmed.trim_start_matches(' ').len();
        let body = &trimmed[indent..];
        let fence = ['`', '~'].into_iter().find_map(|c| {
            let n = body.chars().take_while(|x| *x == c).count();
            (indent <= 3 && n >= 3).then_some((c, n))
        });
        let mut inside = open.is_some();
        match (open, fence) {
            (None, Some(f)) => {
                open = Some(f);
                inside = true;
            }
            (Some((c, n)), Some((fc, fnn)))
                if c == fc && fnn >= n && body[fnn * c.len_utf8()..].trim().is_empty() =>
            {
                open = None;
            }
            _ => {}
        }
        if at < end || (at == end && !line.ends_with('\n')) {
            return inside;
        }
        start = end;
    }
    open.is_some()
}

/// Whether the toolbar's `op` can run with the selection `sel` (character
/// indices), as Bruno's editorToolbarConfig `canRun`: in a code block
/// only headings and lists do; Table not inside a table.
pub fn enabled(text: &str, sel: Range<usize>, op: &Op) -> bool {
    let (s, e) = (byte_of(text, sel.start), byte_of(text, sel.end));
    let code = in_code_block(text, s) || in_code_block(text, e);
    match op {
        Op::Bold
        | Op::Italic
        | Op::Strike
        | Op::Link { .. }
        | Op::Code
        | Op::CodeBlock
        | Op::Quote => !code,
        Op::Table => !code && table_at(text, s).is_none(),
        _ => true,
    }
}

const TABLE: &str = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n";

/// Apply `op` to `text` with the selection `sel` (character indices);
/// returns the new selection.
pub fn apply(text: &mut String, sel: Range<usize>, op: &Op) -> Range<usize> {
    let chars = sel.start.min(sel.end)..sel.start.max(sel.end);
    if !enabled(text, chars.clone(), op) {
        return chars;
    }
    let sel = byte_of(text, chars.start)..byte_of(text, chars.end);
    // New lines are written as the text already writes them.
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let out = match op {
        Op::Bold => toggle_inline(text, sel, "**"),
        Op::Italic => toggle_inline(text, sel, "*"),
        Op::Strike => toggle_inline(text, sel, "~~"),
        Op::Code => toggle_inline(text, sel, "`"),
        Op::Heading(level) => {
            let block = lines_of(text, &sel);
            let several = text[block.clone()].contains('\n');
            let lines: Vec<String> = text[block.clone()]
                .split('\n')
                .map(|line| {
                    // Blank lines between the selected paragraphs stay.
                    if several && line.trim().is_empty() {
                        return line.to_owned();
                    }
                    let rest = heading_level(line).map_or(line, |(_, len)| &line[len..]);
                    if *level == 0 {
                        rest.to_owned()
                    } else {
                        format!("{} {rest}", "#".repeat(*level))
                    }
                })
                .collect();
            let joined = lines.join("\n");
            let start = block.start;
            text.replace_range(block, &joined);
            start..start + joined.len()
        }
        Op::Bullet => toggle_lines(text, sel, |_| "- ".into(), bullet_marker, true),
        Op::Numbered => toggle_lines(text, sel, |n| format!("{}. ", n + 1), number_marker, true),
        Op::Task => toggle_lines(text, sel, |_| "- [ ] ".into(), task_marker, true),
        Op::Quote => toggle_lines(text, sel, |_| "> ".into(), quote_marker, false),
        Op::CodeBlock => {
            // Wrap the touched lines in fences (inside a code block the
            // button does not run, as in Bruno). A CRLF line's `\r`
            // stays after the closing fence.
            let block = lines_of(text, &sel);
            let end = if text[..block.end].ends_with('\r') {
                block.end - 1
            } else {
                block.end
            };
            let inner = text[block.start..end].to_owned();
            let wrapped = format!("```{nl}{inner}{nl}```");
            let start = block.start;
            text.replace_range(block.start..end, &wrapped);
            let first = start + 3 + nl.len();
            first..first + inner.len()
        }
        Op::Table => {
            let at = line_end(text, sel.end);
            let head = &text[..at];
            let head = head.trim_end_matches('\r');
            let gap = if head.is_empty() || head.ends_with("\n\n") || head.ends_with("\n\r\n") {
                String::new()
            } else if head.ends_with('\n') {
                nl.to_owned()
            } else {
                nl.repeat(2)
            };
            let at = if text[..at].ends_with('\r') && nl == "\r\n" {
                at - 1
            } else {
                at
            };
            let insert = format!("{gap}{}", TABLE.replace('\n', nl));
            text.insert_str(at, &insert);
            let cell = at + gap.len() + 2;
            cell..cell
        }
        Op::Link { text: label, url } => {
            let (s, e) = link_around(text, &sel).unwrap_or((sel.start, sel.end));
            let shown = if label.is_empty() { url } else { label };
            let link = format!("[{shown}]({url})");
            text.replace_range(s..e, &link);
            s..s + link.len()
        }
        Op::Table2(op) => match table_op(text, sel.start, *op) {
            Some(range) => range,
            None => sel,
        },
    };
    char_of(text, out.start)..char_of(text, out.end)
}

/// A `[text](url)` the selection is in or covers: its byte range. Each
/// `](` is a link's middle; its text starts at the last `[` before it, so
/// a task's `[ ]` or a stray `[` earlier on the line is not taken in.
fn link_around(text: &str, sel: &Range<usize>) -> Option<(usize, usize)> {
    let start = line_start(text, sel.start);
    let end = line_end(text, sel.end);
    let line = &text[start..end];
    let mut from = 0;
    while let Some(close) = line[from..].find("](").map(|i| from + i) {
        let Some(paren) = line[close..].find(')').map(|i| close + i) else {
            break;
        };
        if let Some(open) = line[from..close].rfind('[').map(|i| from + i) {
            let (a, b) = (start + open, start + paren + 1);
            if a <= sel.start && sel.end <= b {
                return Some((a, b));
            }
        }
        from = paren + 1;
    }
    None
}

/// The text and URL of the link the selection is in, else the selected
/// text and no URL: what the link popover starts with.
pub fn link_fields(text: &str, sel: Range<usize>) -> (String, String, bool) {
    let sel = byte_of(text, sel.start.min(sel.end))..byte_of(text, sel.start.max(sel.end));
    if let Some((a, b)) = link_around(text, &sel) {
        let link = &text[a..b];
        let close = link.find("](").unwrap_or(0);
        return (
            link[1..close].to_owned(),
            link[close + 2..link.len() - 1].to_owned(),
            true,
        );
    }
    (text[sel].to_owned(), String::new(), false)
}

/// The Markdown table holding byte `at`: its lines' byte range and rows of
/// cells.
/// A table found around the cursor: its byte range, rows of cells, and
/// the cursor's row and column.
type Found = (Range<usize>, Vec<Vec<String>>, usize, usize);

fn table_at(text: &str, at: usize) -> Option<Found> {
    let is_row = |line: &str| line.trim_start().starts_with('|');
    let here = line_start(text, at);
    if !is_row(&text[here..line_end(text, here)]) {
        return None;
    }
    let mut start = here;
    while start > 0 {
        let prev = line_start(text, start - 1);
        if !is_row(&text[prev..start - 1]) {
            break;
        }
        start = prev;
    }
    let mut end = line_end(text, here);
    while end < text.len() {
        let next_end = line_end(text, end + 1);
        if !is_row(&text[end + 1..next_end]) {
            break;
        }
        end = next_end;
    }
    let rows: Vec<Vec<String>> = text[start..end].split('\n').map(cells).collect();
    if rows.len() < 2 || !rows[1].iter().all(|c| is_separator(c)) {
        return None;
    }
    let row = text[start..here].matches('\n').count();
    let before = &text[here..at];
    let column = before
        .trim_start()
        .strip_prefix('|')
        .map_or(0, unescaped_pipes);
    Some((start..end, rows, row, column))
}

fn unescaped_pipes(text: &str) -> usize {
    let mut count = 0;
    let mut escaped = false;
    for c in text.chars() {
        match c {
            '\\' if !escaped => escaped = true,
            '|' if !escaped => count += 1,
            _ => escaped = false,
        }
    }
    count
}

fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let mut out = vec![];
    let mut cell = String::new();
    let mut escaped = false;
    for c in line.chars() {
        match c {
            '\\' if !escaped => {
                escaped = true;
                cell.push(c);
            }
            '|' if !escaped => out.push(std::mem::take(&mut cell).trim().to_owned()),
            _ => {
                escaped = false;
                cell.push(c);
            }
        }
    }
    out.push(cell.trim().to_owned());
    out
}

fn is_separator(cell: &str) -> bool {
    let c = cell.trim().trim_start_matches(':').trim_end_matches(':');
    !c.is_empty() && c.bytes().all(|b| b == b'-')
}

fn render(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| {
            let inner: Vec<String> = row
                .iter()
                .map(|c| {
                    if c.is_empty() {
                        " ".into()
                    } else {
                        format!(" {c} ")
                    }
                })
                .collect();
            format!("|{}|", inner.join("|"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the cursor (character index) is in a Markdown table.
pub fn in_table(text: &str, char_at: usize) -> bool {
    table_at(text, byte_of(text, char_at)).is_some()
}

fn table_op(text: &mut String, at: usize, op: TableOp) -> Option<Range<usize>> {
    let (range, mut rows, row, column) = table_at(text, at)?;
    let width = rows.iter().map(Vec::len).max().unwrap_or(1);
    for r in &mut rows {
        r.resize(width, String::new());
    }
    let column = column.min(width.saturating_sub(1));
    let empty = || vec![String::new(); width];
    match op {
        TableOp::DeleteTable => {
            let end = (range.end + 1).min(text.len());
            text.replace_range(range.start..end, "");
            return Some(range.start..range.start);
        }
        TableOp::AddRowAbove => rows.insert(row.max(2), empty()),
        TableOp::AddRowBelow => rows.insert((row + 1).max(2), empty()),
        TableOp::DeleteRow => {
            if row < 2 {
                return None;
            }
            rows.remove(row);
        }
        TableOp::AddColumnLeft | TableOp::AddColumnRight => {
            let at = column + usize::from(op == TableOp::AddColumnRight);
            for (i, r) in rows.iter_mut().enumerate() {
                r.insert(at, if i == 1 { "---".into() } else { String::new() });
            }
        }
        TableOp::DeleteColumn => {
            if width == 1 {
                return table_op(text, at, TableOp::DeleteTable);
            }
            for r in &mut rows {
                r.remove(column);
            }
        }
    }
    let rendered = render(&rows);
    let start = range.start;
    text.replace_range(range, &rendered);
    Some(start..start)
}

/// The popover state of the toolbar of editor `id`.
#[derive(Clone, Default)]
struct LinkForm {
    open: bool,
    text: String,
    url: String,
    editing: bool,
    range: Option<CCursorRange>,
}

/// The editor's selection as character indices (the end of the text when
/// it never had one).
fn selection(ctx: &egui::Context, id: Id, text: &str) -> Range<usize> {
    TextEditState::load(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| {
            let r = r.as_sorted_char_range();
            r.start..r.end
        })
        .unwrap_or_else(|| {
            let end = text.chars().count();
            end..end
        })
}

/// Apply `op` in editor `id`: the text changes, the selection follows, the
/// change can be undone and the editor keeps the keyboard.
fn run(ctx: &egui::Context, id: Id, text: &mut String, sel: Range<usize>, op: &Op) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let before = CCursorRange::two(CCursor::new(sel.start), CCursor::new(sel.end));
    let mut undoer = state.undoer();
    undoer.add_undo(&(before, text.clone()));
    let new = apply(text, sel, op);
    state.set_undoer(undoer);
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(new.start),
        CCursor::new(new.end),
    )));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Undo (`redo` false) or redo in editor `id`.
fn history(ctx: &egui::Context, id: Id, text: &mut String, redo: bool) -> bool {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let sel = selection(ctx, id, text);
    let current = (
        CCursorRange::two(CCursor::new(sel.start), CCursor::new(sel.end)),
        text.clone(),
    );
    let mut undoer = state.undoer();
    let step = if redo {
        undoer.redo(&current).cloned()
    } else {
        undoer.undo(&current).cloned()
    };
    let Some((cursor, previous)) = step else {
        return false;
    };
    *text = previous;
    state.set_undoer(undoer);
    state.cursor.set_char_range(Some(cursor));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    true
}

fn tool(ui: &mut Ui, tooltip: &str, label: &str, enabled: bool) -> bool {
    let text = match tooltip {
        "Bold" => RichText::new(label).strong(),
        "Italic" => RichText::new(label).italics(),
        "Strikethrough" => RichText::new(label).strikethrough(),
        _ => RichText::new(label),
    }
    .size(12.);
    ui.add_enabled(
        enabled,
        Button::new(text)
            .frame(false)
            .min_size(egui::vec2(24., 22.)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

/// The toolbar over the Markdown editor whose `TextEdit` id is `id`.
/// Returns whether it changed the text.
pub fn toolbar(ui: &mut Ui, id: Id, text: &mut String) -> bool {
    let ctx = ui.ctx().clone();
    let sel = selection(&ctx, id, text);
    let form_id = id.with("md-link");
    let mut form: LinkForm = ui.data(|d| d.get_temp(form_id)).unwrap_or_default();
    let mut op = None;
    let mut undo = None;
    let state = TextEditState::load(&ctx, id).unwrap_or_default();
    let current = (
        CCursorRange::two(CCursor::new(sel.start), CCursor::new(sel.end)),
        text.clone(),
    );
    let undoer = state.undoer();
    let (can_undo, can_redo) = (undoer.has_undo(&current), undoer.has_redo(&current));
    let table = in_table(text, sel.start);
    let link_button = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let level = heading_at(text, sel.start);
            let heading = egui::ComboBox::from_id_salt(id.with("md-heading"))
                .selected_text(HEADINGS[level])
                .width(96.);
            heading.show_ui(ui, |ui| {
                for (n, label) in HEADINGS.iter().enumerate() {
                    if ui.selectable_label(n == level, *label).clicked() {
                        op = Some(Op::Heading(n));
                    }
                }
            });
            // Bruno's EditorTableMenu: only in a table, after the heading
            // menu, in its three groups.
            if table {
                let menu = ui
                    .add(Button::new(RichText::new("Table").size(12.)).frame(false))
                    .on_hover_text("Table options");
                Popup::menu(&menu).show(|ui| {
                    for (group, ops) in [
                        ("Table", &TableOp::ALL[..1]),
                        ("Rows", &TableOp::ALL[1..4]),
                        ("Columns", &TableOp::ALL[4..]),
                    ] {
                        ui.label(RichText::new(group).size(11.).weak());
                        for (table_op, label) in ops {
                            if ui.button(*label).clicked() {
                                op = Some(Op::Table2(*table_op));
                            }
                        }
                    }
                });
            }
            // Bruno's useToolbarOverflow: what does not fit goes under
            // "More formatting options".
            let fit = ((ui.available_width() - 34.) / 30.).floor().max(0.) as usize;
            let shown = if fit >= BUTTONS.len() {
                BUTTONS.len()
            } else {
                fit
            };
            let mut link_rect = None;
            let can = |op: Op| enabled(text, sel.clone(), &op);
            let mut pick = |ui: &mut Ui, tooltip: &str, label: &str, menu: bool| {
                let enabled = match tooltip {
                    "Undo" => can_undo,
                    "Redo" => can_redo,
                    "Bold" => can(Op::Bold),
                    "Italic" => can(Op::Italic),
                    "Strikethrough" => can(Op::Strike),
                    "Link" => can(Op::Link {
                        text: String::new(),
                        url: String::new(),
                    }),
                    "Table" => can(Op::Table),
                    "Inline code" => can(Op::Code),
                    "Code block" => can(Op::CodeBlock),
                    "Quote" => can(Op::Quote),
                    _ => true,
                };
                let clicked = if menu {
                    ui.add_enabled(enabled, Button::new(tooltip)).clicked()
                } else {
                    tool(ui, tooltip, label, enabled)
                };
                if !clicked {
                    return;
                }
                match tooltip {
                    "Bold" => op = Some(Op::Bold),
                    "Italic" => op = Some(Op::Italic),
                    "Strikethrough" => op = Some(Op::Strike),
                    "Link" => {
                        let (t, u, editing) = link_fields(text, sel.clone());
                        form = LinkForm {
                            open: true,
                            text: t,
                            url: u,
                            editing,
                            range: Some(current.0),
                        };
                    }
                    "Bullet list" => op = Some(Op::Bullet),
                    "Numbered list" => op = Some(Op::Numbered),
                    "Task list" => op = Some(Op::Task),
                    "Table" => op = Some(Op::Table),
                    "Inline code" => op = Some(Op::Code),
                    "Code block" => op = Some(Op::CodeBlock),
                    "Quote" => op = Some(Op::Quote),
                    "Undo" => undo = Some(false),
                    "Redo" => undo = Some(true),
                    _ => {}
                }
            };
            for (tooltip, label) in &BUTTONS[..shown] {
                pick(ui, tooltip, label, false);
                if *tooltip == "Link" {
                    link_rect = Some(ui.min_rect());
                }
            }
            if shown < BUTTONS.len() {
                let more = ui
                    .add(Button::new("\u{2026}").frame(false))
                    .on_hover_text("More formatting options");
                Popup::menu(&more).show(|ui| {
                    for (tooltip, label) in &BUTTONS[shown..] {
                        pick(ui, tooltip, label, true);
                    }
                });
            }
            link_rect
        })
        .inner;
    let mut changed = false;
    if let Some(redo) = undo {
        changed |= history(&ctx, id, text, redo);
    }
    if let Some(op) = op {
        run(&ctx, id, text, sel.clone(), &op);
        changed = true;
    }
    if form.open {
        let at = link_button.map_or(ui.min_rect().left_bottom(), |r| r.left_bottom());
        let mut submit = false;
        let mut cancel = false;
        egui::Area::new(form_id.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(280.);
                    ui.label("Text");
                    ui.add(TextEdit::singleline(&mut form.text).hint_text("Text to display"));
                    ui.label("URL");
                    let url = ui
                        .add(TextEdit::singleline(&mut form.url).hint_text("https://example.com"));
                    if url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    ui.horizontal(|ui| {
                        cancel = ui.button("Cancel").clicked();
                        let label = if form.editing { "Save" } else { "Insert" };
                        submit |= ui
                            .add_enabled(!form.url.trim().is_empty(), Button::new(label))
                            .clicked();
                    });
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if submit && !form.url.trim().is_empty() {
            let sel = form
                .range
                .map(|r| {
                    let r = r.as_sorted_char_range();
                    r.start..r.end
                })
                .unwrap_or(sel);
            let op = Op::Link {
                text: form.text.trim().to_owned(),
                url: form.url.trim().to_owned(),
            };
            run(&ctx, id, text, sel, &op);
            changed = true;
            form = LinkForm::default();
        } else if cancel {
            form = LinkForm::default();
        }
    }
    ui.data_mut(|d| d.insert_temp(form_id, form));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, sel: Range<usize>, op: Op) -> (String, Range<usize>) {
        let mut text = text.to_owned();
        let sel = apply(&mut text, sel, &op);
        (text, sel)
    }

    #[test]
    fn inline_marks_wrap_and_unwrap_the_selection() {
        assert_eq!(
            run("say hi now", 4..6, Op::Bold),
            ("say **hi** now".into(), 6..8)
        );
        assert_eq!(
            run("say **hi** now", 6..8, Op::Bold),
            ("say hi now".into(), 4..6)
        );
        assert_eq!(
            run("say **hi** now", 4..10, Op::Bold),
            ("say hi now".into(), 4..6)
        );
        assert_eq!(run("x", 1..1, Op::Italic), ("x**".into(), 2..2));
        assert_eq!(run("a b", 2..3, Op::Strike), ("a ~~b~~".into(), 4..5));
        assert_eq!(run("a b", 2..3, Op::Code), ("a `b`".into(), 3..4));
        // Character indices, not bytes.
        assert_eq!(run("é ü", 2..3, Op::Bold), ("é **ü**".into(), 4..5));
    }

    #[test]
    fn headings_set_or_clear_the_line_level() {
        assert_eq!(run("title\nrest", 2..2, Op::Heading(2)).0, "## title\nrest");
        assert_eq!(run("### title", 0..0, Op::Heading(1)).0, "# title");
        assert_eq!(run("# title", 3..3, Op::Heading(0)).0, "title");
        assert_eq!(heading_at("a\n#### b", 4), 4);
        assert_eq!(heading_at("#nope", 0), 0);
    }

    #[test]
    fn lists_and_quotes_toggle_every_line() {
        assert_eq!(run("a\nb", 0..3, Op::Bullet).0, "- a\n- b");
        assert_eq!(run("- a\n- b", 0..7, Op::Bullet).0, "a\nb");
        assert_eq!(run("a\nb\nc", 0..5, Op::Numbered).0, "1. a\n2. b\n3. c");
        assert_eq!(run("1. a\n2. b", 0..9, Op::Numbered).0, "a\nb");
        assert_eq!(run("- a", 0..0, Op::Numbered).0, "1. a");
        assert_eq!(run("a", 0..0, Op::Task).0, "- [ ] a");
        assert_eq!(run("- [x] a", 0..0, Op::Task).0, "a");
        assert_eq!(run("a\n\nb", 0..4, Op::Quote).0, "> a\n\n> b");
        assert_eq!(run("> a\n> b", 0..3, Op::Quote).0, "a\n> b");
        // A selection ending at a line start leaves that line alone.
        assert_eq!(run("a\nb", 0..2, Op::Bullet).0, "- a\nb");
    }

    #[test]
    fn code_blocks_fence_and_stay() {
        let (text, sel) = run("x\nlet a = 1;\ny", 2..2, Op::CodeBlock);
        assert_eq!(text, "x\n```\nlet a = 1;\n```\ny");
        assert_eq!(sel, 6..16);
        // Inside the block the button does not run (Bruno's canRun).
        assert_eq!(run(&text, 7..7, Op::CodeBlock).0, text);
        assert!(!enabled(&text, 7..7, &Op::CodeBlock));
        assert!(enabled(&text, 7..7, &Op::Heading(1)));
        // CRLF text gets CRLF fences.
        let (text, _) = run("x\r\nlet a = 1;\r\ny", 3..3, Op::CodeBlock);
        assert_eq!(text, "x\r\n```\r\nlet a = 1;\r\n```\r\ny");
        let (text, _) = run("a\r\nb", 0..0, Op::Table);
        assert!(text.starts_with("a\r\n\r\n|  |"), "{text:?}");
        assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    }

    #[test]
    fn code_fences_are_found_line_by_line() {
        let t = "a\n```js\nb\n```\nc\n~~~~\nd\n~~~\ne\n~~~~\nf";
        let at = |n: &str| t.find(n).unwrap();
        assert!(!in_code_block(t, at("a")));
        assert!(in_code_block(t, at("b")));
        assert!(in_code_block(t, at("```js")));
        assert!(!in_code_block(t, at("c")));
        // A shorter fence does not close a longer one.
        assert!(in_code_block(t, at("d")));
        assert!(in_code_block(t, at("e")));
        assert!(!in_code_block(t, at("f")));
    }

    #[test]
    fn a_table_goes_after_the_line_with_a_blank_line() {
        let (text, sel) = run("intro", 2..2, Op::Table);
        assert_eq!(
            text,
            "intro\n\n|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n"
        );
        assert_eq!(sel, 9..9);
        assert_eq!(run("", 0..0, Op::Table).0, TABLE);
    }

    #[test]
    fn links_insert_and_edit() {
        let op = |t: &str, u: &str| Op::Link {
            text: t.into(),
            url: u.into(),
        };
        assert_eq!(
            run("see docs", 4..8, op("docs", "https://d.test")).0,
            "see [docs](https://d.test)"
        );
        assert_eq!(
            run("x", 1..1, op("", "https://u.test")).0,
            "x[https://u.test](https://u.test)"
        );
        let text = "a [b](https://b.test) c";
        assert_eq!(
            link_fields(text, 3..3),
            ("b".into(), "https://b.test".into(), true)
        );
        assert_eq!(
            link_fields("hello", 0..5),
            ("hello".into(), String::new(), false)
        );
        assert_eq!(
            run(text, 3..3, op("B", "https://n.test")).0,
            "a [B](https://n.test) c"
        );
    }

    #[test]
    fn table_options_edit_rows_and_columns() {
        let table = "x\n| a | b |\n| --- | --- |\n| 1 | 2 |\ny";
        let at = |t: &str, needle: &str| t[..t.find(needle).unwrap()].chars().count();
        assert!(in_table(table, at(table, "1")));
        assert!(!in_table(table, 0));
        let op = |o| Op::Table2(o);
        assert_eq!(
            run(
                table,
                at(table, "1")..at(table, "1"),
                op(TableOp::AddRowBelow)
            )
            .0,
            "x\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| | |\ny"
        );
        assert_eq!(
            run(
                table,
                at(table, "a")..at(table, "a"),
                op(TableOp::AddRowAbove)
            )
            .0,
            "x\n| a | b |\n| --- | --- |\n| | |\n| 1 | 2 |\ny"
        );
        assert_eq!(
            run(
                table,
                at(table, "1")..at(table, "1"),
                op(TableOp::DeleteRow)
            )
            .0,
            "x\n| a | b |\n| --- | --- |\ny"
        );
        assert_eq!(
            run(
                table,
                at(table, "2")..at(table, "2"),
                op(TableOp::AddColumnLeft)
            )
            .0,
            "x\n| a | | b |\n| --- | --- | --- |\n| 1 | | 2 |\ny"
        );
        assert_eq!(
            run(
                table,
                at(table, "1")..at(table, "1"),
                op(TableOp::AddColumnRight)
            )
            .0,
            "x\n| a | | b |\n| --- | --- | --- |\n| 1 | | 2 |\ny"
        );
        assert_eq!(
            run(
                table,
                at(table, "b")..at(table, "b"),
                op(TableOp::DeleteColumn)
            )
            .0,
            "x\n| a |\n| --- |\n| 1 |\ny"
        );
        assert_eq!(
            run(
                table,
                at(table, "b")..at(table, "b"),
                op(TableOp::DeleteTable)
            )
            .0,
            "x\ny"
        );
        // The header row cannot be deleted.
        assert_eq!(
            run(
                table,
                at(table, "a")..at(table, "a"),
                op(TableOp::DeleteRow)
            )
            .0,
            table
        );
    }

    #[test]
    fn toolbar_labels_have_glyphs_in_the_app_fonts() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        for (_, label) in BUTTONS {
            let missing: Vec<char> = label
                .chars()
                .filter(|c| !ctx.fonts(|f| f.has_glyph(&egui::FontId::proportional(12.), *c)))
                .collect();
            assert!(missing.is_empty(), "{label}: {missing:?}");
        }
        for c in "↑↓\u{21a9}\u{2026}".chars() {
            assert!(
                ctx.fonts(|f| f.has_glyph(&egui::FontId::proportional(12.), c)),
                "{c}"
            );
        }
    }
}
