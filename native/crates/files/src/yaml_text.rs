//! The one writer of YAML string scalars: strings as the `yaml` package
//! writes them for Bruno's `stringifyYml` (`defaultStringType: 'PLAIN'`,
//! `lineWidth: 0`) — plain where that reads back as the same string,
//! else quoted (single quotes only when just `"` would need escaping),
//! and a literal block for a multi-line value.
//!
//! Where the `yaml` package would write a character raw that libyaml
//! (which this app reads YAML with) cannot read back — DEL, the C1
//! controls, NEL, LS and PS — it is escaped inside double quotes
//! (`\x7f`, `\N`, `\L`, `\P`), and a plain scalar libyaml would read as
//! something else is quoted. Everything else is the package's own
//! choice, byte for byte.
//!
//! Also here: [`always_quoted`], Bruno's `quoteYamlValue` for
//! workspace.yml, which double-quotes every value.
use regex::Regex;
use std::sync::OnceLock;

/// A character plain and single-quoted scalars cannot carry: a control
/// character other than the tab and the line feed (the `yaml` package
/// double-quotes those), and NEL, LS and PS (line breaks to libyaml).
fn forces_double(c: char) -> bool {
    let n = c as u32;
    (n < 0x20 && c != '\t' && c != '\n') || (0x7f..=0x9f).contains(&n) || n == 0x2028 || n == 0x2029
}

fn pattern(index: usize) -> &'static Regex {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    &PATTERNS.get_or_init(|| {
        [
            // `plainString`'s test of what plain text cannot start, hold
            // or end with.
            r#"^[\n\t ,\[\]{}#&*!|>'"%@`]|^[?-]$|^[?-][ \t]|[\n:][ \t]|[ \t]\n|[\n\t ]#|[\n\t :]$"#,
            // `containsDocumentMarker`.
            r"(?m)^(?:%|---|\.\.\.)",
            // The core schema's null, bool, int and float resolvers: such
            // text would read back as another type.
            r"^(?:~|[Nn]ull|NULL)?$|^(?:[Tt]rue|TRUE|[Ff]alse|FALSE)$|^0o[0-7]+$|^[-+]?[0-9]+$|^0x[0-9a-fA-F]+$|^(?:[-+]?\.(?:inf|Inf|INF)|\.nan|\.NaN|\.NAN)$|^[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)[eE][-+]?[0-9]+$|^[-+]?(?:\.[0-9]+|[0-9]+\.[0-9]*)$",
        ]
        .iter()
        .map(|p| Regex::new(p).expect("a valid pattern"))
        .collect::<Vec<_>>()
    })[index]
}

/// Where a scalar goes.
#[derive(Clone, Copy)]
struct Place<'a> {
    /// The indent of the lines after the first (a block's body, a folded
    /// double-quoted string's next lines).
    indent: &'a str,
    /// Inside `[ ]` or `{ }`.
    flow: bool,
    /// A mapping key.
    key: bool,
    /// On one line: a multi-line string is double-quoted, never a block
    /// (for text patched into a line of an existing file).
    one_line: bool,
}

/// A string in a mapping value's or a sequence item's place, at `indent`
/// (the indent of the mapping or item holding it plus two spaces): a
/// multi-line string is a literal block.
pub fn value(text: &str, indent: &str) -> String {
    stringify(
        text,
        Place {
            indent,
            flow: false,
            key: false,
            one_line: false,
        },
    )
}

/// A string on one line, as a value: plain or quoted as [`value`], but a
/// multi-line string double-quoted (`\n`). `flow` when it goes inside
/// `[ ]` or `{ }`.
pub fn inline(text: &str, flow: bool) -> String {
    stringify(
        text,
        Place {
            indent: "",
            flow,
            key: false,
            one_line: true,
        },
    )
}

/// A string as a mapping key (an implicit key: never a block).
pub fn key(text: &str) -> String {
    stringify(
        text,
        Place {
            indent: "",
            flow: false,
            key: true,
            one_line: true,
        },
    )
}

/// `stringifyString` with the item's type unset.
fn stringify(text: &str, place: Place) -> String {
    if text.chars().any(forces_double) {
        return double_quoted(text, place);
    }
    plain(text, place)
}

/// `plainString`.
fn plain(text: &str, place: Place) -> String {
    let lines = text.contains('\n');
    if (place.key && lines) || (place.flow && text.contains(['[', ']', '{', '}', ','])) {
        return quoted(text, place);
    }
    if pattern(0).is_match(text) {
        return if place.key || place.flow || place.one_line || !lines {
            quoted(text, place)
        } else {
            block_literal(text, place.indent)
        };
    }
    if lines {
        return if place.one_line {
            quoted(text, place)
        } else {
            block_literal(text, place.indent)
        };
    }
    // A document marker at a key's start is quoted (the package's block
    // key is never written here); a value's is written plain, as there.
    if (place.key && pattern(1).is_match(text)) || pattern(2).is_match(text) {
        return quoted(text, place);
    }
    // libyaml must read the plain text back as the same string.
    let back = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(text).ok();
    if back.as_ref().and_then(serde_yaml_ng::Value::as_str) != Some(text) {
        return quoted(text, place);
    }
    text.to_owned()
}

/// `quotedString`: single quotes when only `"` would need escaping.
fn quoted(text: &str, place: Place) -> String {
    let double = text.contains('"');
    let single = text.contains('\'');
    if double && !single {
        single_quoted(text, place)
    } else {
        double_quoted(text, place)
    }
}

/// `singleQuotedString`.
fn single_quoted(text: &str, place: Place) -> String {
    let around_break = text
        .as_bytes()
        .windows(2)
        .any(|w| matches!(w, [b' ' | b'\t', b'\n'] | [b'\n', b' ' | b'\t']));
    if text.chars().any(forces_double)
        || ((place.key || place.one_line) && text.contains('\n'))
        || around_break
    {
        return double_quoted(text, place);
    }
    let mut out = String::from("'");
    let body = text.replace('\'', "''");
    out.push_str(&after_breaks(&body, place.indent));
    out.push('\'');
    out
}

/// `text.replace(/\n+/g, '$&\n' + indent)`: each run of line feeds gets
/// one more, then the indent (a line break in a flow scalar folds).
fn after_breaks(text: &str, indent: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek() != Some(&'\n') {
            out.push('\n');
            out.push_str(indent);
        }
    }
    out
}

/// One character as `JSON.stringify` and then `doubleQuotedString` write
/// it, with libyaml's escapes for what it cannot read raw.
fn escape(c: char, out: &mut String) {
    match c {
        '\\' => out.push_str("\\\\"),
        '"' => out.push_str("\\\""),
        '\n' => out.push_str("\\n"),
        '\t' => out.push_str("\\t"),
        '\r' => out.push_str("\\r"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        '\0' => out.push_str("\\0"),
        '\u{7}' => out.push_str("\\a"),
        '\u{b}' => out.push_str("\\v"),
        '\u{1b}' => out.push_str("\\e"),
        '\u{85}' => out.push_str("\\N"),
        '\u{2028}' => out.push_str("\\L"),
        '\u{2029}' => out.push_str("\\P"),
        c if forces_double(c) => out.push_str(&format!("\\x{:02x}", c as u32)),
        c => out.push(c),
    }
}

/// `doubleQuotedString` (`doubleQuotedMinMultiLineLength` 40): a value of
/// 40 or more characters (as JSON) writes its line feeds as line breaks
/// in the quotes; a key, a one-line place or a shorter value keeps `\n`.
fn double_quoted(text: &str, place: Place) -> String {
    let json_len = serde_json::to_string(text).map_or(0, |j| j.chars().count());
    let fold = !place.key && !place.one_line && json_len >= 40;
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::from("\"");
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // A space before an escaped line feed is escaped too, so folding
        // cannot eat it.
        if fold && c == ' ' && chars.get(i + 1) == Some(&'\n') {
            out.push_str("\\ ");
            i += 1;
            continue;
        }
        if fold && c == '\n' && i + 1 < chars.len() {
            out.push_str("\n\n");
            while chars.get(i + 1) == Some(&'\n') && i + 2 < chars.len() {
                out.push('\n');
                i += 1;
            }
            out.push_str(place.indent);
            if chars.get(i + 1) == Some(&' ') {
                out.push('\\');
            }
            i += 1;
            continue;
        }
        escape(c, &mut out);
        i += 1;
    }
    out.push('"');
    out
}

/// `blockString` for a literal block (no comment, no folding).
fn block_literal(value: &str, indent: &str) -> String {
    let ends_in_blank_line = {
        let after = value.rsplit('\n').next().unwrap_or("");
        !after.is_empty() && after.chars().all(|c| c == ' ' || c == '\t')
    };
    let place = Place {
        indent,
        flow: false,
        key: false,
        one_line: false,
    };
    if ends_in_blank_line || value.chars().all(char::is_whitespace) {
        return double_quoted(value, place);
    }
    let end_start = value.trim_end_matches(['\n', '\t', ' ']).len();
    let end = &value[end_start..];
    let chomp = match end.find('\n') {
        None => "-",
        Some(pos) if value == end || pos != end.len() - 1 => "+",
        Some(_) => "",
    };
    let mut body = value;
    let mut tail = String::new();
    if !end.is_empty() {
        body = &value[..end_start];
        let e = end.strip_suffix('\n').unwrap_or(end);
        // `end.replace(/\n+(?!\n|$)/g, '$&' + indent)`.
        let chars: Vec<char> = e.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '\n' {
                let mut j = i;
                while j < chars.len() && chars[j] == '\n' {
                    tail.push('\n');
                    j += 1;
                }
                if j < chars.len() {
                    tail.push_str(indent);
                }
                i = j;
            } else {
                tail.push(chars[i]);
                i += 1;
            }
        }
    }
    let mut start_with_space = false;
    let mut start_nl: Option<usize> = None;
    let mut start_end = 0;
    for (i, c) in body.char_indices() {
        match c {
            ' ' => start_with_space = true,
            '\n' => start_nl = Some(i),
            _ => {
                start_end = i;
                break;
            }
        }
        start_end = i + c.len_utf8();
    }
    let start_len = match start_nl {
        Some(nl) if nl < start_end => nl + 1,
        _ => 0,
    };
    let start = indent_after_breaks(&body[..start_len], indent);
    let rest = indent_after_breaks(&body[start_len..], indent);
    let header = format!(
        "{}{chomp}",
        if start_with_space {
            if indent.is_empty() {
                "1"
            } else {
                "2"
            }
        } else {
            ""
        }
    );
    format!("|{header}\n{indent}{start}{rest}{tail}")
}

/// `text.replace(/\n+/g, '$&' + indent)`.
fn indent_after_breaks(text: &str, indent: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek() != Some(&'\n') {
            out.push_str(indent);
        }
    }
    out
}

/// Bruno's `quoteYamlValue` (workspace.yml): always double quotes, with
/// `\\`, `\"`, `\n`, `\r`, `\t` and `\xNN` for every other control
/// character.
pub fn always_quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || (0x7f..=0x9f).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
