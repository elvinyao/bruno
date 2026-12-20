//! Expected snippets follow HTTPSnippet 3.0.10's converters as Bruno calls
//! them (default options). They were derived from HTTPSnippet's source and
//! fixtures; httpsnippet itself could not be run here.

use super::js::{js_number, stringify_object, Js, JsMap, StringifyOptions};
use super::*;
use bruno_files::{BinaryFile, Field, MultipartField, MultipartValue};

fn f(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Default::default()
    }
}

fn source(method: &str, url: &str) -> Source {
    Source {
        method: method.into(),
        url: url.into(),
        body_type: "none".into(),
        auth_type: "none".into(),
        ..Default::default()
    }
}

fn json_post() -> Source {
    Source {
        headers: vec![f("Accept", "application/json")],
        body_type: "json".into(),
        body: "{\"name\": \"Ada\", \"age\": 36}".into(),
        params: vec![f("page", "2")],
        ..source("POST", "https://api.example.com/users?page=2")
    }
}

fn language(name: &str) -> &'static Language {
    LANGUAGES.iter().find(|l| l.name == name).unwrap()
}

fn gen_with(source: &Source, name: &str, vars: &[(&str, &str)], interpolate: bool) -> String {
    let vars: BTreeMap<String, String> = vars
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    generate(source, &vars, interpolate, language(name)).unwrap()
}

fn gen(source: &Source, name: &str) -> String {
    gen_with(source, name, &[], true)
}

#[test]
fn the_language_list_matches_bruno() {
    assert_eq!(LANGUAGES[0].name, "Shell-curl");
    assert_eq!(
        main_languages(),
        [
            "Shell",
            "C",
            "Clojure",
            "Crystal",
            "C#",
            "Go",
            "HTTP",
            "Java",
            "JavaScript",
            "Kotlin",
            "Node.js",
            "Objective",
            "OCaml",
            "PHP",
            "Powershell",
            "Python",
            "R",
            "Ruby",
            "Swift"
        ]
    );
    let libs = |main: &str| -> Vec<&str> { libraries(main).iter().map(|l| l.library()).collect() };
    assert_eq!(libs("Shell"), ["curl", "httpie", "wget"]);
    assert_eq!(libs("JavaScript"), ["xhr", "axios", "fetch", "jquery"]);
    assert_eq!(
        libs("Node.js"),
        ["native", "request", "unirest", "axios", "fetch"]
    );
    assert_eq!(libs("Java"), ["asynchttp", "nethttp", "okhttp", "unirest"]);
    assert_eq!(libs("PHP"), ["curl", "guzzle", "http1", "http2"]);
    assert_eq!(libs("Python"), ["python3", "requests"]);
    assert_eq!(libs("Go"), ["default"]);
    // "Objective-C" splits on its dash, as Bruno's toolbar does.
    assert_eq!(libs("Objective"), ["C"]);
    assert_eq!(find("Objective", "C").target, "objc");
    assert_eq!(find("HTTP", "default").client, "http1.1");
    assert_eq!(find("Nope", "x").name, "Shell-curl");
    assert_eq!(
        Prefs::default(),
        Prefs {
            main: "Shell".into(),
            library: "curl".into(),
            interpolate: true
        }
    );
}

#[test]
fn curl_json_post() {
    assert_eq!(
        gen(&json_post(), "Shell-curl"),
        "curl --request POST \\\n  --url 'https://api.example.com/users?page=2' \\\n  --header 'Accept: application/json' \\\n  --header 'Content-Type: application/json' \\\n  --data '{\n  \"name\": \"Ada\",\n  \"age\": 36\n}'"
    );
}

#[test]
fn curl_get_needs_no_quotes_and_sorts_headers() {
    let mut s = source("GET", "https://api.example.com/items");
    s.headers = vec![f("x-foo", "Bar"), f("accept", "*/*"), f("X-Bar", "it's")];
    assert_eq!(
        gen(&s, "Shell-curl"),
        "curl --request GET \\\n  --url https://api.example.com/items \\\n  --header 'X-Bar: it'\\''s' \\\n  --header 'accept: */*' \\\n  --header 'x-foo: Bar'"
    );
}

#[test]
fn curl_form_and_multipart_bodies() {
    let mut s = source("POST", "http://localhost:3000/login");
    s.body_type = "formUrlEncoded".into();
    s.form = vec![f("user", "ada lovelace"), f("a b", "1")];
    assert_eq!(
        gen(&s, "Shell-curl"),
        "curl --request POST \\\n  --url http://localhost:3000/login \\\n  --header 'Content-Type: application/x-www-form-urlencoded' \\\n  --data 'user=ada lovelace' \\\n  --data-urlencode a%20b=1"
    );
    s.body_type = "multipartForm".into();
    s.multipart = vec![
        MultipartField {
            name: "note".into(),
            value: MultipartValue::Text("hi".into()),
            content_type: String::new(),
            enabled: true,
        },
        MultipartField {
            name: "file".into(),
            value: MultipartValue::Files(vec!["/tmp/a.png".into()]),
            content_type: String::new(),
            enabled: true,
        },
    ];
    assert_eq!(
        gen(&s, "Shell-curl"),
        "curl --request POST \\\n  --url http://localhost:3000/login \\\n  --header 'Content-Type: multipart/form-data' \\\n  --form note=hi \\\n  --form file=@/tmp/a.png"
    );
    let wget = gen(&s, "Shell-wget");
    assert!(
        wget.contains(
            "--header 'Content-Type: multipart/form-data; boundary=---011000010111000001101001'"
        ),
        "{wget}"
    );
    assert!(wget.contains("--body-data '-----011000010111000001101001\\r\\nContent-Disposition: form-data; name=\"note\"\\r\\n\\r\\nhi\\r\\n-----011000010111000001101001\\r\\nContent-Disposition: form-data; name=\"file\"; filename=\"a.png\"\\r\\nContent-Type: image/png\\r\\n\\r\\n/tmp/a.png\\r\\n-----011000010111000001101001--\\r\\n'"), "{wget}");
}

#[test]
fn cookie_headers_fold_and_curl_names_them_cookie() {
    let mut s = source("GET", "https://example.com");
    s.headers = vec![f("cookie", "a=1"), f("COOKIE", "b=2")];
    let curl = gen_with(&s, "Shell-curl", &[], false);
    assert!(curl.contains("--header 'Cookie: a=1; b=2'"), "{curl}");
    assert!(!curl.contains("--cookie"));
    let c = gen_with(&s, "C", &[], false);
    assert!(c.contains("\"Cookie: a=1; b=2\""), "{c}");
    assert!(!c.contains("CURLOPT_COOKIE"));
    let csharp = gen_with(&s, "C#-httpclient", &[], false);
    assert!(csharp.contains("UseCookies = false,"), "{csharp}");
    assert!(csharp.contains("{ \"cookie\", \"a=1; b=2\" }"));
    assert!(!csharp.contains("COOKIE"));
    s.headers = vec![f("Cookie", "session=abc+def/ghi==")];
    let curl = gen_with(&s, "Shell-curl", &[], false);
    assert!(
        curl.contains("--header 'Cookie: session=abc+def/ghi=='"),
        "{curl}"
    );
}

#[test]
fn raw_query_bytes_stay_unless_encoding_is_on() {
    let mut s = source(
        "GET",
        "https://example.com/auth?redirect=https://other.com/callback&scope=read",
    );
    let curl = gen_with(&s, "Shell-curl", &[], false);
    assert!(
        curl.contains("redirect=https://other.com/callback&scope=read"),
        "{curl}"
    );
    assert!(!curl.contains("%3A") && !curl.contains("%2F"));
    s.url = "https://example.com/api?token=abc123==&type=test".into();
    assert!(gen_with(&s, "Shell-curl", &[], false).contains("token=abc123=="));
    s.encode_url = true;
    let encoded = gen_with(&s, "Shell-curl", &[], false);
    assert!(
        encoded.contains("token=abc123%3D%3D&type=test"),
        "{encoded}"
    );
    let mut spaced = source("GET", "https://example.com/my path/hello world");
    assert!(gen_with(&spaced, "Shell-curl", &[], false).contains("/my path/hello world"));
    // The HTTP request line cannot carry a space.
    assert!(gen_with(&spaced, "HTTP", &[], false)
        .starts_with("GET /my%20path/hello%20world HTTP/1.1\r\n"));
    spaced.url = "http://host?x=1".into();
    assert!(gen_with(&spaced, "HTTP", &[], false).starts_with("GET /?x=1 HTTP/1.1"));
    assert!(gen_with(&spaced, "Shell-curl", &[], false).contains("--url 'http://host?x=1'"));
}

#[test]
fn placeholders_survive_without_interpolation() {
    let mut s = source("GET", "{{baseUrl}}/users/{{id}}?q={{term}}");
    s.params = vec![f("q", "{{term}}")];
    s.headers = vec![f("Authorization", "Bearer {{token}}")];
    let curl = gen_with(&s, "Shell-curl", &[("baseUrl", "https://api.test")], false);
    assert_eq!(
        curl,
        "curl --request GET \\\n  --url '{{baseUrl}}/users/{{id}}?q={{term}}' \\\n  --header 'Authorization: Bearer {{token}}'"
    );
    // python3 picks the client by the scheme the variable resolves to.
    let python = gen_with(
        &s,
        "Python-python3",
        &[("baseUrl", "https://api.test")],
        false,
    );
    assert!(
        python.contains("conn = http.client.HTTPSConnection(\"{{baseUrl}}\")"),
        "{python}"
    );
    let requests = gen_with(&s, "Python-requests", &[], false);
    assert!(
        requests.contains("querystring = {\"q\":\"{{term}}\"}"),
        "{requests}"
    );
    // Without a scheme from the variable, the stand-in http:// shows.
    let unknown = gen_with(&s, "Python-requests", &[], false);
    assert!(
        unknown.contains("url = \"http://{{baseUrl}}/users/{{id}}\""),
        "{unknown}"
    );
    // A schemeless URL gets http://.
    let plain = gen_with(&source("GET", "localhost:6000/x"), "Shell-curl", &[], false);
    assert!(plain.contains("--url http://localhost:6000/x"), "{plain}");
}

#[test]
fn interpolation_resolves_url_headers_body_and_path_params() {
    let mut s = source("PUT", "{{base}}/users/:id");
    s.path_params = vec![f("id", "{{uid}}")];
    s.headers = vec![f("X-Key", "{{key}}")];
    s.body_type = "json".into();
    s.body = "{\"n\": \"{{name}}\"}".into();
    let vars = [
        ("base", "https://api.test"),
        ("uid", "42"),
        ("key", "k1"),
        ("name", "A \"q\""),
    ];
    assert_eq!(
        gen_with(&s, "Shell-curl", &vars, true),
        "curl --request PUT \\\n  --url https://api.test/users/42 \\\n  --header 'Content-Type: application/json' \\\n  --header 'X-Key: k1' \\\n  --data '{\n  \"n\": \"A \\\"q\\\"\"\n}'"
    );
    // An unresolved variable in the URL is Bruno's "Invalid URL" page,
    // shown with the http:// interpolateUrlPathParams puts before it.
    let missing = generate(&s, &BTreeMap::new(), true, language("Shell-curl"));
    assert_eq!(
        missing,
        Err(Problem::InvalidUrl("http://{{base}}/users/{{uid}}".into()))
    );
    let schemeless = generate(
        &source("GET", "api.example.com/x"),
        &BTreeMap::new(),
        true,
        language("Go"),
    );
    // Bruno puts http:// before a URL without a scheme and makes a snippet.
    assert!(schemeless
        .unwrap()
        .contains("url := \"http://api.example.com/x\""));
}

#[test]
fn auth_becomes_headers_query_or_curl_flags() {
    let mut s = source("GET", "https://api.test/me");
    s.auth_type = "basic".into();
    s.auth = vec![f("username", "ada"), f("password", "pw")];
    assert!(gen(&s, "Shell-curl").contains("--header 'Authorization: Basic YWRhOnB3'"));
    s.auth_type = "bearer".into();
    s.auth = vec![f("token", "t0k")];
    assert!(gen(&s, "Python-requests").contains("headers = {\"Authorization\": \"Bearer t0k\"}"));
    s.auth_type = "apikey".into();
    s.auth = vec![
        f("key", "X-Api-Key"),
        f("value", "abc"),
        f("placement", "header"),
    ];
    assert!(gen(&s, "Shell-curl").contains("--header 'X-Api-Key: abc'"));
    s.auth = vec![
        f("key", "api_key"),
        f("value", "abc"),
        f("placement", "queryparams"),
    ];
    assert!(gen(&s, "Shell-curl").contains("--url 'https://api.test/me?api_key=abc'"));
    let axios = gen(&s, "JavaScript-axios");
    assert!(axios.contains("params: {api_key: 'abc'}"), "{axios}");
    s.auth_type = "digest".into();
    s.auth = vec![f("username", "u"), f("password", "it's")];
    assert!(gen(&s, "Shell-curl").starts_with("curl --digest --user 'u:it'\\''s' --request GET"));
    s.auth_type = "ntlm".into();
    s.auth = vec![f("username", "u")];
    assert!(gen(&s, "Shell-curl").starts_with("curl --ntlm --user 'u' --request GET"));
    s.auth_type = "oauth2".into();
    s.auth = vec![
        f("token_placement", "header"),
        f("token_header_prefix", "Bearer"),
    ];
    assert!(gen(&s, "Shell-curl").contains("--header 'Authorization: Bearer <access_token>'"));
}

#[test]
fn python_requests_json_post() {
    assert_eq!(
        gen(&json_post(), "Python-requests"),
        "import requests\n\nurl = \"https://api.example.com/users\"\n\nquerystring = {\"page\":\"2\"}\n\npayload = {\n    \"name\": \"Ada\",\n    \"age\": 36\n}\nheaders = {\n    \"Accept\": \"application/json\",\n    \"Content-Type\": \"application/json\"\n}\n\nresponse = requests.post(url, json=payload, headers=headers, params=querystring)\n\nprint(response.json())"
    );
}

#[test]
fn python3_and_http_paths_keep_the_query() {
    assert_eq!(
        gen(&json_post(), "Python-python3"),
        "import http.client\n\nconn = http.client.HTTPSConnection(\"api.example.com\")\n\npayload = \"{\\n  \\\"name\\\": \\\"Ada\\\",\\n  \\\"age\\\": 36\\n}\"\n\nheaders = {\n    'Accept': \"application/json\",\n    'Content-Type': \"application/json\"\n}\n\nconn.request(\"POST\", \"/users?page=2\", payload, headers)\n\nres = conn.getresponse()\ndata = res.read()\n\nprint(data.decode(\"utf-8\"))"
    );
    assert_eq!(
        gen(&json_post(), "HTTP"),
        "POST /users?page=2 HTTP/1.1\r\nAccept: application/json\r\nContent-Type: application/json\r\nHost: api.example.com\r\nContent-Length: 32\r\n\r\n{\n  \"name\": \"Ada\",\n  \"age\": 36\n}"
    );
}

#[test]
fn javascript_fetch_axios_and_xhr() {
    assert_eq!(
        gen(&json_post(), "JavaScript-fetch"),
        "const url = 'https://api.example.com/users?page=2';\nconst options = {\n  method: 'POST',\n  body: '{\"name\":\"Ada\",\"age\":36}',\n  headers: {Accept: 'application/json', 'Content-Type': 'application/json'}\n};\n\ntry {\n  const response = await fetch(url, options);\n  const data = await response.json();\n  console.log(data);\n} catch (error) {\n  console.error(error);\n}"
    );
    assert_eq!(
        gen(&json_post(), "JavaScript-axios"),
        "import axios from 'axios';\n\nconst options = {\n  method: 'POST',\n  url: 'https://api.example.com/users',\n  params: {page: '2'},\n  headers: {Accept: 'application/json', 'Content-Type': 'application/json'},\n  data: {name: 'Ada', age: 36}\n};\n\ntry {\n  const { data } = await axios.request(options);\n  console.log(data);\n} catch (error) {\n  console.error(error);\n}"
    );
    let xhr = gen(&json_post(), "JavaScript-xhr");
    assert!(xhr.starts_with("const data = JSON.stringify({\n  name: 'Ada',\n  age: 36\n});\n\nconst xhr = new XMLHttpRequest();"), "{xhr}");
    assert!(xhr.contains("xhr.open('POST', 'https://api.example.com/users?page=2');\nxhr.setRequestHeader('Accept', 'application/json');"));
    let mut form = source("POST", "https://x.test/f");
    form.body_type = "formUrlEncoded".into();
    form.form = vec![f("a", "1"), f("a", "2"), f("b", "x y")];
    let fetch = gen(&form, "JavaScript-fetch");
    assert!(
        fetch.contains("body: new URLSearchParams({a: ['1', '2'], b: 'x y'})"),
        "{fetch}"
    );
    let axios = gen(&form, "JavaScript-axios");
    assert!(axios.starts_with("import axios from 'axios';\n\nconst encodedParams = new URLSearchParams();\nencodedParams.set('a', '1');\nencodedParams.set('a', '2');\nencodedParams.set('b', 'x y');\n\n"), "{axios}");
    assert!(axios.contains("  data: encodedParams,\n"), "{axios}");
}

#[test]
fn node_native_go_and_php() {
    let native = gen(&json_post(), "Node.js-native");
    assert!(native.starts_with("const http = require('https');\n\nconst options = {\n  method: 'POST',\n  hostname: 'api.example.com',\n  port: null,\n  path: '/users?page=2',\n  headers: {\n    Accept: 'application/json',\n    'Content-Type': 'application/json'\n  }\n};"), "{native}");
    assert!(native.ends_with("req.write(JSON.stringify({name: 'Ada', age: 36}));\nreq.end();"));
    let with_port = gen(&source("GET", "http://localhost:8080/"), "Node.js-native");
    assert!(with_port.contains("  port: '8080',\n"), "{with_port}");
    let go = gen(&source("DELETE", "https://api.test/x"), "Go");
    assert_eq!(
        go,
        "package main\n\nimport (\n\t\"fmt\"\n\t\"net/http\"\n\t\"io\"\n)\n\nfunc main() {\n\n\turl := \"https://api.test/x\"\n\n\treq, _ := http.NewRequest(\"DELETE\", url, nil)\n\n\tres, _ := http.DefaultClient.Do(req)\n\n\tdefer res.Body.Close()\n\tbody, _ := io.ReadAll(res.Body)\n\n\tfmt.Println(res)\n\tfmt.Println(string(body))\n\n}"
    );
    let php = gen(&json_post(), "PHP-curl");
    assert!(php.contains("  CURLOPT_POSTFIELDS => json_encode([\n    'name' => 'Ada',\n    'age' => 36\n  ]),\n  CURLOPT_HTTPHEADER => [\n    \"Accept: application/json\",\n    \"Content-Type: application/json\"\n  ],\n]);"), "{php}");
    let port = gen(&source("GET", "http://localhost:8080/"), "PHP-curl");
    assert!(
        port.contains("  CURLOPT_PORT => \"8080\",\n  CURLOPT_URL => \"http://localhost:8080/\","),
        "{port}"
    );
}

#[test]
fn every_language_makes_a_snippet_for_each_body() {
    let mut bodies = vec![json_post(), source("GET", "https://api.example.com/items")];
    let mut text = source("POST", "https://x.test/t?a=1&a=2");
    text.params = vec![f("a", "1"), f("a", "2")];
    text.body_type = "xml".into();
    text.body = "<a>'q'</a>".into();
    bodies.push(text);
    let mut form = source("PATCH", "https://x.test/f");
    form.body_type = "formUrlEncoded".into();
    form.form = vec![f("k", "v")];
    bodies.push(form);
    let mut graphql = source("POST", "https://x.test/graphql");
    graphql.body_type = "graphql".into();
    graphql.graphql_query = "{ me { id } }".into();
    graphql.graphql_variables = "{\"a\": 1}".into();
    bodies.push(graphql);
    let mut file = source("PUT", "https://x.test/upload");
    file.body_type = "file".into();
    file.binary = vec![BinaryFile {
        file_path: "/tmp/data.bin".into(),
        content_type: String::new(),
        selected: true,
    }];
    bodies.push(file);
    let mut custom = source("PROPFIND", "https://x.test/dav");
    custom.headers = vec![f("Depth", "1")];
    bodies.push(custom);
    for body in &bodies {
        for l in &LANGUAGES {
            let out = gen(body, l.name);
            assert!(!out.is_empty(), "{} {}", l.name, body.body_type);
        }
    }
    let graphql = &bodies[4];
    assert!(gen(graphql, "Shell-curl")
        .contains("--data '{\"query\":\"{ me { id } }\",\"variables\":{\"a\":1}}'"));
    let file = gen(&bodies[5], "Shell-curl");
    assert!(
        file.contains("--header 'Content-Type: application/octet-stream'")
            && file.contains("--data /tmp/data.bin"),
        "{file}"
    );
    assert!(gen(&bodies[6], "Ruby").starts_with("require 'uri'\nrequire 'net/http'\n\nclass Net::HTTP::Propfind < Net::HTTPRequest\n  METHOD = 'PROPFIND'\n  REQUEST_HAS_BODY = 'false'\n  RESPONSE_HAS_BODY = true\nend"));
    assert_eq!(gen(&bodies[6], "C#-restsharp"), "Method not supported");
    assert!(gen(&bodies[6], "Clojure").ends_with("Method not supported"));
    assert!(gen(&bodies[6], "Powershell-webrequest")
        .ends_with("-CustomMethod PROPFIND -Headers $headers"));
}

#[test]
fn stringify_object_follows_the_package() {
    let value = Js::Obj(vec![
        ("a".into(), Js::str("it's")),
        ("b-c".into(), Js::Arr(vec![Js::Num("1".into()), Js::Null])),
        ("nested".into(), Js::Obj(vec![("x".into(), Js::Bool(true))])),
    ]);
    assert_eq!(
        stringify_object(&value, &StringifyOptions::indent("  ")),
        "{\n  a: 'it\\'s',\n  'b-c': [\n    1,\n    null\n  ],\n  nested: {\n    x: true\n  }\n}"
    );
    assert_eq!(
        stringify_object(&value, &StringifyOptions::inline("  ", 80)),
        "{a: 'it\\'s', 'b-c': [1, null], nested: {x: true}}"
    );
    assert_eq!(
        stringify_object(&Js::str("a\nb\\'c"), &StringifyOptions::indent("  ")),
        "'a\\nb\\'c'"
    );
    let long = Js::Obj(
        (0..12)
            .map(|i| (format!("key{i}"), Js::str("value")))
            .collect(),
    );
    let text = stringify_object(&long, &StringifyOptions::inline("  ", 80));
    assert!(
        text.starts_with("{\n  key0: 'value',\n  key1: 'value',"),
        "{text}"
    );
}

#[test]
fn javascript_numbers_and_key_order() {
    assert_eq!(js_number(1.0), "1");
    assert_eq!(js_number(1.5), "1.5");
    assert_eq!(js_number(1e21), "1e+21");
    assert_eq!(js_number(1.5e-7), "1.5e-7");
    assert_eq!(js_number(-0.0), "0");
    let parsed: serde_json::Value =
        serde_json::from_str("{\"b\":1,\"2\":2,\"1\":3,\"x\":1.0}").unwrap();
    assert_eq!(
        super::js::json_stringify(&super::js::from_json(&parsed), ""),
        "{\"1\":3,\"2\":2,\"b\":1,\"x\":1}"
    );
    let mut map: JsMap<String> = JsMap::new();
    map.insert("z", "1".into());
    map.insert("10", "2".into());
    map.insert("z", "3".into());
    assert_eq!(map.keys(), ["10", "z"]);
    assert_eq!(map.get("z").map(String::as_str), Some("3"));
}

#[test]
fn headers_merge_by_exact_name_with_request_last() {
    let mut s = source("GET", "https://x.test/");
    s.headers = vec![
        f("X-Env", "collection"),
        f("x-env", "folder"),
        Field {
            enabled: false,
            ..f("X-Off", "1")
        },
        f("X-Env", "request"),
    ];
    let har = Har::build(&s, &BTreeMap::new(), true, language("Shell-curl")).unwrap();
    let pairs: Vec<(String, String)> = har
        .headers
        .iter()
        .map(|(k, v)| (k.to_owned(), v.clone()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("X-Env".to_owned(), "request".to_owned()),
            ("x-env".to_owned(), "folder".to_owned())
        ]
    );
    assert_eq!(har.full_url, "https://x.test/");
    assert_eq!(har.path, "/");
}

#[test]
fn multibyte_text_is_safe_everywhere() {
    let mut s = source("POST", "https://例え.jp/パス?q=日本");
    s.params = vec![f("q", "日本")];
    s.headers = vec![f("X-名前", "値\u{1}")];
    s.body_type = "text".into();
    s.body = "héllo 🌍 'quote'".into();
    for l in &LANGUAGES {
        let _ = gen(&s, l.name);
    }
    assert!(gen(&s, "HTTP").contains("Content-Length: 16\r\n"));
    assert!(gen(&s, "Go").contains("req.Header.Add(\"X-名前\", \"値\\u0001\")"));
}

#[test]
fn the_dialog_draws_and_switches_language() {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut dialog = Dialog::new("Generate Code", json_post(), BTreeMap::new());
    let mut prefs = Prefs::default();
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |ctx| {
            assert_eq!(dialog.show(ctx, &mut prefs), dialog::Outcome::Open);
        });
    }
    assert!(dialog
        .snippet(&prefs)
        .as_ref()
        .unwrap()
        .starts_with("curl --request POST"));
    prefs.main = "Python".into();
    prefs.library = "requests".into();
    assert!(dialog
        .snippet(&prefs)
        .as_ref()
        .unwrap()
        .starts_with("import requests"));
    let _ = ctx.run(Default::default(), |ctx| {
        dialog.show(ctx, &mut prefs);
    });
    // An unresolved URL variable shows Bruno's invalid URL page.
    let mut bad = Dialog::new(
        "Generate Code",
        source("GET", "{{host}}/x"),
        BTreeMap::new(),
    );
    assert_eq!(
        bad.snippet(&prefs),
        &Err(Problem::InvalidUrl("http://{{host}}/x".into()))
    );
    let _ = ctx.run(Default::default(), |ctx| {
        bad.show(ctx, &mut prefs);
    });
    prefs.interpolate = false;
    assert!(bad.snippet(&prefs).as_ref().unwrap().contains("{{host}}/x"));
    // A URL that is no URL at all gives Bruno's error text.
    let mut broken = Dialog::new("Generate Code", source("GET", "http://"), BTreeMap::new());
    assert_eq!(
        broken.snippet(&prefs).as_deref(),
        Ok("Error generating code snippet")
    );
}

#[test]
fn powershell_keeps_bruno_trailing_space_without_options() {
    assert_eq!(
        gen(&source("GET", "https://x.test/"), "Powershell-restmethod"),
        "$response = Invoke-RestMethod -Uri 'https://x.test/' -Method GET "
    );
}

#[test]
fn path_params_follow_interpolate_url_path_params() {
    let p = |name: &str, value: &str| f(name, value);
    let url = "http://a.test/u/:id/Fn(a=:x,b=:y)/x(:id/:blank?q=:id";
    let params = [p("id", "7"), p("x", "1"), p("y", "2"), p("blank", "  ")];
    assert_eq!(
        substitute_path(url, &params, str::to_owned),
        // `x(:id` is no OData segment, a blank value is left, and the query
        // is not touched.
        "http://a.test/u/7/Fn(a=1,b=2)/x(:id/:blank?q=:id"
    );
    let disabled = [Field {
        enabled: false,
        ..p("id", "7")
    }];
    assert_eq!(
        substitute_path("http://a.test/:id", &disabled, str::to_owned),
        "http://a.test/:id"
    );
    assert_eq!(with_default_scheme("https://a"), "https://a");
    assert_eq!(with_default_scheme("a.test/x"), "http://a.test/x");
}
