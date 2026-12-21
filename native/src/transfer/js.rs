//! Small JavaScript semantics the converters lean on: truthiness, `String()`
//! of a JSON value and lodash's `get`.
use serde_json::{Map, Value};

/// JavaScript truthiness of a JSON value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `Value` at a key, with missing read as null.
pub fn at<'a>(v: &'a Value, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    v.get(key).unwrap_or(&NULL)
}

/// lodash `get` along a dotted path.
pub fn path<'a>(v: &'a Value, keys: &str) -> &'a Value {
    keys.split('.').fold(v, |v, k| match v {
        Value::Array(a) => k
            .parse::<usize>()
            .ok()
            .and_then(|i| a.get(i))
            .unwrap_or(&Value::Null),
        _ => at(v, k),
    })
}

/// JavaScript `String(number)`.
pub fn number_text(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    let f = n.as_f64().unwrap_or(0.0);
    if f.fract() == 0.0 && f.abs() < 1e21 {
        return format!("{f:.0}");
    }
    let text = format!("{f}");
    if f.abs() >= 1e21 || (f != 0.0 && f.abs() < 1e-6) {
        // JS writes these with an exponent; Rust's {:e} is close enough.
        let e = format!("{f:e}");
        return match e.split_once('e') {
            Some((m, x)) if !x.starts_with('-') => format!("{m}e+{x}"),
            _ => e,
        };
    }
    text
}

/// JavaScript `String(value)` for a scalar, or JSON text for objects.
pub fn string_of(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_text(n),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                other => string_of(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `JSON.stringify(value, null, indent)` with JavaScript's spacing.
pub fn stringify(v: &Value, indent: usize) -> String {
    if indent == 0 {
        return serde_json::to_string(v).unwrap_or_default();
    }
    let mut out = Vec::new();
    let pad = vec![b' '; indent];
    let formatter = serde_json::ser::PrettyFormatter::with_indent(&pad);
    let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
    use serde::Serialize;
    let _ = v.serialize(&mut ser);
    String::from_utf8(out).unwrap_or_default()
}

/// `toDisplayString(value, fallback, indentation)` from @usebruno/common.
pub fn display_string(v: &Value, fallback: &str, indent: usize) -> String {
    match v {
        Value::Null => fallback.into(),
        Value::String(s) if s.is_empty() => fallback.into(),
        Value::String(s) => s.clone(),
        Value::Object(_) | Value::Array(_) => stringify(v, indent),
        other => string_of(other),
    }
}

/// Postman's `ensureString`: objects stay on one line.
pub fn ensure_string(v: &Value) -> String {
    display_string(v, "", 0)
}

pub fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (k, v) in pairs {
        map.insert(k.into(), v);
    }
    Value::Object(map)
}

/// An object's entries in order, or none for other values.
pub fn entries(v: &Value) -> Vec<(&String, &Value)> {
    v.as_object()
        .map(|m| m.iter().collect())
        .unwrap_or_default()
}

/// lodash `each` over an array (objects iterate their values).
pub fn items(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(m) => m.values().collect(),
        _ => vec![],
    }
}
