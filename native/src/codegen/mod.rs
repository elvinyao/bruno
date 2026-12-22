//! Bruno's Generate Code: a request as a code snippet in one of the
//! languages HTTPSnippet 3.0.10 offers (see `utils/codegenerator/targets.js`
//! and `GenerateCodeItem/utils/snippet-generator.js`). The request goes
//! through Bruno's `buildHar` steps, then HTTPSnippet's `prepare`, then the
//! target's converter.

pub mod dialog;
mod js;
mod targets;
mod targets_more;

use js::{Js, JsMap};
use std::collections::BTreeMap;

pub use dialog::Dialog;

/// One entry of Bruno's language list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    /// `Title` for a target with one client, else `Title-client`.
    pub name: &'static str,
    pub target: &'static str,
    pub client: &'static str,
}

const fn lang(name: &'static str, target: &'static str, client: &'static str) -> Language {
    Language {
        name,
        target,
        client,
    }
}

/// `getLanguages()`: HTTPSnippet's targets in order, with "Shell-curl"
/// moved to the top.
pub const LANGUAGES: [Language; 37] = [
    lang("Shell-curl", "shell", "curl"),
    lang("C", "c", "libcurl"),
    lang("Clojure", "clojure", "clj_http"),
    lang("Crystal", "crystal", "native"),
    lang("C#-httpclient", "csharp", "httpclient"),
    lang("C#-restsharp", "csharp", "restsharp"),
    lang("Go", "go", "native"),
    lang("HTTP", "http", "http1.1"),
    lang("Java-asynchttp", "java", "asynchttp"),
    lang("Java-nethttp", "java", "nethttp"),
    lang("Java-okhttp", "java", "okhttp"),
    lang("Java-unirest", "java", "unirest"),
    lang("JavaScript-xhr", "javascript", "xhr"),
    lang("JavaScript-axios", "javascript", "axios"),
    lang("JavaScript-fetch", "javascript", "fetch"),
    lang("JavaScript-jquery", "javascript", "jquery"),
    lang("Kotlin", "kotlin", "okhttp"),
    lang("Node.js-native", "node", "native"),
    lang("Node.js-request", "node", "request"),
    lang("Node.js-unirest", "node", "unirest"),
    lang("Node.js-axios", "node", "axios"),
    lang("Node.js-fetch", "node", "fetch"),
    lang("Objective-C", "objc", "nsurlsession"),
    lang("OCaml", "ocaml", "cohttp"),
    lang("PHP-curl", "php", "curl"),
    lang("PHP-guzzle", "php", "guzzle"),
    lang("PHP-http1", "php", "http1"),
    lang("PHP-http2", "php", "http2"),
    lang("Powershell-webrequest", "powershell", "webrequest"),
    lang("Powershell-restmethod", "powershell", "restmethod"),
    lang("Python-python3", "python", "python3"),
    lang("Python-requests", "python", "requests"),
    lang("R", "r", "httr"),
    lang("Ruby", "ruby", "native"),
    lang("Shell-httpie", "shell", "httpie"),
    lang("Shell-wget", "shell", "wget"),
    lang("Swift", "swift", "nsurlsession"),
];

impl Language {
    /// The toolbar's main language: the name before the first `-`.
    pub fn main(&self) -> &'static str {
        self.name.split('-').next().unwrap_or(self.name)
    }

    /// The library button's label: the part after the first `-`, or
    /// `default`.
    pub fn library(&self) -> &'static str {
        self.name.split('-').nth(1).unwrap_or("default")
    }
}

/// The toolbar's language dropdown, in order.
pub fn main_languages() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for language in &LANGUAGES {
        if !out.contains(&language.main()) {
            out.push(language.main());
        }
    }
    out
}

/// The libraries of a main language, in order.
pub fn libraries(main: &str) -> Vec<&'static Language> {
    LANGUAGES.iter().filter(|l| l.main() == main).collect()
}

/// The language for the saved choice, or the first one.
pub fn find(main: &str, library: &str) -> &'static Language {
    let full = if library == "default" {
        main.to_owned()
    } else {
        format!("{main}-{library}")
    };
    LANGUAGES
        .iter()
        .find(|l| l.name == full)
        .unwrap_or(&LANGUAGES[0])
}

/// What Generate Code reads from a request.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub method: String,
    pub url: String,
    /// The query rows; enabled ones are sent.
    pub params: Vec<bruno_files::Field>,
    pub path_params: Vec<bruno_files::Field>,
    /// Collection, folder and request headers, in that order.
    pub headers: Vec<bruno_files::Field>,
    pub body_type: String,
    pub body: String,
    pub graphql_query: String,
    pub graphql_variables: String,
    pub form: Vec<bruno_files::Field>,
    pub multipart: Vec<bruno_files::MultipartField>,
    pub binary: Vec<bruno_files::BinaryFile>,
    /// The effective auth mode, inheritance already resolved.
    pub auth_type: String,
    pub auth: Vec<bruno_files::Field>,
    pub encode_url: bool,
}

/// A query or form value, or several for a repeated name (HTTPSnippet's
/// `reducer`).
#[derive(Clone, Debug, PartialEq)]
pub enum QVal {
    One(String),
    Many(Vec<String>),
}

impl QVal {
    pub fn to_js(&self) -> Js {
        match self {
            QVal::One(v) => Js::str(v),
            QVal::Many(vs) => Js::Arr(vs.iter().map(Js::str).collect()),
        }
    }

    /// JavaScript's `String(value)`: arrays joined by commas.
    pub fn text(&self) -> String {
        match self {
            QVal::One(v) => v.clone(),
            QVal::Many(vs) => vs.join(","),
        }
    }

    pub fn values(&self) -> Vec<&str> {
        match self {
            QVal::One(v) => vec![v.as_str()],
            QVal::Many(vs) => vs.iter().map(String::as_str).collect(),
        }
    }
}

fn reduce(pairs: &[(String, String)]) -> JsMap<QVal> {
    let mut map: JsMap<QVal> = JsMap::new();
    for (name, value) in pairs {
        match map.get_mut(name) {
            None => map.insert(name, QVal::One(value.clone())),
            Some(QVal::Many(values)) => values.push(value.clone()),
            Some(slot) => {
                let first = slot.text();
                *slot = QVal::Many(vec![first, value.clone()]);
            }
        }
    }
    map
}

pub fn map_js(map: &JsMap<QVal>) -> Js {
    Js::Obj(map.iter().map(|(k, v)| (k.to_owned(), v.to_js())).collect())
}

pub fn headers_js(map: &JsMap<String>) -> Js {
    Js::Obj(
        map.iter()
            .map(|(k, v)| (k.to_owned(), Js::str(v)))
            .collect(),
    )
}

/// A multipart or file field of the body.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub value: String,
    pub file_name: Option<String>,
    pub content_type: Option<String>,
}

/// HTTPSnippet's `postData` after `prepare`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Post {
    pub mime: String,
    pub text: Option<String>,
    pub params: Option<Vec<Param>>,
    pub json: Option<Js>,
    pub params_obj: Option<JsMap<QVal>>,
    pub boundary: Option<String>,
}

impl Post {
    /// `postData.text` is a non-empty string.
    pub fn has_text(&self) -> bool {
        self.text.as_deref().is_some_and(|t| !t.is_empty())
    }

    pub fn text(&self) -> &str {
        self.text.as_deref().unwrap_or_default()
    }

    /// `postData.jsonObj` is truthy.
    pub fn json_truthy(&self) -> Option<&Js> {
        self.json.as_ref().filter(|value| match value {
            Js::Null | Js::Undefined => false,
            Js::Bool(b) => *b,
            Js::Num(n) => n != "0" && n != "NaN",
            Js::Str(s) => !s.is_empty(),
            _ => true,
        })
    }
}

/// The prepared request a target converts.
#[derive(Clone, Debug, Default)]
pub struct Har {
    pub method: String,
    pub full_url: String,
    /// The URL without its query.
    pub url: String,
    /// `http` or `https`.
    pub scheme: String,
    /// Host with port.
    pub host: String,
    pub hostname: String,
    pub port: Option<String>,
    /// Path with query.
    pub path: String,
    pub query: JsMap<QVal>,
    /// HAR `queryString` entries.
    pub query_len: usize,
    pub headers: JsMap<String>,
    pub post: Post,
}

const BOUNDARY: &str = "---011000010111000001101001";

fn explicit_scheme(url: &str) -> Option<&str> {
    let end = url.find("://")?;
    let scheme = &url[..end];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then_some(scheme)
}

/// `{{` … `}}` spans of `text`, as byte ranges.
fn placeholder_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find("{{") {
        let start = from + open;
        match text[start + 2..].find("}}") {
            Some(close) => {
                let end = start + 2 + close + 2;
                spans.push((start, end));
                from = end;
            }
            None => break,
        }
    }
    spans
}

/// `encodeURIComponent` that leaves `{{…}}` placeholders as typed, as the
/// hashing in Bruno's `buildHar` does.
fn encode_keeping_placeholders(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for (start, end) in placeholder_spans(text) {
        out.push_str(&bruno_http::encode_component(&text[at..start]));
        out.push_str(&text[start..end]);
        at = end;
    }
    out.push_str(&bruno_http::encode_component(&text[at..]));
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            let hex = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hex(bytes[i + 1]) * 16 + hex(bytes[i + 2]));
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Bruno's `encodeUrl` for a path: each segment decoded, then encoded.
fn encode_path(path: &str) -> String {
    path.split('/')
        .map(|segment| encode_keeping_placeholders(&percent_decode(segment)))
        .collect::<Vec<_>>()
        .join("/")
}

/// Bruno's `encodeUrl` for a query: names and values encoded as data.
fn encode_query(query: &str) -> String {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) => format!(
                "{}={}",
                encode_keeping_placeholders(name),
                encode_keeping_placeholders(value)
            ),
            None => encode_keeping_placeholders(pair),
        })
        .filter(|pair| !pair.starts_with('='))
        .collect::<Vec<_>>()
        .join("&")
}

/// `new URLSearchParams(pairs).toString()`.
pub fn search_params(pairs: &[(String, String)]) -> String {
    fn encode(text: &str) -> String {
        let mut out = String::new();
        for byte in text.bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                    out.push(byte as char)
                }
                b' ' => out.push('+'),
                b => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// A few of the `mime-types` lookups `form-data` makes for a file name.
fn mime_lookup(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "txt" | "text" | "log" => "text/plain",
        "json" => "application/json",
        "xml" => "application/xml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        "js" | "mjs" => "application/javascript",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "yaml" | "yml" => "text/yaml",
        "md" => "text/markdown",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => return None,
    })
}

/// The multipart text `form-data` streams for the fields.
fn multipart_text(params: &[Param]) -> String {
    let mut text = String::new();
    for param in params {
        text.push_str(&format!("--{BOUNDARY}\r\n"));
        let mut disposition = format!("Content-Disposition: form-data; name=\"{}\"", param.name);
        let mut content_type = param.content_type.clone();
        if let Some(file) = &param.file_name {
            let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
            disposition.push_str(&format!("; filename=\"{base}\""));
            if content_type.is_none() {
                content_type = mime_lookup(file).map(str::to_owned);
            }
        }
        text.push_str(&disposition);
        text.push_str("\r\n");
        if let Some(content_type) = content_type {
            text.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        text.push_str("\r\n");
        text.push_str(&param.value);
        text.push_str("\r\n");
    }
    if !params.is_empty() {
        text.push_str(&format!("--{BOUNDARY}--\r\n"));
    }
    text
}

fn implicit_content_type(mode: &str) -> &'static str {
    match mode {
        "json" | "graphql" => "application/json",
        "text" => "text/plain",
        "xml" => "application/xml",
        "sparql" => "application/sparql-query",
        "formUrlEncoded" => "application/x-www-form-urlencoded",
        "multipartForm" => "multipart/form-data",
        "file" => "application/octet-stream",
        _ => "",
    }
}

fn is_json_mime(mime: &str) -> bool {
    matches!(
        mime,
        "text/json" | "text/x-json" | "application/json" | "application/x-json"
    )
}

/// Why a snippet could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Bruno's "Invalid URL: …" page, with the URL it checked.
    InvalidUrl(String),
    /// `Error generating code snippet`.
    Failed,
}

/// Bruno's `hasResolvablePathParamValue`: an enabled `name` with a value
/// that is not blank.
fn resolvable<'a>(params: &'a [bruno_files::Field], name: &str) -> Option<&'a bruno_files::Field> {
    // Rows are named as the URL's pathname spells the segment, so a
    // non-ASCII name also matches its encoded form.
    let encoded = crate::query::pathname_segment(name);
    params
        .iter()
        .find(|p| p.name == name || encoded.as_deref() == Some(p.name.as_str()))
        .filter(|p| p.enabled && !p.value.trim().is_empty())
}

/// An OData-style segment, `Name(…)` (`/^[A-Za-z0-9_.-]+\([^)]*\)$/`).
fn odata_segment(segment: &str) -> bool {
    let Some(open) = segment.find('(') else {
        return false;
    };
    let name = &segment[..open];
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        && segment.len() > open + 1
        && segment.ends_with(')')
        && !segment[open + 1..segment.len() - 1].contains(')')
}

/// The `:name` references in an OData segment (`/:([a-zA-Z_]\w*)/g`).
fn odata_names(segment: &str) -> Vec<&str> {
    let bytes = segment.as_bytes();
    let mut names = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':'
            && bytes
                .get(i + 1)
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            let start = i + 1;
            let mut end = start + 1;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
            {
                end += 1;
            }
            names.push(&segment[start..end]);
            i = end;
        } else {
            i += 1;
        }
    }
    names
}

/// Replace `:name` path segments, and `:name` inside OData-style segments
/// such as `Users(:id)`, with the enabled path parameter's value (Bruno's
/// `interpolateUrlPathParams`).
fn substitute_path(
    url: &str,
    params: &[bruno_files::Field],
    value: impl Fn(&str) -> String,
) -> String {
    if !params.iter().any(|p| p.enabled) {
        return url.to_owned();
    }
    let (base, tail) = url.split_at(url.find(['?', '#']).unwrap_or(url.len()));
    let mut out = String::with_capacity(url.len());
    for (index, segment) in base.split('/').enumerate() {
        if index != 0 {
            out.push('/');
        }
        if let Some(name) = segment.strip_prefix(':') {
            match resolvable(params, name) {
                Some(field) => out.push_str(&value(&field.value)),
                None => out.push_str(segment),
            }
            continue;
        }
        if !odata_segment(segment) {
            out.push_str(segment);
            continue;
        }
        // Each reference replaces its first occurrence in the segment so
        // far, as JavaScript's `String.replace` does.
        let mut result = segment.to_owned();
        for name in odata_names(segment) {
            if let Some(field) = resolvable(params, name) {
                let needle = format!(":{name}");
                if let Some(at) = result.find(&needle) {
                    result.replace_range(at..at + needle.len(), &value(&field.value));
                }
            }
        }
        out.push_str(&result);
    }
    out.push_str(tail);
    out
}

/// `interpolateUrlPathParams` puts `http://` before a URL that does not
/// start with `http://` or `https://`.
fn with_default_scheme(url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_owned()
    } else {
        format!("http://{url}")
    }
}

struct Ctx<'a> {
    vars: &'a BTreeMap<String, String>,
    interpolate: bool,
}

impl Ctx<'_> {
    fn text(&self, value: &str) -> String {
        if self.interpolate {
            bruno_http::interpolate(value, self.vars)
        } else {
            value.to_owned()
        }
    }
}

fn field(fields: &[bruno_files::Field], name: &str) -> String {
    fields
        .iter()
        .find(|f| f.enabled && f.name == name)
        .map(|f| f.value.clone())
        .unwrap_or_default()
}

/// The headers the auth mode adds (Bruno's `authToHeaders`).
fn auth_headers(source: &Source, ctx: &Ctx<'_>) -> Vec<(String, String)> {
    use base64::Engine;
    let value = |name: &str| ctx.text(&field(&source.auth, name));
    match source.auth_type.as_str() {
        "basic" => {
            let token = base64::engine::general_purpose::STANDARD.encode(format!(
                "{}:{}",
                value("username"),
                value("password")
            ));
            vec![("Authorization".into(), format!("Basic {token}"))]
        }
        "bearer" => vec![("Authorization".into(), format!("Bearer {}", value("token")))],
        "apikey" | "apiKey" => {
            let placement = value("placement");
            let key = value("key");
            if key.is_empty() || !matches!(placement.as_str(), "" | "header" | "headers") {
                return Vec::new();
            }
            vec![(key, value("value"))]
        }
        "oauth2" => {
            let placement = field(&source.auth, "token_placement");
            if placement == "url" {
                return Vec::new();
            }
            let prefix = source
                .auth
                .iter()
                .find(|f| f.name == "token_header_prefix")
                .map_or_else(|| "Bearer".to_owned(), |f| f.value.clone());
            let token = "<access_token>";
            let header = if prefix.is_empty() {
                token.to_owned()
            } else {
                format!("{prefix} {token}")
            };
            vec![("Authorization".into(), header.trim().to_owned())]
        }
        _ => Vec::new(),
    }
}

/// The query rows HAR carries (Bruno's `buildQueryString`).
fn query_pairs(source: &Source, ctx: &Ctx<'_>, url: &str) -> Vec<(String, String)> {
    let enabled: Vec<_> = source.params.iter().filter(|p| p.enabled).collect();
    let mut pairs: Vec<(String, String)> = if !enabled.is_empty() {
        enabled
            .iter()
            .map(|p| (ctx.text(&p.name), ctx.text(&p.value)))
            .collect()
    } else {
        url.split_once('?')
            .map(|(_, q)| q)
            .unwrap_or_default()
            .split('&')
            .map(|pair| match pair.split_once('=') {
                Some((k, v)) => (k.to_owned(), v.to_owned()),
                None => (pair.to_owned(), String::new()),
            })
            // parseQueryParams drops a pair with no name (`=c`).
            .filter(|(name, _)| !name.is_empty())
            .collect()
    };
    if let Some(pair) = api_key_query(source, ctx) {
        pairs.push(pair);
    }
    pairs
}

fn api_key_query(source: &Source, ctx: &Ctx<'_>) -> Option<(String, String)> {
    if !matches!(source.auth_type.as_str(), "apikey" | "apiKey") {
        return None;
    }
    let placement = field(&source.auth, "placement");
    let key = ctx.text(&field(&source.auth, "key"));
    let value = ctx.text(&field(&source.auth, "value"));
    (matches!(placement.as_str(), "queryparams" | "query") && !key.is_empty() && !value.is_empty())
        .then_some((key, value))
}

/// Pretty JSON body as Bruno's `interpolateRequest` leaves it.
fn json_body(source: &Source, ctx: &Ctx<'_>) -> String {
    if !ctx.interpolate {
        return source.body.clone();
    }
    let text = bruno_http::interpolate_json(&source.body, ctx.vars);
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(value) => js::json_stringify(&js::from_json(&value), "  "),
        Err(_) => text,
    }
}

/// Bruno's `buildPostData`.
fn post_data(source: &Source, ctx: &Ctx<'_>) -> Post {
    let mime = implicit_content_type(&source.body_type).to_owned();
    match source.body_type.as_str() {
        "formUrlEncoded" => {
            let pairs: Vec<(String, String)> = source
                .form
                .iter()
                .filter(|f| f.enabled)
                .map(|f| (f.name.clone(), ctx.text(&f.value)))
                .collect();
            Post {
                mime,
                text: Some(search_params(&pairs)),
                params: Some(
                    pairs
                        .into_iter()
                        .map(|(name, value)| Param {
                            name,
                            value,
                            file_name: None,
                            content_type: None,
                        })
                        .collect(),
                ),
                ..Post::default()
            }
        }
        "multipartForm" => Post {
            mime,
            params: Some(
                source
                    .multipart
                    .iter()
                    .filter(|f| f.enabled)
                    .map(|f| match &f.value {
                        bruno_files::MultipartValue::Text(text) => Param {
                            name: f.name.clone(),
                            value: ctx.text(text),
                            file_name: None,
                            content_type: None,
                        },
                        bruno_files::MultipartValue::Files(files) => Param {
                            name: f.name.clone(),
                            value: files.join(","),
                            file_name: Some(files.join(",")),
                            content_type: None,
                        },
                    })
                    .collect(),
            ),
            ..Post::default()
        },
        "file" => {
            let selected = source
                .binary
                .iter()
                .find(|f| f.selected)
                .or_else(|| source.binary.first());
            let path = selected.map(|f| f.file_path.clone()).unwrap_or_default();
            let content_type = selected
                .map(|f| f.content_type.clone())
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| "application/octet-stream".into());
            Post {
                mime: content_type.clone(),
                params: Some(if path.is_empty() {
                    Vec::new()
                } else {
                    vec![Param {
                        name: "file".into(),
                        value: path.clone(),
                        file_name: Some(path.clone()),
                        content_type: Some(content_type),
                    }]
                }),
                text: Some(path),
                ..Post::default()
            }
        }
        "graphql" => {
            let query = ctx.text(&source.graphql_query);
            let variables_text = if ctx.interpolate {
                bruno_http::interpolate_json(&source.graphql_variables, ctx.vars)
            } else {
                source.graphql_variables.clone()
            };
            let variables = if variables_text.trim().is_empty() {
                Js::Undefined
            } else {
                match serde_json::from_str::<serde_json::Value>(&variables_text) {
                    Ok(value) => js::from_json(&value),
                    Err(_) => Js::Str(variables_text),
                }
            };
            let envelope = Js::Obj(vec![
                ("query".into(), Js::Str(query)),
                ("variables".into(), variables),
            ]);
            Post {
                mime,
                text: Some(js::json_stringify(&envelope, "")),
                ..Post::default()
            }
        }
        "json" => Post {
            mime,
            text: Some(json_body(source, ctx)),
            ..Post::default()
        },
        "text" | "xml" | "sparql" => Post {
            mime,
            text: Some(ctx.text(&source.body)),
            ..Post::default()
        },
        _ => Post {
            mime,
            ..Post::default()
        },
    }
}

/// Bruno's `mergeCookieHeaders`: one Cookie header, named `Cookie` for curl
/// and libcurl.
fn merge_cookies(headers: Vec<(String, String)>, capitalize: bool) -> Vec<(String, String)> {
    let mut merged: Vec<(String, String)> = Vec::new();
    let mut cookie: Option<usize> = None;
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("cookie") {
            merged.push((name, value));
            continue;
        }
        match cookie {
            None => {
                cookie = Some(merged.len());
                let name = if capitalize { "Cookie".into() } else { name };
                merged.push((name, value));
            }
            Some(index) => {
                merged[index].1.push_str("; ");
                merged[index].1.push_str(&value);
            }
        }
    }
    merged
}

/// Interpolate the URL and substitute path parameters, as Generate Code
/// does when "Interpolate Variables" is on.
fn interpolated_url(source: &Source, vars: &BTreeMap<String, String>) -> String {
    let url = with_default_scheme(&bruno_http::interpolate(source.url.trim(), vars));
    substitute_path(&url, &source.path_params, |value| {
        bruno_http::interpolate(value, vars)
    })
}

/// Bruno's check before a snippet: the URL parses and no placeholder is
/// left. `Err` holds the URL it checked.
pub fn check_url(source: &Source, vars: &BTreeMap<String, String>) -> Result<(), String> {
    let url = interpolated_url(source, vars);
    let parsed = url::Url::parse(&url).is_ok();
    if parsed && !url.contains("{{") {
        Ok(())
    } else {
        Err(url)
    }
}

impl Har {
    /// Bruno's `buildHar` then HTTPSnippet's `prepare` for `language`.
    pub fn build(
        source: &Source,
        vars: &BTreeMap<String, String>,
        interpolate: bool,
        language: &Language,
    ) -> Result<Self, Problem> {
        let ctx = Ctx { vars, interpolate };
        let typed = if interpolate {
            interpolated_url(source, vars)
        } else {
            let url = source.url.trim();
            if url.is_empty() || explicit_scheme(url).is_some() || url.starts_with("{{") {
                url.to_owned()
            } else {
                format!("http://{url}")
            }
        };
        // A leading variable may carry the scheme; it stays as typed.
        let (scheme, rest, shown_scheme) = match explicit_scheme(&typed) {
            Some(scheme) => (
                scheme.to_ascii_lowercase(),
                &typed[scheme.len() + 3..],
                true,
            ),
            None if typed.starts_with("{{") => {
                // The stand-in scheme is left out only where the variable
                // brings its own.
                let resolved = bruno_http::interpolate(&typed, vars);
                match explicit_scheme(&resolved) {
                    Some(scheme) => (scheme.to_ascii_lowercase(), typed.as_str(), false),
                    None => ("http".to_owned(), typed.as_str(), true),
                }
            }
            None => return Err(Problem::Failed),
        };
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() {
            return Err(Problem::Failed);
        }
        let host = if authority.contains("{{") {
            authority.to_owned()
        } else {
            authority.to_ascii_lowercase()
        };
        let (hostname, port) = match host.rsplit_once(':') {
            Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                (name.to_owned(), Some(port.to_owned()))
            }
            _ => (host.clone(), None),
        };
        let origin = if shown_scheme {
            format!("{scheme}://{host}")
        } else {
            host.clone()
        };
        let tail = &rest[authority_end..];
        let (raw_path, raw_query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (tail, None),
        };
        let mut desired = if source.encode_url {
            let mut out = encode_path(raw_path);
            if let Some(query) = raw_query {
                out.push('?');
                out.push_str(&encode_query(query));
            }
            out
        } else {
            let mut out = tail.to_owned();
            if language.target == "http" {
                out = out.replace(' ', "%20");
            }
            out
        };
        let query_pairs = query_pairs(source, &ctx, &typed);
        if let Some((key, value)) = api_key_query(source, &ctx) {
            let pair = format!("{key}={value}");
            if !desired.split(['?', '&']).any(|p| p == pair) {
                desired.push(if desired.contains('?') { '&' } else { '?' });
                desired.push_str(&pair);
            }
        }
        if desired.is_empty() {
            desired.push('/');
        }
        let full_url = format!("{origin}{desired}");
        let path = if desired.starts_with('?') {
            format!("/{desired}")
        } else {
            desired.clone()
        };
        let has_query = !query_pairs.is_empty();
        let url = if has_query {
            let encoded = encode_path(raw_path);
            format!(
                "{origin}{}",
                if encoded.is_empty() { "/" } else { &encoded }
            )
        } else {
            let path_only = path.split('?').next().unwrap_or("/");
            format!("{origin}{path_only}")
        };

        // Headers: merged by exact name, then auth, then the implicit
        // Content-Type.
        let mut merged: JsMap<String> = JsMap::new();
        for header in source.headers.iter().filter(|h| h.enabled) {
            merged.insert(&header.name, header.value.clone());
        }
        let mut headers: Vec<(String, String)> = merged
            .iter()
            .map(|(k, v)| (ctx.text(k), ctx.text(v)))
            .collect();
        headers.extend(auth_headers(source, &ctx));
        let implicit = implicit_content_type(&source.body_type);
        if !implicit.is_empty()
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".into(), implicit.into()));
        }
        let capitalize = matches!(
            (language.target, language.client),
            ("shell", "curl") | ("c", "libcurl")
        );
        let mut header_map: JsMap<String> = JsMap::new();
        for (name, value) in merge_cookies(headers, capitalize) {
            header_map.insert(&name, value);
        }

        // HTTPSnippet's prepare for the body.
        let mut post = post_data(source, &ctx);
        match post.mime.as_str() {
            "multipart/mixed"
            | "multipart/related"
            | "multipart/form-data"
            | "multipart/alternative" => {
                post.mime = "multipart/form-data".into();
                post.text = Some(String::new());
                if let Some(params) = &post.params {
                    post.text = Some(multipart_text(params));
                    post.boundary = Some(BOUNDARY.into());
                    let name = header_map
                        .find_ci("content-type")
                        .unwrap_or_else(|| "content-type".into());
                    header_map.insert(&name, format!("multipart/form-data; boundary={BOUNDARY}"));
                }
            }
            "application/x-www-form-urlencoded" => match &post.params {
                Some(params) => {
                    let pairs: Vec<(String, String)> = params
                        .iter()
                        .map(|p| (p.name.clone(), p.value.clone()))
                        .collect();
                    let obj = reduce(&pairs);
                    let flat: Vec<(String, String)> = obj
                        .iter()
                        .flat_map(|(k, v)| {
                            v.values()
                                .into_iter()
                                .map(|value| (k.to_owned(), value.to_owned()))
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    post.text = Some(search_params(&flat));
                    post.params_obj = Some(obj);
                }
                None => post.text = Some(String::new()),
            },
            mime if is_json_mime(mime) => {
                post.mime = "application/json".into();
                if post.has_text() {
                    match serde_json::from_str::<serde_json::Value>(post.text()) {
                        Ok(value) => post.json = Some(js::from_json(&value)),
                        Err(_) => post.mime = "text/plain".into(),
                    }
                }
            }
            _ => {}
        }
        Ok(Self {
            method: source.method.clone(),
            full_url,
            url,
            scheme,
            host,
            hostname,
            port,
            path,
            query: reduce(&query_pairs),
            query_len: query_pairs.len(),
            headers: header_map,
            post,
        })
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .find_ci(name)
            .and_then(|key| self.headers.get(&key))
            .map(String::as_str)
    }
}

/// The snippet for `language`, or why there is none.
pub fn generate(
    source: &Source,
    vars: &BTreeMap<String, String>,
    interpolate: bool,
    language: &Language,
) -> Result<String, Problem> {
    if interpolate {
        check_url(source, vars).map_err(Problem::InvalidUrl)?;
    }
    let har = Har::build(source, vars, interpolate, language)?;
    let mut snippet = convert(language, har);
    if (language.target, language.client) == ("shell", "curl") {
        snippet = curl_auth_flags(snippet, source, &Ctx { vars, interpolate });
    }
    Ok(snippet)
}

/// Bruno's `addCurlAuthFlags`: `--digest` / `--ntlm` with the credentials.
fn curl_auth_flags(snippet: String, source: &Source, ctx: &Ctx<'_>) -> String {
    let flag = match source.auth_type.as_str() {
        "digest" => "--digest",
        "ntlm" => "--ntlm",
        _ => return snippet,
    };
    let username = ctx.text(&field(&source.auth, "username"));
    let password = ctx.text(&field(&source.auth, "password"));
    let credentials = if password.is_empty() {
        username
    } else {
        format!("{username}:{password}")
    };
    let escaped = credentials.replace('\'', "'\\''");
    match snippet.strip_prefix("curl") {
        Some(rest) => format!("curl {flag} --user '{escaped}'{rest}"),
        None => snippet,
    }
}

fn convert(language: &Language, har: Har) -> String {
    match (language.target, language.client) {
        ("shell", "curl") => targets::curl(har),
        ("shell", "httpie") => targets::httpie(har),
        ("shell", "wget") => targets::wget(har),
        ("http", _) => targets::http11(har),
        ("javascript", "xhr") => targets::js_xhr(har),
        ("javascript", "axios") => targets::js_axios(har),
        ("javascript", "fetch") => targets::js_fetch(har),
        ("javascript", "jquery") => targets::js_jquery(har),
        ("node", "native") => targets::node_native(har),
        ("node", "request") => targets::node_request(har),
        ("node", "unirest") => targets::node_unirest(har),
        ("node", "axios") => targets::node_axios(har),
        ("node", "fetch") => targets::node_fetch(har),
        ("python", "python3") => targets::python3(har),
        ("python", "requests") => targets::python_requests(har),
        ("go", _) => targets::go(har),
        ("c", _) => targets::libcurl(har),
        ("java", "asynchttp") => targets_more::java_asynchttp(har),
        ("java", "nethttp") => targets_more::java_nethttp(har),
        ("java", "okhttp") => targets_more::okhttp(har, false),
        ("java", "unirest") => targets_more::java_unirest(har),
        ("kotlin", _) => targets_more::okhttp(har, true),
        ("csharp", "httpclient") => targets_more::csharp_httpclient(har),
        ("csharp", "restsharp") => targets_more::csharp_restsharp(har),
        ("php", "curl") => targets_more::php_curl(har),
        ("php", "guzzle") => targets_more::php_guzzle(har),
        ("php", "http1") => targets_more::php_http1(har),
        ("php", "http2") => targets_more::php_http2(har),
        ("powershell", "webrequest") => targets_more::powershell(har, "Invoke-WebRequest"),
        ("powershell", "restmethod") => targets_more::powershell(har, "Invoke-RestMethod"),
        ("ruby", _) => targets_more::ruby(har),
        ("swift", _) => targets_more::swift(har),
        ("objc", _) => targets_more::objc(har),
        ("ocaml", _) => targets_more::ocaml(har),
        ("r", _) => targets_more::r_httr(har),
        ("clojure", _) => targets_more::clojure(har),
        ("crystal", _) => targets_more::crystal(har),
        _ => String::new(),
    }
}

/// Generate Code's choices, saved for the session (Bruno keeps them in its
/// app state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub main: String,
    pub library: String,
    pub interpolate: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            main: "Shell".into(),
            library: "curl".into(),
            interpolate: true,
        }
    }
}

#[cfg(test)]
mod codegen_qa_tests;
#[cfg(test)]
mod tests;
