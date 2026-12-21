//! What `codemirror-graphql` gives Bruno's query editor, read from the
//! schema: the completion list at the cursor, the information card of the
//! name under the pointer (and the docs page a click opens), and the lint
//! error of the query.
use super::docs::Nav;
use super::schema::{Arg, Field, Kind, Schema, Type, TypeRef};
use crate::codeedit::{Hint, HintList, Info, LintError, Service};
use graphql_parser::query as q;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Name,
    Punct(u8),
    Spread,
    Str,
    Number,
}

/// The tokens of a GraphQL document with their byte ranges; comments,
/// commas and whitespace left out. An unclosed string runs to its line's
/// end.
fn lex(text: &str) -> Vec<(Tok, Range<usize>)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\n' | b'\r' | b',' => i += 1,
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                let start = i;
                if text[i..].starts_with("\"\"\"") {
                    i = text[i + 3..]
                        .find("\"\"\"")
                        .map_or(bytes.len(), |e| i + 3 + e + 3);
                } else {
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
                        i += if bytes[i] == b'\\' { 2 } else { 1 };
                    }
                    i = (i + 1).min(bytes.len());
                }
                out.push((Tok::Str, start..i.min(bytes.len())));
            }
            b'.' if text[i..].starts_with("...") => {
                out.push((Tok::Spread, i..i + 3));
                i += 3;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'+' | b'-'))
                {
                    i += 1;
                }
                out.push((Tok::Number, start..i));
            }
            b if b.is_ascii_alphabetic() || b == b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                out.push((Tok::Name, start..i));
            }
            b if b.is_ascii_punctuation() => {
                out.push((Tok::Punct(b), i..i + 1));
                i += 1;
            }
            _ => {
                // Other characters (non-ASCII outside strings) are skipped
                // whole.
                i += text[i..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Frame {
    /// A selection set of a type.
    Selection(Option<String>),
    /// The arguments of a field (its parent type and name) or directive.
    Args(Option<String>, Option<String>),
    /// An operation's variable definitions.
    VarDefs,
    /// An input object value of a type.
    Object(Option<String>),
    /// A list value of items of a type.
    List(Option<String>),
}

/// Where a position is in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Outside any operation: a keyword is expected.
    Top,
    /// A field of this type is expected.
    Field(Option<String>),
    /// A type condition after `... on`.
    TypeCondition(Option<String>),
    /// A type name in variable definitions or a fragment definition.
    TypeName,
    /// An argument of a field.
    Argument(Option<String>, Option<String>),
    /// A field of an input object.
    InputField(Option<String>),
    /// A value of this type.
    Value(Option<String>),
    /// Nothing to offer (a name being defined, a string…).
    None,
}

struct Walker<'a> {
    schema: &'a Schema,
    stack: Vec<Frame>,
    /// The type `{` opens at the top level (after `query`, `fragment … on`).
    pending_root: Option<String>,
    /// The last field read in the current selection set, and its type.
    last_field: Option<(String, Option<String>)>,
    /// The last argument or input field name before `:`, and the value
    /// type it takes.
    value_type: Option<Option<String>>,
    /// The previous token's kind and text.
    prev: Option<(Tok, String)>,
    before_prev: Option<(Tok, String)>,
}

fn named_of(ty: Option<&TypeRef>) -> Option<String> {
    ty.map(|t| t.named.clone())
}

/// The item type of a list type reference such as `[User!]!`.
fn item_of(text: &str) -> &str {
    let inner = text.trim_end_matches('!');
    inner
        .strip_prefix('[')
        .and_then(|i| i.strip_suffix(']'))
        .unwrap_or(inner)
}

impl<'a> Walker<'a> {
    fn new(schema: &'a Schema) -> Self {
        Self {
            schema,
            stack: Vec::new(),
            pending_root: None,
            last_field: None,
            value_type: None,
            prev: None,
            before_prev: None,
        }
    }

    fn ty(&self, name: Option<&str>) -> Option<&'a Type> {
        self.schema.get(name?)
    }

    fn field(&self, ty: Option<&str>, name: &str) -> Option<&'a Field> {
        self.ty(ty)?.fields.iter().find(|f| f.name == name)
    }

    fn root(&self, keyword: &str) -> Option<String> {
        match keyword {
            "query" => self.schema.query.clone(),
            "mutation" => self.schema.mutation.clone(),
            "subscription" => self.schema.subscription.clone(),
            _ => None,
        }
    }

    fn arg_type(&self, parent: Option<&str>, field: Option<&str>, arg: &str) -> Option<String> {
        let field = self.field(parent, field?)?;
        let arg: &Arg = field.args.iter().find(|a| a.name == arg)?;
        arg.ty.as_ref().map(|t| t.text.clone())
    }

    fn input_field_type(&self, input: Option<&str>, name: &str) -> Option<String> {
        let ty = self.ty(input.map(item_of))?;
        let f = ty.fields.iter().find(|f| f.name == name)?;
        f.ty.as_ref().map(|t| t.text.clone())
    }

    fn step(&mut self, tok: Tok, word: &str) {
        let top = self.stack.last().cloned();
        match (tok, &top) {
            (Tok::Punct(b'{'), None) => {
                let root = self
                    .pending_root
                    .take()
                    .or_else(|| self.schema.query.clone());
                self.stack.push(Frame::Selection(Some(root).flatten()));
                self.last_field = None;
            }
            (Tok::Name, None) => {
                if let Some(root) = self.root(word) {
                    self.pending_root = Some(root);
                } else if self.prev.as_ref().is_some_and(|(_, w)| w == "on") {
                    self.pending_root = Some(word.to_owned());
                }
            }
            (Tok::Punct(b'('), None) => self.stack.push(Frame::VarDefs),
            (Tok::Punct(b')'), Some(Frame::VarDefs)) => {
                self.stack.pop();
            }
            (_, Some(Frame::VarDefs)) => {}
            (Tok::Punct(b'{'), Some(Frame::Selection(parent))) => {
                let inner = if self.prev.as_ref().is_some_and(|(t, _)| *t == Tok::Name)
                    && self.before_prev.as_ref().is_some_and(|(_, w)| w == "on")
                {
                    self.prev.as_ref().map(|(_, w)| w.clone())
                } else if self.prev.as_ref().is_some_and(|(t, _)| *t == Tok::Spread) {
                    parent.clone()
                } else {
                    self.last_field.as_ref().and_then(|(_, t)| t.clone())
                };
                self.stack.push(Frame::Selection(inner));
                self.last_field = None;
            }
            (Tok::Name, Some(Frame::Selection(parent))) => {
                let after_spread = self.prev.as_ref().is_some_and(|(t, _)| *t == Tok::Spread);
                let after_on = self.prev.as_ref().is_some_and(|(_, w)| w == "on")
                    && self
                        .before_prev
                        .as_ref()
                        .is_some_and(|(t, _)| *t == Tok::Spread);
                let directive = self
                    .prev
                    .as_ref()
                    .is_some_and(|(t, _)| *t == Tok::Punct(b'@'));
                if !(after_spread || after_on || directive) {
                    let ty = named_of(
                        self.field(parent.as_deref(), word)
                            .and_then(|f| f.ty.as_ref()),
                    );
                    let ty = ty.or_else(|| (word == "__typename").then(|| "String".into()));
                    self.last_field = Some((word.to_owned(), ty));
                }
                if directive {
                    self.last_field = None;
                }
            }
            (Tok::Punct(b':'), Some(Frame::Selection(_))) => {
                // `alias: field`: the next name is the field.
                self.last_field = None;
            }
            (Tok::Punct(b'('), Some(Frame::Selection(parent))) => {
                let directive = self
                    .before_prev
                    .as_ref()
                    .is_some_and(|(t, _)| *t == Tok::Punct(b'@'));
                let field = if directive {
                    None
                } else {
                    self.last_field.as_ref().map(|(n, _)| n.clone())
                };
                self.stack.push(Frame::Args(parent.clone(), field));
                self.value_type = None;
            }
            (Tok::Punct(b'}'), Some(Frame::Selection(_) | Frame::Object(_))) => {
                self.stack.pop();
                self.value_type = None;
                if let Some(Frame::Selection(_)) = self.stack.last() {
                    self.last_field = None;
                }
            }
            (Tok::Punct(b')'), Some(Frame::Args(..))) => {
                self.stack.pop();
                self.value_type = None;
            }
            (Tok::Punct(b']'), Some(Frame::List(_))) => {
                self.stack.pop();
                self.value_type = None;
            }
            (Tok::Punct(b':'), Some(Frame::Args(parent, field))) => {
                if let Some((Tok::Name, arg)) = &self.prev {
                    self.value_type = Some(self.arg_type(parent.as_deref(), field.as_deref(), arg));
                }
            }
            (Tok::Punct(b':'), Some(Frame::Object(input))) => {
                if let Some((Tok::Name, name)) = &self.prev {
                    self.value_type = Some(self.input_field_type(input.as_deref(), name));
                }
            }
            (Tok::Punct(b'{'), Some(Frame::Args(..) | Frame::Object(_) | Frame::List(_))) => {
                let ty = match &top {
                    Some(Frame::List(t)) => t.clone(),
                    _ => self.value_type.take().flatten(),
                };
                self.stack
                    .push(Frame::Object(ty.map(|t| item_of(&t).to_owned())));
                self.value_type = None;
            }
            (Tok::Punct(b'['), Some(Frame::Args(..) | Frame::Object(_) | Frame::List(_))) => {
                let ty = match &top {
                    Some(Frame::List(t)) => t.clone(),
                    _ => self.value_type.take().flatten(),
                };
                self.stack
                    .push(Frame::List(ty.map(|t| item_of(&t).to_owned())));
            }
            (Tok::Name | Tok::Str | Tok::Number, Some(Frame::Args(..) | Frame::Object(_))) => {
                if self.value_type.is_some()
                    && !self
                        .prev
                        .as_ref()
                        .is_some_and(|(t, _)| *t == Tok::Punct(b'$'))
                {
                    // The value was given.
                    self.value_type = None;
                } else if self
                    .prev
                    .as_ref()
                    .is_some_and(|(t, _)| *t == Tok::Punct(b'$'))
                {
                    self.value_type = None;
                }
            }
            _ => {}
        }
        if tok == Tok::Punct(b'}') && self.stack.is_empty() {
            self.pending_root = None;
        }
        self.before_prev = self.prev.take();
        self.prev = Some((tok, word.to_owned()));
    }

    fn place(&self, typing: bool) -> Place {
        let prev = self.prev.as_ref();
        let prev_is = |t: Tok| prev.is_some_and(|(k, _)| *k == t);
        match self.stack.last() {
            None => {
                if prev.is_some_and(|(_, w)| w == "on") {
                    Place::TypeName
                } else if prev.is_some_and(|(t, w)| {
                    *t == Tok::Name && (self.root(w).is_some() || w == "fragment")
                }) {
                    Place::None
                } else {
                    Place::Top
                }
            }
            Some(Frame::VarDefs) => {
                if prev_is(Tok::Punct(b':')) || prev_is(Tok::Punct(b'[')) {
                    Place::TypeName
                } else {
                    Place::None
                }
            }
            Some(Frame::Selection(ty)) => {
                let after_on = prev.is_some_and(|(_, w)| w == "on")
                    && self
                        .before_prev
                        .as_ref()
                        .is_some_and(|(t, _)| *t == Tok::Spread);
                if prev_is(Tok::Spread) || after_on {
                    Place::TypeCondition(ty.clone())
                } else if prev_is(Tok::Punct(b'@')) {
                    Place::None
                } else {
                    Place::Field(ty.clone())
                }
            }
            Some(Frame::Args(parent, field)) => match &self.value_type {
                Some(ty) if !prev_is(Tok::Punct(b'$')) => Place::Value(ty.clone()),
                Some(_) => Place::None,
                None if typing
                    || matches!(prev, Some((Tok::Punct(b'('), _)))
                    || !prev_is(Tok::Punct(b':')) =>
                {
                    Place::Argument(parent.clone(), field.clone())
                }
                None => Place::None,
            },
            Some(Frame::Object(ty)) => match &self.value_type {
                Some(t) if !prev_is(Tok::Punct(b'$')) => Place::Value(t.clone()),
                Some(_) => Place::None,
                None => Place::InputField(ty.clone()),
            },
            Some(Frame::List(ty)) => Place::Value(ty.clone()),
        }
    }
}

/// The place at byte `at` and the name being typed there (its range).
pub fn place_at(schema: &Schema, text: &str, at: usize) -> (Place, Range<usize>) {
    let at = at.min(text.len());
    let tokens = lex(text);
    let mut walker = Walker::new(schema);
    let mut word = at..at;
    for (tok, range) in &tokens {
        let open_string = *tok == Tok::Str && {
            let s = &text[range.clone()];
            s.len() < 2 || !s.ends_with('"') || (s.starts_with("\"\"\"") && s.len() < 6)
        };
        if *tok == Tok::Str && range.start < at && (range.end > at || open_string) {
            return (Place::None, at..at);
        }
        if range.end > at || (range.end == at && *tok == Tok::Name) {
            if *tok == Tok::Name && range.start < at {
                word = range.start..at;
            } else if *tok == Tok::Str && range.start < at {
                return (Place::None, at..at);
            }
            break;
        }
        walker.step(*tok, &text[range.clone()]);
    }
    // Inside a comment: nothing to offer.
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    if text[line_start..at].contains('#') && !text[line_start..at].contains('"') {
        return (Place::None, word);
    }
    (walker.place(!word.is_empty()), word)
}

fn type_hint(ty: &Type) -> Hint {
    Hint {
        label: ty.name.clone(),
        detail: String::new(),
        doc: ty.description.clone(),
        deprecated: None,
    }
}

/// The completion list at `at`, filtered by the name being typed.
pub fn complete(schema: &Schema, text: &str, at: usize) -> Option<HintList> {
    let (place, word) = place_at(schema, text, at);
    let typed = text[word.clone()].to_lowercase();
    let mut hints: Vec<Hint> = match &place {
        Place::Top => ["query", "mutation", "subscription", "fragment", "{"]
            .iter()
            .map(|k| Hint::plain(k))
            .collect(),
        Place::Field(ty) => {
            let mut out: Vec<Hint> = schema
                .get(ty.as_deref().unwrap_or_default())
                .filter(|t| matches!(t.kind, Kind::Object | Kind::Interface))
                .map(|t| t.fields.iter().map(field_hint).collect())
                .unwrap_or_default();
            if ty.is_some() {
                out.push(Hint {
                    label: "__typename".into(),
                    detail: "String!".into(),
                    doc: "The name of the current Object type at runtime.".into(),
                    deprecated: None,
                });
            }
            out
        }
        Place::TypeCondition(ty) => {
            let mut names: Vec<&Type> = Vec::new();
            if let Some(t) = schema.get(ty.as_deref().unwrap_or_default()) {
                if !t.possible.is_empty() {
                    names.extend(t.possible.iter().filter_map(|p| schema.get(p)));
                }
                if names.is_empty() {
                    names.push(t);
                }
            }
            let mut out: Vec<Hint> = names.into_iter().map(type_hint).collect();
            if !text[..word.start].trim_end().ends_with("on") {
                out.insert(0, Hint::plain("on"));
            }
            out
        }
        Place::TypeName => schema
            .types
            .iter()
            .filter(|t| !t.name.starts_with("__"))
            .map(type_hint)
            .collect(),
        Place::Argument(parent, field) => {
            let field = schema
                .get(parent.as_deref().unwrap_or_default())
                .and_then(|t| t.fields.iter().find(|f| Some(&f.name) == field.as_ref()));
            field
                .map(|f| f.args.iter().map(arg_hint).collect())
                .unwrap_or_default()
        }
        Place::InputField(ty) => schema
            .get(ty.as_deref().unwrap_or_default())
            .filter(|t| t.kind == Kind::InputObject)
            .map(|t| t.fields.iter().map(field_hint).collect())
            .unwrap_or_default(),
        Place::Value(ty) => {
            let item = ty.as_deref().map(item_of).unwrap_or_default();
            match schema.get(item) {
                Some(t) if t.kind == Kind::Enum => t
                    .values
                    .iter()
                    .map(|v| Hint {
                        label: v.name.clone(),
                        detail: t.name.clone(),
                        doc: v.description.clone(),
                        deprecated: v.deprecation.clone(),
                    })
                    .collect(),
                _ if item == "Boolean" => vec![Hint::plain("true"), Hint::plain("false")],
                _ => Vec::new(),
            }
        }
        Place::None => Vec::new(),
    };
    if !typed.is_empty() {
        hints.retain(|h| h.label.to_lowercase().contains(&typed));
        hints.sort_by_key(|h| !h.label.to_lowercase().starts_with(&typed));
    }
    if hints.len() == 1 && hints[0].label == text[word.clone()] {
        return None;
    }
    (!hints.is_empty()).then_some(HintList {
        replace: word,
        hints,
    })
}

fn field_hint(f: &Field) -> Hint {
    Hint {
        label: f.name.clone(),
        detail: f.ty.as_ref().map(|t| t.text.clone()).unwrap_or_default(),
        doc: f.description.clone(),
        deprecated: f.deprecation.clone(),
    }
}

fn arg_hint(a: &Arg) -> Hint {
    Hint {
        label: a.name.clone(),
        detail: a.ty.as_ref().map(|t| t.text.clone()).unwrap_or_default(),
        doc: a.description.clone(),
        deprecated: a.deprecation.clone(),
    }
}

/// The information card of the name at `at`: a field, argument, type or
/// enum value, and the docs page a click on it opens.
pub fn info(schema: &Schema, text: &str, at: usize) -> Option<Info> {
    let tokens = lex(text);
    let (index, (tok, range)) = tokens
        .iter()
        .enumerate()
        .find(|(_, (_, r))| r.start <= at && at < r.end)?;
    if *tok != Tok::Name {
        return None;
    }
    let word = &text[range.clone()];
    // The place just before the name tells what it is.
    let mut walker = Walker::new(schema);
    for (t, r) in &tokens[..index] {
        walker.step(*t, &text[r.clone()]);
    }
    let next_colon = tokens
        .get(index + 1)
        .is_some_and(|(t, _)| *t == Tok::Punct(b':'));
    match walker.place(true) {
        Place::Field(Some(parent)) => {
            if next_colon {
                return None; // An alias.
            }
            let ty = schema.get(&parent)?;
            let field = ty.fields.iter().find(|f| f.name == word)?;
            Some(Info {
                range: range.clone(),
                title: format!(
                    "{}.{}: {}",
                    ty.name,
                    field.name,
                    field.ty.as_ref().map_or("", |t| t.text.as_str())
                ),
                doc: field.description.clone(),
                deprecated: field.deprecation.clone(),
                jump: Some(nav_key(&Nav::Field(ty.name.clone(), field.name.clone()))),
            })
        }
        Place::Argument(Some(parent), Some(field)) => {
            let f = schema
                .get(&parent)?
                .fields
                .iter()
                .find(|f| f.name == field)?;
            let arg = f.args.iter().find(|a| a.name == word)?;
            Some(Info {
                range: range.clone(),
                title: format!(
                    "{parent}.{field}({}: {})",
                    arg.name,
                    arg.ty.as_ref().map_or("", |t| t.text.as_str())
                ),
                doc: arg.description.clone(),
                deprecated: arg.deprecation.clone(),
                jump: Some(nav_key(&Nav::Field(parent, field))),
            })
        }
        Place::InputField(Some(input)) => {
            let ty = schema.get(&input)?;
            let f = ty.fields.iter().find(|f| f.name == word)?;
            Some(Info {
                range: range.clone(),
                title: format!(
                    "{}.{}: {}",
                    ty.name,
                    f.name,
                    f.ty.as_ref().map_or("", |t| t.text.as_str())
                ),
                doc: f.description.clone(),
                deprecated: f.deprecation.clone(),
                jump: Some(nav_key(&Nav::Type(ty.name.clone()))),
            })
        }
        Place::Value(Some(ty)) => {
            let t = schema.get(item_of(&ty))?;
            let value = t.values.iter().find(|v| v.name == word)?;
            Some(Info {
                range: range.clone(),
                title: format!("{}.{}", t.name, value.name),
                doc: value.description.clone(),
                deprecated: value.deprecation.clone(),
                jump: Some(nav_key(&Nav::Type(t.name.clone()))),
            })
        }
        Place::TypeName | Place::TypeCondition(_) => {
            let t = schema.get(word)?;
            Some(Info {
                range: range.clone(),
                title: t.name.clone(),
                doc: t.description.clone(),
                deprecated: None,
                jump: Some(nav_key(&Nav::Type(t.name.clone()))),
            })
        }
        _ => None,
    }
}

/// A docs page as the text a click hands back.
pub fn nav_key(nav: &Nav) -> String {
    match nav {
        Nav::Root => String::new(),
        Nav::Type(t) => t.clone(),
        Nav::Field(t, f) => format!("{t}.{f}"),
    }
}

/// The docs page of a click's text.
pub fn nav_of(key: &str) -> Nav {
    match key.split_once('.') {
        Some((t, f)) => Nav::Field(t.into(), f.into()),
        None if key.is_empty() => Nav::Root,
        None => Nav::Type(key.into()),
    }
}

fn line_of(pos: graphql_parser::Pos) -> usize {
    pos.line.saturating_sub(1)
}

/// graphql-js `didYouMean`: ` Did you mean "a", "b", or "c"?` (at most
/// five), or nothing without suggestions.
fn did_you_mean(sub: Option<&str>, suggestions: &[String]) -> String {
    if suggestions.is_empty() {
        return String::new();
    }
    let mut message = " Did you mean ".to_owned();
    if let Some(sub) = sub {
        message.push_str(sub);
        message.push(' ');
    }
    let quoted: Vec<String> = suggestions.iter().map(|s| format!("\"{s}\"")).collect();
    match quoted.as_slice() {
        [one] => message.push_str(one),
        [a, b] => message.push_str(&format!("{a} or {b}")),
        _ => {
            let selected = &quoted[..quoted.len().min(5)];
            let (last, rest) = selected.split_last().unwrap_or((&quoted[0], &[]));
            message.push_str(&format!("{}, or {last}", rest.join(", ")));
        }
    }
    message.push('?');
    message
}

/// graphql-js `naturalCompare`: digit runs compare as numbers.
fn natural_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na = std::str::from_utf8(&a[si..i])
                .ok()
                .and_then(|t| t.parse::<f64>().ok());
            let nb = std::str::from_utf8(&b[sj..j])
                .ok()
                .and_then(|t| t.parse::<f64>().ok());
            match na.partial_cmp(&nb) {
                Some(std::cmp::Ordering::Equal) | None => {}
                Some(order) => return order,
            }
        } else {
            match a[i].cmp(&b[j]) {
                std::cmp::Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
                order => return order,
            }
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// graphql-js `LexicalDistance.measure`: the Damerau-Levenshtein distance
/// of the lower-case texts (a case change alone is 1), or `None` past
/// `threshold`.
fn lexical_distance(input: &str, option: &str, threshold: usize) -> Option<usize> {
    if input == option {
        return Some(0);
    }
    let (input_lower, option_lower) = (input.to_lowercase(), option.to_lowercase());
    if input_lower == option_lower {
        return Some(1);
    }
    let mut a: Vec<char> = option_lower.chars().collect();
    let mut b: Vec<char> = input_lower.chars().collect();
    if a.len() < b.len() {
        std::mem::swap(&mut a, &mut b);
    }
    if a.len() - b.len() > threshold {
        return None;
    }
    let mut rows = vec![vec![0usize; b.len() + 1]; 3];
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        let mut smallest = i;
        rows[i % 3][0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut cell = (rows[(i - 1) % 3][j] + 1)
                .min(rows[i % 3][j - 1] + 1)
                .min(rows[(i - 1) % 3][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cell = cell.min(rows[(i - 2) % 3][j - 2] + 1);
            }
            smallest = smallest.min(cell);
            rows[i % 3][j] = cell;
        }
        if smallest > threshold {
            return None;
        }
    }
    let distance = rows[a.len() % 3][b.len()];
    (distance <= threshold).then_some(distance)
}

/// graphql-js `suggestionList`: the options close to `input`, nearest
/// first.
fn suggestion_list(input: &str, options: &[&str]) -> Vec<String> {
    let threshold = input.chars().count() * 4 / 10 + 1;
    let mut found: Vec<(usize, &str)> = Vec::new();
    for option in options {
        if found.iter().any(|(_, o)| o == option) {
            continue;
        }
        if let Some(d) = lexical_distance(input, option, threshold) {
            found.push((d, option));
        }
    }
    found.sort_by(|x, y| x.0.cmp(&y.0).then_with(|| natural_compare(x.1, y.1)));
    found.into_iter().map(|(_, o)| o.to_owned()).collect()
}

/// graphql-js `getSuggestedTypeNames`: for an interface or union, the
/// types under it that have the field, most used first.
fn suggested_types(schema: &Schema, parent: &Type, field: &str) -> Vec<String> {
    if !matches!(parent.kind, Kind::Interface | Kind::Union) {
        return Vec::new();
    }
    let has = |t: &Type| t.fields.iter().any(|f| f.name == field);
    let mut usage: Vec<(String, usize)> = Vec::new();
    let bump = |name: &str, usage: &mut Vec<(String, usize)>| match usage
        .iter_mut()
        .find(|(n, _)| n == name)
    {
        Some((_, count)) => *count += 1,
        None => usage.push((name.to_owned(), 1)),
    };
    for possible in parent.possible.iter().filter_map(|n| schema.get(n)) {
        if !has(possible) {
            continue;
        }
        bump(&possible.name, &mut usage);
        for interface in possible.interfaces.iter().filter_map(|n| schema.get(n)) {
            if has(interface) {
                bump(&interface.name, &mut usage);
            }
        }
    }
    let sub = |a: &str, b: &str| {
        schema.get(a).is_some_and(|t| t.kind == Kind::Interface)
            && schema
                .get(b)
                .is_some_and(|t| t.interfaces.iter().any(|i| i == a))
    };
    usage.sort_by(|(a, ca), (b, cb)| {
        cb.cmp(ca).then_with(|| {
            if sub(a, b) {
                std::cmp::Ordering::Less
            } else if sub(b, a) {
                std::cmp::Ordering::Greater
            } else {
                natural_compare(a, b)
            }
        })
    });
    usage.into_iter().map(|(n, _)| n).collect()
}

struct Lint<'a> {
    schema: &'a Schema,
    error: Option<LintError>,
}

impl Lint<'_> {
    fn report(&mut self, pos: graphql_parser::Pos, message: String) {
        if self.error.as_ref().is_none_or(|e| line_of(pos) < e.line) {
            self.error = Some(LintError {
                line: line_of(pos),
                message,
            });
        }
    }

    fn selection(&mut self, set: &q::SelectionSet<'_, String>, parent: Option<&Type>) {
        for item in &set.items {
            match item {
                q::Selection::Field(f) => self.field(f, parent),
                q::Selection::InlineFragment(frag) => {
                    let ty = match &frag.type_condition {
                        Some(q::TypeCondition::On(name)) => match self.schema.get(name) {
                            Some(t) => Some(t),
                            None => {
                                self.report(frag.position, format!("Unknown type \"{name}\"."));
                                None
                            }
                        },
                        None => parent,
                    };
                    if ty.is_some() {
                        self.selection(&frag.selection_set, ty);
                    }
                }
                q::Selection::FragmentSpread(_) => {}
            }
        }
    }

    fn field(&mut self, f: &q::Field<'_, String>, parent: Option<&Type>) {
        let Some(parent) = parent else { return };
        if f.name == "__typename" {
            return;
        }
        if !matches!(parent.kind, Kind::Object | Kind::Interface | Kind::Union) {
            return;
        }
        let Some(def) = parent.fields.iter().find(|d| d.name == f.name) else {
            if !(f.name == "__schema" || f.name == "__type") {
                // graphql-js FieldsOnCorrectTypeRule: types to spread on
                // for an abstract parent, else similar field names.
                let mut hint = did_you_mean(
                    Some("to use an inline fragment on"),
                    &suggested_types(self.schema, parent, &f.name),
                );
                if hint.is_empty() {
                    let names: Vec<&str> = parent.fields.iter().map(|d| d.name.as_str()).collect();
                    hint = did_you_mean(None, &suggestion_list(&f.name, &names));
                }
                self.report(
                    f.position,
                    format!(
                        "Cannot query field \"{}\" on type \"{}\".{hint}",
                        f.name, parent.name
                    ),
                );
            }
            return;
        };
        for (name, _) in &f.arguments {
            if !def.args.iter().any(|a| a.name == *name) {
                let names: Vec<&str> = def.args.iter().map(|a| a.name.as_str()).collect();
                let hint = did_you_mean(None, &suggestion_list(name, &names));
                self.report(
                    f.position,
                    format!(
                        "Unknown argument \"{name}\" on field \"{}.{}\".{hint}",
                        parent.name, f.name
                    ),
                );
            }
        }
        for arg in &def.args {
            let required =
                arg.ty.as_ref().is_some_and(|t| t.text.ends_with('!')) && arg.default.is_none();
            if required && !f.arguments.iter().any(|(n, _)| *n == arg.name) {
                self.report(
                    f.position,
                    format!(
                        "Field \"{}\" argument \"{}\" of type \"{}\" is required, but it was not provided.",
                        f.name,
                        arg.name,
                        arg.ty.as_ref().map_or("", |t| t.text.as_str())
                    ),
                );
            }
        }
        let ty_ref = def.ty.as_ref();
        let named = ty_ref.and_then(|t| self.schema.get(&t.named));
        let leaf = named.is_none_or(|t| matches!(t.kind, Kind::Scalar | Kind::Enum));
        if leaf && !f.selection_set.items.is_empty() {
            self.report(
                f.position,
                format!(
                    "Field \"{}\" must not have a selection since type \"{}\" has no subfields.",
                    f.name,
                    ty_ref.map_or("", |t| t.text.as_str())
                ),
            );
        } else if !leaf && f.selection_set.items.is_empty() {
            self.report(
                f.position,
                format!(
                    "Field \"{}\" of type \"{}\" must have a selection of subfields. Did you mean \"{} {{ ... }}\"?",
                    f.name,
                    ty_ref.map_or("", |t| t.text.as_str()),
                    f.name
                ),
            );
        } else {
            self.selection(&f.selection_set, named);
        }
    }
}

/// The first lint error of a query: its syntax error, or the first
/// field, argument or selection the schema does not allow.
pub fn lint(schema: Option<&Schema>, text: &str) -> Option<LintError> {
    if text.trim().is_empty() {
        return None;
    }
    let doc = match q::parse_query::<String>(text) {
        Ok(doc) => doc,
        // graphql_parser stops at 50 nested brackets, graphql-js has no
        // such limit: a deep query whose brackets pair up is no syntax
        // error (the schema checks skip it).
        Err(error)
            if error.to_string().contains("Recursion limit exceeded") && brackets_pair(text) =>
        {
            return None;
        }
        Err(error) => {
            let message = error.to_string();
            // "query parse error: Parse error at 3:5\n…"
            let line = message
                .split("at ")
                .nth(1)
                .and_then(|rest| rest.split(':').next())
                .and_then(|l| l.trim().parse::<usize>().ok())
                .map_or(0, |l| l.saturating_sub(1));
            let detail = message.lines().skip(1).collect::<Vec<_>>().join(" ");
            return Some(LintError {
                line,
                message: format!("Syntax Error: {}", detail.trim()),
            });
        }
    };
    let schema = schema?;
    let mut lint = Lint {
        schema,
        error: None,
    };
    for def in &doc.definitions {
        match def {
            q::Definition::Operation(op) => {
                let (root, set) = match op {
                    q::OperationDefinition::Query(o) => (schema.query.as_deref(), &o.selection_set),
                    q::OperationDefinition::SelectionSet(s) => (schema.query.as_deref(), s),
                    q::OperationDefinition::Mutation(o) => {
                        (schema.mutation.as_deref(), &o.selection_set)
                    }
                    q::OperationDefinition::Subscription(o) => {
                        (schema.subscription.as_deref(), &o.selection_set)
                    }
                };
                match root.and_then(|r| schema.get(r)) {
                    Some(t) => lint.selection(set, Some(t)),
                    None => lint.report(
                        set.span.0,
                        "Schema is not configured for this operation.".into(),
                    ),
                }
            }
            q::Definition::Fragment(frag) => {
                let q::TypeCondition::On(name) = &frag.type_condition;
                match schema.get(name) {
                    Some(t) => lint.selection(&frag.selection_set, Some(t)),
                    None => lint.report(frag.position, format!("Unknown type \"{name}\".")),
                }
            }
        }
    }
    lint.error
}

/// Every bracket of a GraphQL document closes in order, outside strings,
/// block strings and comments.
fn brackets_pair(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut open = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
                continue;
            }
            b'"' if bytes[i..].starts_with(b"\"\"\"") => {
                i += 3;
                loop {
                    if i >= bytes.len() {
                        return false;
                    }
                    if bytes[i..].starts_with(b"\\\"\"\"") {
                        i += 4;
                    } else if bytes[i..].starts_with(b"\"\"\"") {
                        i += 3;
                        break;
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            b'"' => {
                i += 1;
                loop {
                    match bytes.get(i) {
                        None | Some(b'\n' | b'\r') => return false,
                        Some(b'\\') => i += 2,
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(_) => i += 1,
                    }
                }
                continue;
            }
            b'{' | b'(' | b'[' => open.push(bytes[i]),
            b'}' | b')' | b']' => {
                let want = match bytes[i] {
                    b'}' => b'{',
                    b')' => b'(',
                    _ => b'[',
                };
                if open.pop() != Some(want) {
                    return false;
                }
            }
            _ => {}
        }
        i += 1;
    }
    open.is_empty()
}

/// The query editor's language service over a schema (or none).
pub struct GraphqlService<'a> {
    pub schema: Option<&'a Schema>,
    /// Changes whenever the schema does.
    pub generation: u64,
}

impl Service for GraphqlService<'_> {
    fn complete(&self, text: &str, at: usize) -> Option<HintList> {
        complete(self.schema?, text, at)
    }

    fn info(&self, text: &str, at: usize) -> Option<Info> {
        info(self.schema?, text, at)
    }

    fn lint(&self, text: &str) -> Option<LintError> {
        lint(self.schema, text)
    }

    fn opens_on(&self, typed: &str) -> bool {
        typed.len() == 1
            && typed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '('))
    }

    fn stamp(&self) -> u64 {
        self.generation
    }
}
