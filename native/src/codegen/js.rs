//! The JavaScript behaviour HTTPSnippet's targets lean on: object key
//! order, `JSON.stringify`, number text, `stringify-object` and the escape
//! helpers of `httpsnippet/src/helpers`.

use serde_json::Value;

/// A JavaScript value as the targets build it.
#[derive(Clone, Debug, PartialEq)]
pub enum Js {
    Null,
    Undefined,
    Bool(bool),
    /// Number text, already as JavaScript prints it.
    Num(String),
    Str(String),
    Arr(Vec<Js>),
    /// Keys in JavaScript's own order (see [`JsMap`]).
    Obj(Vec<(String, Js)>),
}

impl Js {
    pub fn str(text: impl Into<String>) -> Self {
        Js::Str(text.into())
    }
}

/// An insertion-ordered object whose iteration follows JavaScript: keys
/// that are array indices first, ascending, then the rest in insertion order.
#[derive(Clone, Debug, PartialEq)]
pub struct JsMap<V> {
    entries: Vec<(String, V)>,
}

impl<V> Default for JsMap<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> JsMap<V> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Set `key`, keeping its position when it already exists.
    pub fn insert(&mut self, key: &str, value: V) {
        if let Some(slot) = self.entries.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
        } else {
            self.entries.push((key.to_owned(), value));
        }
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        let index = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(index).1)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Entries in JavaScript's `Object.keys` order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        js_order(self.entries.iter().map(|(k, v)| (k.as_str(), v)))
    }

    pub fn keys(&self) -> Vec<&str> {
        self.iter().map(|(k, _)| k).collect()
    }

    /// The name of the first key equal to `name` ignoring ASCII case
    /// (HTTPSnippet's `getHeaderName`).
    pub fn find_ci(&self, name: &str) -> Option<String> {
        self.iter()
            .find(|(k, _)| k.to_lowercase() == name.to_lowercase())
            .map(|(k, _)| k.to_owned())
    }
}

fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|n| *n != u32::MAX)
}

/// Order `(key, value)` pairs as `Object.keys` lists them.
pub fn js_order<'a, V>(
    pairs: impl Iterator<Item = (&'a str, V)>,
) -> impl Iterator<Item = (&'a str, V)> {
    let mut indexed = Vec::new();
    let mut rest = Vec::new();
    for (key, value) in pairs {
        match array_index(key) {
            Some(n) => indexed.push((n, key, value)),
            None => rest.push((key, value)),
        }
    }
    indexed.sort_by_key(|(n, _, _)| *n);
    indexed.into_iter().map(|(_, k, v)| (k, v)).chain(rest)
}

/// `String(number)` for a finite double.
pub fn js_number(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "NaN".into()
        } else if value > 0. {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if value == 0. {
        return "0".into();
    }
    let abs = value.abs();
    if (1e-6..1e21).contains(&abs) {
        return format!("{value}");
    }
    let text = format!("{value:e}");
    match text.split_once('e') {
        Some((mantissa, exp)) if !exp.starts_with('-') => format!("{mantissa}e+{exp}"),
        _ => text,
    }
}

fn number_text(number: &serde_json::Number) -> String {
    if number.is_i64() || number.is_u64() {
        number.to_string()
    } else {
        js_number(number.as_f64().unwrap_or(0.))
    }
}

/// A parsed JSON value as JavaScript holds it.
pub fn from_json(value: &Value) -> Js {
    match value {
        Value::Null => Js::Null,
        Value::Bool(b) => Js::Bool(*b),
        Value::Number(n) => Js::Num(number_text(n)),
        Value::String(s) => Js::Str(s.clone()),
        Value::Array(items) => Js::Arr(items.iter().map(from_json).collect()),
        Value::Object(map) => Js::Obj(
            js_order(map.iter().map(|(k, v)| (k.as_str(), v)))
                .map(|(k, v)| (k.to_owned(), from_json(v)))
                .collect(),
        ),
    }
}

/// `JSON.stringify` of a string.
pub fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `JSON.stringify(value)` (compact) or `JSON.stringify(value, null, indent)`.
/// `undefined` members are skipped as JavaScript does.
pub fn json_stringify(value: &Js, indent: &str) -> String {
    fn go(value: &Js, indent: &str, pad: &str, out: &mut String) {
        match value {
            Js::Null | Js::Undefined => out.push_str("null"),
            Js::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Js::Num(n) => out.push_str(n),
            Js::Str(s) => out.push_str(&json_string(s)),
            Js::Arr(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                let inner = format!("{pad}{indent}");
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if !indent.is_empty() {
                        out.push('\n');
                        out.push_str(&inner);
                    }
                    go(item, indent, &inner, out);
                }
                if !indent.is_empty() {
                    out.push('\n');
                    out.push_str(pad);
                }
                out.push(']');
            }
            Js::Obj(entries) => {
                let entries: Vec<_> = entries
                    .iter()
                    .filter(|(_, v)| *v != Js::Undefined)
                    .collect();
                if entries.is_empty() {
                    out.push_str("{}");
                    return;
                }
                let inner = format!("{pad}{indent}");
                out.push('{');
                for (i, (key, item)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if !indent.is_empty() {
                        out.push('\n');
                        out.push_str(&inner);
                    }
                    out.push_str(&json_string(key));
                    out.push(':');
                    if !indent.is_empty() {
                        out.push(' ');
                    }
                    go(item, indent, &inner, out);
                }
                if !indent.is_empty() {
                    out.push('\n');
                    out.push_str(pad);
                }
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    go(value, indent, "", &mut out);
    out
}

/// A `transform` of `stringify-object`: key and rendered value in, value out.
pub type Transform<'a> = &'a dyn Fn(&str, String) -> String;

/// Options of `stringify-object` 3.x.
pub struct StringifyOptions<'a> {
    pub indent: &'a str,
    pub inline_limit: Option<usize>,
    /// Called with each object property's key and rendered value.
    pub transform: Option<Transform<'a>>,
}

impl<'a> StringifyOptions<'a> {
    pub fn indent(indent: &'a str) -> Self {
        Self {
            indent,
            inline_limit: None,
            transform: None,
        }
    }

    pub fn inline(indent: &'a str, limit: usize) -> Self {
        Self {
            indent,
            inline_limit: Some(limit),
            transform: None,
        }
    }
}

const T_NEW_LINE: &str = "@@__STRINGIFY_OBJECT_NEW_LINE__@@";
const T_NEW_LINE_OR_SPACE: &str = "@@__STRINGIFY_OBJECT_NEW_LINE_OR_SPACE__@@";
const T_PAD: &str = "@@__STRINGIFY_OBJECT_PAD__@@";
const T_INDENT: &str = "@@__STRINGIFY_OBJECT_INDENT__@@";

/// JavaScript's `string.length`: UTF-16 code units.
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A string literal as `stringify-object` writes it: single quotes, line
/// breaks escaped, quotes escaped unless already preceded by a backslash.
pub fn so_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' if chars.peek() == Some(&'\'') => {
                chars.next();
                out.push_str("\\'");
            }
            '\'' => out.push_str("\\'"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn classic_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '$' || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '$' || c == '_')
}

/// `stringify-object(value, options)`.
pub fn stringify_object(value: &Js, options: &StringifyOptions<'_>) -> String {
    so(value, options, "")
}

fn so(value: &Js, options: &StringifyOptions<'_>, pad: &str) -> String {
    let indent = options.indent;
    let inline = options.inline_limit.is_some();
    let real_indent = format!("{pad}{indent}");
    let (new_line, new_line_or_space, t_pad, t_indent) = if inline {
        (T_NEW_LINE, T_NEW_LINE_OR_SPACE, T_PAD, T_INDENT)
    } else {
        ("\n", "\n", pad, real_indent.as_str())
    };
    let expand = |text: String| -> String {
        let Some(limit) = options.inline_limit else {
            return text;
        };
        let one_lined = text
            .replace(T_NEW_LINE, "")
            .replace(T_NEW_LINE_OR_SPACE, " ")
            .replace(T_PAD, "")
            .replace(T_INDENT, "");
        if js_len(&one_lined) <= limit {
            return one_lined;
        }
        text.replace(T_NEW_LINE, "\n")
            .replace(T_NEW_LINE_OR_SPACE, "\n")
            .replace(T_PAD, pad)
            .replace(T_INDENT, &real_indent)
    };
    match value {
        Js::Null => "null".into(),
        Js::Undefined => "undefined".into(),
        Js::Bool(b) => b.to_string(),
        Js::Num(n) => n.clone(),
        Js::Str(s) => so_string(s),
        Js::Arr(items) => {
            if items.is_empty() {
                return "[]".into();
            }
            let mut ret = format!("[{new_line}");
            for (i, item) in items.iter().enumerate() {
                let eol = if i + 1 == items.len() {
                    new_line.to_owned()
                } else {
                    format!(",{new_line_or_space}")
                };
                ret.push_str(t_indent);
                ret.push_str(&so(item, options, &real_indent));
                ret.push_str(&eol);
            }
            ret.push_str(t_pad);
            ret.push(']');
            expand(ret)
        }
        Js::Obj(entries) => {
            if entries.is_empty() {
                return "{}".into();
            }
            let mut ret = format!("{{{new_line}");
            for (i, (key, item)) in entries.iter().enumerate() {
                let eol = if i + 1 == entries.len() {
                    new_line.to_owned()
                } else {
                    format!(",{new_line_or_space}")
                };
                let key_text = if classic_key(key) {
                    key.clone()
                } else {
                    so_string(key)
                };
                let mut rendered = so(item, options, &real_indent);
                if let Some(transform) = options.transform {
                    rendered = transform(key, rendered);
                }
                ret.push_str(t_indent);
                ret.push_str(&key_text);
                ret.push_str(": ");
                ret.push_str(&rendered);
                ret.push_str(&eol);
            }
            ret.push_str(t_pad);
            ret.push('}');
            expand(ret)
        }
    }
}

/// HTTPSnippet's `escapeString`.
pub fn escape_string(value: &str, delimiter: char, escape_char: char, newlines: bool) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\u{8}' => {
                out.push(escape_char);
                out.push('b');
            }
            '\t' => {
                out.push(escape_char);
                out.push('t');
            }
            '\n' if newlines => {
                out.push(escape_char);
                out.push('n');
            }
            '\u{c}' => {
                out.push(escape_char);
                out.push('f');
            }
            '\r' if newlines => {
                out.push(escape_char);
                out.push('r');
            }
            c if c == escape_char => {
                out.push(escape_char);
                out.push(escape_char);
            }
            c if c == delimiter => {
                out.push(escape_char);
                out.push(delimiter);
            }
            c if (c as u32) < 0x20 && c != '\n' && c != '\r' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

pub fn escape_double(value: &str) -> String {
    escape_string(value, '"', '\\', true)
}

pub fn escape_single(value: &str) -> String {
    escape_string(value, '\'', '\\', true)
}

/// HTTPSnippet's `CodeBuilder`.
pub struct Code {
    lines: Vec<String>,
    indent: String,
    join: String,
}

impl Code {
    pub fn new(indent: &str) -> Self {
        Self::joined(indent, "\n")
    }

    pub fn joined(indent: &str, join: &str) -> Self {
        Self {
            lines: Vec::new(),
            indent: indent.to_owned(),
            join: join.to_owned(),
        }
    }

    pub fn push(&mut self, line: impl AsRef<str>) {
        self.push_at(line, 0);
    }

    pub fn push_at(&mut self, line: impl AsRef<str>, level: usize) {
        self.lines
            .push(format!("{}{}", self.indent.repeat(level), line.as_ref()));
    }

    pub fn unshift(&mut self, line: impl AsRef<str>) {
        self.lines.insert(0, line.as_ref().to_owned());
    }

    pub fn blank(&mut self) {
        self.lines.push(String::new());
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn join(&self) -> String {
        self.lines.join(&self.join)
    }
}
