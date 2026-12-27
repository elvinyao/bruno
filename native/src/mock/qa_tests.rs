//! B17 QA: the mock server against `@usebruno/mock-server` (Express 4,
//! body-parser, cors, qs) on edge cases. Servers bind 127.0.0.1 port 0
//! and are stopped at the end; JS results were taken by running the
//! package's own `mock-rule-matcher.js` under node.
use super::file::{Condition, HttpRoute, Pair, Route};
use super::routes::route_map;
use super::rules::{self, Context};
use super::server::*;
use serde_json::Value;

// ---------------------------------------------------------------------------
// Rules: probes run through the JS mock-rule-matcher

/// (name, context, target, key, operator, value, JS result).
type Probe = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
);

const PROBES: &[Probe] = &[
    (
        "bigint",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"n\":12345678901234567890}"}"#,
        "body",
        "$.n",
        "equals",
        "12345678901234567890",
        false,
    ),
    (
        "bigint2",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"n\":9007199254740993}"}"#,
        "body",
        "$.n",
        "equals",
        "9007199254740993",
        false,
    ),
    (
        "exp21",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"n\":1e21}"}"#,
        "body",
        "$.n",
        "equals",
        "1e+21",
        true,
    ),
    (
        "small",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"n\":1.5e-7}"}"#,
        "body",
        "$.n",
        "equals",
        "1.5e-7",
        true,
    ),
    (
        "negzero",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"n\":-0}"}"#,
        "body",
        "$.n",
        "equals",
        "0",
        true,
    ),
    (
        "neginf",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":null}"}"#,
        "body",
        "$.x",
        "eq",
        "-Infinity",
        false,
    ),
    (
        "quote1",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":\"\"}"}"#,
        "body",
        "$.x",
        "eq",
        "\"",
        true,
    ),
    (
        "digitU",
        r#"{"headers":{"x-d":"٣"},"query":{},"path":{}}"#,
        "header",
        "x-d",
        "matches",
        "^\\d$",
        false,
    ),
    (
        "wordU",
        r#"{"headers":{"x-w":"é"},"query":{},"path":{}}"#,
        "header",
        "x-w",
        "matches",
        "^\\w$",
        false,
    ),
    (
        "slash",
        r#"{"headers":{"x-p":"/api/v1"},"query":{},"path":{}}"#,
        "header",
        "x-p",
        "matches",
        "^\\/api\\/",
        true,
    ),
    (
        "inlineflag",
        r#"{"headers":{"x-p":"ABC"},"query":{},"path":{}}"#,
        "header",
        "x-p",
        "matches",
        "(?i)abc",
        false,
    ),
    (
        "pL",
        r#"{"headers":{"x-p":"é"},"query":{},"path":{}}"#,
        "header",
        "x-p",
        "matches",
        "\\p{L}",
        false,
    ),
    (
        "hexgt",
        r#"{"headers":{"x-h":"0x10"},"query":{},"path":{}}"#,
        "header",
        "x-h",
        "gt",
        "15",
        true,
    ),
    (
        "bingt",
        r#"{"headers":{"x-h":"0b101"},"query":{},"path":{}}"#,
        "header",
        "x-h",
        "gt",
        "4",
        true,
    ),
    (
        "octgt",
        r#"{"headers":{"x-h":"0o17"},"query":{},"path":{}}"#,
        "header",
        "x-h",
        "eq",
        "15",
        false,
    ),
    (
        "hexnum",
        r#"{"headers":{"x-h":"0x10"},"query":{},"path":{}}"#,
        "header",
        "x-h",
        "isNumber",
        "",
        true,
    ),
    (
        "spacegt",
        r#"{"headers":{"x-h":"7"},"query":{},"path":{}}"#,
        "header",
        "x-h",
        "gt",
        " 5 ",
        true,
    ),
    (
        "exp",
        r#"{"headers":{},"query":{"n":"1e3"},"path":{}}"#,
        "query",
        "n",
        "lte",
        "1000",
        true,
    ),
    (
        "arrlen",
        r#"{"headers":{},"query":{},"path":{},"body":"[1,2,3]"}"#,
        "body",
        "$.length",
        "eq",
        "3",
        true,
    ),
    (
        "strlen",
        r#"{"headers":{},"query":{},"path":{},"body":"\"hello\""}"#,
        "body",
        "$.length",
        "eq",
        "5",
        true,
    ),
    (
        "stridx",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":\"xyz\"}"}"#,
        "body",
        "$.a.1",
        "equals",
        "y",
        true,
    ),
    (
        "emoji",
        r#"{"headers":{"x-e":"😀"},"query":{},"path":{}}"#,
        "header",
        "x-e",
        "length",
        "2",
        true,
    ),
    (
        "nullmatch",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":null}"}"#,
        "body",
        "$.x",
        "matches",
        "^null$",
        true,
    ),
    (
        "nummatch",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":5}"}"#,
        "body",
        "$.x",
        "matches",
        "^5$",
        true,
    ),
    (
        "boolmatch",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":true}"}"#,
        "body",
        "$.x",
        "contains",
        "ru",
        true,
    ),
    (
        "between1",
        r#"{"headers":{},"query":{"n":"7"},"path":{}}"#,
        "query",
        "n",
        "between",
        "5",
        false,
    ),
    (
        "betweenrev",
        r#"{"headers":{},"query":{"n":"7"},"path":{}}"#,
        "query",
        "n",
        "between",
        "10,1",
        false,
    ),
    (
        "eqfloat",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":7}"}"#,
        "body",
        "$.x",
        "eq",
        "7.0",
        true,
    ),
    (
        "eq007",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":7}"}"#,
        "body",
        "$.x",
        "eq",
        "007",
        true,
    ),
    (
        "emptytrim",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":\"\"}"}"#,
        "body",
        "$.x",
        "eq",
        "   ",
        true,
    ),
    (
        "textbody",
        r#"{"headers":{},"query":{},"path":{},"body":"plain words"}"#,
        "body",
        "$",
        "isDefined",
        "",
        false,
    ),
    (
        "textbody2",
        r#"{"headers":{},"query":{},"path":{},"body":"plain words"}"#,
        "body",
        "",
        "equals",
        "plain words",
        false,
    ),
    (
        "emptykeybody",
        r#"{"headers":{},"query":{},"path":{},"body":{"a":1}}"#,
        "body",
        "",
        "isJson",
        "",
        true,
    ),
    (
        "dotdot",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":{\"b\":1}}"}"#,
        "body",
        "$..a..b",
        "eq",
        "1",
        true,
    ),
    (
        "bracket",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":[5]}"}"#,
        "body",
        "$.a[0]",
        "isUndefined",
        "",
        true,
    ),
    (
        "dupkey",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":1,\"a\":2}"}"#,
        "body",
        "$.a",
        "eq",
        "2",
        true,
    ),
    (
        "inbr",
        r#"{"headers":{},"query":{"n":"2"},"path":{}}"#,
        "query",
        "n",
        "in",
        "[1, 2]",
        true,
    ),
    (
        "inbrq",
        r#"{"headers":{},"query":{"n":"b"},"path":{}}"#,
        "query",
        "n",
        "in",
        "[\"a\", \"b\"]",
        true,
    ),
    (
        "undefinedLit",
        r#"{"headers":{"x":"undefined"},"query":{},"path":{}}"#,
        "header",
        "x",
        "isDefined",
        "",
        true,
    ),
    (
        "nullstr",
        r#"{"headers":{"x":"null"},"query":{},"path":{}}"#,
        "header",
        "x",
        "isNotNull",
        "",
        false,
    ),
    (
        "containsArrNum",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":[1,2]}"}"#,
        "body",
        "$.a",
        "contains",
        "2",
        true,
    ),
    (
        "notContainsArr",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":[\"x\"]}"}"#,
        "body",
        "$.a",
        "notContains",
        "x",
        false,
    ),
    (
        "lenarr",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":[1,2]}"}"#,
        "body",
        "$.a",
        "length",
        "2.0",
        true,
    ),
    (
        "regexnum",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":[1,2]}"}"#,
        "body",
        "$.a",
        "matches",
        "^1,2$",
        true,
    ),
    (
        "neqnull",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":null}"}"#,
        "body",
        "$.a",
        "neq",
        "null",
        false,
    ),
    (
        "notEqualsUndef",
        r#"{"headers":{},"query":{},"path":{}}"#,
        "header",
        "missing",
        "notEquals",
        "",
        false,
    ),
    (
        "gtbool",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":true}"}"#,
        "body",
        "$.a",
        "gt",
        "0",
        false,
    ),
    (
        "isEmptyObj",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"a\":{}}"}"#,
        "body",
        "$.a",
        "isEmpty",
        "",
        true,
    ),
    (
        "isJsonHeader",
        r#"{"headers":{"x":"{\"a\":1}"},"query":{},"path":{}}"#,
        "header",
        "x",
        "isJson",
        "",
        true,
    ),
    (
        "isArrayHeader",
        r#"{"headers":{"x":"[1]"},"query":{},"path":{}}"#,
        "header",
        "x",
        "isArray",
        "",
        true,
    ),
    (
        "isBoolHeader",
        r#"{"headers":{"x":" true "},"query":{},"path":{}}"#,
        "header",
        "x",
        "isBoolean",
        "",
        true,
    ),
    (
        "unknownOp",
        r#"{"headers":{"x":"a"},"query":{},"path":{}}"#,
        "header",
        "x",
        "weird",
        "a",
        true,
    ),
    (
        "emptyOp",
        r#"{"headers":{"x":"a"},"query":{},"path":{}}"#,
        "header",
        "x",
        "",
        "a",
        true,
    ),
    (
        "keyCase",
        r#"{"headers":{"x-mode":"a"},"query":{},"path":{}}"#,
        "header",
        "X-MODE",
        "equals",
        "a",
        true,
    ),
    (
        "pathParam",
        r#"{"headers":{},"query":{},"path":{"id":"a b"}}"#,
        "path",
        "id",
        "equals",
        "a b",
        true,
    ),
    (
        "queryCase",
        r#"{"headers":{},"query":{"Page":"1"},"path":{}}"#,
        "query",
        "page",
        "isUndefined",
        "",
        true,
    ),
    (
        "emptyRegex",
        r#"{"headers":{"x":"abc"},"query":{},"path":{}}"#,
        "header",
        "x",
        "matches",
        "//",
        true,
    ),
    (
        "slashOnly",
        r#"{"headers":{"x":"a/b"},"query":{},"path":{}}"#,
        "header",
        "x",
        "matches",
        "/",
        true,
    ),
    (
        "regexFlagsTail",
        r#"{"headers":{"x":"ABC"},"query":{},"path":{}}"#,
        "header",
        "x",
        "matches",
        "/abc/i",
        false,
    ),
    (
        "dollarNL",
        r#"{"headers":{"x":"abc"},"query":{},"path":{}}"#,
        "header",
        "x",
        "matches",
        "c$",
        true,
    ),
    (
        "curlyLit",
        r#"{"headers":{"x":"a{,3}"},"query":{},"path":{}}"#,
        "header",
        "x",
        "matches",
        "^a{,3}$",
        true,
    ),
    (
        "ctrlEsc",
        r#"{"headers":{"x":"A"},"query":{},"path":{}}"#,
        "header",
        "x",
        "matches",
        "^\\u0041$",
        true,
    ),
    (
        "bigNumStr",
        r#"{"headers":{"x":"1e400"},"query":{},"path":{}}"#,
        "header",
        "x",
        "eq",
        "1e400",
        true,
    ),
    (
        "infinityNum",
        r#"{"headers":{},"query":{},"path":{},"body":"{\"x\":1}"}"#,
        "body",
        "$.x",
        "lt",
        "Infinity",
        true,
    ),
];

fn context_of(json: &str) -> Context {
    let v: Value = serde_json::from_str(json).unwrap();
    let strings = |key: &str| {
        v[key]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect()
    };
    Context {
        headers: strings("headers"),
        query: v["query"].as_object().unwrap().clone(),
        body: v.get("body").cloned(),
        path: strings("path"),
    }
}

fn rust_result(probe: &Probe) -> bool {
    let (_, ctx, target, key, operator, value, _) = *probe;
    let condition = Condition {
        target: target.into(),
        key: key.into(),
        operator: operator.into(),
        value: value.into(),
    };
    rules::evaluate(&condition, &context_of(ctx))
}

/// Probes where Rust differs, by group (each has an ignored test below).
const NUMBER_TEXT: &[&str] = &["exp21", "small"];
const BIG_INTS: &[&str] = &["bigint", "bigint2"];
const MINUS_INFINITY: &[&str] = &["neginf"];
const LONE_QUOTE: &[&str] = &["quote1"];
const REGEX_DIALECT: &[&str] = &["digitU", "wordU", "pL", "inlineflag", "curlyLit"];

fn known(name: &str) -> bool {
    [
        NUMBER_TEXT,
        BIG_INTS,
        MINUS_INFINITY,
        LONE_QUOTE,
        REGEX_DIALECT,
    ]
    .iter()
    .any(|group| group.contains(&name))
}

fn check(names: &[&str]) {
    for p in PROBES.iter().filter(|p| names.contains(&p.0)) {
        assert_eq!(rust_result(p), p.6, "{}", p.0);
    }
}

#[test]
fn rule_probes_agree_with_the_js_matcher() {
    let mut checked = 0;
    for p in PROBES.iter().filter(|p| !known(p.0)) {
        assert_eq!(rust_result(p), p.6, "{}", p.0);
        checked += 1;
    }
    assert!(checked > 50);
}

#[test]
fn rule_numbers_print_as_js_does() {
    check(NUMBER_TEXT);
}

#[test]
fn rule_big_numbers_round_as_js_does() {
    check(BIG_INTS);
}

#[test]
fn rule_minus_infinity_is_a_number() {
    check(MINUS_INFINITY);
}

#[test]
fn rule_a_lone_quote_is_an_empty_string() {
    check(LONE_QUOTE);
}

#[test]
fn rule_patterns_read_as_js_regexps() {
    check(REGEX_DIALECT);
}

// ---------------------------------------------------------------------------
// The server over raw sockets

use std::io::{Read as _, Write as _};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

fn route(name: &str, method: &str, url: &str) -> HttpRoute {
    let mut r = HttpRoute {
        uid: format!("uid-{name}"),
        name: name.into(),
        ..Default::default()
    };
    r.request.method = method.into();
    r.request.url = url.into();
    r
}

fn rule(target: &str, key: &str, operator: &str, value: &str) -> Condition {
    Condition {
        target: target.into(),
        key: key.into(),
        operator: operator.into(),
        value: value.into(),
    }
}

fn qa_routes() -> Vec<Route> {
    let mut user = route("Any user", "GET", "/users/:id");
    user.response.content = "{\"id\":\"any\"}".into();
    let mut admin = route("Admin create", "POST", "/users");
    admin.rules.conditions = vec![rule("body", "$.role", "eq", "admin")];
    admin.response.status = 201;
    admin.response.content = "created".into();
    admin.response.body_type = "text".into();
    let mut spaced = route("Spaced item", "GET", "/items/:id");
    spaced.rules.conditions = vec![rule("path", "id", "equals", "a b")];
    spaced.response.content = "spaced".into();
    spaced.response.body_type = "text".into();
    let mut space_route = route("Space route", "GET", "/hello world");
    space_route.response.content = "hi".into();
    let mut head = route("Head", "HEAD", "/head");
    head.response.content = "abc".into();
    head.response.body_type = "text".into();
    let mut tag_get = route("Tag get", "GET", "/tag");
    tag_get.response.content = "{}".into();
    let mut tag_post = route("Tag post", "POST", "/tag");
    tag_post.response.content = "{}".into();
    let mut latin = route("Latin header", "GET", "/latin");
    latin.response.headers = vec![Pair::new("X-Name", "café")];
    let mut semi = route("Semi", "GET", "/semi");
    semi.response.headers = vec![Pair::new("Content-Type", "text/plain;")];
    semi.response.content = "x".into();
    let mut dup = route("Dup", "GET", "/dup");
    dup.rules.conditions = vec![rule("header", "X-Mode", "equals", "a, b")];
    dup.response.content = "dup".into();
    dup.response.body_type = "text".into();
    let mut cafe = route("Cafe", "GET", "/café");
    cafe.response.content = "cafe".into();
    cafe.response.body_type = "text".into();
    let mut big = route("Big", "GET", "/big");
    big.response.content = "x".repeat(1024 * 1024);
    big.response.body_type = "text".into();
    [
        user,
        admin,
        spaced,
        space_route,
        head,
        tag_get,
        tag_post,
        latin,
        semi,
        dup,
        cafe,
        big,
    ]
    .into_iter()
    .map(Route::Http)
    .collect()
}

struct Server {
    servers: Servers,
    port: u16,
    _runtime: tokio::runtime::Runtime,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.servers.stop_all();
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn serve(delay: u64) -> Server {
    let runtime = runtime();
    let mut servers = Servers::default();
    servers.ephemeral = true;
    let (port, _) = servers
        .start(
            &runtime,
            "qa",
            4999,
            route_map(&qa_routes()),
            delay,
            std::sync::Arc::new(|| {}),
        )
        .unwrap();
    Server {
        servers,
        port,
        _runtime: runtime,
    }
}

impl Server {
    fn stop_and_wait(&mut self, limit: Duration) -> Duration {
        let start = Instant::now();
        self.servers.stop("qa");
        while self.servers.status("qa") == Status::Stopping {
            assert!(
                start.elapsed() < crate::test_time::scaled(limit),
                "still stopping"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        start.elapsed()
    }

    /// Wait until the server has read `n` requests it is still answering.
    fn wait_answering(&self, n: usize) {
        let live = self.servers.get("qa").unwrap().live.clone();
        let start = Instant::now();
        while live.lock().unwrap().answering < n {
            assert!(
                start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
                "the request never arrived"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn connect(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.set_nodelay(true).unwrap();
    s
}

#[derive(Debug)]
struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// One response off the socket; `None` once the server closed it.
fn read_resp(s: &mut TcpStream, buf: &mut Vec<u8>, head: bool) -> Option<Resp> {
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut response = httparse::Response::new(&mut headers);
        if let Ok(httparse::Status::Complete(n)) = response.parse(buf) {
            let status = response.code.unwrap();
            let headers: Vec<(String, String)> = response
                .headers
                .iter()
                .map(|h| {
                    (
                        h.name.to_owned(),
                        String::from_utf8_lossy(h.value).into_owned(),
                    )
                })
                .collect();
            let length = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .map(|(_, v)| v.parse::<usize>().unwrap());
            let bodiless = head || status < 200 || status == 204 || status == 304;
            let length = if bodiless { 0 } else { length.unwrap_or(0) };
            while buf.len() < n + length {
                let mut chunk = [0u8; 65536];
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => return None,
                    Ok(k) => buf.extend_from_slice(&chunk[..k]),
                }
            }
            let body = buf[n..n + length].to_vec();
            buf.drain(..n + length);
            return Some(Resp {
                status,
                headers,
                body,
            });
        }
        let mut chunk = [0u8; 65536];
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(k) => buf.extend_from_slice(&chunk[..k]),
        }
    }
}

/// Send one request and read its response.
fn exchange(port: u16, raw: &[u8]) -> Option<Resp> {
    let mut s = connect(port);
    s.write_all(raw).unwrap();
    read_resp(&mut s, &mut Vec::new(), raw.starts_with(b"HEAD"))
}

fn get(port: u16, path: &str) -> Resp {
    exchange(
        port,
        format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .unwrap()
}

/// The server closed the socket (EOF or reset) within the read timeout.
fn closed(s: &mut TcpStream) -> bool {
    let mut rest = [0u8; 1024];
    loop {
        match s.read(&mut rest) {
            Ok(0) => return true,
            Ok(_) => continue,
            Err(e) => {
                return !matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                )
            }
        }
    }
}

#[test]
fn chunked_bodies_with_extensions_and_trailers_are_read() {
    let server = serve(0);
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
5;ext=1\r\n{\"rol\r\nb\r\ne\":\"admin\"}\r\n0\r\nX-Trailer: t\r\n\r\n";
    let r = exchange(server.port, raw).unwrap();
    assert_eq!(r.status, 201);
    assert_eq!(r.text(), "created");
    // Upper-case hex sizes and a "Chunked" transfer coding.
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
Transfer-Encoding: Chunked\r\nConnection: close\r\n\r\n\
10\r\n{\"role\":\"admin\"}\r\n0\r\n\r\n";
    assert_eq!(exchange(server.port, raw).unwrap().status, 201);
    // A bad chunk size is a 400.
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n";
    assert_eq!(exchange(server.port, raw).unwrap().status, 400);
}

#[test]
fn a_short_body_does_not_block_other_clients_and_ends_on_close() {
    let server = serve(0);
    let mut slow = connect(server.port);
    slow.write_all(
        b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{\"role\"",
    )
    .unwrap();
    let start = Instant::now();
    assert_eq!(get(server.port, "/users/1").status, 200);
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(1)));
    // The client gives up: the server answers or closes, it does not hang.
    slow.shutdown(Shutdown::Write).unwrap();
    let start = Instant::now();
    let mut buf = Vec::new();
    if let Some(r) = read_resp(&mut slow, &mut buf, false) {
        assert_eq!(r.status, 400);
    }
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(2)));
}

#[test]
fn bytes_after_the_content_length_are_the_next_request() {
    let server = serve(0);
    let mut s = connect(server.port);
    s.write_all(
        b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 16\r\n\r\n{\"role\":\"admin\"}GARBAGE\r\n\r\n",
    )
    .unwrap();
    let mut buf = Vec::new();
    let first = read_resp(&mut s, &mut buf, false).unwrap();
    assert_eq!(first.status, 201);
    let second = read_resp(&mut s, &mut buf, false).unwrap();
    assert_eq!(second.status, 400);
    assert!(closed(&mut s));
}

#[test]
fn keep_alive_and_pipelined_requests_answer_in_order() {
    let server = serve(0);
    let mut s = connect(server.port);
    s.write_all(
        b"GET /users/1 HTTP/1.1\r\nHost: x\r\n\r\n\
POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 16\r\n\r\n{\"role\":\"admin\"}\
HEAD /head HTTP/1.1\r\nHost: x\r\n\r\n\
GET /nope HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    let mut buf = Vec::new();
    let a = read_resp(&mut s, &mut buf, false).unwrap();
    assert_eq!((a.status, a.text().as_str()), (200, "{\"id\":\"any\"}"));
    assert_eq!(a.header("connection"), Some("keep-alive"));
    assert_eq!(a.header("keep-alive"), Some("timeout=5"));
    let b = read_resp(&mut s, &mut buf, false).unwrap();
    assert_eq!((b.status, b.text().as_str()), (201, "created"));
    let c = read_resp(&mut s, &mut buf, true).unwrap();
    assert_eq!(c.status, 200);
    assert_eq!(c.header("content-length"), Some("3"));
    let d = read_resp(&mut s, &mut buf, false).unwrap();
    assert_eq!(d.status, 404);
    assert_eq!(d.header("connection"), Some("close"));
    assert!(buf.is_empty(), "a HEAD answer carried a body");
    assert!(closed(&mut s));
}

#[test]
fn http_1_0_closes_unless_it_asks_to_keep_alive() {
    let server = serve(0);
    let mut s = connect(server.port);
    s.write_all(b"GET /users/1 HTTP/1.0\r\n\r\n").unwrap();
    let r = read_resp(&mut s, &mut Vec::new(), false).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.header("connection"), Some("close"));
    assert!(closed(&mut s));
    let mut s = connect(server.port);
    s.write_all(
        b"GET /users/1 HTTP/1.0\r\nConnection: keep-alive\r\n\r\nGET /users/2 HTTP/1.0\r\n\r\n",
    )
    .unwrap();
    let mut buf = Vec::new();
    assert_eq!(read_resp(&mut s, &mut buf, false).unwrap().status, 200);
    assert_eq!(read_resp(&mut s, &mut buf, false).unwrap().status, 200);
}

#[test]
fn head_matches_head_routes_only_as_app_all_does() {
    // app.all('*') keeps req.method HEAD and the route map has no GET
    // fallback, so a GET-only route is a 404 (without its body).
    let server = serve(0);
    let r = exchange(
        server.port,
        b"HEAD /users/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.status, 404);
    assert!(r.header("content-length").is_some());
    assert!(r.body.is_empty());
}

#[test]
fn preflights_reflect_the_asked_method_and_headers() {
    let server = serve(0);
    let r = exchange(
        server.port,
        b"OPTIONS /users/1 HTTP/1.1\r\nHost: x\r\nOrigin: http://a\r\n\
Access-Control-Request-Method: PUT\r\nAccess-Control-Request-Headers: x-a, x-b\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.status, 204);
    assert_eq!(r.header("access-control-allow-origin"), Some("*"));
    assert_eq!(r.header("access-control-allow-methods"), Some("PUT"));
    assert_eq!(r.header("access-control-allow-headers"), Some("x-a, x-b"));
    assert_eq!(r.header("vary"), Some("Access-Control-Request-Headers"));
    assert_eq!(r.header("content-length"), Some("0"));
    assert_eq!(r.header("x-powered-by"), Some("Express"));
    // Without a method asked: the default list.
    let r = exchange(
        server.port,
        b"OPTIONS /anything HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.status, 204);
    assert_eq!(
        r.header("access-control-allow-methods"),
        Some("GET,POST,PUT,PATCH,DELETE,OPTIONS,HEAD")
    );
    // Other methods get the origin only.
    let r = get(server.port, "/users/1");
    assert_eq!(r.header("access-control-allow-origin"), Some("*"));
    assert!(r.header("access-control-allow-methods").is_none());
}

#[test]
fn every_options_answer_varies_on_request_headers() {
    let server = serve(0);
    let r = exchange(
        server.port,
        b"OPTIONS /users/1 HTTP/1.1\r\nHost: x\r\nOrigin: http://a\r\n\
Access-Control-Request-Method: GET\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.header("vary"), Some("Access-Control-Request-Headers"));
}

fn post_json(port: u16, body: &[u8]) -> Option<Resp> {
    let mut raw = format!(
        "POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    raw.extend_from_slice(body);
    exchange(port, &raw)
}

#[test]
fn large_bodies_up_to_ten_megabytes_are_read_and_sent() {
    let server = serve(0);
    let pad = "p".repeat(5 * 1024 * 1024);
    let body = format!("{{\"pad\":\"{pad}\",\"role\":\"admin\"}}");
    let r = post_json(server.port, body.as_bytes()).unwrap();
    assert_eq!(r.status, 201);
    let r = get(server.port, "/big");
    assert_eq!(r.status, 200);
    assert_eq!(r.body.len(), 1024 * 1024);
    // Over the limit: 413 without reading the body.
    let mut s = connect(server.port);
    s.write_all(
        b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 10485761\r\n\r\n",
    )
    .unwrap();
    let r = read_resp(&mut s, &mut Vec::new(), false).unwrap();
    assert_eq!(r.status, 413);
}

#[test]
fn a_body_over_the_limit_keeps_the_cors_headers() {
    let server = serve(0);
    let mut s = connect(server.port);
    s.write_all(
        b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 10485761\r\n\r\n",
    )
    .unwrap();
    let r = read_resp(&mut s, &mut Vec::new(), false).unwrap();
    assert_eq!(r.status, 413);
    assert_eq!(r.header("access-control-allow-origin"), Some("*"));
    assert!(r.header("content-type").unwrap().starts_with("text/html"));
}

#[test]
fn a_client_that_never_finishes_its_headers_blocks_no_one() {
    let mut server = serve(0);
    let mut slow = connect(server.port);
    slow.write_all(b"GET /users/1 HTTP/1.1\r\nHost: x\r\nX-Slow: ")
        .unwrap();
    let mut idle = connect(server.port);
    for _ in 0..3 {
        let start = Instant::now();
        assert_eq!(get(server.port, "/users/1").status, 200);
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(1)));
        slow.write_all(b"a").unwrap();
    }
    // Stop still ends: three seconds at most for open connections.
    let took = server.stop_and_wait(Duration::from_secs(5));
    assert!(
        took < crate::test_time::scaled(Duration::from_millis(3600)),
        "{took:?}"
    );
    assert!(port_free(server.port));
    assert!(closed(&mut slow));
    assert!(closed(&mut idle));
}

#[test]
fn malformed_request_lines_are_a_400_and_close() {
    let server = serve(0);
    for raw in [
        &b"GARBAGE\r\n\r\n"[..],
        b"GET /users/1 HTTP/9.9\r\n\r\n",
        b"GET  HTTP/1.1\r\n\r\n",
        b"GET /users/1 HTTP/1.1\r\nBad Header\r\n\r\n",
    ] {
        let mut s = connect(server.port);
        s.write_all(raw).unwrap();
        let r = read_resp(&mut s, &mut Vec::new(), false).unwrap();
        assert_eq!(r.status, 400, "{}", String::from_utf8_lossy(raw));
        assert!(closed(&mut s));
    }
    // The server still answers.
    assert_eq!(get(server.port, "/users/1").status, 200);
}

#[test]
fn unknown_and_lower_case_methods_are_a_400() {
    let server = serve(0);
    for raw in [
        &b"get /users/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"[..],
        b"FOO /users/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    ] {
        let r = exchange(server.port, raw).unwrap();
        assert_eq!(r.status, 400, "{}", String::from_utf8_lossy(raw));
    }
}

#[test]
fn paths_are_matched_raw_with_params_decoded() {
    let server = serve(0);
    // req.path is not decoded: a route written with a space never matches
    // its %20 form, while a parameter is decoded before the rules.
    assert_eq!(get(server.port, "/hello%20world").status, 404);
    let r = get(server.port, "/items/a%20b");
    assert_eq!((r.status, r.text().as_str()), (200, "spaced"));
    // A bad escape keeps the raw segment (decodeSegment's catch).
    assert_eq!(get(server.port, "/items/%E0%A4%A").status, 404);
    assert_eq!(get(server.port, "/items/%ED%A0%80").status, 404);
    // One trailing slash is dropped; case matters; query and hash are not
    // part of the path.
    assert_eq!(get(server.port, "/users/1/").status, 200);
    assert_eq!(get(server.port, "/users/1//").status, 404);
    assert_eq!(get(server.port, "/Users/1").status, 404);
    assert_eq!(get(server.port, "/users/1?x=1#frag").status, 200);
    assert_eq!(get(server.port, "/users/1#frag").status, 200);
    // The absolute form uses its path.
    assert_eq!(get(server.port, "http://localhost/users/1").status, 200);
    // A UTF-8 route path is matched by its percent-encoded form? No:
    // Express compares the raw text, so only the literal bytes could.
    assert_eq!(get(server.port, "/caf%C3%A9").status, 404);
}

#[test]
fn bytes_that_are_not_utf8_do_not_break_the_server() {
    let server = serve(0);
    let r = exchange(
        server.port,
        b"GET /caf\xff HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert!(r.is_none_or(|r| matches!(r.status, 400 | 404)));
    assert_eq!(get(server.port, "/users/1").status, 200);
}

#[test]
/// Node 22's llhttp takes only visible ASCII in the target (measured:
/// `GET /caf\xe9` and `GET /caf\xc3\xa9` are both a 400).
fn raw_target_bytes_outside_ascii_are_a_400() {
    let server = serve(0);
    let r = exchange(
        server.port,
        b"GET /caf\xe9 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.status, 400);
    let r = exchange(
        server.port,
        b"GET /caf\xc3\xa9 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.status, 400);
}

#[test]
fn repeated_headers_join_as_node_joins_them() {
    let server = serve(0);
    let r = exchange(
        server.port,
        b"GET /dup HTTP/1.1\r\nHost: x\r\nX-Mode: a\r\nx-mode: b\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!((r.status, r.text().as_str()), (200, "dup"));
}

fn tag(port: u16, method: &str, extra: &str) -> Resp {
    let raw = format!(
        "{method} /tag HTTP/1.1\r\nHost: x\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    exchange(port, raw.as_bytes()).unwrap()
}

#[test]
fn etags_and_304_follow_express_for_get_and_head() {
    let server = serve(0);
    let first = tag(server.port, "GET", "");
    let etag = first.header("etag").unwrap().to_owned();
    assert_eq!(etag, weak_etag(b"{}"));
    assert_eq!(
        first.header("content-type"),
        Some("application/json; charset=utf-8")
    );
    let r = tag(server.port, "GET", &format!("If-None-Match: {etag}\r\n"));
    assert_eq!(r.status, 304);
    assert!(r.header("content-type").is_none());
    assert!(r.header("content-length").is_none());
    assert_eq!(r.header("etag"), Some(etag.as_str()));
    // A strong form of the same tag, a list and "*" are fresh too.
    let strong = etag.trim_start_matches("W/");
    let r = tag(server.port, "GET", &format!("If-None-Match: {strong}\r\n"));
    assert_eq!(r.status, 304);
    let r = tag(
        server.port,
        "GET",
        &format!("If-None-Match: \"x\", {etag}\r\n"),
    );
    assert_eq!(r.status, 304);
    let r = tag(server.port, "GET", "If-None-Match: *\r\n");
    assert_eq!(r.status, 304);
    // no-cache and other tags are not.
    let r = tag(
        server.port,
        "GET",
        &format!("If-None-Match: {etag}\r\nCache-Control: no-cache\r\n"),
    );
    assert_eq!(r.status, 200);
    let r = tag(server.port, "GET", "If-None-Match: \"other\"\r\n");
    assert_eq!(r.status, 200);
    // 404s are never fresh.
    let r = exchange(
        server.port,
        b"GET /missing HTTP/1.1\r\nIf-None-Match: *\r\nConnection: close\r\n\r\n",
    )
    .unwrap();
    assert_eq!(r.status, 404);
}

#[test]
fn only_get_and_head_can_be_fresh() {
    let server = serve(0);
    let etag = weak_etag(b"{}");
    let r = tag(server.port, "POST", &format!("If-None-Match: {etag}\r\n"));
    assert_eq!(r.status, 200);
    assert_eq!(r.text(), "{}");
}

#[test]
fn latin1_header_values_are_sent() {
    let server = serve(0);
    let r = get(server.port, "/latin");
    assert_eq!(r.status, 200);
}

#[test]
fn a_trailing_semicolon_in_the_content_type_is_a_500() {
    let server = serve(0);
    let r = get(server.port, "/semi");
    assert_eq!(r.status, 500);
}

#[test]
fn expect_100_continue_is_answered() {
    let server = serve(0);
    let mut s = connect(server.port);
    s.set_read_timeout(Some(Duration::from_millis(800)))
        .unwrap();
    s.write_all(
        b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 16\r\nExpect: 100-continue\r\n\r\n",
    )
    .unwrap();
    let r = read_resp(&mut s, &mut Vec::new(), false).expect("no 100 Continue");
    assert_eq!(r.status, 100);
}

#[test]
fn transfer_encoding_with_content_length_is_a_400() {
    let server = serve(0);
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n\
Content-Length: 3\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
10\r\n{\"role\":\"admin\"}\r\n0\r\n\r\n";
    assert_eq!(exchange(server.port, raw).unwrap().status, 400);
}

fn with_headers(count: usize, size: usize) -> Vec<u8> {
    let mut raw = String::from("GET /users/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n");
    for i in 0..count {
        raw.push_str(&format!("X-H{i}: {}\r\n", "v".repeat(size)));
    }
    raw.push_str("\r\n");
    raw.into_bytes()
}

#[test]
fn headers_over_sixteen_kilobytes_in_parts_are_a_431() {
    let server = serve(0);
    let raw = with_headers(40, 1000);
    let mut s = connect(server.port);
    // Sent slowly enough that the server sees the head in parts.
    for part in raw.chunks(4000) {
        // The server may answer and close before the rest is sent.
        if s.write_all(part).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let r = read_resp(&mut s, &mut Vec::new(), false).unwrap();
    assert_eq!(r.status, 431);
}

#[test]
fn headers_over_sixteen_kilobytes_in_one_write_are_a_431() {
    let server = serve(0);
    let r = exchange(server.port, &with_headers(20, 1000)).unwrap();
    assert_eq!(r.status, 431);
}

#[test]
fn many_small_headers_are_taken() {
    let server = serve(0);
    let r = exchange(server.port, &with_headers(150, 1)).unwrap();
    assert_eq!(r.status, 200);
}

#[test]
fn a_whitespace_json_body_is_a_400() {
    let server = serve(0);
    let r = post_json(server.port, b"  \n ").unwrap();
    assert_eq!(r.status, 400);
}

#[test]
fn json_bodies_follow_strict_mode() {
    let server = serve(0);
    assert_eq!(post_json(server.port, b"").unwrap().status, 404);
    assert_eq!(post_json(server.port, b"null").unwrap().status, 400);
    assert_eq!(post_json(server.port, b"\"admin\"").unwrap().status, 400);
    assert_eq!(post_json(server.port, b"{bad").unwrap().status, 400);
    assert_eq!(
        post_json(server.port, b" \r\n{\"role\":\"admin\"}")
            .unwrap()
            .status,
        201
    );
    // A JSON body with parameters still parses; other types are text.
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: Application/JSON; charset=utf-8\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"role\":\"admin\"}";
    assert_eq!(exchange(server.port, raw).unwrap().status, 201);
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"role\":\"admin\"}";
    // Text bodies are parsed as JSON by the body rule (getJsonPathValue).
    assert_eq!(exchange(server.port, raw).unwrap().status, 201);
    // Without a content type there is no body.
    let raw = b"POST /users HTTP/1.1\r\nHost: x\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"role\":\"admin\"}";
    assert_eq!(exchange(server.port, raw).unwrap().status, 404);
}

#[test]
fn the_delay_holds_requests_side_by_side() {
    let server = serve(400);
    let port = server.port;
    let start = Instant::now();
    let threads: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(move || get(port, "/users/1").status))
        .collect();
    for t in threads {
        assert_eq!(t.join().unwrap(), 200);
    }
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(400), "{took:?}");
    assert!(
        took < crate::test_time::scaled_below(
            Duration::from_millis(1200),
            Duration::from_millis(1600)
        ),
        "{took:?}"
    );
    // 404s are not delayed.
    let start = Instant::now();
    assert_eq!(get(port, "/missing").status, 404);
    assert!(
        start.elapsed()
            < crate::test_time::scaled_below(
                Duration::from_millis(300),
                Duration::from_millis(400)
            )
    );
}

#[test]
fn stop_lets_a_request_in_flight_finish() {
    let mut server = serve(600);
    let port = server.port;
    let client =
        std::thread::spawn(move || exchange(port, b"GET /users/1 HTTP/1.1\r\nHost: x\r\n\r\n"));
    server.wait_answering(1);
    let took = server.stop_and_wait(Duration::from_secs(5));
    let r = client.join().unwrap().expect("the answer in flight");
    assert_eq!(r.status, 200);
    assert!(
        took < crate::test_time::scaled_below(Duration::from_secs(2), Duration::from_secs(3)),
        "{took:?}"
    );
    assert!(port_free(port));
}

#[test]
fn stop_force_closes_a_request_still_held_after_three_seconds() {
    let mut server = serve(10_000);
    let port = server.port;
    let client = std::thread::spawn(move || {
        let mut s = connect(port);
        s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        s.write_all(b"GET /users/1 HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let start = Instant::now();
        let r = read_resp(&mut s, &mut Vec::new(), false);
        (r.is_none(), start.elapsed())
    });
    server.wait_answering(1);
    let took = server.stop_and_wait(Duration::from_secs(6));
    assert!(took >= Duration::from_millis(2900), "{took:?}");
    let (no_answer, waited) = client.join().unwrap();
    assert!(no_answer);
    assert!(
        waited < crate::test_time::scaled_below(Duration::from_secs(5), Duration::from_secs(8)),
        "{waited:?}"
    );
}

#[test]
fn stop_closes_idle_keep_alive_connections_at_once() {
    let mut server = serve(0);
    let mut s = connect(server.port);
    s.write_all(b"GET /users/1 HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    assert_eq!(
        read_resp(&mut s, &mut Vec::new(), false).unwrap().status,
        200
    );
    let took = server.stop_and_wait(Duration::from_secs(5));
    assert!(
        took < crate::test_time::scaled_below(Duration::from_millis(500), Duration::from_secs(3)),
        "{took:?}"
    );
}

fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn a_port_in_use_and_a_restart_on_the_same_port() {
    let runtime = runtime();
    let mut servers = Servers::default();
    let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    let err = servers
        .start(
            &runtime,
            "a",
            u32::from(port),
            Vec::new(),
            0,
            std::sync::Arc::new(|| {}),
        )
        .unwrap_err();
    assert_eq!(
        err,
        format!("Port {port} is already in use on this system.")
    );
    drop(held);
    let port = free_port();
    let (got, base) = servers
        .start(
            &runtime,
            "a",
            u32::from(port),
            Vec::new(),
            0,
            std::sync::Arc::new(|| {}),
        )
        .unwrap();
    assert_eq!(got, port);
    assert_eq!(base, format!("http://localhost:{port}"));
    // Another server may not take it.
    let err = servers
        .start(
            &runtime,
            "b",
            u32::from(port),
            Vec::new(),
            0,
            std::sync::Arc::new(|| {}),
        )
        .unwrap_err();
    assert_eq!(
        err,
        format!("Port {port} is already used by another mock server in Bruno.")
    );
    // Stop, wait, start again on the same port.
    servers.stop("a");
    let start = Instant::now();
    while servers.status("a") == Status::Stopping {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(10));
    }
    servers
        .start(
            &runtime,
            "a",
            u32::from(port),
            Vec::new(),
            0,
            std::sync::Arc::new(|| {}),
        )
        .unwrap();
    servers.stop_all();
}

#[test]
fn starting_a_running_server_again_keeps_its_port() {
    let runtime = runtime();
    let mut servers = Servers::default();
    let port = free_port();
    let start = |servers: &mut Servers| {
        servers.start(
            &runtime,
            "a",
            u32::from(port),
            Vec::new(),
            0,
            std::sync::Arc::new(|| {}),
        )
    };
    start(&mut servers).unwrap();
    for _ in 0..20 {
        start(&mut servers).unwrap();
    }
    servers.stop_all();
}

#[test]
fn query_indices_place_items_by_index() {
    let q = parse_query("a[1]=y&a[0]=x");
    assert_eq!(q["a"], serde_json::json!(["x", "y"]));
}

#[test]
fn query_indices_over_twenty_are_object_keys() {
    let q = parse_query("a[21]=x");
    assert_eq!(q["a"], serde_json::json!({"21": "x"}));
}

// ---------------------------------------------------------------------------
// Files: what is written reads back the same

use super::file::{parse, stringify, MockServer, Source};

const TRICKY: &[&str] = &[
    " ",
    "  lead",
    "trail  ",
    "\t",
    "a\tb",
    "true",
    "False",
    "null",
    "~",
    "123",
    "0x1F",
    "1e3",
    "-",
    "- a",
    "? x",
    ": x",
    "a: b",
    "a #b",
    "#c",
    "'q'",
    "\"dq\"",
    "it's",
    "{a}",
    "[a]",
    "*star",
    "&amp",
    "!tag",
    "%p",
    "@at",
    "`bt",
    "|pipe",
    ">gt",
    "日本語",
    "emoji 😀",
    "café",
    "a\nb",
    "a\n",
    "a\n\n",
    "\n",
    "\nlead",
    "  a\nb",
    "a\n  ",
    "a\r\nb",
    "a\rb",
    "\u{0}nul",
    "\u{feff}bom",
    "line\n\n\n",
    "x: y\n#z",
    "--- doc",
    "...",
    "yes",
    "no",
    "on",
    "off",
    "Y",
    "0o17",
    ".inf",
    "-.inf",
    ".nan",
    "2026-12-24",
    "12:30:00",
    "<<",
    "a\\b",
    "\\n",
    "{{baseUrl}}/x",
    "\u{a0}nbsp",
    "tab\tend\t",
];

fn server_with(text: &str) -> MockServer {
    let mut r = route(&format!("n {text}"), "POST", &format!("/x/{text}"));
    r.uid = String::new();
    r.description = text.into();
    r.docs = Some(text.into());
    r.response.content = text.into();
    r.response.headers = vec![Pair::new("X-Tricky", text)];
    r.request.headers = vec![Pair::new("X-Req", text)];
    r.rules.conditions = vec![rule("header", text, "equals", text)];
    MockServer {
        name: format!("S {text}"),
        summary: Some(text.into()),
        port: Some(4000),
        routes: vec![Route::Http(r)],
        ..Default::default()
    }
}

#[test]
fn tricky_text_survives_a_write_and_a_read() {
    let mut failures = Vec::new();
    for text in TRICKY {
        let server = server_with(text);
        let written = stringify(&server);
        let Ok(back) = parse(&written) else {
            failures.push(format!("{text:?}: unreadable"));
            continue;
        };
        let mut want = server.clone();
        // Blank docs and summaries are not written (isNonEmptyString).
        if text.trim().is_empty() {
            want.summary = None;
            if let Route::Http(r) = &mut want.routes[0] {
                r.docs = None;
                r.description = String::new();
            }
        }
        if back.name != want.name || back.summary != want.summary {
            failures.push(format!("{text:?}: server fields"));
        }
        let (Some(a), Some(b)) = (back.routes[0].http(), want.routes[0].http()) else {
            failures.push(format!("{text:?}: route not http"));
            continue;
        };
        for (field, got, wanted) in [
            ("name", &a.name, &b.name),
            ("description", &a.description, &b.description),
            ("url", &a.request.url, &b.request.url),
            ("content", &a.response.content, &b.response.content),
            (
                "res header",
                &a.response.headers[0].value,
                &b.response.headers[0].value,
            ),
            (
                "req header",
                &a.request.headers[0].value,
                &b.request.headers[0].value,
            ),
            (
                "rule key",
                &a.rules.conditions[0].key,
                &b.rules.conditions[0].key,
            ),
            (
                "rule value",
                &a.rules.conditions[0].value,
                &b.rules.conditions[0].value,
            ),
        ] {
            if got != wanted {
                failures.push(format!("{text:?}: {field} read back as {got:?}"));
            }
        }
        if a.docs != b.docs {
            failures.push(format!("{text:?}: docs read back as {:?}", a.docs));
        }
        // Written twice, the same text.
        assert_eq!(stringify(&back), written, "{text:?}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn one_line_text_with_del_nel_or_line_separator_reads_back() {
    for text in ["\u{7f}del", "\u{85}nel", "\u{2028}ls", "a\u{2029}b"] {
        let written = stringify(&server_with(text));
        let back = parse(&written).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert_eq!(back.routes[0].http().unwrap().response.content, text);
    }
}

#[test]
fn a_crlf_file_with_block_literals_reads_and_writes_back() {
    let text = "mockserver: 2.0.0\r\ninfo:\r\n  name: \"Crlf ü\"\r\n  type: mock\r\nconfig:\r\n  port: 4010\r\n  delay: 25\r\nroutes:\r\n  - info:\r\n      name: One\r\n      type: http\r\n    http:\r\n      request:\r\n        method: GET\r\n        url: /one\r\n      response:\r\n        status: 200\r\n        body:\r\n          type: json\r\n          data: |-\r\n            {\r\n              \"a\": \"日本\"\r\n            }\r\n";
    let server = parse(text).unwrap();
    assert_eq!(server.name, "Crlf ü");
    assert_eq!(server.port, Some(4010));
    assert_eq!(server.delay, 25);
    let r = server.routes[0].http().unwrap();
    assert_eq!(r.response.content, "{\n  \"a\": \"日本\"\n}");
    let written = stringify(&server);
    assert!(!written.contains('\r'));
    assert_eq!(parse(&written).unwrap(), server);
}

#[test]
fn content_this_version_does_not_model_is_written_back() {
    let text = "mockserver: 2.0.0\ninfo:\n  name: Keep\n  type: mock\nconfig:\n  port: 4000\n  source:\n    type: graphql\n    url: http://x\n    extra: [1, 2]\nroutes:\n  - info:\n      name: Socket\n      type: websocket\n    websocket:\n      url: /ws\n      messages:\n        - \"hi: there\"\n  - info:\n      name: Http\n      type: http\n    http:\n      request:\n        method: get\n        url: /h\n      response:\n        status: 201\n    origin:\n      type: opencollection\n      request: a.yml\n      nested:\n        deep: true\n    docs: \"# Docs\"\nextensions:\n  x-team:\n    name: dogs\n    list:\n      - 1\n      - two\n";
    let server = parse(text).unwrap();
    assert!(matches!(server.source, Some(Source::Unsupported(_))));
    let written = stringify(&server);
    let again = parse(&written).unwrap();
    assert_eq!(again, server);
    let a: serde_yaml_ng::Value = serde_yaml_ng::from_str(text).unwrap();
    let b: serde_yaml_ng::Value = serde_yaml_ng::from_str(&written).unwrap();
    for path in [&["config", "source"][..], &["routes"], &["extensions"]] {
        let pick =
            |v: &serde_yaml_ng::Value| path.iter().try_fold(v.clone(), |v, k| v.get(*k).cloned());
        if path == ["routes"] {
            // The websocket route is kept as it was; the http one keeps
            // its origin and docs.
            let ra = pick(&a).unwrap();
            let rb = pick(&b).unwrap();
            assert_eq!(ra[0], rb[0]);
            assert_eq!(ra[1]["origin"], rb[1]["origin"]);
            assert_eq!(ra[1]["docs"], rb[1]["docs"]);
        } else {
            assert_eq!(pick(&a), pick(&b), "{path:?}");
        }
    }
}
