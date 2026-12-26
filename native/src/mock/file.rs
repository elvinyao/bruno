//! B17: a mock server file (`mocks/<name>.yml` in a workspace), as
//! bruno-filestore's `parseMockServer` reads it and `stringifyMockServer`
//! writes it with the `yaml` package: format 2.0.0, a v1 file migrated on
//! read, routes of other types kept as they are.
use anyhow::{anyhow, bail, Result};
use serde_yaml_ng::{Mapping, Value};

/// A mock server as the app holds it (Bruno's `BrunoMockServer`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MockServer {
    pub name: String,
    pub summary: Option<String>,
    pub version: Option<String>,
    /// `Number(config.port) || null`.
    pub port: Option<u32>,
    pub delay: u64,
    pub source: Option<Source>,
    pub routes: Vec<Route>,
    pub extensions: Option<Mapping>,
    /// The file was a v1 file, migrated on read.
    pub legacy_format: bool,
    /// The file's format is 2.x with x > 0: it is read but not written.
    pub newer_format_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Collection(String),
    Spec(String),
    /// A source this version does not model, written back unchanged.
    Unsupported(Value),
}

// Nearly every route is an http one: boxing it would only add a pointer.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Http(HttpRoute),
    /// A route of a type this version does not model (or a malformed
    /// http route): kept in the file, never served.
    Unsupported {
        uid: String,
        name: String,
        raw: Value,
    },
}

impl Route {
    pub fn uid(&self) -> &str {
        match self {
            Route::Http(r) => &r.uid,
            Route::Unsupported { uid, .. } => uid,
        }
    }
    pub fn set_uid(&mut self, value: String) {
        match self {
            Route::Http(r) => r.uid = value,
            Route::Unsupported { uid, .. } => *uid = value,
        }
    }
    pub fn name(&self) -> &str {
        match self {
            Route::Http(r) => &r.name,
            Route::Unsupported { name, .. } => name,
        }
    }
    pub fn http(&self) -> Option<&HttpRoute> {
        match self {
            Route::Http(r) => Some(r),
            Route::Unsupported { .. } => None,
        }
    }
    /// Bruno's `getUnsupportedMockResponseLabel`.
    pub fn unsupported_label(&self) -> Option<String> {
        let Route::Unsupported { raw, .. } = self else {
            return None;
        };
        let kind = raw
            .get("info")
            .and_then(|i| i.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("");
        Some(if kind == "http" {
            "Invalid http route · fix the file to edit it".into()
        } else {
            format!(
                "{} route · not supported in this version",
                if kind.is_empty() { "Unknown" } else { kind }
            )
        })
    }
}

/// A mock response (Bruno's `BrunoHttpMockRoute`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct HttpRoute {
    /// Never written: given by the store from the route's name.
    pub uid: String,
    pub name: String,
    pub description: String,
    pub docs: Option<String>,
    pub request: MockRequest,
    pub response: MockResponse,
    pub rules: Rules,
    pub origin: Option<Mapping>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MockRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<Pair>,
    pub params: Vec<Pair>,
    pub body: MockBody,
}

impl Default for MockRequest {
    fn default() -> Self {
        Self {
            url: "/".into(),
            method: "GET".into(),
            headers: Vec::new(),
            params: Vec::new(),
            body: MockBody::default(),
        }
    }
}

/// A header or parameter row.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub name: String,
    pub value: String,
    pub enabled: bool,
    pub description: String,
    /// A parameter's `type` (query or path).
    pub kind: Option<String>,
}

impl Pair {
    #[cfg(test)]
    pub fn new(name: &str, value: &str) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            enabled: true,
            description: String::new(),
            kind: None,
        }
    }
}

/// A request body: Bruno's mode, the text of the raw modes and the
/// entries of the list modes as the file writes them.
#[derive(Clone, Debug, PartialEq)]
pub struct MockBody {
    /// none, json, text, xml, sparql, formUrlEncoded, multipartForm or file.
    pub mode: String,
    pub data: String,
    pub entries: Vec<Value>,
}

impl Default for MockBody {
    fn default() -> Self {
        Self {
            mode: "none".into(),
            data: String::new(),
            entries: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MockResponse {
    pub status: i64,
    pub status_text: String,
    pub headers: Vec<Pair>,
    /// json, text, xml or html.
    pub body_type: String,
    pub content: String,
}

impl Default for MockResponse {
    fn default() -> Self {
        Self {
            status: 200,
            status_text: String::new(),
            headers: Vec::new(),
            body_type: "json".into(),
            content: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rules {
    /// `OR` (the file's `operation: any`); `AND` otherwise.
    pub any: bool,
    pub conditions: Vec<Condition>,
}

impl Rules {
    pub fn operator(&self) -> &'static str {
        if self.any {
            "OR"
        } else {
            "AND"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Condition {
    /// header, query, body or path; an empty target is not a rule.
    pub target: String,
    pub key: String,
    pub operator: String,
    pub value: String,
}

// ---------------------------------------------------------------------------
// JavaScript conversions

/// `String(value)` of a parsed YAML value.
pub fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => js_number_text(n.as_f64().unwrap_or(0.)),
        Value::String(s) => s.clone(),
        Value::Sequence(items) => items
            .iter()
            .map(|v| match v {
                Value::Null => String::new(),
                v => js_string(v),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Mapping(_) => "[object Object]".into(),
        Value::Tagged(t) => js_string(&t.value),
    }
}

/// filestore's `ensureString`: null and undefined give the fallback.
fn ensure_string(value: Option<&Value>, fallback: &str) -> String {
    match value {
        None | Some(Value::Null) => fallback.into(),
        Some(v) => js_string(v),
    }
}

/// JavaScript's `Number(text)` of a string.
pub fn js_number_of_str(text: &str) -> f64 {
    let t = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.;
    }
    let radix = |prefix: &str, radix: u32| {
        t.strip_prefix(prefix)
            .or_else(|| t.strip_prefix(&prefix.to_uppercase()))
            .map(|digits| {
                u64::from_str_radix(digits, radix)
                    .map(|n| n as f64)
                    .unwrap_or(f64::NAN)
            })
    };
    if let Some(n) = radix("0x", 16)
        .or_else(|| radix("0o", 8))
        .or_else(|| radix("0b", 2))
    {
        return n;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let ok = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if !ok {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// JavaScript's `Number(value)`.
pub fn js_number(value: Option<&Value>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Value::Null) => 0.,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => js_number_of_str(s),
        Some(Value::Sequence(items)) => match items.as_slice() {
            [] => 0.,
            [one] => js_number_of_str(&js_string(one)),
            _ => f64::NAN,
        },
        Some(Value::Mapping(_)) => f64::NAN,
        Some(Value::Tagged(t)) => js_number(Some(&t.value)),
    }
}

/// `Number(x) || fallback`: NaN and 0 give the fallback.
fn number_or(value: Option<&Value>, fallback: f64) -> f64 {
    let n = js_number(value);
    if n.is_nan() || n == 0. {
        fallback
    } else {
        n
    }
}

/// `String(n)` of a JavaScript number.
pub fn js_number_text(n: f64) -> String {
    crate::vartype::js_number(n)
}

fn non_empty(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn record(value: Option<&Value>) -> Option<&Mapping> {
    value.and_then(Value::as_mapping)
}

fn get<'a>(map: Option<&'a Mapping>, key: &str) -> Option<&'a Value> {
    map.and_then(|m| m.get(key))
}

fn absent(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null))
}

fn optional_object(value: Option<&Value>) -> bool {
    absent(value) || matches!(value, Some(Value::Mapping(_)))
}

fn optional_object_list(value: Option<&Value>) -> bool {
    absent(value)
        || matches!(value, Some(Value::Sequence(items)) if items.iter().all(Value::is_mapping))
}

// ---------------------------------------------------------------------------
// Reading

/// The error code of a file this version cannot read.
pub const FORMAT_UNSUPPORTED: &str = "MOCK_SERVER_FORMAT_UNSUPPORTED";

fn supported_minor(version: Option<&Value>) -> Result<u64> {
    let (major, minor) = match version {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            let mut parts = s.split('.').map(js_number_of_str);
            (
                parts.next().unwrap_or(f64::NAN),
                parts.next().unwrap_or(f64::NAN),
            )
        }
        None => (2., 0.),
        _ => (f64::NAN, f64::NAN),
    };
    if major != 2. {
        let shown = version.map(js_string).unwrap_or_default();
        if major.is_finite() && major > 2. {
            bail!("{FORMAT_UNSUPPORTED}: Mock server file format {shown} was written by a newer version of Bruno");
        }
        bail!("{FORMAT_UNSUPPORTED}: Unsupported mock server file format");
    }
    Ok(if minor.is_finite() && minor > 0. {
        minor as u64
    } else {
        0
    })
}

/// The message of a read error, without its code.
pub fn error_message(error: &anyhow::Error) -> String {
    let text = error.to_string();
    text.strip_prefix(&format!("{FORMAT_UNSUPPORTED}: "))
        .map(str::to_owned)
        .unwrap_or(text)
}

fn read_source(source: Option<&Value>) -> Option<Source> {
    let map = record(source)?;
    let kind = map.get("type").and_then(Value::as_str);
    let path = non_empty(map.get("path"));
    match (kind, path) {
        (Some("opencollection"), Some(path)) => Some(Source::Collection(path)),
        (Some("openapi"), Some(path)) if map.get("url").is_none() => Some(Source::Spec(path)),
        _ => Some(Source::Unsupported(Value::Mapping(map.clone()))),
    }
}

fn description_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        other => ensure_string(get(record(other), "content"), ""),
    }
}

/// `toBrunoHttpHeaders` / `toBrunoParams` of a row list.
fn read_pairs(value: Option<&Value>, params: bool) -> Vec<Pair> {
    let Some(Value::Sequence(rows)) = value else {
        return Vec::new();
    };
    rows.iter()
        .map(|row| {
            let map = row.as_mapping();
            let enabled = match get(map, "disabled") {
                Some(Value::Bool(true)) => false,
                // A header's `disabled` key turns it off only when true;
                // a parameter's the same (`disabled !== true`).
                _ => true,
            };
            let description = match get(map, "description") {
                Some(Value::String(s)) if !params || !s.trim().is_empty() => s.clone(),
                Some(Value::Mapping(m)) => {
                    let content = ensure_string(m.get("content"), "");
                    if params && content.trim().is_empty() {
                        String::new()
                    } else {
                        content
                    }
                }
                _ => String::new(),
            };
            Pair {
                name: ensure_string(get(map, "name"), ""),
                value: ensure_string(get(map, "value"), ""),
                enabled,
                description,
                kind: if params {
                    get(map, "type").map(js_string)
                } else {
                    None
                },
            }
        })
        .collect()
}

const LIST_BODY_TYPES: [&str; 3] = ["form-urlencoded", "multipart-form", "file"];

/// `toBrunoBody`, keeping list entries as `toOpenCollectionBody` writes
/// them back.
fn read_body(value: Option<&Value>) -> MockBody {
    let Some(map) = record(value) else {
        return MockBody::default();
    };
    let data = map.get("data");
    let raw = |mode: &str| MockBody {
        mode: mode.into(),
        data: match data {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => js_string(other),
        },
        entries: Vec::new(),
    };
    let rows = || match data {
        Some(Value::Sequence(items)) => items.clone(),
        _ => Vec::new(),
    };
    match map.get("type").and_then(Value::as_str) {
        Some("json") => raw("json"),
        Some("text") => raw("text"),
        Some("xml") => raw("xml"),
        Some("sparql") => raw("sparql"),
        Some("form-urlencoded") => MockBody {
            mode: "formUrlEncoded".into(),
            data: String::new(),
            entries: rows().iter().map(form_entry).collect(),
        },
        Some("multipart-form") => MockBody {
            mode: "multipartForm".into(),
            data: String::new(),
            entries: rows().iter().map(multipart_entry).collect(),
        },
        Some("file") => MockBody {
            mode: "file".into(),
            data: String::new(),
            entries: rows().iter().map(file_entry).collect(),
        },
        _ => MockBody::default(),
    }
}

fn entry_description(map: Option<&Mapping>) -> Option<String> {
    let text = match get(map, "description") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Mapping(m)) => ensure_string(m.get("content"), ""),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some(text)
}

fn falsy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => !b,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().is_none_or(|f| f == 0. || f.is_nan()),
        _ => false,
    }
}

fn form_entry(row: &Value) -> Value {
    let map = row.as_mapping();
    let mut out = Mapping::new();
    out.insert("name".into(), ensure_string(get(map, "name"), "").into());
    out.insert("value".into(), ensure_string(get(map, "value"), "").into());
    if let Some(d) = entry_description(map) {
        out.insert("description".into(), d.into());
    }
    if get(map, "disabled") == Some(&Value::Bool(true)) {
        out.insert("disabled".into(), true.into());
    }
    Value::Mapping(out)
}

fn multipart_entry(row: &Value) -> Value {
    let map = row.as_mapping();
    let kind = get(map, "type").cloned();
    let is_file = kind.as_ref().and_then(Value::as_str) == Some("file");
    let mut out = Mapping::new();
    out.insert("name".into(), ensure_string(get(map, "name"), "").into());
    if let Some(kind) = kind {
        out.insert("type".into(), kind);
    }
    let value = if is_file {
        match get(map, "value") {
            v if falsy(v) => Value::Sequence(Vec::new()),
            Some(v) => v.clone(),
            None => Value::Sequence(Vec::new()),
        }
    } else {
        Value::String(ensure_string(get(map, "value"), ""))
    };
    // `entry.value || (file ? [] : '')` on the way out.
    let value = if falsy(Some(&value)) {
        if is_file {
            Value::Sequence(Vec::new())
        } else {
            Value::String(String::new())
        }
    } else {
        value
    };
    out.insert("value".into(), value);
    if let Some(Value::String(ct)) = get(map, "contentType") {
        if !ct.trim().is_empty() {
            out.insert("contentType".into(), ct.clone().into());
        }
    }
    if let Some(d) = entry_description(map) {
        out.insert("description".into(), d.into());
    }
    if get(map, "disabled") == Some(&Value::Bool(true)) {
        out.insert("disabled".into(), true.into());
    }
    Value::Mapping(out)
}

fn file_entry(row: &Value) -> Value {
    let map = row.as_mapping();
    let text = |key: &str| match get(map, key) {
        v if falsy(v) => Value::String(String::new()),
        Some(v) => v.clone(),
        None => Value::String(String::new()),
    };
    let mut out = Mapping::new();
    out.insert("filePath".into(), text("filePath"));
    out.insert("contentType".into(), text("contentType"));
    out.insert(
        "selected".into(),
        match get(map, "selected") {
            None | Some(Value::Null) => false.into(),
            Some(v) => v.clone(),
        },
    );
    if let Some(d) = entry_description(map) {
        out.insert("description".into(), d.into());
    }
    Value::Mapping(out)
}

fn read_rules(value: Option<&Value>) -> Rules {
    let map = record(value);
    let any = get(map, "operation").and_then(Value::as_str) == Some("any");
    let conditions = match get(map, "conditions") {
        Some(Value::Sequence(rows)) => rows
            .iter()
            .map(|row| {
                let c = row.as_mapping();
                let source = ensure_string(get(c, "source"), "");
                Condition {
                    // `target` is the v1 name for `source`.
                    target: if source.is_empty() {
                        ensure_string(get(c, "target"), "")
                    } else {
                        source
                    },
                    key: ensure_string(get(c, "key"), ""),
                    operator: ensure_string(get(c, "operator"), "equals"),
                    value: match get(c, "value") {
                        None | Some(Value::Null) => String::new(),
                        Some(v) => js_string(v),
                    },
                }
            })
            .collect(),
        _ => Vec::new(),
    };
    Rules { any, conditions }
}

fn is_http_route(route: &Mapping) -> bool {
    match get(record(route.get("info")), "type") {
        Some(Value::String(t)) => t == "http",
        None => route.get("http").is_some_and(Value::is_mapping),
        _ => false,
    }
}

fn well_formed(route: &Mapping) -> bool {
    let http = route.get("http");
    let request = get(record(http), "request");
    let response = get(record(http), "response");
    let req = record(request);
    let res = record(response);
    let body = get(req, "body");
    let list_body = get(record(body), "type")
        .and_then(Value::as_str)
        .is_some_and(|t| LIST_BODY_TYPES.contains(&t));
    let matcher = route.get("match");
    optional_object(http)
        && optional_object(request)
        && optional_object(response)
        && optional_object_list(get(req, "headers"))
        && optional_object_list(get(req, "params"))
        && optional_object(body)
        && (!list_body || optional_object_list(get(record(body), "data")))
        && optional_object_list(get(res, "headers"))
        && optional_object(get(res, "body"))
        && optional_object(matcher)
        && optional_object_list(get(record(matcher), "conditions"))
}

const UNTITLED: &str = "Untitled Mock Response";

fn read_route(value: &Value) -> Route {
    if let Some(route) = value.as_mapping() {
        if is_http_route(route) && well_formed(route) {
            let info = record(route.get("info"));
            let http = record(route.get("http"));
            let req = record(get(http, "request"));
            let res = record(get(http, "response"));
            let status = number_or(get(res, "status"), 200.);
            let status = status as i64;
            let status_text = ensure_string(get(res, "statusText"), "");
            let res_body = record(get(res, "body"));
            return Route::Http(HttpRoute {
                uid: String::new(),
                name: ensure_string(get(info, "name"), UNTITLED),
                description: description_of(get(info, "description")),
                docs: non_empty(route.get("docs")),
                request: MockRequest {
                    url: ensure_string(get(req, "url"), "/"),
                    method: ensure_string(get(req, "method"), "GET"),
                    headers: read_pairs(get(req, "headers"), false),
                    params: read_pairs(get(req, "params"), true),
                    body: read_body(get(req, "body")),
                },
                response: MockResponse {
                    status,
                    status_text: if status_text == "OK" && status != 200 {
                        String::new()
                    } else {
                        status_text
                    },
                    headers: read_pairs(get(res, "headers"), false),
                    body_type: ensure_string(get(res_body, "type"), "json"),
                    content: ensure_string(get(res_body, "data"), ""),
                },
                rules: read_rules(route.get("match")),
                origin: record(route.get("origin")).cloned(),
            });
        }
    }
    Route::Unsupported {
        uid: String::new(),
        name: ensure_string(
            get(record(get(value.as_mapping(), "info")), "name"),
            UNTITLED,
        ),
        raw: value.clone(),
    }
}

/// filestore's `isMockServerV1`.
fn is_v1(doc: &Mapping) -> bool {
    let routes: Vec<Option<&Mapping>> = match doc.get("routes") {
        Some(Value::Sequence(items)) => items.iter().map(Value::as_mapping).collect(),
        _ => Vec::new(),
    };
    let has_v2 = routes.iter().any(|r| {
        get(*r, "info").is_some_and(Value::is_mapping)
            || get(*r, "http").is_some()
            || get(*r, "graphql").is_some()
    });
    let has_v1 = routes.iter().any(|r| {
        ["name", "request", "response", "rules", "copiedFrom"]
            .iter()
            .any(|k| get(*r, k).is_some())
    });
    doc.get("mockserver").is_none()
        && !has_v2
        && (has_v1 || doc.get("mock").is_some_and(Value::is_mapping))
}

fn insert_some(map: &mut Mapping, key: &str, value: Option<Value>) {
    if let Some(v) = value {
        map.insert(key.into(), v);
    }
}

/// filestore's `migrateV1ToV2`. Keys whose JS value is `undefined` are
/// left out (the JS reader treats both alike).
fn migrate_v1(doc: &Mapping) -> Mapping {
    let mock = record(doc.get("mock")).or_else(|| record(doc.get("config")));
    let mut info = Mapping::new();
    insert_some(
        &mut info,
        "name",
        get(record(doc.get("info")), "name").cloned(),
    );
    info.insert("type".into(), "mock".into());
    let mut config = Mapping::new();
    insert_some(&mut config, "port", get(mock, "port").cloned());
    insert_some(&mut config, "delay", get(mock, "delay").cloned());
    let source = record(get(mock, "source"));
    let kind = match get(source, "type").and_then(Value::as_str) {
        Some("collection") => Some("opencollection"),
        Some("spec") => Some("openapi"),
        _ => None,
    };
    if let (Some(kind), Some(path)) = (kind, non_empty(get(source, "path"))) {
        let mut s = Mapping::new();
        s.insert("type".into(), kind.into());
        s.insert("path".into(), path.into());
        config.insert("source".into(), Value::Mapping(s));
    }
    let routes = match doc.get("routes") {
        Some(Value::Sequence(items)) => items
            .iter()
            .map(|route| {
                let r = route.as_mapping();
                let mut info = Mapping::new();
                insert_some(&mut info, "name", get(r, "name").cloned());
                insert_some(&mut info, "description", get(r, "description").cloned());
                info.insert("type".into(), "http".into());
                let mut http = Mapping::new();
                insert_some(&mut http, "request", get(r, "request").cloned());
                insert_some(&mut http, "response", get(r, "response").cloned());
                let rules = record(get(r, "rules"));
                let mut matcher = Mapping::new();
                matcher.insert(
                    "operation".into(),
                    if get(rules, "operator").and_then(Value::as_str) == Some("OR") {
                        "any"
                    } else {
                        "all"
                    }
                    .into(),
                );
                let conditions = match get(rules, "conditions") {
                    Some(Value::Sequence(items)) => items
                        .iter()
                        .map(|c| {
                            let mut out = Mapping::new();
                            if let Some(m) = c.as_mapping() {
                                for (k, v) in m {
                                    if k != "target" && k != "operator" {
                                        out.insert(k.clone(), v.clone());
                                    }
                                }
                                insert_some(&mut out, "source", m.get("target").cloned());
                                let op = m.get("operator").cloned();
                                let op = match op.as_ref().and_then(Value::as_str) {
                                    Some("regex") => Some("matches".into()),
                                    Some("not_equals") => Some("notEquals".into()),
                                    _ => op,
                                };
                                insert_some(&mut out, "operator", op);
                            }
                            Value::Mapping(out)
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                matcher.insert("conditions".into(), Value::Sequence(conditions));
                let mut out = Mapping::new();
                out.insert("info".into(), Value::Mapping(info));
                out.insert("http".into(), Value::Mapping(http));
                out.insert("match".into(), Value::Mapping(matcher));
                let copied = record(get(r, "copiedFrom"));
                if let Some(request) = non_empty(get(copied, "requestPath")) {
                    if request != "openapi-spec" {
                        let mut origin = Mapping::new();
                        origin.insert("type".into(), "opencollection".into());
                        origin.insert("request".into(), request.into());
                        if let Some(example) = non_empty(get(copied, "example")) {
                            origin.insert("example".into(), example.into());
                        }
                        out.insert("origin".into(), Value::Mapping(origin));
                    }
                }
                Value::Mapping(out)
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut out = Mapping::new();
    out.insert("mockserver".into(), "2.0.0".into());
    out.insert("info".into(), Value::Mapping(info));
    out.insert("config".into(), Value::Mapping(config));
    out.insert("routes".into(), Value::Sequence(routes));
    out
}

/// filestore's `parseMockServer`.
pub fn parse(text: &str) -> Result<MockServer> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let parsed: Value = if text.trim().is_empty() {
        Value::Null
    } else {
        serde_yaml_ng::from_str(text).map_err(|e| anyhow!("{e}"))?
    };
    let Value::Mapping(mut doc) = parsed else {
        bail!("Invalid mock server file");
    };
    let legacy = is_v1(&doc);
    if legacy {
        doc = migrate_v1(&doc);
    }
    let minor = supported_minor(doc.get("mockserver"))?;
    let info = record(doc.get("info"));
    let config = record(doc.get("config"));
    let port = number_or(get(config, "port"), 0.);
    let delay = number_or(get(config, "delay"), 0.);
    Ok(MockServer {
        name: ensure_string(get(info, "name"), "Mock Server"),
        summary: non_empty(get(info, "summary")),
        version: non_empty(get(info, "version")),
        port: (port > 0. && port.is_finite()).then(|| port.min(u32::MAX as f64) as u32),
        delay: if delay > 0. && delay.is_finite() {
            delay as u64
        } else {
            0
        },
        source: read_source(get(config, "source")),
        routes: match doc.get("routes") {
            Some(Value::Sequence(items)) => items.iter().map(read_route).collect(),
            _ => Vec::new(),
        },
        extensions: record(doc.get("extensions")).cloned(),
        legacy_format: legacy,
        newer_format_version: (minor > 0)
            .then(|| doc.get("mockserver").map(js_string).unwrap_or_default()),
    })
}

// ---------------------------------------------------------------------------
// Writing

/// A node to write, its keys in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Str(String),
    Raw(String),
    Map(Vec<(String, Node)>),
    Seq(Vec<Node>),
}

fn s(text: &str) -> Node {
    Node::Str(text.into())
}

/// A parsed YAML value as a node, its mapping order kept.
pub fn node_of(value: &Value) -> Node {
    match value {
        Value::Null => Node::Raw("null".into()),
        Value::Bool(b) => Node::Raw(b.to_string()),
        Value::Number(n) => Node::Raw(match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => i.to_string(),
            (_, Some(u)) => u.to_string(),
            _ => {
                let f = n.as_f64().unwrap_or(0.);
                if f.is_nan() {
                    ".nan".into()
                } else if f.is_infinite() {
                    if f > 0. { ".inf" } else { "-.inf" }.into()
                } else {
                    js_number_text(f)
                }
            }
        }),
        Value::String(text) => Node::Str(text.clone()),
        Value::Sequence(items) => Node::Seq(items.iter().map(node_of).collect()),
        Value::Mapping(map) => {
            Node::Map(map.iter().map(|(k, v)| (key_text(k), node_of(v))).collect())
        }
        Value::Tagged(t) => node_of(&t.value),
    }
}

fn key_text(key: &Value) -> String {
    match key {
        Value::String(s) => s.clone(),
        other => js_string(other),
    }
}

fn pairs_node(rows: &[Pair], descriptions: bool, kind: bool) -> Node {
    Node::Seq(
        rows.iter()
            .map(|row| {
                let mut out = vec![
                    ("name".into(), s(&row.name)),
                    ("value".into(), s(&row.value)),
                ];
                if kind {
                    if let Some(k) = &row.kind {
                        out.push(("type".into(), s(k)));
                    }
                }
                if descriptions && !row.description.trim().is_empty() {
                    out.push(("description".into(), s(&row.description)));
                }
                if !row.enabled {
                    out.push(("disabled".into(), Node::Raw("true".into())));
                }
                Node::Map(out)
            })
            .collect(),
    )
}

fn body_node(body: &MockBody) -> Option<Node> {
    let raw = |kind: &str| {
        Some(Node::Map(vec![
            ("type".into(), s(kind)),
            ("data".into(), s(&body.data)),
        ]))
    };
    let list = |kind: &str| {
        Some(Node::Map(vec![
            ("type".into(), s(kind)),
            (
                "data".into(),
                Node::Seq(body.entries.iter().map(node_of).collect()),
            ),
        ]))
    };
    match body.mode.as_str() {
        "json" => raw("json"),
        "text" => raw("text"),
        "xml" => raw("xml"),
        "sparql" => raw("sparql"),
        "formUrlEncoded" => list("form-urlencoded"),
        "multipartForm" => list("multipart-form"),
        "file" => list("file"),
        _ => None,
    }
}

fn route_node(route: &HttpRoute) -> Node {
    let mut info = vec![(
        "name".to_owned(),
        s(if route.name.is_empty() {
            UNTITLED
        } else {
            &route.name
        }),
    )];
    if !route.description.trim().is_empty() {
        info.push(("description".into(), s(&route.description)));
    }
    info.push(("type".into(), s("http")));
    let req = &route.request;
    let mut request = vec![
        (
            "method".to_owned(),
            s(if req.method.is_empty() {
                "GET"
            } else {
                &req.method
            }),
        ),
        (
            "url".to_owned(),
            s(if req.url.is_empty() { "/" } else { &req.url }),
        ),
    ];
    if !req.headers.is_empty() {
        request.push(("headers".into(), pairs_node(&req.headers, true, false)));
    }
    if !req.params.is_empty() {
        request.push(("params".into(), pairs_node(&req.params, true, true)));
    }
    if let Some(body) = body_node(&req.body) {
        request.push(("body".into(), body));
    }
    let res = &route.response;
    let mut response = vec![(
        "status".to_owned(),
        Node::Raw(if res.status == 0 { 200 } else { res.status }.to_string()),
    )];
    if !res.status_text.trim().is_empty() {
        response.push(("statusText".into(), s(&res.status_text)));
    }
    if !res.headers.is_empty() {
        response.push(("headers".into(), pairs_node(&res.headers, false, false)));
    }
    if !res.body_type.is_empty() {
        response.push((
            "body".into(),
            Node::Map(vec![
                ("type".into(), s(&res.body_type)),
                ("data".into(), s(&res.content)),
            ]),
        ));
    }
    let mut out = vec![
        ("info".to_owned(), Node::Map(info)),
        (
            "http".to_owned(),
            Node::Map(vec![
                ("request".into(), Node::Map(request)),
                ("response".into(), Node::Map(response)),
            ]),
        ),
    ];
    let conditions: Vec<&Condition> = route
        .rules
        .conditions
        .iter()
        .filter(|c| !c.target.trim().is_empty())
        .collect();
    if !conditions.is_empty() {
        out.push((
            "match".into(),
            Node::Map(vec![
                (
                    "operation".into(),
                    s(if route.rules.any { "any" } else { "all" }),
                ),
                (
                    "conditions".into(),
                    Node::Seq(
                        conditions
                            .iter()
                            .map(|c| {
                                let mut row = vec![("source".to_owned(), s(&c.target))];
                                if !c.key.is_empty() {
                                    row.push(("key".into(), s(&c.key)));
                                }
                                row.push((
                                    "operator".into(),
                                    s(if c.operator.is_empty() {
                                        "equals"
                                    } else {
                                        &c.operator
                                    }),
                                ));
                                if !c.value.is_empty() {
                                    row.push(("value".into(), s(&c.value)));
                                }
                                Node::Map(row)
                            })
                            .collect(),
                    ),
                ),
            ]),
        ));
    }
    if let Some(origin) = &route.origin {
        out.push(("origin".into(), node_of(&Value::Mapping(origin.clone()))));
    }
    if let Some(docs) = route.docs.as_ref().filter(|d| !d.trim().is_empty()) {
        out.push(("docs".into(), s(docs)));
    }
    Node::Map(out)
}

/// filestore's `stringifyMockServer`.
pub fn stringify(server: &MockServer) -> String {
    let mut info = vec![(
        "name".to_owned(),
        s(if server.name.trim().is_empty() {
            "Mock Server"
        } else {
            &server.name
        }),
    )];
    if let Some(summary) = server.summary.as_ref().filter(|t| !t.trim().is_empty()) {
        info.push(("summary".into(), s(summary)));
    }
    if let Some(version) = server.version.as_ref().filter(|t| !t.trim().is_empty()) {
        info.push(("version".into(), s(version)));
    }
    info.push(("type".into(), s("mock")));
    let mut config = vec![(
        "port".to_owned(),
        Node::Raw(server.port.filter(|p| *p > 0).unwrap_or(4000).to_string()),
    )];
    if server.delay > 0 {
        config.push(("delay".into(), Node::Raw(server.delay.to_string())));
    }
    match &server.source {
        Some(Source::Collection(path)) => config.push((
            "source".into(),
            Node::Map(vec![
                ("type".into(), s("opencollection")),
                ("path".into(), s(path)),
            ]),
        )),
        Some(Source::Spec(path)) => config.push((
            "source".into(),
            Node::Map(vec![
                ("type".into(), s("openapi")),
                ("path".into(), s(path)),
            ]),
        )),
        Some(Source::Unsupported(raw)) => config.push(("source".into(), node_of(raw))),
        None => {}
    }
    let mut root = vec![
        ("mockserver".to_owned(), s("2.0.0")),
        ("info".to_owned(), Node::Map(info)),
        ("config".to_owned(), Node::Map(config)),
    ];
    if !server.routes.is_empty() {
        root.push((
            "routes".into(),
            Node::Seq(
                server
                    .routes
                    .iter()
                    .map(|r| match r {
                        Route::Http(route) => route_node(route),
                        Route::Unsupported { raw, .. } => node_of(raw),
                    })
                    .collect(),
            ),
        ));
    }
    if let Some(ext) = server.extensions.as_ref().filter(|e| !e.is_empty()) {
        root.push(("extensions".into(), node_of(&Value::Mapping(ext.clone()))));
    }
    stringify_yml(&Node::Map(root))
}

/// The top-level keys filestore's `stringifyYml` puts a blank line before.
const BLOCK_KEYS: [&str; 12] = [
    "info",
    "http",
    "graphql",
    "grpc",
    "websocket",
    "routes",
    "runtime",
    "settings",
    "examples",
    "docs",
    "items",
    "request",
];

/// filestore's `stringifyYml` (`YAML.stringify` with `lineWidth: 0`,
/// `indent: 2`, plain strings by default), then its blank lines.
pub fn stringify_yml(root: &Node) -> String {
    let mut out = String::new();
    match root {
        Node::Map(entries) if !entries.is_empty() => map_body(&mut out, entries, 0),
        other => {
            out.push_str(&inline_value(other, ""));
            out.push('\n');
        }
    }
    let mut result: Vec<&str> = Vec::new();
    for (i, line) in out.split('\n').enumerate() {
        if i > 0 && !line.starts_with(' ') && !line.starts_with('\t') {
            let key = line.split(':').next().unwrap_or("");
            if BLOCK_KEYS.contains(&key) && result.last().is_some_and(|l| !l.trim().is_empty()) {
                result.push("");
            }
        }
        result.push(line);
    }
    result.join("\n")
}

fn pad(n: usize) -> String {
    " ".repeat(n)
}

/// A scalar or empty collection written after `key: ` or `- `; `indent`
/// is the indent of the block scalar's lines.
fn inline_value(node: &Node, indent: &str) -> String {
    match node {
        Node::Str(text) => scalar(text, indent),
        Node::Raw(text) => text.clone(),
        Node::Map(entries) if entries.is_empty() => "{}".into(),
        Node::Seq(items) if items.is_empty() => "[]".into(),
        _ => String::new(),
    }
}

fn nested(node: &Node) -> bool {
    matches!(node, Node::Map(e) if !e.is_empty()) || matches!(node, Node::Seq(i) if !i.is_empty())
}

/// The entries of a mapping, each starting at column `col`.
fn map_body(out: &mut String, entries: &[(String, Node)], col: usize) {
    for (i, (key, value)) in entries.iter().enumerate() {
        if i > 0 {
            out.push_str(&pad(col));
        }
        entry(out, key, value, col);
    }
}

/// One `key: value` whose key already sits at column `col`.
fn entry(out: &mut String, key: &str, value: &Node, col: usize) {
    out.push_str(&key_scalar(key));
    out.push(':');
    match value {
        Node::Map(entries) if !entries.is_empty() => {
            out.push('\n');
            out.push_str(&pad(col + 2));
            map_body(out, entries, col + 2);
        }
        Node::Seq(items) if !items.is_empty() => {
            out.push('\n');
            seq_body(out, items, col + 2);
        }
        other => {
            out.push(' ');
            out.push_str(&inline_value(other, &pad(col + 2)));
            out.push('\n');
        }
    }
}

/// The items of a sequence, each `- ` at column `col`.
fn seq_body(out: &mut String, items: &[Node], col: usize) {
    for item in items {
        out.push_str(&pad(col));
        out.push_str("- ");
        match item {
            Node::Map(entries) if !entries.is_empty() => map_body(out, entries, col + 2),
            Node::Seq(inner) if !inner.is_empty() => {
                // `- - x`: the inner sequence's first item on this line.
                let mut sub = String::new();
                seq_body(&mut sub, inner, col + 2);
                out.push_str(sub.trim_start());
            }
            other => {
                out.push_str(&inline_value(other, &pad(col + 2)));
                out.push('\n');
            }
        }
        debug_assert!(!nested(item) || out.ends_with('\n'));
    }
}

fn key_scalar(key: &str) -> String {
    if key.contains('\n') {
        return double_quoted(key);
    }
    crate::collnew::yaml_string(key)
}

/// A string as the `yaml` package writes it: single-line strings plain or
/// quoted, multi-line strings as a literal block.
pub fn scalar(text: &str, indent: &str) -> String {
    if !text.contains('\n') {
        return crate::collnew::yaml_string(text);
    }
    // Control characters besides tab and newline force double quotes.
    if text.chars().any(|c| {
        ((c as u32) < 0x20 && c != '\t' && c != '\n') || ('\u{7f}'..='\u{9f}').contains(&c)
    }) {
        return double_quoted(text);
    }
    block_literal(text, indent)
}

fn double_quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || ('\u{7f}'..='\u{9f}').contains(&c) => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `yaml` package's `blockString` (literal, no comment).
fn block_literal(value: &str, indent: &str) -> String {
    let ends_in_blank_line = {
        let after = value.rsplit('\n').next().unwrap_or("");
        !after.is_empty() && after.chars().all(|c| c == ' ' || c == '\t')
    };
    if ends_in_blank_line || value.chars().all(char::is_whitespace) {
        return double_quoted(value);
    }
    let end_start = value.trim_end_matches(['\n', '\t', ' ']).len();
    let end = &value[end_start..];
    let chomp = match end.find('\n') {
        None => "-",
        Some(pos) if value == end || pos != end.len() - 1 => "+",
        Some(_) => "",
    };
    let mut body = value;
    let mut tail = String::new();
    if !end.is_empty() {
        body = &value[..end_start];
        let e = end.strip_suffix('\n').unwrap_or(end);
        // `end.replace(/\n+(?!\n|$)/g, '$&' + indent)`.
        let chars: Vec<char> = e.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '\n' {
                let mut j = i;
                while j < chars.len() && chars[j] == '\n' {
                    tail.push('\n');
                    j += 1;
                }
                if j < chars.len() {
                    tail.push_str(indent);
                }
                i = j;
            } else {
                tail.push(chars[i]);
                i += 1;
            }
        }
    }
    let mut start_with_space = false;
    let mut start_nl: Option<usize> = None;
    let mut start_end = 0;
    for (i, c) in body.char_indices() {
        match c {
            ' ' => start_with_space = true,
            '\n' => start_nl = Some(i),
            _ => {
                start_end = i;
                break;
            }
        }
        start_end = i + c.len_utf8();
    }
    let start_len = match start_nl {
        Some(nl) if nl < start_end => nl + 1,
        _ => 0,
    };
    let start = with_indent_after_newlines(&body[..start_len], indent);
    let rest = with_indent_after_newlines(&body[start_len..], indent);
    let header = format!(
        "{}{chomp}",
        if start_with_space {
            if indent.is_empty() {
                "1"
            } else {
                "2"
            }
        } else {
            ""
        }
    );
    format!("|{header}\n{indent}{start}{rest}{tail}")
}

/// `text.replace(/\n+/g, '$&' + indent)`.
fn with_indent_after_newlines(text: &str, indent: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek() != Some(&'\n') {
            out.push_str(indent);
        }
    }
    out
}
