//! B13: WebSocket Settings tab, keep-alive, handshake headers, close codes,
//! Prettify All.
use super::*;
use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};

#[test]
fn settings_round_trip_in_both_formats() -> Result<()> {
    let dir = tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("s.{ext}"));
        let mut doc = Document::default();
        doc.request.url = "ws://localhost/".into();
        doc.save(&path)?;
        doc = Document::open(&path)?;
        assert_eq!(doc.request.timeout, None);
        doc.request.timeout = Some("1500".into());
        doc.request.keep_alive = Some("250".into());
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        assert!(text.contains("keepAliveInterval"), "{text}");
        let reopened = Document::open(&path)?;
        assert_eq!(reopened.request.timeout.as_deref(), Some("1500"));
        assert_eq!(reopened.request.keep_alive.as_deref(), Some("250"));
        // Edit one, drop the other.
        doc = reopened;
        doc.request.timeout = Some("0".into());
        doc.request.keep_alive = None;
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        assert!(!text.contains("keepAliveInterval"), "{text}");
        let reopened = Document::open(&path)?;
        assert_eq!(reopened.request.timeout.as_deref(), Some("0"));
        assert_eq!(reopened.request.keep_alive, None);
    }
    Ok(())
}

#[test]
fn existing_settings_block_keeps_other_keys() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("keep.bru");
    let source = "meta {\n  name: K\n  type: ws\n}\n\nws {\n  url: ws://x\n  auth: none\n}\n\nsettings {\n  encodeUrl: true\n  timeout: 0\n}\n";
    fs::write(&path, source)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.timeout.as_deref(), Some("0"));
    doc.request.keep_alive = Some("5000".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(text.contains("  encodeUrl: true\n  timeout: 0\n  keepAliveInterval: 5000\n}"));

    let path = dir.path().join("keep.yml");
    fs::write(
        &path,
        "info:\n  name: K\n  type: websocket\nwebsocket:\n  url: ws://x\nsettings:\n  timeout: 10\n  other: yes\n",
    )?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.timeout.as_deref(), Some("10"));
    doc.request.timeout = Some("abc".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    // Text that is not a number reads back as typed (Bruno would store 0).
    assert!(
        text.contains("timeout: \"abc\"") && text.contains("other: yes"),
        "{text}"
    );
    doc.request.timeout = Some("25".into());
    doc.save(&path)?;
    assert!(fs::read_to_string(&path)?.contains("timeout: 25"));
    Ok(())
}

#[test]
fn connection_settings_follow_bruno() {
    let mut req = Request::default();
    // No timeout set: ws-client's own 30 s default, not Preferences.
    let (timeout, keep) = transport::connection_settings(&req);
    assert_eq!(timeout, Some(Duration::from_millis(30_000)));
    assert_eq!(keep, None);
    req.timeout = Some("0".into());
    req.keep_alive = Some("".into());
    assert_eq!(transport::connection_settings(&req), (None, None));
    req.timeout = Some("abc".into());
    req.keep_alive = Some("1e3".into());
    assert_eq!(
        transport::connection_settings(&req),
        (
            Some(Duration::from_millis(30_000)),
            Some(Duration::from_millis(1000))
        )
    );
    assert_eq!(transport::millis("-5"), None);
    assert_eq!(transport::close_phrase(1000), Some("NORMAL_CLOSURE"));
    assert_eq!(transport::close_phrase(1015), Some("TLS_HANDSHAKE"));
    assert_eq!(transport::close_phrase(4000), None);
}

#[test]
fn keep_alive_pings_headers_and_close_code() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let req = Request {
            url: format!("ws://{}", listener.local_addr()?),
            keep_alive: Some("40".into()),
            timeout: Some("2000".into()),
            ..Default::default()
        };
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            None,
            None,
            &Selection::default(),
        );
        let (stream, _) = listener.accept().await?;
        let mut socket = accept_hdr_async(stream, |_: &Upgrade, mut response: Response| {
            response
                .headers_mut()
                .insert("x-served-by", "local".parse().unwrap());
            Ok(response)
        })
        .await?;
        let mut pings = 0;
        while pings < 2 {
            if socket.next().await.unwrap()?.is_ping() {
                pings += 1;
            }
        }
        socket
            .close(Some(CloseFrame {
                code: CloseCode::Policy,
                reason: "bye".into(),
            }))
            .await?;
        let history = wait(&session, |h| h.state == State::Closed).await;
        assert!(history
            .headers
            .iter()
            .any(|(n, v)| n == "x-served-by" && v == "local"));
        assert_eq!(history.close_code, Some(1008));
        // Pings are not listed as messages.
        assert!(history.events.iter().all(|e| e.direction != Direction::Out));
        Ok(())
    })
}

#[test]
fn handshake_timeout_from_settings() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let req = Request {
            url: format!("ws://{}", listener.local_addr()?),
            timeout: Some("100".into()),
            ..Default::default()
        };
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            None,
            None,
            &Selection::default(),
        );
        // Accept the TCP connection but never answer the upgrade.
        let (_stream, _) = listener.accept().await?;
        let history = wait(&session, |h| h.state == State::Closed).await;
        assert!(history
            .events
            .iter()
            .any(|e| e.direction == Direction::Error && e.text.contains("Handshake timed out")));
        Ok(())
    })
}

#[test]
fn prettify_all_formats_json_and_xml_only() {
    let mut messages = vec![
        Payload {
            kind: "json".into(),
            data: r#"{"a":{{id}}}"#.into(),
            ..Default::default()
        },
        Payload {
            kind: "json".into(),
            data: "{broken".into(),
            ..Default::default()
        },
        Payload {
            kind: "xml".into(),
            data: "<a><b>1</b></a>".into(),
            ..Default::default()
        },
        Payload {
            kind: "text".into(),
            data: "{\"a\":1}".into(),
            ..Default::default()
        },
    ];
    assert!(prettify_all(&mut messages));
    assert_eq!(messages[0].data, "{\n  \"a\": {{id}}\n}");
    assert_eq!(messages[1].data, "{broken");
    assert!(messages[2].data.contains('\n'));
    assert_eq!(messages[3].data, "{\"a\":1}");
    assert!(!prettify_all(&mut messages), "nothing left to prettify");
}

#[test]
fn settings_and_headers_tabs_draw() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let rt = Runtime::new().unwrap();
    let mut ws = Workspace::default();
    ws.doc.request.timeout = Some("not a number".into());
    for (tab, response) in [
        (Tab::Settings, ResponseTab::Headers),
        (Tab::Message, ResponseTab::Messages),
    ] {
        ws.tab = tab;
        ws.response_tab = response;
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ws.show(ui, &rt, None, &Selection::default());
            });
        });
        assert!(!output.shapes.is_empty());
    }
}
