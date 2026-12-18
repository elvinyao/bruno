// QA for batch B6b: the network log behind Bruno's Timeline, checked
// against bruno-electron's axios-instance.js request/response interceptors
// (redirect handling, method changes, error lines) and proxy-util.js.
use bruno_http::trace::BODY_BYTES;
use bruno_http::{Client, LogKind, Network, Proxy, Request, Trace};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// What one connection sent: the request line, the header lines and the body.
#[derive(Debug)]
struct Seen {
    line: String,
    headers: Vec<String>,
    body: Vec<u8>,
}

/// Answers each connection with the next raw reply (bytes, so a test can
/// send header values that are not UTF-8), reporting what it received.
async fn server(
    replies: impl FnOnce(u16) -> Vec<Vec<u8>>,
) -> (u16, mpsc::UnboundedReceiver<Seen>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let replies = replies(port);
    let (tx, rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        for reply in replies {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut reader = BufReader::new(&mut stream);
            let mut first = String::new();
            reader.read_line(&mut first).await.unwrap();
            let mut headers = Vec::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some((key, value)) = line.split_once(':') {
                    if key.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap();
                    }
                }
                headers.push(line.trim_end().to_owned());
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).await.unwrap();
            let _ = tx.send(Seen {
                line: first.trim_end().to_owned(),
                headers,
                body,
            });
            stream.write_all(&reply).await.unwrap();
        }
    });
    (port, rx, task)
}

fn answer(status: &str, headers: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn direct() -> Client {
    Client::with_network(Network {
        proxy: Proxy::Direct,
        ..Default::default()
    })
    .unwrap()
}

fn lines(trace: &Trace, kind: LogKind) -> Vec<String> {
    trace
        .snapshot()
        .log
        .into_iter()
        .filter(|line| line.kind == kind)
        .map(|line| line.message)
        .collect()
}

fn position(trace: &Trace, test: impl Fn(LogKind, &str) -> bool) -> Option<usize> {
    trace
        .snapshot()
        .log
        .iter()
        .position(|line| test(line.kind, &line.message))
}

/// axios-instance.js: 301/302/303 turn every method but HEAD into GET and
/// log the method the hop was sent with ("from GET to GET" on a second
/// 30x hop, as `error.config.method` is already get).
#[tokio::test]
async fn post_then_put_redirects_become_get_with_bruno_lines() {
    let (port, mut seen, task) = server(|_| {
        vec![
            answer("301 Moved Permanently", "Location: /a\r\n", ""),
            answer("303 See Other", "Location: /b\r\n", ""),
            answer("200 OK", "", "ok"),
        ]
    })
    .await;
    let trace = Trace::new();
    let response = direct()
        .execute(Request {
            method: "POST".into(),
            url: format!("http://127.0.0.1:{port}/start"),
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: r#"{"a":1}"#.into(),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert_eq!(response.status, 200);
    let info = lines(&trace, LogKind::Info);
    assert!(info.contains(
        &"Changed method from POST to GET for 301 redirect and removed request body".to_owned()
    ));
    assert!(info.contains(
        &"Changed method from GET to GET for 303 redirect and removed request body".to_owned()
    ));
    assert_eq!(
        lines(&trace, LogKind::Request),
        [
            format!("POST http://127.0.0.1:{port}/start"),
            format!("GET http://127.0.0.1:{port}/a"),
            format!("GET http://127.0.0.1:{port}/b"),
        ]
    );
    // The body shows only for the hop that carried it.
    assert_eq!(lines(&trace, LogKind::RequestData), [r#"{"a":1}"#]);
    let first = seen.recv().await.unwrap();
    assert!(first.line.starts_with("POST "));
    let second = seen.recv().await.unwrap();
    assert!(second.line.starts_with("GET /a "));
    assert!(second.body.is_empty());
    assert!(
        !second
            .headers
            .iter()
            .any(|h| h.to_ascii_lowercase().starts_with("content-type")),
        "{second:?}"
    );
    // The headers of the last hop are the ones the Timeline shows.
    let sent = trace.snapshot().sent.unwrap();
    assert_eq!(sent.url, format!("http://127.0.0.1:{port}/b"));
    assert!(!sent
        .headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-type")));
    let separators = trace
        .snapshot()
        .log
        .iter()
        .filter(|l| l.kind == LogKind::Separator)
        .count();
    assert_eq!(separators, 3);
}

/// 307 keeps the method and body (JS's else branch), and logs no method
/// change; HEAD stays HEAD on a 302.
#[tokio::test]
async fn temporary_redirects_keep_method_and_body_and_head_stays_head() {
    let (port, mut seen, task) = server(|_| {
        vec![
            answer("307 Temporary Redirect", "Location: /again\r\n", ""),
            answer("200 OK", "", ""),
        ]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            method: "PUT".into(),
            url: format!("http://127.0.0.1:{port}/"),
            body: "payload".into(),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert!(!lines(&trace, LogKind::Info)
        .iter()
        .any(|l| l.starts_with("Changed method")));
    assert_eq!(lines(&trace, LogKind::RequestData), ["payload", "payload"]);
    seen.recv().await.unwrap();
    let again = seen.recv().await.unwrap();
    assert!(again.line.starts_with("PUT /again "));
    assert_eq!(again.body, b"payload");
    assert_eq!(&*trace.snapshot().sent.unwrap().body, b"payload");

    let (port, _seen, task) = server(|_| {
        vec![
            answer("302 Found", "Location: /h\r\n", ""),
            answer("200 OK", "", ""),
        ]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            method: "HEAD".into(),
            url: format!("http://127.0.0.1:{port}/"),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert!(!lines(&trace, LogKind::Info)
        .iter()
        .any(|l| l.starts_with("Changed method")));
    assert_eq!(
        lines(&trace, LogKind::Request)[1],
        format!("HEAD http://127.0.0.1:{port}/h")
    );
}

/// JS resolves only Location values that do not start with http(s)://,
/// case-insensitively; protocol-relative values count as relative.
#[tokio::test]
async fn only_relative_locations_log_the_resolution() {
    let (target, _s, done) = server(|_| vec![answer("200 OK", "", "")]).await;
    let (port, _seen, task) = server(move |_| {
        vec![answer(
            "302 Found",
            &format!("Location: HTTP://127.0.0.1:{target}/x\r\n"),
            "",
        )]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    done.await.unwrap();
    assert!(!lines(&trace, LogKind::Info)
        .iter()
        .any(|l| l.starts_with("Resolving relative redirect URL")));

    let (port, _seen, task) = server(|port| {
        vec![
            answer(
                "302 Found",
                &format!("Location: //127.0.0.1:{port}/p\r\n"),
                "",
            ),
            answer("200 OK", "", ""),
        ]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert!(lines(&trace, LogKind::Info).contains(&format!(
        "Resolving relative redirect URL: //127.0.0.1:{port}/p \u{2192} http://127.0.0.1:{port}/p"
    )));
}

/// A Location with UTF-8 bytes: Rust refuses the redirect (pre-B6b
/// behaviour; Node would follow it). The trace still ends with the error
/// after the 302's own lines.
#[tokio::test]
async fn a_refused_redirect_still_logs_the_hop_and_the_error() {
    let (port, _seen, task) = server(|_| {
        let mut first = b"HTTP/1.1 302 Found\r\nConnection: close\r\nLocation: /caf".to_vec();
        first.extend_from_slice("\u{e9}".as_bytes());
        first.extend_from_slice(b"\r\nContent-Length: 0\r\n\r\n");
        vec![first]
    })
    .await;
    let trace = Trace::new();
    let error = direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap_err();
    task.await.unwrap();
    assert_eq!(lines(&trace, LogKind::Response), ["HTTP/1.1 302 Found"]);
    assert_eq!(
        lines(&trace, LogKind::Error),
        [
            "there was an error executing the request!".to_owned(),
            error.to_string()
        ]
    );
}

/// The error interceptor: request headers, then the generic error line,
/// then the status line and headers.
#[tokio::test]
async fn a_client_error_logs_headers_error_then_status_in_bruno_order() {
    let (port, _seen, task) =
        server(|_| vec![answer("404 Not Found", "X-Why: gone\r\n", "nope")]).await;
    let trace = Trace::new();
    let response = direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            headers: vec![("X-Id".into(), "1".into())],
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert_eq!(response.status, 404);
    let header = position(&trace, |k, m| k == LogKind::RequestHeader && m == "x-id: 1").unwrap();
    let error = position(&trace, |k, m| {
        k == LogKind::Error && m == "there was an error executing the request!"
    })
    .unwrap();
    let status = position(&trace, |k, m| {
        k == LogKind::Response && m == "HTTP/1.1 404 Not Found"
    })
    .unwrap();
    let response_header = position(&trace, |k, m| {
        k == LogKind::ResponseHeader && m == "x-why: gone"
    })
    .unwrap();
    assert!(header < error && error < status && status < response_header);
    let received = trace.snapshot().received.unwrap();
    assert_eq!(received.status, 404);

    // A 2xx never logs the error line.
    let (port, _seen, task) = server(|_| vec![answer("204 No Content", "", "")]).await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert!(lines(&trace, LogKind::Error).is_empty());
    assert_eq!(
        lines(&trace, LogKind::Response),
        ["HTTP/1.1 204 No Content"]
    );
}

/// A server that never answers: the deadline and a cancel both end the
/// trace with the error, a sent request and no received head.
#[tokio::test]
async fn timeouts_and_cancels_end_the_trace_with_their_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hold = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            open.push(stream);
        }
    });
    let trace = Trace::new();
    let error = direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/slow"),
            timeout: Duration::from_millis(300),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "request timed out");
    assert_eq!(lines(&trace, LogKind::Error), ["request timed out"]);
    let data = trace.snapshot();
    assert!(data.received.is_none());
    assert_eq!(
        data.sent.unwrap().url,
        format!("http://127.0.0.1:{port}/slow")
    );

    let trace = Trace::new();
    let request = Request {
        url: format!("http://127.0.0.1:{port}/slow"),
        trace: Some(trace.clone()),
        ..Request::default()
    };
    let cancel = request.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
    });
    let error = direct().execute(request).await.unwrap_err();
    assert_eq!(lines(&trace, LogKind::Error), [error.to_string()]);
    assert_eq!(error.to_string(), "request cancelled");
    hold.abort();
}

/// The redirect limit ends with its error after the last hop's lines.
#[tokio::test]
async fn the_redirect_limit_is_logged() {
    let (port, _seen, task) = server(|_| {
        vec![
            answer("302 Found", "Location: /1\r\n", ""),
            answer("302 Found", "Location: /2\r\n", ""),
        ]
    })
    .await;
    let trace = Trace::new();
    let error = direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            max_redirects: 1,
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap_err();
    task.await.unwrap();
    let errors = lines(&trace, LogKind::Error);
    assert_eq!(errors.last(), Some(&error.to_string()));
    assert_eq!(lines(&trace, LogKind::Response).len(), 2);
}

/// Large and multi-byte bodies: the kept prefix may end inside a
/// character; the line notes the full size and never panics.
#[tokio::test]
async fn long_multibyte_bodies_are_cut_safely() {
    let body = format!("a{}", "é".repeat(BODY_BYTES / 2 + 10));
    let total = body.len();
    let (port, _seen, task) = server(|_| vec![answer("200 OK", "", "")]).await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            method: "POST".into(),
            url: format!("http://127.0.0.1:{port}/"),
            body,
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    let data = lines(&trace, LogKind::RequestData);
    assert_eq!(data.len(), 1);
    assert!(
        data[0].ends_with(&format!("\n\u{2026} ({total} bytes)")),
        "{}",
        &data[0][data[0].len() - 40..]
    );
    let sent = trace.snapshot().sent.unwrap();
    assert_eq!(sent.body.len(), BODY_BYTES);
}

/// Binary bodies and odd header bytes are shown lossily, never dropped.
#[tokio::test]
async fn binary_bodies_and_huge_or_non_utf8_headers() {
    let big = "v".repeat(60 * 1024);
    let (port, _seen, task) = server(|_| {
        let mut reply =
            b"HTTP/1.1 200 OK\r\nConnection: close\r\nX-Raw: \xff\xfe\r\nX-Big: ".to_vec();
        reply.extend_from_slice(big.as_bytes());
        reply.extend_from_slice(b"\r\nContent-Length: 0\r\n\r\n");
        vec![reply]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            method: "POST".into(),
            url: format!("http://127.0.0.1:{port}/"),
            body_kind: bruno_http::BodyKind::Binary {
                bytes: vec![0, 159, 146, 150, 255],
                content_type: "application/octet-stream".into(),
            },
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    let data = lines(&trace, LogKind::RequestData);
    assert_eq!(data.len(), 1);
    assert!(data[0].contains('\u{fffd}'));
    assert_eq!(
        *trace.snapshot().sent.unwrap().body,
        [0, 159, 146, 150, 255]
    );
    let headers = lines(&trace, LogKind::ResponseHeader);
    assert!(headers.contains(&"x-raw: \u{fffd}\u{fffd}".to_owned()));
    assert!(headers
        .iter()
        .any(|h| h.starts_with("x-big: ") && h.len() == 7 + big.len()));
}

/// proxy-util.js logs "Proxy mode: on | protocol://host:port"; the
/// credentials stay out of the log, and so does the Proxy-Authorization
/// header the client adds for the proxy.
#[tokio::test]
async fn proxy_credentials_never_reach_the_log() {
    let (port, mut seen, task) = server(|_| vec![answer("200 OK", "", "via proxy")]).await;
    let proxy = Proxy::manual(
        "http",
        "127.0.0.1",
        Some(port),
        Some(("alice", "s3cr3t!")),
        "",
    )
    .unwrap();
    let client = Client::with_network(Network {
        proxy,
        ..Default::default()
    })
    .unwrap();
    let trace = Trace::new();
    let response = client
        .execute(Request {
            url: "http://origin.example/path".into(),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert_eq!(response.status, 200);
    let at_proxy = seen.recv().await.unwrap();
    // The proxy itself did get the credentials.
    assert!(at_proxy
        .headers
        .iter()
        .any(|h| h.to_ascii_lowercase().starts_with("proxy-authorization")));
    let data = trace.snapshot();
    let encoded = "YWxpY2U6czNjcjN0IQ"; // base64("alice:s3cr3t!") prefix
    for line in &data.log {
        assert!(
            !line.message.contains("s3cr3t")
                && !line.message.contains("alice")
                && !line.message.contains(encoded)
                && !line
                    .message
                    .to_ascii_lowercase()
                    .contains("proxy-authorization"),
            "{line:?}"
        );
    }
    assert!(
        lines(&trace, LogKind::Info).contains(&format!("Proxy mode: on | http://127.0.0.1:{port}"))
    );
    let sent = data.sent.unwrap();
    assert!(!sent
        .headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("proxy-authorization") || v.contains(encoded)));
}

/// Cross-origin redirects without forwarding: Authorization and
/// Proxy-Authorization never follow (JS strips both), the log names the
/// headers only, and Content-Type survives a 307 (D9 keeps it).
#[tokio::test]
async fn cross_origin_307_keeps_content_type_and_names_only_stripped_headers() {
    let (target, mut at_target, done) = server(|_| vec![answer("200 OK", "", "")]).await;
    let (port, _seen, task) = server(move |_| {
        vec![answer(
            "307 Temporary Redirect",
            &format!("Location: http://localhost:{target}/t\r\n"),
            "",
        )]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            method: "POST".into(),
            url: format!("http://127.0.0.1:{port}/"),
            headers: vec![
                ("Content-Type".into(), "text/plain".into()),
                ("Proxy-Authorization".into(), "Basic cHJveHk6cHc=".into()),
                ("X-Secret".into(), "hunter2".into()),
            ],
            body: "b".into(),
            forward_authorization: false,
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    done.await.unwrap();
    let hop = at_target.recv().await.unwrap();
    let lower: Vec<String> = hop.headers.iter().map(|h| h.to_ascii_lowercase()).collect();
    assert!(lower
        .iter()
        .any(|h| h.starts_with("content-type: text/plain")));
    assert!(!lower.iter().any(|h| h.starts_with("proxy-authorization")));
    assert!(!lower.iter().any(|h| h.starts_with("x-secret")));
    let stripped: Vec<String> = lines(&trace, LogKind::Info)
        .into_iter()
        .filter(|l| l.starts_with("Cross-origin redirect"))
        .collect();
    assert_eq!(stripped.len(), 1);
    assert!(stripped[0].contains("proxy-authorization") && stripped[0].contains("x-secret"));
    assert!(!stripped[0].contains("stripping content-type"));
    for line in trace.snapshot().log.iter().skip_while(|l| {
        !(l.kind == LogKind::Info && l.message.starts_with("Cross-origin redirect"))
    }) {
        assert!(!line.message.contains("hunter2"), "{line:?}");
    }
}

// ----- Unresolved variables, against @usebruno/common interpolate():
// /\{\{([^}]+)\}\}/ with lodash `get`, mocks ({{$name}}) replaced first,
// nested values followed, onUnresolved called once per placeholder.

fn vars(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn unresolved(text: &str, pairs: &[(&str, &str)]) -> Vec<String> {
    let mut names = Vec::new();
    bruno_http::unresolved(text, &vars(pairs), &mut names);
    names
}

#[test]
fn unresolved_names_follow_bruno_lookup_rules() {
    // Dotted keys resolve by exact name; empty values count as resolved.
    assert!(unresolved("{{a.b}}/{{empty}}", &[("a.b", "1"), ("empty", "")]).is_empty());
    // process.env lookups report their full path, as bru.getProcessEnv does.
    assert_eq!(
        unresolved("{{process.env.API_KEY}}", &[]),
        ["process.env.API_KEY"]
    );
    assert!(unresolved("{{process.env.API_KEY}}", &[("process.env.API_KEY", "k")]).is_empty());
    // A nested value reports the inner name, not the outer one.
    assert_eq!(
        unresolved(
            "{{outer}}",
            &[("outer", "x-{{inner}}-{{also}}"), ("also", "1")]
        ),
        ["inner"]
    );
    // Mutual recursion resolves (to itself) and reports nothing.
    assert!(unresolved("{{a}}", &[("a", "{{b}}"), ("b", "{{a}}")]).is_empty());
    // Duplicates are reported once, in order of first use.
    assert_eq!(
        unresolved("{{z}}{{y}}{{z}}{{x}}{{y}}", &[]),
        ["z", "y", "x"]
    );
    // Unicode names and text around them.
    assert_eq!(unresolved("é{{ünï}}ö{{日本}}", &[("日本", "x")]), ["ünï"]);
    // An unclosed placeholder takes the next closing braces, like the regex.
    assert_eq!(unresolved("{{x {{y}}", &[]), ["x {{y"]);
    assert!(unresolved("{{open", &[]).is_empty());
}

/// The JS pattern needs at least one character that is not `}`: `{{}}`
/// and `{{a}b}}` are not placeholders and are never reported.
#[test]
fn malformed_placeholders_are_not_reported() {
    assert!(unresolved("{{}}", &[]).is_empty());
    assert!(unresolved("{{a}b}}", &[]).is_empty());
    assert!(!unresolved("{{  }}", &[]).contains(&String::new()));
}

/// Bruno replaces known mock variables ({{$randomInt}}, {{$guid}}, …)
/// before the lookup, so they never show as unresolved; only unknown
/// `$names` do.
#[test]
#[ignore = "QA B6b: dynamic {{$random…}} variables not implemented yet (later batch)"]
fn dynamic_variables_are_not_reported() {
    assert_eq!(
        unresolved(
            "{{$randomInt}}/{{$guid}}/{{$timestamp}}/{{$notAThing}}",
            &[]
        ),
        ["$notAThing"]
    );
}

#[test]
fn request_parts_are_scanned_like_interpolate_vars() {
    use bruno_http::{ApiKeyLocation, Auth, BodyKind, UploadPart};
    let base = Request {
        url: "https://h/{{p}}?q={{q}}".into(),
        vars: vars(&[("ok", "1")]),
        ..Request::default()
    };
    let form = Request {
        body_kind: BodyKind::Form(vec![("f".into(), "{{fv}}".into())]),
        auth: Auth::Basic {
            username: "{{user}}".into(),
            password: "{{pass}}".into(),
        },
        ..base.clone()
    };
    assert_eq!(
        form.unresolved_variables(),
        ["p", "q", "fv", "user", "pass"]
    );
    let multipart = Request {
        body_kind: BodyKind::Multipart(vec![
            UploadPart::Text {
                name: "t".into(),
                value: "{{mv}}".into(),
                content_type: String::new(),
            },
            UploadPart::File {
                name: "f".into(),
                filename: "x.bin".into(),
                bytes: b"{{inside_file}}".to_vec(),
                content_type: String::new(),
            },
        ]),
        auth: Auth::ApiKey {
            name: "{{kn}}".into(),
            value: "{{ok}}".into(),
            location: ApiKeyLocation::Query,
        },
        ..base.clone()
    };
    // File contents are never interpolated, so never reported.
    assert_eq!(multipart.unresolved_variables(), ["p", "q", "mv", "kn"]);
    let text = Request {
        body: "{{tv}}".into(),
        body_kind: BodyKind::Text,
        ..base.clone()
    };
    assert_eq!(text.unresolved_variables(), ["p", "q", "tv"]);
}

/// interpolate-vars.js interpolates every oauth1config field, so an
/// unresolved consumer key shows in the notice.
#[test]
fn oauth1_fields_are_scanned() {
    let request = Request {
        url: "https://h/".into(),
        auth: bruno_http::Auth::OAuth1(bruno_http::OAuth1::new(
            vec![
                ("consumerKey".into(), "{{ck}}".into()),
                ("consumerSecret".into(), "{{cs}}".into()),
            ],
            None,
        )),
        ..Request::default()
    };
    assert_eq!(request.unresolved_variables(), ["ck", "cs"]);
}

/// JS sets the cookie header for the redirect target from the jar; the
/// trace lists the Cookie the client adds, as getSentHeaders shows it.
#[tokio::test]
async fn cookies_set_on_a_redirect_show_on_the_next_hop() {
    let (port, mut seen, task) = server(|_| {
        vec![
            answer(
                "302 Found",
                "Set-Cookie: sid=abc; Path=/\r\nLocation: /next\r\n",
                "",
            ),
            answer("200 OK", "", ""),
        ]
    })
    .await;
    let trace = Trace::new();
    direct()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    seen.recv().await.unwrap();
    let second = seen.recv().await.unwrap();
    assert!(
        second.headers.iter().any(|h| h == "cookie: sid=abc"),
        "{second:?}"
    );
    let headers = lines(&trace, LogKind::RequestHeader);
    assert_eq!(
        headers
            .iter()
            .filter(|h| h.starts_with("cookie: "))
            .collect::<Vec<_>>(),
        ["cookie: sid=abc"]
    );
}
