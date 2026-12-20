//! HTTPSnippet 3.0.10 converters: shell, HTTP, JavaScript, Node.js,
//! Python, Go and C.

use super::js::{
    escape_double, escape_single, js_len, json_string, stringify_object, Code, Js, StringifyOptions,
};
use super::{headers_js, map_js, Har};

/// The shell `quote` helper.
pub fn quote(value: &str) -> String {
    let safe = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_/.@%^=:".contains(c));
    if safe {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// The shell `escape` helper.
fn escape_newlines(value: &str) -> String {
    value.replace('\r', "\\r").replace('\n', "\\n")
}

pub fn curl(mut har: Har) -> String {
    let indent = "  ";
    let mut code = Code::joined(indent, &format!(" \\\n{indent}"));
    code.push(format!("curl --request {}", har.method));
    code.push(format!("--url {}", quote(&har.full_url)));
    if har.header("accept-encoding").is_some() {
        code.push("--compressed");
    }
    if har.post.mime == "multipart/form-data" {
        if let Some(name) = har.headers.find_ci("content-type") {
            if let Some(value) = har.headers.get(&name).cloned() {
                har.headers.insert(&name, strip_boundary(&value));
            }
        }
    }
    let mut keys: Vec<&str> = har.headers.keys();
    keys.sort_unstable();
    for key in keys {
        let header = format!("{key}: {}", har.headers.get(key).map_or("", String::as_str));
        code.push(format!("--header {}", quote(&header)));
    }
    if let Some(cookie) = har.headers.get("cookie") {
        code.push(format!("--cookie {}", quote(cookie)));
    }
    match har.post.mime.as_str() {
        "multipart/form-data" => {
            for param in har.post.params.iter().flatten() {
                let post = match &param.file_name {
                    Some(file) => format!("{}=@{file}", param.name),
                    None => format!("{}={}", param.name, param.value),
                };
                code.push(format!("--form {}", quote(&post)));
            }
        }
        "application/x-www-form-urlencoded" => match &har.post.params {
            Some(params) => {
                for param in params {
                    let encoded = bruno_http::encode_component(&param.name);
                    let needs = encoded != param.name;
                    let flag = if needs { "--data-urlencode" } else { "--data" };
                    code.push(format!(
                        "{flag} {}",
                        quote(&format!("{}={}", encoded, param.value))
                    ));
                }
            }
            None => code.push(format!("--data {}", quote(har.post.text()))),
        },
        _ => {
            if har.post.has_text() {
                code.push(format!("--data {}", quote(har.post.text())));
            }
        }
    }
    code.join()
}

/// `; boundary=…` removed, up to the next `;` or the end.
fn strip_boundary(value: &str) -> String {
    let Some(start) = value.find("; boundary") else {
        return value.to_owned();
    };
    let after = &value[start + "; boundary".len()..];
    // `.+?` needs at least one character before the lookahead.
    let mut chars = after.char_indices();
    let end = match chars.next() {
        None => return value.to_owned(),
        Some((_, first)) => {
            let skip = first.len_utf8();
            after[skip..].find(';').map_or(after.len(), |n| n + skip)
        }
    };
    format!("{}{}", &value[..start], &after[end..])
}

pub fn httpie(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::joined(indent, &format!(" \\\n{indent}"));
    let mut flags: Vec<&str> = Vec::new();
    let mut keys = har.headers.keys();
    keys.sort_unstable();
    for key in keys {
        code.push(format!(
            "{key}:{}",
            quote(har.headers.get(key).map_or("", String::as_str))
        ));
    }
    let mut raw = false;
    if har.post.mime == "application/x-www-form-urlencoded" {
        if let Some(params) = har.post.params.as_ref().filter(|p| !p.is_empty()) {
            flags.push("--form");
            for param in params {
                code.push(format!("{}={}", param.name, quote(&param.value)));
            }
        }
    } else {
        raw = true;
    }
    let cli = if flags.is_empty() {
        String::new()
    } else {
        format!("{} ", flags.join(" "))
    };
    code.unshift(format!("http {cli}{} {}", har.method, quote(&har.full_url)));
    if raw && har.post.has_text() {
        code.unshift(format!("echo {} | ", quote(har.post.text())));
    }
    code.join()
}

pub fn wget(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::joined(indent, &format!(" \\\n{indent}"));
    code.push("wget --quiet");
    code.push(format!("--method {}", quote(&har.method)));
    for (key, value) in har.headers.iter() {
        code.push(format!("--header {}", quote(&format!("{key}: {value}"))));
    }
    if har.post.has_text() {
        code.push(format!(
            "--body-data {}",
            escape_newlines(&quote(har.post.text()))
        ));
    }
    code.push("--output-document");
    code.push(format!("- {}", quote(&har.full_url)));
    code.join()
}

fn capitalize_header(key: &str) -> String {
    let lower = key.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut start = true;
    for c in lower.chars() {
        if start && (c.is_ascii_alphanumeric() || c == '_') {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c == '-';
    }
    out
}

pub fn http11(har: Har) -> String {
    const CRLF: &str = "\r\n";
    let mut code = Code::joined("", CRLF);
    code.push(format!("{} {} HTTP/1.1", har.method, har.path));
    let keys = har.headers.keys();
    for key in &keys {
        code.push(format!(
            "{}: {}",
            capitalize_header(key),
            har.headers.get(key).map_or("", String::as_str)
        ));
    }
    if !keys.contains(&"host") {
        code.push(format!("Host: {}", har.host));
    }
    if har.post.has_text() && !keys.contains(&"content-length") {
        code.push(format!("Content-Length: {}", js_len(har.post.text())));
    }
    code.blank();
    format!("{}{CRLF}{}", code.join(), har.post.text())
}

fn form_append(code: &mut Code, name: &str, har: &Har) {
    for param in har.post.params.iter().flatten() {
        let value = if !param.value.is_empty() {
            param.value.clone()
        } else {
            param.file_name.clone().unwrap_or_default()
        };
        code.push(format!("{name}.append('{}', '{value}');", param.name));
    }
}

/// Remove the Content-Type header when it carries a boundary.
fn drop_boundary_header(har: &mut Har) {
    if let Some(name) = har.headers.find_ci("content-type") {
        if har
            .headers
            .get(&name)
            .is_some_and(|value| value.contains("boundary"))
        {
            har.headers.remove(&name);
        }
    }
}

fn json_or_undefined(har: &Har) -> Js {
    har.post.json.clone().unwrap_or(Js::Undefined)
}

pub fn js_xhr(mut har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    match har.post.mime.as_str() {
        "application/json" => {
            code.push(format!(
                "const data = JSON.stringify({});",
                stringify_object(&json_or_undefined(&har), &StringifyOptions::indent(indent))
            ));
            code.blank();
        }
        "multipart/form-data" if har.post.params.is_some() => {
            code.push("const data = new FormData();");
            form_append(&mut code, "data", &har);
            drop_boundary_header(&mut har);
            code.blank();
        }
        "multipart/form-data" => {}
        _ => {
            let data = if har.post.has_text() {
                format!("'{}'", har.post.text())
            } else {
                "null".into()
            };
            code.push(format!("const data = {data};"));
            code.blank();
        }
    }
    code.push("const xhr = new XMLHttpRequest();");
    code.blank();
    code.push("xhr.addEventListener('readystatechange', function () {");
    code.push_at("if (this.readyState === this.DONE) {", 1);
    code.push_at("console.log(this.responseText);", 2);
    code.push_at("}", 1);
    code.push("});");
    code.blank();
    code.push(format!("xhr.open('{}', '{}');", har.method, har.full_url));
    for (key, value) in har.headers.iter() {
        code.push(format!(
            "xhr.setRequestHeader('{key}', '{}');",
            escape_single(value)
        ));
    }
    code.blank();
    code.push("xhr.send(data);");
    code.join()
}

fn try_await(code: &mut Code, call: &[&str]) {
    code.push("try {");
    for line in call {
        code.push_at(line, 1);
    }
    code.push("} catch (error) {");
    code.push_at("console.error(error);", 1);
    code.push("}");
}

pub fn js_axios(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    code.push("import axios from 'axios';");
    code.blank();
    let mut options: Vec<(String, Js)> = vec![
        ("method".into(), Js::str(&har.method)),
        ("url".into(), Js::str(&har.url)),
    ];
    if !har.query.is_empty() {
        options.push(("params".into(), map_js(&har.query)));
    }
    if !har.headers.is_empty() {
        options.push(("headers".into(), headers_js(&har.headers)));
    }
    let mut encoded = false;
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            if let Some(params) = &har.post.params {
                code.push("const encodedParams = new URLSearchParams();");
                for param in params {
                    code.push(format!(
                        "encodedParams.set('{}', '{}');",
                        param.name, param.value
                    ));
                }
                code.blank();
                options.push(("data".into(), Js::str("encodedParams,")));
                encoded = true;
            }
        }
        "application/json" => {
            if let Some(json) = har.post.json_truthy() {
                options.push(("data".into(), json.clone()));
            }
        }
        "multipart/form-data" => {
            if har.post.params.is_some() {
                code.push("const form = new FormData();");
                form_append(&mut code, "form", &har);
                code.blank();
                options.push(("data".into(), Js::str("[form]")));
            }
        }
        _ => {
            if har.post.has_text() {
                options.push(("data".into(), Js::str(har.post.text())));
            }
        }
    }
    let text = stringify_object(&Js::Obj(options), &StringifyOptions::inline("  ", 80))
        .replacen("'[form]'", "form", 1);
    code.push(format!("const options = {text};"));
    code.blank();
    try_await(
        &mut code,
        &[
            "const { data } = await axios.request(options);",
            "console.log(data);",
        ],
    );
    let out = code.join();
    if encoded {
        out.replacen("'encodedParams,'", "encodedParams,", 1)
    } else {
        out
    }
}

pub fn js_fetch(mut har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    let mut options: Vec<(String, Js)> = vec![("method".into(), Js::str(&har.method))];
    code.push(format!("const url = '{}';", har.full_url));
    let mut form = false;
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            let body = match &har.post.params_obj {
                Some(obj) => map_js(obj),
                None => Js::str(har.post.text()),
            };
            options.push(("body".into(), body));
        }
        "application/json" => {
            let body = match &har.post.json {
                Some(json) => Js::Str(super::js::json_stringify(json, "")),
                None => Js::Undefined,
            };
            options.push(("body".into(), body));
        }
        "multipart/form-data" => {
            if har.post.params.is_some() {
                if let Some(name) = har.headers.find_ci("content-type") {
                    har.headers.remove(&name);
                }
                code.push("const form = new FormData();");
                form_append(&mut code, "form", &har);
                code.blank();
                form = true;
            }
        }
        _ => {
            if har.post.has_text() {
                options.push(("body".into(), Js::str(har.post.text())));
            }
        }
    }
    if !har.headers.is_empty() {
        options.push(("headers".into(), headers_js(&har.headers)));
    }
    let urlencoded = har.post.mime == "application/x-www-form-urlencoded";
    let transform = |key: &str, rendered: String| -> String {
        if key != "body" {
            return rendered;
        }
        if urlencoded {
            return format!("new URLSearchParams({rendered})");
        }
        if serde_json::from_str::<serde_json::Value>(&rendered).is_ok() {
            format!("JSON.stringify({rendered})")
        } else {
            rendered
        }
    };
    let opts = StringifyOptions {
        indent,
        inline_limit: Some(80),
        transform: Some(&transform),
    };
    code.push(format!(
        "const options = {};",
        stringify_object(&Js::Obj(options), &opts)
    ));
    code.blank();
    if form {
        code.push("options.body = form;");
        code.blank();
    }
    try_await(
        &mut code,
        &[
            "const response = await fetch(url, options);",
            "const data = await response.json();",
            "console.log(data);",
        ],
    );
    code.join()
}

pub fn js_jquery(mut har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    let mut settings: Vec<(String, Js)> = vec![
        ("async".into(), Js::Bool(true)),
        ("crossDomain".into(), Js::Bool(true)),
        ("url".into(), Js::str(&har.full_url)),
        ("method".into(), Js::str(&har.method)),
    ];
    let mut extra: Vec<(String, Js)> = Vec::new();
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            let data = match &har.post.params_obj {
                Some(obj) => map_js(obj),
                None => Js::str(har.post.text()),
            };
            extra.push(("data".into(), data));
        }
        "application/json" => {
            extra.push(("processData".into(), Js::Bool(false)));
            extra.push(("data".into(), Js::str(har.post.text())));
        }
        "multipart/form-data" => {
            if har.post.params.is_some() {
                code.push("const form = new FormData();");
                form_append(&mut code, "form", &har);
                extra.push(("processData".into(), Js::Bool(false)));
                extra.push(("contentType".into(), Js::Bool(false)));
                extra.push(("mimeType".into(), Js::str("multipart/form-data")));
                extra.push(("data".into(), Js::str("[form]")));
                drop_boundary_header(&mut har);
                code.blank();
            }
        }
        _ => {
            if har.post.has_text() {
                extra.push(("data".into(), Js::str(har.post.text())));
            }
        }
    }
    settings.push(("headers".into(), headers_js(&har.headers)));
    settings.extend(extra);
    let text = stringify_object(&Js::Obj(settings), &StringifyOptions::indent(indent))
        .replacen("'[form]'", "form", 1);
    code.push(format!("const settings = {text};"));
    code.blank();
    code.push("$.ajax(settings).done(function (response) {");
    code.push_at("console.log(response);", 1);
    code.push("});");
    code.join()
}

pub fn node_native(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    let options = Js::Obj(vec![
        ("method".into(), Js::str(&har.method)),
        ("hostname".into(), Js::str(&har.hostname)),
        ("port".into(), har.port.as_ref().map_or(Js::Null, Js::str)),
        ("path".into(), Js::str(&har.path)),
        ("headers".into(), headers_js(&har.headers)),
    ]);
    code.push(format!("const http = require('{}');", har.scheme));
    code.blank();
    code.push(format!(
        "const options = {};",
        stringify_object(&options, &StringifyOptions::indent(indent))
    ));
    code.blank();
    code.push("const req = http.request(options, function (res) {");
    code.push_at("const chunks = [];", 1);
    code.blank();
    code.push_at("res.on('data', function (chunk) {", 1);
    code.push_at("chunks.push(chunk);", 2);
    code.push_at("});", 1);
    code.blank();
    code.push_at("res.on('end', function () {", 1);
    code.push_at("const body = Buffer.concat(chunks);", 2);
    code.push_at("console.log(body.toString());", 2);
    code.push_at("});", 1);
    code.push("});");
    code.blank();
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            if let Some(obj) = &har.post.params_obj {
                code.unshift("const qs = require('querystring');");
                code.push(format!(
                    "req.write(qs.stringify({}));",
                    stringify_object(&map_js(obj), &StringifyOptions::inline("  ", 80))
                ));
            }
        }
        "application/json" => {
            if let Some(json) = har.post.json_truthy() {
                code.push(format!(
                    "req.write(JSON.stringify({}));",
                    stringify_object(json, &StringifyOptions::inline("  ", 80))
                ));
            }
        }
        _ => {
            if har.post.has_text() {
                code.push(format!(
                    "req.write({});",
                    stringify_object(&Js::str(har.post.text()), &StringifyOptions::indent(indent))
                ));
            }
        }
    }
    code.push("req.end();");
    code.join()
}

pub fn node_request(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    let mut include_fs = false;
    code.push("const request = require('request');");
    code.blank();
    let mut options: Vec<(String, Js)> = vec![
        ("method".into(), Js::str(&har.method)),
        ("url".into(), Js::str(&har.url)),
    ];
    if !har.query.is_empty() {
        options.push(("qs".into(), map_js(&har.query)));
    }
    if !har.headers.is_empty() {
        options.push(("headers".into(), headers_js(&har.headers)));
    }
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            let form = har.post.params_obj.as_ref().map_or(Js::Undefined, map_js);
            options.push(("form".into(), form));
        }
        "application/json" => {
            if let Some(json) = har.post.json_truthy() {
                options.push(("body".into(), json.clone()));
                options.push(("json".into(), Js::Bool(true)));
            }
        }
        "multipart/form-data" => {
            if let Some(params) = &har.post.params {
                let mut form: Vec<(String, Js)> = Vec::new();
                for param in params {
                    let entry = if param.file_name.is_none() && param.content_type.is_none() {
                        Js::str(&param.value)
                    } else if let Some(file) = &param.file_name {
                        include_fs = true;
                        Js::Obj(vec![
                            (
                                "value".into(),
                                Js::Str(format!("fs.createReadStream({file})")),
                            ),
                            (
                                "options".into(),
                                Js::Obj(vec![
                                    ("filename".into(), Js::str(file)),
                                    (
                                        "contentType".into(),
                                        param.content_type.as_ref().map_or(Js::Null, Js::str),
                                    ),
                                ]),
                            ),
                        ])
                    } else if !param.value.is_empty() {
                        Js::Obj(vec![("value".into(), Js::str(&param.value))])
                    } else {
                        Js::Obj(Vec::new())
                    };
                    match form.iter_mut().find(|(k, _)| *k == param.name) {
                        Some(slot) => slot.1 = entry,
                        None => form.push((param.name.clone(), entry)),
                    }
                }
                let ordered = super::js::js_order(form.iter().map(|(k, v)| (k.as_str(), v)))
                    .map(|(k, v)| (k.to_owned(), v.clone()))
                    .collect();
                options.push(("formData".into(), Js::Obj(ordered)));
            }
        }
        _ => {
            if har.post.has_text() {
                options.push(("body".into(), Js::str(har.post.text())));
            }
        }
    }
    if include_fs {
        code.unshift("const fs = require('fs');");
    }
    code.push(format!(
        "const options = {};",
        stringify_object(&Js::Obj(options), &StringifyOptions::inline("  ", 80))
    ));
    code.blank();
    code.push("request(options, function (error, response, body) {");
    code.push_at("if (error) throw new Error(error);", 1);
    code.blank();
    code.push_at("console.log(body);", 1);
    code.push("});");
    let out = code.join().replacen("'JAR'", "jar", 1);
    replace_read_stream(&out)
}

/// `.replace(/'fs\.createReadStream\((.*)\)'/, "fs.createReadStream('$1')")`.
fn replace_read_stream(text: &str) -> String {
    const OPEN: &str = "'fs.createReadStream(";
    let Some(start) = text.find(OPEN) else {
        return text.to_owned();
    };
    let line_end = text[start..].find('\n').map_or(text.len(), |n| start + n);
    let line = &text[start..line_end];
    // Greedy `(.*)\)'` within the line.
    let Some(close) = line.rfind(")'") else {
        return text.to_owned();
    };
    if close < OPEN.len() {
        return text.to_owned();
    }
    let inner = &line[OPEN.len()..close];
    format!(
        "{}fs.createReadStream('{inner}'){}",
        &text[..start],
        &text[start + close + 2..]
    )
}

pub fn node_unirest(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    code.push("const unirest = require('unirest');");
    code.blank();
    code.push(format!(
        "const req = unirest('{}', '{}');",
        har.method, har.url
    ));
    code.blank();
    let opts = StringifyOptions::indent(indent);
    if !har.query.is_empty() {
        code.push(format!(
            "req.query({});",
            stringify_object(&map_js(&har.query), &opts)
        ));
        code.blank();
    }
    if !har.headers.is_empty() {
        code.push(format!(
            "req.headers({});",
            stringify_object(&headers_js(&har.headers), &opts)
        ));
        code.blank();
    }
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            if let Some(obj) = &har.post.params_obj {
                code.push(format!(
                    "req.form({});",
                    stringify_object(&map_js(obj), &opts)
                ));
                code.blank();
            }
        }
        "application/json" => {
            if let Some(json) = har.post.json_truthy() {
                code.push("req.type('json');");
                code.push(format!("req.send({});", stringify_object(json, &opts)));
                code.blank();
            }
        }
        "multipart/form-data" => {
            if let Some(params) = &har.post.params {
                let mut parts = Vec::new();
                for param in params {
                    if !param.value.is_empty() {
                        let mut part = vec![("body".to_owned(), Js::str(&param.value))];
                        if let Some(content_type) = &param.content_type {
                            part.push(("content-type".into(), Js::str(content_type)));
                        }
                        parts.push(Js::Obj(part));
                    }
                }
                code.push(format!(
                    "req.multipart({});",
                    stringify_object(&Js::Arr(parts), &opts)
                ));
                code.blank();
            }
        }
        _ => {
            if har.post.has_text() {
                code.push(format!(
                    "req.send({});",
                    stringify_object(&Js::str(har.post.text()), &opts)
                ));
                code.blank();
            }
        }
    }
    code.push("req.end(function (res) {");
    code.push_at("if (res.error) throw new Error(res.error);", 1);
    code.blank();
    code.push_at("console.log(res.body);", 1);
    code.push("});");
    code.join()
}

pub fn node_axios(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    code.push("const axios = require('axios').default;");
    let mut options: Vec<(String, Js)> = vec![
        ("method".into(), Js::str(&har.method)),
        ("url".into(), Js::str(&har.url)),
    ];
    if !har.query.is_empty() {
        options.push(("params".into(), map_js(&har.query)));
    }
    if !har.headers.is_empty() {
        options.push(("headers".into(), headers_js(&har.headers)));
    }
    let mut encoded = false;
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            if let Some(params) = &har.post.params {
                code.push("const { URLSearchParams } = require('url');");
                code.blank();
                code.push("const encodedParams = new URLSearchParams();");
                for param in params {
                    code.push(format!(
                        "encodedParams.set('{}', '{}');",
                        param.name, param.value
                    ));
                }
                code.blank();
                options.push(("data".into(), Js::str("encodedParams,")));
                encoded = true;
            }
        }
        "application/json" => {
            code.blank();
            if let Some(json) = har.post.json_truthy() {
                options.push(("data".into(), json.clone()));
            }
        }
        _ => {
            code.blank();
            if har.post.has_text() {
                options.push(("data".into(), Js::str(har.post.text())));
            }
        }
    }
    let text = stringify_object(&Js::Obj(options), &StringifyOptions::inline("  ", 80));
    code.push(format!("const options = {text};"));
    code.blank();
    try_await(
        &mut code,
        &[
            "const { data } = await axios.request(options);",
            "console.log(data);",
        ],
    );
    let out = code.join();
    if encoded {
        out.replacen("'encodedParams,'", "encodedParams,", 1)
    } else {
        out
    }
}

pub fn node_fetch(mut har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    let mut include_fs = false;
    code.push("const fetch = require('node-fetch');");
    let mut options: Vec<(String, Js)> = vec![("method".into(), Js::str(&har.method))];
    let had_headers = !har.headers.is_empty();
    let mut body: Option<Js> = None;
    let mut form = false;
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            code.unshift("const { URLSearchParams } = require('url');");
            code.push("const encodedParams = new URLSearchParams();");
            for param in har.post.params.iter().flatten() {
                code.push(format!(
                    "encodedParams.set('{}', '{}');",
                    param.name, param.value
                ));
            }
            body = Some(Js::str("encodedParams"));
        }
        "application/json" => {
            if let Some(json) = har.post.json_truthy() {
                body = Some(Js::Str(super::js::json_stringify(json, "")));
            }
        }
        "multipart/form-data" => {
            if let Some(params) = har.post.params.clone() {
                if let Some(name) = har.headers.find_ci("content-type") {
                    har.headers.remove(&name);
                }
                code.unshift("const FormData = require('form-data');");
                code.push("const formData = new FormData();");
                form = true;
                for param in &params {
                    if param.file_name.is_none() && param.content_type.is_none() {
                        code.push(format!(
                            "formData.append('{}', '{}');",
                            param.name, param.value
                        ));
                        continue;
                    }
                    if let Some(file) = &param.file_name {
                        include_fs = true;
                        code.push(format!(
                            "formData.append('{}', fs.createReadStream('{file}'));",
                            param.name
                        ));
                    }
                }
            }
        }
        _ => {
            if har.post.has_text() {
                body = Some(Js::str(har.post.text()));
            }
        }
    }
    if had_headers {
        options.push(("headers".into(), headers_js(&har.headers)));
    }
    if let Some(body) = body {
        options.push(("body".into(), body));
    }
    code.blank();
    code.push(format!("const url = '{}';", har.full_url));
    code.push(format!(
        "const options = {};",
        stringify_object(&Js::Obj(options), &StringifyOptions::inline("  ", 80))
    ));
    if include_fs {
        code.unshift("const fs = require('fs');");
    }
    if form {
        code.push("options.body = formData;");
    }
    code.blank();
    try_await(
        &mut code,
        &[
            "const response = await fetch(url, options);",
            "const data = await response.json();",
            "console.log(data);",
        ],
    );
    code.join().replacen("'encodedParams'", "encodedParams", 1)
}

pub fn python3(har: Har) -> String {
    let mut code = Code::new("");
    code.push("import http.client");
    code.blank();
    if har.scheme == "https" {
        code.push(format!(
            "conn = http.client.HTTPSConnection(\"{}\")",
            har.host
        ));
    } else {
        code.push(format!(
            "conn = http.client.HTTPConnection(\"{}\")",
            har.host
        ));
    }
    code.blank();
    let payload = har.post.text.as_deref().map(json_string);
    if let Some(payload) = &payload {
        code.push(format!("payload = {payload}"));
        code.blank();
    }
    let count = har.headers.len();
    if count == 1 {
        for (key, value) in har.headers.iter() {
            code.push(format!(
                "headers = {{ '{key}': \"{}\" }}",
                escape_double(value)
            ));
            code.blank();
        }
    } else if count > 1 {
        code.push("headers = {");
        for (i, (key, value)) in har.headers.iter().enumerate() {
            let comma = if i + 1 != count { "," } else { "" };
            code.push(format!("    '{key}': \"{}\"{comma}", escape_double(value)));
        }
        code.push("}");
        code.blank();
    }
    let (method, path) = (&har.method, &har.path);
    code.push(match (payload.is_some(), count > 0) {
        (true, true) => format!("conn.request(\"{method}\", \"{path}\", payload, headers)"),
        (true, false) => format!("conn.request(\"{method}\", \"{path}\", payload)"),
        (false, true) => format!("conn.request(\"{method}\", \"{path}\", headers=headers)"),
        (false, false) => format!("conn.request(\"{method}\", \"{path}\")"),
    });
    code.blank();
    code.push("res = conn.getresponse()");
    code.push("data = res.read()");
    code.blank();
    code.push("print(data.decode(\"utf-8\"))");
    code.join()
}

/// Python's `literalRepresentation`.
fn py_literal(value: &Js, indent: &str, level: usize) -> String {
    let level = level + 1;
    let concat = |values: Vec<String>, pretty: bool, open: &str, close: &str| {
        let current = indent.repeat(level);
        let closing = indent.repeat(level - 1);
        if pretty {
            format!(
                "{open}\n{current}{}\n{closing}{close}",
                values.join(&format!(",\n{current}"))
            )
        } else {
            format!("{open}{}{close}", values.join(", "))
        }
    };
    match value {
        Js::Num(n) => n.clone(),
        Js::Arr(items) => {
            let mut pretty = false;
            let values = items
                .iter()
                .map(|item| {
                    if let Js::Obj(entries) = item {
                        pretty = entries.len() > 1;
                    }
                    py_literal(item, indent, level)
                })
                .collect();
            concat(values, pretty, "[", "]")
        }
        Js::Obj(entries) => {
            let values: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("\"{k}\": {}", py_literal(v, indent, level)))
                .collect();
            let pretty = values.len() > 1;
            concat(values, pretty, "{", "}")
        }
        Js::Null => "None".into(),
        Js::Bool(b) => if *b { "True" } else { "False" }.into(),
        Js::Undefined => String::new(),
        Js::Str(s) => format!("\"{}\"", s.replace('"', "\\\"")),
    }
}

pub fn python_requests(mut har: Har) -> String {
    const BUILT_IN: [&str; 7] = ["HEAD", "GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
    let indent = "    ";
    let mut code = Code::new(indent);
    code.push("import requests");
    code.blank();
    code.push(format!("url = \"{}\"", har.url));
    code.blank();
    let mut qs = false;
    if !har.query.is_empty() {
        code.push(format!(
            "querystring = {}",
            super::js::json_stringify(&map_js(&har.query), "")
        ));
        code.blank();
        qs = true;
    }
    let mut has_files = false;
    let mut has_payload = false;
    let mut json_payload = false;
    match har.post.mime.as_str() {
        "application/json" => {
            if let Some(json) = har.post.json_truthy() {
                code.push(format!("payload = {}", py_literal(json, indent, 0)));
                json_payload = true;
                has_payload = true;
            }
        }
        "multipart/form-data" => {
            if let Some(params) = har.post.params.clone() {
                let mut files: Vec<(String, Js)> = Vec::new();
                let mut payload: Vec<(String, Js)> = Vec::new();
                let set = |list: &mut Vec<(String, Js)>, key: &str, value: Js| match list
                    .iter_mut()
                    .find(|(k, _)| k == key)
                {
                    Some(slot) => slot.1 = value,
                    None => list.push((key.to_owned(), value)),
                };
                for param in &params {
                    match &param.file_name {
                        Some(file) => {
                            set(
                                &mut files,
                                &param.name,
                                Js::Str(format!("open('{file}', 'rb')")),
                            );
                            has_files = true;
                        }
                        None => {
                            set(&mut payload, &param.name, Js::str(&param.value));
                            has_payload = true;
                        }
                    }
                }
                if has_files {
                    code.push(format!(
                        "files = {}",
                        py_literal(&Js::Obj(files), indent, 0)
                    ));
                    if has_payload {
                        code.push(format!(
                            "payload = {}",
                            py_literal(&Js::Obj(payload), indent, 0)
                        ));
                    }
                    if let Some(name) = har.headers.find_ci("content-type") {
                        har.headers.remove(&name);
                    }
                } else if let Some(text) = &har.post.text {
                    code.push(format!("payload = {}", json_string(text)));
                    has_payload = true;
                }
            }
        }
        _ => {
            if har.post.mime == "application/x-www-form-urlencoded" {
                if let Some(obj) = &har.post.params_obj {
                    code.push(format!("payload = {}", py_literal(&map_js(obj), indent, 0)));
                    has_payload = true;
                }
            } else if let Some(text) = &har.post.text {
                code.push(format!("payload = {}", json_string(text)));
                has_payload = true;
            }
        }
    }
    let count = har.headers.len();
    if count == 0 && (has_payload || has_files) {
        code.blank();
    } else if count == 1 {
        for (key, value) in har.headers.iter() {
            code.push(format!(
                "headers = {{\"{key}\": \"{}\"}}",
                escape_double(value)
            ));
            code.blank();
        }
    } else if count > 1 {
        code.push("headers = {");
        for (i, (key, value)) in har.headers.iter().enumerate() {
            let comma = if i + 1 != count { "," } else { "" };
            code.push_at(format!("\"{key}\": \"{}\"{comma}", escape_double(value)), 1);
        }
        code.push("}");
        code.blank();
    }
    let mut request = if BUILT_IN.contains(&har.method.as_str()) {
        format!("response = requests.{}(url", har.method.to_lowercase())
    } else {
        format!("response = requests.request(\"{}\", url", har.method)
    };
    if has_payload {
        request.push_str(if json_payload {
            ", json=payload"
        } else {
            ", data=payload"
        });
    }
    if has_files {
        request.push_str(", files=files");
    }
    if count > 0 {
        request.push_str(", headers=headers");
    }
    if qs {
        request.push_str(", params=querystring");
    }
    request.push(')');
    code.push(request);
    code.blank();
    code.push("print(response.json())");
    code.join()
}

pub fn go(har: Har) -> String {
    let mut code = Code::new("\t");
    code.push("package main");
    code.blank();
    code.push("import (");
    code.push_at("\"fmt\"", 1);
    if har.post.has_text() {
        code.push_at("\"strings\"", 1);
    }
    code.push_at("\"net/http\"", 1);
    code.push_at("\"io\"", 1);
    code.push(")");
    code.blank();
    code.push("func main() {");
    code.blank();
    code.push_at(format!("url := \"{}\"", har.full_url), 1);
    code.blank();
    if har.post.has_text() {
        code.push_at(
            format!(
                "payload := strings.NewReader({})",
                json_string(har.post.text())
            ),
            1,
        );
        code.blank();
        code.push_at(
            format!(
                "req, _ := http.NewRequest(\"{}\", url, payload)",
                har.method
            ),
            1,
        );
    } else {
        code.push_at(
            format!("req, _ := http.NewRequest(\"{}\", url, nil)", har.method),
            1,
        );
    }
    code.blank();
    if !har.headers.is_empty() {
        for (key, value) in har.headers.iter() {
            code.push_at(
                format!("req.Header.Add(\"{key}\", \"{}\")", escape_double(value)),
                1,
            );
        }
        code.blank();
    }
    code.push_at("res, _ := http.DefaultClient.Do(req)", 1);
    code.blank();
    code.push_at("defer res.Body.Close()", 1);
    code.push_at("body, _ := io.ReadAll(res.Body)", 1);
    code.blank();
    code.push_at("fmt.Println(res)", 1);
    code.push_at("fmt.Println(string(body))", 1);
    code.blank();
    code.push("}");
    code.join()
}

pub fn libcurl(har: Har) -> String {
    let mut code = Code::new("");
    code.push("CURL *hnd = curl_easy_init();");
    code.blank();
    code.push(format!(
        "curl_easy_setopt(hnd, CURLOPT_CUSTOMREQUEST, \"{}\");",
        har.method.to_uppercase()
    ));
    code.push(format!(
        "curl_easy_setopt(hnd, CURLOPT_URL, \"{}\");",
        har.full_url
    ));
    if !har.headers.is_empty() {
        code.blank();
        code.push("struct curl_slist *headers = NULL;");
        for (key, value) in har.headers.iter() {
            code.push(format!(
                "headers = curl_slist_append(headers, \"{key}: {}\");",
                escape_double(value)
            ));
        }
        code.push("curl_easy_setopt(hnd, CURLOPT_HTTPHEADER, headers);");
    }
    if let Some(cookie) = har.headers.get("cookie") {
        code.blank();
        code.push(format!(
            "curl_easy_setopt(hnd, CURLOPT_COOKIE, \"{cookie}\");"
        ));
    }
    if har.post.has_text() {
        code.blank();
        code.push(format!(
            "curl_easy_setopt(hnd, CURLOPT_POSTFIELDS, {});",
            json_string(har.post.text())
        ));
    }
    code.blank();
    code.push("CURLcode ret = curl_easy_perform(hnd);");
    code.join()
}
