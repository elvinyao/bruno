//! B17: mock responses as routes (`@usebruno/common`'s
//! `extractMockRoutePath`, mock-response-routes, the app's route table),
//! how a request finds its route (mock-server's `findRouteMatches`), and
//! the app's helpers: demo request, Try URL, examples copied to mock
//! responses and the syncs.
use super::file::{HttpRoute, MockBody, MockRequest, MockResponse, Pair, Route, Rules};
use super::rules::Candidate;
use std::collections::HashMap;

/// `encodeURIComponent`.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for b in text.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || "-_.!~*'()".contains(c) {
            out.push(c);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `decodeURIComponent`, `None` where it would throw.
pub fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn host_path(cleaned: &str) -> Option<String> {
    use std::sync::OnceLock;
    static PATTERNS: OnceLock<[regex::Regex; 3]> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            r"^(?:\d{1,3}\.){3}\d{1,3}(?::\d+)?(/[^?#]*)?",
            r"^(?:[a-zA-Z0-9-]+\.)+[a-zA-Z0-9-]+(?::\d+)?(/[^?#]*)?",
            r"^[a-zA-Z0-9-]+:\d+(/[^?#]*)?",
        ]
        .map(|p| regex::Regex::new(p).expect("a valid pattern"))
    });
    patterns.iter().find_map(|re| {
        re.captures(cleaned).map(|c| {
            c.get(1)
                .map_or_else(|| "/".to_owned(), |m| m.as_str().to_owned())
        })
    })
}

/// `extractMockRoutePath`: a request URL as a route path, without scheme,
/// host, leading `{{var}}` or query, `{{var}}` turned into `:var`.
pub fn route_path(raw: &str) -> String {
    if raw.is_empty() {
        return "/".into();
    }
    let mut cleaned = raw.trim().to_owned();
    if let Some(m) = regex::Regex::new(r"^\{\{[^}]+\}\}")
        .ok()
        .and_then(|re| re.find(&cleaned).map(|m| m.end()))
    {
        cleaned = cleaned[m..].to_owned();
    }
    if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
        match url::Url::parse(&cleaned) {
            Ok(url) => cleaned = url.path().to_owned(),
            Err(_) => {
                let without = cleaned
                    .trim_start_matches("https://")
                    .trim_start_matches("http://");
                cleaned = match without.find('/') {
                    None => "/".into(),
                    Some(i) => without[i..].to_owned(),
                };
                if let Some(q) = cleaned.find('?') {
                    cleaned.truncate(q);
                }
            }
        }
    } else {
        if let Some(path) = host_path(&cleaned) {
            cleaned = path;
        }
        if let Some(q) = cleaned.find('?') {
            cleaned.truncate(q);
        }
    }
    let vars = regex::Regex::new(r"\{\{([^}]+)\}\}").expect("a valid pattern");
    cleaned = vars.replace_all(&cleaned, ":$1").into_owned();
    if !cleaned.starts_with('/') {
        cleaned.insert(0, '/');
    }
    if cleaned.len() > 1 && cleaned.ends_with('/') {
        cleaned.pop();
    }
    let slashes = regex::Regex::new("/+").expect("a valid pattern");
    let cleaned = slashes.replace_all(&cleaned, "/").into_owned();
    if cleaned.is_empty() {
        "/".into()
    } else {
        cleaned
    }
}

/// `getMockResponseRouteKey`: `METHOD path::status`.
pub fn route_key(route: &HttpRoute) -> String {
    format!(
        "{} {}::{}",
        method_of(&route.request),
        route_path(&route.request.url),
        if route.response.status == 0 {
            200
        } else {
            route.response.status
        }
    )
}

pub fn method_of(request: &MockRequest) -> String {
    if request.method.is_empty() {
        "GET".into()
    } else {
        request.method.to_uppercase()
    }
}

/// What a route serves (`normalizeMockResponseEntry`): enabled named
/// headers only.
#[derive(Clone, Debug, PartialEq)]
pub struct Served {
    pub status: i64,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body_type: String,
    pub content: String,
}

fn served(response: &MockResponse) -> Served {
    Served {
        status: if response.status == 0 {
            200
        } else {
            response.status
        },
        status_text: response.status_text.clone(),
        headers: response
            .headers
            .iter()
            .filter(|h| h.enabled && !h.name.is_empty())
            .map(|h| (h.name.clone(), h.value.clone()))
            .collect(),
        body_type: if response.body_type.is_empty() {
            "text".into()
        } else {
            response.body_type.clone()
        },
        content: response.content.clone(),
    }
}

/// The route map in insertion order: `METHOD path` and its responses.
pub type RouteMap = Vec<(String, Vec<Candidate>)>;

/// `buildRouteMapFromMockResponses`.
pub fn route_map(routes: &[Route]) -> RouteMap {
    let mut map: RouteMap = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for route in routes {
        let Some(route) = route.http() else {
            continue;
        };
        let key = format!(
            "{} {}",
            method_of(&route.request),
            route_path(&route.request.url)
        );
        let at = *index.entry(key.clone()).or_insert_with(|| {
            map.push((key, Vec::new()));
            map.len() - 1
        });
        map[at].1.push(Candidate {
            response_uid: route.uid.clone(),
            response_name: if route.name.is_empty() {
                "Mock Response".into()
            } else {
                route.name.clone()
            },
            rules: route.rules.clone(),
            response: served(&route.response),
        });
    }
    map
}

#[cfg(test)]
pub fn count_responses(map: &RouteMap) -> usize {
    map.iter().map(|(_, c)| c.len()).sum()
}

/// One route of a route match: its responses and the path parameters.
pub struct RouteMatch<'a> {
    pub candidates: &'a [Candidate],
    pub params: std::collections::BTreeMap<String, String>,
}

fn split_key(key: &str) -> (&str, &str) {
    key.split_once(' ').unwrap_or((key, ""))
}

/// `findRouteMatches`: the exact route, else every parameterized route of
/// the best shape (static segments before parameters).
pub fn find_matches<'a>(map: &'a RouteMap, method: &str, path: &str) -> Vec<RouteMatch<'a>> {
    let exact = format!("{method} {path}");
    if let Some((_, candidates)) = map.iter().find(|(k, c)| *k == exact && !c.is_empty()) {
        return vec![RouteMatch {
            candidates,
            params: Default::default(),
        }];
    }
    let req: Vec<&str> = path.split('/').collect();
    let mut found: Vec<(RouteMatch<'a>, String)> = Vec::new();
    for (key, candidates) in map {
        let (route_method, route_path) = split_key(key);
        if route_method != method {
            continue;
        }
        let segments: Vec<&str> = route_path.split('/').collect();
        if segments.len() != req.len() {
            continue;
        }
        let mut params = std::collections::BTreeMap::new();
        let mut ok = true;
        for (segment, actual) in segments.iter().zip(&req) {
            if let Some(name) = segment.strip_prefix(':') {
                params.insert(
                    name.to_owned(),
                    decode_uri_component(actual).unwrap_or_else(|| (*actual).to_owned()),
                );
            } else if segment != actual {
                ok = false;
                break;
            }
        }
        if ok {
            let shape: String = segments
                .iter()
                .map(|s| if s.starts_with(':') { '1' } else { '0' })
                .collect();
            found.push((RouteMatch { candidates, params }, shape));
        }
    }
    let Some(best) = found.iter().map(|(_, s)| s.clone()).min() else {
        return Vec::new();
    };
    found
        .into_iter()
        .filter(|(_, s)| *s == best)
        .map(|(m, _)| m)
        .collect()
}

/// A row of the Routes table (the app's `buildMockRouteTable`).
#[derive(Clone, Debug, PartialEq)]
pub struct RouteRow {
    pub method: String,
    pub path: String,
    pub response_count: usize,
    /// The first response without rules.
    pub default_response: Option<String>,
    pub source: String,
}

/// `localeCompare` closely enough for route keys: case folded first.
pub fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

pub fn route_table(routes: &[Route]) -> Vec<RouteRow> {
    let mut groups: Vec<(String, Vec<&HttpRoute>)> = Vec::new();
    for route in routes.iter().filter_map(Route::http) {
        let key = format!(
            "{} {}",
            method_of(&route.request),
            route_path(&route.request.url)
        );
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, items)) => items.push(route),
            None => groups.push((key, vec![route])),
        }
    }
    let mut rows: Vec<RouteRow> = groups
        .into_iter()
        .map(|(key, items)| {
            let (method, path) = split_key(&key);
            RouteRow {
                method: method.into(),
                path: path.into(),
                response_count: items.len(),
                default_response: items
                    .iter()
                    .find(|r| r.rules.conditions.is_empty())
                    .map(|r| {
                        if r.name.is_empty() {
                            "Mock Response".into()
                        } else {
                            r.name.clone()
                        }
                    }),
                source: "mock-response".into(),
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        locale_cmp(
            &format!("{} {}", a.method, a.path),
            &format!("{} {}", b.method, b.path),
        )
    });
    rows
}

/// `getMockRoutePathParamNames`.
pub fn path_param_names(url: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for segment in route_path(url).split('/') {
        if segment.len() > 1 {
            if let Some(name) = segment.strip_prefix(':') {
                if !names.iter().any(|n| n == name) {
                    names.push(name.into());
                }
            }
        }
    }
    names
}

// ---------------------------------------------------------------------------
// Demo request and Try

/// A request that meets a response's rules (`buildDemoRequestFromRules`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DemoRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub params: Vec<(String, String)>,
    pub path_params: Vec<(String, String)>,
    /// Pretty JSON.
    pub body: Option<String>,
}

fn numeric_or_none(value: &str) -> Option<f64> {
    if value.trim().is_empty() {
        return None;
    }
    let n = super::file::js_number_of_str(value);
    (!n.is_nan()).then_some(n)
}

fn list_items(value: &str) -> Vec<String> {
    let v = value.strip_prefix('[').unwrap_or(value);
    let v = v.strip_suffix(']').unwrap_or(v);
    v.split(',').map(|i| i.trim().to_owned()).collect()
}

/// The regex sample `buildRegexSample` builds.
fn regex_sample(pattern: &str) -> String {
    let mut s = pattern.to_owned();
    s = regex::Regex::new(r"^\^|\$$")
        .expect("valid")
        .replace_all(&s, "")
        .into_owned();
    s = regex::Regex::new(r"\\d(?:\{(\d+)\})?")
        .expect("valid")
        .replace_all(&s, |c: &regex::Captures| {
            let n = c
                .get(1)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(1)
                .max(1);
            "1".repeat(n)
        })
        .into_owned();
    s = regex::Regex::new(r"\\(.)")
        .expect("valid")
        .replace_all(&s, "$1")
        .into_owned();
    s = regex::Regex::new(r"\(([^)|]*)(?:\|[^)]*)?\)")
        .expect("valid")
        .replace_all(&s, "$1")
        .into_owned();
    s = regex::Regex::new(r"\[([^\]]+)\](?:\{(\d+)\})?")
        .expect("valid")
        .replace_all(&s, |c: &regex::Captures| {
            let chars = &c[1];
            let n = c
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(1)
                .max(1);
            let first = if chars.starts_with('^') {
                "a".to_owned()
            } else {
                chars.chars().next().map(String::from).unwrap_or_default()
            };
            first.repeat(n)
        })
        .into_owned();
    regex::Regex::new(r"[?*+]")
        .expect("valid")
        .replace_all(&s, "")
        .into_owned()
}

fn demo_for_matches(pattern: &str) -> String {
    let Some(re) = super::rules::regex(pattern) else {
        return pattern.into();
    };
    for candidate in [regex_sample(pattern), pattern.to_owned()] {
        if re.is_match(&candidate) {
            return candidate;
        }
    }
    pattern.into()
}

/// `demoValueForCondition`.
pub fn demo_value(operator: &str, raw: &str) -> String {
    match operator {
        "not_equals" | "notEquals" | "neq" | "isEmpty" => String::new(),
        "isNotEmpty" | "isDefined" | "isString" | "isNotNull" => "value".into(),
        "matches" | "regex" => demo_for_matches(super::rules::pattern_of(raw)),
        "notMatches" => {
            let pattern = super::rules::pattern_of(raw);
            ["", "a", "value"]
                .iter()
                .find(|s| super::rules::regex(pattern).is_some_and(|re| !re.is_match(s)))
                .map_or_else(|| "a".to_owned(), |s| (*s).to_owned())
        }
        "gt" => numeric_or_none(raw).map_or("1".into(), |n| super::file::js_number_text(n + 1.)),
        "lt" => numeric_or_none(raw).map_or("0".into(), |n| super::file::js_number_text(n - 1.)),
        "in" | "between" => list_items(raw).first().cloned().unwrap_or_default(),
        "notContains" => ["other", "sample", "x"]
            .iter()
            .find(|s| !s.contains(raw))
            .map_or_else(String::new, |s| (*s).to_owned()),
        "notIn" => {
            let excluded: Vec<String> = list_items(raw)
                .into_iter()
                .flat_map(|item| {
                    let bare = if item.len() >= 2
                        && ((item.starts_with('"') && item.ends_with('"'))
                            || (item.starts_with('\'') && item.ends_with('\'')))
                    {
                        item[1..item.len() - 1].to_owned()
                    } else {
                        item.clone()
                    };
                    [item, bare]
                })
                .collect();
            ["other", "sample", "x"]
                .iter()
                .find(|s| !excluded.iter().any(|e| e == *s))
                .map_or_else(String::new, |s| (*s).to_owned())
        }
        "length" => {
            let n = numeric_or_none(raw).unwrap_or(0.);
            "x".repeat(if n > 0. { n as usize } else { 0 })
        }
        "isNumber" => "1".into(),
        "isBoolean" | "isTruthy" => "true".into(),
        "isFalsy" => "false".into(),
        "isNull" => "null".into(),
        "isJson" => "{\"ok\":true}".into(),
        "isArray" => "[\"value\"]".into(),
        _ => raw.into(),
    }
}

fn demo_body_value(operator: &str, raw: &str) -> serde_json::Value {
    use serde_json::{json, Value};
    match operator {
        "isNull" => return Value::Null,
        "isBoolean" | "isTruthy" => return Value::Bool(true),
        "isFalsy" => return Value::Bool(false),
        "isArray" => return json!(["value"]),
        "isJson" => return json!({"ok": true}),
        _ => {}
    }
    let sample = demo_value(operator, raw);
    if matches!(
        operator,
        "isNumber" | "gt" | "lt" | "gte" | "lte" | "between"
    ) {
        if let Some(n) = numeric_or_none(&sample) {
            return super::rules::num(n);
        }
    }
    Value::String(sample)
}

fn set_json_path(
    target: &mut serde_json::Map<String, serde_json::Value>,
    path: &str,
    value: serde_json::Value,
) {
    let rest = path
        .strip_prefix('$')
        .map_or(path, |r| r.strip_prefix('.').unwrap_or(r));
    let segments: Vec<&str> = rest.split('.').filter(|s| !s.is_empty()).collect();
    let Some((last, parents)) = segments.split_last() else {
        return;
    };
    let mut current = target;
    for segment in parents {
        let entry = current
            .entry(segment.to_string())
            .or_insert_with(|| serde_json::Value::Object(Default::default()));
        if !entry.is_object() {
            *entry = serde_json::Value::Object(Default::default());
        }
        current = entry.as_object_mut().expect("an object");
    }
    current.insert(last.to_string(), value);
}

/// `buildDemoRequestFromRules`.
pub fn demo_request(request: &MockRequest, rules: &Rules) -> DemoRequest {
    let conditions: Vec<_> = rules
        .conditions
        .iter()
        .filter(|c| !c.key.is_empty() && c.operator != "isUndefined")
        .collect();
    let of = |target: &str| {
        conditions
            .iter()
            .filter(|c| c.target == target)
            .map(|c| (c.key.clone(), demo_value(&c.operator, &c.value)))
            .collect::<Vec<_>>()
    };
    let body_conditions: Vec<_> = conditions.iter().filter(|c| c.target == "body").collect();
    let body = (!body_conditions.is_empty()).then(|| {
        let mut object = serde_json::Map::new();
        for c in &body_conditions {
            set_json_path(&mut object, &c.key, demo_body_value(&c.operator, &c.value));
        }
        serde_json::to_string_pretty(&serde_json::Value::Object(object)).unwrap_or_default()
    });
    let path_params = of("path");
    let url = route_path(if request.url.is_empty() {
        "/"
    } else {
        &request.url
    })
    .split('/')
    .map(|segment| match segment.strip_prefix(':') {
        Some(name) => path_params
            .iter()
            .find(|(k, _)| k == name)
            .map_or_else(|| segment.to_owned(), |(_, v)| encode_uri_component(v)),
        None => segment.to_owned(),
    })
    .collect::<Vec<_>>()
    .join("/");
    DemoRequest {
        url,
        method: method_of(request),
        headers: of("header"),
        params: of("query"),
        path_params,
        body,
    }
}

/// `buildMockServerTryUrl`.
pub fn try_url(port: u32, url: &str, params: &[(String, String)]) -> String {
    let mut path = route_path(url);
    let query = params
        .iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(n, v)| format!("{}={}", encode_uri_component(n), encode_uri_component(v)))
        .collect::<Vec<_>>()
        .join("&");
    if !query.is_empty() {
        path.push(if path.contains('?') { '&' } else { '?' });
        path.push_str(&query);
    }
    format!("http://localhost:{port}{path}")
}

/// The enabled query parameters of a stored request.
pub fn query_params(request: &MockRequest) -> Vec<(String, String)> {
    request
        .params
        .iter()
        .filter(|p| p.enabled && !p.name.is_empty())
        .map(|p| (p.name.clone(), p.value.clone()))
        .collect()
}

/// What Try sends (`buildMockServerTryRequest` of the demo request).
#[derive(Clone, Debug, PartialEq)]
pub struct TryRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

pub fn try_request(port: u32, demo: &DemoRequest) -> TryRequest {
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in &demo.headers {
        if name.is_empty() {
            continue;
        }
        match headers.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value.clone(),
            None => headers.push((name.clone(), value.clone())),
        }
    }
    let body = demo.body.clone();
    if body.is_some()
        && !headers
            .iter()
            .any(|(n, _)| n == "Content-Type" || n == "content-type")
    {
        headers.push(("Content-Type".into(), "application/json".into()));
    }
    // The JSON body goes out as `JSON.stringify(body.json)`: compact.
    let body = body.map(|text| {
        serde_json::from_str::<serde_json::Value>(&text)
            .map(|v| v.to_string())
            .unwrap_or(text)
    });
    TryRequest {
        url: try_url(port, &demo.url, &demo.params),
        method: demo.method.clone(),
        headers,
        body,
    }
}

// ---------------------------------------------------------------------------
// Examples

/// `copyExampleToMockResponse`.
pub fn from_example(
    example: &bruno_files::Example,
    request_path: Option<&std::path::Path>,
    request: Option<&bruno_files::Request>,
) -> HttpRoute {
    let er = &example.request;
    let url = if !er.url.is_empty() {
        er.url.clone()
    } else {
        request
            .map(|r| r.url.clone())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "/".into())
    };
    let method = if !er.method.is_empty() {
        er.method.clone()
    } else {
        request
            .map(|r| r.method.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "GET".into())
    };
    let pair = |f: &bruno_files::Field, kind: Option<&str>| Pair {
        name: f.name.clone(),
        value: f.value.clone(),
        enabled: f.enabled,
        description: f.description.clone(),
        kind: kind.map(str::to_owned),
    };
    let mut params: Vec<Pair> = er.params.iter().map(|f| pair(f, Some("query"))).collect();
    params.extend(er.path_params.iter().map(|f| pair(f, Some("path"))));
    let body = match er.body_type.as_str() {
        "json" | "text" | "xml" | "sparql" => MockBody {
            mode: er.body_type.clone(),
            data: er.body.clone(),
            entries: Vec::new(),
        },
        _ => MockBody::default(),
    };
    let response = example.response.clone().unwrap_or_default();
    let mut origin = None;
    if let Some(path) = request_path {
        let mut map = serde_yaml_ng::Mapping::new();
        map.insert("type".into(), "opencollection".into());
        map.insert("request".into(), path.to_string_lossy().into_owned().into());
        if !example.name.is_empty() {
            map.insert("example".into(), example.name.clone().into());
        }
        origin = Some(map);
    }
    HttpRoute {
        uid: String::new(),
        name: format!(
            "{} (mock)",
            if example.name.is_empty() {
                "Example"
            } else {
                &example.name
            }
        ),
        description: example.description.clone(),
        docs: None,
        request: MockRequest {
            url: route_path(&url),
            method: method.to_uppercase(),
            headers: er.headers.iter().map(|f| pair(f, None)).collect(),
            params,
            body,
        },
        response: MockResponse {
            status: response
                .status
                .as_deref()
                .map(super::file::js_number_of_str)
                .filter(|n| !n.is_nan() && *n != 0.)
                .map_or(200, |n| n as i64),
            status_text: response.status_text.unwrap_or_default(),
            headers: response.headers.iter().map(|f| pair(f, None)).collect(),
            body_type: response
                .body
                .as_ref()
                .map(|b| b.kind.clone())
                .filter(|k| !k.is_empty())
                .unwrap_or_else(|| "json".into()),
            content: response.body.and_then(|b| b.content).unwrap_or_default(),
        },
        rules: Rules::default(),
        origin,
    }
}

/// `getMockResponseMergeKey`: an example's own key when the response was
/// copied from one, else its route key.
fn merge_key(route: &HttpRoute) -> String {
    if let Some(origin) = &route.origin {
        let get = |k: &str| {
            origin
                .get(k)
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        };
        if let (Some("opencollection"), Some(request), Some(example)) =
            (get("type"), get("request"), get("example"))
        {
            return format!("example::{request}::{example}");
        }
    }
    route_key(route)
}

/// `mergeMockResponsesByRouteKey`: matching responses take the new data
/// (keeping uid, rules and, for a spec, the name); new ones are appended.
pub fn merge(existing: &[Route], next: Vec<HttpRoute>, keep_existing_name: bool) -> Vec<Route> {
    let mut routes: Vec<Route> = existing.to_vec();
    let mut index: HashMap<String, usize> = routes
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.http().map(|h| (merge_key(h), i)))
        .collect();
    for mut route in next {
        let key = merge_key(&route);
        if let Some(&i) = index.get(&key) {
            if let Route::Http(old) = &routes[i] {
                route.uid = old.uid.clone();
                route.rules = old.rules.clone();
                if keep_existing_name {
                    route.name = old.name.clone();
                }
                // Fields the source does not carry survive a re-sync.
                if route.docs.is_none() {
                    route.docs = old.docs.clone();
                }
                if route.origin.is_none() {
                    route.origin = old.origin.clone();
                }
            }
            routes[i] = Route::Http(route);
            continue;
        }
        index.insert(key, routes.len());
        routes.push(Route::Http(route));
    }
    routes
}

/// `appendMockResponses`: a route key already there, or added earlier in
/// `next`, keeps its first response; the rest are added in order.
pub fn append(existing: &[Route], next: Vec<HttpRoute>) -> Vec<Route> {
    let mut routes: Vec<Route> = existing.to_vec();
    let mut keys: std::collections::HashSet<String> = routes
        .iter()
        .filter_map(|r| r.http().map(route_key))
        .collect();
    for route in next {
        if keys.insert(route_key(&route)) {
            routes.push(Route::Http(route));
        }
    }
    routes
}

/// `countMatchedRouteHits` of a request log.
pub fn hit_counts(log: &[super::server::LogEntry]) -> HashMap<String, usize> {
    let mut hits = HashMap::new();
    for entry in log {
        if entry.matched && entry.error.is_none() {
            *hits
                .entry(format!("{} {}", entry.method, entry.path))
                .or_default() += 1;
        }
    }
    hits
}

/// A response's name as a clone (`cloneMockResponseRecord`).
pub fn clone_route(route: &HttpRoute, name: &str) -> HttpRoute {
    let mut cloned = route.clone();
    cloned.uid.clear();
    cloned.name = if name.is_empty() {
        format!(
            "{} copy",
            if route.name.is_empty() {
                "Mock Response"
            } else {
                &route.name
            }
        )
    } else {
        name.into()
    };
    cloned
}
