//! Code folding, as CodeMirror's brace-fold and fold gutter do it: a line
//! whose last `{` or `[` closes on a later line can be folded, hiding the
//! lines up to the closing bracket. The closing bracket's line stays in
//! view (egui lays every line out as its own row), and a marker after the
//! opening bracket shows how many entries a folded JSON block holds.
use super::layout::{Mode, SYNTAX_LIMIT};
use std::ops::Range;

/// A foldable block: the line it starts on, its opening bracket and its
/// closing bracket (byte offsets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub line: usize,
    pub open: usize,
    pub close: usize,
}

/// The comment and string syntax a mode folds around.
struct Syntax {
    line_comment: &'static [u8],
    block_comment: bool,
    quotes: &'static [u8],
    /// JavaScript's `/regex/` literals, which CodeMirror's tokens skip.
    regex: bool,
    /// GraphQL's `"""block strings"""`, which may span lines.
    block_strings: bool,
}

fn syntax(mode: Mode) -> Option<Syntax> {
    match mode {
        Mode::Json | Mode::JavaScript => Some(Syntax {
            line_comment: b"//",
            block_comment: true,
            quotes: b"\"'`",
            regex: mode == Mode::JavaScript,
            block_strings: false,
        }),
        Mode::GraphQl => Some(Syntax {
            line_comment: b"#",
            block_comment: false,
            quotes: b"\"",
            regex: false,
            block_strings: true,
        }),
        Mode::Plain | Mode::Url | Mode::Xml => None,
    }
}

/// Whether a `/` after `before` (the code up to it) starts a regular
/// expression rather than dividing: after an operator, an opening
/// bracket, the start, or a keyword that takes an expression.
fn regex_starts(before: &[u8]) -> bool {
    let code = before.trim_ascii_end();
    let Some(&last) = code.last() else {
        return true;
    };
    if b"(,=:[!&|?{};+-*%<>~^".contains(&last) {
        return true;
    }
    if !last.is_ascii_alphabetic() {
        return false;
    }
    let word_start = code
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || *b == b'_' || *b == b'$'))
        .map_or(0, |i| i + 1);
    matches!(
        &code[word_start..],
        b"return"
            | b"typeof"
            | b"case"
            | b"do"
            | b"else"
            | b"in"
            | b"of"
            | b"void"
            | b"yield"
            | b"await"
            | b"delete"
            | b"new"
            | b"throw"
    )
}

/// The end of the regex literal that starts at `i` (just past its closing
/// `/` and flags), or `None` when the line ends first.
fn regex_end(bytes: &[u8], i: usize) -> Option<usize> {
    let mut j = i + 1;
    let mut class = false;
    while j < bytes.len() {
        match bytes[j] {
            b'\n' => return None,
            b'\\' => j += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                    j += 1;
                }
                return Some(j);
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// Whether the editor's mode folds at all.
pub fn folds(mode: Mode) -> bool {
    mode == Mode::Xml || syntax(mode).is_some()
}

/// Every foldable block, one per line at most (the last bracket on the
/// line that closes further down; for XML the first element), in line
/// order.
pub fn blocks(text: &str, mode: Mode) -> Vec<Block> {
    // Very large text has no fold gutter, as Bruno's degraded editor.
    if text.len() > SYNTAX_LIMIT {
        return Vec::new();
    }
    if mode == Mode::Xml {
        return xml_blocks(text);
    }
    let Some(syntax) = syntax(mode) else {
        return Vec::new();
    };
    let bytes = text.as_bytes();
    let mut stack: Vec<(u8, usize, usize)> = Vec::new();
    let mut found: Vec<Block> = Vec::new();
    let mut line = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'\n' => line += 1,
            _ if bytes[i..].starts_with(syntax.line_comment) => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if syntax.regex
                && bytes.get(i + 1) != Some(&b'*')
                && regex_starts(&bytes[..i]) =>
            {
                if let Some(end) = regex_end(bytes, i) {
                    i = end;
                    continue;
                }
            }
            b'"' if syntax.block_strings && bytes[i..].starts_with(b"\"\"\"") => {
                i += 3;
                while i < bytes.len() && !bytes[i..].starts_with(b"\"\"\"") {
                    if bytes[i] == b'\\' && bytes[i + 1..].starts_with(b"\"\"\"") {
                        i += 4;
                        continue;
                    }
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
                i = (i + 3).min(bytes.len());
                continue;
            }
            b'/' if syntax.block_comment && bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i < bytes.len() && !bytes[i..].starts_with(b"*/") {
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
                i += 2;
                continue;
            }
            _ if syntax.quotes.contains(&b) => {
                i += 1;
                while i < bytes.len() && bytes[i] != b {
                    if bytes[i] == b'\\' {
                        i += 1;
                    } else if bytes[i] == b'\n' {
                        if b != b'`' {
                            break;
                        }
                        line += 1;
                    }
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'\n' {
                    continue;
                }
            }
            b'{' | b'[' => stack.push((b, i, line)),
            b'}' | b']' => {
                let want = if b == b'}' { b'{' } else { b'[' };
                if let Some(pos) = stack.iter().rposition(|(c, _, _)| *c == want) {
                    let (_, open, open_line) = stack[pos];
                    stack.truncate(pos);
                    if line > open_line {
                        found.push(Block {
                            line: open_line,
                            open,
                            close: i,
                        });
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    // One block per line: the one opened last on it.
    found.sort_by_key(|b| (b.line, std::cmp::Reverse(b.open)));
    found.dedup_by_key(|b| b.line);
    found
}

/// The end of the markup that starts at `i` (`<!-- -->`, `<![CDATA[ ]]>`,
/// `<? ?>`, `<!…>` or a tag, whose quoted attributes may hold `>`), just
/// past its last byte.
fn markup_end(bytes: &[u8], i: usize) -> usize {
    let rest = &bytes[i..];
    let close = |end: &[u8]| {
        rest.windows(end.len())
            .position(|w| w == end)
            .map_or(bytes.len(), |p| i + p + end.len())
    };
    if rest.starts_with(b"<!--") {
        return close(b"-->");
    }
    if rest.starts_with(b"<![CDATA[") {
        return close(b"]]>");
    }
    if rest.starts_with(b"<?") {
        return close(b"?>");
    }
    let mut j = i + 1;
    let mut quote = None;
    while j < bytes.len() {
        match (quote, bytes[j]) {
            (Some(q), b) if b == q => quote = None,
            (None, b'"' | b'\'') => quote = Some(bytes[j]),
            (None, b'>') => return j + 1,
            _ => {}
        }
        j += 1;
    }
    bytes.len()
}

fn tag_name(tag: &[u8]) -> &[u8] {
    let end = tag
        .iter()
        .position(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>'))
        .unwrap_or(tag.len());
    &tag[..end]
}

/// XML elements that close on a later line, as CodeMirror's xml-fold
/// finds them: `open` is the opening tag's `>`, `close` the closing
/// tag's `<`.
fn xml_blocks(text: &str) -> Vec<Block> {
    let bytes = text.as_bytes();
    let mut stack: Vec<(&[u8], usize, usize)> = Vec::new();
    let mut found: Vec<Block> = Vec::new();
    let mut line = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => line += 1,
            b'<' => {
                let end = markup_end(bytes, i);
                let tag = &bytes[i..end];
                let start_line = line;
                line += tag.iter().filter(|b| **b == b'\n').count();
                if let Some(name) = tag.strip_prefix(b"</").map(tag_name) {
                    if let Some(pos) = stack.iter().rposition(|(n, _, _)| *n == name) {
                        let (_, open, open_line) = stack[pos];
                        stack.truncate(pos);
                        if line > open_line {
                            found.push(Block {
                                line: open_line,
                                open,
                                close: i,
                            });
                        }
                    }
                } else if !matches!(tag.get(1), Some(b'!' | b'?'))
                    && !tag.ends_with(b"/>")
                    && tag.ends_with(b">")
                {
                    let name = tag_name(&tag[1..]);
                    if !name.is_empty() {
                        stack.push((name, end - 1, start_line));
                    }
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    // One block per line: the first element opened on it.
    found.sort_by_key(|b| (b.line, b.open));
    found.dedup_by_key(|b| b.line);
    found
}

/// The number of child elements between an XML block's tags.
fn xml_children(inner: &str) -> usize {
    let bytes = inner.as_bytes();
    let (mut depth, mut count, mut i) = (0usize, 0, 0);
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let end = markup_end(bytes, i);
        let tag = &bytes[i..end];
        if tag.starts_with(b"</") {
            depth = depth.saturating_sub(1);
        } else if !matches!(tag.get(1), Some(b'!' | b'?')) {
            if depth == 0 {
                count += 1;
            }
            if !tag.ends_with(b"/>") {
                depth += 1;
            }
        }
        i = end;
    }
    count
}

/// What a folded block hides: its inner lines and whatever stands before
/// the closing bracket on its line, keeping that line's indentation.
pub fn hidden(text: &str, block: &Block) -> Vec<Range<usize>> {
    if block.close > text.len()
        || !text.is_char_boundary(block.open)
        || !text.is_char_boundary(block.close)
    {
        return Vec::new();
    }
    let Some(nl) = text[block.open..].find('\n').map(|i| block.open + i) else {
        return Vec::new();
    };
    if nl >= block.close {
        return Vec::new();
    }
    let close_line = text[..block.close].rfind('\n').map_or(0, |i| i + 1);
    let indent = text[close_line..block.close]
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    let mut out = Vec::with_capacity(2);
    out.push(nl..close_line);
    if close_line + indent < block.close {
        out.push(close_line + indent..block.close);
    }
    out
}

/// The marker shown after a folded block's opening bracket: `↤n↦` with
/// the number of entries of a JSON object or array, `↔` otherwise.
pub fn marker(text: &str, block: &Block, mode: Mode) -> String {
    let fits = block.open < block.close
        && block.close < text.len()
        && text.is_char_boundary(block.open)
        && text.is_char_boundary(block.close)
        && text.is_char_boundary(block.close + 1);
    if mode == Mode::Json && fits {
        let inner = &text[block.open..=block.close];
        let count = match serde_json::from_str::<serde_json::Value>(inner) {
            Ok(serde_json::Value::Object(map)) => map.len(),
            Ok(serde_json::Value::Array(list)) => list.len(),
            _ => 0,
        };
        if count > 0 {
            return format!("\u{21A4}{count}\u{21A6}");
        }
    }
    if mode == Mode::Xml && fits {
        let count = xml_children(&text[block.open + 1..block.close]);
        if count > 0 {
            return format!("\u{21A4}{count}\u{21A6}");
        }
    }
    "\u{2194}".into()
}

/// The folded blocks of one editor, by their opening bracket, and the text
/// they were folded in, to carry them across edits.
#[derive(Clone, Default)]
pub struct Folds {
    pub open: Vec<usize>,
    text: String,
}

impl Folds {
    /// Follow an edit: folds before the change stay, those after it move
    /// with it, and those it touched open again.
    pub fn follow(&mut self, text: &str) {
        if self.open.is_empty() {
            self.text.clear();
            return;
        }
        if self.text == text {
            return;
        }
        let (old, new) = (self.text.as_bytes(), text.as_bytes());
        let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let room = old.len().min(new.len()) - prefix;
        let suffix = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(room)
            .take_while(|(a, b)| a == b)
            .count();
        let old_tail = old.len() - suffix;
        let (old_len, new_len) = (old.len(), new.len());
        self.open.retain_mut(|at| {
            if *at < prefix {
                true
            } else if *at >= old_tail {
                // Past the change: moved by the change in length.
                *at = *at + new_len - old_len;
                true
            } else {
                false
            }
        });
        self.text = text.to_owned();
    }

    /// Keep only folds that are still blocks of `blocks`.
    pub fn keep(&mut self, blocks: &[Block], text: &str) {
        self.open.retain(|at| blocks.iter().any(|b| b.open == *at));
        self.open.sort_unstable();
        self.open.dedup();
        self.remember(text);
    }

    pub fn remember(&mut self, text: &str) {
        if self.open.is_empty() {
            self.text.clear();
        } else if self.text != text {
            self.text = text.to_owned();
        }
    }

    pub fn toggle(&mut self, open: usize, text: &str) {
        if let Some(i) = self.open.iter().position(|o| *o == open) {
            self.open.remove(i);
        } else {
            self.open.push(open);
        }
        self.remember(text);
    }

    pub fn fold_all(&mut self, blocks: &[Block], text: &str) {
        self.open = blocks.iter().map(|b| b.open).collect();
        self.remember(text);
    }

    pub fn unfold_all(&mut self) {
        self.open.clear();
        self.text.clear();
    }

    /// The hidden ranges these folds would have in `text`, an edit of the
    /// text they were last carried to: what the layouter needs for the
    /// text a keystroke made, before the gutter has seen it.
    pub fn hidden_after(&self, text: &str, mode: Mode) -> Vec<Range<usize>> {
        if self.open.is_empty() {
            return Vec::new();
        }
        let mut folds = self.clone();
        folds.follow(text);
        if folds.open.is_empty() {
            return Vec::new();
        }
        let blocks = blocks(text, mode);
        folds.keep(&blocks, text);
        folds.hidden(text, &blocks)
    }

    /// Every hidden range of the folded blocks, sorted and merged.
    pub fn hidden(&self, text: &str, blocks: &[Block]) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = blocks
            .iter()
            .filter(|b| self.open.contains(&b.open))
            .flat_map(|b| hidden(text, b))
            .collect();
        out.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(out.len());
        for r in out {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        merged
    }
}
