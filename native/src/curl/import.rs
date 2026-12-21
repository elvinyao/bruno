//! `curl-to-json` and `getRequestFromCurlCommand`: the parsed command as a
//! Bruno request.
use super::{parse, Parsed};
use bruno_files::{BinaryFile, Field, MultipartField, MultipartValue, Request};

/// Bruno's `/^\s*curl\s/i`: pasted text that is a cURL command.
pub fn is_curl(text: &str) -> bool {
    let text = text.trim_start();
    text.len() > 4
        && text.is_char_boundary(4)
        && text[..4].eq_ignore_ascii_case("curl")
        && text[4..].starts_with(char::is_whitespace)
}

fn lower(content_type: &str) -> String {
    content_type.to_ascii_lowercase()
}

fn is_json_like(ct: &str) -> bool {
    let ct = lower(ct);
    ct.contains("application/json") || ct.contains("+json")
}

fn is_xml_like(ct: &str) -> bool {
    let ct = lower(ct);
    ct.contains("application/xml") || ct.contains("+xml") || ct.contains("text/xml")
}

fn is_ndjson(ct: &str) -> bool {
    let ct = lower(ct);
    ct.contains("application/x-ndjson") || ct.contains("application/ndjson")
}

fn is_plain_text(ct: &str) -> bool {
    lower(ct).contains("text/plain")
}

/// `decodeURIComponent` after `+` → space, leaving malformed escapes.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// `query-string`'s `parse`: keys in first-seen order, each with every
/// value it was given (a key without `=` has an empty value).
pub fn form_pairs(data: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let data = data.trim_start_matches(['?', '#', '&']);
    for pair in data.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = match pair.split_once('=') {
            Some((k, v)) => (decode(k), decode(v)),
            None => (decode(pair), String::new()),
        };
        match at.get(&key) {
            Some(&i) => out[i].1.push(value),
            None => {
                at.insert(key.clone(), out.len());
                out.push((key, vec![value]));
            }
        }
    }
    out
}

/// The request a cURL command describes, before it becomes a Bruno
/// request: what the paste handlers and New Request read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub parsed: Parsed,
    /// The URL with its queries rebuilt, as Bruno shows it.
    pub url: String,
    /// Upper case.
    pub method: String,
    pub headers: Vec<Field>,
    pub body_type: String,
    pub body: String,
    pub form: Vec<Field>,
    pub multipart: Vec<MultipartField>,
    pub binary: Vec<BinaryFile>,
    pub graphql: Option<(String, String)>,
}

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.to_owned(),
        value: value.to_owned(),
        ..Default::default()
    }
}

/// GraphQL variables as Bruno's `formatGraphqlVariables` writes them.
fn graphql_variables(variables: Option<&serde_json::Value>) -> String {
    match variables {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(text)) => {
            crate::prettify::json(text).unwrap_or_else(|| text.clone())
        }
        Some(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
    }
}

/// The query and variables of a GraphQL body. A body that is not JSON
/// (`application/graphql`) is the query itself.
fn graphql_body(text: &str, content_type: &str) -> (String, String) {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(json) => (
            json.get("query")
                .and_then(|q| q.as_str())
                .unwrap_or_default()
                .to_owned(),
            graphql_variables(json.get("variables")),
        ),
        Err(_) if lower(content_type).contains("application/graphql") => {
            (text.to_owned(), String::new())
        }
        Err(_) => (String::new(), String::new()),
    }
}

/// The form rows of url-encoded data, as Bruno's `getDataString` and
/// `parseFormData` make them: data with one key and no value is a single
/// row named after the whole data.
fn form_rows(data: &str, binary: bool) -> Vec<Field> {
    let pairs = form_pairs(data);
    let single = pairs.len() == 1 && pairs[0].1.iter().all(String::is_empty);
    if binary || single {
        return vec![field(data, "")];
    }
    pairs
        .iter()
        .flat_map(|(k, values)| values.iter().map(move |v| field(k, v)))
        .collect()
}

impl Imported {
    /// Bruno's `getRequestFromCurlCommand`; `graphql` is its
    /// `graphql-request` type. `None` when the command has no URL.
    pub fn from_command(command: &str, graphql: bool) -> Option<Self> {
        if command.trim().is_empty() {
            return None;
        }
        let parsed = parse(command)?;
        let url = if parsed.queries.is_empty() {
            parsed.url_without_query.clone()
        } else {
            let query: Vec<String> = parsed
                .queries
                .iter()
                .filter(|(n, _)| !n.trim().is_empty())
                .map(|(n, v)| match v {
                    Some(v) => format!("{n}={v}"),
                    None => n.clone(),
                })
                .collect();
            format!("{}?{}", parsed.url_without_query, query.join("&"))
        };
        let mut headers: Vec<Field> = parsed.headers.iter().map(|(n, v)| field(n, v)).collect();
        if !parsed.multipart.is_empty() {
            match headers.iter_mut().find(|h| h.name == "Content-Type") {
                Some(h) => h.value = "multipart/form-data".into(),
                None => headers.push(field("Content-Type", "multipart/form-data")),
            }
        }
        let content_type = headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("content-type"))
            .map(|h| h.value.clone());
        let mut out = Self {
            url,
            method: parsed.method.to_uppercase(),
            headers,
            body_type: "none".into(),
            body: String::new(),
            form: Vec::new(),
            multipart: Vec::new(),
            binary: Vec::new(),
            graphql: None,
            parsed,
        };
        let data = out.parsed.data.clone();
        let file = out.parsed.data_binary
            && data.as_deref().is_some_and(|d| d.starts_with('@'))
            && out.parsed.multipart.is_empty();
        let has_body = data.is_some() || !out.parsed.multipart.is_empty();
        match (has_body, content_type) {
            (false, _) => {}
            (true, Some(ct)) => {
                let text = data.clone().unwrap_or_default();
                let lowered = lower(&ct);
                if graphql && (is_json_like(&ct) || lowered.contains("application/graphql")) {
                    out.body_type = "graphql".into();
                    out.graphql = Some(graphql_body(&text, &ct));
                } else if is_ndjson(&ct) {
                    out.body_type = "text".into();
                    out.body = text;
                } else if !graphql && file {
                    out.set_file(&text);
                } else if is_json_like(&ct) {
                    out.body_type = "json".into();
                    out.body = crate::prettify::json(&text).unwrap_or(text);
                } else if is_xml_like(&ct) || lowered.contains("xml") {
                    out.body_type = "xml".into();
                    out.body = text;
                } else if lowered.contains("application/x-www-form-urlencoded") {
                    out.body_type = "formUrlEncoded".into();
                    out.form = form_rows(&text, out.parsed.data_binary);
                } else if lowered.contains("multipart/form-data") {
                    out.body_type = "multipartForm".into();
                    out.multipart = out
                        .parsed
                        .multipart
                        .iter()
                        .map(|p| MultipartField {
                            name: p.name.clone(),
                            value: if p.file {
                                MultipartValue::Files(vec![p.value.clone()])
                            } else {
                                MultipartValue::Text(p.value.clone())
                            },
                            content_type: String::new(),
                            enabled: true,
                        })
                        .collect();
                } else if is_plain_text(&ct) {
                    out.body_type = "text".into();
                    out.body = text;
                }
            }
            (true, None) => {
                if file && !graphql {
                    out.set_file(&data.unwrap_or_default());
                } else if let Some(data) = data {
                    out.body_type = "formUrlEncoded".into();
                    out.form = form_rows(&data, out.parsed.data_binary);
                }
            }
        }
        Some(out)
    }

    fn set_file(&mut self, data: &str) {
        self.body_type = "file".into();
        self.binary = vec![BinaryFile {
            file_path: data.strip_prefix('@').unwrap_or(data).to_owned(),
            content_type: self
                .headers
                .iter()
                .find(|h| h.name == "Content-Type")
                .map(|h| h.value.clone())
                .unwrap_or_default(),
            selected: true,
        }];
    }

    fn apply_body(&self, req: &mut Request) {
        req.body_type.clone_from(&self.body_type);
        match self.body_type.as_str() {
            "json" | "xml" | "text" => req.body.clone_from(&self.body),
            "formUrlEncoded" => req.form.clone_from(&self.form),
            "multipartForm" => req.multipart.clone_from(&self.multipart),
            "file" => req.binary.clone_from(&self.binary),
            "graphql" => {
                if let Some((query, variables)) = &self.graphql {
                    req.graphql.query.clone_from(query);
                    req.graphql.variables.clone_from(variables);
                }
            }
            _ => {}
        }
    }

    fn apply_auth(&self, req: &mut Request) {
        if let Some(auth) = &self.parsed.auth {
            req.auth_type = auth.mode.into();
            req.auth = vec![
                field("username", &auth.username),
                field("password", &auth.password),
            ];
            if auth.mode == "ntlm" {
                req.auth.push(field("domain", ""));
            }
        }
    }
}

/// Bruno's New Request `identifyCurlRequestType`: GraphQL when the URL
/// ends in `/graphql` or the content type is `application/graphql`.
pub fn detect_graphql(command: &str) -> Option<bool> {
    let imported = Imported::from_command(command, false)?;
    if imported.url.ends_with("/graphql") {
        return Some(true);
    }
    Some(
        imported
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("content-type"))
            .is_some_and(|h| h.value.contains("application/graphql")),
    )
}

/// A new request from a cURL command (New Request › From cURL).
pub fn request_from_curl(command: &str, graphql: bool) -> Option<Request> {
    let imported = Imported::from_command(command, graphql)?;
    let mut req = Request {
        name: "Untitled".into(),
        ..Default::default()
    };
    // New Request › From cURL writes `encodeUrl: false,
    // forwardAuthorizationHeader: false`.
    req.settings.encode_url = false;
    req.settings.forward_authorization = false;
    req.url.clone_from(&imported.url);
    req.method.clone_from(&imported.method);
    req.headers.clone_from(&imported.headers);
    if graphql {
        // A GraphQL request's body is always its query.
        req.body_type = "graphql".into();
        if !matches!(req.method.as_str(), "GET" | "POST") {
            req.method = "POST".into();
        }
        if let Some((query, variables)) = &imported.graphql {
            req.graphql.query.clone_from(query);
            req.graphql.variables.clone_from(variables);
        }
    } else {
        imported.apply_body(&mut req);
    }
    imported.apply_auth(&mut req);
    crate::query::from_url(&mut req);
    Some(req)
}

/// A cURL command pasted into a request's URL box (Bruno's
/// `handleHttpPaste` / `handleGraphqlPaste`): URL, method, headers (when
/// the command has any) and body; a pasted HTTP command also sets the
/// auth. Returns `None` for a command without a URL, leaving `req` as it
/// was.
pub fn apply_paste(req: &mut Request, command: &str) -> Option<()> {
    let graphql = req.body_type == "graphql";
    let imported = Imported::from_command(command, graphql)?;
    req.url.clone_from(&imported.url);
    req.method.clone_from(&imported.method);
    if graphql && !matches!(req.method.as_str(), "GET" | "POST") {
        req.method = "POST".into();
    }
    if !imported.headers.is_empty() {
        req.headers.clone_from(&imported.headers);
    }
    if graphql {
        if let Some((query, variables)) = &imported.graphql {
            req.graphql.query.clone_from(query);
            req.graphql.variables.clone_from(variables);
        }
    } else {
        imported.apply_body(req);
        imported.apply_auth(req);
    }
    crate::query::from_url(req);
    Some(())
}
