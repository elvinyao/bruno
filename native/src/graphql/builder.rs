//! Bruno's GraphQL Query Builder logic (`utils/graphql/queryBuilder` and
//! `useQueryBuilder`): ticked field paths such as `Query.user.name`,
//! enabled argument keys such as `Query.user.id`, their values, the query
//! and variables they generate, and the tree read back from a query.
use super::schema::{Field, Kind, Schema, Type, TypeRef};
use graphql_parser::query as q;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const PLACEHOLDER: &str = "__bruno_placeholder__";

pub const ROOTS: [&str; 3] = ["Query", "Mutation", "Subscription"];

/// An argument's value: one, or the items of a list argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgValue {
    One(String),
    List(Vec<String>),
}

/// What the tree has ticked, expanded and filled in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub selections: BTreeSet<String>,
    pub expanded: BTreeSet<String>,
    pub values: BTreeMap<String, ArgValue>,
    pub enabled: BTreeSet<String>,
}

/// Why the tree cannot follow the query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncError {
    MultipleOperations,
}

/// The schema type of a root (`Query`, `Mutation`, `Subscription`).
pub fn root_type<'a>(schema: &'a Schema, root: &str) -> Option<&'a Type> {
    let name = match root {
        "Query" => schema.query.as_deref(),
        "Mutation" => schema.mutation.as_deref(),
        "Subscription" => schema.subscription.as_deref(),
        _ => None,
    }?;
    schema.get(name)
}

/// Bruno's `getAvailableRootTypes`.
pub fn available_roots(schema: &Schema) -> Vec<&'static str> {
    ROOTS
        .into_iter()
        .filter(|r| root_type(schema, r).is_some())
        .collect()
}

pub fn is_required(ty: &TypeRef) -> bool {
    ty.text.ends_with('!')
}

pub fn is_list(ty: &TypeRef) -> bool {
    ty.text.starts_with('[')
}

/// A scalar or enum, or a type the schema does not define.
pub fn is_leaf(schema: &Schema, ty: Option<&TypeRef>) -> bool {
    ty.and_then(|t| schema.get(&t.named))
        .is_none_or(|t| matches!(t.kind, Kind::Scalar | Kind::Enum))
}

fn named<'a>(schema: &'a Schema, ty: Option<&TypeRef>) -> Option<&'a Type> {
    ty.and_then(|t| schema.get(&t.named))
}

/// The fields of an object or interface, or the members of a union.
pub fn children<'a>(schema: &'a Schema, ty: Option<&'a Type>) -> (Vec<&'a Field>, Vec<&'a str>) {
    match ty {
        Some(t) if matches!(t.kind, Kind::Object | Kind::Interface) => {
            (t.fields.iter().collect(), Vec::new())
        }
        Some(t) if t.kind == Kind::Union => (
            Vec::new(),
            t.possible
                .iter()
                .filter(|m| schema.get(m).is_some())
                .map(String::as_str)
                .collect(),
        ),
        _ => (Vec::new(), Vec::new()),
    }
}

/// The fields of an input object.
pub fn input_fields<'a>(schema: &'a Schema, ty: Option<&TypeRef>) -> &'a [Field] {
    match named(schema, ty) {
        Some(t) if t.kind == Kind::InputObject => &t.fields,
        _ => &[],
    }
}

pub fn is_input_object(schema: &Schema, ty: Option<&TypeRef>) -> bool {
    named(schema, ty).is_some_and(|t| t.kind == Kind::InputObject)
}

/// An enum's values, for the value picker.
pub fn enum_values<'a>(schema: &'a Schema, ty: Option<&TypeRef>) -> Option<Vec<&'a str>> {
    match named(schema, ty) {
        Some(t) if t.kind == Kind::Enum => Some(t.values.iter().map(|v| v.name.as_str()).collect()),
        _ => None,
    }
}

fn union_member_selected(tree: &Tree, member_path: &str) -> bool {
    tree.selections.contains(member_path)
        || tree
            .selections
            .range(format!("{member_path}.")..)
            .next()
            .is_some_and(|s| s.starts_with(&format!("{member_path}.")))
}

struct Var {
    key: String,
    name: String,
    ty: TypeRef,
}

struct Gen<'a> {
    schema: &'a Schema,
    tree: &'a Tree,
    vars: Vec<Var>,
    used: BTreeSet<String>,
}

impl Gen<'_> {
    fn var_for(&self, key: &str) -> Option<&Var> {
        self.vars.iter().find(|v| v.key == key)
    }

    fn input_vars(&mut self, parent_key: &str, ty: Option<&TypeRef>) {
        let schema = self.schema;
        for field in input_fields(schema, ty) {
            let key = format!("{parent_key}.{}", field.name);
            if !self.tree.enabled.contains(&key) {
                continue;
            }
            if is_input_object(schema, field.ty.as_ref()) {
                self.input_vars(&key, field.ty.as_ref());
                continue;
            }
            let mut name = field.name.clone();
            if self.used.contains(&name) {
                let last = parent_key.rsplit('.').next().unwrap_or_default();
                name = format!("{last}_{}", field.name);
                let mut i = 2;
                while self.used.contains(&name) {
                    name = format!("{}_{i}", field.name);
                    i += 1;
                }
            }
            self.used.insert(name.clone());
            if let Some(ty) = field.ty.clone() {
                self.vars.push(Var { key, name, ty });
            }
        }
    }

    /// Bruno's `collectVariablesFromSelections`, without its guard
    /// against a type seen higher up: the ticked paths end the walk.
    fn collect(&mut self, ty: Option<&Type>, parent: &str) {
        let schema = self.schema;
        let Some(ty) = ty else { return };
        if ty.kind == Kind::Union {
            for member in &ty.possible {
                let path = format!("{parent}.__on_{member}");
                if union_member_selected(self.tree, &path) {
                    self.collect(schema.get(member), &path);
                }
            }
            return;
        }
        if !matches!(ty.kind, Kind::Object | Kind::Interface) {
            return;
        }
        for field in &ty.fields {
            let path = format!("{parent}.{}", field.name);
            if !self.tree.selections.contains(&path) {
                continue;
            }
            for arg in &field.args {
                let key = format!("{path}.{}", arg.name);
                if !self.tree.enabled.contains(&key) {
                    continue;
                }
                if is_input_object(schema, arg.ty.as_ref()) {
                    self.input_vars(&key, arg.ty.as_ref());
                    continue;
                }
                let mut name = arg.name.clone();
                if self.used.contains(&name) {
                    name = format!("{}_{}", field.name, arg.name);
                    let mut i = 2;
                    while self.used.contains(&name) {
                        name = format!("{}_{}_{i}", field.name, arg.name);
                        i += 1;
                    }
                }
                self.used.insert(name.clone());
                if let Some(t) = arg.ty.clone() {
                    self.vars.push(Var { key, name, ty: t });
                }
            }
            if !is_leaf(schema, field.ty.as_ref()) {
                self.collect(named(schema, field.ty.as_ref()), &path);
            }
        }
    }

    fn input_object(&self, parent_key: &str, ty: Option<&TypeRef>) -> Option<Vec<Piece>> {
        let mut parts = Vec::new();
        for field in input_fields(self.schema, ty) {
            let key = format!("{parent_key}.{}", field.name);
            if !self.tree.enabled.contains(&key) {
                continue;
            }
            if is_input_object(self.schema, field.ty.as_ref()) {
                if let Some(inner) = self.input_object(&key, field.ty.as_ref()) {
                    parts.push(Piece::Object(format!("{}: ", field.name), inner));
                }
            } else if let Some(var) = self.var_for(&key) {
                parts.push(Piece::Text(format!("{}: ${}", field.name, var.name)));
            }
        }
        (!parts.is_empty()).then_some(parts)
    }

    fn arguments(&self, field: &Field, path: &str) -> Vec<Piece> {
        let mut args = Vec::new();
        for arg in &field.args {
            let key = format!("{path}.{}", arg.name);
            if !self.tree.enabled.contains(&key) {
                continue;
            }
            if is_input_object(self.schema, arg.ty.as_ref()) {
                if let Some(object) = self.input_object(&key, arg.ty.as_ref()) {
                    args.push(Piece::Object(format!("{}: ", arg.name), object));
                }
            } else if let Some(var) = self.var_for(&key) {
                args.push(Piece::Text(format!("{}: ${}", arg.name, var.name)));
            }
        }
        args
    }

    /// The lines of a selection set's contents at `depth`; `None` when
    /// nothing in it is ticked.
    fn selection(
        &self,
        ty: Option<&Type>,
        parent: &str,
        depth: usize,
        out: &mut Vec<String>,
    ) -> bool {
        let Some(ty) = ty else { return false };
        let pad = "  ".repeat(depth);
        let before = out.len();
        if ty.kind == Kind::Union {
            for member in &ty.possible {
                let path = format!("{parent}.__on_{member}");
                if !union_member_selected(self.tree, &path) {
                    continue;
                }
                out.push(format!("{pad}... on {member} {{"));
                self.selection(self.schema.get(member), &path, depth + 1, out);
                out.push(format!("{pad}}}"));
            }
            return out.len() > before;
        }
        if !matches!(ty.kind, Kind::Object | Kind::Interface) {
            return false;
        }
        for field in &ty.fields {
            let path = format!("{parent}.{}", field.name);
            if !self.tree.selections.contains(&path) {
                continue;
            }
            let args = self.arguments(field, &path);
            let leaf = is_leaf(self.schema, field.ty.as_ref());
            let tail = if leaf { "" } else { " {" };
            push_call(out, &pad, &field.name, &args, tail);
            if !leaf {
                // A field with nothing ticked under it keeps empty braces,
                // as Bruno's placeholder leaves them.
                self.selection(named(self.schema, field.ty.as_ref()), &path, depth + 1, out);
                out.push(format!("{pad}}}"));
            }
        }
        out.len() > before
    }
}

/// prettier's print width.
const WIDTH: usize = 80;

/// An argument or variable definition: plain text, or an input object
/// (`name: { a: $a }`) that prettier breaks onto lines of its own fields
/// when it does not fit.
enum Piece {
    Text(String),
    /// The `name: ` before the braces, and the fields.
    Object(String, Vec<Piece>),
}

impl Piece {
    fn flat(&self) -> String {
        match self {
            Piece::Text(text) => text.clone(),
            Piece::Object(prefix, fields) => {
                let inner: Vec<String> = fields.iter().map(Piece::flat).collect();
                format!("{prefix}{{ {} }}", inner.join(", "))
            }
        }
    }

    /// The piece on its own line at `pad`, its object broken (fields on
    /// their own lines, no commas) when the line is over the width.
    fn push(&self, out: &mut Vec<String>, pad: &str) {
        let line = format!("{pad}{}", self.flat());
        match self {
            Piece::Object(prefix, fields) if line.chars().count() > WIDTH => {
                out.push(format!("{pad}{prefix}{{"));
                let inner = format!("{pad}  ");
                for field in fields {
                    field.push(out, &inner);
                }
                out.push(format!("{pad}}}"));
            }
            _ => out.push(line),
        }
    }
}

/// `name(a, b) tail` on one line, or, as prettier breaks a line over its
/// width, each argument on its own line.
fn push_call(out: &mut Vec<String>, pad: &str, name: &str, args: &[Piece], tail: &str) {
    if args.is_empty() {
        out.push(format!("{pad}{name}{tail}"));
        return;
    }
    let flat: Vec<String> = args.iter().map(Piece::flat).collect();
    let line = format!("{pad}{name}({}){tail}", flat.join(", "));
    if line.chars().count() <= WIDTH {
        out.push(line);
        return;
    }
    out.push(format!("{pad}{name}("));
    let inner = format!("{pad}  ");
    for arg in args {
        arg.push(out, &inner);
    }
    out.push(format!("{pad}){tail}"));
}

/// Bruno's `generateQueryString` for one root: the operation's text and
/// the variable values filled in. `None` when nothing under the root is
/// ticked.
pub fn generate(
    schema: &Schema,
    tree: &Tree,
    root: &str,
    existing_name: Option<&str>,
) -> Option<(String, Map<String, Value>)> {
    let ty = root_type(schema, root)?;
    let mut gen = Gen {
        schema,
        tree,
        vars: Vec::new(),
        used: BTreeSet::new(),
    };
    gen.collect(Some(ty), root);
    let mut body = Vec::new();
    if !gen.selection(Some(ty), root, 1, &mut body) {
        return None;
    }
    let operation = match root {
        "Query" => "query",
        "Mutation" => "mutation",
        _ => "subscription",
    };
    let name = existing_name.map(str::to_owned).unwrap_or_else(|| {
        let first = ty
            .fields
            .iter()
            .find(|f| tree.selections.contains(&format!("{root}.{}", f.name)));
        match first {
            Some(f) => {
                let mut chars = f.name.chars();
                chars
                    .next()
                    .map(|c| c.to_uppercase().chain(chars).collect())
                    .unwrap_or_default()
            }
            None => root.to_owned(),
        }
    });
    let mut values = Map::new();
    let defs: Vec<Piece> = gen
        .vars
        .iter()
        .map(|v| Piece::Text(format!("${}: {}", v.name, v.ty.text)))
        .collect();
    for var in &gen.vars {
        if let Some(value) = variable_value(schema, &var.ty, tree.values.get(&var.key)) {
            values.insert(var.name.clone(), value);
        }
    }
    let mut lines = Vec::new();
    push_call(&mut lines, "", &format!("{operation} {name}"), &defs, " {");
    lines.extend(body);
    lines.push("}".into());
    Some((lines.join("\n"), values))
}

/// Bruno's `coerceScalarValue`.
fn coerce(text: &str, ty: &TypeRef) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    Some(match ty.named.as_str() {
        "Boolean" => Value::Bool(text == "true"),
        "Int" => js_parse_int(text)
            .and_then(serde_json::Number::from_f64)
            .map_or_else(|| Value::String(text.into()), Value::Number),
        "Float" => js_parse_float(text)
            .and_then(serde_json::Number::from_f64)
            .map_or_else(|| Value::String(text.into()), Value::Number),
        _ => Value::String(text.into()),
    })
}

/// JavaScript's `parseInt(text, 10)`: leading digits after optional
/// whitespace and sign, as a JS number (a double, so past 2^53 it rounds
/// as Bruno's does).
fn js_parse_int(text: &str) -> Option<f64> {
    let t = text.trim_start();
    let (negative, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let n: f64 = rest[..digits].parse().ok()?;
    Some(if negative { -n } else { n })
}

/// JavaScript's `parseFloat`: the longest decimal literal at the start
/// (`Infinity` gives none, as JSON has no such number).
fn js_parse_float(text: &str) -> Option<f64> {
    let t = text.trim_start().as_bytes();
    let mut i = usize::from(matches!(t.first(), Some(b'+' | b'-')));
    let int = t[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    i += int;
    let mut frac = 0;
    if t.get(i) == Some(&b'.') {
        frac = t[i + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
        if int > 0 || frac > 0 {
            i += 1 + frac;
        }
    }
    if int == 0 && frac == 0 {
        return None;
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(t.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let exp = t[j..].iter().take_while(|b| b.is_ascii_digit()).count();
        if exp > 0 {
            i = j + exp;
        }
    }
    std::str::from_utf8(&t[..i]).ok()?.parse().ok()
}

/// JavaScript's `Number.prototype.toString` for a finite number, which
/// `JSON.stringify` writes: whole numbers without a fraction below 1e21,
/// the shortest digits that read back, exponents as `1e+21` / `1e-7`.
pub fn js_number(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if x < 0.0 {
        return format!("-{}", js_number(-x));
    }
    // Shortest round-trip digits and the exponent.
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = digits.len() as i32;
    let n = exp.parse::<i32>().unwrap_or(0) + 1;
    if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign = if n - 1 < 0 { '-' } else { '+' };
        let e = (n - 1).abs();
        if k == 1 {
            format!("{digits}e{sign}{e}")
        } else {
            format!("{}.{}e{sign}{e}", &digits[..1], &digits[1..])
        }
    }
}

/// `JSON.stringify(value, null, 2)`: numbers as JavaScript writes them.
pub fn js_json_pretty(value: &Value) -> String {
    fn write(out: &mut String, value: &Value, indent: usize) {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => match n.as_f64() {
                Some(f) if f.is_finite() => out.push_str(&js_number(f)),
                _ => out.push_str("null"),
            },
            Value::String(s) => out.push_str(&Value::String(s.clone()).to_string()),
            Value::Array(items) if items.is_empty() => out.push_str("[]"),
            Value::Object(map) if map.is_empty() => out.push_str("{}"),
            Value::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    out.push_str(&"  ".repeat(indent + 1));
                    write(out, item, indent + 1);
                }
                out.push('\n');
                out.push_str(&"  ".repeat(indent));
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                for (i, (key, item)) in map.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    out.push_str(&"  ".repeat(indent + 1));
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push_str(": ");
                    write(out, item, indent + 1);
                }
                out.push('\n');
                out.push_str(&"  ".repeat(indent));
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    write(&mut out, value, 0);
    out
}

fn variable_value(_schema: &Schema, ty: &TypeRef, value: Option<&ArgValue>) -> Option<Value> {
    match value? {
        ArgValue::One(text) => coerce(text, ty),
        ArgValue::List(items) => {
            let items: Vec<Value> = items.iter().filter_map(|i| coerce(i, ty)).collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
    }
}

/// Collapse whitespace, as Bruno compares generated queries.
pub fn normalize(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Bruno's `sanitizeQueryForParsing`: empty argument lists and braces
/// that a half-written query has are filled so it parses.
fn sanitize(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let bytes = query.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'(' || b == b'{' {
            let close = if b == b'(' { b')' } else { b'}' };
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == close {
                if b == b'{' {
                    let colon = out.trim_end().ends_with(':');
                    if colon {
                        out.push_str("{ __empty: true }");
                    } else {
                        out.push_str("{ ");
                        out.push_str(PLACEHOLDER);
                        out.push_str(" }");
                    }
                }
                i = j + 1;
                continue;
            }
        }
        let ch = query[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse(query: &str) -> Option<q::Document<'_, String>> {
    q::parse_query::<String>(query).ok()
}

/// Bruno's `validateQueryForSync`: `Ok` when the tree can follow the
/// query, `Err(Some(..))` for several operations, `Err(None)` when the
/// query does not parse or has no operation.
pub fn validate(query: &str) -> Result<(), Option<SyncError>> {
    if query.trim().is_empty() {
        return Ok(());
    }
    let sanitized = sanitize(query);
    let doc = parse(&sanitized).ok_or(None)?;
    let count = doc
        .definitions
        .iter()
        .filter(|d| matches!(d, q::Definition::Operation(_)))
        .count();
    match count {
        0 => Err(None),
        1 => Ok(()),
        _ => Err(Some(SyncError::MultipleOperations)),
    }
}

fn value_text(value: &q::Value<'_, String>) -> String {
    match value {
        q::Value::Null => String::new(),
        q::Value::String(s) | q::Value::Enum(s) => s.clone(),
        q::Value::Int(n) => n.as_i64().map(|n| n.to_string()).unwrap_or_default(),
        q::Value::Float(f) => f.to_string(),
        q::Value::Boolean(b) => b.to_string(),
        q::Value::List(items) => {
            Value::Array(items.iter().map(|i| Value::String(value_text(i))).collect()).to_string()
        }
        q::Value::Object(fields) => {
            let map: Map<String, Value> = fields
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(value_text(v))))
                .collect();
            Value::Object(map).to_string()
        }
        q::Value::Variable(_) => String::new(),
    }
}

fn json_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

struct Walk<'a> {
    schema: &'a Schema,
    variables: &'a Map<String, Value>,
    tree: Tree,
}

impl Walk<'_> {
    fn input_value(&mut self, value: &q::Value<'_, String>, ty: Option<&TypeRef>, parent: &str) {
        let object = match value {
            q::Value::List(items) => items.first(),
            other => Some(other),
        };
        let Some(q::Value::Object(fields)) = object else {
            return;
        };
        if !is_input_object(self.schema, ty) {
            return;
        }
        let defs = input_fields(self.schema, ty);
        for (name, value) in fields {
            if name == "__empty" {
                continue;
            }
            let key = format!("{parent}.{name}");
            self.tree.enabled.insert(key.clone());
            let def = defs.iter().find(|f| f.name == *name);
            let def_ty = def.and_then(|f| f.ty.as_ref());
            if def.is_some() && is_input_object(self.schema, def_ty) {
                self.input_value(value, def_ty, &key);
            } else if let q::Value::Variable(var) = value {
                if let Some(v) = self.variables.get(var).filter(|v| !v.is_null()) {
                    self.tree.values.insert(key, ArgValue::One(json_text(v)));
                }
            } else {
                let text = value_text(value);
                if !text.is_empty() {
                    self.tree.values.insert(key, ArgValue::One(text));
                }
            }
        }
    }

    fn variable_object(&mut self, value: &Value, ty: Option<&TypeRef>, parent: &str) {
        let object = match value {
            Value::Array(items) => items.first(),
            other => Some(other),
        };
        let Some(Value::Object(fields)) = object else {
            return;
        };
        if !is_input_object(self.schema, ty) {
            return;
        }
        let defs = input_fields(self.schema, ty);
        for (name, value) in fields {
            let key = format!("{parent}.{name}");
            self.tree.enabled.insert(key.clone());
            let Some(def) = defs.iter().find(|f| f.name == *name) else {
                continue;
            };
            if is_input_object(self.schema, def.ty.as_ref()) {
                self.variable_object(value, def.ty.as_ref(), &key);
            } else if !value.is_null() {
                self.tree
                    .values
                    .insert(key, ArgValue::One(json_text(value)));
            }
        }
    }

    fn selection(&mut self, set: &q::SelectionSet<'_, String>, ty: Option<&Type>, parent: &str) {
        let fields: &[Field] = match ty {
            Some(t) if matches!(t.kind, Kind::Object | Kind::Interface) => &t.fields,
            _ => &[],
        };
        for item in &set.items {
            match item {
                q::Selection::Field(f) => {
                    if f.name == "__typename" || f.name == PLACEHOLDER {
                        continue;
                    }
                    let path = format!("{parent}.{}", f.name);
                    self.tree.selections.insert(path.clone());
                    let def = fields.iter().find(|d| d.name == f.name);
                    if let Some(def) = def {
                        for (arg_name, value) in &f.arguments {
                            let key = format!("{path}.{arg_name}");
                            self.tree.enabled.insert(key.clone());
                            let arg = def.args.iter().find(|a| a.name == *arg_name);
                            let arg_ty = arg.and_then(|a| a.ty.as_ref());
                            let input = is_input_object(self.schema, arg_ty);
                            match value {
                                q::Value::Variable(var) => match self.variables.get(var) {
                                    Some(v @ Value::Object(_)) | Some(v @ Value::Array(_))
                                        if input =>
                                    {
                                        let v = v.clone();
                                        self.variable_object(&v, arg_ty, &key);
                                    }
                                    Some(Value::Array(items)) => {
                                        let items = items.iter().map(json_text).collect();
                                        self.tree.values.insert(key, ArgValue::List(items));
                                    }
                                    Some(Value::Null) | None => {}
                                    Some(v) => {
                                        self.tree.values.insert(key, ArgValue::One(json_text(v)));
                                    }
                                },
                                q::Value::Object(_) | q::Value::List(_) if input => {
                                    self.input_value(value, arg_ty, &key);
                                }
                                q::Value::List(items) if arg_ty.is_some_and(is_list) => {
                                    let items: Vec<String> = items
                                        .iter()
                                        .map(value_text)
                                        .filter(|t| !t.is_empty())
                                        .collect();
                                    if !items.is_empty() {
                                        self.tree.values.insert(key, ArgValue::List(items));
                                    }
                                }
                                other => {
                                    let text = value_text(other);
                                    if !text.is_empty() {
                                        self.tree.values.insert(key, ArgValue::One(text));
                                    }
                                }
                            }
                        }
                        if !f.selection_set.items.is_empty() {
                            self.tree.expanded.insert(path.clone());
                            let inner = named(self.schema, def.ty.as_ref());
                            self.selection(&f.selection_set, inner, &path);
                        }
                    }
                }
                q::Selection::InlineFragment(fragment) => {
                    if let Some(q::TypeCondition::On(name)) = &fragment.type_condition {
                        let path = format!("{parent}.__on_{name}");
                        self.tree.selections.insert(path.clone());
                        self.tree.expanded.insert(path.clone());
                        let member = self.schema.get(name);
                        self.selection(&fragment.selection_set, member, &path);
                    }
                }
                q::Selection::FragmentSpread(_) => {}
            }
        }
    }
}

/// Bruno's `parseQueryToState`: the tree a query and its variables give.
/// `None` when the query does not parse.
pub fn read(query: &str, schema: &Schema, variables: &str) -> Option<Tree> {
    if query.trim().is_empty() {
        return Some(Tree::default());
    }
    let sanitized = sanitize(query);
    let doc = parse(&sanitized)?;
    let variables = serde_json::from_str::<Value>(variables)
        .ok()
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    let mut walk = Walk {
        schema,
        variables: &variables,
        tree: Tree::default(),
    };
    for def in &doc.definitions {
        let q::Definition::Operation(op) = def else {
            continue;
        };
        let (root, set) = match op {
            q::OperationDefinition::Query(o) => ("Query", &o.selection_set),
            q::OperationDefinition::SelectionSet(s) => ("Query", s),
            q::OperationDefinition::Mutation(o) => ("Mutation", &o.selection_set),
            q::OperationDefinition::Subscription(o) => ("Subscription", &o.selection_set),
        };
        let Some(ty) = root_type(schema, root) else {
            continue;
        };
        walk.selection(set, Some(ty), root);
    }
    Some(walk.tree)
}

/// The operation names a query already uses, per root (Bruno keeps them
/// when it generates the query again).
pub fn existing_names(query: &str) -> BTreeMap<&'static str, String> {
    let mut out = BTreeMap::new();
    let mut rest = query;
    let mut offset = 0;
    while !rest.is_empty() {
        let found = ["query", "mutation", "subscription"]
            .iter()
            .filter_map(|kw| rest.find(kw).map(|i| (i, *kw)))
            .min_by_key(|(i, _)| *i);
        let Some((i, kw)) = found else { break };
        let after = &rest[i + kw.len()..];
        let trimmed = after.trim_start();
        if trimmed.len() < after.len() {
            let name: String = trimmed
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                let root = match kw {
                    "query" => "Query",
                    "mutation" => "Mutation",
                    _ => "Subscription",
                };
                out.insert(root, name);
            }
        }
        offset += i + kw.len();
        rest = &query[offset..];
    }
    out
}

fn remove_prefixed(map: &mut BTreeSet<String>, prefix: &str) {
    let nested = format!("{prefix}.");
    map.retain(|k| k != prefix && !k.starts_with(&nested));
}

fn remove_prefixed_values(map: &mut BTreeMap<String, ArgValue>, prefix: &str) {
    let nested = format!("{prefix}.");
    map.retain(|k, _| k != prefix && !k.starts_with(&nested));
}

fn select_with_ancestors(tree: &mut Tree, path: &str) {
    let parts: Vec<&str> = path.split('.').collect();
    for i in 1..=parts.len() {
        tree.selections.insert(parts[..i].join("."));
    }
}

impl Tree {
    /// Bruno's `toggleField`: tick (with its parents and required
    /// arguments) or untick (with everything under it).
    pub fn toggle_field(&mut self, schema: &Schema, path: &str, field: Option<&Field>) {
        let unticking = self.selections.contains(path);
        if unticking {
            remove_prefixed(&mut self.enabled, path);
            remove_prefixed_values(&mut self.values, path);
            remove_prefixed(&mut self.selections, path);
        } else {
            select_with_ancestors(self, path);
        }
        // The root itself is not a field path.
        self.drop_roots();
        if let Some(field) = field {
            let has_args = !field.args.is_empty();
            if !is_leaf(schema, field.ty.as_ref()) || has_args {
                self.expanded.insert(path.to_owned());
            }
            if !unticking {
                for arg in &field.args {
                    if arg.ty.as_ref().is_some_and(is_required) {
                        self.enabled.insert(format!("{path}.{}", arg.name));
                    }
                }
            }
        }
    }

    pub fn toggle_expand(&mut self, path: &str) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_owned());
        }
    }

    /// Bruno's `toggleArg`: enabling ticks the field.
    pub fn toggle_arg(&mut self, field_path: &str, arg: &str) {
        let key = format!("{field_path}.{arg}");
        if self.enabled.contains(&key) {
            remove_prefixed(&mut self.enabled, &key);
            remove_prefixed_values(&mut self.values, &key);
        } else {
            self.enabled.insert(key);
            if !self.selections.contains(field_path) {
                select_with_ancestors(self, field_path);
                self.drop_roots();
            }
        }
    }

    /// Bruno's `toggleInputField`: enabling also enables the input
    /// fields above it and ticks the field.
    pub fn toggle_input_field(&mut self, key: &str, field_path: &str) {
        if self.enabled.contains(key) {
            remove_prefixed(&mut self.enabled, key);
            remove_prefixed_values(&mut self.values, key);
        } else {
            self.enabled.insert(key.to_owned());
            let suffix = key.get(field_path.len() + 1..).unwrap_or_default();
            let parts: Vec<&str> = suffix.split('.').collect();
            for i in 1..parts.len() {
                self.enabled
                    .insert(format!("{field_path}.{}", parts[..i].join(".")));
            }
            if !self.selections.contains(field_path) {
                select_with_ancestors(self, field_path);
                self.drop_roots();
            }
        }
    }

    pub fn set_value(&mut self, key: &str, value: ArgValue) {
        let empty = match &value {
            ArgValue::One(t) => t.is_empty(),
            ArgValue::List(items) => items.is_empty(),
        };
        if empty {
            self.values.remove(key);
        } else {
            self.values.insert(key.to_owned(), value);
        }
    }

    fn drop_roots(&mut self) {
        self.selections.retain(|s| s.contains('.'));
    }

    /// The root that has ticked fields, if any: only one may.
    pub fn active_root(&self) -> Option<&'static str> {
        ROOTS.into_iter().find(|r| {
            self.selections
                .iter()
                .any(|s| s.starts_with(&format!("{r}.")))
        })
    }
}

/// The query and variables a builder change writes: every root's
/// operation (several mean the tree is out of sync) and the variables
/// merged into the existing JSON, dropping the ones generated before that
/// are gone. `None` for the variables when they are not valid JSON.
pub struct Output {
    pub query: String,
    pub variables: Option<String>,
    pub multiple: bool,
    pub names: BTreeSet<String>,
}

pub fn output(
    schema: &Schema,
    tree: &Tree,
    current_query: &str,
    current_variables: &str,
    previous_names: &BTreeSet<String>,
) -> Output {
    let names = existing_names(current_query);
    let mut parts = Vec::new();
    let mut values = Map::new();
    for root in available_roots(schema) {
        if let Some((query, vars)) =
            generate(schema, tree, root, names.get(root).map(String::as_str))
        {
            parts.push(query);
            values.extend(vars);
        }
    }
    let new_names: BTreeSet<String> = values.keys().cloned().collect();
    let variables = merge_variables(current_variables, values, previous_names);
    Output {
        multiple: parts.len() > 1,
        query: parts.join("\n\n"),
        variables,
        names: new_names,
    }
}

/// Bruno's `syncVariables`.
pub fn merge_variables(
    current: &str,
    values: Map<String, Value>,
    previous_names: &BTreeSet<String>,
) -> Option<String> {
    let mut existing = if current.trim().is_empty() {
        Map::new()
    } else {
        match serde_json::from_str::<Value>(current).ok()? {
            Value::Object(map) => map,
            _ => return None,
        }
    };
    // JS `delete existing[name]`: the other keys keep their order.
    for name in previous_names {
        if !values.contains_key(name) {
            existing.shift_remove(name);
        }
    }
    existing.extend(values);
    Some(if existing.is_empty() {
        String::new()
    } else {
        js_json_pretty(&Value::Object(existing))
    })
}
