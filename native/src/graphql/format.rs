//! Prettify for GraphQL documents in the layout prettier gives them:
//! two-space selection sets, one field a line, arguments inline, and
//! comments kept where they were.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Frame {
    Selection,
    Paren,
    /// Arguments printed one a line, as prettier does when a comment or a
    /// blank line sits between them.
    Args,
    Bracket,
    Object,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok<'a> {
    Punct(&'a str),
    Name(&'a str),
    /// Numbers and strings.
    Value(&'a str),
    /// A comment and whether it started its own line.
    Comment(&'a str, bool),
}

/// The document's tokens, and for each whether a blank line came before
/// it in the source.
fn tokens(src: &str) -> Option<(Vec<Tok<'_>>, Vec<bool>)> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut blank = Vec::new();
    let mut newlines = 0usize;
    let mut i = 0;
    let mut line_start = true;
    while i < bytes.len() {
        let b = bytes[i];
        if !matches!(b, b'\n' | b'\r' | b' ' | b'\t' | b',') && !src[i..].starts_with('\u{feff}') {
            blank.resize(out.len(), false);
            blank.push(newlines >= 2);
            newlines = 0;
        }
        match b {
            b'\n' => {
                newlines += 1;
                line_start = true;
                i += 1;
            }
            b'\r' => {
                if bytes.get(i + 1) != Some(&b'\n') {
                    newlines += 1;
                }
                line_start = true;
                i += 1;
            }
            b' ' | b'\t' | b',' => i += 1,
            0xEF if src[i..].starts_with('\u{feff}') => i += 3,
            b'#' => {
                let end = src[i..].find(['\n', '\r']).map_or(src.len(), |p| i + p);
                out.push(Tok::Comment(src[i..end].trim_end(), line_start));
                i = end;
            }
            b'"' => {
                let end = if src[i..].starts_with("\"\"\"") {
                    let mut j = i + 3;
                    loop {
                        let rel = src[j..].find("\"\"\"")?;
                        let at = j + rel;
                        if src[..at].ends_with('\\') {
                            j = at + 3;
                            continue;
                        }
                        break at + 3;
                    }
                } else {
                    let mut j = i + 1;
                    loop {
                        match *bytes.get(j)? {
                            b'\\' => j += 2,
                            b'"' => break j + 1,
                            b'\n' => return None,
                            _ => j += 1,
                        }
                    }
                };
                out.push(Tok::Value(&src[i..end]));
                line_start = false;
                i = end;
            }
            b'.' if src[i..].starts_with("...") => {
                out.push(Tok::Punct("..."));
                line_start = false;
                i += 3;
            }
            b'!' | b'$' | b'&' | b'(' | b')' | b':' | b'=' | b'@' | b'[' | b']' | b'{' | b'|'
            | b'}' => {
                out.push(Tok::Punct(&src[i..i + 1]));
                line_start = false;
                i += 1;
            }
            b'_' | b'a'..=b'z' | b'A'..=b'Z' => {
                let end = bytes[i..]
                    .iter()
                    .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
                    .map_or(bytes.len(), |p| i + p);
                out.push(Tok::Name(&src[i..end]));
                line_start = false;
                i = end;
            }
            b'-' | b'0'..=b'9' => {
                let end = bytes[i + 1..]
                    .iter()
                    .position(|c| !(c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-')))
                    .map_or(bytes.len(), |p| i + 1 + p);
                out.push(Tok::Value(&src[i..end]));
                line_start = false;
                i = end;
            }
            _ => return None,
        }
    }
    blank.truncate(out.len());
    Some((out, blank))
}

/// Where a token's text starts in `src` (every token borrows from it).
fn offset(src: &str, text: &str) -> usize {
    text.as_ptr() as usize - src.as_ptr() as usize
}

fn text<'a>(tok: &Tok<'a>) -> &'a str {
    match *tok {
        Tok::Punct(t) | Tok::Name(t) | Tok::Value(t) | Tok::Comment(t, _) => t,
    }
}

/// Whether two documents hold the same tokens and comments in the same
/// order: only their layout differs.
pub fn same_tokens(a: &str, b: &str) -> bool {
    fn strip<'a>(tok: &Tok<'a>) -> Tok<'a> {
        match *tok {
            Tok::Comment(text, _) => Tok::Comment(text, false),
            other => other,
        }
    }
    match (tokens(a), tokens(b)) {
        (Some((a, _)), Some((b, _))) => {
            a.len() == b.len() && a.iter().map(strip).eq(b.iter().map(strip))
        }
        _ => false,
    }
}

/// Whether the document parses as GraphQL. Directives on variable
/// definitions (`$a: Int @d`), which graphql-js reads and graphql_parser
/// does not, are blanked out first.
pub fn valid(src: &str) -> bool {
    if graphql_parser::parse_query::<String>(src).is_ok() {
        return true;
    }
    let Some((toks, _)) = tokens(src) else {
        return false;
    };
    let mut cut: Vec<(usize, usize)> = Vec::new();
    let mut braces = 0usize;
    let mut parens = 0usize;
    let mut i = 0;
    while i < toks.len() {
        match toks[i] {
            Tok::Punct("{") => braces += 1,
            Tok::Punct("}") => braces = braces.saturating_sub(1),
            Tok::Punct("(") => parens += 1,
            Tok::Punct(")") => parens = parens.saturating_sub(1),
            Tok::Punct("@") if braces == 0 && parens == 1 => {
                // `@name` and its arguments, if any.
                let start = offset(src, text(&toks[i]));
                let mut end = start + 1;
                if let Some(name @ Tok::Name(_)) = toks.get(i + 1) {
                    end = offset(src, text(name)) + text(name).len();
                    i += 1;
                    if toks.get(i + 1) == Some(&Tok::Punct("(")) {
                        let mut depth = 0;
                        for (j, tok) in toks.iter().enumerate().skip(i + 1) {
                            match tok {
                                Tok::Punct("(") => depth += 1,
                                Tok::Punct(")") => depth -= 1,
                                _ => {}
                            }
                            if depth == 0 {
                                end = offset(src, text(tok)) + 1;
                                i = j;
                                break;
                            }
                        }
                    }
                }
                cut.push((start, end));
            }
            _ => {}
        }
        i += 1;
    }
    if cut.is_empty() {
        return false;
    }
    let mut text = src.to_owned();
    for (start, end) in cut.into_iter().rev() {
        text.replace_range(start..end, &" ".repeat(end - start));
    }
    graphql_parser::parse_query::<String>(&text).is_ok()
}

struct Writer {
    out: String,
    stack: Vec<Frame>,
    /// A newline is due before the next token.
    break_line: bool,
    /// A blank line is due before the next token (between definitions).
    blank_line: bool,
    /// A space is due before the next token.
    space: bool,
}

impl Writer {
    fn depth(&self) -> usize {
        self.stack
            .iter()
            .filter(|f| matches!(f, Frame::Selection | Frame::Args))
            .count()
    }

    fn top(&self) -> Option<Frame> {
        self.stack.last().copied()
    }

    fn newline(&mut self) {
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        for _ in 0..self.depth() {
            self.out.push_str("  ");
        }
    }

    fn put(&mut self, text: &str) {
        if self.blank_line && !self.out.is_empty() {
            while self.out.ends_with(' ') {
                self.out.pop();
            }
            self.out.push('\n');
            self.newline();
        } else if self.break_line {
            self.newline();
        } else if self.space && !self.out.is_empty() {
            self.out.push(' ');
        }
        self.blank_line = false;
        self.break_line = false;
        self.space = false;
        self.out.push_str(text);
    }
}

/// Whether the parenthesised group opening at `open` holds a comment or a
/// blank line, so prettier puts its items one a line.
fn breaks(tokens: &[Tok<'_>], blank: &[bool], open: usize) -> bool {
    let mut depth = 0usize;
    for (i, tok) in tokens.iter().enumerate().skip(open) {
        match tok {
            Tok::Punct("(") => depth += 1,
            Tok::Punct(")") => {
                depth -= 1;
                if depth == 0 {
                    return false;
                }
            }
            Tok::Comment(..) => return true,
            _ if i > open + 1 && blank[i] => return true,
            _ => {}
        }
    }
    false
}

/// The document prettified, or `None` when it cannot be tokenized or its
/// brackets do not balance.
pub fn prettify(src: &str) -> Option<String> {
    let (tokens, blank) = tokens(src)?;
    let mut w = Writer {
        out: String::with_capacity(src.len() + src.len() / 4),
        stack: Vec::new(),
        break_line: false,
        blank_line: false,
        space: false,
    };
    let mut prev: Option<Tok<'_>> = None;
    let mut prev2: Option<Tok<'_>> = None;
    // A top-level definition just closed: the next one starts a line.
    let mut def_ended = false;
    for (index, &tok) in tokens.iter().enumerate() {
        // Deeper nesting is not laid out: its indentation alone would
        // grow with the square of the depth.
        if w.stack.len() > 256 {
            return None;
        }
        let next = tokens.get(index + 1).copied();
        let in_selection = w.top() == Some(Frame::Selection);
        // Prettier keeps one blank line where the source had any, between
        // top-level definitions and comments, selections and arguments,
        // but not right after an opening brace.
        let keeps_blank =
            blank[index] && !w.out.is_empty() && !matches!(prev, Some(Tok::Punct("{" | "(")));
        if w.stack.is_empty() {
            let own_comment = matches!(tok, Tok::Comment(_, true));
            if own_comment || def_ended || w.break_line {
                w.break_line = !w.out.is_empty();
                w.blank_line = keeps_blank;
            }
        }
        match tok {
            Tok::Comment(text, own_line) => {
                if own_line {
                    w.break_line = !w.out.is_empty();
                    if !w.stack.is_empty() {
                        w.blank_line = keeps_blank;
                    }
                } else {
                    w.space = true;
                    w.break_line = false;
                    w.blank_line = false;
                }
                w.put(text);
                w.break_line = true;
            }
            Tok::Punct("{") => {
                let value = matches!(
                    w.top(),
                    Some(Frame::Paren | Frame::Args | Frame::Bracket | Frame::Object)
                );
                if value {
                    w.put("{");
                    w.space = next != Some(Tok::Punct("}"));
                    w.stack.push(Frame::Object);
                } else {
                    w.space = !w.out.is_empty() && !w.break_line;
                    w.put("{");
                    w.stack.push(Frame::Selection);
                    w.break_line = next != Some(Tok::Punct("}"));
                }
            }
            Tok::Punct("}") => match w.stack.pop()? {
                Frame::Object => {
                    if prev != Some(Tok::Punct("{")) {
                        w.space = true;
                    }
                    w.put("}");
                }
                Frame::Selection => {
                    w.break_line = prev != Some(Tok::Punct("{"));
                    w.blank_line = false;
                    w.put("}");
                    if w.stack.is_empty() {
                        def_ended = true;
                    }
                }
                _ => return None,
            },
            Tok::Punct("(") => {
                // `query ($v: Int)`: an anonymous operation keeps a space.
                w.space = w.stack.is_empty()
                    && matches!(prev, Some(Tok::Name("query" | "mutation" | "subscription")))
                    && prev2.is_none_or(|t| t == Tok::Punct("}"));
                w.put("(");
                if breaks(&tokens, &blank, index) {
                    w.stack.push(Frame::Args);
                    w.break_line = true;
                } else {
                    w.stack.push(Frame::Paren);
                }
            }
            Tok::Punct(")") => {
                match w.stack.pop()? {
                    Frame::Paren => {}
                    Frame::Args => {
                        w.break_line = true;
                        w.blank_line = false;
                    }
                    _ => return None,
                }
                w.put(")");
            }
            Tok::Punct("[") => {
                w.space = w.space || matches!(prev, Some(Tok::Punct(":" | "=")));
                w.put("[");
                w.stack.push(Frame::Bracket);
            }
            Tok::Punct("]") => {
                if w.stack.pop()? != Frame::Bracket {
                    return None;
                }
                w.put("]");
            }
            Tok::Punct(":") => {
                w.put(":");
                w.space = true;
            }
            Tok::Punct("=") => {
                w.space = true;
                w.put("=");
                w.space = true;
            }
            Tok::Punct("!") => w.put("!"),
            Tok::Punct("...") => {
                if in_selection {
                    w.break_line = true;
                    w.blank_line = keeps_blank;
                }
                w.put("...");
            }
            Tok::Punct("@") => {
                w.space = true;
                w.put("@");
            }
            Tok::Punct("$") => {
                if w.top() == Some(Frame::Args) && w.break_line {
                    w.blank_line = keeps_blank;
                }
                w.space = w.space || separated(prev);
                w.put("$");
            }
            Tok::Punct(p) => {
                w.space = true;
                w.put(p);
                w.space = true;
            }
            Tok::Name(name) => {
                // `... on Type`: `on` there is a keyword; a field named
                // `on` is a selection of its own.
                let type_condition =
                    prev == Some(Tok::Name("on")) && prev2 == Some(Tok::Punct("..."));
                let starts_item = in_selection
                    && !matches!(prev, Some(Tok::Punct(":" | "..." | "@" | "$")))
                    && !type_condition;
                if starts_item {
                    w.break_line = true;
                    w.blank_line = keeps_blank;
                } else if prev == Some(Tok::Punct("...")) && name == "on" {
                    w.space = true;
                } else if !matches!(prev, Some(Tok::Punct("@" | "$" | "..."))) {
                    if w.top() == Some(Frame::Args) && w.break_line {
                        w.blank_line = keeps_blank;
                    } else {
                        w.space = w.space || separated(prev);
                    }
                }
                w.put(name);
            }
            Tok::Value(value) => {
                w.space = w.space || separated(prev);
                w.put(value);
            }
        }
        if w.stack.is_empty() && !matches!(tok, Tok::Comment(..) | Tok::Punct("}")) {
            def_ended = false;
        }
        // Commas between arguments and list items; arguments laid out one
        // a line take a line break instead.
        if matches!(
            w.top(),
            Some(Frame::Paren | Frame::Args | Frame::Bracket | Frame::Object)
        ) && ends_value(tok)
            && next.is_some_and(starts_value)
            && !matches!(next, Some(Tok::Punct(":" | "=" | "!" | "@")))
        {
            let keyed = matches!(next, Some(Tok::Name(_)) | Some(Tok::Punct("$")));
            if w.top() == Some(Frame::Args) && keyed {
                w.break_line = true;
            } else if keyed || w.top() == Some(Frame::Bracket) {
                w.put(",");
                w.space = true;
            }
        }
        if !matches!(tok, Tok::Comment(..)) {
            prev2 = prev;
            prev = Some(tok);
        }
    }
    if !w.stack.is_empty() {
        return None;
    }
    let mut out = w.out.trim_end().to_owned();
    out.push('\n');
    Some(out)
}

/// Bruno's `beautifyRequestBody`: empty input objects and empty selection
/// sets are filled in so the document parses, prettified, then put back
/// (`user {}` comes out as `user {` and `}` on two lines, as in Bruno).
/// `None` when the document does not parse or the layout would change
/// more than whitespace.
pub fn bruno(query: &str) -> Option<String> {
    const PLACEHOLDER: &str = "__bruno_placeholder__";
    static INPUT: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(:\s*)\{\s*\}").unwrap());
    static EMPTY: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\{\s*\}").unwrap());
    static LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(&format!(r"(?m)^\s*{PLACEHOLDER}\n")).unwrap()
    });
    static FILLED: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\{\s*__empty:\s*true\s*\}").unwrap());
    let sanitized = INPUT.replace_all(query, "${1}{ __empty: true }");
    let sanitized = EMPTY.replace_all(&sanitized, format!("{{ {PLACEHOLDER} }}").as_str());
    if !valid(&sanitized) {
        return None;
    }
    let pretty = prettify(&sanitized).filter(|pretty| same_tokens(&sanitized, pretty))?;
    let pretty = LINE.replace_all(&pretty, "");
    Some(FILLED.replace_all(&pretty, "{}").into_owned())
}

/// Whether a token after `prev` needs a space before it.
fn separated(prev: Option<Tok<'_>>) -> bool {
    !matches!(prev, None | Some(Tok::Punct("(" | "[" | "$" | "@" | "...")))
}

fn ends_value(tok: Tok<'_>) -> bool {
    matches!(
        tok,
        Tok::Name(_) | Tok::Value(_) | Tok::Punct("]" | "}" | "!" | ")")
    )
}

fn starts_value(tok: Tok<'_>) -> bool {
    matches!(
        tok,
        Tok::Name(_) | Tok::Value(_) | Tok::Punct("[" | "{" | "$")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_document(a: &str, b: &str) {
        let a = graphql_parser::parse_query::<String>(a)
            .unwrap()
            .to_string();
        let b = graphql_parser::parse_query::<String>(b)
            .unwrap()
            .to_string();
        assert_eq!(a, b);
    }

    #[test]
    fn lays_out_like_prettier() {
        let src = "query Q($id: ID!, $n: Int = 10) { user(id: $id, filter: {a: 1, b: [1,2]}) { name ...F friends(first: $n) @include(if: true) { edges { node { id } } } } }\nfragment F on User { email }";
        let pretty = prettify(src).unwrap();
        // Prettier 3.8 keeps the source's line breaks between definitions:
        // no blank line here, as the source has none.
        assert_eq!(
            pretty,
            "query Q($id: ID!, $n: Int = 10) {\n  user(id: $id, filter: { a: 1, b: [1, 2] }) {\n    name\n    ...F\n    friends(first: $n) @include(if: true) {\n      edges {\n        node {\n          id\n        }\n      }\n    }\n  }\n}\nfragment F on User {\n  email\n}\n"
        );
        same_document(src, &pretty);
        assert_eq!(prettify(&pretty).unwrap(), pretty, "idempotent");
    }

    #[test]
    fn keeps_comments_aliases_and_inline_fragments() {
        let src = "# top\n{\n  a: user { # trailing\n id }\n  ... on Admin { level }\n  # own line\n  b\n}";
        let pretty = prettify(src).unwrap();
        assert_eq!(
            pretty,
            "# top\n{\n  a: user { # trailing\n    id\n  }\n  ... on Admin {\n    level\n  }\n  # own line\n  b\n}\n"
        );
        same_document(src, &pretty);
    }

    #[test]
    fn rejects_unbalanced_and_handles_strings() {
        assert!(prettify("{ a ").is_none());
        assert!(prettify("{ a ) }").is_none());
        let src = "{ f(s: \"a, {b} # not a comment\", t: \"\"\"multi\nline\"\"\") }";
        let pretty = prettify(src).unwrap();
        assert!(pretty.contains("\"a, {b} # not a comment\""));
        same_document(src, &pretty);
        assert_eq!(prettify("{ 界 }"), None);
        let deep = format!("{}{}", "{ a ".repeat(50_000), "}".repeat(50_000));
        assert_eq!(prettify(&deep), None);
    }
}
