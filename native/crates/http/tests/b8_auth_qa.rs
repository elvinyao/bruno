//! QA B8: challenge auth against awkward servers, and what each signer
//! does across redirects.

use base64::{engine::general_purpose::STANDARD, Engine};
use bruno_http::{Auth, AwsV4, Client, EdgeGrid, Request};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Clone, Debug)]
struct Seen {
    connection: usize,
    line: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

type Log = Arc<Mutex<Vec<Seen>>>;

/// A keep-alive HTTP/1.1 server. `answer` gets the request and the ones
/// before it on the same connection, and returns the reply and whether to
/// close the connection after it.
async fn server<F>(answer: F) -> (String, Log)
where
    F: Fn(&Seen, &[Seen]) -> (String, bool) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let log: Log = Arc::default();
    let answer = Arc::new(answer);
    let shared = log.clone();
    tokio::spawn(async move {
        let mut connection = 0;
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (log, answer) = (shared.clone(), answer.clone());
            let id = connection;
            connection += 1;
            tokio::spawn(async move {
                let mut reader = BufReader::new(stream);
                let mut earlier = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let mut headers = Vec::new();
                    let mut length = 0;
                    loop {
                        let mut field = String::new();
                        if reader.read_line(&mut field).await.unwrap_or(0) == 0 {
                            return;
                        }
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
                    if reader.read_exact(&mut body).await.is_err() {
                        return;
                    }
                    let seen = Seen {
                        connection: id,
                        line: line.trim().to_owned(),
                        headers,
                        body,
                    };
                    let (reply, close) = answer(&seen, &earlier);
                    log.lock().unwrap().push(seen.clone());
                    earlier.push(seen);
                    if reader.get_mut().write_all(reply.as_bytes()).await.is_err() {
                        return;
                    }
                    if close {
                        let _ = reader.get_mut().shutdown().await;
                        return;
                    }
                }
            });
        }
    });
    (base, log)
}

fn reply(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn request(url: String, auth: Auth) -> Request {
    Request {
        url,
        auth,
        timeout: Duration::from_secs(10),
        ..Request::default()
    }
}

fn seen(log: &Log) -> Vec<Seen> {
    log.lock().unwrap().clone()
}

// ------------------------------------------------------------------ NTLM

fn type2() -> String {
    let flags: u32 = 0x0080_0000 | 0x0008_0000 | 0x0000_0001;
    let target: Vec<u8> = "DOM".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut buf = b"NTLMSSP\0".to_vec();
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
    buf.extend_from_slice(&48u32.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    buf.extend_from_slice(&[0; 8]);
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(48 + target.len() as u32).to_le_bytes());
    buf.extend_from_slice(&target);
    STANDARD.encode(buf)
}

fn message_type(seen: &Seen) -> Option<u8> {
    let auth = seen.header("authorization")?;
    let bytes = STANDARD.decode(auth.strip_prefix("NTLM ")?).ok()?;
    bytes.get(8).copied()
}

fn ntlm(username: &str, password: &str) -> Auth {
    Auth::Ntlm {
        username: username.into(),
        password: password.into(),
        domain: "CORP".into(),
    }
}

/// The plain request's 401 closes its connection: the handshake runs on
/// the next one and still succeeds.
#[tokio::test]
async fn ntlm_server_closes_after_the_first_401() {
    let (base, log) = server(|seen, earlier| match message_type(seen) {
        None => (
            reply(
                "401 Unauthorized",
                "WWW-Authenticate: NTLM\r\nConnection: close\r\n",
                "",
            ),
            true,
        ),
        Some(1) => (
            reply(
                "401 Unauthorized",
                &format!("WWW-Authenticate: NTLM {}\r\n", type2()),
                "",
            ),
            false,
        ),
        Some(3) if earlier.iter().any(|e| message_type(e) == Some(1)) => {
            (reply("200 OK", "", "in"), false)
        }
        _ => (reply("401 Unauthorized", "", ""), false),
    })
    .await;
    let response = Client::new()
        .execute(request(format!("{base}/s"), ntlm("bob", "pw")))
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    let seen = seen(&log);
    assert_eq!(seen.len(), 3);
    assert_ne!(seen[0].connection, seen[1].connection);
    assert_eq!(seen[1].connection, seen[2].connection);
}

/// The server drops the connection after its Type 2: the Type 3 lands on
/// a new connection, the server refuses it, and that 401 is the response
/// (no loop, no hang).
#[tokio::test]
async fn ntlm_server_closes_after_the_challenge() {
    let (base, log) = server(|seen, earlier| match message_type(seen) {
        None => (
            reply("401 Unauthorized", "WWW-Authenticate: NTLM\r\n", ""),
            false,
        ),
        Some(1) => (
            reply(
                "401 Unauthorized",
                &format!(
                    "WWW-Authenticate: NTLM {}\r\nConnection: close\r\n",
                    type2()
                ),
                "",
            ),
            true,
        ),
        Some(3) if earlier.iter().any(|e| message_type(e) == Some(1)) => {
            (reply("200 OK", "", "in"), false)
        }
        _ => (
            reply("401 Unauthorized", "WWW-Authenticate: NTLM\r\n", "lost"),
            false,
        ),
    })
    .await;
    let response = tokio::time::timeout(
        Duration::from_secs(15),
        Client::new().execute(request(format!("{base}/s"), ntlm("bob", "pw"))),
    )
    .await
    .expect("no hang")
    .unwrap();
    assert_eq!(response.status, 401);
    assert_eq!(response.body, b"lost");
    assert_eq!(seen(&log).len(), 3);
}

/// Wrong credentials: the server's 401 after the Type 3 is the response.
#[tokio::test]
async fn ntlm_wrong_credentials_end_on_the_401() {
    let (base, log) = server(|seen, _| match message_type(seen) {
        Some(1) => (
            reply(
                "401 Unauthorized",
                &format!("WWW-Authenticate: NTLM {}\r\n", type2()),
                "",
            ),
            false,
        ),
        _ => (
            reply("401 Unauthorized", "WWW-Authenticate: NTLM\r\n", "denied"),
            false,
        ),
    })
    .await;
    let response = Client::new()
        .execute(request(format!("{base}/s"), ntlm("bob", "wrong")))
        .await
        .unwrap();
    assert_eq!(response.status, 401);
    assert_eq!(response.body, b"denied");
    let seen = seen(&log);
    assert_eq!(
        seen.iter().map(message_type).collect::<Vec<_>>(),
        [None, Some(1), Some(3)]
    );
}

/// Every hop of the handshake carries the POST body (axios-ntlm resends
/// the whole request).
#[tokio::test]
async fn ntlm_post_body_is_sent_on_every_hop() {
    let (base, log) = server(|seen, _| match message_type(seen) {
        None => (
            reply("401 Unauthorized", "WWW-Authenticate: NTLM\r\n", ""),
            false,
        ),
        Some(1) => (
            reply(
                "401 Unauthorized",
                &format!("WWW-Authenticate: NTLM {}\r\n", type2()),
                "",
            ),
            false,
        ),
        _ => (reply("200 OK", "", "ok"), false),
    })
    .await;
    let mut req = request(format!("{base}/s"), ntlm("Jürgen", "pässwörd"));
    req.method = "POST".into();
    req.body = "{\"a\":\"ü\"}".into();
    let response = Client::new().execute(req).await.unwrap();
    assert_eq!(response.status, 200);
    let seen = seen(&log);
    assert_eq!(seen.len(), 3);
    for hop in &seen {
        assert!(hop.line.starts_with("POST /s "));
        assert_eq!(hop.body, "{\"a\":\"ü\"}".as_bytes());
    }
    // The Type 3 user name is UTF-16LE (Unicode was negotiated).
    let t3 = STANDARD
        .decode(
            seen[2]
                .header("authorization")
                .unwrap()
                .strip_prefix("NTLM ")
                .unwrap(),
        )
        .unwrap();
    let len = u16::from_le_bytes([t3[36], t3[37]]) as usize;
    let at = u32::from_le_bytes(t3[40..44].try_into().unwrap()) as usize;
    let want: Vec<u8> = "Jürgen".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(&t3[at..at + len], want.as_slice());
}

// ---------------------------------------------------------------- Digest

fn digest_challenge(extra: &str) -> String {
    format!("WWW-Authenticate: Digest realm=\"r\", nonce=\"n\", qop=\"auth\"{extra}\r\n")
}

/// A stale nonce on the answer is not retried (JS's _retry flag).
#[tokio::test]
async fn digest_stale_answer_is_kept() {
    let (base, log) = server(|seen, _| match seen.header("authorization") {
        None => (reply("401 Unauthorized", &digest_challenge(""), ""), false),
        Some(_) => (
            reply(
                "401 Unauthorized",
                &digest_challenge(", stale=true"),
                "stale",
            ),
            false,
        ),
    })
    .await;
    let response = Client::new()
        .execute(request(
            format!("{base}/d"),
            Auth::Digest {
                username: "u".into(),
                password: "p".into(),
            },
        ))
        .await
        .unwrap();
    assert_eq!(response.status, 401);
    assert_eq!(response.body, b"stale");
    assert_eq!(seen(&log).len(), 2);
}

/// A 401 with a 2 MiB body is drained only partly; the retry still goes
/// out (on a new connection) and succeeds.
#[tokio::test]
async fn digest_after_a_large_401_body() {
    let big = "x".repeat(2 * 1024 * 1024);
    let (base, log) = server(move |seen, _| match seen.header("authorization") {
        None => (
            reply("401 Unauthorized", &digest_challenge(""), &big),
            false,
        ),
        Some(_) => (reply("200 OK", "", "ok"), false),
    })
    .await;
    let response = Client::new()
        .execute(request(
            format!("{base}/d"),
            Auth::Digest {
                username: "u".into(),
                password: "p".into(),
            },
        ))
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(seen(&log).len(), 2);
}

/// An oversized challenge header neither panics nor hangs.
#[tokio::test]
async fn digest_huge_challenge_header() {
    let nonce = "n".repeat(60_000);
    let (base, _log) = server(move |seen, _| match seen.header("authorization") {
        None => (
            reply(
                "401 Unauthorized",
                &format!("WWW-Authenticate: Digest realm=\"r\", nonce=\"{nonce}\"\r\n"),
                "",
            ),
            false,
        ),
        Some(a) if a.len() > 60_000 => (reply("200 OK", "", "ok"), false),
        Some(_) => (reply("400 Bad Request", "", ""), false),
    })
    .await;
    let result = tokio::time::timeout(
        Duration::from_secs(15),
        Client::new().execute(request(
            format!("{base}/d"),
            Auth::Digest {
                username: "u".into(),
                password: "p".into(),
            },
        )),
    )
    .await
    .expect("no hang");
    if let Ok(response) = result {
        assert!(
            matches!(response.status, 200 | 401 | 431),
            "{}",
            response.status
        );
    }
}

/// After the Digest answer, a cross-origin redirect does not carry the
/// Authorization unless "Forward Authorization" is on (as JS).
#[tokio::test]
async fn digest_authorization_and_cross_origin_redirects() {
    let (other, other_log) = server(|_, _| (reply("200 OK", "", "other"), false)).await;
    for forward in [false, true] {
        let target = other.clone();
        let (base, _log) = server(move |seen, _| match seen.header("authorization") {
            None => (reply("401 Unauthorized", &digest_challenge(""), ""), false),
            Some(_) => (
                reply("302 Found", &format!("Location: {target}/landing\r\n"), ""),
                false,
            ),
        })
        .await;
        let mut req = request(
            format!("{base}/d"),
            Auth::Digest {
                username: "u".into(),
                password: "p".into(),
            },
        );
        req.forward_authorization = forward;
        let response = Client::new().execute(req).await.unwrap();
        assert_eq!(response.status, 200);
        let landing = seen(&other_log).last().cloned().unwrap();
        assert_eq!(
            landing
                .header("authorization")
                .is_some_and(|a| a.starts_with("Digest ")),
            forward,
            "forward={forward}"
        );
    }
}

// --------------------------------------------------- Signers and redirects

fn aws() -> Auth {
    Auth::AwsV4(AwsV4 {
        access_key_id: "AKID".into(),
        secret_access_key: "SECRET".into(),
        session_token: "TOKEN".into(),
        service: "execute-api".into(),
        region: "eu-west-1".into(),
        profile_name: String::new(),
    })
}

fn edgegrid() -> Auth {
    Auth::EdgeGrid(EdgeGrid {
        access_token: "at".into(),
        client_token: "ct".into(),
        client_secret: "cs".into(),
        ..EdgeGrid::default()
    })
}

/// Same-origin redirects are signed again for the new path.
#[tokio::test]
async fn signers_resign_same_origin_redirects() {
    let (base, log) = server(|seen, _| {
        if seen.line.starts_with("GET /a ") {
            (reply("302 Found", "Location: /b?x=1\r\n", ""), false)
        } else {
            (reply("200 OK", "", "b"), false)
        }
    })
    .await;
    for auth in [aws(), edgegrid()] {
        let before = seen(&log).len();
        let response = Client::new()
            .execute(request(format!("{base}/a"), auth))
            .await
            .unwrap();
        assert_eq!(response.status, 200);
        let hops = &seen(&log)[before..];
        assert_eq!(hops.len(), 2);
        let (a, b) = (
            hops[0].header("authorization").unwrap(),
            hops[1].header("authorization").unwrap(),
        );
        assert_ne!(a, b, "a fresh signature for /b");
        assert_eq!(
            hops[0].header("authorization").unwrap().split(' ').next(),
            hops[1].header("authorization").unwrap().split(' ').next()
        );
    }
    let aws_hops = &seen(&log)[..2];
    assert_eq!(aws_hops[1].header("x-amz-security-token"), Some("TOKEN"));
    assert!(aws_hops[1].header("x-amz-date").is_some());
}

/// Cross-origin redirects are never signed again (D9): no Authorization,
/// X-Amz-* or X-WSSE reaches the other origin, whatever "Forward
/// Authorization" says. (JS's EdgeGrid interceptor does re-sign there;
/// AWS and the stripping of X-Amz-* match JS.)
#[tokio::test]
async fn signers_do_not_follow_cross_origin_redirects() {
    let (other, other_log) = server(|_, _| (reply("200 OK", "", "other"), false)).await;
    let target = other.clone();
    let (base, log) = server(move |_, _| {
        (
            reply(
                "307 Temporary Redirect",
                &format!("Location: {target}/x\r\n"),
                "",
            ),
            false,
        )
    })
    .await;
    let wsse = Auth::Wsse {
        username: "u".into(),
        password: "p".into(),
    };
    for auth in [aws(), edgegrid(), wsse] {
        for forward in [false, true] {
            let mut req = request(format!("{base}/a"), auth.clone());
            req.method = "POST".into();
            req.body = "body".into();
            req.forward_authorization = forward;
            let response = Client::new().execute(req).await.unwrap();
            assert_eq!(response.status, 200);
            let first = seen(&log).last().cloned().unwrap();
            assert!(first.header("authorization").is_some() || first.header("x-wsse").is_some());
            let landing = seen(&other_log).last().cloned().unwrap();
            assert_eq!(landing.body, b"body", "307 keeps the body");
            assert!(landing.header("authorization").is_none(), "{landing:?}");
            assert!(landing.header("x-wsse").is_none());
            assert!(
                !landing.headers.iter().any(|(k, _)| k.starts_with("x-amz-")),
                "{landing:?}"
            );
        }
    }
}

/// A user header named like a signer header survives a same-origin
/// redirect untouched and is overridden on the wire by the signer.
#[tokio::test]
async fn wsse_overrides_a_user_header_on_every_hop() {
    let (base, log) = server(|seen, _| {
        if seen.line.starts_with("GET /a ") {
            (reply("302 Found", "Location: /b\r\n", ""), false)
        } else {
            (reply("200 OK", "", ""), false)
        }
    })
    .await;
    let mut req = request(
        format!("{base}/a"),
        Auth::Wsse {
            username: "{{u}}".into(),
            password: "{{p}}".into(),
        },
    );
    req.vars.insert("u".into(), "bob".into());
    req.vars.insert("p".into(), "pw".into());
    req.headers.push(("x-wsse".into(), "mine".into()));
    Client::new().execute(req).await.unwrap();
    for hop in seen(&log) {
        let values: Vec<_> = hop.headers.iter().filter(|(k, _)| k == "x-wsse").collect();
        assert_eq!(values.len(), 1, "{hop:?}");
        assert!(values[0].1.starts_with("UsernameToken Username=\"bob\""));
    }
}
