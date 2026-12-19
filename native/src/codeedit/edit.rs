//! The code editor's own editing keys, as Bruno's CodeMirror sets them:
//! Tab indents the selected lines (or puts in two spaces), Shift+Tab takes
//! one indent unit off, and Ctrl/Cmd+/ comments or uncomments the lines.
//! Every function edits `text` in place and returns the new selection, as
//! byte offsets.
use super::layout::Mode;
use std::ops::Range;

/// CodeMirror's `indentUnit` and Bruno's `tabSize`.
pub const INDENT: usize = 2;

/// One replacement: `remove` bytes at `at` give way to `insert`.
struct Change {
    at: usize,
    remove: usize,
    insert: String,
}

/// Apply changes (sorted, not overlapping) and carry `select` through them.
fn apply(text: &mut String, changes: &[Change], select: Range<usize>) -> Range<usize> {
    let map = |pos: usize| {
        let mut out = pos as isize;
        for c in changes {
            if c.at > pos {
                break;
            }
            let end = c.at + c.remove;
            if pos >= end {
                out += c.insert.len() as isize - c.remove as isize;
            } else {
                // Inside the removed text: to the end of what went in.
                out = out - (pos - c.at) as isize + c.insert.len() as isize;
            }
        }
        out.max(0) as usize
    };
    let mapped = map(select.start)..map(select.end);
    for c in changes.iter().rev() {
        text.replace_range(c.at..c.at + c.remove, &c.insert);
    }
    mapped
}

/// The start byte of every line the selection touches. A selection that
/// ends at the very start of a later line leaves that line out, as
/// CodeMirror does.
fn line_starts(text: &str, select: &Range<usize>) -> Vec<usize> {
    let start = text[..select.start].rfind('\n').map_or(0, |i| i + 1);
    let mut end = select.end;
    if end > select.start && end > 0 && text.as_bytes()[end - 1] == b'\n' {
        end -= 1;
    }
    let mut starts = vec![start];
    let mut at = start;
    while let Some(i) = text[at..end.max(at)].find('\n') {
        at += i + 1;
        starts.push(at);
    }
    starts
}

fn line_at(text: &str, start: usize) -> &str {
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    &text[start..end]
}

fn clamp(text: &str, select: Range<usize>) -> Range<usize> {
    let fix = |mut b: usize| {
        b = b.min(text.len());
        while !text.is_char_boundary(b) {
            b -= 1;
        }
        b
    };
    let (a, b) = (fix(select.start), fix(select.end));
    a.min(b)..a.max(b)
}

/// Tab: a selection over more than one line, or the whole current line,
/// is indented one unit; otherwise the selection becomes two spaces.
pub fn tab(text: &mut String, select: Range<usize>) -> Range<usize> {
    let select = clamp(text, select);
    let selected = &text[select.clone()];
    let start = text[..select.start].rfind('\n').map_or(0, |i| i + 1);
    let whole_line = !selected.is_empty() && line_at(text, start) == selected;
    if selected.contains('\n') || whole_line {
        indent_more(text, select)
    } else {
        let at = select.start;
        text.replace_range(select, "  ");
        at + 2..at + 2
    }
}

/// Indent every touched line by one unit.
pub fn indent_more(text: &mut String, select: Range<usize>) -> Range<usize> {
    indent_lines(text, select, INDENT as isize)
}

/// Shift+Tab: take one unit of indentation off every touched line.
pub fn indent_less(text: &mut String, select: Range<usize>) -> Range<usize> {
    indent_lines(text, select, -(INDENT as isize))
}

/// The column the leading whitespace `ws` ends at, tabs stopping every
/// `INDENT` columns (Bruno's `tabSize`), as CodeMirror's `countColumn`.
fn column_of(ws: &str) -> usize {
    ws.chars().fold(0, |col, c| {
        if c == '\t' {
            col + INDENT - col % INDENT
        } else {
            col + 1
        }
    })
}

/// CodeMirror's `indentSelection` with `add` or `subtract`: each touched
/// line's leading whitespace becomes spaces up to its column plus or
/// minus one unit; a blank line in a selection loses its whitespace (a
/// blank line under a bare cursor is indented); a selection that starts
/// a line keeps starting it.
fn indent_lines(text: &mut String, select: Range<usize>, delta: isize) -> Range<usize> {
    let select = clamp(text, select);
    let empty = select.is_empty();
    let mut moved_to = None;
    let changes: Vec<Change> = line_starts(text, &select)
        .into_iter()
        .filter_map(|at| {
            let line = line_at(text, at).trim_end_matches('\r');
            let ws_len = line.len() - line.trim_start().len();
            let ws = &line[..ws_len];
            let indentation = if !empty && ws_len == line.len() {
                0
            } else {
                (column_of(ws) as isize + delta).max(0) as usize
            };
            let insert = " ".repeat(indentation);
            if insert == ws {
                // Nothing changes: a cursor in the whitespace moves past it.
                if empty && select.start < at + ws_len {
                    moved_to = Some(at + ws_len);
                }
                return None;
            }
            Some(Change {
                at,
                remove: ws_len,
                insert,
            })
        })
        .collect();
    if let Some(to) = moved_to {
        return to..to;
    }
    let line_start = text[..select.start].rfind('\n').map_or(0, |i| i + 1);
    let mapped = apply(text, &changes, select.clone());
    if !empty && select.start == line_start {
        select.start..mapped.end
    } else {
        mapped
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Ctrl/Cmd+/: line comments (`//`) for JSON and JavaScript (`#` for
/// GraphQL), a block
/// comment (`<!-- -->`) around the lines for XML; plain text has none.
/// Returns `None` when the mode has no comments.
pub fn toggle_comment(text: &mut String, select: Range<usize>, mode: Mode) -> Option<Range<usize>> {
    let select = clamp(text, select);
    match mode {
        Mode::Json | Mode::JavaScript => Some(line_comment(text, select, "//")),
        Mode::GraphQl => Some(line_comment(text, select, "#")),
        Mode::Xml => Some(block_comment(text, select)),
        Mode::Plain | Mode::Url => None,
    }
}

/// As CodeMirror's `toggleComment` with Bruno's options (no `indent`):
/// lines that all start with the mark (after whitespace) lose it and the
/// space after it; otherwise the mark and a space go in at the start of
/// every line that is not blank (and of a blank line alone).
fn line_comment(text: &mut String, select: Range<usize>, mark: &str) -> Range<usize> {
    let starts = line_starts(text, &select);
    let single = starts.len() == 1;
    let lines: Vec<(usize, &str)> = starts
        .iter()
        .map(|s| (*s, line_at(text, *s)))
        .filter(|(_, l)| single || !l.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return select;
    }
    let commented = lines.iter().any(|(_, l)| !l.trim().is_empty())
        && lines.iter().all(|(_, l)| {
            l.trim().is_empty() || l.trim_start_matches([' ', '\t']).starts_with(mark)
        });
    let changes: Vec<Change> = if commented {
        lines
            .iter()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(at, line)| {
                let indent = indent_of(line);
                let rest = &line[indent + mark.len()..];
                Change {
                    at: at + indent,
                    remove: mark.len() + usize::from(rest.starts_with(' ')),
                    insert: String::new(),
                }
            })
            .collect()
    } else {
        lines
            .iter()
            .map(|(at, _)| Change {
                at: *at,
                remove: 0,
                insert: format!("{mark} "),
            })
            .collect()
    };
    apply(text, &changes, select)
}

/// As CodeMirror's `blockComment` with full lines: `<!-- ` at the start
/// of the first line and ` -->` at the end of the last; a block already
/// so commented is uncommented.
fn block_comment(text: &mut String, select: Range<usize>) -> Range<usize> {
    let starts = line_starts(text, &select);
    let first = starts[0];
    let last = *starts.last().unwrap_or(&first);
    let from = first + indent_of(line_at(text, first));
    let to = last + line_at(text, last).trim_end().len();
    let inner = &text[from..to.max(from)];
    if inner.starts_with("<!--") && inner.ends_with("-->") && inner.len() >= 7 {
        let open = 4 + usize::from(inner[4..].starts_with(' '));
        let close = 3 + usize::from(inner[..inner.len() - 3].ends_with(' '));
        let changes = [
            Change {
                at: from,
                remove: open,
                insert: String::new(),
            },
            Change {
                at: to - close,
                remove: close,
                insert: String::new(),
            },
        ];
        if to - close < from + open {
            return select;
        }
        return apply(text, &changes, select);
    }
    let end = last + line_at(text, last).trim_end_matches('\r').len();
    let changes = [
        Change {
            at: first,
            remove: 0,
            insert: "<!-- ".into(),
        },
        Change {
            at: end,
            remove: 0,
            insert: " -->".into(),
        },
    ];
    apply(text, &changes, select)
}
