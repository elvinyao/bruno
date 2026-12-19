//! B8: Digest and NTLM handshakes, WSSE, AWS Sig v4 and EdgeGrid on the wire.

use base64::{engine::general_purpose::STANDARD, Engine};
use bruno_http::{Auth, AwsV4, Client, EdgeGrid, Error, Request};
use md5::{Digest, Md5};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Clone, Debug)]
struct Seen {
    connection: usize,
    line: String,
    headers: Vec<(String, String)>,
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

/// A keep-alive HTTP/1.1 server: `answer` gets each request and the
/// requests seen before it on the same connection.
async fn server<F>(answer: F) -> (String, Log)
where
    F: Fn(&Seen, &[Seen]) -> String + Send + Sync + 'static,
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
                    let seen = Seen {
                        connection: id,
                        line: line.trim().to_owned(),
                        headers,
                    };
                    let reply = answer(&seen, &earlier);
                    log.lock().unwrap().push(seen.clone());
                    earlier.push(seen);
                    reader.get_mut().write_all(reply.as_bytes()).await.unwrap();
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

fn md5_hex(text: &str) -> String {
    Md5::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn param<'a>(header: &'a str, name: &str) -> &'a str {
    let at = header.find(&format!(" {name}=")).unwrap() + name.len() + 2;
    let rest = &header[at..];
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    &rest[..rest.find(['"', ',']).unwrap_or(rest.len())]
}

fn request(url: String, auth: Auth) -> Request {
    Request {
        url,
        auth,
        timeout: Duration::from_secs(10),
        ..Request::default()
    }
}

#[tokio::test]
async fn digest_answers_the_challenge_once() {
    let (base, log) = server(|seen, _| {
        let Some(auth) = seen
            .header("authorization")
            .filter(|a| a.starts_with("Digest "))
        else {
            return reply(
                "401 Unauthorized",
                "WWW-Authenticate: Digest realm=\"bruno\", qop=\"auth,auth-int\", nonce=\"n0nce\", opaque=\"op\"\r\n",
                "",
            );
        };
        let ha1 = md5_hex("alice:bruno:secret");
        let ha2 = md5_hex("GET:/files/a?x=1");
        let expected = md5_hex(&format!(
            "{ha1}:n0nce:{}:{}:auth:{ha2}",
            param(auth, "nc"),
            param(auth, "cnonce")
        ));
        if param(auth, "response") == expected && param(auth, "opaque") == "op" {
            reply("200 OK", "", "granted")
        } else {
            reply("401 Unauthorized", "", "bad")
        }
    })
    .await;
    let client = Client::new();
    let auth = Auth::Digest {
        username: "{{user}}".into(),
        password: "secret".into(),
    };
    let mut req = request(format!("{base}/files/a?x=1"), auth.clone());
    req.vars.insert("user".into(), "alice".into());
    let response = client.execute(req).await.unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"granted");
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].header("authorization").is_none());
    assert!(seen[1].header("authorization").unwrap().starts_with(
        "Digest username=\"alice\", realm=\"bruno\", nonce=\"n0nce\", uri=\"/files/a?x=1\""
    ));

    // A wrong password gets one retry, then the 401 is the response.
    let wrong = Auth::Digest {
        username: "alice".into(),
        password: "nope".into(),
    };
    let response = client
        .execute(request(format!("{base}/files/a?x=1"), wrong))
        .await
        .unwrap();
    assert_eq!(response.status, 401);
    assert_eq!(log.lock().unwrap().len(), 4);

    // Like Bruno, an Authorization header already on the request wins.
    let mut own = request(format!("{base}/files/a?x=1"), auth);
    own.vars.insert("user".into(), "alice".into());
    own.headers
        .push(("Authorization".into(), "Bearer mine".into()));
    let response = client.execute(own).await.unwrap();
    assert_eq!(response.status, 401);
    assert_eq!(log.lock().unwrap().len(), 5);

    // Blank credentials do not answer at all.
    let blank = Auth::Digest {
        username: " ".into(),
        password: "x".into(),
    };
    let response = client
        .execute(request(format!("{base}/files/a?x=1"), blank))
        .await
        .unwrap();
    assert_eq!(response.status, 401);
    assert_eq!(log.lock().unwrap().len(), 6);
}

fn type2() -> String {
    // NTLM2 key + target info + Unicode; target "DOM", one AV pair.
    let flags: u32 = 0x0080_0000 | 0x0008_0000 | 0x0000_0001;
    let target: Vec<u8> = "DOM".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let info = [2u8, 0, 6, 0, b'D', 0, b'O', 0, b'M', 0, 0, 0, 0, 0];
    let mut buf = b"NTLMSSP\0".to_vec();
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
    buf.extend_from_slice(&48u32.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    buf.extend_from_slice(&[0; 8]);
    buf.extend_from_slice(&(info.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(info.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(48 + target.len() as u32).to_le_bytes());
    buf.extend_from_slice(&target);
    buf.extend_from_slice(&info);
    STANDARD.encode(buf)
}

fn ntlm_message(header: &str) -> Vec<u8> {
    STANDARD
        .decode(header.strip_prefix("NTLM ").unwrap())
        .unwrap()
}

fn security_buffer(message: &[u8], at: usize) -> &[u8] {
    let len = u16::from_le_bytes([message[at], message[at + 1]]) as usize;
    let offset = u32::from_le_bytes(message[at + 4..at + 8].try_into().unwrap()) as usize;
    &message[offset..offset + len]
}

/// The NTLM server: a 401 asking for NTLM, the Type 2 challenge for a
/// Type 1 message, and 200 for a Type 3 sent on the same connection.
fn ntlm_server(seen: &Seen, earlier: &[Seen]) -> String {
    let keep = "Connection: keep-alive\r\n";
    match seen.header("authorization") {
        None => reply(
            "401 Unauthorized",
            &format!("{keep}WWW-Authenticate: Negotiate\r\nWWW-Authenticate: NTLM\r\n"),
            "login",
        ),
        Some(auth) => {
            let message = ntlm_message(auth);
            match message[8] {
                1 => reply(
                    "401 Unauthorized",
                    &format!("{keep}WWW-Authenticate: NTLM {}\r\n", type2()),
                    "",
                ),
                3 if earlier.iter().any(|e| {
                    e.header("authorization")
                        .is_some_and(|a| ntlm_message(a)[8] == 1)
                }) =>
                {
                    let user = security_buffer(&message, 36);
                    let domain = security_buffer(&message, 28);
                    let utf16 = |s: &str| -> Vec<u8> {
                        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
                    };
                    let ok = user == utf16("bob").as_slice()
                        && domain == utf16("CORP").as_slice()
                        && security_buffer(&message, 20).len() == 16 + 28 + 14 + 4
                        && security_buffer(&message, 12).len() == 24;
                    if ok {
                        reply("200 OK", keep, "welcome")
                    } else {
                        reply("400 Bad Request", keep, "bad type 3")
                    }
                }
                _ => reply("401 Unauthorized", keep, "out of order"),
            }
        }
    }
}

#[tokio::test]
async fn ntlm_handshake_on_one_connection() {
    let (base, log) = server(ntlm_server).await;
    let client = Client::new();
    let auth = Auth::Ntlm {
        username: "bob".into(),
        password: "{{pw}}".into(),
        domain: "CORP".into(),
    };
    let mut req = request(format!("{base}/secure"), auth);
    req.vars.insert("pw".into(), "hunter2".into());
    let response = client.execute(req).await.unwrap();
    assert_eq!(String::from_utf8_lossy(&response.body), "welcome");
    assert_eq!(response.status, 200);
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    assert!(seen.iter().all(|s| s.connection == seen[0].connection));
    assert!(seen.iter().all(|s| s.line.ends_with("HTTP/1.1")));
    let type1 = ntlm_message(seen[1].header("authorization").unwrap());
    assert_eq!(&type1[..8], b"NTLMSSP\0");
    assert_eq!(security_buffer(&type1, 16), b"CORP");
}

#[tokio::test]
async fn ntlm_without_a_challenge_is_a_plain_request() {
    let (base, log) = server(|_, _| reply("200 OK", "", "open")).await;
    let auth = Auth::Ntlm {
        username: "bob".into(),
        password: "pw".into(),
        domain: String::new(),
    };
    let response = Client::new()
        .execute(request(format!("{base}/"), auth))
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn ntlm_negotiates_again_after_a_same_origin_redirect() {
    let (base, log) = server(|seen, earlier| {
        if seen.line.starts_with("GET /old ") {
            if seen.header("authorization").is_some()
                && ntlm_message(seen.header("authorization").unwrap())[8] == 3
            {
                return reply(
                    "302 Found",
                    "Connection: keep-alive\r\nLocation: /new\r\n",
                    "",
                );
            }
            return ntlm_server(seen, earlier);
        }
        let fresh: Vec<Seen> = earlier
            .iter()
            .filter(|e| e.line.starts_with("GET /new "))
            .cloned()
            .collect();
        ntlm_server(seen, &fresh)
    })
    .await;
    let auth = Auth::Ntlm {
        username: "bob".into(),
        password: "pw".into(),
        domain: "CORP".into(),
    };
    let response = Client::new()
        .execute(request(format!("{base}/old"), auth))
        .await
        .unwrap();
    assert_eq!(response.status, 200);
    let seen = log.lock().unwrap().clone();
    let lines: Vec<&str> = seen.iter().map(|s| s.line.as_str()).collect();
    assert_eq!(lines.len(), 6, "{lines:?}");
    // The redirect drops the finished Type 3 and starts over.
    assert!(seen[3].header("authorization").is_none());
}

#[tokio::test]
async fn wsse_aws_and_edgegrid_headers_reach_the_server() {
    let (base, log) = server(|_, _| reply("200 OK", "", "ok")).await;
    let client = Client::new();
    let wsse = Auth::Wsse {
        username: "{{u}}".into(),
        password: "p".into(),
    };
    let mut req = request(format!("{base}/w"), wsse);
    req.vars.insert("u".into(), "bob".into());
    req.headers.push(("X-WSSE".into(), "old".into()));
    client.execute(req).await.unwrap();

    let aws = Auth::AwsV4(AwsV4 {
        access_key_id: "AKID".into(),
        secret_access_key: "SECRET".into(),
        session_token: "TOKEN".into(),
        service: "execute-api".into(),
        region: "eu-west-1".into(),
        profile_name: String::new(),
    });
    let mut req = request(format!("{base}/a?b=1"), aws);
    req.method = "POST".into();
    req.body = "{\"a\":1}".into();
    req.headers
        .push(("Content-Type".into(), "application/json".into()));
    client.execute(req).await.unwrap();

    let unusable = Auth::AwsV4(AwsV4::default());
    client
        .execute(request(format!("{base}/plain"), unusable))
        .await
        .unwrap();

    let edge = Auth::EdgeGrid(EdgeGrid {
        access_token: "at".into(),
        client_token: "ct".into(),
        client_secret: "{{secret}}".into(),
        headers_to_sign: "X-Sign".into(),
        ..EdgeGrid::default()
    });
    let mut req = request(format!("{base}/e"), edge);
    req.vars.insert("secret".into(), "cs".into());
    client.execute(req).await.unwrap();

    let seen = log.lock().unwrap().clone();
    let wsse = seen[0].header("x-wsse").unwrap();
    assert!(
        wsse.starts_with("UsernameToken Username=\"bob\", PasswordDigest=\""),
        "{wsse}"
    );
    assert_eq!(
        seen[0].headers.iter().filter(|h| h.0 == "x-wsse").count(),
        1
    );

    let aws = seen[1].header("authorization").unwrap();
    assert!(aws.starts_with("AWS4-HMAC-SHA256 Credential=AKID/"));
    assert!(aws.contains("/eu-west-1/execute-api/aws4_request, SignedHeaders=content-length;content-type;host;x-amz-date;x-amz-security-token, Signature="));
    assert_eq!(seen[1].header("x-amz-security-token"), Some("TOKEN"));
    assert_eq!(seen[1].header("x-amz-date").map(str::len), Some(16));

    assert!(seen[2].header("authorization").is_none());

    let edge = seen[3].header("authorization").unwrap();
    assert!(edge.starts_with("EG1-HMAC-SHA256 client_token=ct;access_token=at;timestamp="));
    assert!(edge.contains("+0000;nonce="));

    let missing = Auth::EdgeGrid(EdgeGrid::default());
    let error = client
        .execute(request(format!("{base}/e"), missing))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Auth("EdgeGrid: accessToken is required")
    ));
    let names = request(
        format!("{base}/"),
        Auth::Ntlm {
            username: "{{a}}".into(),
            password: "{{b}}".into(),
            domain: "{{c}}".into(),
        },
    )
    .unresolved_variables();
    assert_eq!(names, ["a", "b", "c"]);
}

// ------------------------------------------------- B8 review regressions

fn digest_auth() -> Auth {
    Auth::Digest {
        username: "alice".into(),
        password: "secret".into(),
    }
}

const DIGEST_CHALLENGE: &str = "WWW-Authenticate: Digest realm=\"r\", nonce=\"n\"\r\n";

/// D9: a cross-origin redirect target's 401 is not answered with the
/// Digest credentials unless Authorization is forwarded.
#[tokio::test]
async fn digest_answers_a_cross_origin_401_only_when_forwarding() {
    for forward in [false, true] {
        let (other, other_log) = server(|seen, _| match seen.header("authorization") {
            Some(auth) if auth.starts_with("Digest ") => reply("200 OK", "", "in"),
            _ => reply("401 Unauthorized", DIGEST_CHALLENGE, ""),
        })
        .await;
        let target = format!("{other}/b");
        let (base, _) =
            server(move |_, _| reply("302 Found", &format!("Location: {target}\r\n"), "")).await;
        let mut req = request(format!("{base}/a"), digest_auth());
        req.forward_authorization = forward;
        let response = Client::new().execute(req).await.unwrap();
        let seen = other_log.lock().unwrap().clone();
        if forward {
            assert_eq!(response.status, 200);
            assert_eq!(seen.len(), 2);
            assert_eq!(param(seen[1].header("authorization").unwrap(), "uri"), "/b");
        } else {
            assert_eq!(response.status, 401);
            assert_eq!(seen.len(), 1);
            assert!(seen[0].header("authorization").is_none());
        }
    }
}

/// A same-origin redirect drops the answer signed for the old URI and
/// answers the new URL's challenge.
#[tokio::test]
async fn digest_answers_again_after_a_same_origin_redirect() {
    let (base, log) = server(|seen, _| {
        let path = seen.line.split(' ').nth(1).unwrap().to_owned();
        match seen.header("authorization") {
            None => reply("401 Unauthorized", DIGEST_CHALLENGE, ""),
            Some(auth) if param(auth, "uri") != path => reply("400 Bad Request", "", "stale"),
            Some(_) if path == "/old" => reply("302 Found", "Location: /new\r\n", ""),
            Some(_) => reply("200 OK", "", "new"),
        }
    })
    .await;
    let response = Client::new()
        .execute(request(format!("{base}/old"), digest_auth()))
        .await
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&response.body), "new");
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.len(), 4);
    assert!(seen[2].header("authorization").is_none());
}

/// D9: a cross-origin redirect before any challenge does not start an
/// NTLM handshake on the new origin unless Authorization is forwarded.
#[tokio::test]
async fn ntlm_does_not_negotiate_with_a_cross_origin_target_without_forwarding() {
    for forward in [false, true] {
        let (other, other_log) = server(ntlm_server).await;
        let target = format!("{other}/b");
        let (base, _) =
            server(move |_, _| reply("302 Found", &format!("Location: {target}\r\n"), "")).await;
        let auth = Auth::Ntlm {
            username: "bob".into(),
            password: "pw".into(),
            domain: "CORP".into(),
        };
        let mut req = request(format!("{base}/a"), auth);
        req.forward_authorization = forward;
        let response = Client::new().execute(req).await.unwrap();
        let count = other_log.lock().unwrap().len();
        if forward {
            assert_eq!((response.status, count), (200, 3));
        } else {
            assert_eq!((response.status, count), (401, 1));
        }
    }
}

/// The Timeline and network log show the NTLM messages as
/// `NTLM <redacted>`; the Type 1 and Type 3 never appear.
#[tokio::test]
async fn ntlm_messages_are_redacted_in_the_trace() {
    let (base, _) = server(ntlm_server).await;
    let auth = Auth::Ntlm {
        username: "bob".into(),
        password: "pw".into(),
        domain: "CORP".into(),
    };
    let trace = bruno_http::Trace::new();
    let mut req = request(format!("{base}/secure"), auth);
    req.trace = Some(trace.clone());
    let response = Client::new().execute(req).await.unwrap();
    assert_eq!(response.status, 200);
    let data = trace.snapshot();
    let lines: Vec<&str> = data
        .log
        .iter()
        .filter(|l| l.kind == bruno_http::LogKind::RequestHeader)
        .map(|l| l.message.as_str())
        .filter(|m| m.starts_with("authorization"))
        .collect();
    assert_eq!(
        lines,
        [
            "authorization: NTLM <redacted>",
            "authorization: NTLM <redacted>"
        ]
    );
    // Only the server's own Type 2 challenge is logged in full.
    assert!(data
        .log
        .iter()
        .filter(|l| l.kind != bruno_http::LogKind::ResponseHeader)
        .all(|l| !l.message.contains("TlRMTVNT")));
    let sent = data.sent.unwrap();
    assert!(sent
        .headers
        .contains(&("authorization".into(), "NTLM <redacted>".into())));
}

/// A user's own Authorization header is logged as it is with NTLM auth
/// that never negotiates.
#[tokio::test]
async fn own_authorization_header_is_not_redacted() {
    let (base, _) = server(|_, _| reply("200 OK", "", "ok")).await;
    let auth = Auth::Ntlm {
        username: "bob".into(),
        password: "pw".into(),
        domain: String::new(),
    };
    let trace = bruno_http::Trace::new();
    let mut req = request(format!("{base}/"), auth);
    req.headers
        .push(("Authorization".into(), "Bearer t".into()));
    req.trace = Some(trace.clone());
    Client::new().execute(req).await.unwrap();
    assert!(trace
        .snapshot()
        .log
        .iter()
        .any(|l| l.message == "authorization: Bearer t"));
}
