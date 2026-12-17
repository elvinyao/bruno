// QA for parity batch B2: "Forward Authorization on Redirect", checked
// against bruno-electron/src/ipc/network/axios-instance.js (redirect
// interceptor) and @usebruno/common isSameOrigin (WHATWG URL origin).
//
// Tests marked #[ignore = "B2 QA: ..."] assert Bruno's behaviour where the
// native client differs; run them with `cargo test -- --ignored`.
use bruno_http::{Auth, Client, Request};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

struct Capture {
    line: String,
    headers: Vec<(String, String)>,
}

impl Capture {
    fn values(&self, key: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

async fn capture(stream: &mut TcpStream) -> Capture {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let mut headers = Vec::new();
    let mut length = 0;
    loop {
        let mut field = String::new();
        reader.read_line(&mut field).await.unwrap();
        if field == "\r\n" {
            break;
        }
        let (key, value) = field.split_once(':').unwrap();
        if key.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap();
        }
        headers.push((key.to_ascii_lowercase(), value.trim().to_owned()));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await.unwrap();
    Capture {
        line: line.trim().to_owned(),
        headers,
    }
}

fn reply(status: &str, headers: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: 0\r\n\r\n")
        .into_bytes()
}

/// One listener that answers the replies built from its port, in order.
async fn server_with(replies: impl FnOnce(u16) -> Vec<Vec<u8>>) -> (u16, JoinHandle<Vec<Capture>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let replies = replies(port);
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            requests.push(capture(&mut stream).await);
            stream.write_all(&reply).await.unwrap();
        }
        requests
    });
    (port, task)
}

async fn server(replies: Vec<Vec<u8>>) -> (u16, JoinHandle<Vec<Capture>>) {
    server_with(|_| replies).await
}

fn request(url: String, forward: bool) -> Request {
    Request {
        url,
        timeout: Duration::from_secs(5),
        auth: Auth::Bearer("token".into()),
        headers: vec![
            ("Proxy-Authorization".into(), "Basic proxy".into()),
            ("X-Api-Key".into(), "k".into()),
        ],
        forward_authorization: forward,
        ..Request::default()
    }
}

/// Redirect from 127.0.0.1 to localhost on the same port: a different
/// WHATWG origin (host differs) served by the same listener.
async fn cross_host(forward: bool) -> Vec<Capture> {
    let (port, task) = server_with(|port| {
        vec![
            reply(
                "302 Found",
                &format!("Location: http://localhost:{port}/next\r\n"),
            ),
            reply("200 OK", ""),
        ]
    })
    .await;
    let res = Client::new()
        .execute(request(format!("http://127.0.0.1:{port}/start"), forward))
        .await
        .unwrap();
    assert_eq!(res.status, 200);
    assert_eq!(res.redirects, 1);
    task.await.unwrap()
}

#[tokio::test]
async fn cross_origin_redirect_strips_authorization_when_forwarding_is_off() {
    let sent = cross_host(false).await;
    assert_eq!(sent[0].values("authorization"), ["Bearer token"]);
    assert_eq!(sent[1].line, "GET /next HTTP/1.1");
    assert!(sent[1].values("authorization").is_empty());
    assert!(sent[1].values("proxy-authorization").is_empty());
}

#[tokio::test]
async fn cross_origin_redirect_keeps_authorization_when_forwarding_is_on() {
    let sent = cross_host(true).await;
    assert_eq!(sent[1].values("authorization"), ["Bearer token"]);
    assert_eq!(sent[1].values("proxy-authorization"), ["Basic proxy"]);
}

#[tokio::test]
#[ignore = "kept: project decision D9"]
async fn cross_origin_redirect_keeps_custom_headers_like_bruno() {
    let sent = cross_host(false).await;
    assert_eq!(sent[1].values("x-api-key"), ["k"]);
}

#[tokio::test]
async fn host_case_is_the_same_origin() {
    // URL origins compare the normalised host: LOCALHOST == localhost, so
    // nothing is stripped even with forwarding off.
    let (port, task) = server_with(|port| {
        vec![
            reply(
                "307 Temporary Redirect",
                &format!("Location: http://LOCALHOST:{port}/b\r\n"),
            ),
            reply("200 OK", ""),
        ]
    })
    .await;
    let res = Client::new()
        .execute(request(format!("http://localhost:{port}/a"), false))
        .await
        .unwrap();
    assert_eq!(res.status, 200);
    let sent = task.await.unwrap();
    assert_eq!(sent[1].values("authorization"), ["Bearer token"]);
    assert_eq!(sent[1].values("proxy-authorization"), ["Basic proxy"]);
    assert_eq!(sent[1].values("x-api-key"), ["k"]);
}

#[tokio::test]
async fn same_origin_redirect_keeps_everything_with_forwarding_off() {
    let (port, task) = server(vec![
        reply("302 Found", "Location: /next\r\n"),
        reply("200 OK", ""),
    ])
    .await;
    Client::new()
        .execute(request(format!("http://127.0.0.1:{port}/"), false))
        .await
        .unwrap();
    let sent = task.await.unwrap();
    assert_eq!(sent[1].values("authorization"), ["Bearer token"]);
    assert_eq!(sent[1].values("proxy-authorization"), ["Basic proxy"]);
    assert_eq!(sent[1].values("x-api-key"), ["k"]);
}

async fn method_after(status: &str, method: &str) -> String {
    let (port, task) = server(vec![
        reply(status, "Location: /next\r\n"),
        reply("200 OK", ""),
    ])
    .await;
    let req = Request {
        method: method.into(),
        body: "x".into(),
        ..request(format!("http://127.0.0.1:{port}/"), true)
    };
    Client::new().execute(req).await.unwrap();
    task.await.unwrap()[1].line.clone()
}

#[tokio::test]
async fn redirect_methods_that_match_bruno() {
    // [301, 302, 303] && method !== 'head' -> GET; 307/308 keep the method.
    assert_eq!(
        method_after("301 Moved Permanently", "POST").await,
        "GET /next HTTP/1.1"
    );
    assert_eq!(
        method_after("303 See Other", "PUT").await,
        "GET /next HTTP/1.1"
    );
    assert_eq!(
        method_after("303 See Other", "HEAD").await,
        "HEAD /next HTTP/1.1"
    );
    assert_eq!(
        method_after("307 Temporary Redirect", "PUT").await,
        "PUT /next HTTP/1.1"
    );
    assert_eq!(
        method_after("308 Permanent Redirect", "DELETE").await,
        "DELETE /next HTTP/1.1"
    );
}

#[tokio::test]
async fn redirect_301_302_turn_any_method_into_get_like_bruno() {
    assert_eq!(
        method_after("301 Moved Permanently", "PUT").await,
        "GET /next HTTP/1.1"
    );
    assert_eq!(
        method_after("302 Found", "PATCH").await,
        "GET /next HTTP/1.1"
    );
    assert_eq!(
        method_after("302 Found", "DELETE").await,
        "GET /next HTTP/1.1"
    );
}
