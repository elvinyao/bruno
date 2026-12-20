//! HTTPSnippet 3.0.10 converters: Java, Kotlin, C#, PHP, PowerShell, Ruby,
//! Swift, Objective-C, OCaml, R, Clojure and Crystal.

use super::js::{escape_double, escape_single, escape_string, json_string, Code, Js, JsMap};
use super::{map_js, Har};

fn upper(method: &str) -> String {
    method.to_uppercase()
}

pub fn okhttp(har: Har, kotlin: bool) -> String {
    const METHODS: [&str; 6] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD"];
    const WITH_BODY: [&str; 4] = ["POST", "PUT", "DELETE", "PATCH"];
    let indent = "  ";
    let mut code = Code::new(indent);
    let end = if kotlin { "" } else { ";" };
    if kotlin {
        code.push("val client = OkHttpClient()");
    } else {
        code.push("OkHttpClient client = new OkHttpClient();");
    }
    code.blank();
    let has_body = har.post.has_text();
    if has_body {
        let mime = match &har.post.boundary {
            Some(boundary) => format!("{}; boundary={boundary}", har.post.mime),
            None => har.post.mime.clone(),
        };
        if kotlin {
            code.push(format!("val mediaType = MediaType.parse(\"{mime}\")"));
            code.push(format!(
                "val body = RequestBody.create(mediaType, {})",
                json_string(har.post.text())
            ));
        } else {
            code.push(format!(
                "MediaType mediaType = MediaType.parse(\"{mime}\");"
            ));
            code.push(format!(
                "RequestBody body = RequestBody.create(mediaType, {});",
                json_string(har.post.text())
            ));
        }
    }
    if kotlin {
        code.push("val request = Request.Builder()");
    } else {
        code.push("Request request = new Request.Builder()");
    }
    code.push_at(format!(".url(\"{}\")", har.full_url), 1);
    let method = upper(&har.method);
    let body = if has_body { "body" } else { "null" };
    if !METHODS.contains(&method.as_str()) {
        code.push_at(format!(".method(\"{method}\", {body})"), 1);
    } else if WITH_BODY.contains(&method.as_str()) {
        code.push_at(format!(".{}({body})", method.to_lowercase()), 1);
    } else {
        code.push_at(format!(".{}()", method.to_lowercase()), 1);
    }
    for (key, value) in har.headers.iter() {
        code.push_at(
            format!(".addHeader(\"{key}\", \"{}\")", escape_double(value)),
            1,
        );
    }
    code.push_at(format!(".build(){end}"), 1);
    code.blank();
    if kotlin {
        code.push("val response = client.newCall(request).execute()");
    } else {
        code.push("Response response = client.newCall(request).execute();");
    }
    code.join()
}

pub fn java_unirest(har: Har) -> String {
    const METHODS: [&str; 7] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];
    let mut code = Code::new("  ");
    let method = upper(&har.method);
    if METHODS.contains(&method.as_str()) {
        code.push(format!(
            "HttpResponse<String> response = Unirest.{}(\"{}\")",
            method.to_lowercase(),
            har.full_url
        ));
    } else {
        code.push(format!(
            "HttpResponse<String> response = Unirest.customMethod(\"{method}\",\"{}\")",
            har.full_url
        ));
    }
    for (key, value) in har.headers.iter() {
        code.push_at(
            format!(".header(\"{key}\", \"{}\")", escape_double(value)),
            1,
        );
    }
    if har.post.has_text() {
        code.push_at(format!(".body({})", json_string(har.post.text())), 1);
    }
    code.push_at(".asString();", 1);
    code.join()
}

pub fn java_nethttp(har: Har) -> String {
    let mut code = Code::new("  ");
    code.push("HttpRequest request = HttpRequest.newBuilder()");
    code.push_at(format!(".uri(URI.create(\"{}\"))", har.full_url), 2);
    for (key, value) in har.headers.iter() {
        code.push_at(
            format!(".header(\"{key}\", \"{}\")", escape_double(value)),
            2,
        );
    }
    let method = upper(&har.method);
    if har.post.has_text() {
        code.push_at(
            format!(
                ".method(\"{method}\", HttpRequest.BodyPublishers.ofString({}))",
                json_string(har.post.text())
            ),
            2,
        );
    } else {
        code.push_at(
            format!(".method(\"{method}\", HttpRequest.BodyPublishers.noBody())"),
            2,
        );
    }
    code.push_at(".build();", 2);
    code.push("HttpResponse<String> response = HttpClient.newHttpClient().send(request, HttpResponse.BodyHandlers.ofString());");
    code.push("System.out.println(response.body());");
    code.join()
}

pub fn java_asynchttp(har: Har) -> String {
    let mut code = Code::new("  ");
    code.push("AsyncHttpClient client = new DefaultAsyncHttpClient();");
    code.push(format!(
        "client.prepare(\"{}\", \"{}\")",
        upper(&har.method),
        har.full_url
    ));
    for (key, value) in har.headers.iter() {
        code.push_at(
            format!(".setHeader(\"{key}\", \"{}\")", escape_double(value)),
            1,
        );
    }
    if har.post.has_text() {
        code.push_at(format!(".setBody({})", json_string(har.post.text())), 1);
    }
    code.push_at(".execute()", 1);
    code.push_at(".toCompletableFuture()", 1);
    code.push_at(".thenAccept(System.out::println)", 1);
    code.push_at(".join();", 1);
    code.blank();
    code.push("client.close();");
    code.join()
}

fn decompression(har: &Har) -> Vec<&'static str> {
    let Some(value) = har.header("accept-encoding") else {
        return Vec::new();
    };
    value
        .split(',')
        .filter_map(|encoding| {
            let token = encoding
                .trim_start()
                .split([';', ' ', '\t'])
                .next()
                .unwrap_or_default();
            match token {
                "gzip" => Some("DecompressionMethods.GZip"),
                "deflate" => Some("DecompressionMethods.Deflate"),
                _ => None,
            }
        })
        .collect()
}

pub fn csharp_httpclient(har: Har) -> String {
    const METHODS: [&str; 7] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];
    let mut code = Code::new("    ");
    code.push("using System.Net.Http.Headers;");
    let cookies = har.headers.get("cookie").is_some_and(|c| !c.is_empty());
    let methods = decompression(&har);
    let mut handler = "";
    if cookies || !methods.is_empty() {
        handler = "clientHandler";
        code.push("var clientHandler = new HttpClientHandler");
        code.push("{");
        if cookies {
            code.push_at("UseCookies = false,", 1);
        }
        if !methods.is_empty() {
            code.push_at(
                format!("AutomaticDecompression = {},", methods.join(" | ")),
                1,
            );
        }
        code.push("};");
    }
    code.push(format!("var client = new HttpClient({handler});"));
    code.push("var request = new HttpRequestMessage");
    code.push("{");
    let method = upper(&har.method);
    let method = if METHODS.contains(&method.as_str()) {
        let mut chars = method.chars();
        let first = chars.next().map(String::from).unwrap_or_default();
        format!("HttpMethod.{first}{}", chars.as_str().to_lowercase())
    } else {
        format!("new HttpMethod(\"{method}\")")
    };
    code.push_at(format!("Method = {method},"), 1);
    code.push_at(format!("RequestUri = new Uri(\"{}\"),", har.full_url), 1);
    let headers: Vec<(&str, &String)> = har
        .headers
        .iter()
        .filter(|(key, _)| {
            !matches!(
                key.to_lowercase().as_str(),
                "content-type" | "content-length" | "accept-encoding"
            )
        })
        .collect();
    if !headers.is_empty() {
        code.push_at("Headers =", 1);
        code.push_at("{", 1);
        for (key, value) in headers {
            code.push_at(format!("{{ \"{key}\", \"{}\" }},", escape_double(value)), 2);
        }
        code.push_at("},", 1);
    }
    if har.post.has_text() {
        match har.post.mime.as_str() {
            "application/x-www-form-urlencoded" => {
                code.push_at(
                    "Content = new FormUrlEncodedContent(new Dictionary<string, string>",
                    1,
                );
                code.push_at("{", 1);
                for param in har.post.params.iter().flatten() {
                    code.push_at(format!("{{ \"{}\", \"{}\" }},", param.name, param.value), 2);
                }
                code.push_at("}),", 1);
            }
            "multipart/form-data" => {
                code.push_at("Content = new MultipartFormDataContent", 1);
                code.push_at("{", 1);
                for param in har.post.params.iter().flatten() {
                    code.push_at(
                        format!("new StringContent({})", json_string(&param.value)),
                        2,
                    );
                    code.push_at("{", 2);
                    code.push_at("Headers =", 3);
                    code.push_at("{", 3);
                    code.push_at(
                        "ContentDisposition = new ContentDispositionHeaderValue(\"form-data\")",
                        4,
                    );
                    code.push_at("{", 4);
                    code.push_at(format!("Name = \"{}\",", param.name), 5);
                    if let Some(file) = &param.file_name {
                        code.push_at(format!("FileName = \"{file}\","), 5);
                    }
                    code.push_at("}", 4);
                    code.push_at("}", 3);
                    code.push_at("},", 2);
                }
                code.push_at("},", 1);
            }
            mime => {
                code.push_at(
                    format!(
                        "Content = new StringContent({})",
                        json_string(har.post.text())
                    ),
                    1,
                );
                code.push_at("{", 1);
                code.push_at("Headers =", 2);
                code.push_at("{", 2);
                code.push_at(
                    format!("ContentType = new MediaTypeHeaderValue(\"{mime}\")"),
                    3,
                );
                code.push_at("}", 2);
                code.push_at("}", 1);
            }
        }
    }
    code.push("};");
    code.push("using (var response = await client.SendAsync(request))");
    code.push("{");
    code.push_at("response.EnsureSuccessStatusCode();", 1);
    code.push_at("var body = await response.Content.ReadAsStringAsync();", 1);
    code.push_at("Console.WriteLine(body);", 1);
    code.push("}");
    code.join()
}

pub fn csharp_restsharp(har: Har) -> String {
    const METHODS: [&str; 7] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];
    let method = upper(&har.method);
    if !METHODS.contains(&method.as_str()) {
        return "Method not supported".into();
    }
    let mut code = Code::new("");
    code.push(format!(
        "var client = new RestClient(\"{}\");",
        har.full_url
    ));
    code.push(format!("var request = new RestRequest(Method.{method});"));
    for (key, value) in har.headers.iter() {
        code.push(format!(
            "request.AddHeader(\"{key}\", \"{}\");",
            escape_double(value)
        ));
    }
    if har.post.has_text() {
        let header = har.header("content-type").unwrap_or("undefined");
        code.push(format!(
            "request.AddParameter(\"{header}\", {}, ParameterType.RequestBody);",
            json_string(har.post.text())
        ));
    }
    code.push("IRestResponse response = client.Execute(request);");
    code.join()
}

/// PHP's `convertType`.
fn php_value(value: &Js, indent: &str, last: &str) -> String {
    match value {
        Js::Bool(b) => b.to_string(),
        Js::Null | Js::Undefined => "null".into(),
        Js::Str(s) => format!("'{}'", escape_string(s, '\'', '\\', false)),
        Js::Num(n) => n.clone(),
        Js::Arr(items) => {
            let deeper = format!("{indent}{indent}");
            let contents: Vec<String> = items
                .iter()
                .map(|item| php_value(item, &deeper, indent))
                .collect();
            format!(
                "[\n{indent}{}\n{last}]",
                contents.join(&format!(",\n{indent}"))
            )
        }
        Js::Obj(entries) => {
            let deeper = format!("{indent}{indent}");
            let contents: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    format!(
                        "{} => {}",
                        php_value(&Js::str(k), indent, ""),
                        php_value(v, &deeper, indent)
                    )
                })
                .collect();
            format!(
                "[\n{indent}{}\n{last}]",
                contents.join(&format!(",\n{indent}"))
            )
        }
    }
}

fn header_obj(headers: &JsMap<String>) -> Js {
    super::headers_js(headers)
}

pub fn php_curl(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    code.push("<?php");
    code.blank();
    code.push("$curl = curl_init();");
    code.blank();
    let mut options: Vec<(&str, String)> = Vec::new();
    if let Some(port) = &har.port {
        options.push(("CURLOPT_PORT", json_string(port)));
    }
    options.push(("CURLOPT_URL", json_string(&har.full_url)));
    options.push(("CURLOPT_RETURNTRANSFER", "true".into()));
    options.push(("CURLOPT_ENCODING", "\"\"".into()));
    options.push(("CURLOPT_MAXREDIRS", "10".into()));
    options.push(("CURLOPT_TIMEOUT", "30".into()));
    options.push(("CURLOPT_HTTP_VERSION", "CURL_HTTP_VERSION_1_1".into()));
    options.push(("CURLOPT_CUSTOMREQUEST", json_string(&har.method)));
    if let Some(json) = har.post.json.as_ref() {
        options.push((
            "CURLOPT_POSTFIELDS",
            format!(
                "json_encode({})",
                php_value(json, &indent.repeat(2), indent)
            ),
        ));
    } else if let Some(text) = &har.post.text {
        options.push(("CURLOPT_POSTFIELDS", json_string(text)));
    }
    code.push("curl_setopt_array($curl, [");
    let mut opts = Code::joined(indent, &format!("\n{indent}"));
    for (name, value) in options {
        opts.push(format!("{name} => {value},"));
    }
    let mut keys = har.headers.keys();
    keys.sort_unstable();
    let headers: Vec<String> = keys
        .iter()
        .map(|key| {
            format!(
                "\"{key}: {}\"",
                escape_double(har.headers.get(key).map_or("", String::as_str))
            )
        })
        .collect();
    if !headers.is_empty() {
        opts.push("CURLOPT_HTTPHEADER => [");
        opts.push_at(headers.join(&format!(",\n{indent}{indent}")), 1);
        opts.push("],");
    }
    code.push_at(opts.join(), 1);
    code.push("]);");
    code.blank();
    code.push("$response = curl_exec($curl);");
    code.push("$err = curl_error($curl);");
    code.blank();
    code.push("curl_close($curl);");
    code.blank();
    code.push("if ($err) {");
    code.push_at("echo \"cURL Error #:\" . $err;", 1);
    code.push("} else {");
    code.push_at("echo $response;", 1);
    code.push("}");
    code.join()
}

pub fn php_guzzle(mut har: Har) -> String {
    let indent = "  ";
    let deeper = format!("{indent}{indent}");
    let mut code = Code::new(indent);
    let mut request = Code::new(indent);
    code.push("<?php");
    code.blank();
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            let obj = har.post.params_obj.as_ref().map_or(Js::Undefined, map_js);
            request.push_at(
                format!("'form_params' => {},", php_value(&obj, &deeper, indent)),
                1,
            );
        }
        "multipart/form-data" => {
            let mut fields = Vec::new();
            for param in har.post.params.iter().flatten() {
                if let Some(file) = &param.file_name {
                    let mut field = vec![
                        ("name".to_owned(), Js::str(&param.name)),
                        ("filename".into(), Js::str(file)),
                        ("contents".into(), Js::str(&param.value)),
                    ];
                    if let Some(content_type) = &param.content_type {
                        field.push((
                            "headers".into(),
                            Js::Obj(vec![("Content-Type".into(), Js::str(content_type))]),
                        ));
                    }
                    fields.push(Js::Obj(field));
                } else if !param.value.is_empty() {
                    fields.push(Js::Obj(vec![
                        ("name".into(), Js::str(&param.name)),
                        ("contents".into(), Js::str(&param.value)),
                    ]));
                }
            }
            if !fields.is_empty() {
                request.push_at(
                    format!(
                        "'multipart' => {}",
                        php_value(&Js::Arr(fields), &deeper, indent)
                    ),
                    1,
                );
                // `indexOf('boundary')` is truthy unless it is at index 0.
                if let Some(name) = har.headers.find_ci("content-type") {
                    if har
                        .headers
                        .get(&name)
                        .is_some_and(|v| v.find("boundary") != Some(0))
                    {
                        har.headers.remove(&name);
                    }
                }
            }
        }
        _ => {
            if har.post.has_text() {
                request.push_at(
                    format!(
                        "'body' => {},",
                        php_value(&Js::str(har.post.text()), "", "")
                    ),
                    1,
                );
            }
        }
    }
    let mut keys = har.headers.keys();
    keys.sort_unstable();
    let headers: Vec<String> = keys
        .iter()
        .map(|key| {
            format!(
                "{deeper}'{key}' => '{}',",
                escape_single(har.headers.get(key).map_or("", String::as_str))
            )
        })
        .collect();
    if !headers.is_empty() {
        request.push_at("'headers' => [", 1);
        request.push(headers.join("\n"));
        request.push_at("],", 1);
    }
    code.push("$client = new \\GuzzleHttp\\Client();");
    code.blank();
    if !request.is_empty() {
        code.push(format!(
            "$response = $client->request('{}', '{}', [",
            har.method, har.full_url
        ));
        code.push(request.join());
        code.push("]);");
    } else {
        code.push(format!(
            "$response = $client->request('{}', '{}');",
            har.method, har.full_url
        ));
    }
    code.blank();
    code.push("echo $response->getBody();");
    code.join()
}

const PHP_HTTP1_METHODS: [&str; 28] = [
    "OPTIONS",
    "GET",
    "HEAD",
    "POST",
    "PUT",
    "DELETE",
    "TRACE",
    "CONNECT",
    "PROPFIND",
    "PROPPATCH",
    "MKCOL",
    "COPY",
    "MOVE",
    "LOCK",
    "UNLOCK",
    "VERSION_CONTROL",
    "REPORT",
    "CHECKOUT",
    "CHECKIN",
    "UNCHECKOUT",
    "MKWORKSPACE",
    "UPDATE",
    "LABEL",
    "MERGE",
    "BASELINE_CONTROL",
    "MKACTIVITY",
    "ACL",
    "SEARCH",
];

pub fn php_http1(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    code.push("<?php");
    code.blank();
    let method = upper(&har.method);
    let supported = PHP_HTTP1_METHODS.contains(&method.as_str());
    if !supported {
        code.push(format!("HttpRequest::methodRegister('{}');", har.method));
    }
    code.push("$request = new HttpRequest();");
    code.push(format!(
        "$request->setUrl({});",
        php_value(&Js::str(&har.url), "", "")
    ));
    if supported {
        code.push(format!("$request->setMethod(HTTP_METH_{method});"));
    } else {
        code.push(format!(
            "$request->setMethod(HttpRequest::HTTP_METH_{method});"
        ));
    }
    code.blank();
    if !har.query.is_empty() {
        code.push(format!(
            "$request->setQueryData({});",
            php_value(&map_js(&har.query), indent, "")
        ));
        code.blank();
    }
    if !har.headers.is_empty() {
        code.push(format!(
            "$request->setHeaders({});",
            php_value(&header_obj(&har.headers), indent, "")
        ));
        code.blank();
    }
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            let obj = har.post.params_obj.as_ref().map_or(Js::Undefined, map_js);
            code.push(format!(
                "$request->setContentType({});",
                php_value(&Js::str(&har.post.mime), "", "")
            ));
            code.push(format!(
                "$request->setPostFields({});",
                php_value(&obj, indent, "")
            ));
            code.blank();
        }
        "application/json" => {
            let json = har.post.json.clone().unwrap_or(Js::Undefined);
            code.push(format!(
                "$request->setContentType({});",
                php_value(&Js::str(&har.post.mime), "", "")
            ));
            code.push(format!(
                "$request->setBody(json_encode({}));",
                php_value(&json, indent, "")
            ));
            code.blank();
        }
        _ => {
            if har.post.has_text() {
                code.push(format!(
                    "$request->setBody({});",
                    php_value(&Js::str(har.post.text()), "", "")
                ));
                code.blank();
            }
        }
    }
    code.push("try {");
    code.push_at("$response = $request->send();", 1);
    code.blank();
    code.push_at("echo $response->getBody();", 1);
    code.push("} catch (HttpException $ex) {");
    code.push_at("echo $ex;", 1);
    code.push("}");
    code.join()
}

pub fn php_http2(mut har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    let mut has_body = false;
    code.push("<?php");
    code.blank();
    code.push("$client = new http\\Client;");
    code.push("$request = new http\\Client\\Request;");
    code.blank();
    match har.post.mime.as_str() {
        "application/x-www-form-urlencoded" => {
            let obj = har.post.params_obj.as_ref().map_or(Js::Undefined, map_js);
            code.push("$body = new http\\Message\\Body;");
            code.push(format!(
                "$body->append(new http\\QueryString({}));",
                php_value(&obj, indent, "")
            ));
            code.blank();
            has_body = true;
        }
        "multipart/form-data" => {
            if let Some(params) = har.post.params.clone() {
                let mut files = Vec::new();
                let mut fields: Vec<(String, Js)> = Vec::new();
                for param in &params {
                    if let Some(file) = &param.file_name {
                        files.push(Js::Obj(vec![
                            ("name".into(), Js::str(&param.name)),
                            (
                                "type".into(),
                                param.content_type.as_ref().map_or(Js::Undefined, Js::str),
                            ),
                            ("file".into(), Js::str(file)),
                            ("data".into(), Js::str(&param.value)),
                        ]));
                        continue;
                    }
                    if !param.value.is_empty() {
                        match fields.iter_mut().find(|(k, _)| *k == param.name) {
                            Some(slot) => slot.1 = Js::str(&param.value),
                            None => fields.push((param.name.clone(), Js::str(&param.value))),
                        }
                    }
                }
                let field = if fields.is_empty() {
                    "null".to_owned()
                } else {
                    php_value(&Js::Obj(fields), indent, "")
                };
                let form = if files.is_empty() {
                    "null".to_owned()
                } else {
                    php_value(&Js::Arr(files), indent, "")
                };
                code.push("$body = new http\\Message\\Body;");
                code.push(format!("$body->addForm({field}, {form});"));
                if let Some(name) = har.headers.find_ci("content-type") {
                    if har
                        .headers
                        .get(&name)
                        .is_some_and(|v| v.find("boundary") != Some(0))
                    {
                        har.headers.remove(&name);
                    }
                }
                code.blank();
                has_body = true;
            }
        }
        "application/json" => {
            let json = har.post.json.clone().unwrap_or(Js::Undefined);
            code.push("$body = new http\\Message\\Body;");
            code.push(format!(
                "$body->append(json_encode({}));",
                php_value(&json, indent, "")
            ));
            has_body = true;
        }
        _ => {
            if har.post.has_text() {
                code.push("$body = new http\\Message\\Body;");
                code.push(format!(
                    "$body->append({});",
                    php_value(&Js::str(har.post.text()), "", "")
                ));
                code.blank();
                has_body = true;
            }
        }
    }
    code.push(format!(
        "$request->setRequestUrl({});",
        php_value(&Js::str(&har.url), "", "")
    ));
    code.push(format!(
        "$request->setRequestMethod({});",
        php_value(&Js::str(&har.method), "", "")
    ));
    if has_body {
        code.push("$request->setBody($body);");
        code.blank();
    }
    if !har.query.is_empty() {
        code.push(format!(
            "$request->setQuery(new http\\QueryString({}));",
            php_value(&map_js(&har.query), indent, "")
        ));
        code.blank();
    }
    if !har.headers.is_empty() {
        code.push(format!(
            "$request->setHeaders({});",
            php_value(&header_obj(&har.headers), indent, "")
        ));
        code.blank();
    }
    code.push("$client->enqueue($request)->send();");
    code.push("$response = $client->getResponse();");
    code.blank();
    code.push("echo $response->getBody();");
    code.join()
}

pub fn powershell(har: Har, command: &str) -> String {
    const METHODS: [&str; 10] = [
        "DEFAULT", "DELETE", "GET", "HEAD", "MERGE", "OPTIONS", "PATCH", "POST", "PUT", "TRACE",
    ];
    let mut code = Code::new("");
    let arg = if METHODS.contains(&upper(&har.method).as_str()) {
        "-Method"
    } else {
        "-CustomMethod"
    };
    let mut options: Vec<String> = Vec::new();
    if !har.headers.is_empty() {
        code.push("$headers=@{}");
        for (key, value) in har.headers.iter() {
            if key != "connection" {
                code.push(format!(
                    "$headers.Add(\"{key}\", \"{}\")",
                    escape_string(value, '"', '`', true)
                ));
            }
        }
        options.push("-Headers $headers".into());
    }
    if har.post.has_text() {
        let content_type = har.header("content-type").unwrap_or_default();
        options.push(format!(
            "-ContentType '{}'",
            escape_string(content_type, '\'', '`', true)
        ));
        options.push(format!("-Body '{}'", har.post.text()));
    }
    code.push(format!(
        "$response = {command} -Uri '{}' {arg} {} {}",
        har.full_url,
        har.method,
        options.join(" ")
    ));
    code.join()
}

pub fn ruby(har: Har) -> String {
    const METHODS: [&str; 12] = [
        "GET", "POST", "HEAD", "DELETE", "PATCH", "PUT", "OPTIONS", "COPY", "LOCK", "UNLOCK",
        "MOVE", "TRACE",
    ];
    let mut code = Code::new("");
    code.push("require 'uri'");
    code.push("require 'net/http'");
    code.blank();
    let method = upper(&har.method);
    let mut chars = method.chars();
    let cap = format!(
        "{}{}",
        chars.next().map(String::from).unwrap_or_default(),
        chars.as_str().to_lowercase()
    );
    if !METHODS.contains(&method.as_str()) {
        code.push(format!("class Net::HTTP::{cap} < Net::HTTPRequest"));
        code.push(format!("  METHOD = '{method}'"));
        code.push(format!(
            "  REQUEST_HAS_BODY = '{}'",
            if har.post.has_text() { "true" } else { "false" }
        ));
        code.push("  RESPONSE_HAS_BODY = true");
        code.push("end");
        code.blank();
    }
    code.push(format!("url = URI(\"{}\")", har.full_url));
    code.blank();
    code.push("http = Net::HTTP.new(url.host, url.port)");
    if har.scheme == "https" {
        code.push("http.use_ssl = true");
    }
    code.blank();
    code.push(format!("request = Net::HTTP::{cap}.new(url)"));
    for (key, value) in har.headers.iter() {
        code.push(format!("request[\"{key}\"] = '{}'", escape_single(value)));
    }
    if har.post.has_text() {
        code.push(format!("request.body = {}", json_string(har.post.text())));
    }
    code.blank();
    code.push("response = http.request(request)");
    code.push("puts response.read_body");
    code.join()
}

/// Swift's `literalRepresentation`.
fn swift_literal(value: &Js, indent: &str, level: usize) -> String {
    let level = level + 1;
    let concat = |values: Vec<String>, pretty: bool| {
        let current = indent.repeat(level);
        let closing = indent.repeat(level - 1);
        if pretty {
            format!(
                "[\n{current}{}\n{closing}]",
                values.join(&format!(",\n{current}"))
            )
        } else {
            format!("[{}]", values.join(", "))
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
                    swift_literal(item, indent, level)
                })
                .collect();
            concat(values, pretty)
        }
        Js::Obj(entries) => {
            let values: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("\"{k}\": {}", swift_literal(v, indent, level)))
                .collect();
            let pretty = values.len() > 1;
            concat(values, pretty)
        }
        Js::Bool(b) => b.to_string(),
        Js::Null | Js::Undefined => String::new(),
        Js::Str(s) => format!("\"{}\"", s.replace('"', "\\\"")),
    }
}

fn params_js(har: &Har) -> Js {
    Js::Arr(
        har.post
            .params
            .iter()
            .flatten()
            .map(|p| {
                let mut entries = vec![
                    ("name".to_owned(), Js::str(&p.name)),
                    ("value".into(), Js::str(&p.value)),
                ];
                if let Some(file) = &p.file_name {
                    entries.push(("fileName".into(), Js::str(file)));
                }
                if let Some(content_type) = &p.content_type {
                    entries.push(("contentType".into(), Js::str(content_type)));
                }
                Js::Obj(entries)
            })
            .collect(),
    )
}

pub fn swift(har: Har) -> String {
    let indent = "  ";
    let mut code = Code::new(indent);
    code.push("import Foundation");
    let has_headers = !har.headers.is_empty();
    if has_headers {
        code.blank();
        code.push(format!(
            "let headers = {}",
            swift_literal(&super::headers_js(&har.headers), indent, 0)
        ));
    }
    let post = &har.post;
    let mut has_body = post.has_text() || post.json_truthy().is_some() || post.params.is_some();
    if has_body {
        match post.mime.as_str() {
            "application/x-www-form-urlencoded" => {
                code.blank();
                match post.params.as_deref() {
                    Some([head, tail @ ..]) => {
                        code.push(format!(
                            "let postData = NSMutableData(data: \"{}={}\".data(using: String.Encoding.utf8)!)",
                            head.name, head.value
                        ));
                        for param in tail {
                            code.push(format!(
                                "postData.append(\"&{}={}\".data(using: String.Encoding.utf8)!)",
                                param.name, param.value
                            ));
                        }
                    }
                    _ => has_body = false,
                }
            }
            "application/json" => {
                if let Some(json) = post.json_truthy() {
                    code.push(format!(
                        "let parameters = {} as [String : Any]",
                        swift_literal(json, indent, 0)
                    ));
                    code.blank();
                    code.push(
                        "let postData = JSONSerialization.data(withJSONObject: parameters, options: [])",
                    );
                }
            }
            "multipart/form-data" => {
                code.push(format!(
                    "let parameters = {}",
                    swift_literal(&params_js(&har), indent, 0)
                ));
                code.blank();
                code.push(format!(
                    "let boundary = \"{}\"",
                    post.boundary.as_deref().unwrap_or_default()
                ));
                code.blank();
                code.push("var body = \"\"");
                code.push("var error: NSError? = nil");
                code.push("for param in parameters {");
                code.push_at("let paramName = param[\"name\"]!", 1);
                code.push_at("body += \"--\\(boundary)\\r\\n\"", 1);
                code.push_at(
                    "body += \"Content-Disposition:form-data; name=\\\"\\(paramName)\\\"\"",
                    1,
                );
                code.push_at("if let filename = param[\"fileName\"] {", 1);
                code.push_at("let contentType = param[\"content-type\"]!", 2);
                code.push_at(
                    "let fileContent = String(contentsOfFile: filename, encoding: String.Encoding.utf8)",
                    2,
                );
                code.push_at("if (error != nil) {", 2);
                code.push_at("print(error as Any)", 3);
                code.push_at("}", 2);
                code.push_at("body += \"; filename=\\\"\\(filename)\\\"\\r\\n\"", 2);
                code.push_at("body += \"Content-Type: \\(contentType)\\r\\n\\r\\n\"", 2);
                code.push_at("body += fileContent", 2);
                code.push_at("} else if let paramValue = param[\"value\"] {", 1);
                code.push_at("body += \"\\r\\n\\r\\n\\(paramValue)\"", 2);
                code.push_at("}", 1);
                code.push("}");
            }
            _ => {
                code.blank();
                code.push(format!(
                    "let postData = NSData(data: \"{}\".data(using: String.Encoding.utf8)!)",
                    post.text()
                ));
            }
        }
    }
    code.blank();
    code.push(format!(
        "let request = NSMutableURLRequest(url: NSURL(string: \"{}\")! as URL,",
        har.full_url
    ));
    code.push("                                        cachePolicy: .useProtocolCachePolicy,");
    code.push("                                    timeoutInterval: 10.0)");
    code.push(format!("request.httpMethod = \"{}\"", har.method));
    if has_headers {
        code.push("request.allHTTPHeaderFields = headers");
    }
    if has_body {
        code.push("request.httpBody = postData as Data");
    }
    code.blank();
    code.push("let session = URLSession.shared");
    code.push("let dataTask = session.dataTask(with: request as URLRequest, completionHandler: { (data, response, error) -> Void in");
    code.push_at("if (error != nil) {", 1);
    code.push_at("print(error as Any)", 2);
    code.push_at("} else {", 1);
    code.push_at("let httpResponse = response as? HTTPURLResponse", 2);
    code.push_at("print(httpResponse)", 2);
    code.push_at("}", 1);
    code.push("})");
    code.blank();
    code.push("dataTask.resume()");
    code.join()
}

/// Objective-C's `literalRepresentation`.
fn objc_literal(value: &Js, indentation: Option<usize>) -> String {
    let join = match indentation {
        None => ", ".to_owned(),
        Some(n) => format!(",\n   {}", " ".repeat(n)),
    };
    match value {
        Js::Num(n) => format!("@{n}"),
        Js::Arr(items) => {
            let values: Vec<String> = items.iter().map(|v| objc_literal(v, None)).collect();
            format!("@[ {} ]", values.join(&join))
        }
        Js::Obj(entries) => {
            let values: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("@\"{k}\": {}", objc_literal(v, None)))
                .collect();
            format!("@{{ {} }}", values.join(&join))
        }
        Js::Bool(b) => if *b { "@YES" } else { "@NO" }.into(),
        Js::Null | Js::Undefined => String::new(),
        Js::Str(s) => format!("@\"{}\"", s.replace('"', "\\\"")),
    }
}

fn ns_declaration(class: &str, name: &str, value: &Js) -> String {
    let opening = format!("{class} *{name} = ");
    format!("{opening}{};", objc_literal(value, Some(opening.len())))
}

pub fn objc(har: Har) -> String {
    let indent = "    ";
    let mut code = Code::new(indent);
    code.push("#import <Foundation/Foundation.h>");
    let has_headers = !har.headers.is_empty();
    if has_headers {
        code.blank();
        code.push(ns_declaration(
            "NSDictionary",
            "headers",
            &super::headers_js(&har.headers),
        ));
    }
    let post = &har.post;
    let mut has_body = post.has_text() || post.json_truthy().is_some() || post.params.is_some();
    if has_body {
        match post.mime.as_str() {
            "application/x-www-form-urlencoded" => match post.params.as_deref() {
                Some([head, tail @ ..]) => {
                    code.blank();
                    code.push(format!(
                        "NSMutableData *postData = [[NSMutableData alloc] initWithData:[@\"{}={}\" dataUsingEncoding:NSUTF8StringEncoding]];",
                        head.name, head.value
                    ));
                    for param in tail {
                        code.push(format!(
                            "[postData appendData:[@\"&{}={}\" dataUsingEncoding:NSUTF8StringEncoding]];",
                            param.name, param.value
                        ));
                    }
                }
                _ => has_body = false,
            },
            "application/json" => {
                if let Some(json) = post.json_truthy() {
                    code.push(ns_declaration("NSDictionary", "parameters", json));
                    code.blank();
                    code.push("NSData *postData = [NSJSONSerialization dataWithJSONObject:parameters options:0 error:nil];");
                }
            }
            "multipart/form-data" => {
                code.push(ns_declaration("NSArray", "parameters", &params_js(&har)));
                code.push(format!(
                    "NSString *boundary = @\"{}\";",
                    post.boundary.as_deref().unwrap_or_default()
                ));
                code.blank();
                code.push("NSError *error;");
                code.push("NSMutableString *body = [NSMutableString string];");
                code.push("for (NSDictionary *param in parameters) {");
                code.push_at("[body appendFormat:@\"--%@\\r\\n\", boundary];", 1);
                code.push_at("if (param[@\"fileName\"]) {", 1);
                code.push_at("[body appendFormat:@\"Content-Disposition:form-data; name=\\\"%@\\\"; filename=\\\"%@\\\"\\r\\n\", param[@\"name\"], param[@\"fileName\"]];", 2);
                code.push_at("[body appendFormat:@\"Content-Type: %@\\r\\n\\r\\n\", param[@\"contentType\"]];", 2);
                code.push_at("[body appendFormat:@\"%@\", [NSString stringWithContentsOfFile:param[@\"fileName\"] encoding:NSUTF8StringEncoding error:&error]];", 2);
                code.push_at("if (error) {", 2);
                code.push_at("NSLog(@\"%@\", error);", 3);
                code.push_at("}", 2);
                code.push_at("} else {", 1);
                code.push_at("[body appendFormat:@\"Content-Disposition:form-data; name=\\\"%@\\\"\\r\\n\\r\\n\", param[@\"name\"]];", 2);
                code.push_at("[body appendFormat:@\"%@\", param[@\"value\"]];", 2);
                code.push_at("}", 1);
                code.push("}");
                code.push("[body appendFormat:@\"\\r\\n--%@--\\r\\n\", boundary];");
                code.push("NSData *postData = [body dataUsingEncoding:NSUTF8StringEncoding];");
            }
            _ => {
                code.blank();
                code.push(format!(
                    "NSData *postData = [[NSData alloc] initWithData:[@\"{}\" dataUsingEncoding:NSUTF8StringEncoding]];",
                    post.text()
                ));
            }
        }
    }
    code.blank();
    code.push(format!(
        "NSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:@\"{}\"]",
        har.full_url
    ));
    code.push("                                                       cachePolicy:NSURLRequestUseProtocolCachePolicy");
    code.push("                                                   timeoutInterval:10.0];");
    code.push(format!("[request setHTTPMethod:@\"{}\"];", har.method));
    if has_headers {
        code.push("[request setAllHTTPHeaderFields:headers];");
    }
    if has_body {
        code.push("[request setHTTPBody:postData];");
    }
    code.blank();
    code.push("NSURLSession *session = [NSURLSession sharedSession];");
    code.push("NSURLSessionDataTask *dataTask = [session dataTaskWithRequest:request");
    code.push("                                            completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {");
    code.push_at(
        "                                            if (error) {",
        1,
    );
    code.push_at(
        "                                            NSLog(@\"%@\", error);",
        2,
    );
    code.push_at("                                            } else {", 1);
    code.push_at("                                            NSHTTPURLResponse *httpResponse = (NSHTTPURLResponse *) response;", 2);
    code.push_at(
        "                                            NSLog(@\"%@\", httpResponse);",
        2,
    );
    code.push_at("                                            }", 1);
    code.push("                                            }];");
    code.push("[dataTask resume];");
    code.join()
}

pub fn ocaml(har: Har) -> String {
    const METHODS: [&str; 7] = ["get", "post", "head", "delete", "patch", "put", "options"];
    let mut code = Code::new("  ");
    code.push("open Cohttp_lwt_unix");
    code.push("open Cohttp");
    code.push("open Lwt");
    code.blank();
    code.push(format!("let uri = Uri.of_string \"{}\" in", har.full_url));
    let keys = har.headers.keys();
    if keys.len() == 1 {
        code.push(format!(
            "let headers = Header.add (Header.init ()) \"{}\" \"{}\" in",
            keys[0],
            escape_double(har.headers.get(keys[0]).map_or("", String::as_str))
        ));
    } else if keys.len() > 1 {
        code.push("let headers = Header.add_list (Header.init ()) [");
        for key in &keys {
            code.push_at(
                format!(
                    "(\"{key}\", \"{}\");",
                    escape_double(har.headers.get(key).map_or("", String::as_str))
                ),
                1,
            );
        }
        code.push("] in");
    }
    if har.post.has_text() {
        code.push(format!(
            "let body = Cohttp_lwt_body.of_string {} in",
            json_string(har.post.text())
        ));
    }
    code.blank();
    let h = if keys.is_empty() { "" } else { "~headers " };
    let b = if har.post.has_text() { "~body " } else { "" };
    let m = if METHODS.contains(&har.method.to_lowercase().as_str()) {
        format!("`{}", upper(&har.method))
    } else {
        format!("(Code.method_of_string \"{}\")", har.method)
    };
    code.push(format!("Client.call {h}{b}{m} uri"));
    code.push(">>= fun (res, body_stream) ->");
    code.push_at("(* Do stuff with the result *)", 1);
    code.join()
}

pub fn r_httr(har: Har) -> String {
    let mut code = Code::new("  ");
    code.push("library(httr)");
    code.blank();
    code.push(format!("url <- \"{}\"", har.url));
    code.blank();
    let mut query = har.query.clone();
    query.remove("key");
    let count = query.len();
    if har.query_len == 1 {
        let keys = query.keys().join(",");
        let values: Vec<String> = query.iter().map(|(_, v)| v.text()).collect();
        code.push(format!(
            "queryString <- list({keys} = \"{}\")",
            values.join(",")
        ));
        code.blank();
    } else if har.query_len > 1 {
        code.push("queryString <- list(");
        for (i, (key, value)) in query.iter().enumerate() {
            let comma = if i != count - 1 { "," } else { "" };
            code.push_at(format!("{key} = \"{}\"{comma}", value.text()), 1);
        }
        code.push(")");
        code.blank();
    }
    let payload = har.post.text.as_deref().map(json_string);
    if let Some(payload) = &payload {
        code.push(format!("payload <- {payload}"));
        code.blank();
    }
    let has_post =
        har.post.has_text() || har.post.json_truthy().is_some() || har.post.params.is_some();
    if has_post {
        code.push(match har.post.mime.as_str() {
            "application/x-www-form-urlencoded" => "encode <- \"form\"",
            "application/json" => "encode <- \"json\"",
            "multipart/form-data" => "encode <- \"multipart\"",
            _ => "encode <- \"raw\"",
        });
        code.blank();
    }
    let set_cookies = har.header("cookie").map(|cookie| {
        let text = cookie
            .replace(';', "\", `")
            .replace("` ", "`")
            .replace('=', "` = \"");
        format!("set_cookies(`{text}\")")
    });
    let set_accept = har
        .header("accept")
        .map(|accept| format!("accept(\"{}\")", escape_double(accept)));
    let set_content_type = format!("content_type(\"{}\")", escape_double(&har.post.mime));
    let others: Vec<String> = har
        .headers
        .iter()
        .filter(|(key, _)| {
            !matches!(
                key.to_lowercase().as_str(),
                "cookie" | "accept" | "content-type"
            )
        })
        .map(|(key, value)| format!("'{key}' = '{}'", escape_single(value)))
        .collect();
    let set_headers = (!others.is_empty()).then(|| format!("add_headers({})", others.join(", ")));
    let mut request = format!("response <- VERB(\"{}\", url", har.method);
    if payload.as_deref().is_some_and(|p| !p.is_empty()) {
        request.push_str(", body = payload");
    }
    if har.query_len > 0 {
        request.push_str(", query = queryString");
    }
    let additions: Vec<String> = [set_headers, Some(set_content_type), set_accept, set_cookies]
        .into_iter()
        .flatten()
        .collect();
    if !additions.is_empty() {
        request.push_str(&format!(", {}", additions.join(", ")));
    }
    if has_post {
        request.push_str(", encode = encode");
    }
    request.push(')');
    code.push(request);
    code.blank();
    code.push("content(response, \"text\")");
    code.join()
}

/// EDN for Clojure (`jsToEdn`), with keywords and files.
#[derive(Clone, Debug)]
enum Edn {
    Js(Js),
    Keyword(String),
    File(String),
    Map(Vec<(String, Edn)>),
    Vec(Vec<Edn>),
}

fn pad_block(size: usize, input: &str) -> String {
    input.replace('\n', &format!("\n{}", " ".repeat(size)))
}

fn edn(value: &Edn) -> String {
    match value {
        Edn::Keyword(name) => format!(":{name}"),
        Edn::File(path) => format!("(clojure.java.io/file \"{path}\")"),
        Edn::Map(entries) => edn_map(entries.iter().map(|(k, v)| (k.clone(), edn(v)))),
        Edn::Vec(items) => edn_vec(items.iter().map(edn)),
        Edn::Js(js) => match js {
            Js::Str(s) => format!("\"{}\"", s.replace('"', "\\\"")),
            Js::Null => "nil".into(),
            Js::Undefined => "null".into(),
            Js::Obj(entries) => edn_map(
                entries
                    .iter()
                    .map(|(k, v)| (k.clone(), edn(&Edn::Js(v.clone())))),
            ),
            Js::Arr(items) => edn_vec(items.iter().map(|v| edn(&Edn::Js(v.clone())))),
            Js::Bool(b) => b.to_string(),
            Js::Num(n) => n.clone(),
        },
    }
}

fn edn_map(entries: impl Iterator<Item = (String, String)>) -> String {
    let mut acc = String::new();
    for (key, value) in entries {
        let value = pad_block(key.chars().count() + 2, &value);
        acc.push_str(&format!(":{key} {value}\n "));
    }
    format!("{{{}}}", pad_block(1, acc.trim()))
}

fn edn_vec(items: impl Iterator<Item = String>) -> String {
    let mut acc = String::new();
    for item in items {
        acc.push_str(&format!(" {item}"));
    }
    format!("[{}]", pad_block(1, acc.trim()))
}

fn edn_empty(value: &Edn) -> bool {
    match value {
        Edn::Map(entries) => entries.is_empty(),
        Edn::Js(Js::Obj(entries)) => entries.is_empty(),
        _ => false,
    }
}

pub fn clojure(har: Har) -> String {
    const METHODS: [&str; 7] = ["get", "post", "put", "delete", "patch", "head", "options"];
    let mut code = Code::new("");
    let method = har.method.to_lowercase();
    if !METHODS.contains(&method.as_str()) {
        code.push("Method not supported");
        return code.join();
    }
    let mut headers = har.headers.clone();
    let mut params: Vec<(String, Edn)> = Vec::new();
    let drop_header = |headers: &mut JsMap<String>, name: &str| {
        if let Some(key) = headers.find_ci(name) {
            headers.remove(&key);
        }
    };
    let mut extra: Vec<(String, Edn)> = Vec::new();
    match har.post.mime.as_str() {
        "application/json" => {
            extra.push(("content-type".into(), Edn::Keyword("json".into())));
            extra.push((
                "form-params".into(),
                Edn::Js(har.post.json.clone().unwrap_or(Js::Undefined)),
            ));
            drop_header(&mut headers, "content-type");
        }
        "application/x-www-form-urlencoded" => {
            extra.push((
                "form-params".into(),
                Edn::Js(har.post.params_obj.as_ref().map_or(Js::Undefined, map_js)),
            ));
            drop_header(&mut headers, "content-type");
        }
        "text/plain" => {
            extra.push(("body".into(), Edn::Js(Js::str(har.post.text()))));
            drop_header(&mut headers, "content-type");
        }
        "multipart/form-data" => {
            if let Some(list) = &har.post.params {
                let parts = list
                    .iter()
                    .map(|p| {
                        let content = match (&p.file_name, p.value.is_empty()) {
                            (Some(file), true) => Edn::File(file.clone()),
                            _ => Edn::Js(Js::str(&p.value)),
                        };
                        Edn::Map(vec![
                            ("name".into(), Edn::Js(Js::str(&p.name))),
                            ("content".into(), content),
                        ])
                    })
                    .collect();
                extra.push(("multipart".into(), Edn::Vec(parts)));
                drop_header(&mut headers, "content-type");
            }
        }
        _ => {}
    }
    let accept = headers
        .find_ci("accept")
        .and_then(|k| headers.get(&k).cloned());
    if accept.as_deref() == Some("application/json") {
        extra.push(("accept".into(), Edn::Keyword("json".into())));
        drop_header(&mut headers, "accept");
    }
    params.push(("headers".into(), Edn::Js(super::headers_js(&headers))));
    params.push(("query-params".into(), Edn::Js(map_js(&har.query))));
    params.extend(extra);
    params.retain(|(_, v)| !edn_empty(v));
    code.push("(require '[clj-http.client :as client])\n");
    if params.is_empty() {
        code.push(format!("(client/{method} \"{}\")", har.url));
    } else {
        let padding = 11 + method.chars().count() + har.url.chars().count();
        let formatted = pad_block(padding, &edn(&Edn::Map(params)));
        code.push(format!("(client/{method} \"{}\" {formatted})", har.url));
    }
    code.join()
}

pub fn crystal(har: Har) -> String {
    const METHODS: [&str; 7] = ["GET", "POST", "HEAD", "DELETE", "PATCH", "PUT", "OPTIONS"];
    let mut code = Code::new("");
    code.push("require \"http/client\"");
    code.blank();
    code.push(format!("url = \"{}\"", har.full_url));
    if !har.headers.is_empty() {
        code.push("headers = HTTP::Headers{");
        for (key, value) in har.headers.iter() {
            code.push(format!("  \"{key}\" => \"{}\"", escape_double(value)));
        }
        code.push("}");
    }
    if har.post.has_text() {
        code.push(format!("reqBody = {}", json_string(har.post.text())));
    }
    code.blank();
    let method = upper(&har.method);
    let headers = if har.headers.is_empty() {
        ""
    } else {
        ", headers: headers"
    };
    let body = if har.post.has_text() {
        ", body: reqBody"
    } else {
        ""
    };
    if METHODS.contains(&method.as_str()) {
        code.push(format!(
            "response = HTTP::Client.{} url{headers}{body}",
            method.to_lowercase()
        ));
    } else {
        code.push(format!(
            "response = HTTP::Client.exec \"{method}\", url{headers}{body}"
        ));
    }
    code.push("puts response.body");
    code.join()
}
