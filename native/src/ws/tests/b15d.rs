//! B15d: OAuth 2.0 on WebSocket requests (Bruno's WSAuthMode `OAuth 2.0`).
use super::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

async fn token_server(listener: &TcpListener, body: &str) -> Result<()> {
    let (socket, _) = listener.accept().await?;
    let mut reader = BufReader::new(socket);
    let mut len = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse()?;
        }
    }
    let mut form = vec![0; len];
    reader.read_exact(&mut form).await?;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    reader.get_mut().write_all(response.as_bytes()).await?;
    Ok(())
}

fn set(req: &mut Request, name: &str, value: &str) {
    match req.auth.iter_mut().find(|f| f.name == name) {
        Some(f) => f.value = value.into(),
        None => req.auth.push(field(name, value)),
    }
}

fn get<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.auth
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.value.as_str())
}

#[test]
fn oauth2_is_a_supported_mode_with_bruno_defaults() {
    assert!(transport::supported_auth("oauth2"));
    let mut req = Request::default();
    req.select_auth("oauth2");
    assert_eq!(get(&req, "grant_type"), Some("client_credentials"));
    assert_eq!(get(&req, "token_header_prefix"), Some("Bearer"));
}

#[test]
fn oauth2_round_trips_in_bru_and_yaml() -> Result<()> {
    let dir = tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("live.{ext}"));
        let mut doc = Document::default();
        doc.request.name = "Live".into();
        doc.request.url = "ws://localhost:1/".into();
        doc.request.select_auth("bearer");
        doc.request.auth[0].value = "t".into();
        doc.save(&path)?;
        let mut doc = Document::open(&path)?;
        doc.request.select_auth("oauth2");
        set(
            &mut doc.request,
            "access_token_url",
            "https://id.test/token",
        );
        set(&mut doc.request, "client_id", "app");
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        if ext == "yml" {
            assert!(
                text.contains("accessTokenUrl: https://id.test/token"),
                "{text}"
            );
            assert!(text.contains("clientId: app"), "{text}");
            assert!(!text.contains("token: t"), "{text}");
        } else {
            assert!(text.contains("auth:oauth2 {"), "{text}");
        }
        let mut doc = Document::open(&path)?;
        assert_eq!(doc.request.auth_type, "oauth2", "{ext}");
        assert_eq!(get(&doc.request, "client_id"), Some("app"), "{ext}");
        set(&mut doc.request, "client_id", "other");
        doc.save(&path)?;
        let doc = Document::open(&path)?;
        assert_eq!(get(&doc.request, "client_id"), Some("other"), "{ext}");
        assert_eq!(
            get(&doc.request, "access_token_url"),
            Some("https://id.test/token")
        );
    }
    Ok(())
}

#[test]
fn handshake_carries_the_fetched_token() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let ws = TcpListener::bind("127.0.0.1:0").await?;
        let issuer = TcpListener::bind("127.0.0.1:0").await?;
        let mut req = Request {
            url: format!("ws://{}/live", ws.local_addr()?),
            ..Default::default()
        };
        req.select_auth("oauth2");
        set(
            &mut req,
            "access_token_url",
            &format!("http://{}/token", issuer.local_addr()?),
        );
        set(&mut req, "client_id", "app");
        set(&mut req, "token_header_prefix", "Token");
        let session = Session::start_with(
            &rt,
            &egui::Context::default(),
            Some(Default::default()),
            &req,
            None,
            None,
            &Selection::default(),
        );
        token_server(&issuer, r#"{"access_token":"ws-1"}"#).await?;
        let (stream, _) = ws.accept().await?;
        let mut socket = accept_hdr_async(stream, |upgrade: &Upgrade, response: Response| {
            assert_eq!(upgrade.headers()["authorization"], "Token ws-1");
            Ok(response)
        })
        .await?;
        wait(&session, |h| h.state == State::Connected).await;
        session.disconnect();
        assert!(socket.next().await.unwrap()?.is_close());

        // Query placement puts the token in the URL instead.
        set(&mut req, "token_placement", "url");
        set(&mut req, "token_query_key", "access_token");
        set(&mut req, "client_id", "second");
        let session = Session::start_with(
            &rt,
            &egui::Context::default(),
            Some(Default::default()),
            &req,
            None,
            None,
            &Selection::default(),
        );
        token_server(&issuer, r#"{"access_token":"ws-2"}"#).await?;
        let (stream, _) = ws.accept().await?;
        let _socket = accept_hdr_async(stream, |upgrade: &Upgrade, response: Response| {
            assert_eq!(upgrade.uri().query(), Some("access_token=ws-2"));
            assert!(!upgrade.headers().contains_key("authorization"));
            Ok(response)
        })
        .await?;
        wait(&session, |h| h.state == State::Connected).await;
        session.disconnect();
        Ok(())
    })
}

#[test]
fn without_session_tokens_the_connection_explains() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let mut req = Request {
            url: "ws://127.0.0.1:1/".into(),
            ..Default::default()
        };
        req.select_auth("oauth2");
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            None,
            None,
            &Selection::default(),
        );
        loop {
            let h = session.snapshot();
            if h.state == State::Closed {
                assert!(
                    h.events.iter().any(|e| e.text.contains("OAuth 2.0")),
                    "{:?}",
                    h.events.iter().map(|e| &e.text).collect::<Vec<_>>()
                );
                break;
            }
            sleep(Duration::from_millis(5)).await;
        }
        Ok(())
    })
}

/// Leaving OAuth 2.0 in a .yml refuses to drop keys Bruno's fields do not
/// cover (HTTP's `set_auth` does the same); a known-only mapping switches.
#[test]
fn leaving_oauth2_keeps_unknown_nested_keys() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("live.yml");
    let text = "info:\n  name: Live\n  type: websocket\n  seq: 1\n\nwebsocket:\n  url: ws://localhost:1/\n  auth:\n    type: oauth2\n    flow: client_credentials\n    accessTokenUrl: https://id.test/token\n    credentials:\n      clientId: app\n      vendorHint: keep\n";
    fs::write(&path, text)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.auth_type, "oauth2");
    doc.request.select_auth("inherit");
    let err = doc.save(&path).unwrap_err();
    assert!(err.to_string().contains("extra metadata"), "{err}");
    assert_eq!(fs::read_to_string(&path)?, text);

    fs::write(&path, text.replace("      vendorHint: keep\n", ""))?;
    let mut doc = Document::open(&path)?;
    doc.request.select_auth("inherit");
    doc.save(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&fs::read_to_string(&path)?)?;
    assert_eq!(node["websocket"]["auth"].as_str(), Some("inherit"));
    Ok(())
}
