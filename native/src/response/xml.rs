//! A small XML reader for the response pane: the indented text of the XML
//! and HTML formats (as `xml-formatter` with `collapseContent`) and the
//! object model of Bruno's XML preview tree.
use serde_json::{Map, Value};

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Open {
        name: &'a str,
        raw: &'a str,
        closed: bool,
    },
    Close(&'a str),
    Text(&'a str),
    /// Comments, CDATA, declarations and processing instructions.
    Other(&'a str),
}

fn tokens(src: &str) -> Option<Vec<Token<'_>>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        if !rest.starts_with('<') {
            let end = rest.find('<').map_or(src.len(), |e| i + e);
            out.push(Token::Text(&src[i..end]));
            i = end;
            continue;
        }
        let end = if rest.starts_with("<!--") {
            i + rest.find("-->")? + 3
        } else if rest.starts_with("<![CDATA[") {
            i + rest.find("]]>")? + 3
        } else if rest.starts_with("<?") {
            i + rest.find("?>")? + 2
        } else {
            // A '>' inside a quoted attribute value does not end the tag.
            let mut quote = None;
            let mut found = None;
            for (j, c) in rest.char_indices().skip(1) {
                match (quote, c) {
                    (Some(q), c) if c == q => quote = None,
                    (Some(_), _) => {}
                    (None, '"' | '\'') => quote = Some(c),
                    (None, '>') => {
                        found = Some(i + j + 1);
                        break;
                    }
                    _ => {}
                }
            }
            found?
        };
        let raw = &src[i..end];
        let token = if raw.starts_with("<!") || raw.starts_with("<?") {
            Token::Other(raw)
        } else if let Some(name) = raw.strip_prefix("</") {
            Token::Close(name.trim_end_matches('>').trim())
        } else {
            let inner = raw[1..raw.len() - 1].trim_end();
            let closed = inner.ends_with('/');
            let name_end = inner
                .find(|c: char| c.is_whitespace() || c == '/')
                .unwrap_or(inner.len());
            let name = &inner[..name_end];
            if name.is_empty() {
                return None;
            }
            Token::Open { name, raw, closed }
        };
        out.push(token);
        i = end;
    }
    Some(out)
}

/// Elements may nest this deep in the preview tree; deeper documents show
/// the parse error, as JS's recursion ends in a caught RangeError.
pub const MAX_DEPTH: usize = 256;
/// The indented text stops here, as `indent_json` does; the editor then
/// shows the document as it came.
const MAX_FORMATTED: usize = 64 * 1024 * 1024;

/// Indent the document four spaces a level, one tag per line, keeping an
/// element whose content is only text on one line. `None` when the tags do
/// not nest, as `xml-formatter` throws, or the result would pass 64 MiB.
pub fn format(src: &str, html: bool) -> Option<String> {
    let tokens = tokens(src.trim())?;
    let mut out = String::with_capacity(src.len().min(MAX_FORMATTED) + src.len() / 4);
    let mut stack: Vec<&str> = Vec::new();
    let mut i = 0;
    let line = |out: &mut String, depth: usize, text: &str| {
        if !out.is_empty() {
            out.push('\n');
        }
        out.extend(std::iter::repeat_n("    ", depth));
        out.push_str(text);
    };
    let self_closing = |raw: &str| -> String {
        if html && !raw.ends_with(" />") {
            format!("{} />", raw[..raw.len() - 2].trim_end())
        } else {
            raw.to_owned()
        }
    };
    while i < tokens.len() {
        // Indentation grows with depth squared; give up past the cap.
        if out.len() + stack.len() * 4 > MAX_FORMATTED {
            return None;
        }
        match &tokens[i] {
            Token::Open { name, raw, closed } => {
                if *closed {
                    line(&mut out, stack.len(), &self_closing(raw));
                } else if let (Some(Token::Text(text)), Some(Token::Close(close))) =
                    (tokens.get(i + 1), tokens.get(i + 2))
                {
                    if close != name {
                        return None;
                    }
                    line(
                        &mut out,
                        stack.len(),
                        &format!("{raw}{}</{close}>", text.trim()),
                    );
                    i += 3;
                    continue;
                } else if let Some(Token::Close(close)) = tokens.get(i + 1) {
                    if close != name {
                        return None;
                    }
                    line(&mut out, stack.len(), &format!("{raw}</{close}>"));
                    i += 2;
                    continue;
                } else {
                    line(&mut out, stack.len(), raw);
                    stack.push(name);
                }
            }
            Token::Close(name) => {
                if stack.pop() != Some(*name) {
                    return None;
                }
                line(&mut out, stack.len(), &format!("</{name}>"));
            }
            Token::Text(text) => {
                let text = text.trim();
                if !text.is_empty() {
                    line(&mut out, stack.len(), text);
                }
            }
            Token::Other(raw) => line(&mut out, stack.len(), raw),
        }
        i += 1;
    }
    (stack.is_empty() && out.len() <= MAX_FORMATTED).then_some(out)
}

fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let ch = match entity {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn attributes(raw: &str, name: &str) -> Option<Vec<(String, String)>> {
    let mut rest = raw[1 + name.len()..raw.len() - 1].trim_end_matches('/');
    let mut out = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Some(out);
        }
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let value = rest[eq + 1..].trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let close = value[1..].find(quote)? + 1;
        if key.is_empty() || key.contains(char::is_whitespace) {
            return None;
        }
        out.push((key.to_owned(), decode(&value[1..close])));
        rest = &value[close + 1..];
    }
}

struct Element {
    name: String,
    attrs: Vec<(String, String)>,
    elements: Vec<Element>,
    text: Vec<String>,
}

/// The document element, or `None` when the text is not well-formed XML.
fn parse(src: &str) -> Option<Element> {
    let mut stack: Vec<Element> = Vec::new();
    let mut root = None;
    for token in tokens(src.trim())? {
        match token {
            Token::Open { name, raw, closed } => {
                if root.is_some() {
                    return None;
                }
                let element = Element {
                    name: name.to_owned(),
                    attrs: attributes(raw, name)?,
                    elements: Vec::new(),
                    text: Vec::new(),
                };
                if closed {
                    match stack.last_mut() {
                        Some(parent) => parent.elements.push(element),
                        None => root = Some(element),
                    }
                } else if stack.len() >= MAX_DEPTH {
                    return None;
                } else {
                    stack.push(element);
                }
            }
            Token::Close(name) => {
                let element = stack.pop().filter(|e| e.name == name)?;
                match stack.last_mut() {
                    Some(parent) => parent.elements.push(element),
                    None => root = Some(element),
                }
            }
            Token::Text(text) => match stack.last_mut() {
                Some(parent) if !text.trim().is_empty() => parent.text.push(decode(text.trim())),
                None if !text.trim().is_empty() => return None,
                _ => {}
            },
            // CDATA sections are neither elements nor text nodes to
            // `xmlToObject`, so their content is dropped like comments.
            Token::Other(_) => {}
        }
    }
    if stack.is_empty() {
        root
    } else {
        None
    }
}

/// Bruno's `xmlToObject`: attributes as `_name`, text-only elements as
/// strings, repeated children as arrays and empty elements as `null`.
fn object(element: &Element) -> Value {
    let mut result = Map::new();
    for (name, value) in &element.attrs {
        result.insert(format!("_{name}"), Value::String(value.clone()));
    }
    if element.elements.is_empty() && !element.text.is_empty() {
        let text = element.text.join(" ");
        if result.is_empty() {
            return if text.is_empty() {
                Value::Null
            } else {
                Value::String(text)
            };
        }
        result.insert("_text".into(), Value::String(text));
        return Value::Object(result);
    }
    // JS counts siblings whose lower-cased name equals this child's name,
    // and only reads the count for an empty child: count once per parent.
    let mut lowered: Option<std::collections::HashMap<String, usize>> = None;
    for child in &element.elements {
        let value = object(child);
        if value.is_null() {
            let counts = lowered.get_or_insert_with(|| {
                let mut counts = std::collections::HashMap::new();
                for c in &element.elements {
                    *counts.entry(c.name.to_lowercase()).or_insert(0) += 1;
                }
                counts
            });
            if counts.get(&child.name).copied().unwrap_or(0) <= 1 {
                continue;
            }
        }
        match result.get_mut(&child.name) {
            Some(Value::Array(items)) => items.push(value),
            Some(existing) => {
                let first = existing.take();
                *existing = Value::Array(vec![first, value]);
            }
            None => {
                result.insert(child.name.clone(), value);
            }
        }
    }
    if result.is_empty() {
        Value::Null
    } else {
        Value::Object(result)
    }
}

/// The preview tree's model: `{ rootName: object }`, or the reason it
/// cannot be shown, in the words of Bruno's XML preview. An empty root
/// element is `null` to `xmlToObject`, which the preview reports as a
/// parse error.
pub fn tree(src: &str) -> Result<(String, Value), &'static str> {
    const PARSE_ERROR: &str = "Failed to parse XML string. Invalid XML format.";
    let root = parse(src).ok_or(PARSE_ERROR)?;
    match object(&root) {
        Value::Null => Err(PARSE_ERROR),
        value => Ok((root.name, value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_like_xml_formatter() {
        let src = r#"<?xml version="1.0"?><root a="1>2"><item>one</item><item/><empty></empty><!-- c --><deep><x>1</x></deep></root>"#;
        assert_eq!(
            format(src, false).unwrap(),
            "<?xml version=\"1.0\"?>\n<root a=\"1>2\">\n    <item>one</item>\n    <item/>\n    <empty></empty>\n    <!-- c -->\n    <deep>\n        <x>1</x>\n    </deep>\n</root>"
        );
        assert_eq!(
            format("<p>a<b>b</b>c</p>", false).unwrap(),
            "<p>\n    a\n    <b>b</b>\n    c\n</p>"
        );
        assert_eq!(
            format("<a><br/></a>", true).unwrap(),
            "<a>\n    <br />\n</a>"
        );
        assert!(format("<a><b></a>", false).is_none());
        assert!(format("<html><br></html>", true).is_none());
        assert!(format("<a>", false).is_none());
    }

    #[test]
    fn tree_model_matches_bruno() {
        let (name, value) = tree(
            r#"<catalog id="7"><book lang="en">Dune</book><book>Emma</book><note>a &amp; b</note><blank/><one><x/></one></catalog>"#,
        )
        .unwrap();
        assert_eq!(name, "catalog");
        assert_eq!(
            value,
            json!({
                "_id": "7",
                "book": [{"_lang": "en", "_text": "Dune"}, "Emma"],
                "note": "a & b"
            })
        );
        assert_eq!(
            tree("<a><b/><b/></a>").unwrap().1,
            json!({"b": [null, null]})
        );
        assert_eq!(
            tree("<a/>"),
            Err("Failed to parse XML string. Invalid XML format.")
        );
        assert_eq!(
            tree("<a><b></a>"),
            Err("Failed to parse XML string. Invalid XML format.")
        );
        assert_eq!(
            tree("not xml"),
            Err("Failed to parse XML string. Invalid XML format.")
        );
        assert_eq!(
            tree("<a/><b/>"),
            Err("Failed to parse XML string. Invalid XML format.")
        );
    }
}
