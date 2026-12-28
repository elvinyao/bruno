//! Text positions the editors mark: `{{placeholders}}`, URL `:pathParams`,
//! search matches and the `{{` completion context. All offsets are bytes.
use super::known::Scope;
use std::ops::Range;

/// One `{{name}}` on a line: the whole placeholder and its inner text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    pub whole: Range<usize>,
    pub inner: Range<usize>,
}

/// The placeholders of `line` (no newline inside), offset by `base`, as
/// Bruno's interpolation finds them (`/\{\{([^}]+)\}\}/`): `{{}}` and
/// `{{a}b}}` are not placeholders.
pub fn line_placeholders(line: &str, base: usize, out: &mut Vec<Placeholder>) {
    let mut from = 0;
    while let Some(open) = line[from..].find("{{").map(|i| from + i) {
        let after = open + 2;
        let Some(end) = line[after..].find('}').map(|i| after + i) else {
            return;
        };
        if end > after && line[end..].starts_with("}}") {
            out.push(Placeholder {
                whole: base + open..base + end + 2,
                inner: base + after..base + end,
            });
            from = end + 2;
        } else {
            from = open + 1;
        }
    }
}

/// The variables of `line` (no newline inside), offset by `base`, as
/// Bruno's colouring overlay marks them: from `{{` to the next `}}`,
/// whatever is between, so `{{}}` and `{{a}b}}` are marked (and red).
pub fn overlay_placeholders(line: &str, base: usize, out: &mut Vec<Placeholder>) {
    let mut from = 0;
    while let Some(open) = line[from..].find("{{").map(|i| from + i) {
        let after = open + 2;
        let Some(end) = line[after..].find("}}").map(|i| after + i) else {
            return;
        };
        out.push(Placeholder {
            whole: base + open..base + end + 2,
            inner: base + after..base + end,
        });
        from = end + 2;
    }
}

/// The char boundary at or before byte `at`.
pub fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The char boundary before byte `at` (0 at the start).
pub fn prev_boundary(text: &str, at: usize) -> usize {
    floor_boundary(text, floor_boundary(text, at).saturating_sub(1))
}

/// The placeholder whose braces or name contain byte `at`.
pub fn placeholder_at(text: &str, at: usize) -> Option<Placeholder> {
    let at = floor_boundary(text, at);
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let mut found = Vec::new();
    line_placeholders(&text[start..end], start, &mut found);
    found.into_iter().find(|p| p.whole.contains(&at))
}

/// The `:name` path parameters of a URL, as Bruno's URL overlay marks
/// them: after `/:` up to the next `/`, `?`, `&` or `=`.
pub fn path_params(url: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = url[from..].find("/:").map(|i| from + i) {
        let start = at + 1;
        let end = url[start + 1..]
            .find(['/', '?', '&', '='])
            .map_or(url.len(), |i| start + 1 + i);
        if end > start + 1 {
            out.push(start..end);
        }
        from = end.max(at + 2);
    }
    out
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Where `query` occurs in `text`, without overlaps. Case folding is
/// ASCII only, which keeps offsets; `whole_word` needs non-word bytes on
/// both sides. At most `limit` matches are returned.
pub fn find_matches(
    text: &str,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
    limit: usize,
) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let folded;
    let (hay, needle) = if case_sensitive {
        (text, query.to_owned())
    } else {
        folded = text.to_ascii_lowercase();
        (folded.as_str(), query.to_ascii_lowercase())
    };
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for (start, _) in hay.match_indices(needle.as_str()) {
        let end = start + needle.len();
        if whole_word
            && (start > 0 && word_byte(bytes[start - 1])
                || end < bytes.len() && word_byte(bytes[end]))
        {
            continue;
        }
        out.push(start..end);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// The search bar's regular expression, as Bruno's `new RegExp(text, 'g'
/// or 'gi')` reads it where the engines agree: `^`/`$` per line (before
/// `\r\n` too), and the ASCII-only `\w`, `\d`, `\b` of a JS RegExp without
/// the `u` flag (`\s` as JS's whitespace). Syntax this engine lacks
/// (lookaround, backreferences) is an error (D17).
pub fn search_regex(pattern: &str, case_sensitive: bool) -> Result<regex::Regex, regex::Error> {
    regex::RegexBuilder::new(&js_classes(pattern))
        .multi_line(true)
        .crlf(true)
        .case_insensitive(!case_sensitive)
        .build()
}

/// `pattern` with JS's ASCII escapes spelled for the regex crate.
fn js_classes(pattern: &str) -> String {
    // JS `\s`: Unicode spaces and U+FEFF, but not U+0085.
    const SPACE: &str = r"\s\x{FEFF}--\x{85}";
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut chars = pattern.chars();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(next) = chars.next() else {
                    out.push('\\');
                    continue;
                };
                let spelled = match (next, in_class) {
                    ('w', false) => "(?-u:\\w)".to_owned(),
                    ('d', false) => "(?-u:\\d)".to_owned(),
                    ('b' | 'B', false) => format!("(?-u:\\{next})"),
                    ('w', true) => "0-9A-Za-z_".to_owned(),
                    ('d', true) => "0-9".to_owned(),
                    ('W', _) => "[^0-9A-Za-z_]".to_owned(),
                    ('D', _) => "[^0-9]".to_owned(),
                    ('s', _) => format!("[{SPACE}]"),
                    ('S', _) => format!("[^{SPACE}]"),
                    _ => format!("\\{next}"),
                };
                out.push_str(&spelled);
            }
            '[' if !in_class => {
                in_class = true;
                out.push(c);
            }
            ']' if in_class => {
                in_class = false;
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// CodeMirror's `maybeMultiline`: a pattern that may span lines is run on
/// the whole text, any other one line by line.
fn maybe_multiline(pattern: &str) -> bool {
    ["\\s", "\\n", "\n", "\\W", "\\D", "[^"]
        .iter()
        .any(|needle| pattern.contains(needle))
}

/// Where the regular expression `pattern` matches in `text`, like
/// CodeMirror 5's search cursor in Bruno's search bar: line by line unless
/// the pattern may span lines, and an empty match grown by one character
/// (at a line's end the search goes on from the next line, and stops at
/// the last). An invalid (or, for this engine, unsupported) pattern finds
/// nothing. The replacement stays literal, as in Bruno. At most `limit`
/// matches.
pub fn find_regex_matches(
    text: &str,
    pattern: &str,
    case_sensitive: bool,
    limit: usize,
) -> Vec<Range<usize>> {
    if pattern.is_empty() {
        return Vec::new();
    }
    let Ok(re) = search_regex(pattern, case_sensitive) else {
        return Vec::new();
    };
    // Each line's content, without its `\n` or `\r\n`.
    let mut lines = Vec::new();
    let mut from = 0;
    for piece in text.split('\n') {
        let end = from + piece.strip_suffix('\r').unwrap_or(piece).len();
        lines.push(from..end);
        from += piece.len() + 1;
    }
    let multiline = maybe_multiline(pattern);
    let line_of = |at: usize| lines.partition_point(|l| l.end < at).min(lines.len() - 1);
    let find_from = |at: usize| -> Option<Range<usize>> {
        if multiline {
            return re.find_at(text, at).map(|m| m.range());
        }
        let first = line_of(at);
        lines[first..].iter().find_map(|line| {
            let start = at.max(line.start) - line.start;
            re.find_at(&text[line.clone()], start)
                .map(|m| line.start + m.start()..line.start + m.end())
        })
    };
    let mut out = Vec::new();
    let mut at = 0;
    while out.len() < limit {
        let mut found = find_from(at);
        // CodeMirror's "auto-growing behavior on null-matches".
        while let Some(m) = found.clone().filter(|m| m.is_empty()) {
            let line = line_of(m.end);
            if m.end < lines[line].end {
                let next = text[m.end..].chars().next().map_or(1, char::len_utf8);
                found = Some(m.start..m.end + next);
            } else if line + 1 == lines.len() {
                found = None;
            } else {
                found = find_from(lines[line + 1].start);
            }
        }
        let Some(m) = found else { break };
        at = m.end;
        out.push(m);
    }
    out
}

/// The search bar's matches for its options: a regex search ignores whole
/// word, as Bruno's does.
pub fn search(
    text: &str,
    query: &str,
    regex: bool,
    case_sensitive: bool,
    whole_word: bool,
    limit: usize,
) -> Vec<Range<usize>> {
    if regex {
        find_regex_matches(text, query, case_sensitive, limit)
    } else {
        find_matches(text, query, case_sensitive, whole_word, limit)
    }
}

/// Replace every range (sorted, not overlapping) with `with`.
pub fn replace_ranges(text: &mut String, ranges: &[Range<usize>], with: &str) {
    for range in ranges.iter().rev() {
        text.replace_range(range.clone(), with);
    }
}

/// How a chosen name goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Insert {
    /// After `{{`: the name and the closing braces that are missing.
    Braces,
    /// Right after a single `{` in a one-line field: `{name}}`.
    SingleBrace,
    /// Asked for with Ctrl+Space elsewhere: a whole `{{name}}`.
    Whole,
    /// A word of a field's own list (B20), inserted as it is.
    Word,
}

/// Where completion replaces text: `{{word|` at the cursor, Bruno's
/// `/\{\{([\w$.-]*)$/`, a lone `{` in a one-line field, or a manual
/// request anywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    /// Start of the typed name (after `{{`).
    pub from: usize,
    /// End of the name to replace: the cursor, or the rest of the name
    /// when `}}` follows it.
    pub to: usize,
    /// The name typed before the cursor.
    pub word: String,
    pub insert: Insert,
}

fn name_byte(b: u8) -> bool {
    word_byte(b) || matches!(b, b'$' | b'.' | b'-')
}

/// The completion context at byte `cursor`, if the text before it on the
/// line ends with `{{` and a partial name, or, where `single_brace` (Bruno's
/// one-line fields), with a lone `{`.
pub fn completion_at(text: &str, cursor: usize, single_brace: bool) -> Option<Completion> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let before = &text.as_bytes()[line_start..cursor];
    let word_len = before.iter().rev().take_while(|b| name_byte(**b)).count();
    let head = &before[..before.len() - word_len];
    if !head.ends_with(b"{{") {
        return (single_brace && word_len == 0 && head.ends_with(b"{")).then(|| Completion {
            from: cursor,
            to: cursor,
            word: String::new(),
            insert: Insert::SingleBrace,
        });
    }
    // `{{{` with nothing typed does not reopen the list.
    if word_len == 0 && head.ends_with(b"{{{") {
        return None;
    }
    let tail = text.as_bytes()[cursor..]
        .iter()
        .take_while(|b| name_byte(**b) && **b != b'\n')
        .count();
    let to = if text[cursor + tail..].starts_with("}}") {
        cursor + tail
    } else {
        cursor
    };
    Some(Completion {
        from: cursor - word_len,
        to,
        word: text[cursor - word_len..cursor].to_owned(),
        insert: Insert::Braces,
    })
}

/// At most this many hints are listed, as in Bruno.
pub const HINT_LIMIT: usize = 50;

/// Bruno's order inside a group of hints: by scope, then by name the way
/// `localeCompare` puts them (case only breaks ties).
pub fn hint_order(a: &(String, Scope), b: &(String, Scope)) -> std::cmp::Ordering {
    a.1.cmp(&b.1)
        .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        .then_with(|| a.0.cmp(&b.0))
}

/// The hints that fit the typed word, ignoring case: names that start
/// with it first, then names that only contain it, each group in Bruno's
/// order, at most [`HINT_LIMIT`]. A name typed in full is still offered.
pub fn filter_hints(hints: &[(String, Scope)], word: &str) -> Vec<(String, Scope)> {
    let lower = word.to_lowercase();
    let mut prefix = Vec::new();
    let mut inside = Vec::new();
    for hint in hints {
        let name = hint.0.to_lowercase();
        if name.starts_with(&lower) {
            prefix.push(hint.clone());
        } else if name.contains(&lower) {
            inside.push(hint.clone());
        }
    }
    prefix.sort_by(hint_order);
    inside.sort_by(hint_order);
    prefix.extend(inside);
    prefix.truncate(HINT_LIMIT);
    prefix
}

/// Put `name` in place of the completion's word, adding the closing
/// braces that are missing. Returns the byte the cursor moves to.
pub fn apply_completion(text: &mut String, at: &Completion, name: &str) -> usize {
    let closing = text[at.to..]
        .bytes()
        .take(2)
        .take_while(|b| *b == b'}')
        .count();
    let insert = match at.insert {
        Insert::Whole => format!("{{{{{name}}}}}"),
        Insert::SingleBrace => format!("{{{name}{}", "}".repeat(2 - closing)),
        Insert::Braces => format!("{name}{}", "}".repeat(2 - closing)),
        Insert::Word => name.to_owned(),
    };
    text.replace_range(at.from..at.to, &insert);
    at.from + insert.len()
}

/// The byte offset of char index `char_index`.
pub fn byte_of_char(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map_or(text.len(), |(i, _)| i)
}

/// The char index of byte offset `byte`.
pub fn char_of_byte(text: &str, byte: usize) -> usize {
    text[..floor_boundary(text, byte)].chars().count()
}

/// A fast fingerprint of text, to tell whether it changed between frames.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut hash = (bytes.len() as u64).wrapping_mul(K);
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().expect("8 bytes"));
        hash = (hash.rotate_left(5) ^ word).wrapping_mul(K);
    }
    for &b in chunks.remainder() {
        hash = (hash.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
    }
    hash
}
