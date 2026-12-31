//! A small GitHub-flavoured Markdown reader for documentation previews:
//! headings, paragraphs, emphasis, inline code, fenced and indented code,
//! bullet, ordered and task lists, links, block quotes, rules and tables.
use crate::theme::*;
use eframe::egui::*;
use std::collections::HashMap;
use std::sync::Arc;

/// Deepest nesting of quotes, lists and link labels that is parsed; anything
/// deeper is shown as plain text, so hostile input cannot exhaust the stack.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    /// Some for a task list item, with whether it is checked.
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColumnAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Block {
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    Code(String),
    /// `start` is Some for an ordered list.
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    Quote(Vec<Block>),
    Rule,
    Table {
        align: Vec<ColumnAlign>,
        header: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
}

/// Parse Markdown text into blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let lines: Vec<String> = text
        .replace("\r\n", "\n")
        .split('\n')
        .map(|line| line.replace('\t', "    "))
        .collect();
    blocks(&lines, 0)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn fence(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if indent(line) > 3 {
        return None;
    }
    ["```", "~~~"]
        .into_iter()
        .find(|marker| trimmed.starts_with(marker))
}

fn heading(line: &str) -> Option<(u8, &str)> {
    if indent(line) > 3 {
        return None;
    }
    let trimmed = line.trim_start();
    let level = trimmed.bytes().take_while(|b| *b == b'#').count();
    let rest = &trimmed[level..];
    if !(1..=6).contains(&level) || !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    let mut text = rest.trim();
    // A closing sequence of #s is not part of the heading.
    let stripped = text.trim_end_matches('#');
    if stripped.is_empty() || stripped.ends_with(' ') {
        text = stripped.trim_end();
    }
    Some((level as u8, text))
}

fn rule(line: &str) -> bool {
    let trimmed = line.trim();
    if indent(line) > 3 {
        return false;
    }
    ['-', '*', '_'].into_iter().any(|marker| {
        trimmed.chars().filter(|c| *c == marker).count() >= 3
            && trimmed.chars().all(|c| c == marker || c == ' ')
    })
}

/// The list marker of a line: (marker indent, content indent, ordered start).
fn list_marker(line: &str) -> Option<(usize, usize, Option<u64>)> {
    let lead = indent(line);
    let rest = &line[lead..];
    let (width, start) = if rest.starts_with(['-', '*', '+']) {
        (1, None)
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || digits > 9 || !rest[digits..].starts_with(['.', ')']) {
            return None;
        }
        (digits + 1, rest[..digits].parse().ok())
    };
    let after = &rest[width..];
    if after.is_empty() {
        return Some((lead, lead + width + 1, start));
    }
    if !after.starts_with(' ') {
        return None;
    }
    let gap = indent(after).min(4);
    Some((lead, lead + width + gap, start))
}

fn table_separator(line: &str) -> Option<Vec<ColumnAlign>> {
    let cells = row_cells(line);
    if cells.is_empty() || !line.contains('-') {
        return None;
    }
    cells
        .iter()
        .map(|cell| {
            let cell = cell.trim();
            let core = cell.trim_start_matches(':').trim_end_matches(':');
            if core.is_empty() || !core.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (cell.starts_with(':'), cell.ends_with(':')) {
                (true, true) => ColumnAlign::Center,
                (false, true) => ColumnAlign::Right,
                _ => ColumnAlign::Left,
            })
        })
        .collect()
}

fn row_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let trimmed = if trimmed.ends_with('|') && !trimmed.ends_with("\\|") {
        &trimmed[..trimmed.len() - 1]
    } else {
        trimmed
    };
    let mut cells = vec![];
    let mut cell = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '|' => cells.push(std::mem::take(&mut cell).trim().to_owned()),
            _ => cell.push(c),
        }
    }
    cells.push(cell.trim().to_owned());
    cells
}

fn starts_block(lines: &[String], i: usize) -> bool {
    let line = &lines[i];
    fence(line).is_some()
        || heading(line).is_some()
        || rule(line)
        || line.trim_start().starts_with('>')
        || list_marker(line).is_some_and(|(_, content, _)| line.len() > content.min(line.len()))
        || table_start(lines, i).is_some()
}

/// The column alignment when `lines[i]` heads a table: the next line is a
/// delimiter row with as many cells as this header row.
fn table_start(lines: &[String], i: usize) -> Option<Vec<ColumnAlign>> {
    let line = &lines[i];
    if !line.contains('|') {
        return None;
    }
    let align = table_separator(lines.get(i + 1)?)?;
    (row_cells(line).len() == align.len()).then_some(align)
}

fn blocks(lines: &[String], depth: usize) -> Vec<Block> {
    if depth >= MAX_DEPTH {
        let text = lines.join("\n");
        let text = text.trim();
        return if text.is_empty() {
            vec![]
        } else {
            vec![Block::Paragraph(vec![Span {
                text: text.into(),
                ..Span::default()
            }])]
        };
    }
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        if let Some(marker) = fence(line) {
            let lead = indent(line);
            let size = line
                .trim_start()
                .chars()
                .take_while(|c| marker.starts_with(*c))
                .count();
            let close = marker[..1].repeat(size);
            let mut code = vec![];
            i += 1;
            while i < lines.len() {
                let candidate = lines[i].trim();
                if candidate.starts_with(&close)
                    && candidate.trim_start_matches(&marker[..1]).trim().is_empty()
                {
                    i += 1;
                    break;
                }
                let text = &lines[i];
                code.push(&text[indent(text).min(lead)..]);
                i += 1;
            }
            out.push(Block::Code(code.join("\n")));
            continue;
        }
        if indent(line) >= 4 {
            let mut code = vec![];
            while i < lines.len() && (indent(&lines[i]) >= 4 || lines[i].trim().is_empty()) {
                code.push(lines[i].get(4..).unwrap_or(""));
                i += 1;
            }
            while code.last().is_some_and(|l| l.trim().is_empty()) {
                code.pop();
            }
            out.push(Block::Code(code.join("\n")));
            continue;
        }
        if let Some((level, text)) = heading(line) {
            out.push(Block::Heading(level, inline(text)));
            i += 1;
            continue;
        }
        if rule(line) {
            out.push(Block::Rule);
            i += 1;
            continue;
        }
        if line.trim_start().starts_with('>') {
            let mut quoted = vec![];
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let rest = &lines[i].trim_start()[1..];
                quoted.push(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
                i += 1;
            }
            out.push(Block::Quote(blocks(&quoted, depth + 1)));
            continue;
        }
        if let Some(align) = table_start(lines, i) {
            let header = row_cells(line).iter().map(|c| inline(c)).collect();
            i += 2;
            let mut rows = vec![];
            while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') {
                rows.push(row_cells(&lines[i]).iter().map(|c| inline(c)).collect());
                i += 1;
            }
            out.push(Block::Table {
                align,
                header,
                rows,
            });
            continue;
        }
        if let Some((_, _, start)) = list_marker(line) {
            let ordered = start.is_some();
            let mut items = vec![];
            while i < lines.len() {
                let Some((lead, content, _)) = list_marker(&lines[i]) else {
                    break;
                };
                if list_marker(&lines[i]).unwrap().2.is_some() != ordered || lead > 3 {
                    break;
                }
                let mut body = vec![lines[i].get(content..).unwrap_or("").to_owned()];
                i += 1;
                while i < lines.len() {
                    let next = &lines[i];
                    if next.trim().is_empty() {
                        // A blank line continues the item only before indented text.
                        if lines.get(i + 1).is_some_and(|after| {
                            indent(after) >= content && !after.trim().is_empty()
                        }) {
                            body.push(String::new());
                            i += 1;
                            continue;
                        }
                        break;
                    }
                    if indent(next) >= content {
                        body.push(next[content..].to_owned());
                    } else if list_marker(next).is_some() || starts_block(lines, i) {
                        break;
                    } else {
                        // Lazy paragraph continuation.
                        body.push(next.trim_start().to_owned());
                    }
                    i += 1;
                }
                let mut task = None;
                let first = body[0].clone();
                for (prefix, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                    if let Some(rest) = first.strip_prefix(prefix) {
                        task = Some(checked);
                        body[0] = rest.to_owned();
                    }
                }
                items.push(Item {
                    task,
                    blocks: blocks(&body, depth + 1),
                });
                if i < lines.len() && lines[i].trim().is_empty() {
                    // Loose list: continue when the next item follows a blank.
                    if lines
                        .get(i + 1)
                        .and_then(|l| list_marker(l))
                        .is_some_and(|(lead, _, s)| lead <= 3 && s.is_some() == ordered)
                    {
                        i += 1;
                        continue;
                    }
                    break;
                }
            }
            out.push(Block::List { start, items });
            continue;
        }
        let mut text = vec![];
        while i < lines.len() && !lines[i].trim().is_empty() {
            if !text.is_empty() {
                let underline = lines[i].trim();
                if indent(&lines[i]) <= 3
                    && !underline.is_empty()
                    && (underline.bytes().all(|b| b == b'=')
                        || underline.bytes().all(|b| b == b'-'))
                {
                    let level = if underline.starts_with('=') { 1 } else { 2 };
                    out.push(Block::Heading(level, inline(&join(&text))));
                    text.clear();
                    i += 1;
                    break;
                }
                if starts_block(lines, i) {
                    break;
                }
            }
            text.push(lines[i].as_str());
            i += 1;
        }
        if !text.is_empty() {
            out.push(Block::Paragraph(inline(&join(&text))));
        }
    }
    out
}

/// Join paragraph lines: a soft break is a space, two trailing spaces or a
/// trailing backslash make a hard break.
fn join(lines: &[&str]) -> String {
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        let last = index + 1 == lines.len();
        let trimmed = line.trim_start();
        if last {
            out.push_str(trimmed.trim_end());
        } else if line.ends_with("  ") {
            out.push_str(trimmed.trim_end());
            out.push('\n');
        } else if let Some(rest) = trimmed.strip_suffix('\\') {
            out.push_str(rest);
            out.push('\n');
        } else {
            out.push_str(trimmed.trim_end());
            out.push(' ');
        }
    }
    out
}

/// Parse inline Markdown into styled spans.
pub fn inline(text: &str) -> Vec<Span> {
    let mut spans = vec![];
    inline_into(text, &Span::default(), &mut spans, 0);
    spans
}

fn push(spans: &mut Vec<Span>, style: &Span, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        let same = last.bold == style.bold
            && last.italic == style.italic
            && last.strike == style.strike
            && last.code == style.code
            && last.link == style.link;
        if same {
            last.text.push_str(text);
            return;
        }
    }
    spans.push(Span {
        text: text.into(),
        ..style.clone()
    });
}

fn word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// The byte index of each `[` and its matching `]`.
fn bracket_pairs(text: &str) -> HashMap<usize, usize> {
    let mut pairs = HashMap::new();
    let mut open = vec![];
    for (index, c) in text.char_indices() {
        match c {
            '[' => open.push(index),
            ']' => {
                if let Some(start) = open.pop() {
                    pairs.insert(start, index);
                }
            }
            _ => {}
        }
    }
    pairs
}

fn inline_into(text: &str, base: &Span, spans: &mut Vec<Span>, depth: usize) {
    if depth >= MAX_DEPTH {
        push(spans, base, text);
        return;
    }
    let mut style = base.clone();
    let mut i = 0;
    let bytes = text.as_bytes();
    // Where each delimiter last occurs, so "is there a closer further on"
    // is a comparison rather than a scan of the rest of the text.
    let last = |marker: &str| text.rfind(marker);
    let (last_star, last_stars) = (last("*"), last("**"));
    let (last_under, last_unders) = (last("_"), last("__"));
    let last_tilde = last("~~");
    let later = |found: Option<usize>, from: usize| found.is_some_and(|at| at >= from);
    let pairs = bracket_pairs(text);
    while i < text.len() {
        let rest = &text[i..];
        let previous = text[..i].chars().next_back();
        let c = rest.chars().next().unwrap();
        if c == '\\' {
            if let Some(next) = rest[1..].chars().next().filter(char::is_ascii_punctuation) {
                push(spans, &style, &next.to_string());
                i += 1 + next.len_utf8();
                continue;
            }
        }
        if c == '`' {
            let ticks = rest.bytes().take_while(|b| *b == b'`').count();
            let fence = &rest[..ticks];
            if let Some(end) = rest[ticks..].find(fence) {
                let code = &rest[ticks..ticks + end];
                let code = if code.len() > 2 && code.starts_with(' ') && code.ends_with(' ') {
                    &code[1..code.len() - 1]
                } else {
                    code
                };
                let code_style = Span {
                    code: true,
                    ..style.clone()
                };
                push(spans, &code_style, code);
                i += ticks * 2 + end;
                continue;
            }
            push(spans, &style, fence);
            i += ticks;
            continue;
        }
        let image = rest.starts_with("![");
        if c == '[' || image {
            let open = usize::from(image);
            let found = pairs
                .get(&(i + open))
                .and_then(|close| link(&rest[open..], close - i - open));
            if let Some((label, url, used)) = found {
                let link_style = Span {
                    link: Some(url),
                    ..style.clone()
                };
                inline_into(label, &link_style, spans, depth + 1);
                i += open + used;
                continue;
            }
        }
        if c == '<' {
            // An autolink holds no spaces or `<`, so the search stops there.
            let end = rest[1..]
                .find(|c: char| c == '>' || c == '<' || c.is_whitespace())
                .map(|at| at + 1)
                .filter(|at| rest[*at..].starts_with('>'));
            if let Some(end) = end {
                let target = &rest[1..end];
                if web_url(target) && !target.contains(' ') {
                    let link_style = Span {
                        link: Some(target.into()),
                        ..style.clone()
                    };
                    push(spans, &link_style, target);
                    i += end + 1;
                    continue;
                }
            }
        }
        if style.link.is_none()
            && !word(previous)
            && (rest.starts_with("https://") || rest.starts_with("http://"))
        {
            let mut end = rest
                .find(|c: char| c.is_whitespace() || c == '<')
                .unwrap_or(rest.len());
            while end > 0 && rest[..end].ends_with(['.', ',', ':', ';', '!', '?', ')', '\'', '"']) {
                end -= 1;
            }
            let url = &rest[..end];
            let link_style = Span {
                link: Some(url.into()),
                ..style.clone()
            };
            push(spans, &link_style, url);
            i += end;
            continue;
        }
        if rest.starts_with("~~") && (style.strike || later(last_tilde, i + 2)) {
            style.strike = !style.strike;
            i += 2;
            continue;
        }
        if c == '*' || c == '_' {
            let run = bytes[i..].iter().take_while(|b| **b == c as u8).count();
            let next = rest[run..].chars().next();
            // Intraword underscores stay literal.
            let blocked = c == '_' && word(previous) && word(next);
            let closing = !previous.is_some_and(char::is_whitespace) && i > 0;
            let opening = next.is_some_and(|n| !n.is_whitespace());
            if !blocked {
                let mut used = 0;
                let mut toggled = false;
                let mut count = run;
                let (single, double) = if c == '*' {
                    (last_star, last_stars)
                } else {
                    (last_under, last_unders)
                };
                let bold =
                    (style.bold && closing) || (!style.bold && opening && later(double, i + run));
                if count >= 2 && bold {
                    style.bold = !style.bold;
                    count -= 2;
                    used += 2;
                    toggled = true;
                }
                let italic = (style.italic && closing)
                    || (!style.italic && opening && later(single, i + run));
                if count >= 1 && italic {
                    style.italic = !style.italic;
                    used += 1;
                    toggled = true;
                }
                if toggled {
                    i += used;
                    continue;
                }
                push(spans, &style, &rest[..run]);
                i += run;
                continue;
            }
        }
        push(spans, &style, &rest[..c.len_utf8()]);
        i += c.len_utf8();
    }
}

/// `[label](url "title")` at the start of `text`, whose `[` closes at byte
/// `close`: (label, url, bytes used). The destination may hold balanced
/// parentheses, as in CommonMark.
fn link(text: &str, close: usize) -> Option<(&str, String, usize)> {
    let after = &text[close + 1..];
    let inner = after.strip_prefix('(')?;
    let body = inner.trim_start();
    let mut at = inner.len() - body.len();
    let url = if let Some(angled) = body.strip_prefix('<') {
        let end = angled.find(['>', '\n'])?;
        if !angled[end..].starts_with('>') {
            return None;
        }
        at += end + 2;
        &angled[..end]
    } else {
        let mut depth = 0usize;
        let mut end = body.len();
        let mut chars = body.char_indices();
        while let Some((index, c)) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '(' => depth += 1,
                ')' if depth == 0 => {
                    end = index;
                    break;
                }
                ')' => depth -= 1,
                c if c.is_whitespace() => {
                    end = index;
                    break;
                }
                _ => {}
            }
        }
        at += end;
        &body[..end]
    };
    // An optional title, then the closing parenthesis.
    let rest = &inner[at..];
    let trimmed = rest.trim_start();
    let mut used = at + rest.len() - trimmed.len();
    if !trimmed.starts_with(')') {
        let (open, shut) = match trimmed.chars().next()? {
            '"' => ('"', '"'),
            '\'' => ('\'', '\''),
            '(' => ('(', ')'),
            _ => return None,
        };
        let title_end = trimmed[open.len_utf8()..].find(shut)? + open.len_utf8() + 1;
        let tail = &trimmed[title_end..];
        let closing = tail.trim_start();
        if !closing.starts_with(')') {
            return None;
        }
        used += title_end + tail.len() - closing.len();
    }
    // `(` + destination and title + `)`.
    let consumed = close + 1 + 1 + used + 1;
    Some((&text[1..close], url.to_owned(), consumed))
}

/// Links that a preview may open in the system browser.
pub fn web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

fn rich(span: &Span, size: f32) -> RichText {
    let mut text = RichText::new(&span.text).size(size);
    if span.bold {
        text = text.font(bold(size));
    }
    if span.italic {
        text = text.italics();
    }
    if span.strike {
        text = text.strikethrough();
    }
    if span.code {
        text = text
            .font(FontId::monospace(size - 1.))
            .background_color(lift());
    }
    text
}

fn spans_ui(ui: &mut Ui, spans: &[Span], size: f32, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0., 2.);
        for span in spans {
            for (index, part) in span.text.split('\n').enumerate() {
                if index > 0 {
                    ui.end_row();
                }
                let piece = Span {
                    text: part.into(),
                    ..span.clone()
                };
                match &span.link {
                    Some(url) if web_url(url) => {
                        let link = ui.add(Hyperlink::from_label_and_url(
                            rich(&piece, size).color(blue()),
                            url,
                        ));
                        link_card(ui, &link, url);
                    }
                    _ => {
                        ui.add(Label::new(rich(&piece, size).color(color)).wrap());
                    }
                }
            }
        }
    });
}

/// How long a hover card stays after the pointer leaves (EditorLinkPopover's
/// 200 ms close timer).
const CARD_GRACE: f64 = 0.2;

/// The hover card of a link in the preview (EditorLinkPopover, read-only):
/// the link's address, which opens it, and "Copy link". Edit link and
/// Remove link belong to the rich-text editor, which the port lacks (D50).
fn link_card(ui: &mut Ui, link: &Response, url: &str) {
    let id = link.id.with("link-card");
    let now = ui.input(|i| i.time);
    let card_rect: Option<Rect> = ui.data(|d| d.get_temp(id.with("rect")));
    let over_card = card_rect.is_some_and(|r| ui.rect_contains_pointer(r.expand(2.)));
    let last: Option<f64> = ui.data(|d| d.get_temp(id));
    if link.hovered() || over_card {
        ui.data_mut(|d| d.insert_temp(id, now));
    } else if last.is_some_and(|t| now - t > CARD_GRACE) || last.is_none() {
        ui.data_mut(|d| {
            d.remove::<f64>(id);
            d.remove::<Rect>(id.with("rect"));
        });
        return;
    } else {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }
    let shown = Area::new(id)
        .order(Order::Tooltip)
        .fixed_pos(link.rect.left_bottom() + vec2(0., 4.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let shown = if url.chars().count() > 60 {
                        format!("{}…", url.chars().take(60).collect::<String>())
                    } else {
                        url.to_owned()
                    };
                    let open = ui.add(
                        Label::new(RichText::new(shown).size(12.).color(blue()))
                            .sense(Sense::click()),
                    );
                    // isHttpUrl: only http(s) opens from the card.
                    let lower = url.to_ascii_lowercase();
                    let http = lower.starts_with("https://") || lower.starts_with("http://");
                    if open.on_hover_text(url).clicked() && http {
                        ui.ctx().open_url(OpenUrl::new_tab(url));
                    }
                    ui.separator();
                    if glyph_button(ui, Glyph::Copy, "Copy link").clicked() {
                        ui.ctx().copy_text(url.to_owned());
                        crate::toast::post(
                            ui.ctx(),
                            crate::toast::Kind::Success,
                            "Link copied to clipboard",
                        );
                        ui.data_mut(|d| d.remove::<f64>(id));
                    }
                });
            });
        });
    ui.data_mut(|d| d.insert_temp(id.with("rect"), shown.response.rect));
}

/// The "Copy code" button of a code block (EditorCodeBlock): copies the
/// block's text, then shows a check for a moment. Its state goes by the
/// block's place in the document, so it stays put while the view scrolls.
fn copy_code(ui: &mut Ui, rect: Rect, code: &str, index: usize) {
    let id = ui.id().with(("copy-code", index));
    let now = ui.input(|i| i.time);
    let copied: Option<f64> = ui.data(|d| d.get_temp(id));
    let recent = copied.is_some_and(|t| now - t < 2.);
    let at = Rect::from_min_size(pos2(rect.right() - 30., rect.top() + 6.), vec2(24., 24.));
    let response = ui
        .interact(at, id, Sense::click())
        .on_hover_text("Copy code");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Copy code"));
    if response.hovered() {
        ui.painter().rect_filled(at, 4, edge());
    }
    let glyph = if recent {
        Glyph::CircleCheck
    } else {
        Glyph::Copy
    };
    paint_glyph(
        ui,
        glyph,
        at.center(),
        14.,
        if response.hovered() { ink() } else { muted() },
    );
    if response.clicked() {
        ui.ctx().copy_text(code.to_owned());
        ui.data_mut(|d| d.insert_temp(id, now));
    }
    if recent {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// Render parsed Markdown.
pub fn show(ui: &mut Ui, blocks: &[Block]) {
    show_blocks(ui, blocks, ink());
}

/// Parsed documents kept between frames, most recently used first.
type ParseCache = Vec<(u64, Arc<Vec<Block>>)>;
const CACHE_SIZE: usize = 8;

/// Render Markdown text. Parsing runs once per distinct text, not per frame.
pub fn view(ui: &mut Ui, text: &str) {
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    };
    let key = Id::new("markdown-parse-cache");
    let cached = ui.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<ParseCache>(key);
        let found = cache.iter().position(|(h, _)| *h == hash)?;
        let entry = cache.remove(found);
        let blocks = entry.1.clone();
        cache.insert(0, entry);
        Some(blocks)
    });
    let blocks = cached.unwrap_or_else(|| {
        let blocks = Arc::new(parse(text));
        ui.data_mut(|data| {
            let cache = data.get_temp_mut_or_default::<ParseCache>(key);
            cache.insert(0, (hash, blocks.clone()));
            cache.truncate(CACHE_SIZE);
        });
        blocks
    });
    show(ui, &blocks);
}

fn show_blocks(ui: &mut Ui, blocks: &[Block], color: Color32) {
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            ui.add_space(8.);
        }
        show_block(ui, block, color, index);
    }
}

fn show_block(ui: &mut Ui, block: &Block, color: Color32, index: usize) {
    match block {
        Block::Heading(level, spans) => {
            let size = match level {
                1 => 22.,
                2 => 18.,
                3 => 16.,
                4 => 14.,
                _ => 13.,
            };
            let strong: Vec<Span> = spans
                .iter()
                .map(|s| Span {
                    bold: true,
                    ..s.clone()
                })
                .collect();
            spans_ui(ui, &strong, size, if *level == 6 { muted() } else { color });
            if *level <= 2 {
                let rect = ui.available_rect_before_wrap();
                ui.painter()
                    .hline(rect.x_range(), rect.top() + 1., Stroke::new(1_f32, edge()));
                ui.add_space(4.);
            }
        }
        Block::Paragraph(spans) => spans_ui(ui, spans, 13., color),
        Block::Code(code) => {
            let frame = Frame::new()
                .fill(rail())
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(6)
                .inner_margin(Margin {
                    left: 10,
                    right: 36,
                    top: 10,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::horizontal()
                        .id_salt(ui.next_auto_id())
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(RichText::new(code).monospace().color(ink())).extend(),
                            );
                        });
                });
            copy_code(ui, frame.response.rect, code, index);
        }
        Block::List { start, items } => {
            for (number, item) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let marker = match (item.task, start) {
                        (Some(_), _) => None,
                        (None, Some(first)) => Some(format!("{}.", first + number as u64)),
                        (None, None) => Some("•".to_owned()),
                    };
                    ui.add_space(6.);
                    if let Some(mut checked) = item.task {
                        ui.add_enabled(false, Checkbox::without_text(&mut checked));
                    } else if let Some(marker) = marker {
                        ui.add_sized([16., 18.], Label::new(RichText::new(marker).color(color)));
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        show_blocks(ui, &item.blocks, color);
                    });
                });
            }
        }
        Block::Quote(inner) => {
            let response = ui.horizontal_top(|ui| {
                ui.add_space(14.);
                ui.vertical(|ui| show_blocks(ui, inner, muted()));
            });
            let rect = response.response.rect;
            ui.painter()
                .vline(rect.left() + 3., rect.y_range(), Stroke::new(3_f32, edge()));
        }
        Block::Rule => {
            ui.add_space(4.);
            let rect = ui.available_rect_before_wrap();
            ui.painter()
                .hline(rect.x_range(), rect.top(), Stroke::new(2_f32, edge()));
            ui.add_space(6.);
        }
        Block::Table {
            align,
            header,
            rows,
        } => {
            Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(4)
                .inner_margin(6)
                .show(ui, |ui| {
                    Grid::new(ui.next_auto_id())
                        .striped(true)
                        .spacing(vec2(16., 6.))
                        .show(ui, |ui| {
                            let cell =
                                |ui: &mut Ui, spans: &[Span], column: usize, strong: bool| {
                                    let layout = match align.get(column) {
                                        Some(ColumnAlign::Right) => {
                                            Layout::right_to_left(eframe::egui::Align::Center)
                                        }
                                        Some(ColumnAlign::Center) => {
                                            Layout::top_down(eframe::egui::Align::Center)
                                        }
                                        _ => Layout::left_to_right(eframe::egui::Align::Center),
                                    };
                                    ui.with_layout(layout, |ui| {
                                        let spans: Vec<Span> = spans
                                            .iter()
                                            .map(|s| Span {
                                                bold: s.bold || strong,
                                                ..s.clone()
                                            })
                                            .collect();
                                        spans_ui(ui, &spans, 13., color);
                                    });
                                };
                            for (column, spans) in header.iter().enumerate() {
                                cell(ui, spans, column, true);
                            }
                            ui.end_row();
                            for row in rows {
                                for column in 0..header.len() {
                                    cell(
                                        ui,
                                        row.get(column).map_or(&[][..], Vec::as_slice),
                                        column,
                                        false,
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Span {
        Span {
            text: text.into(),
            ..Span::default()
        }
    }

    #[test]
    fn headings_paragraphs_and_rules() {
        let blocks = parse("# Title #\n\nSome text\nwraps here.\n\n---\nSub\n===\n####### no");
        assert_eq!(
            blocks,
            vec![
                Block::Heading(1, vec![plain("Title")]),
                Block::Paragraph(vec![plain("Some text wraps here.")]),
                Block::Rule,
                Block::Heading(1, vec![plain("Sub")]),
                Block::Paragraph(vec![plain("####### no")]),
            ]
        );
    }

    #[test]
    fn emphasis_code_and_links() {
        let spans = inline("a **b** *c* `d*e` ~~f~~ [g](https://x.io \"t\") snake_case_name");
        type Styled<'a> = (&'a str, bool, bool, bool, bool, Option<&'a str>);
        let styled: Vec<Styled> = spans
            .iter()
            .map(|s| {
                (
                    s.text.as_str(),
                    s.bold,
                    s.italic,
                    s.code,
                    s.strike,
                    s.link.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            styled,
            vec![
                ("a ", false, false, false, false, None),
                ("b", true, false, false, false, None),
                (" ", false, false, false, false, None),
                ("c", false, true, false, false, None),
                (" ", false, false, false, false, None),
                ("d*e", false, false, true, false, None),
                (" ", false, false, false, false, None),
                ("f", false, false, false, true, None),
                (" ", false, false, false, false, None),
                ("g", false, false, false, false, Some("https://x.io")),
                (" snake_case_name", false, false, false, false, None),
            ]
        );
        assert_eq!(inline("2 * 3 * 4"), vec![plain("2 * 3 * 4")]);
        assert_eq!(inline("\\*not\\*"), vec![plain("*not*")]);
        let auto = inline("see https://bruno.dev/docs.");
        assert_eq!(auto[1].link.as_deref(), Some("https://bruno.dev/docs"));
        assert_eq!(auto[2].text, ".");
    }

    #[test]
    fn lists_tasks_and_nesting() {
        let blocks = parse("- one\n- [x] done\n- [ ] todo\n  - nested\n\n3. three\n4. four");
        let Block::List { start: None, items } = &blocks[0] else {
            panic!("{blocks:?}")
        };
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].task, Some(true));
        assert_eq!(items[2].task, Some(false));
        assert!(matches!(
            items[2].blocks[1],
            Block::List { start: None, .. }
        ));
        assert!(matches!(&blocks[1], Block::List { start: Some(3), items } if items.len() == 2));
        assert!(!web_url("javascript:alert(1)"));
        assert!(web_url("mailto:a@b.c"));
    }

    #[test]
    fn code_quotes_and_tables() {
        let blocks = parse(
            "```js\nconst a = 1;\n\n# not a heading\n```\n> quoted **bold**\n> more\n\n| A | B |\n|:--|--:|\n| 1 | x \\| y |\n\n    indented",
        );
        assert_eq!(
            blocks[0],
            Block::Code("const a = 1;\n\n# not a heading".into())
        );
        let Block::Quote(inner) = &blocks[1] else {
            panic!()
        };
        assert_eq!(inner.len(), 1);
        assert_eq!(
            blocks[2],
            Block::Table {
                align: vec![ColumnAlign::Left, ColumnAlign::Right],
                header: vec![vec![plain("A")], vec![plain("B")]],
                rows: vec![vec![vec![plain("1")], vec![plain("x | y")]]],
            }
        );
        assert_eq!(blocks[3], Block::Code("indented".into()));
    }

    #[test]
    fn deep_nesting_and_long_runs_stay_bounded() {
        // Link labels deeper than the cap come back as text.
        let deep = format!("{}x{}", "[".repeat(100), "](u)".repeat(100));
        let spans = inline(&deep);
        assert!(spans.iter().any(|s| s.text.contains('[')));
        let quotes = format!("{} x", ">".repeat(100));
        assert!(matches!(&parse(&quotes)[0], Block::Quote(_)));
        // Many unmatched delimiters parse quickly.
        let stars = "*a ".repeat(20_000);
        let started = std::time::Instant::now();
        let _ = inline(&stars);
        let _ = inline(&"<a".repeat(20_000));
        let _ = inline(&"[a".repeat(20_000));
        assert!(started.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(5)));
    }

    #[test]
    fn hard_breaks() {
        assert_eq!(
            parse("a  \nb\\\nc"),
            vec![Block::Paragraph(vec![plain("a\nb\nc")])]
        );
    }
}

#[cfg(test)]
#[path = "markdown_qa_tests.rs"]
mod qa_tests;
