//! QA B9: changing Preferences > General rebuilds the client. Bruno keeps
//! the cookie jar and lets requests already sent finish; the new cookie
//! policy applies to the shared jar from then on.
use bruno_http::{Client, CookiePolicy, HttpVersion, Network, Request};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

fn request(url: String) -> Request {
    Request {
        url,
        timeout: Duration::from_secs(10),
        ..Default::default()
    }
}

/// Answers every request on its own connection. `/set` sets `s=1`,
/// `/set2` sets `t=2`, `/slow` waits for `release`; each request line and
/// Cookie header is reported.
async fn server(
    mut release: oneshot::Receiver<()>,
) -> (String, mpsc::UnboundedReceiver<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    let (slow_tx, mut slow_rx) = mpsc::unbounded_channel::<oneshot::Sender<()>>();
    tokio::spawn(async move {
        if let Some(done) = slow_rx.recv().await {
            let _ = (&mut release).await;
            let _ = done.send(());
        }
    });
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let tx = tx.clone();
            let slow_tx = slow_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                reader.read_line(&mut first).await.unwrap();
                let path = first.split_whitespace().nth(1).unwrap_or("").to_owned();
                let mut cookie = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).await.unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("cookie:") {
                        cookie = v.trim().to_owned();
                    }
                }
                let _ = tx.send((path.clone(), cookie));
                let set = match path.as_str() {
                    "/set" => "Set-Cookie: s=1; Path=/\r\n",
                    "/set2" => "Set-Cookie: t=2; Path=/\r\n",
                    _ => "",
                };
                if path == "/slow" {
                    let (done_tx, done_rx) = oneshot::channel();
                    slow_tx.send(done_tx).unwrap();
                    let _ = done_rx.await;
                }
                let body = format!("ok {path}");
                let reply = format!(
                    "HTTP/1.1 200 OK\r\n{set}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let stream = reader.get_mut();
                stream.write_all(reply.as_bytes()).await.unwrap();
                let _ = stream.shutdown().await;
            });
        }
    });
    (base, rx)
}

#[tokio::test]
async fn new_settings_keep_cookies_and_let_sent_requests_finish() {
    let (release, release_rx) = oneshot::channel();
    let (base, mut seen) = server(release_rx).await;
    let first = Client::with_network(Network::default()).unwrap();
    assert_eq!(
        first
            .execute(request(format!("{base}/set")))
            .await
            .unwrap()
            .status,
        200
    );
    assert_eq!(seen.recv().await.unwrap().0, "/set");

    // A request in flight on the old client...
    let old = first.clone();
    let slow_url = format!("{base}/slow");
    let in_flight = tokio::spawn(async move { old.execute(request(slow_url)).await });
    let (path, cookie) = seen.recv().await.unwrap();
    assert_eq!((path.as_str(), cookie.as_str()), ("/slow", "s=1"));

    // ...while General changes: HTTP/2 auto, stop storing cookies.
    let second = first
        .rebuild(Network {
            http_version: HttpVersion::Auto,
            cookies: CookiePolicy {
                store: false,
                send: true,
            },
            ..Default::default()
        })
        .unwrap();
    assert!(first.shares_cookies_with(&second));
    // The kept cookie is still sent; the new one is not stored.
    assert_eq!(
        second
            .execute(request(format!("{base}/set2")))
            .await
            .unwrap()
            .status,
        200
    );
    assert_eq!(seen.recv().await.unwrap(), ("/set2".into(), "s=1".into()));
    second
        .execute(request(format!("{base}/check")))
        .await
        .unwrap();
    assert_eq!(seen.recv().await.unwrap(), ("/check".into(), "s=1".into()));

    // The request sent before the change completes.
    release.send(()).unwrap();
    let reply = in_flight.await.unwrap().unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, b"ok /slow");

    // Sending switched off: no cookie at all, from either client.
    let third = second
        .rebuild(Network {
            cookies: CookiePolicy {
                store: true,
                send: false,
            },
            ..Default::default()
        })
        .unwrap();
    third.execute(request(format!("{base}/off"))).await.unwrap();
    assert_eq!(seen.recv().await.unwrap(), ("/off".into(), String::new()));
    first.execute(request(format!("{base}/old"))).await.unwrap();
    assert_eq!(seen.recv().await.unwrap(), ("/old".into(), String::new()));
}

#[tokio::test]
async fn a_zero_timeout_waits_and_a_huge_one_does_not_overflow() {
    let (release, release_rx) = oneshot::channel();
    let (base, mut seen) = server(release_rx).await;
    let client = Client::with_network(Network::default()).unwrap();
    // Preferences > General "Request Timeout (ms)": 0 is no timeout.
    let url = format!("{base}/slow");
    let task = {
        let client = client.clone();
        tokio::spawn(async move {
            client
                .execute(Request {
                    url,
                    timeout: Duration::ZERO,
                    ..Default::default()
                })
                .await
        })
    };
    assert_eq!(seen.recv().await.unwrap().0, "/slow");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!task.is_finished());
    release.send(()).unwrap();
    assert_eq!(task.await.unwrap().unwrap().status, 200);
    // The largest timeout a stored value can give.
    let reply = client
        .execute(Request {
            url: format!("{base}/huge"),
            timeout: Duration::from_millis(u64::MAX),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(reply.status, 200);
}
