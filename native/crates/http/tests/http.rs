use bruno_http::{interpolate, ApiKeyLocation, Auth, BodyKind, Client, Error, Request};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[path = "http/oauth1.rs"]
mod oauth1;

struct Capture {
    line: String,
    headers: Vec<(String, String)>,
    body: String,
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

// Minimal HTTP/1.1 fixture for text requests with known body lengths.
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
        body: String::from_utf8(body).unwrap(),
    }
}

fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn ok() -> Vec<u8> {
    reply("200 OK", "", b"ok")
}

async fn server(replies: Vec<Vec<u8>>) -> (String, JoinHandle<Vec<Capture>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            requests.push(capture(&mut stream).await);
            stream.write_all(&reply).await.unwrap();
        }
        requests
    });
    (base, task)
}

fn get(url: &str) -> Request {
    Request {
        url: url.to_owned(),
        timeout: Duration::from_secs(5),
        ..Request::default()
    }
}

#[test]
fn variables_resolve_by_key_with_nested_references_and_cycles() {
    let vars = [
        ("url".into(), "https://{{ server.name }}/{{version}}".into()),
        ("server.name".into(), "example.org".into()),
        ("version".into(), "v1".into()),
        ("a".into(), "{{b}}".into()),
        ("b".into(), "{{a}}".into()),
    ]
    .into();
    assert_eq!(
        interpolate("路径 {{url}}/{{a}}/{{ missing }}/{{version}}{{", &vars),
        "路径 https://example.org/v1/{{a}}/{{ missing }}/v1{{"
    );
}

#[tokio::test]
async fn text_basic_query_headers_and_non_success_response() {
    let (base, task) = server(vec![reply(
        "422 Invalid",
        "X-Tag: first\r\nX-Tag: second\r\n",
        &[0, 255, 1],
    )])
    .await;
    let req = Request {
        method: "post".into(),
        url: "{{base}}/a b?existing=yes&first=%2B&second={{dynamic}}".into(),
        vars: [
            ("base".into(), base),
            ("field".into(), "test".into()),
            ("who".into(), "joe".into()),
            ("dynamic".into(), "a+b&c#d=100%".into()),
        ]
        .into(),
        params: vec![
            ("{{field}}".into(), "a b&+".into()),
            ("test".into(), "{{who}}".into()),
        ],
        headers: vec![
            ("X-{{field}}".into(), "{{who}}".into()),
            ("x-test".into(), "other".into()),
            ("Content-Type".into(), "text/markdown".into()),
            ("Authorization".into(), "old".into()),
        ],
        body: "hello {{who}}".into(),
        auth: Auth::Basic {
            username: "{{who}}".into(),
            password: "pw".into(),
        },
        ..Request::default()
    };
    let result = Client::new().execute(req).await.unwrap();
    assert_eq!(result.status, 422);
    assert_eq!(result.body, [0, 255, 1]);
    assert!(!result.truncated);
    assert!(result.elapsed > Duration::ZERO);
    for tag in ["first", "second"] {
        assert!(result.headers.contains(&("x-tag".into(), tag.into())));
    }
    let captures = task.await.unwrap();
    let sent = &captures[0];
    assert_eq!(
        sent.line,
        "POST /a%20b?existing=yes&first=%2B&second=a%2Bb%26c%23d%3D100%25&test=a+b%26%2B&test=joe HTTP/1.1"
    );
    assert_eq!(sent.values("authorization"), ["Basic am9lOnB3"]);
    assert_eq!(sent.values("content-type"), ["text/markdown"]);
    assert_eq!(sent.values("x-test"), ["joe", "other"]);
    assert_eq!(sent.body, "hello joe");
}

#[tokio::test]
async fn json_escaping_bearer_and_post_redirect_to_get_with_session_cookies() {
    let (base, task) = server(vec![
        reply(
            "302 Found",
            "Location: /next\r\nSet-Cookie: sid=abc; Path=/; HttpOnly\r\n",
            b"",
        ),
        ok(),
        ok(),
        ok(),
    ])
    .await;
    let req = Request {
        method: "POST".into(),
        body_kind: BodyKind::Json,
        body: r#"{"text":"\"{{word}}","count":{{number}}}"#.into(),
        vars: [
            ("word".into(), "x\"y\nz".into()),
            ("number".into(), "12".into()),
        ]
        .into(),
        auth: Auth::Bearer("token-{{number}}".into()),
        ..get(&base)
    };
    let client = Client::try_new().unwrap();
    let result = client.execute(req).await.unwrap();
    assert_eq!(result.final_url, format!("{base}/next"));
    assert_eq!(result.redirects, 1);
    client.clone().execute(get(&base)).await.unwrap();
    Client::new().execute(get(&base)).await.unwrap();
    let sent = task.await.unwrap();
    assert_eq!(sent[0].values("content-type"), ["application/json"]);
    assert_eq!(sent[0].body, r#"{"text":"\"x\"y\nz","count":12}"#);
    assert_eq!(sent[1].line, "GET /next HTTP/1.1");
    assert!(sent[1].body.is_empty());
    assert!(sent[1].values("content-type").is_empty());
    assert_eq!(sent[1].values("authorization"), ["Bearer token-12"]);
    assert_eq!(sent[1].values("cookie"), ["sid=abc"]);
    assert_eq!(sent[2].values("cookie"), ["sid=abc"]);
    assert!(sent[3].values("cookie").is_empty());
}

#[tokio::test]
async fn schemeless_hosts_and_bruno_url_encoding_on_wire() {
    let (base, task) = server(vec![ok(), ok(), ok()]).await;
    let client = Client::new();
    let mut req = Request {
        url: "{{host}}/a%2Fb/c:d?q=%20&flag&empty=&a={{v}}&next=https://a.test/#end".into(),
        vars: [
            ("host".into(), base.trim_start_matches("http://").into()),
            ("v".into(), "a+b=c&d".into()),
        ]
        .into(),
        ..Request::default()
    };
    client.execute(req.clone()).await.unwrap();
    req.encode_url = true;
    client.execute(req.clone()).await.unwrap();
    req.url = "{{host}}/x?page=1&key=old&key=duplicate".into();
    req.auth = Auth::ApiKey {
        name: "key".into(),
        value: "A+B/C=".into(),
        location: ApiKeyLocation::Query,
    };
    client.execute(req).await.unwrap();
    let sent = task.await.unwrap();
    assert_eq!(
        sent[0].line,
        "GET /a%2Fb/c:d?q=%20&flag&empty=&a=a%2Bb%3Dc%26d&next=https://a.test/ HTTP/1.1"
    );
    assert_eq!(sent[1].line, "GET /a%2Fb/c%3Ad?q=%2520&flag&empty=&a=a%2Bb%3Dc%26d&next=https%3A%2F%2Fa.test%2F%23end HTTP/1.1");
    assert_eq!(sent[2].line, "GET /x?page=1&key=A%2BB%2FC%3D HTTP/1.1");
}

#[tokio::test]
async fn form_and_query_api_key_survive_as_encoded_fields() {
    let (base, task) = server(vec![ok()]).await;
    let req = Request {
        method: "POST".into(),
        vars: [
            ("field".into(), "q".into()),
            ("secret".into(), "a+b c".into()),
        ]
        .into(),
        body_kind: BodyKind::Form(vec![
            ("{{field}}".into(), "{{secret}}".into()),
            ("q".into(), "a=b".into()),
        ]),
        auth: Auth::ApiKey {
            name: "key-{{field}}".into(),
            value: "{{secret}}".into(),
            location: ApiKeyLocation::Query,
        },
        ..get(&format!("{base}/?key-q=old&key-q=duplicate"))
    };
    Client::new().execute(req).await.unwrap();
    let sent = task.await.unwrap();
    assert_eq!(sent[0].line, "POST /?key-q=a%2Bb+c HTTP/1.1");
    assert_eq!(
        sent[0].values("content-type"),
        ["application/x-www-form-urlencoded"]
    );
    assert_eq!(sent[0].body, "q=a%2Bb+c&q=a%3Db");
}

#[tokio::test]
async fn temporary_redirect_replays_body_but_drops_credentials_on_origin_change() {
    let (dst, target) = server(vec![ok()]).await;
    let (src, source) = server(vec![reply(
        "307 Temporary Redirect",
        &format!("Location: {dst}/new\r\n"),
        b"",
    )])
    .await;
    let req = Request {
        method: "PUT".into(),
        body: "hello".into(),
        auth: Auth::ApiKey {
            name: "X-Private".into(),
            value: "value".into(),
            location: ApiKeyLocation::Header,
        },
        headers: vec![
            ("Cookie".into(), "custom=yes".into()),
            ("Authorization".into(), "test".into()),
        ],
        forward_authorization: false,
        ..get(&src)
    };
    Client::new().execute(req).await.unwrap();
    let first = source.await.unwrap();
    assert_eq!(first[0].values("x-private"), ["value"]);
    let second = target.await.unwrap();
    assert_eq!(second[0].line, "PUT /new HTTP/1.1");
    assert_eq!(second[0].body, "hello");
    for key in ["x-private", "authorization", "cookie"] {
        assert!(second[0].values(key).is_empty());
    }
}

#[tokio::test]
async fn same_origin_redirects_keep_authorization_even_when_forwarding_is_off() {
    let (base, task) = server(vec![reply("302 Found", "Location: /next\r\n", b""), ok()]).await;
    let mut req = get(&base);
    req.auth = Auth::Bearer("example".into());
    req.forward_authorization = false;
    req.timeout = Duration::ZERO;
    assert_eq!(Client::new().execute(req).await.unwrap().status, 200);
    let sent = task.await.unwrap();
    assert_eq!(sent[0].values("authorization"), ["Bearer example"]);
    assert_eq!(sent[1].values("authorization"), ["Bearer example"]);
}

#[tokio::test]
async fn cross_origin_redirects_forward_authorization_by_default() {
    let (dst, target) = server(vec![ok()]).await;
    let (src, source) = server(vec![reply(
        "302 Found",
        &format!("Location: {dst}/new\r\n"),
        b"",
    )])
    .await;
    let req = Request {
        auth: Auth::Basic {
            username: "user".into(),
            password: "pass".into(),
        },
        headers: vec![
            ("Proxy-Authorization".into(), "Basic proxy".into()),
            ("X-Private".into(), "secret".into()),
        ],
        ..get(&src)
    };
    assert!(req.forward_authorization);
    Client::new().execute(req).await.unwrap();
    source.await.unwrap();
    let second = target.await.unwrap();
    assert_eq!(second[0].values("authorization"), ["Basic dXNlcjpwYXNz"]);
    assert_eq!(second[0].values("proxy-authorization"), ["Basic proxy"]);
    // Other custom headers still stay with their origin.
    assert!(second[0].values("x-private").is_empty());
}

#[tokio::test]
async fn redirect_limits_and_disabled_redirects() {
    let redirect = reply("308 Permanent Redirect", "Location: /again\r\n", b"stop");
    let (base, task) = server(vec![redirect; 3]).await;
    let client = Client::new();
    let mut req = get(&base);
    req.max_redirects = 0;
    let result = client.execute(req.clone()).await.unwrap();
    assert_eq!((result.status, result.redirects), (308, 0));
    assert_eq!(result.body, b"stop");
    req.max_redirects = 1;
    assert!(matches!(
        client.execute(req).await,
        Err(Error::TooManyRedirects)
    ));
    assert_eq!(task.await.unwrap().len(), 3);
}

#[tokio::test]
async fn ten_mib_json_is_complete_at_the_exact_limit() {
    const SIZE: usize = 10 * 1024 * 1024;
    let mut json = vec![b'x'; SIZE];
    json[0] = b'"';
    json[SIZE - 1] = b'"';
    let (base, task) = server(vec![reply(
        "200 OK",
        "Content-Type: application/json\r\n",
        &json,
    )])
    .await;
    let mut req = get(&base);
    assert!(req.max_response_bytes >= SIZE);
    req.max_response_bytes = SIZE;
    let response = Client::new().execute(req).await.unwrap();
    assert_eq!(response.body.len(), SIZE);
    assert!(response.body == json);
    assert!(!response.truncated);
    task.await.unwrap();
}

#[tokio::test]
async fn limits_apply_to_chunked_and_decompressed_bytes() {
    // gzip-compressed 1024 ASCII x characters.
    let gzip = [
        31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 171, 168, 24, 5, 163, 96, 20, 140, 84, 0, 0, 99, 240,
        215, 72, 0, 4, 0, 0,
    ];
    let (base, task) = server(vec![
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n".to_vec(),
        reply("200 OK", "Content-Encoding: gzip\r\n", &gzip), ok(),
    ]).await;
    let client = Client::new();
    for (limit, expected) in [(3, b"abc".to_vec()), (128, vec![b'x'; 128]), (0, vec![])] {
        let mut req = get(&base);
        req.max_response_bytes = limit;
        let response = client.execute(req).await.unwrap();
        assert!(response.truncated);
        assert_eq!(response.body, expected);
    }
    task.await.unwrap();
}

#[tokio::test]
async fn sse_keeps_streaming_past_body_limit_until_cancelled() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut req = get(&format!("http://{}", listener.local_addr().unwrap()));
    let cancel = req.cancel.clone();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    req.max_response_bytes = 1;
    req.on_sse = Some(std::sync::Arc::new(move |_, chunk| {
        tx.send(chunk.to_vec()).unwrap();
    }));
    let task = tokio::spawn(async move { Client::new().execute(req).await });
    let (mut stream, _) = listener.accept().await.unwrap();
    capture(&mut stream).await;
    stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        assert!(rx.recv().await.unwrap().is_empty());
        for event in ["data: hello\n\n", "data: world\n\n"] {
            stream.write_all(event.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            while bytes.len() < event.len() {
                bytes.extend(rx.recv().await.unwrap());
            }
            assert_eq!(bytes, event.as_bytes());
        }
        cancel.cancel();
        assert!(matches!(task.await.unwrap(), Err(Error::Cancelled)));
        assert_eq!(stream.read(&mut [0]).await.unwrap(), 0);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cancellation_interrupts_a_pending_body_read() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let req = get(&format!("http://{}", listener.local_addr().unwrap()));
    let cancel = req.cancel.clone();
    let client = Client::new();
    let task = tokio::spawn(async move { client.execute(req).await });
    let (mut stream, _) = listener.accept().await.unwrap();
    capture(&mut stream).await;
    stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(result, Err(Error::Cancelled)));
}

#[tokio::test]
async fn cancellation_before_dispatch_and_timeout_waiting_for_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new();
    let cancelled = Request::default();
    cancelled.cancel.cancel();
    assert!(matches!(
        client.execute(cancelled).await,
        Err(Error::Cancelled)
    ));
    let mut req = get(&format!("http://{}", listener.local_addr().unwrap()));
    req.timeout = Duration::from_millis(50);
    assert!(matches!(client.execute(req).await, Err(Error::Timeout)));
}

#[tokio::test]
async fn rejects_invalid_inputs_before_dispatch() {
    let client = Client::new();
    assert!(matches!(
        client.execute(get("file:///tmp")).await,
        Err(Error::InvalidUrl)
    ));
    let mut req = get("http://127.0.0.1:1");
    req.method = "bad method".into();
    assert!(matches!(
        client.execute(req).await,
        Err(Error::InvalidMethod)
    ));
    let mut req = get("http://127.0.0.1:1");
    req.headers.push(("x-field".into(), "bad\r\nvalue".into()));
    assert!(matches!(
        client.execute(req).await,
        Err(Error::InvalidHeader)
    ));
}
