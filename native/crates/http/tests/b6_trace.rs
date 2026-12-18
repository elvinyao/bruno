// Batch B6b: the network log behind Bruno's Timeline (axios-instance.js
// request/response interceptors), recorded only when a request asks for it.
use bruno_http::{Client, LogKind, Proxy, Request, Trace};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Answers each connection with the next reply built from the port.
async fn server(replies: impl FnOnce(u16) -> Vec<String>) -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let replies = replies(port);
    let task = tokio::spawn(async move {
        for reply in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some((key, value)) = line.split_once(':') {
                    if key.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap();
                    }
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).await.unwrap();
            stream.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (port, task)
}

fn answer(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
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

#[tokio::test]
async fn a_traced_request_logs_each_hop_like_bruno() {
    let (port, task) = server(|port| {
        vec![
            answer("302 Found", "Location: /next\r\n", ""),
            answer(
                "200 OK",
                &format!("Content-Type: text/plain\r\nX-Port: {port}\r\n"),
                "done",
            ),
        ]
    })
    .await;
    let trace = Trace::new();
    let client = Client::with_network(bruno_http::Network {
        proxy: Proxy::Direct,
        ..Default::default()
    })
    .unwrap();
    let response = client
        .execute(Request {
            method: "POST".into(),
            url: format!("http://127.0.0.1:{port}/start"),
            headers: vec![("X-Id".into(), "7".into())],
            body: "hello".into(),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    assert_eq!(response.status, 200);

    let data = trace.snapshot();
    assert!(data.started.is_some());
    let separators = data
        .log
        .iter()
        .filter(|line| line.kind == LogKind::Separator)
        .count();
    assert_eq!(separators, 2, "one separator per hop");
    let requests = lines(&trace, LogKind::Request);
    assert_eq!(
        requests,
        [
            format!("POST http://127.0.0.1:{port}/start"),
            format!("GET http://127.0.0.1:{port}/next")
        ]
    );
    assert_eq!(lines(&trace, LogKind::RequestData), ["hello"]);
    let info = lines(&trace, LogKind::Info);
    assert!(info.contains(&format!(
        "Preparing request to http://127.0.0.1:{port}/start"
    )));
    assert!(info.iter().any(|l| l.starts_with("Current time is ")));
    assert!(info.contains(&"Proxy mode: off".to_owned()));
    assert!(info.contains(&format!(
        "Resolving relative redirect URL: /next \u{2192} http://127.0.0.1:{port}/next"
    )));
    assert!(info.contains(
        &"Changed method from POST to GET for 302 redirect and removed request body".to_owned()
    ));
    assert_eq!(
        lines(&trace, LogKind::Response),
        ["HTTP/1.1 302 Found", "HTTP/1.1 200 OK"]
    );
    assert_eq!(
        lines(&trace, LogKind::Error),
        ["there was an error executing the request!"],
        "the 3xx hop is rejected by Bruno's client before it follows"
    );
    let sent = lines(&trace, LogKind::RequestHeader);
    assert!(sent.contains(&"x-id: 7".to_owned()));
    assert!(sent.contains(&"accept: */*".to_owned()));
    let timing = lines(&trace, LogKind::Timing);
    assert_eq!(
        timing
            .iter()
            .filter(|l| l.starts_with("Request completed in "))
            .count(),
        2
    );
    let sent = data.sent.unwrap();
    assert_eq!((sent.method.as_str(), sent.body.len()), ("GET", 0));
    let received = data.received.unwrap();
    assert_eq!((received.status, received.version.as_str()), (200, "1.1"));
    assert!(received
        .headers
        .iter()
        .any(|(k, v)| k == "x-port" && *v == port.to_string()));
}

#[tokio::test]
async fn cross_origin_redirects_name_the_headers_left_behind() {
    let (target, done) = server(|_| vec![answer("200 OK", "", "")]).await;
    let (port, task) = server(move |_| {
        vec![answer(
            "307 Temporary Redirect",
            &format!("Location: http://localhost:{target}/\r\n"),
            "",
        )]
    })
    .await;
    let trace = Trace::new();
    Client::try_new()
        .unwrap()
        .execute(Request {
            url: format!("http://127.0.0.1:{port}/"),
            headers: vec![
                ("X-Api-Key".into(), "secret-value".into()),
                ("Authorization".into(), "Bearer t".into()),
            ],
            forward_authorization: false,
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap();
    task.await.unwrap();
    done.await.unwrap();
    let stripped: Vec<_> = lines(&trace, LogKind::Info)
        .into_iter()
        .filter(|l| l.starts_with("Cross-origin redirect"))
        .collect();
    assert_eq!(stripped.len(), 1);
    assert!(stripped[0].contains("x-api-key") && stripped[0].contains("authorization"));
    assert!(!stripped[0].contains("secret-value"), "names only");
    assert!(!stripped[0].contains("Authorization and Proxy-Authorization"));
}

#[tokio::test]
async fn failures_and_proxy_credentials() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let trace = Trace::new();
    let proxy = Proxy::manual("http", "127.0.0.1", Some(port), Some(("user", "pa55")), "").unwrap();
    let client = Client::with_network(bruno_http::Network {
        proxy,
        ..Default::default()
    })
    .unwrap();
    let error = client
        .execute(Request {
            url: "http://example.invalid/".into(),
            trace: Some(trace.clone()),
            ..Request::default()
        })
        .await
        .unwrap_err();
    let log = trace.snapshot().log;
    assert!(log
        .iter()
        .all(|line| !line.message.contains("pa55") && !line.message.contains("user@")));
    assert!(
        lines(&trace, LogKind::Info).contains(&format!("Proxy mode: on | http://127.0.0.1:{port}"))
    );
    assert_eq!(lines(&trace, LogKind::Error), [error.to_string()]);
    assert!(trace.snapshot().received.is_none());
}

#[tokio::test]
async fn untraced_requests_record_nothing() {
    let (port, task) = server(|_| vec![answer("200 OK", "", "")]).await;
    let request = Request {
        url: format!("http://127.0.0.1:{port}/"),
        ..Request::default()
    };
    assert!(request.trace.is_none());
    Client::try_new().unwrap().execute(request).await.unwrap();
    task.await.unwrap();
}

#[test]
fn unresolved_variables_cover_the_interpolated_parts() {
    let request = Request {
        url: "{{base}}/items/{{id}}".into(),
        headers: vec![("X-{{h}}".into(), "{{token}}".into())],
        params: vec![("q".into(), "{{base}}".into())],
        body: r#"{"a":"{{missing}}"}"#.into(),
        body_kind: bruno_http::BodyKind::Json,
        auth: bruno_http::Auth::Bearer("{{bearer}}".into()),
        vars: [("id".into(), "1".into()), ("token".into(), "t".into())].into(),
        ..Request::default()
    };
    assert_eq!(
        request.unresolved_variables(),
        ["base", "h", "missing", "bearer"]
    );
}

/// The data line shows at most 64 KiB of the body, then its size; the
/// Body block keeps up to 1 MiB and a redirect shares that copy.
#[tokio::test]
async fn the_request_data_line_is_cut_at_64_kib() {
    let body = "b".repeat(bruno_http::trace::LOG_BYTES * 3);
    let total = body.len();
    let (port, task) = server(|_| vec![answer("200 OK", "", "")]).await;
    let trace = Trace::new();
    direct_client()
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
    assert_eq!(
        data,
        [format!(
            "{}\n\u{2026} ({total} bytes)",
            "b".repeat(bruno_http::trace::LOG_BYTES)
        )]
    );
    assert_eq!(trace.take().sent.unwrap().body.len(), total);
    assert!(trace.snapshot().sent.is_none(), "take empties the record");
}

fn direct_client() -> Client {
    Client::with_network(bruno_http::Network {
        proxy: Proxy::Direct,
        ..Default::default()
    })
    .unwrap()
}
