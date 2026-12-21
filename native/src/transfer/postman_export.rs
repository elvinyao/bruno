//! Bruno collection JSON → Postman Collection v2.1, ported from
//! `bruno-to-postman.js`. Scripts are translated with the reversed
//! find-and-replace table (Bruno uses an AST translator there).
use super::js::{self, at, path, truthy};
use super::translate;
use anyhow::Result;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::sync::OnceLock;

pub const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

fn is_request(item: &Value) -> bool {
    item.get("request").is_some()
        && matches!(
            at(item, "type").as_str(),
            Some("http-request" | "graphql-request")
        )
        && item.get("items").is_none_or(|i| !truthy(i))
}

fn seq(item: &Value) -> Option<f64> {
    at(item, "seq").as_f64()
}

fn locale_cmp(a: &Value, b: &Value) -> Ordering {
    match (at(a, "name").as_str(), at(b, "name").as_str()) {
        (Some(x), Some(y)) if !x.is_empty() && !y.is_empty() => x
            .to_lowercase()
            .cmp(&y.to_lowercase())
            .then_with(|| y.cmp(x)),
        _ => Ordering::Equal,
    }
}

/// Bruno's `sortByNameThenSequence` for folders.
pub fn sort_by_name_then_sequence(items: &[Value]) -> Vec<Value> {
    let valid =
        |item: &Value| seq(item).is_some_and(|s| s.is_finite() && s.fract() == 0.0 && s > 0.0);
    let mut sorted = items.to_vec();
    sorted.sort_by(locale_cmp);
    let mut slots: Vec<Vec<Value>> = sorted
        .iter()
        .filter(|i| !valid(i))
        .map(|i| vec![i.clone()])
        .collect();
    let mut with: Vec<Value> = sorted.into_iter().filter(valid).collect();
    with.sort_by(|a, b| seq(a).partial_cmp(&seq(b)).unwrap_or(Ordering::Equal));
    for item in with {
        let position = seq(&item).unwrap_or(1.0) as usize - 1;
        let same = slots
            .get(position)
            .and_then(|s| s.first())
            .is_some_and(|e| seq(e) == seq(&item));
        if same {
            slots[position].push(item);
        } else if position <= slots.len() {
            slots.insert(position, vec![item]);
        } else {
            slots.push(vec![item]);
        }
    }
    slots.into_iter().flatten().collect()
}

fn sort_for_export(items: &[Value]) -> Vec<Value> {
    let folders: Vec<Value> = items
        .iter()
        .filter(|i| at(i, "type").as_str() == Some("folder"))
        .cloned()
        .collect();
    let mut requests: Vec<Value> = items.iter().filter(|i| is_request(i)).cloned().collect();
    requests.sort_by(|a, b| {
        seq(a)
            .unwrap_or(f64::NAN)
            .partial_cmp(&seq(b).unwrap_or(f64::NAN))
            .unwrap_or(Ordering::Equal)
    });
    let mut out = sort_by_name_then_sequence(&folders);
    out.extend(requests);
    out
}

/// `transformUrl`.
pub fn transform_url(url: &str, params: &Value) -> Value {
    let url = if url.trim().is_empty() { "" } else { url };
    let parts: Vec<&str> = url.split("://").collect();
    let (protocol, rest) = match parts.len() {
        1 => ("", parts[0]),
        2 => (parts[0], parts[1].split('?').next().unwrap_or("")),
        _ => return json!({}),
    };
    // `split(/\/(.+)/)`: the first slash with something after it.
    let (host, path) = match rest
        .char_indices()
        .find(|(i, c)| *c == '/' && i + 1 < rest.len())
    {
        Some((i, _)) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    let split = |s: &str, sep: char| -> Value {
        if s.is_empty() {
            json!([])
        } else {
            json!(s.split(sep).collect::<Vec<_>>())
        }
    };
    let rows = |kind: &str| -> Value {
        Value::Array(
            js::items(params)
                .into_iter()
                .filter(|p| at(p, "type").as_str() == Some(kind))
                .map(|p| {
                    let mut m = Map::new();
                    for (to, from) in [
                        ("key", "name"),
                        ("value", "value"),
                        ("description", "description"),
                    ] {
                        if let Some(v) = p.get(from) {
                            m.insert(to.into(), v.clone());
                        }
                    }
                    Value::Object(m)
                })
                .collect(),
        )
    };
    json!({
        "raw": url,
        "protocol": protocol,
        "host": split(host, '.'),
        "path": split(path, '/'),
        "query": rows("query"),
        "variable": rows("path")
    })
}

/// `sanitizeUrl`: backslashes become `//`, then runs of slashes collapse
/// except after a colon.
pub fn sanitize_url(url: &str) -> String {
    let replaced = url.replace('\\', "//");
    let mut out = String::with_capacity(replaced.len());
    let chars: Vec<char> = replaced.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '/' {
            let mut j = i;
            while j < chars.len() && chars[j] == '/' {
                j += 1;
            }
            let run = j - i;
            let after_colon = i > 0 && chars[i - 1] == ':';
            // `(?<!:)/{2,}`: a run right after a colon keeps its first slash
            // and collapses the rest.
            out.push_str(if after_colon && run >= 2 { "//" } else { "/" });
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

struct Export {
    preserve: bool,
    translate: bool,
}

impl Export {
    fn script(&self, s: &str) -> String {
        if self.preserve || !self.translate {
            s.to_owned()
        } else {
            translate::bruno_to_postman(s)
        }
    }

    /// `generateEventSection(item)`: the first script and tests block found
    /// on the item, its folder root or its request.
    fn events_of(&self, item: &Value) -> Vec<Value> {
        let pick = |keys: [&str; 3]| {
            keys.iter()
                .map(|k| path(item, k))
                .find(|v| truthy(v))
                .cloned()
                .unwrap_or(Value::Null)
        };
        let script = pick(["script", "root.request.script", "request.script"]);
        let tests = pick(["tests", "root.request.tests", "request.tests"]);
        self.events(&script, &tests)
    }

    fn events(&self, script: &Value, tests: &Value) -> Vec<Value> {
        let mut out = vec![];
        let script_block = |k: &str| at(script, k);
        if let Some(req) = script_block("req").as_str().filter(|s| !s.is_empty()) {
            out.push(json!({
                "listen": "prerequest",
                "script": {"type": "text/javascript", "packages": {}, "requests": {},
                           "exec": self.script(req).split('\n').collect::<Vec<_>>()}
            }));
        }
        if truthy(script_block("res")) || truthy(tests) {
            let mut exec: Vec<String> = vec![];
            if let Some(res) = script_block("res").as_str().filter(|r| !r.is_empty()) {
                exec.extend(self.script(res).split('\n').map(str::to_owned));
            }
            if let Some(t) = tests.as_str().filter(|t| !t.is_empty()) {
                if !exec.is_empty() {
                    exec.push(String::new());
                }
                exec.push("// Tests".into());
                exec.extend(self.script(t).split('\n').map(str::to_owned));
            }
            if !exec.is_empty() {
                out.push(json!({
                    "listen": "test",
                    "script": {"type": "text/javascript", "packages": {}, "requests": {}, "exec": exec}
                }));
            }
        }
        out
    }
}

fn or_empty(v: &Value) -> Value {
    if truthy(v) {
        v.clone()
    } else {
        "".into()
    }
}

fn headers(list: &Value) -> Value {
    Value::Array(
        js::items(list)
            .into_iter()
            .map(|h| {
                json!({
                    "key": or_empty(at(h, "name")), "value": or_empty(at(h, "value")),
                    "description": or_empty(at(h, "description")),
                    "disabled": !truthy(at(h, "enabled")), "type": "default"
                })
            })
            .collect(),
    )
}

fn body(b: &Value) -> Value {
    if !truthy(b) || !truthy(at(b, "mode")) {
        return json!({"mode": "raw", "raw": ""});
    }
    let raw = |k: &str, lang: &str| json!({"mode": "raw", "raw": or_empty(at(b, k)), "options": {"raw": {"language": lang}}});
    match at(b, "mode").as_str().unwrap_or("") {
        "formUrlEncoded" => json!({
            "mode": "urlencoded",
            "urlencoded": js::items(at(b, "formUrlEncoded")).into_iter().map(|i| json!({
                "key": or_empty(at(i, "name")), "value": or_empty(at(i, "value")),
                "disabled": !truthy(at(i, "enabled")), "type": "default",
                "description": or_empty(at(i, "description"))
            })).collect::<Vec<_>>()
        }),
        "multipartForm" => json!({
            "mode": "formdata",
            "formdata": js::items(at(b, "multipartForm")).into_iter().map(|i| {
                let file = at(i, "type").as_str() == Some("file");
                let mut row = Map::new();
                row.insert("key".into(), or_empty(at(i, "name")));
                row.insert("disabled".into(), (!truthy(at(i, "enabled"))).into());
                row.insert("type".into(), if file { "file" } else { "text" }.into());
                row.insert("description".into(), or_empty(at(i, "description")));
                if file {
                    let v = at(i, "value");
                    let src = match v {
                        _ if !truthy(v) => Value::Null,
                        Value::Array(a) if a.is_empty() => Value::Null,
                        Value::Array(a) if a.len() == 1 => a[0].clone(),
                        other => other.clone(),
                    };
                    row.insert("src".into(), src);
                } else {
                    row.insert("value".into(), or_empty(at(i, "value")));
                }
                if truthy(at(i, "contentType")) {
                    row.insert("contentType".into(), at(i, "contentType").clone());
                }
                Value::Object(row)
            }).collect::<Vec<_>>()
        }),
        "json" => raw("json", "json"),
        "xml" => raw("xml", "xml"),
        "text" => raw("text", "text"),
        "graphql" => {
            json!({"mode": "graphql", "graphql": if truthy(at(b, "graphql")) { at(b, "graphql").clone() } else { json!({}) }})
        }
        _ => json!({"mode": "raw", "raw": ""}),
    }
}

fn kv(key: &str, value: Value) -> Value {
    json!({"key": key, "value": value, "type": "string"})
}

fn s(v: &Value) -> Value {
    js::display_string(v, "", 2).into()
}

fn auth(a: &Value, collection: bool) -> Option<Value> {
    let mode = path(a, "mode");
    Some(match mode.as_str() {
        Some("inherit") => return None,
        Some("bearer") => {
            json!({"type": "bearer", "bearer": [kv("token", s(path(a, "bearer.token")))]})
        }
        Some("basic") => json!({"type": "basic", "basic": [
            kv("password", s(path(a, "basic.password"))), kv("username", s(path(a, "basic.username")))]}),
        Some("apikey") => json!({"type": "apikey", "apikey": [
            kv("key", s(path(a, "apikey.key"))), kv("value", s(path(a, "apikey.value"))),
            kv("in", if path(a, "apikey.placement").as_str() == Some("queryparams") { "query" } else { "header" }.into())]}),
        Some("akamai-edgegrid") => {
            let e = at(a, "akamaiEdgegrid");
            let max = match at(e, "maxBodySize") {
                Value::Null => Value::from(""),
                v => v.clone(),
            };
            json!({"type": "edgegrid", "edgegrid": [
                kv("accessToken", s(at(e, "accessToken"))), kv("clientToken", s(at(e, "clientToken"))),
                kv("clientSecret", s(at(e, "clientSecret"))), kv("baseURL", s(at(e, "baseURL"))),
                kv("nonce", s(at(e, "nonce"))), kv("timestamp", s(at(e, "timestamp"))),
                kv("headersToSign", s(at(e, "headersToSign"))), kv("maxBodySize", max)]})
        }
        Some("awsv4") => {
            let e = at(a, "awsv4");
            json!({"type": "awsv4", "awsv4": [
                kv("sessionToken", s(at(e, "sessionToken"))), kv("service", s(at(e, "service"))),
                kv("region", s(at(e, "region"))), kv("secretKey", s(at(e, "secretAccessKey"))),
                kv("accessKey", s(at(e, "accessKeyId")))]})
        }
        Some("digest") => json!({"type": "digest", "digest": [
            kv("password", s(path(a, "digest.password"))), kv("username", s(path(a, "digest.username")))]}),
        Some("ntlm") => json!({"type": "ntlm", "ntlm": [
            kv("username", s(path(a, "ntlm.username"))), kv("password", s(path(a, "ntlm.password"))),
            kv("domain", s(path(a, "ntlm.domain")))]}),
        Some("oauth1") => {
            let o = match at(a, "oauth1") {
                v if truthy(v) => v.clone(),
                _ => json!({}),
            };
            let method = js::display_string(at(&o, "signatureMethod"), "HMAC-SHA1", 2);
            let private = if at(&o, "privateKeyType").as_str() == Some("file") {
                "".into()
            } else {
                s(at(&o, "privateKey"))
            };
            let mut rows = vec![
                kv("consumerKey", s(at(&o, "consumerKey"))),
                kv("consumerSecret", s(at(&o, "consumerSecret"))),
                kv("token", s(at(&o, "accessToken"))),
                kv("tokenSecret", s(at(&o, "accessTokenSecret"))),
                kv("signatureMethod", method.clone().into()),
            ];
            if method.starts_with("RSA-") {
                rows.push(kv("privateKey", private));
            }
            rows.extend([
                kv("callback", s(at(&o, "callbackUrl"))), kv("verifier", s(at(&o, "verifier"))),
                kv("timestamp", s(at(&o, "timestamp"))), kv("nonce", s(at(&o, "nonce"))),
                kv("version", js::display_string(at(&o, "version"), "1.0", 2).into()), kv("realm", s(at(&o, "realm"))),
                json!({"key": "addParamsToHeader", "value": at(&o, "placement").as_str() != Some("query"), "type": "boolean"}),
                json!({"key": "includeBodyHash", "value": if truthy(at(&o, "includeBodyHash")) { at(&o, "includeBodyHash").clone() } else { false.into() }, "type": "boolean"}),
            ]);
            json!({"type": "oauth1", "oauth1": rows})
        }
        Some("oauth2") => {
            let o = match at(a, "oauth2") {
                v if truthy(v) => v.clone(),
                _ => json!({}),
            };
            let grant = match at(&o, "grantType").as_str() {
                Some("authorization_code") if truthy(at(&o, "pkce")) => {
                    "authorization_code_with_pkce"
                }
                Some("authorization_code") => "authorization_code",
                Some("password") => "password_credentials",
                Some("implicit") => "implicit",
                _ => "client_credentials",
            };
            let mut rows: Vec<Value> = [
                kv("grant_type", grant.into()),
                kv("accessTokenUrl", s(at(&o, "accessTokenUrl"))),
                kv("refreshTokenUrl", s(at(&o, "refreshTokenUrl"))),
                kv("clientId", s(at(&o, "clientId"))),
                kv("clientSecret", s(at(&o, "clientSecret"))),
                kv("scope", s(at(&o, "scope"))),
                kv("state", s(at(&o, "state"))),
                kv("tokenName", s(at(&o, "credentialsId"))),
                kv(
                    "addTokenTo",
                    if at(&o, "tokenPlacement").as_str() == Some("url") {
                        "queryParams"
                    } else {
                        "header"
                    }
                    .into(),
                ),
                kv("headerPrefix", s(at(&o, "tokenHeaderPrefix"))),
                kv(
                    "client_authentication",
                    if at(&o, "credentialsPlacement").as_str() == Some("body") {
                        "body"
                    } else {
                        "header"
                    }
                    .into(),
                ),
                kv("authUrl", s(at(&o, "authorizationUrl"))),
                kv("redirect_uri", s(at(&o, "callbackUrl"))),
                kv("username", s(at(&o, "username"))),
                kv("password", s(at(&o, "password"))),
            ]
            .into_iter()
            .filter(|r| r["value"] != "")
            .collect();
            let map_params = |list: &Value| -> Value {
                Value::Array(
                    js::items(list)
                        .into_iter()
                        .map(|p| {
                            json!({
                                "key": s(at(p, "name")), "value": s(at(p, "value")),
                                "enabled": at(p, "enabled") != &Value::Bool(false),
                                "send_as": match at(p, "sendIn").as_str() {
                                    Some("queryparams") => "request_url",
                                    Some("body") => "request_body",
                                    _ => "request_header",
                                }
                            })
                        })
                        .collect(),
                )
            };
            let extra = at(&o, "additionalParameters");
            for (from, to) in [
                ("authorization", "authRequestParams"),
                ("token", "tokenRequestParams"),
                ("refresh", "refreshRequestParams"),
            ] {
                if at(extra, from).as_array().is_some_and(|a| !a.is_empty()) {
                    rows.push(
                        json!({"key": to, "value": map_params(at(extra, from)), "type": "any"}),
                    );
                }
            }
            json!({"type": "oauth2", "oauth2": rows})
        }
        _ => {
            if collection {
                return None;
            }
            json!({"type": "noauth"})
        }
    })
}

fn request_section(req: &Value) -> Value {
    if !truthy(req) {
        return json!({});
    }
    let mut out = Map::new();
    out.insert(
        "method".into(),
        match at(req, "method") {
            v if truthy(v) => v.clone(),
            _ => "GET".into(),
        },
    );
    out.insert("header".into(), headers(at(req, "headers")));
    if let Some(a) = auth(at(req, "auth"), false) {
        out.insert("auth".into(), a);
    }
    out.insert("description".into(), or_empty(at(req, "docs")));
    let url = at(req, "url").as_str().unwrap_or("");
    out.insert(
        "url".into(),
        transform_url(
            &sanitize_url(url),
            &match at(req, "params") {
                v if truthy(v) => v.clone(),
                _ => json!([]),
            },
        ),
    );
    if truthy(at(req, "body")) && path(req, "body.mode").as_str() != Some("none") {
        out.insert("body".into(), body(at(req, "body")));
    }
    Value::Object(out)
}

fn original_request(req: &Value) -> Value {
    if !truthy(req) {
        return json!({"method": "GET", "header": [], "url": {"raw": "", "protocol": "https", "host": [], "path": []}});
    }
    let mut out = Map::new();
    out.insert(
        "method".into(),
        match at(req, "method") {
            v if truthy(v) => v.clone(),
            _ => "GET".into(),
        },
    );
    out.insert("header".into(), headers(at(req, "headers")));
    let url = at(req, "url").as_str().unwrap_or("");
    out.insert(
        "url".into(),
        transform_url(
            &sanitize_url(url),
            &match at(req, "params") {
                v if truthy(v) => v.clone(),
                _ => json!([]),
            },
        ),
    );
    if truthy(at(req, "body")) && path(req, "body.mode").as_str() != Some("none") {
        out.insert("body".into(), body(at(req, "body")));
    }
    Value::Object(out)
}

fn response_examples(examples: &Value) -> Value {
    Value::Array(
        js::items(examples)
            .into_iter()
            .filter(|e| truthy(e))
            .map(|e| {
                let response = at(e, "response");
                let code = bruno_files::parse_int(&js::string_of(at(response, "status"))).filter(|c| *c != 0).unwrap_or(200);
                let mut out = json!({
                    "name": match at(e, "name") { v if truthy(v) => v.clone(), _ => "Example Response".into() },
                    "originalRequest": original_request(at(e, "request")),
                    "status": match at(response, "statusText") { v if truthy(v) => v.clone(), _ => "OK".into() },
                    "code": code,
                    "header": Value::Array(js::items(at(response, "headers")).into_iter().map(|h| json!({
                        "key": or_empty(at(h, "name")), "value": or_empty(at(h, "value")), "name": or_empty(at(h, "name")),
                        "description": or_empty(at(h, "description")), "type": "text"
                    })).collect()),
                    "cookie": [],
                    "body": or_empty(path(response, "body.content"))
                });
                let content_type = js::items(at(response, "headers"))
                    .into_iter()
                    .find(|h| at(h, "name").as_str().is_some_and(|n| n.to_lowercase() == "content-type"))
                    .map(|h| at(h, "value").clone());
                if let Some(ct) = content_type.and_then(|c| c.as_str().map(str::to_owned)) {
                    let language = if ct.contains("application/json") {
                        Some("json")
                    } else if ct.contains("application/xml") || ct.contains("text/xml") {
                        Some("xml")
                    } else if ct.contains("text/html") {
                        Some("html")
                    } else if ct.contains("text/plain") {
                        Some("text")
                    } else {
                        None
                    };
                    if let Some(l) = language {
                        out["_postman_previewlanguage"] = l.into();
                    }
                }
                out
            })
            .collect(),
    )
}

impl Export {
    fn items(&self, items: &Value) -> Vec<Value> {
        let Some(list) = items.as_array() else {
            return vec![];
        };
        sort_for_export(list)
            .iter()
            .filter_map(|item| {
                if at(item, "type").as_str() == Some("grpc-request") {
                    return None;
                }
                if at(item, "type").as_str() == Some("folder") {
                    let events = self.events_of(item);
                    let mut out = Map::new();
                    out.insert(
                        "name".into(),
                        match at(item, "name") {
                            v if truthy(v) => v.clone(),
                            _ => "Untitled Folder".into(),
                        },
                    );
                    if truthy(path(item, "root.docs")) {
                        out.insert("description".into(), path(item, "root.docs").clone());
                    }
                    out.insert("item".into(), Value::Array(self.items(at(item, "items"))));
                    if let Some(a) = auth(path(item, "root.request.auth"), false) {
                        out.insert("auth".into(), a);
                    }
                    if !events.is_empty() {
                        out.insert("event".into(), Value::Array(events));
                    }
                    return Some(Value::Object(out));
                }
                if !is_request(item) {
                    return None;
                }
                let req = at(item, "request");
                let events = self.events_of(req);
                let method = match at(req, "method") {
                    v if truthy(v) => js::string_of(v).to_uppercase(),
                    _ => "GET".into(),
                };
                let has_body =
                    truthy(at(req, "body")) && path(req, "body.mode").as_str() != Some("none");
                let mut behavior = Map::new();
                if has_body && matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS") {
                    behavior.insert("disableBodyPruning".into(), true.into());
                }
                let mut disabled = Map::new();
                for h in js::items(path(item, "settings.omitHeaders")) {
                    if let Some(name) = h.as_str().map(str::trim).filter(|n| !n.is_empty()) {
                        disabled.insert(name.to_lowercase(), true.into());
                    }
                }
                if !disabled.is_empty() {
                    behavior.insert("disabledSystemHeaders".into(), Value::Object(disabled));
                }
                let mut out = Map::new();
                out.insert(
                    "name".into(),
                    match at(item, "name") {
                        v if truthy(v) => v.clone(),
                        _ => "Untitled Request".into(),
                    },
                );
                if !behavior.is_empty() {
                    out.insert("protocolProfileBehavior".into(), Value::Object(behavior));
                }
                out.insert("request".into(), request_section(req));
                if !events.is_empty() {
                    out.insert("event".into(), Value::Array(events));
                }
                if at(item, "examples")
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
                {
                    out.insert("response".into(), response_examples(at(item, "examples")));
                }
                Some(Value::Object(out))
            })
            .collect()
    }
}

fn collection_vars(collection: &Value) -> Value {
    static VAR: OnceLock<Regex> = OnceLock::new();
    let re = VAR.get_or_init(|| Regex::new(r"\{\{[^{}]+\}\}").expect("regex"));
    let mut found = vec![];
    fn walk(v: &Value, re: &Regex, out: &mut Vec<Value>) {
        match v {
            Value::Array(a) => a.iter().for_each(|x| walk(x, re, out)),
            Value::Object(m) => m.values().for_each(|x| walk(x, re, out)),
            Value::String(s) => {
                for m in re.find_iter(s) {
                    let key = m.as_str().replace("{{", "").replace("}}", "");
                    out.push(json!({"key": key, "value": "", "type": "default"}));
                }
            }
            _ => {}
        }
    }
    walk(collection, re, &mut found);
    let vars = |kind: &str| -> Vec<Value> {
        js::items(path(collection, &format!("root.request.vars.{kind}")))
            .into_iter()
            .map(|v| {
                let mut m = Map::new();
                if let Some(n) = v.get("name") {
                    m.insert("key".into(), n.clone());
                }
                if let Some(x) = v.get("value") {
                    m.insert("value".into(), x.clone());
                }
                m.insert("type".into(), "default".into());
                if truthy(at(v, "description")) {
                    m.insert("description".into(), at(v, "description").clone());
                }
                if at(v, "enabled") == &Value::Bool(false) {
                    m.insert("disabled".into(), true.into());
                }
                Value::Object(m)
            })
            .collect()
    };
    let mut all = vars("req");
    all.extend(vars("res"));
    all.extend(found);
    let mut out: Vec<Value> = vec![];
    for v in all {
        if !out.iter().any(|o| o.get("key") == v.get("key")) {
            out.push(v);
        }
    }
    Value::Array(out)
}

fn strip_for_export(collection: &mut Value) {
    if let Some(m) = collection.as_object_mut() {
        m.shift_remove("uid");
        m.shift_remove("processEnvVariables");
    }
    fn items(list: &mut Value) {
        let Some(list) = list.as_array_mut() else {
            return;
        };
        for item in list {
            if let Some(m) = item.as_object_mut() {
                m.shift_remove("uid");
            }
            let kind = at(item, "type").as_str().unwrap_or("").to_owned();
            if matches!(
                kind.as_str(),
                "http-request" | "graphql-request" | "grpc-request"
            ) {
                for p in [
                    "request.headers",
                    "request.params",
                    "request.vars.req",
                    "request.vars.res",
                    "request.body.multipartForm",
                    "request.body.formUrlEncoded",
                    "request.body.file",
                ] {
                    let pointer = format!("/{}", p.replace('.', "/"));
                    if let Some(rows) = item.pointer_mut(&pointer).and_then(Value::as_array_mut) {
                        for r in rows {
                            if let Some(m) = r.as_object_mut() {
                                m.shift_remove("uid");
                            }
                        }
                    }
                }
            }
            if let Some(children) = item.get_mut("items") {
                items(children);
            }
        }
    }
    if let Some(list) = collection.get_mut("items") {
        items(list);
    }
    if let Some(envs) = collection
        .get_mut("environments")
        .and_then(Value::as_array_mut)
    {
        for env in envs {
            if let Some(m) = env.as_object_mut() {
                m.shift_remove("uid");
            }
            if let Some(vars) = env.get_mut("variables").and_then(Value::as_array_mut) {
                for v in vars {
                    if let Some(m) = v.as_object_mut() {
                        m.shift_remove("uid");
                    }
                    if truthy(at(v, "secret")) {
                        v["value"] = "".into();
                    }
                }
            }
        }
    }
}

/// `brunoToPostman` with Bruno's script translation.
#[cfg(test)]
pub fn to_postman(collection: &Value, preserve_scripts: bool) -> Result<Value> {
    to_postman_with(collection, preserve_scripts, false)
}

/// Export with the bru.* → pm.* table when `translate` is set.
pub fn to_postman_with(
    collection: &Value,
    preserve_scripts: bool,
    translate: bool,
) -> Result<Value> {
    let mut collection = collection.clone();
    strip_for_export(&mut collection);
    let export = Export {
        preserve: preserve_scripts,
        translate,
    };
    let mut info = Map::new();
    if let Some(n) = collection.get("name") {
        info.insert("name".into(), n.clone());
    }
    if let Some(d) = collection.pointer("/root/docs") {
        info.insert("description".into(), d.clone());
    }
    info.insert("schema".into(), SCHEMA.into());
    let mut out = Map::new();
    out.insert("info".into(), Value::Object(info));
    out.insert(
        "item".into(),
        Value::Array(export.items(at(&collection, "items"))),
    );
    out.insert("variable".into(), collection_vars(&collection));
    if let Some(a) = auth(path(&collection, "root.request.auth"), true) {
        out.insert("auth".into(), a);
    }
    let events = export.events_of(at(&collection, "root"));
    if !events.is_empty() {
        out.insert("event".into(), Value::Array(events));
    }
    Ok(Value::Object(out))
}
