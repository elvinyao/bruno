//! A line tokenizer for the read-only response viewer. Each visible line
//! is coloured on its own, so a scroll through a large body stays cheap;
//! a construct that spans lines (a block comment) is coloured per line.
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Json,
    Xml,
    JavaScript,
    /// A GraphQL query (codemirror-graphql's mode).
    GraphQl,
    Plain,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Plain,
    Key,
    Str,
    Number,
    Atom,
    Punct,
    Tag,
    Attr,
    Comment,
}

pub type Span = (Range<usize>, Tok);

fn string_end(line: &str, start: usize, quote: char) -> usize {
    let mut escaped = false;
    for (i, c) in line[start + 1..].char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return start + 1 + i + c.len_utf8();
        }
    }
    line.len()
}

fn word_end(line: &str, start: usize, part: impl Fn(char) -> bool) -> usize {
    line[start..]
        .char_indices()
        .find(|(_, c)| !part(*c))
        .map_or(line.len(), |(i, _)| start + i)
}

fn number_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-')
}

fn json(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let c = line[i..].chars().next().unwrap();
        let end;
        let tok = match c {
            '"' => {
                end = string_end(line, i, '"');
                if line[end..].trim_start().starts_with(':') {
                    Tok::Key
                } else {
                    Tok::Str
                }
            }
            '-' | '0'..='9' => {
                end = word_end(line, i + 1, number_char);
                Tok::Number
            }
            'a'..='z' | 'A'..='Z' => {
                end = word_end(line, i, |c| c.is_ascii_alphanumeric());
                Tok::Atom
            }
            '{' | '}' | '[' | ']' | ':' | ',' => {
                end = i + 1;
                Tok::Punct
            }
            _ => {
                end = i + c.len_utf8();
                Tok::Plain
            }
        };
        out.push((i..end, tok));
        i = end;
    }
    out
}

fn xml(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_tag = false;
    while i < line.len() {
        let rest = &line[i..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(line.len(), |e| i + e + 3);
            out.push((i..end, Tok::Comment));
            i = end;
            continue;
        }
        if !in_tag {
            if rest.starts_with('<') {
                let skip = if line[i + 1..].starts_with(['/', '?', '!']) {
                    2
                } else {
                    1
                };
                let name = word_end(line, i + skip, |c| {
                    !c.is_whitespace() && !matches!(c, '>' | '/')
                });
                out.push((i..name, Tok::Tag));
                i = name;
                in_tag = true;
            } else {
                let end = rest.find('<').map_or(line.len(), |e| i + e);
                out.push((i..end, Tok::Plain));
                i = end;
            }
            continue;
        }
        let c = rest.chars().next().unwrap();
        let (end, tok) = match c {
            '"' | '\'' => (string_end(line, i, c), Tok::Str),
            '>' => {
                in_tag = false;
                (i + 1, Tok::Tag)
            }
            '/' | '?' if rest[1..].starts_with('>') => {
                in_tag = false;
                (i + 2, Tok::Tag)
            }
            '=' => (i + 1, Tok::Punct),
            c if c.is_whitespace() => (i + c.len_utf8(), Tok::Plain),
            _ => (
                word_end(line, i, |c| {
                    !c.is_whitespace() && !matches!(c, '=' | '>' | '/')
                })
                .max(i + c.len_utf8()),
                Tok::Attr,
            ),
        };
        out.push((i..end, tok));
        i = end;
    }
    out
}

const KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "yield",
];

fn javascript(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap();
        let (end, tok) = if rest.starts_with("//") {
            (line.len(), Tok::Comment)
        } else if let Some(body) = rest.strip_prefix("/*") {
            (
                body.find("*/").map_or(line.len(), |e| i + e + 4),
                Tok::Comment,
            )
        } else {
            match c {
                '"' | '\'' | '`' => (string_end(line, i, c), Tok::Str),
                '0'..='9' => (word_end(line, i, number_char), Tok::Number),
                c if c.is_alphabetic() || c == '_' || c == '$' => {
                    let end = word_end(line, i, |c| c.is_alphanumeric() || c == '_' || c == '$');
                    let word = &line[i..end];
                    let tok = if KEYWORDS.contains(&word) {
                        Tok::Tag
                    } else if matches!(word, "true" | "false" | "null" | "undefined") {
                        Tok::Atom
                    } else if line[end..].trim_start().starts_with(':') {
                        Tok::Key
                    } else {
                        Tok::Plain
                    };
                    (end, tok)
                }
                '{' | '}' | '[' | ']' | '(' | ')' | ';' | ',' => (i + 1, Tok::Punct),
                _ => (i + c.len_utf8(), Tok::Plain),
            }
        };
        out.push((i..end, tok));
        i = end;
    }
    out
}

const GRAPHQL_KEYWORDS: [&str; 6] = [
    "query",
    "mutation",
    "subscription",
    "fragment",
    "on",
    "extend",
];

/// GraphQL: keywords, `$variables`, `@directives`, names before `:`
/// (arguments, aliases, input fields), field names, strings, numbers and
/// `#` comments.
fn graphql(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap();
        let (end, tok) = match c {
            '#' => (line.len(), Tok::Comment),
            '"' => {
                if let Some(block) = rest.strip_prefix("\"\"\"") {
                    (
                        block.find("\"\"\"").map_or(line.len(), |e| i + 3 + e + 3),
                        Tok::Str,
                    )
                } else {
                    (string_end(line, i, '"'), Tok::Str)
                }
            }
            '-' | '0'..='9' => (word_end(line, i, number_char), Tok::Number),
            '$' | '@' => {
                let end = word_end(line, i + 1, |c| c.is_alphanumeric() || c == '_');
                (end, if c == '$' { Tok::Atom } else { Tok::Attr })
            }
            c if c.is_alphabetic() || c == '_' => {
                let end = word_end(line, i, |c| c.is_alphanumeric() || c == '_');
                let word = &line[i..end];
                let tok = if GRAPHQL_KEYWORDS.contains(&word) {
                    Tok::Tag
                } else if matches!(word, "true" | "false" | "null") {
                    Tok::Atom
                } else if line[end..].trim_start().starts_with(':') {
                    Tok::Attr
                } else {
                    Tok::Key
                };
                (end, tok)
            }
            '{' | '}' | '[' | ']' | '(' | ')' | ':' | '!' | '=' | '|' | '&' => (i + 1, Tok::Punct),
            '.' if rest.starts_with("...") => (i + 3, Tok::Punct),
            _ => (i + c.len_utf8(), Tok::Plain),
        };
        out.push((i..end.max(i + c.len_utf8()), tok));
        i = end.max(i + c.len_utf8());
    }
    out
}

/// The coloured spans of one line, covering it from start to end.
pub fn spans(line: &str, lang: Lang) -> Vec<Span> {
    let spans = match lang {
        Lang::Json => json(line),
        Lang::Xml => xml(line),
        Lang::JavaScript => javascript(line),
        Lang::GraphQl => graphql(line),
        Lang::Plain => vec![(0..line.len(), Tok::Plain)],
    };
    // Adjacent spans of one kind draw as one section.
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for (range, tok) in spans {
        match merged.last_mut() {
            Some((last, kind)) if *kind == tok && last.end == range.start => last.end = range.end,
            _ => merged.push((range, tok)),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str, lang: Lang) -> Vec<(&str, Tok)> {
        spans(line, lang)
            .into_iter()
            .filter(|(r, t)| *t != Tok::Plain || !line[r.clone()].trim().is_empty())
            .map(|(r, t)| (&line[r], t))
            .collect()
    }

    #[test]
    fn json_keys_values_and_punctuation() {
        assert_eq!(
            kinds(
                r#"  "na\"me": "Br:uno", "n": -1.5e3, "ok": true"#,
                Lang::Json
            ),
            vec![
                (r#""na\"me""#, Tok::Key),
                (":", Tok::Punct),
                (r#""Br:uno""#, Tok::Str),
                (",", Tok::Punct),
                (r#""n""#, Tok::Key),
                (":", Tok::Punct),
                ("-1.5e3", Tok::Number),
                (",", Tok::Punct),
                (r#""ok""#, Tok::Key),
                (":", Tok::Punct),
                ("true", Tok::Atom),
            ]
        );
        let line = "\"文字\": null";
        let covered: usize = spans(line, Lang::Json).iter().map(|(r, _)| r.len()).sum();
        assert_eq!(covered, line.len());
    }

    #[test]
    fn xml_tags_attributes_and_comments() {
        assert_eq!(
            kinds(r#"<a href="x" data-y='z'>text</a> <!-- c -->"#, Lang::Xml),
            vec![
                ("<a", Tok::Tag),
                ("href", Tok::Attr),
                ("=", Tok::Punct),
                ("\"x\"", Tok::Str),
                ("data-y", Tok::Attr),
                ("=", Tok::Punct),
                ("'z'", Tok::Str),
                (">", Tok::Tag),
                ("text", Tok::Plain),
                ("</a>", Tok::Tag),
                ("<!-- c -->", Tok::Comment),
            ]
        );
        assert_eq!(kinds("<br/>", Lang::Xml), vec![("<br/>", Tok::Tag)]);
        assert_eq!(kinds("<?xml v='1'?>", Lang::Xml)[0], ("<?xml", Tok::Tag));
    }

    #[test]
    fn javascript_keywords_strings_and_comments() {
        assert_eq!(
            kinds("const a = 'x'; // note", Lang::JavaScript),
            vec![
                ("const", Tok::Tag),
                (" a = ", Tok::Plain),
                ("'x'", Tok::Str),
                (";", Tok::Punct),
                ("// note", Tok::Comment),
            ]
        );
        assert_eq!(spans("plain", Lang::Plain), vec![(0..5, Tok::Plain)]);
    }
}
