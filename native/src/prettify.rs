//! Prettify for request bodies and messages, like Bruno's
//! `prettifyJsonString`: two-space JSON that keeps `{{variable}}`
//! placeholders, number lexemes and key order exactly as typed.

/// A `{{…}}` placeholder outside a string starting at `i`: its end.
fn placeholder(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes.get(i..i + 2) != Some(b"{{") {
        return None;
    }
    let close = bytes[i + 2..].windows(2).position(|w| w == b"}}")?;
    Some(i + 2 + close + 2)
}

/// The end of the string starting at the quote at `i`.
fn string_end(bytes: &[u8], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// Check the text is JSON once each placeholder outside a string stands
/// for a value.
fn valid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut probe = String::with_capacity(text.len());
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let Some(end) = string_end(bytes, i) else {
                return false;
            };
            i = end;
        } else if let Some(end) = placeholder(bytes, i) {
            probe.push_str(&text[last..i]);
            probe.push('0');
            i = end;
            last = end;
        } else {
            i += 1;
        }
    }
    probe.push_str(&text[last..]);
    serde_json::from_str::<serde::de::IgnoredAny>(&probe).is_ok()
}

/// Nesting past this is left as typed: its indentation alone would grow
/// with the square of the depth.
const MAX_DEPTH: usize = 512;
/// Output past this is not produced.
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

/// Two-space JSON, or `None` when the text is not JSON (or nests deeper
/// than 512 levels, or would exceed 64 MiB).
pub fn json(text: &str) -> Option<String> {
    if !valid(text) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    let next_solid = |from: usize| {
        bytes[from..]
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .map(|p| bytes[from + p])
    };
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let end = string_end(bytes, i)?;
            out.push_str(&text[i..end]);
            i = end;
            continue;
        }
        if let Some(end) = placeholder(bytes, i) {
            out.push_str(&text[i..end]);
            i = end;
            continue;
        }
        match b {
            b'{' | b'[' => {
                let close = if b == b'{' { b'}' } else { b']' };
                out.push(b as char);
                if next_solid(i + 1) == Some(close) {
                    // Keep an empty container on one line.
                    let skip = bytes[i + 1..].iter().position(|&c| c == close)?;
                    out.push(close as char);
                    i += skip + 2;
                    continue;
                }
                depth += 1;
                if depth > MAX_DEPTH || out.len() > MAX_OUTPUT {
                    return None;
                }
                newline(&mut out, depth);
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(b as char);
            }
            b',' => {
                out.push(',');
                newline(&mut out, depth);
                if out.len() > MAX_OUTPUT {
                    return None;
                }
            }
            b':' => out.push_str(": "),
            c if c.is_ascii_whitespace() => {}
            _ => {
                // A literal or number: copy up to the next delimiter.
                let end = bytes[i..]
                    .iter()
                    .position(|c| {
                        matches!(c, b',' | b'}' | b']' | b':' | b'"') || c.is_ascii_whitespace()
                    })
                    .map_or(bytes.len(), |p| i + p);
                let end = end.max(i + 1);
                // Never split a multi-byte character.
                let mut end = end;
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                out.push_str(&text[i..end]);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    Some(out)
}

/// The end of the comment starting at `i` (`//` to the line end, or
/// `/* … */`), if one starts there.
fn comment_end(bytes: &[u8], i: usize) -> Option<usize> {
    match bytes.get(i..i + 2)? {
        b"//" => Some(
            bytes[i..]
                .iter()
                .position(|&c| c == b'\n' || c == b'\r')
                .map_or(bytes.len(), |p| i + p),
        ),
        b"/*" => bytes[i + 2..]
            .windows(2)
            .position(|w| w == b"*/")
            .map(|p| i + 2 + p + 2),
        _ => None,
    }
}

/// Two-space JSON with comments (JSONC), as Bruno's `prettifyJsonString`
/// lays it out through jsonc-parser: a comment on the same line as the
/// token before it stays there, one on its own line keeps its own line.
/// Plain JSON goes through [`json`]; `None` when the text is not JSON once
/// its comments are left out.
pub fn jsonc(text: &str) -> Option<String> {
    if let Some(pretty) = json(text) {
        return Some(pretty);
    }
    let bytes = text.as_bytes();
    // The text with its comments blanked must be JSON.
    let mut blanked = String::with_capacity(text.len());
    let mut found = false;
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = string_end(bytes, i)?;
        } else if let Some(end) = comment_end(bytes, i) {
            blanked.push_str(&text[last..i]);
            blanked.push(' ');
            found = true;
            i = end;
            last = end;
        } else {
            i += 1;
        }
    }
    blanked.push_str(&text[last..]);
    if !found || !valid(&blanked) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    // A line break is due before the next token.
    let mut pending = false;
    // The last container opened holds nothing yet.
    let mut opened = false;
    // A line break in the source since the last token.
    let mut source_break = false;
    let newline = |out: &mut String, depth: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' || b == b'\r' {
            source_break = true;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if let Some(end) = comment_end(bytes, i) {
            let comment = text[i..end].trim_end();
            if source_break || out.is_empty() {
                if !out.is_empty() {
                    newline(&mut out, depth);
                }
            } else {
                out.push(' ');
            }
            out.push_str(comment);
            pending = true;
            source_break = false;
            i = end;
            continue;
        }
        let closing = matches!(b, b'}' | b']');
        if closing {
            depth = depth.saturating_sub(1);
            if !opened || pending {
                newline(&mut out, depth);
            }
        } else if pending && b != b',' && b != b':' {
            newline(&mut out, depth);
        }
        pending = false;
        opened = false;
        source_break = false;
        match b {
            b'"' => {
                let end = string_end(bytes, i)?;
                out.push_str(&text[i..end]);
                i = end;
                continue;
            }
            b'{' | b'[' if placeholder(bytes, i).is_none() || b == b'[' => {
                out.push(b as char);
                depth += 1;
                if depth > MAX_DEPTH || out.len() > MAX_OUTPUT {
                    return None;
                }
                pending = true;
                opened = true;
                // An empty container stays on one line.
                let close = if b == b'{' { b'}' } else { b']' };
                let next = bytes[i + 1..]
                    .iter()
                    .position(|c| !c.is_ascii_whitespace())
                    .map(|p| i + 1 + p);
                if next.is_some_and(|n| bytes[n] == close) {
                    pending = false;
                }
            }
            b'}' | b']' => out.push(b as char),
            b',' => {
                out.push(',');
                pending = true;
            }
            b':' => out.push_str(": "),
            _ => {
                if let Some(end) = placeholder(bytes, i) {
                    out.push_str(&text[i..end]);
                    i = end;
                    continue;
                }
                let end = bytes[i..]
                    .iter()
                    .position(|c| {
                        matches!(c, b',' | b'}' | b']' | b':' | b'"' | b'/')
                            || c.is_ascii_whitespace()
                    })
                    .map_or(bytes.len(), |p| i + p)
                    .max(i + 1);
                let mut end = end;
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                out.push_str(&text[i..end]);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    Some(out)
}

/// XML as Bruno's `xml-formatter` lays it out, or `None` when it is not XML.
pub fn xml(text: &str) -> Option<String> {
    crate::response::xml::format(text, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_keeps_variables_numbers_and_order() {
        let text = r#"{"b":1.50,"a":[1,{"x":{{id}}}],"e":{},"s":"a, {b}: \"c\"","n":[ ]}"#;
        assert_eq!(
            json(text).unwrap(),
            "{\n  \"b\": 1.50,\n  \"a\": [\n    1,\n    {\n      \"x\": {{id}}\n    }\n  ],\n  \"e\": {},\n  \"s\": \"a, {b}: \\\"c\\\"\",\n  \"n\": []\n}"
        );
        let pretty = json(text).unwrap();
        assert_eq!(json(&pretty).unwrap(), pretty, "idempotent");
    }

    #[test]
    fn json_rejects_invalid_and_handles_unicode() {
        assert!(json("{\"a\":}").is_none());
        assert!(json("{\"a\":1").is_none());
        assert!(json("not json").is_none());
        assert_eq!(json("\"界\"").unwrap(), "\"界\"");
        assert_eq!(json("{\"界\":\"🙂\"}").unwrap(), "{\n  \"界\": \"🙂\"\n}");
        assert_eq!(
            json("12345678901234567890123").unwrap(),
            "12345678901234567890123"
        );
    }

    #[test]
    fn jsonc_keeps_comments_where_they_were() {
        assert_eq!(
            jsonc("{\"a\":1, // count\n\"b\":[2]}").unwrap(),
            "{\n  \"a\": 1, // count\n  \"b\": [\n    2\n  ]\n}"
        );
        assert_eq!(
            jsonc("// head\n{ /* in */ \"a\": {{v}},\n  // own\n  \"e\": [], \"o\": {} }").unwrap(),
            "// head\n{ /* in */\n  \"a\": {{v}},\n  // own\n  \"e\": [],\n  \"o\": {}\n}"
        );
        // Plain JSON is the same as json(); broken JSON stays None.
        assert_eq!(jsonc("[1,2]"), json("[1,2]"));
        assert!(jsonc("{\"a\": // c\n}").is_none());
        assert!(jsonc("{\"a\": 1 /* open").is_none());
        let pretty = jsonc("{\"a\":1, // count\n\"b\":[2]}").unwrap();
        assert_eq!(jsonc(&pretty).unwrap(), pretty, "idempotent");
    }

    #[test]
    fn deep_json_formats_without_recursion() {
        let text = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        // Too deep to lay out: no panic, no output.
        assert!(json(&text).is_none());
        let ok = format!("{}{}", "[".repeat(300), "]".repeat(300));
        assert!(json(&ok).is_some());
        let wide = format!("[{}1]", "1,".repeat(200_000));
        let start = std::time::Instant::now();
        assert_eq!(json(&wide).unwrap().lines().count(), 200_003);
        assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(5)));
    }
}
