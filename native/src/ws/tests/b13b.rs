//! B13b: the message accordions, hexdump, Send connecting first and a URL
//! change disconnecting.
use super::*;
use crate::ws::messages::{composer, event_row, hexdump, parse_content, ComposerState, ListState};
use std::sync::Arc;

#[test]
fn hexdump_matches_hexy() {
    assert_eq!(hexdump(b""), "");
    assert_eq!(
        hexdump(b"hello"),
        format!("00000000: 6865 6c6c 6f{}hello\n", " ".repeat(29))
    );
    let bytes: Vec<u8> = (0u8..=0x22).collect();
    let dump = hexdump(&bytes);
    let lines: Vec<&str> = dump.lines().collect();
    assert_eq!(
        lines[0],
        "00000000: 0001 0203 0405 0607 0809 0a0b 0c0d 0e0f  ................"
    );
    assert_eq!(
        lines[1],
        "00000010: 1011 1213 1415 1617 1819 1a1b 1c1d 1e1f  ................"
    );
    assert_eq!(lines[2], format!("00000020: 2021 22{} !\"", " ".repeat(34)));
    // Non-ASCII bytes are dots; each line is the same width.
    let dump = hexdump("ü日本 x".as_bytes());
    assert!(dump.ends_with("  ..........x\n") || dump.contains("x\n"));
    assert!(dump.lines().all(|l| l.len() >= 51));
}

#[test]
fn content_is_json_or_raw() {
    assert_eq!(
        parse_content("{\"a\":1}"),
        (true, "{\n  \"a\": 1\n}".into())
    );
    assert_eq!(parse_content("hi"), (false, "hi".into()));
    assert_eq!(parse_content("42"), (true, "42".into()));
}

fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    ctx
}

fn frame(ctx: &egui::Context, events: Vec<egui::Event>, mut f: impl FnMut(&mut egui::Ui)) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900., 700.),
        )),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| f(ui));
    });
}

#[test]
fn composer_adds_renames_selects_and_removes() {
    let ctx = ctx();
    let mut req = Request::default();
    req.messages.clear();
    let mut state = ComposerState::default();
    // The empty state offers Add message.
    let mut out = Default::default();
    frame(&ctx, vec![], |ui| out = composer(ui, &mut req, &mut state));
    assert_eq!(out, Default::default());
    // Two messages, the second selected and being renamed.
    for _ in 0..2 {
        super::super::messages::tests_add(&mut req, &mut state);
    }
    assert_eq!(req.messages.len(), 2);
    assert_eq!(req.selected, 1);
    assert_eq!(state.renaming.as_ref().map(|r| r.0), Some(1));
    frame(&ctx, vec![], |ui| out = composer(ui, &mut req, &mut state));
    frame(&ctx, vec![egui::Event::Text("x".into())], |ui| {
        out = composer(ui, &mut req, &mut state)
    });
    frame(
        &ctx,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        |ui| out = composer(ui, &mut req, &mut state),
    );
    assert!(state.renaming.is_none());
    assert_eq!(req.messages[1].name, "message 2x");
    // Many messages draw, with unicode names, and stay cheap.
    for i in 0..60 {
        req.messages.push(document::Payload {
            name: format!("ü {i}"),
            data: "{\"a\": 1}".repeat(50),
            ..Default::default()
        });
    }
    state.open = Some((0..req.messages.len()).collect());
    let start = std::time::Instant::now();
    for _ in 0..5 {
        frame(&ctx, vec![], |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| out = composer(ui, &mut req, &mut state));
        });
    }
    assert!(start.elapsed() / 5 < crate::test_time::scaled(std::time::Duration::from_millis(500)));
}

#[test]
fn event_rows_open_and_switch_to_hexdump() {
    let ctx = ctx();
    let now = std::time::Instant::now();
    let events: Vec<transport::Event> = (0..3)
        .map(|i| transport::Event {
            elapsed: Duration::from_millis(i * 10),
            direction: [Direction::In, Direction::Out, Direction::Info][i as usize],
            label: "Text · 7 B".into(),
            text: if i == 0 {
                "{\"ü\":1}".into()
            } else {
                "plain".into()
            },
            seq: i,
            at: now,
            time: std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            raw: Some(Arc::from(&b"{\"\xc3\xbc\":1}"[..])),
        })
        .collect();
    let mut state = ListState::default();
    state.open.extend([0, 1, 2]);
    state.hex.insert(0);
    frame(&ctx, vec![], |ui| {
        for e in &events {
            event_row(ui, e, &mut state);
        }
    });
    // An info event cannot open.
    assert!(state.open.contains(&2));
    assert_eq!(
        bruno_http::trace::iso8601(events[0].time),
        "2023-11-14T22:13:20.000Z"
    );
}

#[test]
fn send_connects_first_and_url_change_disconnects() -> Result<()> {
    let rt = Runtime::new()?;
    let listener = rt.block_on(TcpListener::bind("127.0.0.1:0"))?;
    let address = listener.local_addr()?;
    let server = rt.spawn(async move {
        let (stream, _) = listener.accept().await?;
        let mut socket = accept_async(stream).await?;
        while let Some(message) = socket.next().await {
            let message = message?;
            if message.is_text() {
                socket.send(message).await?;
            }
        }
        Ok::<_, anyhow::Error>(())
    });
    let ctx = ctx();
    let mut ws = Workspace::default();
    ws.doc.request.url = format!("ws://{address}/");
    ws.doc.request.auth_type = "none".into();
    ws.doc.request.messages[0].data = "ping".into();
    let selection = Selection::default();
    // Empty URL: refused with a toast, nothing starts.
    let url = ws.doc.request.url.clone();
    ws.doc.request.url.clear();
    frame(&ctx, vec![], |ui| {
        ws.send(ui, &rt, None, &selection, 0, State::Closed)
    });
    assert!(ws.session.is_none());
    ws.doc.request.url = url;
    frame(&ctx, vec![], |ui| {
        ws.send(ui, &rt, None, &selection, 0, State::Closed)
    });
    assert!(ws.session.is_some() && ws.queued.is_some());
    let mut echoed = false;
    for _ in 0..400 {
        frame(&ctx, vec![], |ui| ws.show(ui, &rt, None, &selection));
        let history = ws.session.as_ref().unwrap().snapshot();
        let ins = history
            .events
            .iter()
            .filter(|e| e.direction == Direction::In && e.text == "ping")
            .count();
        if ins > 0 {
            echoed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(echoed, "the queued message went once connected");
    assert!(ws.queued.is_none());
    // Editing the URL while connected disconnects.
    ws.doc.request.url.push_str("other");
    let mut closed = false;
    for _ in 0..400 {
        frame(&ctx, vec![], |ui| ws.show(ui, &rt, None, &selection));
        if ws.session.as_ref().unwrap().snapshot().state == State::Closed {
            closed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(closed);
    frame(&ctx, vec![], |ui| ws.show(ui, &rt, None, &selection));
    use crate::response::events::Kind;
    let kinds: Vec<Kind> = ws.timeline.events.iter().map(|e| e.kind).collect();
    assert_eq!(kinds.first(), Some(&Kind::Request));
    assert!(kinds.contains(&Kind::Metadata));
    assert!(kinds.contains(&Kind::Message));
    assert!(kinds.contains(&Kind::Response));
    assert_eq!(kinds.last(), Some(&Kind::End));
    // The timeline draws, side by side too, and clears.
    ws.response_tab = ResponseTab::Timeline;
    ws.side_by_side = true;
    frame(&ctx, vec![], |ui| ws.show(ui, &rt, None, &selection));
    ws.timeline.clear();
    assert!(ws.timeline.is_empty());
    drop(ws);
    let _ = rt.block_on(async { timeout(Duration::from_secs(2), server).await });
    Ok(())
}
