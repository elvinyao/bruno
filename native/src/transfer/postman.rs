//! Postman Collection v2.0 / v2.1 and Postman environment → Bruno collection
//! JSON, ported from `postman-to-bruno.js` and `postman-env-to-bruno-env.js`.
use super::js::{self, at, ensure_string, obj, path, truthy};
use super::{common, translate, uid, Issue};
use anyhow::{bail, Result};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

pub const V2_SCHEMAS: [&str; 4] = [
    "https://schema.getpostman.com/json/collection/v2.0.0/collection.json",
    "https://schema.getpostman.com/json/collection/v2.1.0/collection.json",
    "https://schema.postman.com/json/collection/v2.0.0/collection.json",
    "https://schema.postman.com/json/collection/v2.1.0/collection.json",
];

/// The importer's `isPostmanCollection` (v3 collections are detected but
/// converted only from v2.x).
pub fn is_postman(data: &Value) -> bool {
    if at(data, "$kind").as_str() == Some("collection") && at(data, "items").is_array() {
        return true;
    }
    let info = match at(data, "info") {
        Value::Null => path(data, "collection.info"),
        info => info,
    };
    if !info.is_object() {
        return false;
    }
    at(info, "schema")
        .as_str()
        .is_some_and(|s| V2_SCHEMAS.contains(&s))
}

/// Postman's `transformDescription`.
pub fn description(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(m) if m.contains_key("content") && truthy(v) => {
            ensure_string(at(v, "content"))
        }
        _ => String::new(),
    }
}

fn invalid_var_chars() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[^A-Za-z0-9_\-.]").expect("regex"))
}

/// `name.replace(invalidVariableCharacterRegex, '_')`.
pub fn variable_name(name: &str) -> String {
    invalid_var_chars().replace_all(name, "_").into_owned()
}

fn key_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        other => js::string_of(other),
    }
}

fn auth_template(mode: &str) -> Value {
    json!({
        "mode": mode,
        "basic": null, "bearer": null, "awsv4": null, "apikey": null,
        "oauth1": null, "oauth2": null, "digest": null, "ntlm": null
    })
}

fn empty_body() -> Value {
    json!({
        "mode": "none", "json": null, "text": null, "xml": null,
        "formUrlEncoded": [], "multipartForm": [], "file": []
    })
}

fn parse_string_header(header: &str) -> Value {
    match header.find(':') {
        None => json!({"key": header.trim(), "value": ""}),
        Some(i) => json!({"key": header[..i].trim(), "value": header[i + 1..].trim()}),
    }
}

/// `normalizeHeaders`: arrays, mixed arrays and "Key: Value" text.
pub fn normalize_headers(headers: &Value) -> Vec<Value> {
    match headers {
        Value::String(s) => s
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .filter(|l| !l.is_empty())
            .map(parse_string_header)
            .collect(),
        Value::Array(a) => a
            .iter()
            .map(|h| match h {
                Value::String(s) => parse_string_header(s),
                other => other.clone(),
            })
            .collect(),
        _ => vec![],
    }
}

fn url_from_parts(url: &Value) -> String {
    let protocol = at(url, "protocol")
        .as_str()
        .filter(|s| !s.is_empty() || at(url, "protocol").is_string());
    let protocol = match at(url, "protocol") {
        Value::Null => "http".to_owned(),
        v => protocol
            .map(str::to_owned)
            .unwrap_or_else(|| js::string_of(v)),
    };
    let host = match at(url, "host") {
        Value::Array(a) => a
            .iter()
            .filter(|h| truthy(h))
            .map(js::string_of)
            .collect::<Vec<_>>()
            .join("."),
        v if truthy(v) => js::string_of(v),
        _ => String::new(),
    };
    let path = match at(url, "path") {
        Value::Array(a) => a
            .iter()
            .map(|p| match p {
                Value::Null => String::new(),
                other => js::string_of(other),
            })
            .collect::<Vec<_>>()
            .join("/"),
        v if truthy(v) => js::string_of(v),
        _ => String::new(),
    };
    let port = match at(url, "port") {
        v if truthy(v) => format!(":{}", js::string_of(v)),
        _ => String::new(),
    };
    let query = match at(url, "query") {
        Value::Array(q) if !q.is_empty() => format!(
            "?{}",
            q.iter()
                .filter(|q| truthy(q) && truthy(at(q, "key")))
                .map(|q| {
                    let value = at(q, "value");
                    let value = if truthy(value) {
                        js::string_of(value)
                    } else {
                        String::new()
                    };
                    format!("{}={}", js::string_of(at(q, "key")), value)
                })
                .collect::<Vec<_>>()
                .join("&")
        ),
        _ => String::new(),
    };
    let path = if path.is_empty() {
        String::new()
    } else {
        format!("/{path}")
    };
    format!("{protocol}://{host}{port}{path}{query}")
}

/// `constructUrl`.
pub fn construct_url(url: &Value) -> String {
    match url {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Object(_) => match at(url, "raw") {
            Value::String(raw) if !raw.is_empty() => raw.split('#').next().unwrap_or("").to_owned(),
            _ => url_from_parts(url),
        },
        _ => String::new(),
    }
}

fn v21_auth(v: &Value) -> Value {
    match v {
        Value::Array(a) => {
            let mut map = Map::new();
            for entry in a {
                let key = match at(entry, "key") {
                    Value::String(s) => s.clone(),
                    other => js::string_of(other),
                };
                map.insert(key, at(entry, "value").clone());
            }
            Value::Object(map)
        }
        Value::Null => json!({}),
        other => other.clone(),
    }
}

fn ensure_or(v: &Value, fallback: Value) -> Value {
    match v {
        Value::Null => fallback,
        Value::String(s) if s.is_empty() => fallback,
        other => Value::String(ensure_string(other)),
    }
}

/// `processAuth`.
pub fn process_auth(auth: &Value, request: &mut Value, is_collection: bool) {
    if (is_collection && !truthy(auth)) || !truthy(auth) {
        return;
    }
    let kind = at(auth, "type");
    let target = request["auth"].as_object_mut().expect("auth object");
    if kind.as_str() == Some("noauth") {
        target.insert("mode".into(), "none".into());
        return;
    }
    let kind_text = js::string_of(kind);
    let values = v21_auth(at(auth, &kind_text));
    let v = |k: &str| ensure_string(at(&values, k));
    target.insert("mode".into(), kind.clone());
    match kind.as_str().unwrap_or("") {
        "basic" => {
            target.insert(
                "basic".into(),
                json!({"username": v("username"), "password": v("password")}),
            );
        }
        "bearer" => {
            target.insert("bearer".into(), json!({"token": v("token")}));
        }
        "awsv4" => {
            target.insert(
                "awsv4".into(),
                json!({
                    "accessKeyId": v("accessKey"), "secretAccessKey": v("secretKey"),
                    "sessionToken": v("sessionToken"), "service": v("service"),
                    "region": v("region"), "profileName": ""
                }),
            );
        }
        "apikey" => {
            let placement = if at(&values, "in").as_str() == Some("query") {
                "queryparams"
            } else {
                "header"
            };
            target.insert(
                "apikey".into(),
                json!({"key": v("key"), "value": v("value"), "placement": placement}),
            );
        }
        "digest" => {
            target.insert(
                "digest".into(),
                json!({"username": v("username"), "password": v("password")}),
            );
        }
        "edgegrid" => {
            target.insert("mode".into(), "akamai-edgegrid".into());
            let max = match at(&values, "maxBodySize") {
                Value::Null => Value::Null,
                Value::String(s) if s.is_empty() => Value::Null,
                Value::Number(n) => Value::Number(n.clone()),
                Value::Bool(b) => json!(if *b { 1 } else { 0 }),
                Value::String(s) => match s.trim() {
                    "" => json!(0),
                    t => t
                        .parse::<f64>()
                        .ok()
                        .and_then(serde_json::Number::from_f64)
                        .map_or(Value::Null, |n| {
                            n.as_f64()
                                .filter(|f| f.fract() == 0.0 && f.abs() < 9e15)
                                .map_or(Value::Number(n.clone()), |f| json!(f as i64))
                        }),
                },
                _ => Value::Null,
            };
            target.insert(
                "akamaiEdgegrid".into(),
                json!({
                    "accessToken": v("accessToken"), "clientToken": v("clientToken"),
                    "clientSecret": v("clientSecret"), "nonce": v("nonce"),
                    "timestamp": v("timestamp"), "baseURL": v("baseURL"),
                    "headersToSign": v("headersToSign"), "maxBodySize": max
                }),
            );
        }
        "ntlm" => {
            target.insert(
                "ntlm".into(),
                json!({"username": v("username"), "password": v("password"), "domain": v("domain")}),
            );
        }
        "oauth1" => {
            let placement = if at(&values, "addParamsToHeader") == &Value::Bool(false) {
                "query"
            } else {
                "header"
            };
            let body_hash = match at(&values, "includeBodyHash") {
                v if truthy(v) => v.clone(),
                _ => Value::Bool(false),
            };
            target.insert(
                "oauth1".into(),
                json!({
                    "consumerKey": v("consumerKey"), "consumerSecret": v("consumerSecret"),
                    "accessToken": v("token"), "accessTokenSecret": v("tokenSecret"),
                    "callbackUrl": ensure_or(at(&values, "callback"), Value::Null),
                    "verifier": ensure_or(at(&values, "verifier"), Value::Null),
                    "signatureMethod": ensure_or(at(&values, "signatureMethod"), "HMAC-SHA1".into()),
                    "privateKey": ensure_or(at(&values, "privateKey"), Value::Null),
                    "privateKeyType": "text",
                    "timestamp": ensure_or(at(&values, "timestamp"), Value::Null),
                    "nonce": ensure_or(at(&values, "nonce"), Value::Null),
                    "version": ensure_or(at(&values, "version"), "1.0".into()),
                    "realm": ensure_or(at(&values, "realm"), Value::Null),
                    "placement": placement,
                    "includeBodyHash": body_hash
                }),
            );
        }
        "oauth2" => {
            target.insert("oauth2".into(), oauth2(&values));
        }
        _ => {
            target.insert("mode".into(), "none".into());
        }
    }
}

fn oauth2(values: &Value) -> Value {
    let v = |k: &str| ensure_string(at(values, k));
    let postman_grant = match v("grant_type") {
        g if g.is_empty() => "authorization_code".to_owned(),
        g => g,
    };
    let grant = match postman_grant.as_str() {
        "authorization_code_with_pkce" | "authorization_code" => "authorization_code",
        "client_credentials" => "client_credentials",
        "password_credentials" => "password",
        "implicit" => "implicit",
        _ => "client_credentials",
    };
    let params = |list: &Value| -> Value {
        Value::Array(
            list.as_array()
                .map(|a| {
                    a.iter()
                        .map(|p| {
                            let send_in = match at(p, "send_as").as_str() {
                                Some("request_url") => "queryparams",
                                Some("request_body") => "body",
                                _ => "headers",
                            };
                            json!({
                                "name": ensure_string(at(p, "key")),
                                "value": ensure_string(at(p, "value")),
                                "sendIn": send_in,
                                "enabled": at(p, "enabled") != &Value::Bool(false)
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        )
    };
    let mut extra = Map::new();
    for (from, to) in [
        ("authRequestParams", "authorization"),
        ("tokenRequestParams", "token"),
        ("refreshRequestParams", "refresh"),
    ] {
        if at(values, from).is_array() {
            extra.insert(to.into(), params(at(values, from)));
        }
    }
    if !extra.is_empty() && grant == "authorization_code" && !extra.contains_key("authorization") {
        extra.insert("authorization".into(), json!([]));
    }
    let placement = if v("addTokenTo") == "queryParams" {
        "url"
    } else {
        "header"
    };
    let prefix = if placement == "header" && at(values, "headerPrefix").is_null() {
        "Bearer".to_owned()
    } else {
        v("headerPrefix")
    };
    let mut config = Map::new();
    if !extra.is_empty() {
        config.insert("additionalParameters".into(), Value::Object(extra));
    }
    for (k, val) in [
        ("grantType", Value::from(grant)),
        ("accessTokenUrl", v("accessTokenUrl").into()),
        ("refreshTokenUrl", v("refreshTokenUrl").into()),
        ("clientId", v("clientId").into()),
        ("clientSecret", v("clientSecret").into()),
        ("scope", v("scope").into()),
        ("state", v("state").into()),
        ("tokenPlacement", placement.into()),
        ("tokenHeaderPrefix", prefix.into()),
        ("tokenQueryKey", "access_token".into()),
        (
            "credentialsPlacement",
            if v("client_authentication") == "body" {
                "body"
            } else {
                "basic_auth_header"
            }
            .into(),
        ),
        ("credentialsId", v("tokenName").into()),
    ] {
        config.insert(k.into(), val);
    }
    match postman_grant.as_str() {
        "authorization_code" | "authorization_code_with_pkce" => {
            config.insert("authorizationUrl".into(), v("authUrl").into());
            config.insert("callbackUrl".into(), v("redirect_uri").into());
            config.insert(
                "pkce".into(),
                (postman_grant == "authorization_code_with_pkce").into(),
            );
        }
        "password_credentials" => {
            config.insert("username".into(), v("username").into());
            config.insert("password".into(), v("password").into());
        }
        "implicit" => {
            config.insert("authorizationUrl".into(), v("authUrl").into());
            config.insert("callbackUrl".into(), v("redirect_uri").into());
        }
        _ => {}
    }
    Value::Object(config)
}

/// Options of a Postman import.
#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Keep Postman scripts as they are ("Preserve scripts").
    pub preserve_scripts: bool,
}

struct Ctx {
    options: Options,
    issues: Vec<Issue>,
}

impl Ctx {
    fn translate(&mut self, exec: &Value) -> String {
        let source = match exec {
            Value::Array(lines) => lines
                .iter()
                .map(js::string_of)
                .collect::<Vec<_>>()
                .join("\n"),
            other => js::string_of(other),
        };
        if self.options.preserve_scripts {
            return source;
        }
        // Bruno's AST translator is not part of the native app; the JS
        // fallback table applies (an issue is recorded only on failure there).
        translate::postman_to_bruno(&source)
    }

    fn scripts(&mut self, events: &Value, request: &mut Value) {
        for event in js::items(events) {
            let script = at(event, "script");
            let exec = at(script, "exec");
            if !truthy(script) || !truthy(exec) {
                continue;
            }
            let slot = match at(event, "listen").as_str() {
                Some("prerequest") => "req",
                Some("test") => "res",
                _ => continue,
            };
            let has_content = match exec {
                Value::Array(a) => !a.is_empty(),
                Value::String(s) => !s.is_empty(),
                _ => false,
            };
            let text = if has_content {
                self.translate(exec)
            } else {
                String::new()
            };
            if !request["script"].is_object() {
                request["script"] = json!({});
            }
            request["script"][slot] = text.into();
        }
    }
}

fn search_language(headers: &Value) -> Option<&'static str> {
    static JSON_RE: OnceLock<Regex> = OnceLock::new();
    static XML_RE: OnceLock<Regex> = OnceLock::new();
    let json_re = JSON_RE.get_or_init(|| Regex::new(r"^[\w\-]+/([\w\-]+\+)?json").expect("regex"));
    let xml_re = XML_RE.get_or_init(|| Regex::new(r"^[\w\-]+/([\w\-]+\+)?xml").expect("regex"));
    for header in normalize_headers(headers) {
        let key = at(&header, "key").as_str().map(str::to_lowercase);
        if key.as_deref() == Some("content-type") && !truthy(at(&header, "disabled")) {
            return match at(&header, "value").as_str() {
                Some(v) if json_re.is_match(v) => Some("json"),
                Some(v) if xml_re.is_match(v) => Some("xml"),
                _ => None,
            };
        }
    }
    None
}

fn response_body_type(headers: &Value) -> &'static str {
    let headers = normalize_headers(headers);
    if headers.is_empty() {
        return "text";
    }
    let content_type = headers.iter().find(|h| {
        at(h, "key")
            .as_str()
            .is_some_and(|k| k.to_lowercase() == "content-type")
    });
    if let Some(value) = content_type.and_then(|h| at(h, "value").as_str()) {
        let value = value.to_lowercase();
        if value.contains("application/json") {
            return "json";
        } else if value.contains("application/xml") || value.contains("text/xml") {
            return "xml";
        } else if value.contains("text/html") {
            return "html";
        }
    }
    "text"
}

fn content_type_of(file: &str) -> String {
    mime_guess::from_path(file)
        .first_raw()
        .filter(|_| std::path::Path::new(file).extension().is_some())
        .unwrap_or("application/octet-stream")
        .to_owned()
}

fn kv_row(p: &Value, extra: Vec<(&str, Value)>) -> Value {
    let mut row = vec![
        ("uid", Value::from(uid())),
        ("name", ensure_string(at(p, "key")).into()),
        ("value", ensure_string(at(p, "value")).into()),
        ("description", description(at(p, "description")).into()),
    ];
    row.extend(extra);
    obj(row)
}

fn empty_kv(p: &Value) -> bool {
    at(p, "key").is_null() && at(p, "value").is_null()
}

/// The request half shared by requests and their examples.
fn request_body(request: &Value, headers: &Value, body: &mut Value) -> Option<&'static str> {
    let mode = path(request, "body.mode");
    let mut kind = None;
    match mode.as_str() {
        Some("formdata") => {
            body["mode"] = "multipartForm".into();
            for p in js::items(path(request, "body.formdata")) {
                if empty_kv(p) {
                    continue;
                }
                let src = at(p, "src");
                let is_file = at(p, "type").as_str() == Some("file")
                    || (at(p, "type").as_str() == Some("default") && truthy(src));
                let value = if is_file {
                    match src {
                        Value::Array(a) => Value::Array(a.clone()),
                        s if truthy(s) => json!([s]),
                        _ => json!([]),
                    }
                } else {
                    match at(p, "value") {
                        Value::Array(a) => a.iter().map(js::string_of).collect::<String>().into(),
                        v => ensure_string(v).into(),
                    }
                };
                let mut row = Map::new();
                row.insert("uid".into(), uid().into());
                row.insert("type".into(), if is_file { "file" } else { "text" }.into());
                row.insert("name".into(), ensure_string(at(p, "key")).into());
                row.insert("value".into(), value);
                row.insert(
                    "description".into(),
                    description(at(p, "description")).into(),
                );
                row.insert("enabled".into(), (!truthy(at(p, "disabled"))).into());
                if truthy(at(p, "contentType")) {
                    row.insert("contentType".into(), at(p, "contentType").clone());
                }
                body["multipartForm"]
                    .as_array_mut()
                    .expect("array")
                    .push(Value::Object(row));
            }
        }
        Some("urlencoded") => {
            body["mode"] = "formUrlEncoded".into();
            for p in js::items(path(request, "body.urlencoded")) {
                if empty_kv(p) {
                    continue;
                }
                let row = kv_row(p, vec![("enabled", (!truthy(at(p, "disabled"))).into())]);
                body["formUrlEncoded"]
                    .as_array_mut()
                    .expect("array")
                    .push(row);
            }
        }
        Some("raw") => {
            let language = match path(request, "body.options.raw.language") {
                l if truthy(l) => l.as_str().map(str::to_owned),
                _ => search_language(headers).map(str::to_owned),
            };
            let raw = path(request, "body.raw").clone();
            let slot = match language.as_deref() {
                Some("json") => "json",
                Some("xml") => "xml",
                _ => "text",
            };
            body["mode"] = slot.into();
            match at(request, "body").get("raw") {
                Some(_) => body[slot] = raw,
                // JS assigns `undefined`, which JSON drops.
                None => {
                    body.as_object_mut().expect("body").shift_remove(slot);
                }
            }
        }
        Some("file") => {
            body["mode"] = "file".into();
            let file = ensure_string(path(request, "body.file.src"));
            body["file"].as_array_mut().expect("array").push(json!({
                "uid": uid(), "selected": true, "contentType": content_type_of(&file), "filePath": file
            }));
        }
        Some("graphql") => kind = Some("graphql"),
        _ => {}
    }
    kind
}

fn graphql(source: &Value) -> Value {
    let parsed = match source {
        Value::String(s) => serde_json::from_str::<Value>(s).ok(),
        Value::Object(_) => Some(source.clone()),
        _ => None,
    };
    let Some(g) = parsed.filter(|g| g.is_object()) else {
        return json!({"query": "", "variables": ""});
    };
    let pick = |k: &str| match g.get(k) {
        Some(Value::String(s)) if s.is_empty() => Value::from(""),
        Some(v) => v.clone(),
        None => Value::from(""),
    };
    json!({"query": pick("query"), "variables": pick("variables")})
}

fn settings(item: &Value, issues: &mut Vec<Issue>, item_path: &str) -> Value {
    let behavior = at(item, "protocolProfileBehavior");
    let mut s = Map::new();
    s.insert(
        "encodeUrl".into(),
        (at(behavior, "disableUrlEncoding") != &Value::Bool(true)).into(),
    );
    let forward = match at(behavior, "followAuthorizationHeader") {
        Value::Null => Value::Bool(false),
        v => v.clone(),
    };
    s.insert("forwardAuthorizationHeader".into(), forward);
    if let Some(v) = behavior.get("followRedirects") {
        s.insert("followRedirects".into(), v.clone());
    }
    match behavior.get("maxRedirects") {
        Some(Value::Number(n)) if n.as_f64().is_some_and(|f| f.is_finite() && f >= 0.0) => {
            let t = n.as_f64().unwrap_or(0.0).trunc();
            let value = if t < 9_007_199_254_740_992.0 {
                json!(t as u64)
            } else {
                json!(t)
            };
            s.insert("maxRedirects".into(), value);
        }
        Some(_) => issues.push(Issue::warning(
            item_path,
            "Invalid maxRedirects, ignored (must be a number of 0 or more)",
        )),
        None => {}
    }
    if let Some(disabled) = at(behavior, "disabledSystemHeaders").as_object() {
        let omit: Vec<Value> = disabled
            .iter()
            .filter(|(_, v)| **v == Value::Bool(true))
            .map(|(k, _)| k.trim().to_owned())
            .filter(|k| !k.is_empty())
            .map(Value::from)
            .collect();
        if !omit.is_empty() {
            s.insert("omitHeaders".into(), Value::Array(omit));
        }
    }
    Value::Object(s)
}

fn import_request(
    ctx: &mut Ctx,
    i: &Value,
    index: usize,
    name: String,
    item_path: &str,
) -> Result<Value> {
    let method = at(at(i, "request"), "method")
        .as_str()
        .unwrap_or_default()
        .to_uppercase();
    let request = at(i, "request");
    let mut item = json!({
        "uid": uid(),
        "name": name,
        "type": "http-request",
        "seq": index + 1,
        "request": {
            "url": construct_url(at(request, "url")),
            "method": method,
            "auth": auth_template("inherit"),
            "headers": [],
            "params": [],
            "body": empty_body(),
            "docs": description(at(request, "description"))
        }
    });
    item["settings"] = settings(i, &mut ctx.issues, item_path);
    if truthy(at(i, "event")) {
        let mut req = item["request"].take();
        ctx.scripts(at(i, "event"), &mut req);
        item["request"] = req;
    }
    let mut body = item["request"]["body"].take();
    if request_body(request, at(request, "header"), &mut body) == Some("graphql") {
        item["type"] = "graphql-request".into();
        body["mode"] = "graphql".into();
        body["graphql"] = graphql(path(request, "body.graphql"));
    }
    item["request"]["body"] = body;
    for header in normalize_headers(at(request, "header")) {
        if empty_kv(&header) {
            continue;
        }
        let row = kv_row(
            &header,
            vec![("enabled", (!truthy(at(&header, "disabled"))).into())],
        );
        item["request"]["headers"]
            .as_array_mut()
            .expect("array")
            .push(row);
    }
    let mut req = item["request"].take();
    process_auth(at(request, "auth"), &mut req, false);
    item["request"] = req;
    for p in js::items(path(request, "url.query")) {
        if empty_kv(p) {
            continue;
        }
        let row = kv_row(
            p,
            vec![
                ("type", "query".into()),
                ("enabled", (!truthy(at(p, "disabled"))).into()),
            ],
        );
        item["request"]["params"]
            .as_array_mut()
            .expect("array")
            .push(row);
    }
    for p in js::items(path(request, "url.variable")) {
        if !truthy(at(p, "key")) {
            continue;
        }
        let row = kv_row(p, vec![("type", "path".into()), ("enabled", true.into())]);
        item["request"]["params"]
            .as_array_mut()
            .expect("array")
            .push(row);
    }
    if let Some(responses) = at(i, "response").as_array() {
        let item_uid = item["uid"].clone();
        let examples: Vec<Value> = responses
            .iter()
            .enumerate()
            .map(|(n, r)| example(r, n, &method, &item_uid))
            .collect();
        item["examples"] = Value::Array(examples);
    }
    Ok(item)
}

fn example(response: &Value, index: usize, method: &str, item_uid: &Value) -> Value {
    let name = match at(response, "name") {
        Value::Null => String::new(),
        v => js::string_of(v),
    };
    let name = name.replace("\r\n", " ").replace('\n', " ");
    let name = name.trim();
    let name = if name.is_empty() {
        format!("Example {}", index + 1)
    } else {
        name.to_owned()
    };
    let original = match at(response, "originalRequest") {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    };
    let method = match at(&original, "method").as_str() {
        Some(m) => m.to_uppercase(),
        None => method.to_owned(),
    };
    let status = match at(response, "code") {
        v if truthy(v) => v.clone(),
        _ => Value::Null,
    };
    let status_text = match at(response, "status") {
        v if truthy(v) => v.clone(),
        _ => Value::from(""),
    };
    let content = match at(response, "body") {
        v if truthy(v) => v.clone(),
        _ => Value::from(""),
    };
    let mut ex = json!({
        "uid": uid(),
        "itemUid": item_uid,
        "name": name,
        "description": "",
        "type": "http-request",
        "request": {
            "url": construct_url(at(&original, "url")),
            "method": method,
            "headers": [],
            "params": [],
            "body": empty_body()
        },
        "response": {
            "status": status,
            "statusText": status_text,
            "headers": [],
            "body": {"type": response_body_type(at(response, "header")), "content": content}
        }
    });
    if truthy(at(&original, "header")) {
        for header in normalize_headers(at(&original, "header")) {
            if empty_kv(&header) {
                continue;
            }
            let row = kv_row(
                &header,
                vec![("enabled", (!truthy(at(&header, "disabled"))).into())],
            );
            ex["request"]["headers"]
                .as_array_mut()
                .expect("array")
                .push(row);
        }
    }
    if let Some(query) = path(&original, "url.query").as_array() {
        for p in query {
            if empty_kv(p) {
                continue;
            }
            let row = kv_row(
                p,
                vec![
                    ("type", "query".into()),
                    ("enabled", (!truthy(at(p, "disabled"))).into()),
                ],
            );
            ex["request"]["params"]
                .as_array_mut()
                .expect("array")
                .push(row);
        }
    }
    if let Some(vars) = path(&original, "url.variable").as_array() {
        for p in vars {
            if !truthy(at(p, "key")) {
                continue;
            }
            let row = kv_row(p, vec![("type", "path".into()), ("enabled", true.into())]);
            ex["request"]["params"]
                .as_array_mut()
                .expect("array")
                .push(row);
        }
    }
    if truthy(at(&original, "body")) {
        let header = match at(&original, "header") {
            Value::Null => json!([]),
            h => h.clone(),
        };
        let mut body = ex["request"]["body"].take();
        request_body(&original, &header, &mut body);
        if body["mode"] == "none" && path(&original, "body.mode").as_str() == Some("graphql") {
            // Examples keep no GraphQL body, as in JS.
        }
        ex["request"]["body"] = body;
    }
    if truthy(at(response, "header")) {
        for header in normalize_headers(at(response, "header")) {
            if empty_kv(&header) {
                continue;
            }
            let row = kv_row(&header, vec![("enabled", true.into())]);
            ex["response"]["headers"]
                .as_array_mut()
                .expect("array")
                .push(row);
        }
    }
    ex
}

fn import_items(ctx: &mut Ctx, parent: &mut Value, items: &Value, parent_path: &str) {
    if !parent["items"].is_array() {
        parent["items"] = json!([]);
    }
    let mut folders: HashSet<String> = HashSet::new();
    let mut requests: HashSet<String> = HashSet::new();
    for (index, i) in js::items(items).into_iter().enumerate() {
        let join = |name: &str| {
            if parent_path.is_empty() {
                name.to_owned()
            } else {
                format!("{parent_path} / {name}")
            }
        };
        if !i.is_object() {
            ctx.issues.push(Issue::error(
                &join(&format!("Item {}", index + 1)),
                "Malformed collection item (not an object)",
            ));
            continue;
        }
        let item_name = match at(i, "name") {
            v if truthy(v) => js::string_of(v),
            _ => format!("Item {}", index + 1),
        };
        let item_path = join(&item_name);
        if !truthy(at(i, "request")) {
            let base = match at(i, "name") {
                v if truthy(v) => js::string_of(v),
                _ => "Untitled Folder".to_owned(),
            };
            let name = unique(&base, &folders);
            folders.insert(name.clone());
            let mut folder = json!({
                "uid": uid(),
                "name": name,
                "type": "folder",
                "items": [],
                "seq": index + 1,
                "root": {
                    "docs": description(at(i, "description")),
                    "meta": {"name": name},
                    "request": {
                        "auth": auth_template("inherit"),
                        "headers": [],
                        "script": {},
                        "tests": "",
                        "vars": {}
                    }
                }
            });
            let mut req = folder["root"]["request"].take();
            process_auth(at(i, "auth"), &mut req, false);
            folder["root"]["request"] = req;
            if truthy(at(i, "item")) && at(i, "item").as_array().is_some_and(|a| !a.is_empty()) {
                import_items(ctx, &mut folder, at(i, "item"), &item_path);
            }
            if truthy(at(i, "event")) {
                let mut req = folder["root"]["request"].take();
                ctx.scripts(at(i, "event"), &mut req);
                folder["root"]["request"] = req;
            }
            parent["items"].as_array_mut().expect("array").push(folder);
            continue;
        }
        let method = path(i, "request.method");
        if !method.as_str().is_some_and(|m| !m.trim().is_empty()) {
            ctx.issues.push(
                Issue::error(&item_path, "Missing or invalid request method")
                    .with_source(i.clone()),
            );
            continue;
        }
        let base = match at(i, "name") {
            v if truthy(v) => js::string_of(v),
            _ => "Untitled Request".to_owned(),
        };
        let name = unique(&base, &requests);
        match import_request(ctx, i, index, name.clone(), &item_path) {
            Ok(item) => {
                parent["items"].as_array_mut().expect("array").push(item);
                requests.insert(name);
            }
            Err(e) => ctx
                .issues
                .push(Issue::error(&item_path, &e.to_string()).with_source(i.clone())),
        }
    }
}

fn unique(base: &str, taken: &HashSet<String>) -> String {
    let mut name = base.to_owned();
    let mut count = 1;
    while taken.contains(&name) {
        name = format!("{base}_{count}");
        count += 1;
    }
    name
}

/// What a Postman import produced.
pub struct Imported {
    pub collection: Value,
    pub issues: Vec<Issue>,
}

/// `postmanToBruno` for v2.0 / v2.1 collections.
pub fn to_bruno(data: &Value, options: Options) -> Result<Imported> {
    let inner = if truthy(path(data, "collection.info")) {
        at(data, "collection")
    } else {
        data
    };
    if at(inner, "$kind").as_str() == Some("collection") && at(inner, "items").is_array() {
        bail!("Import collection failed: Postman Collection v3 is not supported yet");
    }
    let schema = path(inner, "info.schema");
    if !schema.as_str().is_some_and(|s| V2_SCHEMAS.contains(&s)) {
        bail!("Import collection failed: Unsupported Postman schema version. Only Postman Collection v2.0, v2.1 and v3 are supported.");
    }
    let raw_packages = collect_packages(inner);
    let info = at(inner, "info");
    let name = match at(info, "name") {
        v if truthy(v) => v.clone(),
        _ => Value::from("Untitled Collection"),
    };
    let mut collection = json!({
        "name": name,
        "uid": uid(),
        "version": "1",
        "items": [],
        "environments": [],
        "root": {
            "docs": description(at(info, "description")),
            "meta": {"name": name},
            "request": {
                "auth": auth_template("none"),
                "headers": [],
                "script": {},
                "tests": "",
                "vars": {}
            }
        }
    });
    let mut ctx = Ctx {
        options,
        issues: vec![],
    };
    if truthy(at(inner, "event")) {
        let mut req = collection["root"]["request"].take();
        ctx.scripts(at(inner, "event"), &mut req);
        collection["root"]["request"] = req;
    }
    if truthy(at(inner, "variable")) {
        match at(inner, "variable").as_array() {
            Some(vars) => {
                let rows: Vec<Value> = vars
                    .iter()
                    .filter(|v| !(at(v, "key").is_null() && at(v, "value").is_null()))
                    .map(|v| {
                        let value = match at(v, "value") {
                            Value::Null => String::new(),
                            Value::String(s) => s.clone(),
                            other => js::stringify(other, 0),
                        };
                        json!({
                            "uid": uid(),
                            "name": variable_name(&key_text(at(v, "key"))),
                            "value": value,
                            "description": description(at(v, "description")),
                            "enabled": !truthy(at(v, "disabled"))
                        })
                    })
                    .collect();
                collection["root"]["request"]["vars"]["req"] = Value::Array(rows);
            }
            None => ctx.issues.push(Issue::warning(
                "Collection Variables",
                "variables.filter is not a function",
            )),
        }
    }
    let mut req = collection["root"]["request"].take();
    process_auth(at(inner, "auth"), &mut req, true);
    collection["root"]["request"] = req;
    import_items(&mut ctx, &mut collection, at(inner, "item"), "");
    common::hydrate_seq(&mut collection);
    common::example_status(&mut collection);
    let injected = if options.preserve_scripts {
        vec![]
    } else {
        rewrite_requires(&mut collection)
    };
    let mut packages = raw_packages;
    packages.extend(injected);
    collection["packageReport"] = package_report(&packages);
    Ok(Imported {
        collection,
        issues: ctx.issues,
    })
}

/// `postmanToBrunoEnvironment`.
#[cfg(test)]
pub fn environment_to_bruno(env: &Value) -> Value {
    let variables: Vec<Value> = js::items(at(env, "values"))
        .into_iter()
        .filter(|v| !(at(v, "key").is_null() && at(v, "value").is_null()))
        .map(|v| {
            let value = match at(v, "value") {
                Value::Null => Value::from(""),
                other => other.clone(),
            };
            let enabled = match at(v, "enabled") {
                Value::Null => Value::Bool(true),
                other => other.clone(),
            };
            json!({
                "uid": uid(),
                "name": variable_name(&key_text(at(v, "key"))),
                "value": value,
                "enabled": enabled,
                "type": "text",
                "secret": at(v, "type").as_str() == Some("secret") || at(v, "secret") == &Value::Bool(true),
                "description": description(at(v, "description"))
            })
        })
        .collect();
    let mut out = Map::new();
    if let Some(name) = env.get("name") {
        out.insert("name".into(), name.clone());
    }
    out.insert("variables".into(), Value::Array(variables));
    Value::Object(out)
}

// ---- pm.require() package detection (postman-package-detector.js) ----

/// `normalizePackageName`.
pub fn normalize_package(raw: &str) -> Option<String> {
    let mut name = raw.trim();
    if name.is_empty() || name.starts_with("./") || name.starts_with("../") || name.starts_with('/')
    {
        return None;
    }
    name = name.strip_prefix("npm:").unwrap_or(name);
    name = name.strip_prefix("node:").unwrap_or(name);
    let start = usize::from(name.starts_with('@'));
    let name = match name[start..].find('@') {
        Some(at) => &name[..start + at],
        None => name,
    };
    let name = if name.starts_with('@') {
        name.split('/').take(2).collect::<Vec<_>>().join("/")
    } else {
        name.split('/').next().unwrap_or("").to_owned()
    };
    (!name.is_empty()).then_some(name)
}

/// A `require(<quote>name<quote>)` call at `start` (just past `require`).
fn require_arg(text: &str, start: usize) -> Option<(usize, char, &str)> {
    let rest = &text[start..];
    let trimmed = rest.trim_start();
    let rest2 = trimmed.strip_prefix('(')?;
    let after_paren = rest2.trim_start();
    let quote = after_paren
        .chars()
        .next()
        .filter(|c| matches!(c, '\'' | '"' | '`'))?;
    let body = &after_paren[1..];
    let end = body.find(['\'', '"', '`'])?;
    if end == 0 || !body[end..].starts_with(quote) {
        return None;
    }
    let name = &body[..end];
    let tail = body[end + 1..].trim_start();
    if !tail.starts_with(')') {
        return None;
    }
    let consumed = text.len() - tail.len() + 1;
    Some((consumed, quote, name))
}

/// `extractPackagesFromScript`: `pm.require('x')` becomes `require('x')`.
pub fn extract_packages(source: &str) -> (String, Vec<String>) {
    let mut packages: Vec<String> = vec![];
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while let Some(found) = source[i..].find("pm.require") {
        let at = i + found;
        out.push_str(&source[i..at]);
        match require_arg(source, at + "pm.require".len()) {
            Some((end, quote, raw)) => {
                match normalize_package(raw) {
                    Some(pkg) => {
                        out.push_str(&format!("require({quote}{pkg}{quote})"));
                        if !packages.contains(&pkg) {
                            packages.push(pkg);
                        }
                    }
                    None => out.push_str(&format!("require({quote}{raw}{quote})")),
                }
                i = end;
            }
            None => {
                out.push_str("pm.require");
                i = at + "pm.require".len();
            }
        }
    }
    out.push_str(&source[i..]);
    let mut j = 0;
    while let Some(found) = out[j..].find("require") {
        let at = j + found;
        let before = out[..at].chars().last();
        j = at + "require".len();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '.') {
            continue;
        }
        if let Some((_, _, raw)) = require_arg(&out, j) {
            if let Some(pkg) = normalize_package(raw) {
                if !packages.contains(&pkg) {
                    packages.push(pkg);
                }
            }
        }
    }
    (out, packages)
}

const SAFE_MODE: [&str; 5] = ["uuid", "axios", "jsonwebtoken", "path", "nanoid"];
const NODE_BUILTINS: [&str; 41] = [
    "assert",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "domain",
    "events",
    "fs",
    "http",
    "http2",
    "https",
    "inspector",
    "module",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "repl",
    "stream",
    "string_decoder",
    "sys",
    "timers",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
];
const BUNDLED: [&str; 4] = ["chai", "moment", "lodash", "crypto-js"];
const INJECTED: [&str; 5] = ["cheerio", "tv4", "crypto-js", "lodash", "moment"];

fn valid_npm_name(name: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(?:@[a-z0-9][\w.-]*/)?[a-z0-9][\w.-]*$").expect("regex"))
        .is_match(name)
}

/// `buildPackageReport`.
pub fn package_report(packages: &[String]) -> Value {
    let mut unique: Vec<&String> = packages.iter().filter(|p| !p.is_empty()).collect();
    unique.sort();
    unique.dedup();
    let (mut safe, mut dev, mut install, mut unsupported) = (vec![], vec![], vec![], vec![]);
    for name in unique {
        let n = name.as_str();
        if matches!(
            n,
            "postman-collection" | "postman-runtime" | "postman-request" | "newman"
        ) || n.starts_with("@postman/")
            || n.starts_with("@team/")
        {
            unsupported.push(n);
        } else if SAFE_MODE.contains(&n) {
            safe.push(n);
        } else if NODE_BUILTINS.contains(&n) || n == "zlib" || BUNDLED.contains(&n) {
            dev.push(n);
        } else if valid_npm_name(n) {
            install.push(n);
        }
    }
    let has_any = !install.is_empty() || !unsupported.is_empty() || !dev.is_empty();
    json!({"safeMode": safe, "devMode": dev, "needsInstall": install, "unsupported": unsupported, "hasAny": has_any})
}

fn collect_packages(collection: &Value) -> Vec<String> {
    let mut all = vec![];
    fn events(events: &Value, all: &mut Vec<String>) {
        for e in js::items(events) {
            let exec = path(e, "script.exec");
            if !truthy(exec) {
                continue;
            }
            let text = match exec {
                Value::Array(a) => a.iter().map(js::string_of).collect::<Vec<_>>().join("\n"),
                other => js::string_of(other),
            };
            for p in extract_packages(&text).1 {
                if !all.contains(&p) {
                    all.push(p);
                }
            }
        }
    }
    fn visit(items: &Value, all: &mut Vec<String>) {
        for item in js::items(items) {
            events(at(item, "event"), all);
            visit(at(item, "item"), all);
        }
    }
    events(at(collection, "event"), &mut all);
    visit(at(collection, "item"), &mut all);
    all
}

fn rewrite_requires(collection: &mut Value) -> Vec<String> {
    let mut injected = vec![];
    fn script(text: &mut Value, injected: &mut Vec<String>) {
        if let Some(s) = text.as_str().filter(|s| !s.is_empty()) {
            let (out, packages) = extract_packages(s);
            for p in packages {
                if INJECTED.contains(&p.as_str()) && !injected.contains(&p) {
                    injected.push(p);
                }
            }
            *text = out.into();
        }
    }
    fn request(req: &mut Value, injected: &mut Vec<String>) {
        if req["script"].is_object() {
            for slot in ["req", "res"] {
                if let Some(v) = req["script"].get_mut(slot) {
                    script(v, injected);
                }
            }
        }
        if let Some(t) = req.get_mut("tests") {
            script(t, injected);
        }
    }
    fn visit(items: &mut Value, injected: &mut Vec<String>) {
        if let Some(items) = items.as_array_mut() {
            for item in items {
                if item["type"] == "folder" {
                    if let Some(r) = item.pointer_mut("/root/request") {
                        request(r, injected);
                    }
                    if let Some(children) = item.get_mut("items") {
                        visit(children, injected);
                    }
                } else if let Some(r) = item.get_mut("request") {
                    request(r, injected);
                }
            }
        }
    }
    if let Some(r) = collection.pointer_mut("/root/request") {
        request(r, &mut injected);
    }
    if let Some(items) = collection.get_mut("items") {
        visit(items, &mut injected);
    }
    injected
}
