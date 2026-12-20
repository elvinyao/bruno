//! QA B11: Generate Code checks. HAR expectations below were produced by
//! running Bruno's own `buildHar` (packages/bruno-common/src/generate-code/
//! har/index.ts) under node with lodash and faker stubbed; HTTPSnippet itself
//! is not in the repo, so snippet-level checks are limited to what Bruno's
//! layer decides (URL swap, cookies, curl flags) plus shell/language
//! well-formedness.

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

fn off(name: &str, value: &str) -> Field {
    Field {
        enabled: false,
        ..f(name, value)
    }
}

fn src(method: &str, url: &str) -> Source {
    Source {
        method: method.into(),
        url: url.into(),
        body_type: "none".into(),
        auth_type: "none".into(),
        ..Default::default()
    }
}

fn vars() -> BTreeMap<String, String> {
    [
        ("host", "https://h.test"),
        ("tok", "T\"1\n"),
        ("user", "u:1"),
        ("pw", "p ä"),
        ("n", "x\"y\\z\n"),
        ("hdr", "X-From-Var"),
        ("q", "a b&c"),
        ("num", "7"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

fn lang(name: &str) -> &'static Language {
    LANGUAGES.iter().find(|l| l.name == name).unwrap()
}

fn har(source: &Source, interpolate: bool) -> Har {
    Har::build(source, &vars(), interpolate, lang("Python-requests")).unwrap()
}

fn headers(h: &Har) -> Vec<(String, String)> {
    h.headers
        .iter()
        .map(|(k, v)| (k.to_owned(), v.clone()))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn query(h: &Har) -> Vec<(String, String)> {
    h.query
        .iter()
        .flat_map(|(k, v)| {
            v.values()
                .into_iter()
                .map(|x| (k.to_owned(), x.to_owned()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn qa_headers_enabled_interpolated_and_implicit_content_type_like_js() {
    let mut s = src("GET", "https://a.test/x");
    s.headers = vec![
        f("{{hdr}}", "{{tok}}"),
        off("Off", "1"),
        f("content-type", "text/csv"),
        f("X-Empty", ""),
    ];
    s.body_type = "json".into();
    s.body = "{}".into();
    assert_eq!(
        headers(&har(&s, true)),
        pairs(&[
            ("X-From-Var", "T\"1\n"),
            ("content-type", "text/csv"),
            ("X-Empty", "")
        ])
    );
    assert_eq!(
        headers(&har(&s, false)),
        pairs(&[
            ("{{hdr}}", "{{tok}}"),
            ("content-type", "text/csv"),
            ("X-Empty", "")
        ])
    );
    // No body: no implicit Content-Type.
    let none = src("DELETE", "https://a.test/x");
    assert!(headers(&har(&none, true)).is_empty());
    assert_eq!(har(&none, true).post.text, None);
}

#[test]
fn qa_auth_headers_like_js() {
    let mut s = src("GET", "https://a.test/x");
    s.auth_type = "basic".into();
    s.auth = vec![f("username", "{{user}}"), f("password", "{{pw}}")];
    assert_eq!(
        headers(&har(&s, true)),
        pairs(&[("Authorization", "Basic dToxOnAgw6Q=")])
    );
    assert_eq!(
        headers(&har(&s, false)),
        pairs(&[("Authorization", "Basic e3t1c2VyfX06e3twd319")])
    );
    s.auth_type = "bearer".into();
    s.auth = vec![f("token", "{{tok}}")];
    assert_eq!(
        headers(&har(&s, true)),
        pairs(&[("Authorization", "Bearer T\"1\n")])
    );
    assert_eq!(
        headers(&har(&s, false)),
        pairs(&[("Authorization", "Bearer {{tok}}")])
    );
    // apikey with an empty value: nothing in the query, an empty header.
    s.auth_type = "apikey".into();
    s.auth = vec![f("key", "k"), f("value", ""), f("placement", "queryparams")];
    let h = har(&s, true);
    assert!(headers(&h).is_empty() && query(&h).is_empty());
    s.auth = vec![f("key", "k"), f("value", ""), f("placement", "header")];
    assert_eq!(headers(&har(&s, true)), pairs(&[("k", "")]));
    // OAuth2 with an empty prefix: the bare token.
    s.auth_type = "oauth2".into();
    s.auth = vec![f("token_placement", "header"), f("token_header_prefix", "")];
    assert_eq!(
        headers(&har(&s, true)),
        pairs(&[("Authorization", "<access_token>")])
    );
}

#[test]
fn qa_text_xml_sparql_bodies_like_js() {
    let mut s = src("POST", "https://a.test/x");
    s.body_type = "text".into();
    s.body = "v={{n}} {{missing}}".into();
    assert_eq!(har(&s, true).post.text(), "v=x\"y\\z\n {{missing}}");
    assert_eq!(har(&s, false).post.text(), "v={{n}} {{missing}}");
    s.body_type = "xml".into();
    s.body = "<a>{{n}}</a>".into();
    let h = har(&s, true);
    assert_eq!(h.post.text(), "<a>x\"y\\z\n</a>");
    assert_eq!(h.post.mime, "application/xml");
    s.body_type = "sparql".into();
    s.body = "SELECT {{n}}".into();
    let h = har(&s, true);
    assert_eq!(h.post.text(), "SELECT x\"y\\z\n");
    assert_eq!(
        headers(&h),
        pairs(&[("Content-Type", "application/sparql-query")])
    );
}

#[test]
fn qa_json_body_numbers_and_order_like_js() {
    let mut s = src("PUT", "https://a.test/u");
    s.body_type = "json".into();
    s.body = r#"{"f": 1.0, "z": -0, "d": 1, "d": 2, "u": "\u00e9\ud83d\ude00", "s": 1.5e-7, "k": {"2": 1, "1": 2, "b": 3}}"#.into();
    assert_eq!(
        har(&s, true).post.text(),
        "{\n  \"f\": 1,\n  \"z\": 0,\n  \"d\": 2,\n  \"u\": \"é😀\",\n  \"s\": 1.5e-7,\n  \"k\": {\n    \"1\": 2,\n    \"2\": 1,\n    \"b\": 3\n  }\n}"
    );
    // Not interpolated: the body is left exactly as typed.
    assert_eq!(har(&s, false).post.text(), s.body);
}

#[test]
#[ignore = "D12: kept Rust behaviour; JS JSON.parse rounds integers past 2^53 (12345678901234567890 -> 12345678901234567000), Rust keeps every digit"]
fn qa_json_body_big_integer_rounds_like_js() {
    let mut s = src("PUT", "https://a.test/u");
    s.body_type = "json".into();
    s.body = r#"{"big": 12345678901234567890, "i": 9007199254740993}"#.into();
    assert_eq!(
        har(&s, true).post.text(),
        "{\n  \"big\": 12345678901234567000,\n  \"i\": 9007199254740992\n}"
    );
}

#[test]
#[ignore = "D12: kept Rust behaviour; JS JSON.parse turns 1e400 into Infinity and prints null, Rust keeps the number as typed and leaves the body unformatted"]
fn qa_json_body_overflowing_number_like_js() {
    let mut s = src("PUT", "https://a.test/u");
    s.body_type = "json".into();
    s.body = r#"{"e": 1e400}"#.into();
    assert_eq!(har(&s, true).post.text(), "{\n  \"e\": null\n}");
}

#[test]
#[ignore = "D12: kept Rust behaviour; JS buildHar splices a variable value with a quote into a JSON body unescaped (invalid JSON), Rust JSON-escapes it and pretty-prints"]
fn qa_json_body_variable_with_quote_like_js() {
    let mut s = src("PUT", "https://a.test/u");
    s.body_type = "json".into();
    s.body = "{\"n\": \"{{n}}\"}".into();
    assert_eq!(har(&s, true).post.text(), "{\"n\": \"x\"y\\z\n\"}");
}

#[test]
fn qa_json_body_invalid_after_interpolation_stays_text() {
    let mut s = src("PUT", "https://a.test/u");
    s.body_type = "json".into();
    s.body = "{\"a\": 1, // c\n}".into();
    let h = har(&s, true);
    assert_eq!(h.post.text(), "{\"a\": 1, // c\n}");
    // HTTPSnippet's prepare turns an unparsable JSON body into text/plain.
    assert_eq!(h.post.mime, "text/plain");
    assert_eq!(
        h.header("Content-Type"),
        Some("application/json"),
        "the header keeps the body mode's type"
    );
}

#[test]
fn qa_form_body_like_js() {
    let mut s = src("POST", "https://a.test/x");
    s.body_type = "formUrlEncoded".into();
    s.form = vec![
        f("{{hdr}}", "{{q}}"),
        off("off", "{{q}}"),
        f("sp ace", "~!*'()"),
    ];
    let h = har(&s, true);
    assert_eq!(
        h.post.text(),
        "%7B%7Bhdr%7D%7D=a+b%26c&sp+ace=%7E%21*%27%28%29"
    );
    let raw = har(&s, false);
    assert_eq!(
        raw.post.text(),
        "%7B%7Bhdr%7D%7D=%7B%7Bq%7D%7D&sp+ace=%7E%21*%27%28%29"
    );
    let params: Vec<(String, String)> = h
        .post
        .params
        .clone()
        .unwrap()
        .into_iter()
        .map(|p| (p.name, p.value))
        .collect();
    assert_eq!(params, pairs(&[("{{hdr}}", "a b&c"), ("sp ace", "~!*'()")]));
}

#[test]
fn qa_graphql_bodies_like_js() {
    let mut s = src("POST", "https://a.test/x");
    s.body_type = "graphql".into();
    s.graphql_query = "query { a(x: \"{{n}}\") }".into();
    s.graphql_variables = "  ".into();
    assert_eq!(
        har(&s, true).post.text(),
        "{\"query\":\"query { a(x: \\\"x\\\"y\\\\z\\n\\\") }\"}"
    );
    assert_eq!(
        har(&s, false).post.text(),
        "{\"query\":\"query { a(x: \\\"{{n}}\\\") }\"}"
    );
    s.graphql_query = "q".into();
    s.graphql_variables = "{\"a\": {{n}} }".into();
    assert_eq!(
        har(&s, false).post.text(),
        "{\"query\":\"q\",\"variables\":\"{\\\"a\\\": {{n}} }\"}"
    );
    s.graphql_variables = "{\"a\": \"{{n}}\"}".into();
    assert_eq!(
        har(&s, false).post.text(),
        "{\"query\":\"q\",\"variables\":{\"a\":\"{{n}}\"}}"
    );
}

#[test]
#[ignore = "D12: kept Rust behaviour; JS splices a variable value with a quote into GraphQL variables unescaped, so they are sent as a string, Rust escapes it and sends an object"]
fn qa_graphql_variables_with_quoted_value_like_js() {
    let mut s = src("POST", "https://a.test/x");
    s.body_type = "graphql".into();
    s.graphql_query = "q".into();
    s.graphql_variables = "{\"a\": \"{{n}}\"}".into();
    assert_eq!(
        har(&s, true).post.text(),
        "{\"query\":\"q\",\"variables\":\"{\\\"a\\\": \\\"x\\\"y\\\\z\\n\\\"}\"}"
    );
}

#[test]
fn qa_file_body_falls_back_to_first_file_like_js() {
    let mut s = src("PUT", "https://a.test/x");
    s.body_type = "file".into();
    s.binary = vec![
        BinaryFile {
            file_path: "/a.png".into(),
            content_type: "image/png".into(),
            selected: false,
        },
        BinaryFile {
            file_path: "/b.bin".into(),
            content_type: String::new(),
            selected: false,
        },
    ];
    let h = har(&s, true);
    assert_eq!(h.post.mime, "image/png");
    assert_eq!(h.post.text(), "/a.png");
    assert_eq!(
        headers(&h),
        pairs(&[("Content-Type", "application/octet-stream")])
    );
}

#[test]
fn qa_query_params_like_js() {
    let mut s = src("GET", "https://a.test/x?a=1&b={{q}}");
    s.params = vec![
        f("a", "1"),
        f("b", "{{q}}"),
        off("off", "1"),
        f("{{hdr}}", "v"),
    ];
    assert_eq!(
        query(&har(&s, true)),
        pairs(&[("a", "1"), ("b", "a b&c"), ("X-From-Var", "v")])
    );
    assert_eq!(
        query(&har(&s, false)),
        pairs(&[("a", "1"), ("b", "{{q}}"), ("{{hdr}}", "v")])
    );
}

#[test]
fn qa_query_fallback_from_url_like_js() {
    let s = src("GET", "https://a.test/x?a=1&b&=c&d=e=f&a=2");
    assert_eq!(
        query(&har(&s, true)),
        pairs(&[("a", "1"), ("a", "2"), ("b", ""), ("d", "e=f")])
    );
}

#[test]
fn qa_query_fallback_keeps_bare_names_and_inner_equals() {
    let s = src("GET", "https://a.test/x?a=1&b&d=e=f&a=2");
    let h = har(&s, true);
    assert_eq!(h.query_len, 4);
    assert_eq!(
        h.query.get("a"),
        Some(&QVal::Many(vec!["1".into(), "2".into()]))
    );
    assert_eq!(h.query.get("b"), Some(&QVal::One(String::new())));
    assert_eq!(h.query.get("d"), Some(&QVal::One("e=f".into())));
}

#[test]
fn qa_multipart_text_interpolated_only_when_text() {
    let mut s = src("POST", "https://a.test/x");
    s.body_type = "multipartForm".into();
    s.multipart = vec![
        MultipartField {
            name: "t".into(),
            value: MultipartValue::Text("{{n}}".into()),
            content_type: String::new(),
            enabled: true,
        },
        MultipartField {
            name: "off".into(),
            value: MultipartValue::Text("x".into()),
            content_type: String::new(),
            enabled: false,
        },
        MultipartField {
            name: "f".into(),
            value: MultipartValue::Files(vec!["/d/{{n}}.txt".into()]),
            content_type: String::new(),
            enabled: true,
        },
    ];
    let h = har(&s, true);
    let params = h.post.params.clone().unwrap();
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].value, "x\"y\\z\n");
    assert_eq!(params[1].file_name.as_deref(), Some("/d/{{n}}.txt"));
    assert_eq!(
        h.header("content-type"),
        Some("multipart/form-data; boundary=---011000010111000001101001")
    );
    assert!(h
        .post
        .text()
        .ends_with("-----011000010111000001101001--\r\n"));
}

fn gen(source: &Source, name: &str, interpolate: bool) -> Result<String, Problem> {
    generate(source, &vars(), interpolate, lang(name))
}

fn curl_url(snippet: &str) -> &str {
    snippet
        .lines()
        .find_map(|l| l.trim().strip_prefix("--url "))
        .unwrap_or_default()
        .trim_end_matches(" \\")
}

fn with_params(url: &str, params: &[(&str, &str)]) -> Source {
    let mut s = src("GET", url);
    s.params = params.iter().map(|(k, v)| f(k, v)).collect();
    s
}

#[test]
fn qa_url_encode_toggle_matches_bruno_encode_url() {
    // encodedUrl / rawUrl as JS buildHar returns them for these URLs.
    let mut s = with_params(
        "https://a.test/a b/%2F/ü?x=a b&y=%20&z=ü&w=a+b#frag",
        &[("x", "a b"), ("y", "%20"), ("z", "ü"), ("w", "a+b#frag")],
    );
    s.encode_url = true;
    assert_eq!(
        curl_url(&gen(&s, "Shell-curl", false).unwrap()),
        "'https://a.test/a%20b/%2F/%C3%BC?x=a%20b&y=%2520&z=%C3%BC&w=a%2Bb%23frag'"
    );
    s.encode_url = false;
    assert_eq!(
        curl_url(&gen(&s, "Shell-curl", false).unwrap()),
        "'https://a.test/a b/%2F/ü?x=a b&y=%20&z=ü&w=a+b#frag'"
    );
    let mut s = with_params(
        "https://a.test/p?redirect=https://o.test/cb?k=v&e=",
        &[("redirect", "https://o.test/cb?k=v"), ("e", "")],
    );
    s.encode_url = true;
    assert_eq!(
        curl_url(&gen(&s, "Shell-curl", false).unwrap()),
        "'https://a.test/p?redirect=https%3A%2F%2Fo.test%2Fcb%3Fk%3Dv&e='"
    );
    // Placeholders survive the encoding when not interpolated.
    let mut s = with_params(
        "https://a.test/{{seg}}/x?t={{tok}}&a=b c",
        &[("t", "{{tok}}"), ("a", "b c")],
    );
    s.encode_url = true;
    assert_eq!(
        curl_url(&gen(&s, "Shell-curl", false).unwrap()),
        "'https://a.test/{{seg}}/x?t={{tok}}&a=b%20c'"
    );
}

#[test]
fn qa_url_scheme_and_host_are_lowercased_path_kept() {
    let s = with_params("HTTPS://A.Test:8443/X?Y=Z", &[("Y", "Z")]);
    let curl = gen(&s, "Shell-curl", false).unwrap();
    assert_eq!(curl_url(&curl), "'https://a.test:8443/X?Y=Z'");
    let py = gen(&s, "Python-python3", false).unwrap();
    assert!(
        py.contains("http.client.HTTPSConnection(\"a.test:8443\")"),
        "{py}"
    );
    let ipv6 = with_params("https://[::1]:8080/x?y=1", &[("y", "1")]);
    let go = gen(&ipv6, "Go", false).unwrap();
    assert!(go.contains("url := \"https://[::1]:8080/x?y=1\""), "{go}");
}

#[test]
fn qa_schemeless_url_with_interpolation_gets_http_like_js() {
    let s = src("GET", "api.example.com/x");
    let curl = gen(&s, "Shell-curl", true).expect("JS makes a snippet");
    assert_eq!(curl_url(&curl), "http://api.example.com/x");
}

#[test]
fn qa_schemeless_host_port_with_interpolation_like_js() {
    let s = src("GET", "localhost:6000/x");
    let curl = gen(&s, "Shell-curl", true).expect("JS makes a snippet");
    assert_eq!(curl_url(&curl), "http://localhost:6000/x");
}

#[test]
fn qa_invalid_url_message_shows_prefixed_url_like_js() {
    let mut s = src("PUT", "{{base}}/users/:id");
    s.path_params = vec![f("id", "{{uid}}")];
    assert_eq!(
        generate(&s, &BTreeMap::new(), true, lang("Shell-curl")),
        Err(Problem::InvalidUrl("http://{{base}}/users/{{uid}}".into()))
    );
}

#[test]
fn qa_disabled_path_param_is_not_substituted() {
    let mut s = src("GET", "https://a.test/u/:id");
    s.path_params = vec![off("id", "42")];
    let curl = gen(&s, "Shell-curl", true).unwrap();
    assert_eq!(curl_url(&curl), "https://a.test/u/:id");
}

#[test]
fn qa_odata_path_param_is_substituted_like_js() {
    let mut s = src("GET", "https://a.test/Users(:id)/x");
    s.path_params = vec![f("id", "7")];
    let curl = gen(&s, "Shell-curl", true).unwrap();
    assert_eq!(curl_url(&curl), "'https://a.test/Users(7)/x'");
}

#[test]
fn qa_path_param_value_kept_raw_and_empty_value_left() {
    let mut s = src("GET", "https://a.test/u/:id/:empty?y=1");
    s.params = vec![f("y", "1")];
    s.path_params = vec![f("id", "{{q}}"), f("empty", "")];
    let curl = gen(&s, "Shell-curl", true).unwrap();
    // JS: interpolateUrlPathParams(..., { raw: true }) -> value as is.
    assert_eq!(curl_url(&curl), "'https://a.test/u/a b&c/:empty?y=1'");
}

/// Brackets outside string literals balance, and every literal closes.
/// `quotes` lists the characters that open a literal in that language.
fn balanced(code: &str, quotes: &[char]) -> Result<(), String> {
    let mut stack: Vec<char> = Vec::new();
    let mut chars = code.chars().peekable();
    let mut line = 1;
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        if quotes.contains(&c) {
            let open_line = line;
            let mut closed = false;
            while let Some(d) = chars.next() {
                if d == '\n' {
                    line += 1;
                }
                if d == '\\' {
                    chars.next();
                    continue;
                }
                if d == c {
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err(format!("unclosed {c} from line {open_line}"));
            }
            continue;
        }
        match c {
            '(' | '[' | '{' => stack.push(c),
            ')' | ']' | '}' => {
                let want = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                if stack.pop() != Some(want) {
                    return Err(format!("unbalanced {c} at line {line}"));
                }
            }
            _ => {}
        }
    }
    if stack.is_empty() {
        Ok(())
    } else {
        Err(format!("unclosed {stack:?}"))
    }
}

fn quote_chars(language: &Language) -> &'static [char] {
    match language.target {
        // Shell words and the HTTP message have no bracket grammar.
        "shell" | "http" => &[],
        // `'` is a char literal or a type variable / apostrophe there.
        "c" | "csharp" | "go" | "java" | "kotlin" | "swift" | "objc" | "ocaml" | "clojure"
        | "crystal" => &['"'],
        _ => &['"', '\''],
    }
}

/// Values that HTTPSnippet's converters render without any escaping
/// trouble: no quotes, backslashes or newlines.
const SAFE: &str = "ünï 日本 😀 $HOME ${x} #{y} %s {z} @a: b/c?d=e&f [g] (h)";

fn bodies(value: &str) -> Vec<Source> {
    let base = |method: &str, body_type: &str| Source {
        method: method.into(),
        url: "https://api.test/p/a b?q=x y&s=ü".into(),
        params: vec![f("q", "x y"), f("s", "ü")],
        headers: vec![f("X-Value", value), f("Accept", "*/*")],
        body_type: body_type.into(),
        auth_type: "none".into(),
        ..Default::default()
    };
    let mut out = vec![base("GET", "none")];
    let mut s = base("POST", "text");
    s.body = value.into();
    out.push(s);
    let mut s = base("POST", "json");
    s.body = serde_json::json!({"msg": value, "n": 1, "arr": [true, null, 1.5], "o": {"k": value}})
        .to_string();
    out.push(s);
    let mut s = base("PUT", "formUrlEncoded");
    s.form = vec![
        f("msg", value),
        f("a b", "1&2=3"),
        f("dup", "1"),
        f("dup", "2"),
    ];
    out.push(s);
    let mut s = base("POST", "multipartForm");
    s.multipart = vec![
        MultipartField {
            name: "msg".into(),
            value: MultipartValue::Text(value.into()),
            content_type: String::new(),
            enabled: true,
        },
        MultipartField {
            name: "file".into(),
            value: MultipartValue::Files(vec!["/tmp/a b.txt".into()]),
            content_type: String::new(),
            enabled: true,
        },
    ];
    out.push(s);
    let mut s = base("POST", "graphql");
    s.graphql_query = "query { me { id } }".into();
    s.graphql_variables = serde_json::json!({ "msg": value }).to_string();
    out.push(s);
    let mut s = base("PATCH", "file");
    s.binary = vec![BinaryFile {
        file_path: "/tmp/b c.bin".into(),
        content_type: String::new(),
        selected: true,
    }];
    out.push(s);
    out
}

#[test]
fn qa_every_target_is_balanced_on_safe_values() {
    let mut problems = Vec::new();
    for body in bodies(SAFE) {
        for language in &LANGUAGES {
            let code = generate(&body, &vars(), true, language).unwrap();
            assert!(!code.is_empty(), "{} {}", language.name, body.body_type);
            if let Err(e) = balanced(&code, quote_chars(language)) {
                problems.push(format!("{} / {}: {e}", language.name, body.body_type));
            }
        }
    }
    // PHP-guzzle's multipart option has no trailing comma before 'headers'
    // in HTTPSnippet 3.0.10 too; brackets still balance.
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn qa_safe_values_reach_every_target_unchanged() {
    // With nothing to escape, the header value shows verbatim everywhere
    // (HTTP and wget too).
    for language in &LANGUAGES {
        let mut s = bodies(SAFE).remove(0);
        s.method = "POST".into();
        let code = generate(&s, &vars(), true, language).unwrap();
        if code == "Method not supported" || code.ends_with("Method not supported") {
            continue;
        }
        assert!(code.contains(SAFE), "{}:\n{code}", language.name);
    }
}

#[test]
fn qa_double_quoted_targets_escape_quotes_and_backslashes() {
    let value = "a 'single' \"double\" back\\slash `tick` $x";
    let mut s = bodies(value).remove(1);
    s.headers = vec![f("X-Value", value)];
    let escaped = "\"a 'single' \\\"double\\\" back\\\\slash `tick` $x\"";
    for name in [
        "Go",
        "C",
        "Java-okhttp",
        "Java-unirest",
        "Java-asynchttp",
        "Java-nethttp",
        "Kotlin",
        "C#-httpclient",
        "C#-restsharp",
        "PHP-curl",
        "Ruby",
        "Crystal",
        "OCaml",
        "R",
    ] {
        let code = gen(&s, name, true).unwrap();
        assert!(code.contains(escaped), "{name}:\n{code}");
    }
    // Shell quoting: '\'' for each apostrophe.
    let curl = gen(&s, "Shell-curl", true).unwrap();
    assert!(
        curl.contains("--data 'a '\\''single'\\'' \"double\" back\\slash `tick` $x'"),
        "{curl}"
    );
    // PowerShell headers escape with backticks.
    let ps = gen(&s, "Powershell-restmethod", true).unwrap();
    assert!(
        ps.contains(
            "$headers.Add(\"X-Value\", \"a 'single' `\"double`\" back\\slash ``tick`` $x\")"
        ),
        "{ps}"
    );
    // Python http.client payload is JSON.stringify'd.
    let py = gen(&s, "Python-python3", true).unwrap();
    assert!(py.contains(&format!("payload = {escaped}")), "{py}");
}

#[test]
fn qa_strange_requests_never_panic() {
    let long = "x".repeat(200_000);
    let urls = [
        "https://a.test",
        "https://a.test/",
        "https://a.test?",
        "https://a.test/#",
        "https://a.test:0/x",
        "https://[::1]/x",
        "https://u:p@a.test/x?",
        "https://a.test/%zz/%/x?%=%&&&=",
        "https://a.test/ü/😀?😀=😀",
        "{{host}}",
        "{{host}}/x?y={{q}}",
        "http://{{missing}}:{{port}}/x",
        "https://a.test/:id/:id/:",
    ];
    let methods = ["GET", "get", "PROPFIND", "M-SEARCH", "", "HEAD", "OPTIONS"];
    let mut sources = Vec::new();
    for url in urls {
        for method in methods {
            let mut s = src(method, url);
            s.headers = vec![f("", "v"), f("X-Crlf", "a\r\nb: c"), f("cookie", "a=1")];
            s.path_params = vec![f("id", "1/2"), f("", "e")];
            sources.push(s);
        }
    }
    for mut body in bodies("x\u{0}\u{7}\u{2028}\u{feff}y") {
        body.headers.push(f("Content-Type", ""));
        sources.push(body);
    }
    let mut big = src("POST", "https://a.test/x");
    big.body_type = "text".into();
    big.body = long.clone();
    big.headers = (0..200)
        .map(|i| f(&format!("H{i}"), &long[..100]))
        .collect();
    sources.push(big);
    for s in &sources {
        for language in &LANGUAGES {
            for interpolate in [true, false] {
                let _ = generate(s, &vars(), interpolate, language);
            }
        }
    }
}
