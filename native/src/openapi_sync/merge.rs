//! The request merge and comparison of Bruno's OpenAPI sync
//! (bruno-electron ipc/openapi-sync.js), on Bruno's request item JSON: how
//! a sync with Preserve values keeps the user's values while the spec sets
//! the structure, and which differences between a spec request and a
//! collection request count as a change.
use super::schema::{self, Node};
use crate::transfer::js::{string_of, truthy};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// JSON as JavaScript reads and writes it

/// Numbers as JavaScript holds them: whole floats become integers.
pub fn normalize(v: Value) -> Value {
    match v {
        Value::Number(n) if !n.is_i64() && !n.is_u64() => match n.as_f64() {
            Some(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15 => {
                Value::from(f as i64)
            }
            _ => Value::Number(n),
        },
        Value::Array(a) => Value::Array(a.into_iter().map(normalize).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, normalize(v))).collect()),
        other => other,
    }
}

/// `JSON.parse`: whole numbers written as `1.0` read as `1`.
pub fn js_parse(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok().map(normalize)
}

fn write_json(v: &Value, indent: usize, depth: usize, out: &mut String) {
    let pad = |out: &mut String, d: usize| {
        if indent > 0 {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', indent * d));
        }
    };
    match v {
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            if f.is_finite() {
                out.push_str(&crate::transfer::js::number_text(n));
            } else {
                out.push_str("null");
            }
        }
        Value::String(_) | Value::Bool(_) | Value::Null => {
            out.push_str(&serde_json::to_string(v).unwrap_or_default())
        }
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Object(m) if m.is_empty() => out.push_str("{}"),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(out, depth + 1);
                write_json(x, indent, depth + 1, out);
            }
            pad(out, depth);
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(out, depth + 1);
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                if indent > 0 {
                    out.push(' ');
                }
                write_json(x, indent, depth + 1, out);
            }
            pad(out, depth);
            out.push('}');
        }
    }
}

/// `JSON.stringify(value, null, indent)` with JavaScript's numbers.
pub fn js_json(v: &Value, indent: usize) -> String {
    let mut out = String::new();
    write_json(v, indent, 0, &mut out);
    out
}

fn get<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    v.and_then(|v| v.as_object()).and_then(|m| m.get(key))
}

fn get_str<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a str> {
    get(v, key).and_then(Value::as_str)
}

fn obj_of(v: Option<&Value>) -> Map<String, Value> {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

fn list(v: Option<&Value>) -> Vec<&Value> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

/// `a || b` on optional values.
fn or<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    match a {
        Some(v) if truthy(v) => a,
        _ => b,
    }
}

// ---------------------------------------------------------------------------
// {{var}} masking

const SENTINEL: char = '\u{E000}';

/// `maskJsonInterpolations`: `{{var}}` tokens become sentinels so the text
/// parses as JSON. Returns the masked text and the tokens.
pub fn mask(text: &str, prefix: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut vars = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            let mut slashes = 0;
            let mut j = i;
            while j > 0 && chars[j - 1] == '\\' {
                slashes += 1;
                j -= 1;
            }
            if slashes % 2 == 0 {
                in_string = !in_string;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '{' && chars.get(i + 1) == Some(&'{') {
            let end = (i + 2..chars.len().saturating_sub(1))
                .find(|&k| chars[k] == '}' && chars[k + 1] == '}');
            if let Some(end) = end {
                let token: String = chars[i..end + 2].iter().collect();
                let idx = vars.len();
                vars.push(token);
                if in_string {
                    out.push_str(&format!("{SENTINEL}{prefix}_S_{idx}{SENTINEL}"));
                } else {
                    out.push_str(&format!("\"{SENTINEL}{prefix}_V_{idx}{SENTINEL}\""));
                }
                i = end + 2;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    (out, vars)
}

/// `unmaskJsonInterpolations`.
pub fn unmask(text: &str, vars: &[String], prefix: &str) -> String {
    let value = regex::Regex::new(&format!("\"{SENTINEL}{prefix}_V_(\\d+){SENTINEL}\""))
        .expect("valid pattern");
    let string = regex::Regex::new(&format!("{SENTINEL}{prefix}_S_(\\d+){SENTINEL}"))
        .expect("valid pattern");
    let restore = |caps: &regex::Captures| -> String {
        caps[1]
            .parse::<usize>()
            .ok()
            .and_then(|n| vars.get(n))
            .cloned()
            .unwrap_or_else(|| caps[0].to_owned())
    };
    let first = value.replace_all(text, restore);
    string.replace_all(&first, restore).into_owned()
}

fn is_masked_bare_variable(v: &Value) -> bool {
    let Some(s) = v.as_str() else {
        return false;
    };
    let Some(inner) = s
        .strip_prefix(SENTINEL)
        .and_then(|s| s.strip_suffix(SENTINEL))
    else {
        return false;
    };
    let Some((head, n)) = inner.rsplit_once("_V_") else {
        return false;
    };
    !head.is_empty()
        && head.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
}

// ---------------------------------------------------------------------------
// JSON value merge

fn without_undeclared(user: &Value, declared: Option<&Node>, shape_open: bool) -> Value {
    if shape_open {
        return user.clone();
    }
    if let Value::Array(a) = user {
        if schema::items_leave_shape_open(declared) {
            return user.clone();
        }
        let items = schema::items(declared);
        return Value::Array(
            a.iter()
                .map(|x| without_undeclared(x, items.as_ref(), false))
                .collect(),
        );
    }
    let Value::Object(m) = user else {
        return user.clone();
    };
    if schema::declared_keys(declared).is_empty() {
        return user.clone();
    }
    let mut out = Map::new();
    for (k, v) in m {
        if schema::declares_key(declared, k) {
            let child = schema::child(declared, k);
            out.insert(
                k.clone(),
                without_undeclared(
                    v,
                    child.as_ref(),
                    schema::key_leaves_shape_open(declared, k),
                ),
            );
        }
    }
    Value::Object(out)
}

fn node_type_changed(user: &Value, spec: &Value, declared: Option<&Node>) -> bool {
    if user.is_null() {
        return false;
    }
    let structured = user.is_object() || user.is_array();
    if structured && schema::declares_only_scalars(declared) {
        return true;
    }
    if schema::declares_type_of(declared, user) {
        return false;
    }
    if spec.is_object() {
        return !user.is_object();
    }
    if spec.is_array() {
        return !user.is_array();
    }
    structured && declared.is_none()
}

/// `mergeJsonValues`.
pub fn merge_json_values(
    user: &Value,
    spec: &Value,
    preserve: bool,
    declared: Option<&Node>,
    shape_open: bool,
    restore: bool,
) -> Value {
    if !preserve {
        return spec.clone();
    }
    if shape_open {
        return if restore
            && !is_masked_bare_variable(user)
            && schema::no_alternative_allows(declared, user)
        {
            spec.clone()
        } else {
            user.clone()
        };
    }
    if restore && !is_masked_bare_variable(user) && node_type_changed(user, spec, declared) {
        return spec.clone();
    }
    match (user, spec) {
        (Value::Object(u), Value::Object(s)) => {
            if s.is_empty() {
                return without_undeclared(user, declared, false);
            }
            let other = schema::other_alternative_keys(declared, user);
            let missing = if restore {
                schema::missing_discriminator(declared, user)
            } else {
                None
            };
            let mut out = Map::new();
            for (k, sv) in s {
                if let Some(uv) = u.get(k) {
                    let child = schema::child(declared, k);
                    out.insert(
                        k.clone(),
                        merge_json_values(
                            uv,
                            sv,
                            preserve,
                            child.as_ref(),
                            schema::key_leaves_shape_open(declared, k),
                            restore,
                        ),
                    );
                } else if missing.as_ref().is_some_and(|(p, _)| p == k) {
                    out.insert(
                        k.clone(),
                        missing.as_ref().map(|(_, v)| v.clone()).unwrap_or_default(),
                    );
                } else if !other.contains(k) {
                    out.insert(k.clone(), sv.clone());
                }
            }
            for (k, uv) in u {
                if !s.contains_key(k) && schema::declares_key(declared, k) {
                    let child = schema::child(declared, k);
                    out.insert(
                        k.clone(),
                        without_undeclared(
                            uv,
                            child.as_ref(),
                            schema::key_leaves_shape_open(declared, k),
                        ),
                    );
                }
            }
            Value::Object(out)
        }
        (Value::Array(u), Value::Array(s)) => {
            let open = schema::items_leave_shape_open(declared);
            if u.is_empty() {
                return if open { user.clone() } else { spec.clone() };
            }
            let Some(template) = s.first() else {
                return user.clone();
            };
            let items = schema::items(declared);
            Value::Array(
                u.iter()
                    .map(|x| {
                        merge_json_values(x, template, preserve, items.as_ref(), open, restore)
                    })
                    .collect(),
            )
        }
        _ => user.clone(),
    }
}

/// `mergeJsonBody`.
pub fn merge_json_body(
    user_body: Option<&Value>,
    spec_body: Option<&Value>,
    preserve: bool,
    declared: Option<&Node>,
    restore: bool,
) -> Option<Value> {
    let user_json = get_str(user_body, "json").filter(|s| !s.is_empty());
    let Some(user_json) = user_json.filter(|_| preserve) else {
        return spec_body.cloned();
    };
    let with_json = |json: &str| {
        let mut m = obj_of(spec_body);
        m.insert("mode".into(), "json".into());
        m.insert("json".into(), json.into());
        Some(Value::Object(m))
    };
    let Some(spec_json) = get(spec_body, "json").filter(|v| truthy(v)) else {
        return with_json(user_json);
    };
    let spec_json = string_of(spec_json);
    let (u_masked, u_vars) = mask(user_json, "BRU_U");
    let (s_masked, s_vars) = mask(&spec_json, "BRU_S");
    let (Some(u), Some(s)) = (js_parse(&u_masked), js_parse(&s_masked)) else {
        return user_body.cloned();
    };
    if restore && u.is_null() {
        return spec_body.cloned();
    }
    let merged = merge_json_values(&u, &s, preserve, declared, false, restore);
    if restore && merged == u {
        return with_json(user_json);
    }
    let json = js_json(&merged, 2);
    let json = unmask(&json, &u_vars, "BRU_U");
    let json = unmask(&json, &s_vars, "BRU_S");
    with_json(&json)
}

// ---------------------------------------------------------------------------
// Field lists (params, headers, form fields)

const MULTIPART_FIELD_TYPES: [&str; 2] = ["text", "file"];

fn field_type(v: &Value) -> Option<&str> {
    v.get("type").and_then(Value::as_str)
}

fn merge_field_entry(spec: &Value, user: &Value, previous: Option<&Value>, restore: bool) -> Value {
    let enabled = match user.get("enabled") {
        Some(v) if !v.is_null() => Some(v.clone()),
        _ => spec.get("enabled").cloned(),
    };
    let set_enabled = |out: &mut Map<String, Value>| match &enabled {
        Some(v) => {
            out.insert("enabled".into(), v.clone());
        }
        None => {
            out.shift_remove("enabled");
        }
    };
    let (st, ut) = (field_type(spec), field_type(user));
    let type_differs = st.is_some_and(|t| MULTIPART_FIELD_TYPES.contains(&t))
        && ut.is_some_and(|t| MULTIPART_FIELD_TYPES.contains(&t))
        && st != ut;
    let description = if restore {
        or(user.get("description"), spec.get("description"))
    } else {
        or(spec.get("description"), user.get("description"))
    };
    let mut out = obj_of(Some(spec));
    let notes = |out: &mut Map<String, Value>| {
        if let Some(d) = description {
            out.insert("description".into(), d.clone());
        }
        if let Some(a) = user.get("annotations") {
            out.insert("annotations".into(), a.clone());
        }
    };
    if type_differs && (restore || previous.is_some_and(|p| field_type(p) != st)) {
        set_enabled(&mut out);
        notes(&mut out);
        return Value::Object(out);
    }
    if type_differs {
        out.insert("type".into(), ut.unwrap_or_default().into());
    }
    out.insert(
        "value".into(),
        user.get("value").cloned().unwrap_or(Value::Null),
    );
    if user.get("value").is_none() {
        // `value: undefined` drops out of the written object.
        out.shift_remove("value");
    }
    set_enabled(&mut out);
    if let Some(ct) = user.get("contentType") {
        out.insert("contentType".into(), ct.clone());
    }
    notes(&mut out);
    Value::Object(out)
}

/// How entries of a list pair up: params by type and name, headers by
/// lower-case name, form fields by name.
#[derive(Clone, Copy)]
pub enum KeyOf {
    Name,
    Param,
    Header,
}

impl KeyOf {
    fn of(self, v: &Value) -> String {
        let name = v.get("name").map_or_else(|| "undefined".into(), string_of);
        match self {
            Self::Name => name,
            Self::Param => format!(
                "{} {name}",
                if field_type(v) == Some("path") {
                    "path"
                } else {
                    "query"
                }
            ),
            Self::Header => name.to_lowercase(),
        }
    }
}

/// `mergeFieldListPreserving`.
pub fn merge_field_list(
    spec_items: Option<&Value>,
    existing_items: Option<&Value>,
    preserve: bool,
    previous_items: Option<&[&Value]>,
    key_of: KeyOf,
    declared: Option<&Node>,
    restore: bool,
) -> Vec<Value> {
    if !preserve {
        return list(spec_items).into_iter().cloned().collect();
    }
    let spec: Vec<&Value> = list(spec_items)
        .into_iter()
        .filter(|v| v.is_object())
        .collect();
    let existing: Vec<&Value> = list(existing_items)
        .into_iter()
        .filter(|v| v.is_object())
        .collect();
    let previous: Option<Vec<&Value>> =
        previous_items.map(|p| p.iter().copied().filter(|v| v.is_object()).collect());
    let value_of = |v: &Value| v.get("value").cloned();
    let same = |a: &Value, b: &Value| key_of.of(a) == key_of.of(b) && value_of(a) == value_of(b);
    let count = |l: &[&Value], key: &str| l.iter().filter(|e| key_of.of(e) == key).count();
    let enum_in_spec = |key: &str| count(&spec, key) > 1;
    let enum_like =
        |key: &str| enum_in_spec(key) || previous.as_ref().is_some_and(|p| count(p, key) > 1);
    let enabled = |v: &Value| v.get("enabled").is_some_and(truthy);
    let has_enabled = |key: &str| existing.iter().any(|e| key_of.of(e) == key && enabled(e));
    let dropped = |e: &Value| {
        previous
            .as_ref()
            .is_some_and(|p| p.iter().any(|x| same(x, e)))
            && !spec.iter().any(|s| same(s, e))
    };
    let mut pairs: HashMap<usize, usize> = HashMap::new();
    let mut used: HashSet<usize> = HashSet::new();
    for (index, s) in spec.iter().enumerate() {
        let key = key_of.of(s);
        let found = existing.iter().enumerate().find(|(j, e)| {
            !used.contains(j)
                && same(e, s)
                && (enabled(e) || enum_in_spec(&key) || !has_enabled(&key))
        });
        if let Some((j, _)) = found {
            pairs.insert(index, j);
            used.insert(j);
        }
    }
    for (index, s) in spec.iter().enumerate() {
        if pairs.contains_key(&index) {
            continue;
        }
        let key = key_of.of(s);
        let candidates: Vec<usize> = existing
            .iter()
            .enumerate()
            .filter(|(j, e)| {
                !used.contains(j) && key_of.of(e) == key && !(enum_in_spec(&key) && dropped(e))
            })
            .map(|(j, _)| j)
            .collect();
        let next = candidates
            .iter()
            .copied()
            .find(|j| enabled(existing[*j]))
            .or_else(|| candidates.first().copied());
        if let Some(j) = next {
            pairs.insert(index, j);
            used.insert(j);
        }
    }
    let spec_keys: HashSet<String> = spec.iter().map(|s| key_of.of(s)).collect();
    let kept: Vec<Value> = existing
        .iter()
        .enumerate()
        .filter(|(j, e)| {
            !used.contains(j)
                && !spec_keys.contains(&key_of.of(e))
                && schema::declares_key(declared, &key_of.of(e))
        })
        .map(|(_, e)| (*e).clone())
        .collect();
    let user_keys: HashSet<String> = used.iter().map(|j| key_of.of(existing[*j])).collect();
    let mut merged: Vec<Value> = spec
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let key = key_of.of(s);
            match pairs.get(&index) {
                None if enum_like(&key) && user_keys.contains(&key) => {
                    let mut m = obj_of(Some(s));
                    m.insert("enabled".into(), false.into());
                    Value::Object(m)
                }
                None => (*s).clone(),
                Some(j) => {
                    let prev = previous
                        .as_ref()
                        .and_then(|p| p.iter().find(|e| key_of.of(e) == key).copied());
                    merge_field_entry(s, existing[*j], prev, restore)
                }
            }
        })
        .collect();
    merged.extend(kept);
    merged
}

/// `parseQueryParams` without decoding.
fn parse_query(query: &str) -> Vec<(String, Option<String>)> {
    if query.is_empty() {
        return vec![];
    }
    let query = query.split('#').next().unwrap_or("");
    query
        .split('&')
        .filter_map(|pair| {
            let mut parts = pair.split('=');
            let name = parts.next().unwrap_or("");
            if name.is_empty() {
                return None;
            }
            let value = pair
                .contains('=')
                .then(|| parts.collect::<Vec<_>>().join("="));
            Some((name.to_owned(), value))
        })
        .collect()
}

/// `urlWithQueryParams`: the spec URL with a query string of the enabled
/// query params, written as the user wrote them where they match.
fn url_with_query(url: &Value, params: &[Value], user_url: Option<&Value>) -> Value {
    let Some(url) = url.as_str() else {
        return url.clone();
    };
    let base = url.split('?').next().unwrap_or("");
    let mut written: Vec<(String, Option<String>)> = match user_url.and_then(Value::as_str) {
        Some(u) if u.contains('?') => parse_query(&u[u.find('?').unwrap_or(0) + 1..]),
        _ => vec![],
    };
    let text_or_empty = |v: Option<&Value>| {
        v.filter(|v| !v.is_null())
            .map_or_else(String::new, string_of)
    };
    let parts: Vec<String> = params
        .iter()
        .filter(|p| p.get("enabled").is_some_and(truthy) && field_type(p) == Some("query"))
        .filter_map(|p| {
            let name = p.get("name");
            let value = p.get("value");
            let index = written.iter().position(|(n, v)| {
                name.and_then(Value::as_str) == Some(n.as_str())
                    && v.clone().unwrap_or_default() == text_or_empty(value)
            });
            let (name, value) = match index {
                Some(i) => {
                    let (n, v) = written.remove(i);
                    (Value::String(n), v.map(Value::String))
                }
                None => (
                    name.cloned().unwrap_or(Value::Null),
                    value.filter(|v| !v.is_null()).cloned(),
                ),
            };
            let name = name.as_str().filter(|n| !n.trim().is_empty())?.to_owned();
            Some(match value {
                None => name,
                Some(v) => format!("{name}={}", string_of(&v)),
            })
        })
        .collect();
    let query = parts.join("&");
    if query.is_empty() {
        base.into()
    } else {
        format!("{base}?{query}").into()
    }
}

/// `mergeAuth`: the spec's fields under the user's values of the same mode.
pub fn merge_auth(user: Option<&Value>, spec: Option<&Value>, preserve: bool) -> Option<Value> {
    if !preserve {
        return spec.cloned();
    }
    let user_mode = get_str(user, "mode").unwrap_or("none");
    let spec_mode = get_str(spec, "mode").unwrap_or("none");
    if user_mode != spec_mode || spec_mode == "none" || spec_mode == "inherit" {
        return spec.cloned();
    }
    let Some(user_sub) = get(user, spec_mode).filter(|v| !v.is_null()) else {
        return spec.cloned();
    };
    let mut sub = obj_of(get(spec, spec_mode));
    for (k, v) in obj_of(Some(user_sub)) {
        sub.insert(k, v);
    }
    let mut out = obj_of(spec);
    out.insert(spec_mode.into(), Value::Object(sub));
    Some(Value::Object(out))
}

const RAW_BODY_MODES: [&str; 3] = ["xml", "text", "sparql"];

/// `normalizeLineEndings(text).trim()`.
fn comparable(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned()
}

fn text_of(v: Option<&Value>) -> String {
    v.and_then(Value::as_str)
        .map(comparable)
        .unwrap_or_default()
}

fn text_differs(a: Option<&Value>, b: Option<&Value>) -> bool {
    text_of(a) != text_of(b)
}

fn name_and_docs(item: Option<&Value>) -> [Option<&Value>; 2] {
    [get(item, "name"), get(get(item, "request"), "docs")]
}

/// `changedNameAndDocs`: "name" and "docs" where the two items differ.
pub fn changed_name_and_docs(from: Option<&Value>, to: Option<&Value>) -> Vec<&'static str> {
    let (a, b) = (name_and_docs(from), name_and_docs(to));
    ["name", "docs"]
        .into_iter()
        .enumerate()
        .filter(|(i, _)| text_differs(a[*i], b[*i]))
        .map(|(_, f)| f)
        .collect()
}

/// `nameAndDocsFromSpec`: what the spec changed since the last sync and the
/// item does not already have.
pub fn name_and_docs_from_spec(
    previous: Option<&Value>,
    spec: Option<&Value>,
    item: Option<&Value>,
) -> Vec<&'static str> {
    let (p, s, o) = (
        name_and_docs(previous),
        name_and_docs(spec),
        name_and_docs(item),
    );
    ["name", "docs"]
        .into_iter()
        .enumerate()
        .filter(|(i, _)| {
            p[*i].is_some_and(Value::is_string)
                && text_differs(p[*i], s[*i])
                && text_differs(o[*i], s[*i])
        })
        .map(|(_, f)| f)
        .collect()
}

fn merge_raw_body(user: &Value, spec: Option<&Value>, mode: &str, previous: &Value) -> Value {
    let mut out = obj_of(Some(user));
    let user_text = user.get(mode);
    let Some(text) = user_text.and_then(Value::as_str) else {
        if !user_text.is_some_and(truthy) {
            match get(spec, mode) {
                Some(v) => out.insert(mode.into(), v.clone()),
                None => out.shift_remove(mode),
            };
        }
        return Value::Object(out);
    };
    let previous_text = (get_str(Some(previous), "mode") == Some(mode))
        .then(|| get_str(Some(previous), mode))
        .flatten();
    if text.trim().is_empty() || previous_text.is_some_and(|p| comparable(p) == comparable(text)) {
        match get(spec, mode) {
            Some(v) => out.insert(mode.into(), v.clone()),
            None => out.shift_remove(mode),
        };
    }
    Value::Object(out)
}

/// `mergeBody`.
pub fn merge_body(
    user: Option<&Value>,
    spec: Option<&Value>,
    preserve: bool,
    previous: Option<&Value>,
    declared: Option<&Node>,
    restore: bool,
) -> Option<Value> {
    let (Some(user), Some(spec_v)) = (user.filter(|_| preserve), spec) else {
        return spec.cloned();
    };
    if user.is_null() || spec_v.is_null() {
        return spec.cloned();
    }
    let spec_mode = get_str(spec, "mode").unwrap_or("none");
    let user_mode = get_str(Some(user), "mode").unwrap_or("none");
    if spec_mode != user_mode {
        return spec.cloned();
    }
    match spec_mode {
        "json" => merge_json_body(Some(user), spec, preserve, declared, restore),
        "formUrlEncoded" | "multipartForm" => {
            let prev = previous.map(|p| list(get(Some(p), spec_mode)));
            let fields = merge_field_list(
                get(spec, spec_mode),
                get(Some(user), spec_mode),
                preserve,
                prev.as_deref(),
                KeyOf::Name,
                declared,
                restore,
            );
            let mut out = obj_of(spec);
            out.insert(spec_mode.into(), Value::Array(fields));
            Some(Value::Object(out))
        }
        "graphql" => {
            let mut out = obj_of(Some(user));
            let graphql = or(get(Some(user), "graphql"), get(spec, "graphql"));
            out.insert("graphql".into(), Value::Object(obj_of(graphql)));
            Some(Value::Object(out))
        }
        mode if previous.is_some() && RAW_BODY_MODES.contains(&mode) => Some(merge_raw_body(
            user,
            spec,
            mode,
            previous.unwrap_or(&Value::Null),
        )),
        _ => Some(user.clone()),
    }
}

fn has_saved_block(block: Option<&Value>) -> bool {
    match block {
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(Value::Object(_)) => true,
        _ => false,
    }
}

/// `mergeWithUserValues`: the spec entries with the user's `enabled` where
/// name and value match.
fn merge_with_user_values(spec: Option<&Value>, existing: Option<&Value>) -> Vec<Value> {
    list(spec)
        .into_iter()
        .map(|s| {
            let found = list(existing)
                .into_iter()
                .find(|e| e.get("name") == s.get("name") && e.get("value") == s.get("value"));
            match found {
                Some(e) => {
                    let mut m = obj_of(Some(s));
                    m.insert(
                        "enabled".into(),
                        e.get("enabled").cloned().unwrap_or(Value::Null),
                    );
                    if e.get("enabled").is_none() {
                        m.shift_remove("enabled");
                    }
                    Value::Object(m)
                }
                None => s.clone(),
            }
        })
        .collect()
}

/// Options of [`merge_spec_into_request`].
#[derive(Clone, Copy, Default)]
pub struct MergeOptions<'a, 'b> {
    pub full_reset: bool,
    pub preserve: bool,
    pub previous: Option<&'a Value>,
    pub declared: Option<&'b Node<'b>>,
    pub restore: bool,
}

/// `mergeSpecIntoRequest`: the request item a sync (or a reset) writes.
pub fn merge_spec_into_request(existing: &Value, spec_item: &Value, o: MergeOptions) -> Value {
    let ex_req = existing.get("request");
    let sp_req = spec_item.get("request");
    let mut item = obj_of(Some(existing));
    let mut req = obj_of(ex_req);
    let set = |m: &mut Map<String, Value>, k: &str, v: Option<Value>| match v {
        Some(v) => {
            m.insert(k.into(), v);
        }
        None => {
            m.shift_remove(k);
        }
    };
    if o.full_reset {
        set(&mut item, "name", spec_item.get("name").cloned());
        for k in ["url", "method", "body", "auth", "docs"] {
            set(&mut req, k, get(sp_req, k).cloned());
        }
        req.insert(
            "params".into(),
            Value::Array(merge_with_user_values(
                get(sp_req, "params"),
                get(ex_req, "params"),
            )),
        );
        req.insert(
            "headers".into(),
            Value::Array(merge_with_user_values(
                get(sp_req, "headers"),
                get(ex_req, "headers"),
            )),
        );
        item.insert("request".into(), Value::Object(req));
        return Value::Object(item);
    }
    let previous_request = o.previous.map(|p| {
        p.get("request")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()))
    });
    let prev_list = |key: &str| previous_request.as_ref().map(|p| list(get(Some(p), key)));
    let params = merge_field_list(
        get(sp_req, "params"),
        get(ex_req, "params"),
        o.preserve,
        prev_list("params").as_deref(),
        KeyOf::Param,
        None,
        o.restore,
    );
    let from_spec = name_and_docs_from_spec(o.previous, Some(spec_item), Some(existing));
    let in_spec_mode = |ex: Option<&Value>, sp: Option<&Value>| -> Option<Value> {
        match (ex, sp) {
            (Some(e @ Value::Object(_)), Some(s @ Value::Object(_)))
                if o.restore
                    && s.get("mode")
                        .and_then(Value::as_str)
                        .is_some_and(|m| has_saved_block(e.get(m))) =>
            {
                let mut m = obj_of(Some(e));
                m.insert("mode".into(), s.get("mode").cloned().unwrap_or(Value::Null));
                Some(Value::Object(m))
            }
            _ => ex.cloned(),
        }
    };
    let with_other_mode_blocks = |merged: Option<Value>, ex: Option<&Value>| -> Option<Value> {
        match (merged, ex) {
            (Some(Value::Object(mut m)), Some(Value::Object(e))) if o.restore => {
                let mode = m.get("mode").and_then(Value::as_str).map(str::to_owned);
                for (k, v) in e {
                    if k != "mode" && Some(k.as_str()) != mode.as_deref() {
                        m.insert(k.clone(), v.clone());
                    }
                }
                Some(Value::Object(m))
            }
            (merged, _) => merged,
        }
    };
    let ex_body = get(ex_req, "body");
    let ex_auth = get(ex_req, "auth");
    let previous_body = previous_request.as_ref().map(|p| {
        p.get("body")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()))
    });
    let body_in = in_spec_mode(ex_body, get(sp_req, "body"));
    let body = merge_body(
        body_in.as_ref(),
        get(sp_req, "body"),
        o.preserve,
        previous_body.as_ref(),
        o.declared,
        o.restore,
    );
    let auth_in = in_spec_mode(ex_auth, get(sp_req, "auth"));
    let auth = merge_auth(auth_in.as_ref(), get(sp_req, "auth"), o.preserve);
    if from_spec.contains(&"name") {
        set(&mut item, "name", spec_item.get("name").cloned());
    }
    let url = get(sp_req, "url").cloned().unwrap_or(Value::Null);
    let url = if o.preserve {
        url_with_query(&url, &params, get(ex_req, "url"))
    } else {
        url
    };
    if url.is_null() && get(sp_req, "url").is_none() {
        req.shift_remove("url");
    } else {
        req.insert("url".into(), url);
    }
    if from_spec.contains(&"docs") {
        set(&mut req, "docs", get(sp_req, "docs").cloned());
    }
    set(&mut req, "method", get(sp_req, "method").cloned());
    set(&mut req, "body", with_other_mode_blocks(body, ex_body));
    set(&mut req, "auth", with_other_mode_blocks(auth, ex_auth));
    req.insert("params".into(), Value::Array(params));
    let prev_headers = prev_list("headers");
    req.insert(
        "headers".into(),
        Value::Array(merge_field_list(
            get(sp_req, "headers"),
            get(ex_req, "headers"),
            o.preserve,
            prev_headers.as_deref(),
            KeyOf::Header,
            None,
            o.restore,
        )),
    );
    item.insert("request".into(), Value::Object(req));
    Value::Object(item)
}

// ---------------------------------------------------------------------------
// Comparison

fn extract_json_keys(v: &Value, prefix: &str, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                let full = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                out.push(full.clone());
                extract_json_keys(x, &full, out);
            }
        }
        Value::Array(a) if !a.is_empty() => extract_json_keys(&a[0], &format!("{prefix}[]"), out),
        _ => {}
    }
}

fn json_keys(v: &Value) -> Vec<String> {
    let mut out = vec![];
    extract_json_keys(v, "", &mut out);
    out.sort();
    out
}

fn json_type_changed(
    user: &Value,
    spec: &Value,
    declared: Option<&Node>,
    shape_open: bool,
) -> bool {
    if shape_open {
        return schema::no_alternative_allows(declared, user);
    }
    if node_type_changed(user, spec, declared) {
        return true;
    }
    match (user, spec) {
        (Value::Object(u), Value::Object(s)) => s.iter().any(|(k, sv)| {
            u.get(k).is_some_and(|uv| {
                let child = schema::child(declared, k);
                json_type_changed(
                    uv,
                    sv,
                    child.as_ref(),
                    schema::key_leaves_shape_open(declared, k),
                )
            })
        }),
        (Value::Array(u), Value::Array(s)) => {
            !s.is_empty() && {
                let items = schema::items(declared);
                let open = schema::items_leave_shape_open(declared);
                u.iter()
                    .any(|x| json_type_changed(x, &s[0], items.as_ref(), open))
            }
        }
        _ => false,
    }
}

/// What `compareRequestFields` found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    pub has_diff: bool,
    pub changes: Vec<String>,
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

/// `compareRequestFields`: params, headers, body mode, auth mode, form
/// field names and JSON body keys. With `kept_by_sync`, `actual` is the
/// user's request and what a Preserve values sync keeps is no change.
pub fn compare_request_fields(
    spec: &Value,
    actual: &Value,
    kept_by_sync: bool,
    declared: Option<&Node>,
) -> Comparison {
    let param_keys = |r: &Value| {
        sorted(
            list(r.get("params"))
                .into_iter()
                .map(|p| {
                    format!(
                        "{}:{}",
                        p.get("name").map_or_else(|| "undefined".into(), string_of),
                        or(p.get("type"), None).map_or_else(|| "query".into(), string_of)
                    )
                })
                .collect(),
        )
    };
    let names = |l: Vec<&Value>| -> Vec<String> {
        sorted(
            l.into_iter()
                .map(|h| h.get("name").map_or_else(|| "undefined".into(), string_of))
                .collect(),
        )
    };
    let (spec_params, actual_params) = (param_keys(spec), param_keys(actual));
    let spec_headers = names(list(spec.get("headers")));
    let actual_headers = names(list(actual.get("headers")));
    let params_diff = spec_params != actual_params;
    let headers_diff = spec_headers != actual_headers;
    let mode = |r: &Value, k: &str| {
        or(get(r.get(k), "mode"), None).map_or_else(|| "none".into(), string_of)
    };
    let (spec_body_mode, actual_body_mode) = (mode(spec, "body"), mode(actual, "body"));
    let body_diff = spec_body_mode != actual_body_mode;
    let (spec_auth_mode, actual_auth_mode) = (mode(spec, "auth"), mode(actual, "auth"));
    let auth_diff = spec_auth_mode != actual_auth_mode;
    let mut form_diff = false;
    let mut spec_form: Vec<String> = vec![];
    let mut actual_form: Vec<String> = vec![];
    if !body_diff && (spec_body_mode == "formUrlEncoded" || spec_body_mode == "multipartForm") {
        let spec_fields = list(get(spec.get("body"), &spec_body_mode));
        let actual_fields: Vec<&Value> = list(get(actual.get("body"), &spec_body_mode))
            .into_iter()
            .filter(|f| {
                let name = f.get("name");
                !(kept_by_sync
                    && !spec_fields.iter().any(|s| s.get("name") == name)
                    && schema::declares_key(
                        declared,
                        &name.map_or_else(|| "undefined".into(), string_of),
                    ))
            })
            .collect();
        let label = |f: &Value| {
            let name = f.get("name").map_or_else(|| "undefined".into(), string_of);
            if spec_body_mode == "multipartForm" {
                format!(
                    "{name}:{}",
                    or(f.get("type"), None).map_or_else(|| "text".into(), string_of)
                )
            } else {
                name
            }
        };
        spec_form = sorted(spec_fields.iter().map(|f| label(f)).collect());
        actual_form = sorted(actual_fields.iter().map(|f| label(f)).collect());
        form_diff = spec_form != actual_form;
    }
    let mut json_diff = false;
    if !body_diff && spec_body_mode == "json" {
        let parse = |r: &Value| -> Result<Option<Value>, ()> {
            match get(r.get("body"), "json").filter(|v| truthy(v)) {
                None => Ok(None),
                Some(v) => js_parse(&string_of(v)).map(Some).ok_or(()),
            }
        };
        if let (Ok(spec_json), Ok(actual_json)) = (parse(spec), parse(actual)) {
            match (&spec_json, &actual_json) {
                (Some(s), Some(a)) => {
                    let expected = if kept_by_sync {
                        merge_json_values(a, s, true, declared, false, false)
                    } else {
                        s.clone()
                    };
                    json_diff = json_keys(&expected) != json_keys(a)
                        || (kept_by_sync && json_type_changed(a, s, declared, false));
                }
                (s, a) if s.is_none() != a.is_none() => {
                    json_diff = !(kept_by_sync && s.is_none());
                }
                _ => {}
            }
        }
    }
    let has_diff = params_diff || headers_diff || body_diff || auth_diff || form_diff || json_diff;
    let mut changes = vec![];
    if has_diff {
        let count = |a: &[String], b: &[String]| a.iter().filter(|x| !b.contains(x)).count();
        if params_diff {
            let added = count(&actual_params, &spec_params);
            let removed = count(&spec_params, &actual_params);
            if added > 0 {
                changes.push(format!("+{added} params"));
            }
            if removed > 0 {
                changes.push(format!("-{removed} params"));
            }
        }
        if headers_diff {
            let added = count(&actual_headers, &spec_headers);
            let removed = count(&spec_headers, &actual_headers);
            if added > 0 {
                changes.push(format!("+{added} headers"));
            }
            if removed > 0 {
                changes.push(format!("-{removed} headers"));
            }
        }
        if body_diff {
            changes.push(format!("body: {actual_body_mode}"));
        }
        if auth_diff {
            changes.push(format!("auth: {actual_auth_mode}"));
        }
        if form_diff {
            let added = count(&actual_form, &spec_form);
            let removed = count(&spec_form, &actual_form);
            if added > 0 {
                changes.push(format!("+{added} form fields"));
            }
            if removed > 0 {
                changes.push(format!("-{removed} form fields"));
            }
        }
        if json_diff {
            changes.push("body schema".into());
        }
    }
    Comparison { has_diff, changes }
}
