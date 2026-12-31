//! B24: mock responses from an OpenAPI or Swagger spec, ported from
//! `@usebruno/mock-server`'s mock-spec-routes and mock-example-generator,
//! and the electron side's parseAndValidateApiSpec. Bruno fills values a
//! schema leaves open with faker; without it (as here, D52) they are the
//! generator's own fallbacks: integers the minimum rounded up, numbers
//! the minimum, `true`, a zero UUID and `"string"`.
use super::file::{HttpRoute, MockBody, MockRequest, MockResponse, Pair, Rules};
use anyhow::{bail, Result};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;

const HTTP_METHODS: [&str; 7] = ["get", "post", "put", "patch", "delete", "head", "options"];
const PREFERRED_MEDIA_TYPES: [&str; 3] = ["application/json", "text/plain", "application/xml"];

/// Bruno's parseAndValidateApiSpec.
pub fn parse_and_validate(text: &str) -> Result<Value> {
    let Some(spec) = crate::apispec::parse(text) else {
        let detail = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(text)
            .err()
            .map_or_else(|| "unreadable".to_owned(), |e| e.to_string());
        bail!("API spec is not valid YAML or JSON: {detail}");
    };
    // `spec.openapi || spec.swagger`.
    let version = spec
        .get("openapi")
        .filter(|v| !is_falsy(v))
        .or_else(|| spec.get("swagger"));
    let version_ok = version
        .and_then(Value::as_str)
        .is_some_and(|v| !v.trim().is_empty());
    if !spec.is_object() || !version_ok || !spec["info"].is_object() {
        bail!("API spec must have an openapi or swagger version and an info object.");
    }
    if !spec["paths"].as_object().is_some_and(|p| !p.is_empty()) {
        bail!("API spec does not define any paths.");
    }
    let mut spec = spec;
    js_order(&mut spec);
    Ok(spec)
}

/// Read and check the spec at `path` (Bruno's readMockServerSpec, once the
/// path is known to be one the user chose).
pub fn read(path: &Path) -> Result<Value> {
    if !path.exists() {
        bail!(
            "File does not exist at \"{}\". Please check the selected file and retry.",
            path.display()
        );
    }
    parse_and_validate(&crate::apispec::read_spec(path)?)
}

/// Bruno's convertOpenApiPath: `{id}` becomes `:id`.
pub fn convert_path(path: &str) -> String {
    let path = if path.is_empty() { "/" } else { path };
    let mut converted = String::new();
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        match rest[open + 1..].find('}') {
            Some(len) if len > 0 => {
                converted.push_str(&rest[..open]);
                converted.push(':');
                converted.push_str(&rest[open + 1..open + 1 + len]);
                rest = &rest[open + 2 + len..];
            }
            _ => {
                converted.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    converted.push_str(rest);
    if !converted.starts_with('/') {
        converted.insert(0, '/');
    }
    if converted.len() > 1 && converted.ends_with('/') {
        converted.pop();
    }
    let mut collapsed = String::with_capacity(converted.len());
    for c in converted.chars() {
        if !(c == '/' && collapsed.ends_with('/')) {
            collapsed.push(c);
        }
    }
    collapsed
}

fn is_json_media_type(media: &str) -> bool {
    // /[/+]json\b/i
    let lower = media.to_ascii_lowercase();
    lower.match_indices("json").any(|(i, _)| {
        let before = lower[..i].chars().last();
        let after = lower[i + 4..].chars().next();
        matches!(before, Some('/' | '+'))
            && !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The content a response declares: its example, examples, schema and
/// media type.
#[derive(Clone, Debug, Default)]
struct Content<'a> {
    example: Option<&'a Value>,
    examples: Option<&'a Value>,
    schema: Option<&'a Value>,
    media_type: Option<String>,
}

/// Bruno's generator throws a RangeError on a too deep `$ref` chain or
/// `allOf` nesting, which the app shows as an error toast.
pub const TOO_DEEP: &str = "Maximum call stack size exceeded";
/// Bruno would hang on a spec whose schemas fan out without end; the port
/// stops at a budget instead (D52).
pub const TOO_LARGE: &str = "The API spec is too large to generate mock responses from.";
/// `$ref`s followed on one path through a schema (Node's stack ends at
/// about this many frames).
const MAX_REFS: usize = 10_000;
/// `allOf` inside `allOf`.
const MAX_NESTING: usize = 256;
/// Steps of one build: schemas resolved, values generated or copied.
const MAX_WORK: u64 = 8_000_000;
/// Bytes of response bodies one build may produce.
const MAX_OUTPUT: usize = 64 << 20;

/// JavaScript's array-index keys: `"0"` or digits without a leading zero,
/// below 2^32 - 1.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || key.len() > 10 || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    key.parse::<u64>()
        .ok()
        .filter(|n| *n < u64::from(u32::MAX))
        .map(|n| n as u32)
}

/// A map's entries in JavaScript's own-key order: array-index keys
/// ascending, then the others as inserted.
fn js_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indexed: Vec<(u32, &String, &Value)> = Vec::new();
    let mut named = Vec::new();
    for (k, v) in map {
        match array_index(k) {
            Some(i) => indexed.push((i, k, v)),
            None => named.push((k, v)),
        }
    }
    if indexed.is_empty() {
        return named;
    }
    indexed.sort_by_key(|(i, _, _)| *i);
    indexed
        .into_iter()
        .map(|(_, k, v)| (k, v))
        .chain(named)
        .collect()
}

/// Put every object of `value` in JavaScript's key order, as js-yaml and
/// JSON.parse objects iterate and stringify.
fn js_order(value: &mut Value) {
    let mut stack = vec![value];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(map) => {
                if map.keys().any(|k| array_index(k).is_some()) {
                    let old = std::mem::take(map);
                    let order: Vec<String> = js_entries(&old)
                        .into_iter()
                        .map(|(k, _)| k.clone())
                        .collect();
                    let mut old = old;
                    for k in order {
                        if let Some(v) = old.remove(&k) {
                            map.insert(k, v);
                        }
                    }
                }
                stack.extend(map.values_mut());
            }
            Value::Array(items) => stack.extend(items.iter_mut()),
            _ => {}
        }
    }
}

/// JavaScript's `Number(text)`.
pub fn js_number(text: &str) -> f64 {
    let t = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.;
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if t.len() > 2 && t[..2].eq_ignore_ascii_case(prefix) {
            let digits = &t[2..];
            if !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return digits.chars().fold(0., |n, c| {
                n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
            });
        }
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    let digits_ok = mantissa.chars().filter(|c| *c == '.').count() <= 1
        && mantissa.chars().all(|c| c.is_ascii_digit() || c == '.')
        && mantissa.chars().any(|c| c.is_ascii_digit());
    let exponent_ok = exponent.is_none_or(|e| {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        !e.is_empty() && e.chars().all(|c| c.is_ascii_digit())
    });
    if !digits_ok || !exponent_ok {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// JavaScript's `Number(value)` for a JSON value.
fn js_to_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js_number(s),
        // String([]) is "", String([x]) is String(x), more items join
        // with commas.
        Value::Array(items) => match items.as_slice() {
            [] | [Value::Null] => 0.,
            [one @ (Value::Number(_) | Value::String(_) | Value::Array(_))] => js_to_number(one),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object()
        .map(|m| js_entries(m).into_iter().map(|(k, _)| k.as_str()).collect())
        .unwrap_or_default()
}

fn pick_media_type(types: &[&str]) -> Option<String> {
    PREFERRED_MEDIA_TYPES
        .iter()
        .find(|m| types.contains(m))
        .map(|m| (*m).to_owned())
        .or_else(|| types.first().map(|t| (*t).to_owned()))
}

fn pick_response_content<'a>(response: &'a Value, produces: &[String]) -> Option<Content<'a>> {
    if let Some(media) = pick_media_type(&keys(&response["content"])) {
        let c = &response["content"][&media];
        return Some(Content {
            example: c.get("example"),
            examples: c.get("examples"),
            schema: c.get("schema"),
            media_type: Some(media),
        });
    }
    // Swagger 2.
    let example_media = pick_media_type(&keys(&response["examples"]));
    let example = example_media
        .as_ref()
        .and_then(|m| response["examples"].get(m));
    let schema = response.get("schema").filter(|s| !is_falsy(s));
    if example.is_none() && schema.is_none() {
        return None;
    }
    let produces: Vec<&str> = produces.iter().map(String::as_str).collect();
    Some(Content {
        example,
        examples: None,
        schema,
        media_type: example_media.or_else(|| pick_media_type(&produces)),
    })
}

fn is_falsy(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::String(s) => s.is_empty(),
        Value::Number(n) => n.as_f64() == Some(0.),
        _ => false,
    }
}

/// A response of an operation.
struct Picked<'a> {
    status: i64,
    status_text: String,
    content: Option<Content<'a>>,
}

fn list_operation_responses<'a>(responses: &'a Value, produces: &[String]) -> Vec<Picked<'a>> {
    let mut codes: Vec<&str> = keys(responses)
        .into_iter()
        .filter(|c| *c != "default")
        .collect();
    codes.sort_by(|a, b| {
        let (x, y) = (js_number(a), js_number(b));
        if x.is_nan() || y.is_nan() {
            super::routes::locale_cmp(a, b)
        } else {
            // `aNum - bNum`: NaN (Infinity - Infinity) counts as equal.
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        }
    });
    codes
        .iter()
        .map(|code| {
            let response = &responses[*code];
            let n = js_number(code);
            let status = if n.is_nan() || n == 0. || !n.is_finite() {
                200
            } else {
                n as i64
            };
            Picked {
                status,
                status_text: response["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                content: pick_response_content(response, produces),
            }
        })
        .collect()
}

/// `JSON.stringify(value, null, 2)`.
fn stringify(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".into())
}

/// (body type, content).
fn serialize_example(example: &Value, media: Option<&str>) -> (String, String) {
    let json = media.is_some_and(is_json_media_type);
    if let Value::String(text) = example {
        if !json || serde_json::from_str::<Value>(text).is_ok() {
            return (if json { "json" } else { "text" }.into(), text.clone());
        }
    }
    if example.is_null() {
        return ("json".into(), "{}".into());
    }
    ("json".into(), stringify(example))
}

/// The Content-Type header Bruno gives a generated response.
fn content_type(body_type: &str, media: Option<&str>) -> String {
    if body_type == "json" {
        match media {
            Some(m) if is_json_media_type(m) => m.to_owned(),
            _ => "application/json".into(),
        }
    } else {
        media
            .filter(|m| !m.is_empty())
            .unwrap_or("text/plain")
            .to_owned()
    }
}

/// Bruno's buildMockResponsesFromSpec, for tests that know their spec is
/// small.
#[cfg(test)]
pub fn build(spec: &Value, from_schema: bool) -> Vec<HttpRoute> {
    generate(spec, from_schema).expect("the spec builds")
}

/// Bruno's buildMockResponsesFromSpec. Fails, as Bruno's generator throws,
/// on a `$ref` chain or `allOf` nesting too deep to follow, and where the
/// port's budget runs out on a spec that fans out without end (D52).
pub fn generate(spec: &Value, from_schema: bool) -> Result<Vec<HttpRoute>> {
    let mut out = Vec::new();
    let Some(paths) = spec["paths"].as_object() else {
        return Ok(out);
    };
    let mut generator = Generator::new(spec);
    let mut output = 0usize;
    let strings = |v: &Value| -> Option<Vec<String>> {
        v.as_array().map(|a| {
            a.iter()
                .map(|s| s.as_str().map_or_else(|| s.to_string(), str::to_owned))
                .collect()
        })
    };
    for (raw, item) in js_entries(paths) {
        let route_path = convert_path(raw);
        for method in HTTP_METHODS {
            let Some(operation) = item.get(method).filter(|o| !is_falsy(o)) else {
                continue;
            };
            let produces = strings(&operation["produces"])
                .or_else(|| strings(&spec["produces"]))
                .unwrap_or_default();
            let picked = list_operation_responses(&operation["responses"], &produces);
            let suffix = picked.len() > 1;
            for response in picked {
                let (body_type, content) =
                    generator.response_body(response.content.as_ref(), from_schema)?;
                output += content.len();
                if output > MAX_OUTPUT {
                    bail!(TOO_LARGE);
                }
                let text = |k: &str| {
                    operation[k]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                };
                let base = text("summary")
                    .or_else(|| text("operationId"))
                    .unwrap_or_else(|| format!("{} {route_path}", method.to_uppercase()));
                let name = if suffix {
                    let label = if response.status_text.is_empty() {
                        response.status.to_string()
                    } else {
                        format!("{} {}", response.status, response.status_text)
                    };
                    format!("{base} ({label})")
                } else {
                    base
                };
                let media = response.content.as_ref().and_then(|c| c.media_type.clone());
                out.push(HttpRoute {
                    uid: String::new(),
                    name,
                    description: text("description").unwrap_or_default(),
                    docs: None,
                    request: MockRequest {
                        url: route_path.clone(),
                        method: method.to_uppercase(),
                        headers: Vec::new(),
                        params: Vec::new(),
                        body: MockBody::default(),
                    },
                    response: MockResponse {
                        status: response.status,
                        status_text: if response.status_text.is_empty() {
                            "OK".into()
                        } else {
                            response.status_text.clone()
                        },
                        headers: vec![Pair {
                            name: "Content-Type".into(),
                            value: content_type(&body_type, media.as_deref()),
                            enabled: true,
                            description: String::new(),
                            kind: None,
                        }],
                        body_type,
                        content,
                    },
                    rules: Rules::default(),
                    origin: None,
                });
            }
        }
    }
    Ok(out)
}

// ---- mock-example-generator ----

fn resolve_ref<'a>(spec: &'a Value, reference: &str) -> Option<&'a Value> {
    let path = reference.strip_prefix("#/")?;
    let mut current = spec;
    for segment in path.split('/') {
        current = match current {
            Value::Object(m) => m.get(segment)?,
            Value::Array(a) => a.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    (!current.is_null()).then_some(current)
}

/// A value's own enumerable entries, as `Object.entries` and object spread
/// give them: an object's in key order, an array's and a string's (one per
/// UTF-16 unit) by index, nothing for a number or boolean.
fn own_entries(value: &Value) -> Vec<(String, Cow<'_, Value>)> {
    match value {
        Value::Object(map) => js_entries(map)
            .into_iter()
            .map(|(k, v)| (k.clone(), Cow::Borrowed(v)))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), Cow::Borrowed(v)))
            .collect(),
        Value::String(s) => s
            .encode_utf16()
            .enumerate()
            .map(|(i, unit)| {
                let text = char::from_u32(u32::from(unit))
                    .map_or_else(|| "\u{fffd}".to_owned(), |c| c.to_string());
                (i.to_string(), Cow::Owned(Value::String(text)))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Bruno's schemaToExample and resolveOpenApiSchema. The `$ref`s on the
/// path to a schema are a stack (Bruno copies a set for each child, which
/// sees the same refs); `$ref`, `oneOf` and `anyOf` are followed in a loop,
/// so a long chain cannot overflow the stack.
struct Generator<'a> {
    spec: &'a Value,
    refs: Vec<String>,
    seen: HashSet<String>,
    work: u64,
}

impl<'a> Generator<'a> {
    fn new(spec: &'a Value) -> Self {
        Self {
            spec,
            refs: Vec::new(),
            seen: HashSet::new(),
            work: 0,
        }
    }

    fn charge(&mut self, steps: u64) -> Result<()> {
        self.work += steps;
        if self.work > MAX_WORK {
            bail!(TOO_LARGE);
        }
        Ok(())
    }

    /// A copy of `value`, charged by its size.
    fn copy(&mut self, value: &Value) -> Result<Value> {
        let mut nodes = 0u64;
        let mut stack = vec![value];
        while let Some(v) = stack.pop() {
            nodes += 1;
            if nodes > MAX_WORK {
                bail!(TOO_LARGE);
            }
            match v {
                Value::Object(m) => stack.extend(m.values()),
                Value::Array(a) => stack.extend(a.iter()),
                _ => {}
            }
        }
        self.charge(nodes)?;
        Ok(value.clone())
    }

    /// Drop the refs pushed since `mark`.
    fn unwind(&mut self, mark: usize) {
        for r in self.refs.drain(mark..) {
            self.seen.remove(&r);
        }
    }

    fn response_body(
        &mut self,
        content: Option<&Content<'_>>,
        from_schema: bool,
    ) -> Result<(String, String)> {
        let media = content.and_then(|c| c.media_type.as_deref());
        if let Some(example) = content.and_then(|c| c.example) {
            return Ok(serialize_example(example, media));
        }
        // `Object.values(content.examples)[0]?.value`.
        if let Some(examples) = content
            .and_then(|c| c.examples)
            .filter(|e| e.is_object() || e.is_array())
        {
            if let Some(value) = own_entries(examples)
                .first()
                .and_then(|(_, e)| e.get("value"))
            {
                return Ok(serialize_example(value, media));
            }
        }
        let empty = ("json".to_owned(), "{}".to_owned());
        let Some(schema) = content.and_then(|c| c.schema).filter(|s| !is_falsy(s)) else {
            return Ok(empty);
        };
        if !from_schema {
            return Ok(empty);
        }
        self.unwind(0);
        let example = self.example(schema, 0)?;
        Ok(serialize_example(&example, media))
    }

    fn resolve<'v>(&mut self, schema: &'v Value, nesting: usize) -> Result<Option<Cow<'v, Value>>>
    where
        'a: 'v,
    {
        let mut schema = schema;
        loop {
            self.charge(1)?;
            let Value::Object(map) = schema else {
                return Ok(Some(Cow::Borrowed(schema)));
            };
            if let Some(reference) = map.get("$ref").filter(|r| !is_falsy(r)) {
                let Some(reference) = reference.as_str() else {
                    return Ok(None);
                };
                if self.seen.contains(reference) {
                    return Ok(None);
                }
                if self.refs.len() >= MAX_REFS {
                    bail!(TOO_DEEP);
                }
                self.charge(reference.len() as u64 / 64)?;
                self.refs.push(reference.to_owned());
                self.seen.insert(reference.to_owned());
                match resolve_ref(self.spec, reference) {
                    Some(target) => {
                        schema = target;
                        continue;
                    }
                    None => return Ok(None),
                }
            }
            if let Some(parts) = map
                .get("allOf")
                .and_then(Value::as_array)
                .filter(|a| !a.is_empty())
            {
                return self.all_of(parts, nesting).map(|m| Some(Cow::Owned(m)));
            }
            let first = ["oneOf", "anyOf"].into_iter().find_map(|key| {
                map.get(key)
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
            });
            match first {
                Some(first) => schema = first,
                None => return Ok(Some(Cow::Borrowed(schema))),
            }
        }
    }

    fn all_of(&mut self, parts: &[Value], nesting: usize) -> Result<Value> {
        if nesting >= MAX_NESTING {
            bail!(TOO_DEEP);
        }
        let mut properties = Map::new();
        let mut required = Vec::new();
        let mut items: Option<Value> = None;
        for part in parts {
            // Each part resolves with a copy of the refs.
            let mark = self.refs.len();
            let resolved = self.resolve(part, nesting + 1)?;
            if let Some(resolved) = resolved.filter(|r| !is_falsy(r)) {
                if !is_falsy(&resolved["properties"]) {
                    for (k, v) in own_entries(&resolved["properties"]) {
                        let v = self.copy(&v)?;
                        properties.insert(k, v);
                    }
                    for (_, v) in own_entries(&resolved["required"]) {
                        required.push(self.copy(&v)?);
                    }
                }
                if items.is_none() && !is_falsy(&resolved["items"]) {
                    items = Some(self.copy(&resolved["items"])?);
                }
            }
            self.unwind(mark);
        }
        let mut merged = Map::new();
        merged.insert("type".into(), Value::String("object".into()));
        merged.insert("properties".into(), Value::Object(properties));
        merged.insert("required".into(), Value::Array(required));
        if let Some(items) = items {
            merged.insert("items".into(), items);
        }
        Ok(Value::Object(merged))
    }

    fn example(&mut self, schema: &Value, depth: usize) -> Result<Value> {
        let mark = self.refs.len();
        let out = self.example_here(schema, depth);
        self.unwind(mark);
        out
    }

    fn example_here(&mut self, schema: &Value, depth: usize) -> Result<Value> {
        self.charge(1)?;
        if is_falsy(schema) || depth > 8 {
            return Ok(Value::Null);
        }
        let Some(resolved) = self.resolve(schema, 0)? else {
            return Ok(Value::Null);
        };
        if is_falsy(&resolved) {
            return Ok(Value::Null);
        }
        if let Some(example) = resolved.get("example") {
            return self.copy(example);
        }
        if let Some(default) = resolved.get("default") {
            return self.copy(default);
        }
        if let Some(first) = resolved["enum"].as_array().and_then(|e| e.first()) {
            return self.copy(first);
        }
        let kind = match &resolved["type"] {
            Value::Array(a) => a.first().cloned().unwrap_or(Value::Null),
            other => other.clone(),
        };
        let kind = kind.as_str().unwrap_or_default();
        if kind == "object" || !is_falsy(&resolved["properties"]) {
            let mut out = Map::new();
            for (key, value) in own_entries(&resolved["properties"]) {
                let example = self.example(&value, depth + 1)?;
                out.insert(key, example);
            }
            return Ok(Value::Object(out));
        }
        if kind == "array" {
            // Math.max(minItems || 2, 1) items, at most 5.
            let min = &resolved["minItems"];
            let wanted = if is_falsy(min) {
                2.
            } else {
                // Math.max is NaN when either side is.
                let n = js_to_number(min);
                if n.is_nan() {
                    n
                } else {
                    n.max(1.)
                }
            };
            let count = if wanted.is_nan() {
                0
            } else {
                wanted.min(5.).ceil() as usize
            };
            let empty = Value::Object(Map::new());
            let items = match &resolved["items"] {
                v if is_falsy(v) => &empty,
                v => v,
            };
            let mut out = Vec::with_capacity(count);
            for _ in 0..count {
                out.push(self.example(items, depth + 1)?);
            }
            return Ok(Value::Array(out));
        }
        Ok(primitive(&resolved, kind))
    }
}

/// Bruno's schemaToExample of one schema in `spec`.
#[cfg(test)]
pub fn schema_to_example(schema: &Value, spec: &Value) -> Result<Value> {
    Generator::new(spec).example(schema, 0)
}

fn bounds(schema: &Value) -> (f64, f64) {
    let min = schema["minimum"].as_f64();
    let max = schema["maximum"].as_f64();
    let low = min.unwrap_or_else(|| 1_f64.min(max.unwrap_or(1.)));
    let high = max.unwrap_or_else(|| 100_f64.max(low));
    (low, high)
}

fn number(n: f64) -> Value {
    if n.fract() == 0. && n.abs() < 9.0e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

fn primitive(schema: &Value, kind: &str) -> Value {
    match kind {
        "integer" => number(bounds(schema).0.ceil()),
        "number" => number(bounds(schema).0),
        "boolean" => Value::Bool(true),
        "string" => Value::String(
            if schema["format"] == "uuid" {
                "00000000-0000-4000-8000-000000000000"
            } else {
                "string"
            }
            .into(),
        ),
        _ => Value::Null,
    }
}
