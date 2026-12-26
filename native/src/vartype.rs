//! Bruno variable data types (`@number`, `@boolean`, `@object`) as
//! `parseValueByDataType` and `validateVariableType` in @usebruno/common
//! apply them: a value that does not convert stays the original string.
use serde_json::Value;

/// A value converted to its data type, as JavaScript holds it.
#[derive(Debug, PartialEq)]
enum Typed {
    Number(f64),
    Boolean(bool),
    Object(Value),
}

/// The typed value of `value`, or None when it stays a string: the implicit
/// string type, an unknown type, or a value that does not convert.
fn coerce(value: &str, data_type: &str) -> Option<Typed> {
    match data_type {
        "number" => number(value.trim()).map(Typed::Number),
        "boolean" => match value {
            "true" => Some(Typed::Boolean(true)),
            "false" => Some(Typed::Boolean(false)),
            _ => None,
        },
        "object" => {
            let text = value.trim();
            if text.is_empty() {
                return None;
            }
            serde_json::from_str::<Value>(text)
                .ok()
                .filter(|v| v.is_object() || v.is_array())
                .map(Typed::Object)
        }
        _ => None,
    }
}

/// The text a typed variable contributes when it is interpolated: the
/// JavaScript `String()` of a number or boolean and `JSON.stringify` for
/// objects.
pub fn runtime_text(value: &str, data_type: &str) -> Option<String> {
    coerce(value, data_type).map(|typed| match typed {
        Typed::Number(n) => js_number(n),
        Typed::Boolean(b) => b.to_string(),
        Typed::Object(v) => js_json(&v),
    })
}

/// Bruno's warning for a value that its selected type cannot hold.
pub fn validate(value: &str, data_type: &str) -> Option<String> {
    match data_type {
        "number" | "boolean" | "object" if coerce(value, data_type).is_none() => {
            Some(format!("Value is not a valid {data_type}"))
        }
        _ => None,
    }
}

/// Variables a whole `{{reference}}` resolves against, as Bruno's
/// `getAllVariables` holds them: each name with its typed value.
pub type Resolvable = std::collections::HashMap<String, Value>;

/// A variable's value as Bruno holds it once its data type applies: a typed
/// number, boolean or object, otherwise the string itself.
pub fn held_value(value: &str, data_type: &str) -> Value {
    match coerce(value, data_type) {
        Some(Typed::Number(n)) => serde_json::Number::from_f64(n)
            .map_or_else(|| Value::String(js_number(n)), Value::Number),
        Some(Typed::Boolean(b)) => Value::Bool(b),
        Some(Typed::Object(v)) => v,
        None => Value::String(value.to_owned()),
    }
}

/// Add enabled, named variables to `vars`, later ones winning.
pub fn add_fields(vars: &mut Resolvable, fields: &[bruno_files::Field]) {
    for field in fields
        .iter()
        .filter(|f| f.enabled && !f.name.trim().is_empty())
    {
        vars.insert(
            field.name.clone(),
            held_value(&field.value, &field.data_type),
        );
    }
}

/// The name inside a value that is one whole `{{reference}}`, as
/// `resolveVariableReference` matches `^\{\{([^}]+)\}\}$` on the trimmed value.
pub(crate) fn reference_name(value: &str) -> Option<&str> {
    let inner = value.trim().strip_prefix("{{")?.strip_suffix("}}")?;
    (!inner.is_empty() && !inner.contains('}')).then(|| inner.trim())
}

/// `getByPath` over layered variables, most specific layer first: an own
/// name wins, otherwise the dotted path is walked from its first segment.
fn lookup<'a>(layers: &[&'a Resolvable], path: &str) -> Option<&'a Value> {
    if let Some(found) = layers.iter().find_map(|layer| layer.get(path)) {
        return Some(found);
    }
    let mut parts = path.split('.');
    let first = parts.next()?;
    let mut value = layers.iter().find_map(|layer| layer.get(first))?;
    for part in parts {
        value = match value {
            Value::Object(map) => map.get(part)?,
            Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(value)
}

/// `validateVariableType` with resolvable variables: a value that is one
/// whole `{{reference}}` to a known variable is checked by that variable's
/// own type, uncoerced; anything else is checked as typed text.
pub fn validate_with(value: &str, data_type: &str, layers: &[&Resolvable]) -> Option<String> {
    if !matches!(data_type, "number" | "boolean" | "object") {
        return None;
    }
    if let Some(found) = reference_name(value).and_then(|name| lookup(layers, name)) {
        let fits = matches!(
            (data_type, found),
            ("number", Value::Number(_))
                | ("boolean", Value::Bool(_))
                | ("object", Value::Object(_) | Value::Array(_))
                | (_, Value::Null)
        );
        return (!fits).then(|| format!("Value is not a valid {data_type}"));
    }
    validate(value, data_type)
}

/// JavaScript `Number(text)` for a trimmed string; None where it is NaN.
fn number(text: &str) -> Option<f64> {
    if text.is_empty() {
        return None;
    }
    match text {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    let radix = match text.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("0x") => Some(16),
        Some("0o") => Some(8),
        Some("0b") => Some(2),
        _ => None,
    };
    if let Some(radix) = radix {
        let digits = &text[2..];
        if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        // One rounding to the nearest double, as Number() does.
        return Some(match u128::from_str_radix(digits, radix) {
            Ok(n) => n as f64,
            Err(_) => digits.chars().fold(0_f64, |n, c| {
                n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            }),
        });
    }
    // f64 parsing also accepts inf and nan spellings, which Number() reads
    // differently or not at all. Overflow gives Infinity, as in JavaScript.
    if !text
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))
        || !text.chars().any(|c| c.is_ascii_digit())
    {
        return None;
    }
    text.parse::<f64>().ok()
}

/// JavaScript `Number.prototype.toString()` (ECMAScript Number::toString
/// with radix 10): the shortest digits that round-trip, in plain notation
/// from 1e-6 up to 1e21 and in exponent notation outside it.
pub(crate) fn js_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n == 0.0 {
        return "0".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let sign = if n < 0.0 { "-" } else { "" };
    // Rust's `{:e}` prints the shortest round-trip digits as d.ddde±x.
    let exponent_form = format!("{:e}", n.abs());
    let (mantissa, exponent) = exponent_form
        .split_once('e')
        .unwrap_or((exponent_form.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let body = if k <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - k) as usize))
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(point as usize);
        format!("{whole}.{fraction}")
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let e = point - 1;
        let e_sign = if e < 0 { '-' } else { '+' };
        let (first, rest) = digits.split_at(1);
        let mantissa = if rest.is_empty() {
            first.to_owned()
        } else {
            format!("{first}.{rest}")
        };
        format!("{mantissa}e{e_sign}{}", e.abs())
    };
    format!("{sign}{body}")
}

/// `JSON.stringify` of a parsed JSON value: numbers print as JavaScript
/// numbers (1.0 as 1, 1e2 as 100), keys keep their order.
fn js_json(value: &Value) -> String {
    match value {
        Value::Number(n) => n
            .as_f64()
            .filter(|f| f.is_finite())
            .map_or_else(|| "null".into(), js_number),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(js_json).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(map) => {
            let pairs: Vec<String> = map
                .iter()
                .map(|(key, value)| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_default(),
                        js_json(value)
                    )
                })
                .collect();
            format!("{{{}}}", pairs.join(","))
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_follow_javascript_number() {
        let text = |v: &str| runtime_text(v, "number");
        assert_eq!(text("42"), Some("42".into()));
        assert_eq!(text(" 1.50 "), Some("1.5".into()));
        assert_eq!(text("-0"), Some("0".into()));
        assert_eq!(text("1e3"), Some("1000".into()));
        assert_eq!(text("0x1F"), Some("31".into()));
        assert_eq!(text("0b101"), Some("5".into()));
        assert_eq!(text(".5"), Some("0.5".into()));
        for bad in ["", "  ", "abc", "1_000", "inf", "NaN", "{{port}}", "0x"] {
            assert_eq!(text(bad), None, "{bad}");
        }
        // Number() overflows to Infinity rather than NaN.
        assert_eq!(text("1e999"), Some("Infinity".into()));
    }

    #[test]
    fn booleans_are_exact_and_objects_need_json_containers() {
        assert_eq!(coerce("true", "boolean"), Some(Typed::Boolean(true)));
        assert_eq!(coerce(" true", "boolean"), None);
        assert_eq!(coerce("True", "boolean"), None);
        assert_eq!(
            runtime_text(" {\n  \"b\": 1,\n  \"a\": [1, 2]\n}", "object"),
            Some("{\"b\":1,\"a\":[1,2]}".into())
        );
        assert_eq!(runtime_text("[1]", "object"), Some("[1]".into()));
        assert_eq!(coerce("1", "object"), None);
        assert_eq!(coerce("null", "object"), None);
        assert_eq!(coerce("{oops", "object"), None);
    }

    #[test]
    fn strings_never_convert_and_validation_matches_bruno() {
        assert_eq!(coerce("42", ""), None);
        assert_eq!(coerce("42", "string"), None);
        assert_eq!(validate("42", "number"), None);
        assert_eq!(
            validate("", "number").as_deref(),
            Some("Value is not a valid number")
        );
        assert_eq!(
            validate("yes", "boolean").as_deref(),
            Some("Value is not a valid boolean")
        );
        assert_eq!(
            validate("1", "object").as_deref(),
            Some("Value is not a valid object")
        );
        assert_eq!(validate("anything", "string"), None);
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;

    #[test]
    fn whole_references_check_the_referenced_type() {
        let mut vars = Resolvable::new();
        vars.insert("port".into(), held_value("8080", "number"));
        vars.insert("name".into(), held_value("8080", ""));
        vars.insert("cfg".into(), held_value("{\"on\":true,\"n\":1}", "object"));
        let layers = [&vars];
        assert_eq!(validate_with("{{port}}", "number", &layers), None);
        assert_eq!(validate_with(" {{ port }} ", "number", &layers), None);
        // A string variable does not satisfy a number, even if it looks like one.
        assert_eq!(
            validate_with("{{name}}", "number", &layers).as_deref(),
            Some("Value is not a valid number")
        );
        assert_eq!(validate_with("{{cfg.on}}", "boolean", &layers), None);
        assert_eq!(validate_with("{{cfg}}", "object", &layers), None);
        assert!(validate_with("{{cfg.n}}", "boolean", &layers).is_some());
        // Unknown references are checked as text, which never converts.
        assert!(validate_with("{{missing}}", "number", &layers).is_some());
        assert!(validate_with("{{missing}}", "object", &layers).is_some());
        assert_eq!(validate_with("{{missing}}", "string", &layers), None);
        assert_eq!(validate_with("{{missing}}", "", &layers), None);
        // A more specific layer wins.
        let mut request = Resolvable::new();
        request.insert("port".into(), held_value("x", ""));
        assert!(validate_with("{{port}}", "number", &[&request, &vars]).is_some());
    }
}

#[cfg(test)]
#[path = "vartype_qa_tests.rs"]
mod qa_tests;
