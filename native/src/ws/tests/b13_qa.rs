//! QA B13: WebSocket settings in .bru/.yml as Bruno writes and reads them,
//! keep-alive and timeout edge values, Prettify All, the EVENTS list.
use super::*;
use std::time::Instant;

const JS_BRU: &str = "meta {\n  name: Chat\n  type: ws\n  seq: 1\n}\n\nws {\n  url: ws://localhost:8080\n  body: json\n  auth: none\n}\n\nbody:ws {\n  name: message 1\n  type: json\n  content: '''\n    {\"a\": 1}\n  '''\n}\n\nsettings {\n  encodeUrl: false\n  timeout: 0\n  keepAliveInterval: 3000\n  omitHeaders: [\n    User-Agent\n    Accept\n  ]\n}\n";

#[test]
fn qa_bru_settings_written_by_bruno_open_and_edit_in_place() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("chat.bru");
    fs::write(&path, JS_BRU)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.timeout.as_deref(), Some("0"));
    assert_eq!(doc.request.keep_alive.as_deref(), Some("3000"));
    doc.request.keep_alive = Some("10000".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    // Only the edited row changes; Bruno's other keys and the list stay.
    assert_eq!(
        text,
        JS_BRU.replace("keepAliveInterval: 3000", "keepAliveInterval: 10000")
    );
    // Clearing the interval drops the row, as jsonToBru writes no key.
    let mut doc = Document::open(&path)?;
    doc.request.keep_alive = None;
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(!text.contains("keepAliveInterval"), "{text}");
    assert!(
        text.contains("  omitHeaders: [\n    User-Agent\n    Accept\n  ]\n}"),
        "{text}"
    );
    Ok(())
}

#[test]
fn qa_bru_settings_new_block_uses_bruno_keys() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("new.bru");
    let mut doc = Document::default();
    doc.request.url = "wss://echo.example/界".into();
    doc.save(&path)?;
    let mut doc = Document::open(&path)?;
    doc.request.timeout = Some("1500".into());
    doc.request.keep_alive = Some("250".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(
        text.contains("settings {\n  timeout: 1500\n  keepAliveInterval: 250\n}\n"),
        "{text}"
    );
    // Values that would break the block are refused, not written.
    let mut bad = Document::open(&path)?;
    bad.request.timeout = Some("1\n}\nmeta {".into());
    assert!(bad.save(&path).is_err());
    assert_eq!(fs::read_to_string(&path)?, text);
    Ok(())
}

#[test]
fn qa_yaml_settings_written_as_numbers() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("s.yml");
    fs::write(
        &path,
        "info:\n  name: S\n  type: websocket\n  seq: 1\nwebsocket:\n  url: ws://localhost:1\nsettings:\n  timeout: 0\n  keepAliveInterval: 0\n",
    )?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.timeout.as_deref(), Some("0"));
    doc.request.timeout = Some("2500".into());
    doc.request.keep_alive = Some("100".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(
        text.contains("settings:\n  timeout: 2500\n  keepAliveInterval: 100\n"),
        "{text}"
    );
    Ok(())
}

#[test]
fn qa_yaml_settings_numbers_like_bruno() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("n.yml");
    fs::write(
        &path,
        "info:\n  name: N\n  type: websocket\nwebsocket:\n  url: ws://localhost:1\nsettings:\n  timeout: 0\n  keepAliveInterval: 0\n",
    )?;
    for (typed, bruno) in [("1e3", "1000"), ("-5", "-5"), ("", "0"), ("  ", "0")] {
        let mut doc = Document::open(&path)?;
        doc.request.timeout = Some(typed.into());
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        assert!(
            text.contains(&format!("  timeout: {bruno}\n")),
            "{typed:?} -> {text}"
        );
    }
    Ok(())
}

#[test]
fn qa_settings_as_typed_can_be_saved() -> Result<()> {
    let dir = tempdir()?;
    // The Settings tab stores the field's text on every keystroke.
    for (i, typed) in [" 12", "12 ", "1e3", "-5", "1.50", "007"]
        .iter()
        .enumerate()
    {
        for ext in ["bru", "yml"] {
            let path = dir.path().join(format!("t{i}.{ext}"));
            let mut doc = Document::default();
            doc.request.url = "ws://localhost:1".into();
            doc.save(&path)?;
            let mut doc = Document::open(&path)?;
            doc.request.timeout = Some((*typed).into());
            doc.request.keep_alive = Some((*typed).into());
            if let Err(e) = doc.save(&path) {
                panic!("{ext} {typed:?}: {e}");
            }
        }
    }
    Ok(())
}

#[test]
fn qa_millis_reads_like_number() {
    // Bruno: Number(text), NaN falls back to 30000 for the timeout.
    for (text, want) in [
        ("", Some(0)),
        ("  42 ", Some(42)),
        ("1.9", Some(1)),
        ("1e3", Some(1000)),
        ("abc", None),
        ("NaN", None),
        ("inf", None),
        ("１２", None),
        ("界", None),
    ] {
        assert_eq!(transport::millis(text), want, "{text:?}");
    }
}

#[test]
fn qa_huge_keep_alive_does_not_kill_the_session() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let req = Request {
            url: format!("ws://{}", listener.local_addr()?),
            keep_alive: Some("1e30".into()),
            timeout: Some("1e30".into()),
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
        let mut socket = accept_async(stream).await?;
        socket.send(Message::text("hello")).await?;
        // The message arrives: the connection task is still running.
        let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(3));
        loop {
            let h = session.snapshot();
            if h.events.iter().any(|e| e.text.contains("hello")) {
                break;
            }
            assert!(Instant::now() < deadline, "no message; state {:?}", h.state);
            sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    })
}

#[test]
fn qa_events_list_with_full_history_draws_quickly() -> Result<()> {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let rt = Runtime::new()?;
    let mut ws = Workspace::default();
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let req = Request {
            url: format!("ws://{}", listener.local_addr()?),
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
        let mut socket = accept_async(stream).await?;
        let line = format!("{{\"n\": 1, \"text\": \"{}\"}}", "界".repeat(200));
        for _ in 0..(HISTORY_SIZE + 500) {
            socket.feed(Message::text(line.clone())).await?;
        }
        socket.flush().await?;
        wait(&session, |h| {
            h.events.len() + h.removed >= HISTORY_SIZE + 500
        })
        .await;
        ws.session = Some(session);
        Ok(())
    })?;
    let mut frame = || {
        let start = Instant::now();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ws.show(ui, &rt, None, &Selection::default());
            });
        });
        start.elapsed()
    };
    frame();
    let worst = (0..5).map(|_| frame()).max().unwrap();
    assert!(
        worst < crate::test_time::scaled(std::time::Duration::from_millis(150)),
        "{worst:?} a frame"
    );
    Ok(())
}

#[test]
fn qa_prettify_all_formats_jsonc_like_bruno() {
    let mut messages = vec![Payload {
        kind: "json".into(),
        data: "{\"a\":1, // count\n\"b\":[2]}".into(),
        ..Default::default()
    }];
    assert!(prettify_all(&mut messages));
    assert_eq!(
        messages[0].data,
        "{\n  \"a\": 1, // count\n  \"b\": [\n    2\n  ]\n}"
    );
}

#[test]
fn qa_prettify_all_unicode_and_placeholders() {
    let mut messages = vec![
        Payload {
            kind: "json".into(),
            data: "{\"界\":\"😀\",\"n\":1.50,\"v\":{{var}},\"s\":\"{{in string}}\",\"e\":[]}"
                .into(),
            ..Default::default()
        },
        Payload {
            kind: "xml".into(),
            data: "<a x=\"界\"><b/><c>t</c></a>".into(),
            ..Default::default()
        },
        Payload {
            kind: "json".into(),
            data: "{{whole}}".into(),
            ..Default::default()
        },
    ];
    assert!(prettify_all(&mut messages));
    assert_eq!(
        messages[0].data,
        "{\n  \"界\": \"😀\",\n  \"n\": 1.50,\n  \"v\": {{var}},\n  \"s\": \"{{in string}}\",\n  \"e\": []\n}"
    );
    assert_eq!(
        messages[1].data,
        "<a x=\"界\">\n    <b/>\n    <c>t</c>\n</a>"
    );
    assert_eq!(messages[2].data, "{{whole}}");
}
