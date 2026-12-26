//! QA B11: the Cookies manager over the session jar (Bruno's
//! `bruno-requests/src/cookies` + `components/Cookies`).
use bruno_http::{parse_set_cookie, set_cookie_string, Client, CookieInput, Request};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

fn input(domain: &str, path: &str, name: &str, value: &str) -> CookieInput {
    CookieInput {
        domain: domain.into(),
        path: path.into(),
        name: name.into(),
        value: value.into(),
        ..Default::default()
    }
}

fn request(url: String) -> Request {
    Request {
        url,
        timeout: Duration::from_secs(10),
        ..Default::default()
    }
}

/// Replies with the Set-Cookie lines given for a path, reporting each
/// request's path and Cookie header.
async fn server(
    set: fn(&str) -> Vec<&'static str>,
) -> (u16, mpsc::UnboundedReceiver<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let tx = tx.clone();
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
                        cookie = line[line.len() - v.len()..].trim().to_owned();
                    }
                }
                let _ = tx.send((path.clone(), cookie));
                let headers: String = set(&path)
                    .iter()
                    .map(|h| format!("Set-Cookie: {h}\r\n"))
                    .collect();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\n{headers}Content-Length: 2\r\nConnection: close\r\n\r\nok"
                );
                let stream = reader.get_mut();
                stream.write_all(reply.as_bytes()).await.unwrap();
                let _ = stream.shutdown().await;
            });
        }
    });
    (port, rx)
}

fn sets(path: &str) -> Vec<&'static str> {
    match path {
        "/login" => vec![
            "sid=abc; Path=/; HttpOnly; SameSite=Strict",
            "pref=dark; Path=/app; Max-Age=3600",
            "tok=s; Secure; Path=/",
        ],
        "/logout" => vec!["sid=; Path=/; Max-Age=0"],
        _ => vec![],
    }
}

#[tokio::test]
async fn response_cookies_show_up_with_their_attributes() {
    let (port, mut seen) = server(sets).await;
    let client = Client::new();
    let base = format!("http://127.0.0.1:{port}");
    client
        .execute(request(format!("{base}/login")))
        .await
        .unwrap();
    seen.recv().await.unwrap();
    let list = client.cookies();
    let sid = list.iter().find(|c| c.name == "sid").expect("sid stored");
    assert_eq!(sid.domain, "127.0.0.1");
    assert!(sid.host_only && sid.http_only && !sid.secure);
    assert_eq!(sid.same_site, "Strict");
    assert_eq!(sid.expires, None);
    let pref = list.iter().find(|c| c.name == "pref").expect("pref stored");
    assert_eq!(pref.path, "/app");
    let left = pref
        .expires
        .unwrap()
        .duration_since(SystemTime::now())
        .unwrap()
        .as_secs();
    assert!((3590..=3600).contains(&left), "{left}");
    // 127.0.0.1 is a potentially trustworthy origin, so (as in JS's
    // getCookiesForUrl) the Secure cookie goes to it over http too.
    // Paths: the /app cookie goes only under /app.
    client
        .execute(request(format!("{base}/other")))
        .await
        .unwrap();
    let (_, cookie) = seen.recv().await.unwrap();
    let mut sent: Vec<&str> = cookie.split("; ").collect();
    sent.sort_unstable();
    assert_eq!(sent, ["sid=abc", "tok=s"]);
    client
        .execute(request(format!("{base}/app/x")))
        .await
        .unwrap();
    let (_, cookie) = seen.recv().await.unwrap();
    let mut sent: Vec<&str> = cookie.split("; ").collect();
    sent.sort_unstable();
    assert_eq!(sent, ["pref=dark", "sid=abc", "tok=s"]);
    // A Max-Age=0 response removes the cookie from the manager.
    client
        .execute(request(format!("{base}/logout")))
        .await
        .unwrap();
    seen.recv().await.unwrap();
    assert!(client.cookies().iter().all(|c| c.name != "sid"));
}

#[tokio::test]
async fn cookies_added_in_the_manager_go_out_by_path_and_scheme() {
    let (port, mut seen) = server(sets).await;
    let client = Client::new();
    let base = format!("http://127.0.0.1:{port}");
    client
        .put_cookie(&input("127.0.0.1", "/api", "a", "1"))
        .unwrap();
    client
        .put_cookie(&CookieInput {
            secure: true,
            ..input("127.0.0.1", "/", "s", "2")
        })
        .unwrap();
    client
        .put_cookie(&input("127.0.0.1", "/", "b", "3"))
        .unwrap();
    client
        .execute(request(format!("{base}/api/v1")))
        .await
        .unwrap();
    let (_, cookie) = seen.recv().await.unwrap();
    let mut sent: Vec<&str> = cookie.split("; ").collect();
    sent.sort_unstable();
    // Loopback is trustworthy, so Secure goes too; /api matches /api/v1.
    assert_eq!(sent, ["a=1", "b=3", "s=2"]);
    client
        .execute(request(format!("{base}/apix")))
        .await
        .unwrap();
    let (_, cookie) = seen.recv().await.unwrap();
    let mut sent: Vec<&str> = cookie.split("; ").collect();
    sent.sort_unstable();
    assert_eq!(sent, ["b=3", "s=2"], "/api must not match /apix");
    // Deleted and cleared cookies stop going out.
    assert!(client.remove_cookie("127.0.0.1", "/", "b"));
    assert_eq!(client.clear_domain_cookies("127.0.0.1"), 2);
    assert!(client.cookies().is_empty());
    client
        .execute(request(format!("{base}/api/v1")))
        .await
        .unwrap();
    let (_, cookie) = seen.recv().await.unwrap();
    assert_eq!(cookie, "");
}

#[test]
fn domain_cookies_match_subdomains_host_only_do_not() {
    let client = Client::new();
    client
        .put_cookie(&input(".Example.COM", "/", "d", "1"))
        .unwrap();
    client
        .put_cookie(&CookieInput {
            host_only: true,
            ..input("host.test", "/", "h", "1")
        })
        .unwrap();
    let list = client.cookies();
    let d = list.iter().find(|c| c.name == "d").unwrap();
    assert_eq!(d.domain, "example.com");
    assert!(!d.host_only);
    let h = list.iter().find(|c| c.name == "h").unwrap();
    assert!(h.host_only);
    // Clearing a domain leaves the others.
    assert_eq!(client.clear_domain_cookies("example.com"), 1);
    assert_eq!(client.cookies().len(), 1);
    assert_eq!(client.clear_domain_cookies("nothing.test"), 0);
    client.clear_cookies();
    assert!(client.cookies().is_empty());
}

#[test]
fn editing_can_turn_secure_off_and_change_expiry() {
    let client = Client::new();
    let later = SystemTime::now() + Duration::from_secs(7200);
    client
        .put_cookie(&CookieInput {
            secure: true,
            http_only: true,
            expires: Some(later),
            ..input("example.com", "/", "k", "v")
        })
        .unwrap();
    client
        .put_cookie(&CookieInput {
            secure: false,
            http_only: false,
            expires: None,
            ..input("example.com", "/", "k", "v2")
        })
        .expect("JS updateCookie replaces a Secure cookie with a plain one");
    let list = client.cookies();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].value, "v2");
    assert!(!list[0].secure && !list[0].http_only);
    assert_eq!(list[0].expires, None);
}

#[test]
fn a_past_or_far_expiry_does_not_panic() {
    let client = Client::new();
    // Windows' clock ends in the year 30828, so take the farthest it holds.
    let far = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(8_000_000_000_000))
        .or_else(|| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(900_000_000_000)))
        .unwrap();
    client
        .put_cookie(&CookieInput {
            expires: Some(far),
            ..input("far.test", "/", "far", "1")
        })
        .unwrap();
    assert!(client.cookies()[0].expires.is_some());
    let _ = client.put_cookie(&CookieInput {
        expires: Some(SystemTime::UNIX_EPOCH - Duration::from_secs(86_400 * 365)),
        ..input("past.test", "/", "old", "1")
    });
    assert!(client.cookies().iter().all(|c| c.name != "old"));
}

#[test]
fn odd_names_and_values_are_kept_as_typed() {
    // tough-cookie's putCookie stores whatever the form holds.
    let client = Client::new();
    for (name, value) in [("名前", "値"), ("sp ace", "v"), ("m", ""), ("j", "a b")] {
        client
            .put_cookie(&input("x.test", "/", name, value))
            .unwrap();
    }
    let mut got: Vec<(String, String)> = client
        .cookies()
        .into_iter()
        .map(|c| (c.name, c.value))
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("j".to_owned(), "a b".to_owned()),
            ("m".into(), "".into()),
            ("sp ace".into(), "v".into()),
            ("名前".into(), "値".into()),
        ]
    );
}

#[tokio::test]
async fn editing_keeps_same_site() {
    let (port, mut seen) = server(sets).await;
    let client = Client::new();
    client
        .execute(request(format!("http://127.0.0.1:{port}/login")))
        .await
        .unwrap();
    seen.recv().await.unwrap();
    let sid = client
        .cookies()
        .into_iter()
        .find(|c| c.name == "sid")
        .unwrap();
    client
        .put_cookie(&CookieInput {
            domain: sid.domain.clone(),
            path: sid.path.clone(),
            name: sid.name.clone(),
            value: "changed".into(),
            expires: sid.expires,
            secure: sid.secure,
            http_only: sid.http_only,
            host_only: sid.host_only,
        })
        .unwrap();
    let after = client
        .cookies()
        .into_iter()
        .find(|c| c.name == "sid")
        .unwrap();
    assert_eq!(after.value, "changed");
    assert_eq!(after.same_site, "Strict");
}

#[test]
fn idn_domain_is_listed_as_typed() {
    let client = Client::new();
    client
        .put_cookie(&input("例え.テスト", "/", "f", "1"))
        .unwrap();
    assert_eq!(client.cookies()[0].domain, "例え.テスト");
}

#[test]
fn raw_strings_parse_like_tough_cookie() {
    // Strict tough-cookie parse: no '=' or an empty key is no cookie.
    assert!(parse_set_cookie("garbage").is_none());
    assert!(parse_set_cookie("=v").is_none());
    let c = parse_set_cookie(" k = v ; Path=/p; Domain=.Ex.com; Secure; HttpOnly; Expires=garbage")
        .unwrap();
    assert_eq!((c.name.as_str(), c.value.as_str()), ("k", "v"));
    assert_eq!(c.path.as_deref(), Some("/p"));
    assert!(c.secure && c.http_only);
    assert_eq!(c.expires, None, "an unreadable Expires is ignored");
    // Empty value is a cookie.
    assert_eq!(parse_set_cookie("k=").unwrap().value, "");
    // A string made from the form reads back.
    let text = set_cookie_string(&input("example.com", "/", "a", "b"));
    assert_eq!(text, "a=b; Domain=example.com; Path=/");
    assert_eq!(
        parse_set_cookie(&text).unwrap().domain.as_deref(),
        Some("example.com")
    );
}
