//! SDL that graphql-js `buildSchema` accepts but `graphql_parser` does not:
//! a description on the `schema` definition and `extend schema`. Both are
//! taken out (blanked, so line numbers stay) before the document is parsed.

/// What [`split`] found.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Extras {
    /// The SDL with the parts below blanked out.
    pub sdl: String,
    /// The `schema` definition's description.
    pub description: Option<String>,
    /// Operation types from `extend schema { query: Q ... }`, in order.
    pub operations: Vec<(String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token {
    Name,
    Str { block: bool },
    Punct(u8),
}

/// The top-level tokens of `sdl` (depth 0, outside braces), with their
/// byte ranges; string and comment contents are skipped as a whole.
fn top_tokens(sdl: &str) -> Vec<(Token, usize, usize)> {
    let b = sdl.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        match c {
            b'#' => {
                while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                continue;
            }
            b'"' => {
                let block = b[i..].starts_with(b"\"\"\"");
                if block {
                    i += 3;
                    while i < b.len() && !b[i..].starts_with(b"\"\"\"") {
                        i += if b[i] == b'\\' && b[i + 1..].starts_with(b"\"\"\"") {
                            4
                        } else {
                            1
                        };
                    }
                    i = (i + 3).min(b.len());
                } else {
                    i += 1;
                    while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                        i += if b[i] == b'\\' { 2 } else { 1 };
                    }
                    i = (i + 1).min(b.len());
                }
                if depth == 0 {
                    out.push((Token::Str { block }, start, i));
                }
                continue;
            }
            b'{' => {
                if depth == 0 {
                    out.push((Token::Punct(c), start, start + 1));
                }
                depth += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push((Token::Punct(c), start, start + 1));
                }
            }
            c if c == b'_' || c.is_ascii_alphabetic() => {
                while i < b.len() && (b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
                    i += 1;
                }
                if depth == 0 {
                    out.push((Token::Name, start, i));
                }
                continue;
            }
            b'@' | b'(' | b')' if depth == 0 => {
                out.push((Token::Punct(c), start, start + 1));
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// A string token's value: block strings dedented as graphql-js does,
/// plain strings with their escapes read.
fn string_value(raw: &str, block: bool) -> String {
    if block {
        let inner = &raw[3..raw.len().saturating_sub(3).max(3)];
        let inner = inner.replace("\\\"\"\"", "\"\"\"");
        let lines: Vec<&str> = inner.lines().collect();
        let indent = lines
            .iter()
            .skip(1)
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
            .min()
            .unwrap_or(0);
        let mut out: Vec<&str> = lines
            .iter()
            .enumerate()
            .map(|(n, l)| {
                if n == 0 {
                    l
                } else {
                    l.get(indent..).unwrap_or("")
                }
            })
            .collect();
        while out.first().is_some_and(|l| l.trim().is_empty()) {
            out.remove(0);
        }
        while out.last().is_some_and(|l| l.trim().is_empty()) {
            out.pop();
        }
        return out.join("\n");
    }
    let inner = raw
        .strip_prefix('"')
        .map(|r| r.strip_suffix('"').unwrap_or(r))
        .unwrap_or(raw);
    serde_json::from_str::<String>(&format!("\"{inner}\"")).unwrap_or_else(|_| inner.to_owned())
}

/// Find a described `schema` definition and `extend schema` blocks at the
/// top level of `sdl`.
pub fn split(sdl: &str) -> Extras {
    let tokens = top_tokens(sdl);
    let mut blank: Vec<(usize, usize)> = Vec::new();
    let mut extras = Extras::default();
    let text = |t: &(Token, usize, usize)| &sdl[t.1..t.2];
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        if token.0 != Token::Name || text(&token) != "schema" {
            i += 1;
            continue;
        }
        let before = i.checked_sub(1).map(|p| tokens[p]);
        match before {
            Some(prev @ (Token::Str { block }, ..)) => {
                extras.description = Some(string_value(text(&prev), block));
                blank.push((prev.1, prev.2));
            }
            Some(prev) if prev.0 == Token::Name && text(&prev) == "extend" => {
                // `extend schema @d(...) { query: Q }`: through its body,
                // else through its directives.
                let mut end = token.2;
                let mut j = i + 1;
                let mut parens = 0usize;
                while j < tokens.len() {
                    match tokens[j].0 {
                        Token::Punct(b'(') => parens += 1,
                        Token::Punct(b')') => parens = parens.saturating_sub(1),
                        _ if parens > 0 => {}
                        Token::Punct(b'@') => {}
                        Token::Name if matches!(tokens[j - 1].0, Token::Punct(b'@')) => {}
                        _ => break,
                    }
                    end = tokens[j].2;
                    j += 1;
                }
                if j < tokens.len() && tokens[j].0 == Token::Punct(b'{') {
                    let open = tokens[j].2;
                    let close = tokens
                        .get(j + 1)
                        .filter(|t| t.0 == Token::Punct(b'}'))
                        .map_or(sdl.len(), |t| t.1);
                    let body = &sdl[open..close];
                    let words: Vec<&str> = body
                        .split(|c: char| c.is_whitespace() || c == ':' || c == ',')
                        .filter(|w| !w.is_empty())
                        .collect();
                    for pair in words.chunks(2) {
                        if let [op, ty] = pair {
                            extras.operations.push(((*op).to_owned(), (*ty).to_owned()));
                        }
                    }
                    end = (close + 1).min(sdl.len());
                    i = j + 1;
                }
                blank.push((prev.1, end));
            }
            _ => {}
        }
        i += 1;
    }
    let mut out = sdl.to_owned().into_bytes();
    for (start, end) in blank {
        for byte in &mut out[start..end] {
            if *byte != b'\n' && *byte != b'\r' {
                *byte = b' ';
            }
        }
    }
    // Ranges start and end at ASCII token bounds, so every byte of a
    // multi-byte character inside one is blanked and the text stays UTF-8.
    extras.sdl = String::from_utf8(out).unwrap_or_else(|_| sdl.to_owned());
    extras
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_description_and_extension_are_taken_out() {
        let sdl = "\"\"\"\n  The schema\n  界\n\"\"\"\nschema { query: Query }\ntype Query { schema: Int }\nextend schema @a(b: 1) { mutation: M, subscription: S }\n# extend schema { query: X }\ntype M { b: String }";
        let extras = split(sdl);
        assert_eq!(extras.description.as_deref(), Some("The schema\n界"));
        assert_eq!(
            extras.operations,
            [
                ("mutation".to_owned(), "M".to_owned()),
                ("subscription".to_owned(), "S".to_owned())
            ]
        );
        assert_eq!(extras.sdl.lines().count(), sdl.lines().count());
        assert!(!extras.sdl.contains("extend") || extras.sdl.contains("# extend"));
        assert!(extras.sdl.contains("schema { query: Query }"));
        assert!(!extras.sdl.contains("The schema"));
        assert_eq!(
            split("\"plain \\u754c\" schema { query: Q }")
                .description
                .as_deref(),
            Some("plain 界")
        );
        // Garbage does not panic.
        for text in [
            "\"\"\"",
            "extend schema",
            "extend schema {",
            "\"",
            "schema",
            "\"x\" schema",
        ] {
            let _ = split(text);
        }
    }
}
