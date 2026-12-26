//! B17: `@usebruno/mock-server`'s mock-rule-matcher: whether a request
//! meets a response's rules, with JavaScript's value semantics (`None` is
//! `undefined`), and the trace the Request Log shows.
use super::file::{js_number_of_str, js_number_text, Condition, Rules};
use serde_json::Value;
use std::collections::BTreeMap;

/// A JavaScript value: `None` is `undefined`.
pub type Js = Option<Value>;

/// What a request offers the rules (`buildRequestContext`).
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// Lowercased names.
    pub headers: BTreeMap<String, String>,
    /// The parsed query (`qs`): strings, lists and objects.
    pub query: serde_json::Map<String, Value>,
    /// The parsed body: a JSON value, the text, or `{}` without a body.
    pub body: Js,
    pub path: BTreeMap<String, String>,
}

/// `String(value)`.
pub fn text(value: &Js) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(v) => js_text(v),
    }
}

/// `-Infinity`, the one number a rule's literal can spell that JSON
/// cannot hold: a marked object no request value equals.
const MINUS_INFINITY: &str = "\u{0}-Infinity";

fn minus_infinity() -> Value {
    let mut map = serde_json::Map::new();
    map.insert(MINUS_INFINITY.into(), Value::Bool(true));
    Value::Object(map)
}

fn is_minus_infinity(value: &Value) -> bool {
    matches!(value, Value::Object(map) if map.len() == 1 && map.contains_key(MINUS_INFINITY))
}

fn js_text(value: &Value) -> String {
    if is_minus_infinity(value) {
        return "-Infinity".into();
    }
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number_text(n),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|v| match v {
                Value::Null => String::new(),
                v => js_text(v),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `String(n)` of a JSON number: a double, so digits past 2^53 round.
fn number_text(n: &serde_json::Number) -> String {
    js_number_text(n.as_f64().unwrap_or(0.))
}

/// A JavaScript number as JSON: whole numbers without a fraction.
pub fn num(n: f64) -> Value {
    if n.fract() == 0. && n.abs() < 9e15 {
        Value::Number((n as i64).into())
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// JavaScript string length (UTF-16 units).
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `getJsonPathValue`: `$.a.b` walks dot-separated keys of a parsed body
/// (text bodies are parsed as JSON first).
pub fn json_path_value(body: &Js, path: &str) -> Js {
    let parsed = match body {
        None | Some(Value::Null) => return None,
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok()?,
        Some(v) => v.clone(),
    };
    if path.is_empty() || path == "$" {
        return Some(parsed);
    }
    let rest = path
        .strip_prefix('$')
        .map_or(path, |r| r.strip_prefix('.').unwrap_or(r));
    if rest.is_empty() {
        return Some(parsed);
    }
    let mut current: Js = Some(parsed);
    for key in rest.split('.').filter(|k| !k.is_empty()) {
        current = match current {
            None | Some(Value::Null) => return None,
            Some(Value::Object(map)) => map.get(key).cloned(),
            Some(Value::Array(items)) => {
                if key == "length" {
                    Some(num(items.len() as f64))
                } else {
                    index(key).and_then(|i| items.get(i).cloned())
                }
            }
            Some(Value::String(s)) => {
                let units: Vec<u16> = s.encode_utf16().collect();
                if key == "length" {
                    Some(num(units.len() as f64))
                } else {
                    index(key).and_then(|i| {
                        units
                            .get(i)
                            .map(|u| Value::String(String::from_utf16_lossy(&[*u])))
                    })
                }
            }
            Some(_) => None,
        };
    }
    current
}

/// An array index as JavaScript reads a property name.
fn index(key: &str) -> Option<usize> {
    if key == "0" || (!key.starts_with('0') && key.chars().all(|c| c.is_ascii_digit())) {
        key.parse().ok()
    } else {
        None
    }
}

fn actual_value(condition: &Condition, context: &Context) -> Js {
    let key = condition.key.as_str();
    match condition.target.as_str() {
        "header" => context
            .headers
            .get(&key.to_lowercase())
            .cloned()
            .map(Value::String),
        "query" => context.query.get(key).cloned(),
        "body" => json_path_value(&context.body, key),
        "path" => context.path.get(key).cloned().map(Value::String),
        _ => None,
    }
}

/// `coerceLiteral`.
fn coerce(raw: &str) -> Js {
    let value = raw.trim();
    match value {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        "null" => return Some(Value::Null),
        "undefined" => return None,
        "" => return Some(Value::String(String::new())),
        _ => {}
    }
    // `slice(1, -1)`: a lone quote is the empty string.
    if (value.starts_with('"') && value.ends_with('"'))
        || (value.starts_with('\'') && value.ends_with('\''))
    {
        return Some(Value::String(
            value.get(1..value.len() - 1).unwrap_or("").into(),
        ));
    }
    let n = js_number_of_str(value);
    if n == f64::NEG_INFINITY {
        return Some(minus_infinity());
    }
    if !n.is_nan() && n <= 9_007_199_254_740_991. {
        return Some(num(n));
    }
    Some(Value::String(value.into()))
}

/// `===` of two JavaScript values (objects are never equal here).
fn same(a: &Js, b: &Js) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Null), Some(Value::Null)) => true,
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x == y,
        (Some(Value::String(x)), Some(Value::String(y))) => x == y,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(x), Some(y)) => is_minus_infinity(x) && is_minus_infinity(y),
        _ => false,
    }
}

/// `strictlyEqual`.
fn strictly_equal(actual: &Js, raw: &str) -> bool {
    let expected = coerce(raw);
    match actual {
        Some(Value::String(s)) => s == raw || same(actual, &expected),
        _ => same(actual, &expected),
    }
}

/// `asNumber`.
fn as_number(value: &Js) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(v) if is_minus_infinity(v) => f64::NEG_INFINITY,
        Some(Value::String(s)) if !s.trim().is_empty() => js_number_of_str(s),
        _ => f64::NAN,
    }
}

fn as_number_text(text: &str) -> f64 {
    as_number(&Some(Value::String(text.into())))
}

fn compare_number(actual: &Js, raw: &str, predicate: impl Fn(f64, f64) -> bool) -> bool {
    let left = as_number(actual);
    let right = as_number_text(raw);
    !left.is_nan() && !right.is_nan() && predicate(left, right)
}

/// `listItems`.
fn list_items(raw: &str) -> Vec<String> {
    let mut value = raw.trim();
    if value.starts_with('[') && value.ends_with(']') && value.len() >= 2 {
        value = &value[1..value.len() - 1];
    }
    value.split(',').map(|i| i.trim().to_owned()).collect()
}

/// `patternOf`: `/pattern/` or the bare pattern.
pub fn pattern_of(raw: &str) -> &str {
    if raw.len() > 1 && raw.starts_with('/') && raw.ends_with('/') {
        &raw[1..raw.len() - 1]
    } else {
        raw
    }
}

/// JavaScript's `\\s`: its white space and line terminators.
const JS_SPACE: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// A JavaScript escape (after the backslash at `cs[i]`) in the regex
/// crate's syntax, and how many characters it took; `None` for what the
/// crate cannot do (backreferences).
fn js_escape(cs: &[char], i: usize, in_class: bool) -> Option<(String, usize)> {
    let c = *cs.get(i + 1)?;
    let hex = |from: usize, n: usize| -> Option<u32> {
        let digits: String = cs.get(from..from + n)?.iter().collect();
        (digits.len() == n && digits.chars().all(|d| d.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(&digits, 16).ok())
            .flatten()
    };
    let code = |n: u32| char::from_u32(n).map(|c| format!("\\x{{{:X}}}", c as u32));
    Some(match c {
        'd' if in_class => ("[:digit:]".into(), 2),
        'D' if in_class => ("[:^digit:]".into(), 2),
        'w' if in_class => ("[:word:]".into(), 2),
        'W' if in_class => ("[:^word:]".into(), 2),
        's' if in_class => (JS_SPACE.into(), 2),
        'S' if in_class => (format!("[^{JS_SPACE}]"), 2),
        'b' if in_class => (r"\x08".into(), 2),
        'd' => ("[[:digit:]]".into(), 2),
        'D' => ("[[:^digit:]]".into(), 2),
        'w' => ("[[:word:]]".into(), 2),
        'W' => ("[[:^word:]]".into(), 2),
        's' => (format!("[{JS_SPACE}]"), 2),
        'S' => (format!("[^{JS_SPACE}]"), 2),
        'b' => (r"(?-u:\b)".into(), 2),
        'B' => (r"(?-u:\B)".into(), 2),
        't' | 'n' | 'v' | 'f' | 'r' => (format!("\\{c}"), 2),
        '0' if !cs.get(i + 2).is_some_and(char::is_ascii_digit) => (r"\x00".into(), 2),
        '1'..='9' => return None,
        'k' if cs.get(i + 2) == Some(&'<') => return None,
        'c' if cs.get(i + 2).is_some_and(char::is_ascii_alphabetic) => {
            (code(cs[i + 2] as u32 % 32)?, 3)
        }
        'x' if hex(i + 2, 2).is_some() => (code(hex(i + 2, 2)?)?, 4),
        'u' if hex(i + 2, 4).is_some() => (code(hex(i + 2, 4)?)?, 6),
        // Without the u flag any other escape is the character itself
        // (`\\p{L}` is "p{L}").
        other => (regex::escape(&other.to_string()), 2),
    })
}

/// `{n}`, `{n,}` or `{n,m}` at `cs[i]`: its length.
fn quantifier_at(cs: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    let digits = |j: &mut usize| {
        let start = *j;
        while cs.get(*j).is_some_and(char::is_ascii_digit) {
            *j += 1;
        }
        *j > start
    };
    if !digits(&mut j) {
        return None;
    }
    if cs.get(j) == Some(&',') {
        j += 1;
        digits(&mut j);
    }
    (cs.get(j) == Some(&'}')).then_some(j + 1 - i)
}

/// A JavaScript RegExp source (no flags, no `u`) in the regex crate's
/// syntax: `\\d` `\\w` `\\b` ASCII, `\\s` and `.` as JavaScript reads them,
/// a `{` that is no quantifier literal, `[]` and `[^]`, identity escapes;
/// `None` for a pattern JavaScript refuses (inline flags) or the crate
/// cannot run (D17: lookaround, backreferences).
pub fn js_pattern(pattern: &str) -> Option<String> {
    let cs: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            '\\' => {
                let (text, used) = js_escape(&cs, i, false)?;
                out.push_str(&text);
                i += used;
            }
            '.' => {
                out.push_str(r"[^\n\r\x{2028}\x{2029}]");
                i += 1;
            }
            '(' if cs.get(i + 1) == Some(&'?') => {
                match cs.get(i + 2) {
                    Some(':' | '=' | '!') => {}
                    Some('<') if matches!(cs.get(i + 3), Some('=' | '!')) => {}
                    Some('<') => {}
                    _ => return None,
                }
                out.push_str("(?");
                i += 2;
            }
            '{' => match quantifier_at(&cs, i) {
                Some(len) => {
                    out.extend(&cs[i..i + len]);
                    i += len;
                }
                None => {
                    out.push_str(r"\{");
                    i += 1;
                }
            },
            '}' => {
                out.push_str(r"\}");
                i += 1;
            }
            ']' => {
                out.push_str(r"\]");
                i += 1;
            }
            '[' => {
                i += 1;
                let negated = cs.get(i) == Some(&'^');
                if negated {
                    i += 1;
                }
                if cs.get(i) == Some(&']') {
                    // `[]` matches nothing, `[^]` anything.
                    out.push_str(if negated { "(?s:.)" } else { "[a&&b]" });
                    i += 1;
                    continue;
                }
                out.push_str(if negated { "[^" } else { "[" });
                let mut closed = false;
                while i < cs.len() {
                    let c = cs[i];
                    match c {
                        ']' => {
                            out.push(']');
                            i += 1;
                            closed = true;
                            break;
                        }
                        '\\' => {
                            let (text, used) = js_escape(&cs, i, true)?;
                            out.push_str(&text);
                            i += used;
                        }
                        '[' | '&' | '~' => {
                            out.push('\\');
                            out.push(c);
                            i += 1;
                        }
                        '-' if cs.get(i + 1) == Some(&'-') => {
                            out.push_str(r"-\-");
                            i += 2;
                        }
                        _ => {
                            out.push(c);
                            i += 1;
                        }
                    }
                }
                if !closed {
                    return None;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    Some(out)
}

/// A JavaScript pattern in the regex crate (see `js_pattern`; D17).
pub fn regex(pattern: &str) -> Option<regex::Regex> {
    regex::Regex::new(&js_pattern(pattern)?).ok()
}

fn matches_pattern(actual: &Js, raw: &str) -> bool {
    let Some(value) = actual else {
        return false;
    };
    regex(pattern_of(raw)).is_some_and(|re| re.is_match(&js_text(value)))
}

fn is_empty_value(actual: &Js) -> bool {
    match actual {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Object(o)) => o.is_empty(),
        _ => false,
    }
}

/// `compareValues`.
pub fn compare(operator: &str, actual: &Js, expected: &str) -> bool {
    let actual_text = text(actual);
    let found = || match actual {
        Some(Value::Array(items)) => items
            .iter()
            .any(|item| strictly_equal(&Some(item.clone()), expected)),
        _ => actual_text.contains(expected),
    };
    let listed = || {
        list_items(expected)
            .iter()
            .any(|item| strictly_equal(actual, item))
    };
    match operator {
        "neq" => !strictly_equal(actual, expected),
        "gt" => compare_number(actual, expected, |l, r| l > r),
        "gte" => compare_number(actual, expected, |l, r| l >= r),
        "lt" => compare_number(actual, expected, |l, r| l < r),
        "lte" => compare_number(actual, expected, |l, r| l <= r),
        "in" => listed(),
        "notIn" => !listed(),
        "contains" => found(),
        "notContains" => !found(),
        "length" => {
            let want = as_number_text(expected);
            match actual {
                Some(Value::String(s)) => js_len(s) as f64 == want,
                Some(Value::Array(a)) => a.len() as f64 == want,
                _ => false,
            }
        }
        "matches" | "regex" => matches_pattern(actual, expected),
        "notMatches" => {
            if regex(pattern_of(expected)).is_none() {
                return false;
            }
            !matches_pattern(actual, expected)
        }
        "startsWith" => actual_text.starts_with(expected),
        "endsWith" => actual_text.ends_with(expected),
        "between" => {
            let items = list_items(expected);
            let value = as_number(actual);
            let bound = |i: usize| items.get(i).map_or(f64::NAN, |t| as_number_text(t));
            !value.is_nan() && value >= bound(0) && value <= bound(1)
        }
        "isEmpty" => is_empty_value(actual),
        "isNotEmpty" => !is_empty_value(actual) && !matches!(actual, None | Some(Value::Null)),
        "isNull" => matches!(actual, Some(Value::Null)),
        "isUndefined" => actual.is_none(),
        "isDefined" => actual.is_some(),
        "isTruthy" => matches!(actual, Some(Value::Bool(true))),
        "isFalsy" => matches!(actual, Some(Value::Bool(false))),
        "isJson" => {
            matches!(actual, Some(Value::Array(_) | Value::Object(_)))
                && !actual.as_ref().is_some_and(is_minus_infinity)
        }
        "isNumber" => {
            matches!(actual, Some(Value::Number(_)))
                || actual.as_ref().is_some_and(is_minus_infinity)
        }
        "isString" => matches!(actual, Some(Value::String(_))),
        "isBoolean" => matches!(actual, Some(Value::Bool(_))),
        "isArray" => matches!(actual, Some(Value::Array(_))),
        "isNotNull" => !matches!(actual, None | Some(Value::Null)),
        "notEquals" | "not_equals" => actual_text != expected,
        "eq" => strictly_equal(actual, expected),
        _ => actual_text == expected,
    }
}

const TYPE_OPERATORS: [&str; 8] = [
    "isNumber",
    "isBoolean",
    "isTruthy",
    "isFalsy",
    "isJson",
    "isArray",
    "isNull",
    "isNotNull",
];

/// `typedActual`: a header, query or path value read as the literal it
/// spells for the type operators.
fn typed_actual(condition: &Condition, actual: Js) -> Js {
    let string_target = matches!(condition.target.as_str(), "header" | "query" | "path");
    let operator = condition.operator.as_str();
    let Some(Value::String(s)) = &actual else {
        return actual;
    };
    if !string_target || !TYPE_OPERATORS.contains(&operator) {
        return actual;
    }
    if operator == "isJson" || operator == "isArray" {
        return serde_json::from_str::<Value>(s).ok().or(actual);
    }
    coerce(s)
}

fn operator_of(condition: &Condition) -> &str {
    if condition.operator.is_empty() {
        "equals"
    } else {
        &condition.operator
    }
}

/// `evaluateCondition`.
#[cfg(test)]
pub fn evaluate(condition: &Condition, context: &Context) -> bool {
    if condition.target.is_empty() {
        return true;
    }
    let actual = typed_actual(condition, actual_value(condition, context));
    compare(operator_of(condition), &actual, &condition.value)
}

/// One condition's result in a trace (`evaluateConditionDetail`).
#[derive(Clone, Debug, PartialEq)]
pub struct ConditionResult {
    pub pass: bool,
    pub target: Option<String>,
    pub key: String,
    pub operator: String,
    pub expected: String,
    /// The value the request had, `<redacted>` for secrets; `None` when it
    /// had none.
    pub actual: Js,
}

/// `mock-server/src/utils`'s secret names.
pub fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "x-auth-token"
            | "x-access-token"
            | "x-csrf-token"
    ) || {
        static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        PATTERN
            .get_or_init(|| {
                regex::Regex::new(r"(?i)api[_-]?key|token|secret|password")
                    .expect("a valid pattern")
            })
            .is_match(name)
    }
}

pub const REDACTED: &str = "<redacted>";

fn detail(condition: &Condition, context: &Context) -> ConditionResult {
    let actual = actual_value(condition, context);
    let pass = compare(
        operator_of(condition),
        &typed_actual(condition, actual.clone()),
        &condition.value,
    );
    ConditionResult {
        pass,
        target: Some(condition.target.clone()),
        key: condition.key.clone(),
        operator: operator_of(condition).into(),
        expected: condition.value.clone(),
        actual: match actual {
            None | Some(Value::Null) => None,
            _ if is_sensitive_name(&condition.key) => Some(Value::String(REDACTED.into())),
            other => other,
        },
    }
}

fn active(rules: &Rules) -> Vec<&Condition> {
    rules
        .conditions
        .iter()
        .filter(|c| !c.target.trim().is_empty())
        .collect()
}

/// `matchesRules`.
#[cfg(test)]
pub fn matches(rules: &Rules, context: &Context) -> bool {
    let conditions = active(rules);
    if conditions.is_empty() {
        return true;
    }
    let mut results = conditions.iter().map(|c| evaluate(c, context));
    if rules.any {
        results.any(|r| r)
    } else {
        results.all(|r| r)
    }
}

/// `evaluateRulesDetail`.
#[derive(Clone, Debug, PartialEq)]
pub struct RulesResult {
    pub matched: bool,
    pub operator: &'static str,
    pub conditions: Vec<ConditionResult>,
    pub is_fallback: bool,
}

pub fn evaluate_detail(rules: &Rules, context: &Context) -> RulesResult {
    let conditions = active(rules);
    if conditions.is_empty() {
        return RulesResult {
            matched: true,
            operator: rules.operator(),
            conditions: Vec::new(),
            is_fallback: true,
        };
    }
    let results: Vec<ConditionResult> = conditions.iter().map(|c| detail(c, context)).collect();
    let matched = if rules.any {
        results.iter().any(|r| r.pass)
    } else {
        results.iter().all(|r| r.pass)
    };
    RulesResult {
        matched,
        operator: rules.operator(),
        conditions: results,
        is_fallback: false,
    }
}

/// A response that could answer a route (an entry of the route map).
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub response_uid: String,
    pub response_name: String,
    pub rules: Rules,
    pub response: super::routes::Served,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CandidateTrace {
    pub response_uid: String,
    pub response_name: String,
    pub matched: bool,
    pub selected: bool,
    pub is_fallback: bool,
    pub rule_operator: &'static str,
    pub conditions: Vec<ConditionResult>,
}

/// How a request was matched, for the Request Log.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Trace {
    pub route_key: String,
    pub candidates: Vec<CandidateTrace>,
    pub selected_response_uid: Option<String>,
    pub selected_response_name: Option<String>,
    /// `fallback` or `specific_rules`.
    pub selection_reason: Option<&'static str>,
    /// `no_route` or `no_rule_match`.
    pub failure_reason: Option<&'static str>,
    pub available_routes: Vec<String>,
}

/// `evaluateCandidateEntries`: the first response whose rules match wins,
/// one without rules only when none with rules does.
pub fn evaluate_candidates<'a>(
    entries: &[(&'a Candidate, &Context)],
) -> (Option<&'a Candidate>, Trace) {
    let mut trace = Trace::default();
    if entries.is_empty() {
        trace.failure_reason = Some("no_route");
        return (None, trace);
    }
    let evaluated: Vec<(&Candidate, RulesResult)> = entries
        .iter()
        .map(|(c, ctx)| (*c, evaluate_detail(&c.rules, ctx)))
        .collect();
    let selected = evaluated
        .iter()
        .position(|(_, r)| !r.is_fallback && r.matched)
        .or_else(|| {
            evaluated
                .iter()
                .position(|(_, r)| r.is_fallback && r.matched)
        });
    for (i, (candidate, result)) in evaluated.iter().enumerate() {
        trace.candidates.push(CandidateTrace {
            response_uid: candidate.response_uid.clone(),
            response_name: name_of(candidate),
            matched: result.matched,
            selected: Some(i) == selected,
            is_fallback: result.is_fallback,
            rule_operator: result.operator,
            conditions: result.conditions.clone(),
        });
    }
    match selected {
        Some(i) => {
            let (candidate, result) = &evaluated[i];
            trace.selected_response_uid =
                Some(candidate.response_uid.clone()).filter(|u| !u.is_empty());
            trace.selected_response_name = Some(name_of(candidate));
            trace.selection_reason = Some(if result.is_fallback {
                "fallback"
            } else {
                "specific_rules"
            });
            (Some(entries[i].0), trace)
        }
        None => {
            trace.failure_reason = Some("no_rule_match");
            (None, trace)
        }
    }
}

fn name_of(candidate: &Candidate) -> String {
    if candidate.response_name.is_empty() {
        "Mock Response".into()
    } else {
        candidate.response_name.clone()
    }
}
