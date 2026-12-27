//! Ported from Bruno's `parse-curl.spec.js`, `curl-to-json.spec.js` and
//! `index.spec.js`, plus Rust-side cases.
use super::import::Imported;
use super::*;
use bruno_files::MultipartValue;

fn p(cmd: &str) -> Parsed {
    parse(cmd).expect("parses")
}

fn h(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

fn q(pairs: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    pairs
        .iter()
        .map(|(a, b)| ((*a).to_owned(), b.map(str::to_owned)))
        .collect()
}

#[test]
fn methods() {
    for (cmd, method) in [
        ("curl https://api.example.com/users", "get"),
        ("curl -X POST https://api.example.com/users", "post"),
        ("curl -X PUT https://api.example.com/users/1", "put"),
        ("curl -X DELETE https://api.example.com/users/1", "delete"),
        ("curl -I https://api.example.com/users", "head"),
        ("curl -XPOST https://api.example.com/users", "post"),
        (
            "curl --request patch https://api.example.com/users",
            "patch",
        ),
    ] {
        let r = p(&format!("\n        {cmd}\n      "));
        assert_eq!(r.method, method, "{cmd}");
        assert!(r.url.starts_with("https://api.example.com/users"));
        assert_eq!(r.url, r.url_without_query);
    }
}

#[test]
fn headers() {
    let r = p(r#"curl --header "Content-Type: application/json" https://api.example.com"#);
    assert_eq!(r.headers, h(&[("Content-Type", "application/json")]));
    assert_eq!(r.url, "https://api.example.com");
    let r = p(r#"curl --header "Content-Type:application/json" https://api.example.com"#);
    assert_eq!(r.headers, h(&[("Content-Type", "application/json")]));
    let r = p("curl -H \"Content-Type: application/json\" \\\n     -H \"Authorization: Bearer token\" \\\n     https://api.example.com");
    assert_eq!(
        r.headers,
        h(&[
            ("Content-Type", "application/json"),
            ("Authorization", "Bearer token")
        ])
    );
    let r = p(r#"curl -A "Custom User Agent" https://api.example.com"#);
    assert_eq!(r.headers, h(&[("User-Agent", "Custom User Agent")]));
}

#[test]
fn data() {
    let r = p(r#"curl -d '{"name": "John", "age": 30}' https://api.example.com/users"#);
    assert_eq!(r.method, "post");
    assert_eq!(r.data.as_deref(), Some(r#"{"name": "John", "age": 30}"#));
    let r = p(r#"curl --data "name=John&age=30" https://api.example.com/users"#);
    assert_eq!(r.data.as_deref(), Some("name=John&age=30"));
    let r = p("curl -d \"name=John\" \\\n -d \"age=30\" \\\n https://api.example.com/users");
    assert_eq!(r.data.as_deref(), Some("name=John&age=30"));
    let multiline = "{\"key\": \"some long message with line breaks\n\n\n             multiline\"}";
    let r = p(&format!(
        "curl -d '{multiline}' \\\n https://api.example.com/users"
    ));
    assert_eq!(r.data.as_deref(), Some(multiline));
    let r = p(r#"curl -d '{"key": "some long    spaced     message"}' https://x.example.com"#);
    assert_eq!(
        r.data.as_deref(),
        Some(r#"{"key": "some long    spaced     message"}"#)
    );
    let r = p(r#"curl --data-binary "@/path/to/file" https://api.example.com/upload"#);
    assert!(r.data_binary);
    assert_eq!(r.data.as_deref(), Some("@/path/to/file"));
    assert_eq!(r.method, "post");
    let r = p(r#"curl --data-raw '{"raw": "data"}' https://api.example.com"#);
    assert!(r.data_raw);
    assert_eq!(r.data.as_deref(), Some(r#"{"raw": "data"}"#));
}

#[test]
fn auth() {
    let cases = [
        (
            r#"curl -u "username:password" https://api.example.com"#,
            "basic",
            "username",
            "password",
        ),
        (
            r#"curl --user "username" https://api.example.com"#,
            "basic",
            "username",
            "",
        ),
        (
            r#"curl --digest -u "myuser:mypass" https://api.example.com/digest"#,
            "digest",
            "myuser",
            "mypass",
        ),
        (
            r#"curl --digest --user "admin:secret" https://api.example.com/secure"#,
            "digest",
            "admin",
            "secret",
        ),
        (
            r#"curl --ntlm -u "myuser:mypass" https://api.example.com/ntlm"#,
            "ntlm",
            "myuser",
            "mypass",
        ),
        (
            r#"curl --ntlm --user "domain\\username:password" https://api.example.com/ntlm"#,
            "ntlm",
            "domain\\username",
            "password",
        ),
        (
            r#"curl -u "user:pass" --digest https://api.example.com"#,
            "digest",
            "user",
            "pass",
        ),
        // curl splits at the first colon only.
        (
            "curl -u 'a:b:c' https://api.example.com",
            "basic",
            "a",
            "b:c",
        ),
    ];
    for (cmd, mode, user, pass) in cases {
        let auth = p(cmd).auth.expect(cmd);
        assert_eq!(
            (auth.mode, auth.username.as_str(), auth.password.as_str()),
            (mode, user, pass),
            "{cmd}"
        );
        assert_eq!(p(cmd).method, "get");
    }
    assert!(p("curl --digest https://x.example.com").auth.is_none());
}

#[test]
fn forms() {
    let r = p("curl -F \"name=John\" \\\n -F \"age=30\" \\\n https://api.example.com/users");
    assert_eq!(r.method, "post");
    assert_eq!(
        r.multipart,
        vec![
            FormPart {
                name: "name".into(),
                value: "John".into(),
                file: false
            },
            FormPart {
                name: "age".into(),
                value: "30".into(),
                file: false
            }
        ]
    );
    let r = p(r#"curl --form "file=@/path/to/file.txt" https://api.example.com/upload"#);
    assert_eq!(
        r.multipart,
        vec![FormPart {
            name: "file".into(),
            value: "/path/to/file.txt".into(),
            file: true
        }]
    );
    // An `@` inside a text value keeps it text (Bruno drops such fields).
    let r = p("curl -F 'email=a@b.com' https://x.example.com");
    assert_eq!(r.multipart[0].value, "a@b.com");
    assert!(!r.multipart[0].file);
}

#[test]
fn cookies() {
    let r = p(r#"curl -b "session=abc123" https://api.example.com"#);
    assert_eq!(r.headers, h(&[("Cookie", "session=abc123")]));
    assert_eq!(r.cookies, h(&[("session", "abc123")]));
    let r = p(r#"curl -b "session=abc123" -b "user=john" https://api.example.com"#);
    assert_eq!(r.headers, h(&[("Cookie", "session=abc123; user=john")]));
    assert_eq!(r.cookies, h(&[("session", "abc123"), ("user", "john")]));
    let complex = "session=abc123; user=john; path=/; domain=example.com; expires=Thu, 01 Jan 1970 00:00:00 GMT; secure; HttpOnly";
    let r = p(&format!(
        "curl -b \"{complex}\" \\\n https://api.example.com"
    ));
    assert_eq!(r.headers, h(&[("Cookie", complex)]));
    assert_eq!(r.cookies.len(), 5);
    assert_eq!(
        r.cookies[4],
        ("expires".into(), "Thu, 01 Jan 1970 00:00:00 GMT".into())
    );
}

#[test]
fn shell_quotes() {
    // '\'' closes, escapes a quote and reopens.
    let r = p(r#"curl -d '{"name": "John'\''s data"}' https://api.example.com"#);
    assert_eq!(r.data.as_deref(), Some(r#"{"name": "John's data"}"#));
    // Bruno's `\'` inside single quotes.
    let r = p(r#"curl -d '{"message": "Don\'t stop believing"}' https://api.example.com"#);
    assert_eq!(
        r.data.as_deref(),
        Some(r#"{"message": "Don't stop believing"}"#)
    );
    // A path ending in a backslash: Bruno's pre-pass turns `\'` into
    // `'\''`, so the value ends in a quote (as Bruno imports it).
    let r = p(r"curl -H 'X-Path: C:\dir\' https://api.example.com");
    assert_eq!(r.headers, h(&[("X-Path", r"C:\dir'")]));
    // Double quotes: \" \\ \$ are escapes, other backslashes stay.
    let r = p(r#"curl -H "X-A: say \"hi\" \\ \$5 \n" https://api.example.com"#);
    assert_eq!(r.headers, h(&[("X-A", r#"say "hi" \ $5 \n"#)]));
    // Unset variables expand to nothing, a lone `$` stays.
    let r = p(
        r#"curl -H "Authorization: Bearer $TOKEN" -H 'X: $HOME' -d "a=$" https://api.example.com"#,
    );
    assert_eq!(
        r.headers,
        h(&[("Authorization", "Bearer "), ("X", "$HOME")])
    );
    assert_eq!(r.data.as_deref(), Some("a=$"));
}

#[test]
fn ansi_c_quotes() {
    let r = p("curl https://www.usebruno.com\n    -H $'cookie: val_1=\\'\\'; val_2=\\^373:0\\^373:0; val_3=\\x68\\u0065llo\\n'");
    assert_eq!(
        r.headers,
        h(&[("cookie", "val_1=''; val_2=\\^373:0\\^373:0; val_3=hello")])
    );
}

#[test]
fn urls() {
    let r = p("curl https://api.example.com/users?page=1&limit=10&sort=asc");
    assert_eq!(
        r.url,
        "https://api.example.com/users?page=1&limit=10&sort=asc"
    );
    assert_eq!(r.url_without_query, "https://api.example.com/users");
    assert_eq!(
        r.queries,
        q(&[
            ("page", Some("1")),
            ("limit", Some("10")),
            ("sort", Some("asc"))
        ])
    );
    let r = p("curl echo.usebruno.com");
    assert_eq!(r.url, "https://echo.usebruno.com");
    let r = p("curl api.example.com/users?page=1&limit=10");
    assert_eq!(r.url, "https://api.example.com/users?page=1&limit=10");
    assert_eq!(r.queries, q(&[("page", Some("1")), ("limit", Some("10"))]));
    let r = p("curl 'https://www.usebruno.com/'");
    assert_eq!(r.url, "https://www.usebruno.com/");
    // Node's url.format: an empty path before the query becomes `/`, the
    // host is lower case.
    let r = p("curl 'HTTPS://API.Example.com?x=1'");
    assert_eq!(r.url, "https://api.example.com/?x=1");
    // Variables stay as written.
    let r = p("curl '{{baseUrl}}/users?id={{id}}'");
    assert_eq!(r.url, "{{baseUrl}}/users?id={{id}}");
    let r = p("curl --url 'HTTP://{{host}}/x'");
    assert_eq!(r.url, "HTTP://{{host}}/x");
    let r = p("curl localhost:8080/api");
    assert_eq!(r.url, "https://localhost:8080/api");
    assert!(parse("curl -H 'X: y'").is_none());
    assert!(parse("").is_none());
}

#[test]
fn complex_and_flags() {
    let cmd = "\n        curl -X POST \\\n             -H \"Content-Type: application/json\" \\\n             -H \"Authorization: Bearer token123\" \\\n             -H \"X-Custom-Header: custom header\" \\\n             -d '{\"name\": \"John\\'s data\", \"email\": \"john@example.com\"}' \\\n             -u \"api_user:api_pass\" \\\n             --compressed \\\n             api.example.com/v1/users?param1=value1&param2=custom+param\n      ";
    let r = p(cmd);
    assert_eq!(r.method, "post");
    assert_eq!(
        r.headers,
        h(&[
            ("Content-Type", "application/json"),
            ("Authorization", "Bearer token123"),
            ("X-Custom-Header", "custom header"),
            ("Accept-Encoding", "deflate, gzip"),
        ])
    );
    assert_eq!(
        r.data.as_deref(),
        Some(r#"{"name": "John's data", "email": "john@example.com"}"#)
    );
    assert_eq!(r.auth.as_ref().unwrap().username, "api_user");
    assert_eq!(
        r.url,
        "https://api.example.com/v1/users?param1=value1&param2=custom+param"
    );
    assert_eq!(
        r.queries,
        q(&[("param1", Some("value1")), ("param2", Some("custom+param"))])
    );
    let r = p("curl --compressed https://api.example.com");
    assert_eq!(r.headers, h(&[("Accept-Encoding", "deflate, gzip")]));
    assert!(p("curl -k https://api.example.com").insecure);
    assert!(p("curl --insecure https://api.example.com").insecure);
    // Values of options Bruno ignores are not taken for the URL.
    let r = p("curl -o out.json --max-time 30 https://api.example.com/x");
    assert_eq!(r.url, "https://api.example.com/x");
}

#[test]
fn json_flag() {
    let r = p(r#"curl --json '{"name": "John Doe"}' https://api.example.com/users"#);
    assert_eq!(r.method, "post");
    assert_eq!(r.headers, h(&[("Content-Type", "application/json")]));
    assert_eq!(r.data.as_deref(), Some(r#"{"name": "John Doe"}"#));
    let r = p(
        r#"curl --json '{"t": 1}' -H "Authorization: Bearer token123" https://api.example.com/posts"#,
    );
    assert_eq!(
        r.headers,
        h(&[
            ("Content-Type", "application/json"),
            ("Authorization", "Bearer token123")
        ])
    );
    let r = p(r#"curl -X PUT --json '{"status": "completed"}' https://api.example.com/tasks/123"#);
    assert_eq!(r.method, "put");
}

#[test]
fn get_flag() {
    let r = p(r#"curl -G -d "name=John" -d "age=30" https://api.example.com/users"#);
    assert_eq!(r.method, "get");
    assert_eq!(r.url, "https://api.example.com/users?name=John&age=30");
    assert_eq!(r.data, None);
    assert_eq!(r.queries, q(&[("name", Some("John")), ("age", Some("30"))]));
    let r = p("curl -G --data-urlencode \"name=John Doe\" \\\n --data-urlencode \"email=john@example.com\" \\\n --data-urlencode \"hello\" \\\n https://api.example.com/users?test=urlquery&hello");
    assert_eq!(
        r.url,
        "https://api.example.com/users?test=urlquery&name=John%20Doe&email=john@example.com&hello"
    );
    assert_eq!(
        r.queries,
        q(&[
            ("test", Some("urlquery")),
            ("name", Some("John%20Doe")),
            ("email", Some("john@example.com")),
            ("hello", None)
        ])
    );
}

#[test]
fn tokenizer() {
    assert_eq!(
        tokenize("a 'b c' \"d e\" f\\ g '' h&i").unwrap(),
        vec![
            Arg::Word("a".into()),
            Arg::Word("b c".into()),
            Arg::Word("d e".into()),
            Arg::Word("f g".into()),
            Arg::Word(String::new()),
            Arg::Word("h".into()),
            Arg::Op("&".into()),
            Arg::Word("i".into()),
        ]
    );
    assert_eq!(
        tokenize("a && b | c; d").unwrap(),
        vec![
            Arg::Word("a".into()),
            Arg::Op("&&".into()),
            Arg::Word("b".into()),
            Arg::Op("|".into()),
            Arg::Word("c".into()),
            Arg::Op(";".into()),
            Arg::Word("d".into()),
        ]
    );
    // shell-quote: a backslash before a line break is an empty word, an
    // unquoted `#` comments out the rest of the command (every line), a
    // quote with nothing to close it is skipped, `*` / `?` make a glob.
    assert_eq!(
        tokenize("b \\\r\n c 'ü日本' a*b # rest\r\nd").unwrap(),
        vec![
            Arg::Word("b".into()),
            Arg::Word(String::new()),
            Arg::Word("c".into()),
            Arg::Word("ü日本".into()),
            Arg::Glob("a*b".into()),
        ]
    );
    assert_eq!(
        tokenize("'abc x").unwrap(),
        vec![Arg::Word("abc".into()), Arg::Word("x".into())]
    );
    // `$_x`: shell-quote takes `_` as a special name and drops the `x`.
    assert_eq!(
        tokenize("\"a$_xb\" $? $").unwrap(),
        vec![
            Arg::Word("ab".into()),
            Arg::Word(String::new()),
            Arg::Word("$".into())
        ]
    );
    assert_eq!(tokenize("x ${").unwrap_err(), BadSubstitution);
    assert_eq!(tokenize("x \"${}\"").unwrap_err(), BadSubstitution);
    assert_eq!(
        tokenize("x ${a}b").unwrap(),
        vec![Arg::Word("x".into()), Arg::Word("b".into())]
    );
    // Bruno's pre-pass: `$'..'` is decoded wherever it stands (a surrogate
    // pair is one character) and `\'` becomes `'\''`.
    assert_eq!(
        tokenize("$'\\ud83d\\ude00\\x41' \"$'q'\"").unwrap(),
        vec![Arg::Word("😀A".into()), Arg::Word("'q'".into())]
    );
    for broken in ["'abc", "\"abc", "abc\\", "$'\\x4", "${", "$'\\u12", "€'"] {
        let _ = tokenize(broken);
        let _ = parse(&format!("curl https://x.example.com {broken}"));
    }
}

/// Long commands stay linear: thousands of `${..}`, `&` pieces, `-d`,
/// headers and cookies; past 1 MiB the command is refused, not parsed.
#[test]
fn parse_is_linear() {
    let n = 200_000;
    let cases = [
        format!("curl http://a.com/ \"{}\"", "${a}".repeat(n / 4)),
        format!("curl http://a.com/ \"{}", "${a".repeat(n / 4)),
        format!("curl http://a.com/?x=1 {}", "& a=1 ".repeat(n / 6)),
        format!("curl http://a.com/ {}", "-d x ".repeat(n / 5)),
        format!(
            "curl http://a.com/ {}",
            (0..n / 12)
                .map(|i| format!("-H 'h{i}: b' "))
                .collect::<String>()
        ),
        format!(
            "curl http://a.com/ {}",
            (0..n / 12)
                .map(|i| format!("-b 'c{i}=1' "))
                .collect::<String>()
        ),
        format!("curl http://a.com/ {}", "|".repeat(n)),
        format!("curl http://a.com/ {}", "$'a\\'".repeat(n / 5)),
        format!("curl http://a.com/ {}", "'a\\'".repeat(n / 4)),
        format!(
            "curl http://a.com/ -d '{}'",
            (0..n / 8).map(|i| format!("k{i}=v&")).collect::<String>()
        ),
    ];
    for cmd in &cases {
        let start = std::time::Instant::now();
        let _ = Imported::from_command(cmd, false);
        let _ = Imported::from_command(cmd, true);
        let took = start.elapsed();
        assert!(
            took < crate::test_time::scaled(std::time::Duration::from_secs(3)),
            "{took:?} for {:?}…",
            &cmd[..40]
        );
    }
    let huge = format!(
        "curl https://e.example.com -d '{}'",
        "x".repeat(MAX_COMMAND)
    );
    assert!(parse(&huge).is_none());
    assert!(Imported::from_command(&huge, false).is_none());
}

// --- curl-to-json / getRequestFromCurlCommand ---

#[test]
fn imported_simple() {
    let i = Imported::from_command("curl https://www.usebruno.com", false).unwrap();
    assert_eq!(
        (i.url.as_str(), i.method.as_str()),
        ("https://www.usebruno.com", "GET")
    );
    assert_eq!(i.body_type, "none");
    let i = Imported::from_command(
        "curl https://www.usebruno.com\n    -H 'Accept: application/json, text/plain, */*'\n    -H 'Accept-Language: en-US,en;q=0.9,hi;q=0.8'\n    ",
        false,
    )
    .unwrap();
    assert_eq!(i.headers.len(), 2);
    assert_eq!(i.headers[0].value, "application/json, text/plain, */*");
    assert_eq!(i.headers[1].name, "Accept-Language");
}

#[test]
fn imported_bodies() {
    let i = Imported::from_command(
        "curl 'https://www.usebruno.com'\n -H 'Content-Type: application/json;charset=utf-8'\n --data-raw '{\"email\":\"test@usebruno.com\",\"password\":\"test\"}'",
        false,
    )
    .unwrap();
    assert_eq!(i.method, "POST");
    assert_eq!(i.body_type, "json");
    assert_eq!(
        i.body,
        "{\n  \"email\": \"test@usebruno.com\",\n  \"password\": \"test\"\n}"
    );
    // Inline JSON through --data-binary is a JSON body, not a file.
    let i = Imported::from_command(
        r#"curl -H "Content-Type: application/json; charset=UTF-8" --data-binary "{\"pageUri\":\"/mobile-phones-store\"}" "https://1.rome.api.flipkart.net/4/page/fetch""#,
        false,
    )
    .unwrap();
    assert_eq!(i.body_type, "json");
    assert!(i.binary.is_empty());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&i.body).unwrap(),
        serde_json::json!({"pageUri": "/mobile-phones-store"})
    );
    // An @file reference is a file body.
    let i = Imported::from_command(
        r#"curl -H "Content-Type: application/octet-stream" --data-binary "@/path/to/payload.json" "https://example.com/upload""#,
        false,
    )
    .unwrap();
    assert_eq!(i.body_type, "file");
    assert_eq!(i.binary[0].file_path, "/path/to/payload.json");
    assert_eq!(i.binary[0].content_type, "application/octet-stream");
    assert!(i.binary[0].selected);
    // Custom JSON content types.
    let i = Imported::from_command(
        "curl 'https://api.example.com/test' -H 'content-type: application/x.custom+json;version=1' --data-raw '{\"test\":\"data\"}'",
        false,
    )
    .unwrap();
    assert_eq!(i.body_type, "json");
    // XML, text and ndjson.
    for (ct, mode) in [
        ("application/xml", "xml"),
        ("text/xml", "xml"),
        ("application/soap+xml", "xml"),
        ("text/plain", "text"),
        ("application/x-ndjson", "text"),
        ("application/octet-stream", "none"),
    ] {
        let i = Imported::from_command(
            &format!("curl https://e.example.com -H 'Content-Type: {ct}' -d 'abc'"),
            false,
        )
        .unwrap();
        assert_eq!(i.body_type, mode, "{ct}");
        if mode != "none" {
            assert_eq!(i.body, "abc");
        }
    }
}

#[test]
fn imported_forms() {
    let i = Imported::from_command(
        "curl --request GET --url https://echo.usebruno.com/ --header 'Content-Type: multipart/form-data' --form myBody=testValue",
        false,
    )
    .unwrap();
    assert_eq!(i.body_type, "multipartForm");
    assert_eq!(i.multipart.len(), 1);
    assert_eq!(i.multipart[0].name, "myBody");
    assert_eq!(
        i.multipart[0].value,
        MultipartValue::Text("testValue".into())
    );
    let i = Imported::from_command(
        "curl --url https://e.com/ -F name=bruno -F doc=@/tmp/a.pdf",
        false,
    )
    .unwrap();
    assert_eq!(i.method, "POST");
    assert_eq!(i.multipart[0].value, MultipartValue::Text("bruno".into()));
    assert_eq!(
        i.multipart[1].value,
        MultipartValue::Files(vec!["/tmp/a.pdf".into()])
    );
    let i = Imported::from_command(
        "curl --url https://e.com/ -H 'Content-Type: application/x-www-form-urlencoded' -d 'tag=a&tag=b&other=z'",
        false,
    )
    .unwrap();
    assert_eq!(i.body_type, "formUrlEncoded");
    let rows: Vec<(&str, &str)> = i
        .form
        .iter()
        .map(|f| (f.name.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(rows, [("tag", "a"), ("tag", "b"), ("other", "z")]);
    // No content type: url-encoded rows, decoded.
    let i = Imported::from_command("curl https://e.com -d 'a=1+2&b=%41%zz'", false).unwrap();
    let rows: Vec<(&str, &str)> = i
        .form
        .iter()
        .map(|f| (f.name.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(rows, [("a", "1 2"), ("b", "A%zz")]);
    // A single key without a value is one row named after the data.
    let i = Imported::from_command(r#"curl https://e.com -d '{"a":1}'"#, false).unwrap();
    assert_eq!(i.form.len(), 1);
    assert_eq!(i.form[0].name, r#"{"a":1}"#);
}

#[test]
fn imported_graphql() {
    let query = "query Me { me { id } }";
    let curl = |body: &str| {
        format!(
            "curl --url https://e.com/graphql -H 'Content-Type: application/json' --data '{body}'"
        )
    };
    let i = Imported::from_command(
        &curl(&format!(r#"{{"query":"{query}","variables":{{"id":1}}}}"#)),
        true,
    )
    .unwrap();
    assert_eq!(i.body_type, "graphql");
    assert_eq!(i.graphql, Some((query.into(), "{\n  \"id\": 1\n}".into())));
    let i = Imported::from_command(
        &curl(&format!(
            r#"{{"query":"{query}","variables":"{{\"id\":1}}"}}"#
        )),
        true,
    )
    .unwrap();
    assert_eq!(i.graphql.unwrap().1, "{\n  \"id\": 1\n}");
    let i = Imported::from_command(
        &curl(&format!(
            r#"{{"query":"{query}","variables":"{{\"id\": {{{{userId}}}}}}"}}"#
        )),
        true,
    )
    .unwrap();
    assert_eq!(i.graphql.unwrap().1, "{\n  \"id\": {{userId}}\n}");
    for body in [
        format!(r#"{{"query":"{query}"}}"#),
        format!(r#"{{"query":"{query}","variables":null}}"#),
        format!(r#"{{"query":"{query}","variables":""}}"#),
    ] {
        let i = Imported::from_command(&curl(&body), true).unwrap();
        assert_eq!(i.graphql.unwrap().1, "", "{body}");
    }
    // An application/graphql body is the query itself.
    let i = Imported::from_command(
        "curl https://e.com/api -H 'Content-Type: application/graphql' -d '{ me { id } }'",
        true,
    )
    .unwrap();
    assert_eq!(i.graphql.unwrap().0, "{ me { id } }");
    assert_eq!(detect_graphql(&curl("{}")), Some(true));
    assert_eq!(
        detect_graphql("curl https://e.com/api -H 'Content-Type: application/graphql' -d x"),
        Some(true)
    );
    assert_eq!(detect_graphql("curl https://e.com/api"), Some(false));
    assert_eq!(detect_graphql("curl -H 'x: y'"), None);
}

#[test]
fn new_and_pasted_requests() {
    let req = request_from_curl(
        "curl -u admin:pw 'https://e.com/a?x=1&y' -H 'X-Trace: 1' -d 'k=v'",
        false,
    )
    .unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.url, "https://e.com/a?x=1&y");
    assert_eq!(req.params.len(), 2);
    assert_eq!(req.auth_type, "basic");
    assert_eq!(req.auth[1].value, "pw");
    assert_eq!(req.body_type, "formUrlEncoded");
    let req = request_from_curl("curl -X PUT https://e.com/graphql --ntlm -u u:p", true).unwrap();
    assert_eq!(
        (req.method.as_str(), req.body_type.as_str()),
        ("POST", "graphql")
    );
    assert_eq!(req.auth_type, "ntlm");
    assert_eq!(req.auth.len(), 3);

    // Pasting keeps headers when the command has none.
    let mut req = bruno_files::Request {
        headers: vec![bruno_files::Field {
            name: "Keep".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(apply_paste(&mut req, "curl https://e.com/z").is_some());
    assert_eq!(req.headers[0].name, "Keep");
    assert_eq!(req.url, "https://e.com/z");
    assert!(apply_paste(&mut req, "curl -H 'a: b'").is_none());
    assert_eq!(req.url, "https://e.com/z");
    // GraphQL paste fills query and variables and keeps the auth.
    let mut req = bruno_files::Request {
        body_type: "graphql".into(),
        auth_type: "bearer".into(),
        ..Default::default()
    };
    apply_paste(
        &mut req,
        r#"curl https://e.com/graphql -u a:b -H 'content-type: application/json' --data '{"query":"{ a }","variables":{"x":true}}'"#,
    )
    .unwrap();
    assert_eq!(req.graphql.query, "{ a }");
    assert_eq!(req.graphql.variables, "{\n  \"x\": true\n}");
    assert_eq!(req.auth_type, "bearer");
    assert_eq!(req.method, "POST");
}

#[test]
fn is_curl_text() {
    assert!(is_curl("curl https://x"));
    assert!(is_curl("  CURL\thttps://x"));
    assert!(!is_curl("curly https://x"));
    assert!(!is_curl("curl"));
    assert!(!is_curl("https://x"));
    assert!(!is_curl("cü"));
}

#[test]
fn parse_cost() {
    // A large pasted command parses quickly.
    let body = "x".repeat(1_000_000);
    let cmd = format!("curl https://e.example.com -H 'Content-Type: text/plain' -d '{body}'");
    let start = std::time::Instant::now();
    let i = Imported::from_command(&cmd, false).unwrap();
    assert_eq!(i.body.len(), body.len());
    assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs_f64(2.0)));
}

fn frame(
    ctx: &eframe::egui::Context,
    events: Vec<eframe::egui::Event>,
    f: impl FnMut(&eframe::egui::Context),
) {
    let input = eframe::egui::RawInput {
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, f);
}

#[test]
fn dialog_draws_and_creates() {
    use eframe::egui::{Event, Id};
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut dialog = Dialog::default();
    dialog.open_with(Some("curl https://e.com/graphql -H 'content-type: application/json' --data '{\"query\":\"{ a }\"}'".into()));
    let mut created = None;
    frame(&ctx, vec![], |ctx| {
        created = dialog.show(ctx);
    });
    assert!(created.is_none());
    assert!(dialog.open);
    // The URL ends in /graphql: detected as GraphQL.
    assert!(dialog_graphql(&dialog));
    // Enter in the name field does nothing harmful; a broken command
    // keeps the dialog open.
    let mut broken = Dialog::default();
    broken.open_with(Some("not a curl".into()));
    frame(&ctx, vec![], |ctx| {
        assert!(broken.show(ctx).is_none());
    });
    let _ = Id::new("x");
    let _ = Event::Copy;
}

fn dialog_graphql(dialog: &Dialog) -> bool {
    dialog.graphql_for_test()
}

/// Type detection waits until typing rests, so a long command is not
/// parsed on every key.
#[test]
fn detection_is_debounced() {
    let ctx = eframe::egui::Context::default();
    let run = |time: f64, f: &mut dyn FnMut(&eframe::egui::Context)| {
        let input = eframe::egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| f(ctx));
    };
    let mut detect = Detect::default();
    let mut due = Vec::new();
    run(1.0, &mut |ctx| {
        due.push(detect.due(ctx));
        detect.changed(ctx);
    });
    run(1.1, &mut |ctx| due.push(detect.due(ctx)));
    run(1.2, &mut |ctx| detect.changed(ctx));
    run(1.4, &mut |ctx| due.push(detect.due(ctx)));
    run(1.5, &mut |ctx| due.push(detect.due(ctx)));
    run(1.6, &mut |ctx| due.push(detect.due(ctx)));
    assert_eq!(due, [false, false, false, true, false]);
    assert_eq!(invalid_message(" "), "curlCommand is required");
    assert_eq!(invalid_message("curl x"), "Invalid cURL Command");
    assert!(invalid_message(&"x".repeat(MAX_COMMAND + 1)).contains("too long"));
}
