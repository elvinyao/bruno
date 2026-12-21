//! QA B13b: the hexdump of the message accordion and the connection's
//! reaction to URL edits, against Bruno's WSMessagesList (hexy 0.3) and
//! WsQueryUrl.
use super::*;
use crate::ws::messages::hexdump;

#[test]
fn hexdump_lines_offsets_and_padding() {
    let bytes: Vec<u8> = (0u8..0x20).collect();
    let dump = hexdump(&bytes);
    let lines: Vec<&str> = dump.lines().collect();
    assert_eq!(lines.len(), 2);
    // Every line has the 10-character offset column and the ASCII column
    // starts at the same place, whether the line is full or not.
    assert!(lines[0].starts_with("00000000: "));
    assert!(lines[1].starts_with("00000010: "));
    let ascii_at = "00000000: ".len() + 41;
    assert_eq!(lines[0].len(), ascii_at + 16);
    assert_eq!(
        &lines[1][..ascii_at],
        "00000010: 1011 1213 1415 1617 1819 1a1b 1c1d 1e1f  "
    );
    let dump = hexdump(&[0x20, 0x7e, 0x7f, 0x80, 0xff]);
    // 0x7f, 0x80 and 0xff are dots.
    assert!(dump.ends_with("~...\n"), "{dump:?}");
    assert_eq!(&dump[..22], "00000000: 207e 7f80 ff");
    // Exactly 16 bytes: one line, no empty second one.
    assert_eq!(hexdump(&[b'a'; 16]).lines().count(), 1);
    assert_eq!(hexdump(&[b'a'; 17]).lines().count(), 2);
    // A large buffer: offsets keep counting in hex.
    let big = vec![0u8; 0x1_0005];
    let dump = hexdump(&big);
    assert!(dump.lines().last().unwrap().starts_with("00010000: 0000"));
    // Lines are all the same width but the last.
    assert_eq!(dump.lines().filter(|l| l.len() != ascii_at + 16).count(), 1);
}

/// hexy 0.3 writes every byte outside 0x21..0x7e as `.` (its ASCII
/// column replaces /[\000-\040\177-\377]/), so a space shows as a dot.
/// Unverified here: hexy is not installed; checked from its source as
/// remembered.
#[test]
#[ignore = "QA B13b: hexy not available to verify"]
fn hexdump_space_is_a_dot() {
    assert!(hexdump(b"a b").ends_with("a.b\n"));
}

fn echo_server(rt: &Runtime) -> Result<std::net::SocketAddr> {
    let listener = rt.block_on(TcpListener::bind("127.0.0.1:0"))?;
    let address = listener.local_addr()?;
    rt.spawn(async move {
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
    Ok(address)
}

fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    ctx
}

fn frame(ctx: &egui::Context, f: &mut dyn FnMut(&mut egui::Ui)) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900., 700.),
        )),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| f(ui));
    });
}

fn connected(ws: &mut Workspace, ctx: &egui::Context, rt: &Runtime) -> bool {
    let selection = Selection::default();
    for _ in 0..400 {
        frame(ctx, &mut |ui| ws.show(ui, rt, None, &selection));
        if ws
            .session
            .as_ref()
            .is_some_and(|s| s.snapshot().state == State::Connected)
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn state_after(ws: &mut Workspace, ctx: &egui::Context, rt: &Runtime, ms: u64) -> State {
    let selection = Selection::default();
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        frame(ctx, &mut |ui| ws.show(ui, rt, None, &selection));
        std::thread::sleep(Duration::from_millis(5));
    }
    ws.session
        .as_ref()
        .map_or(State::Closed, |s| s.snapshot().state)
}

#[test]
fn send_while_connecting_goes_once_connected() -> Result<()> {
    let rt = Runtime::new()?;
    let address = echo_server(&rt)?;
    let ctx = ctx();
    let selection = Selection::default();
    let mut ws = Workspace::default();
    ws.doc.request.url = format!("ws://{address}/");
    ws.doc.request.auth_type = "none".into();
    ws.doc.request.messages[0].data = "first".into();
    frame(&ctx, &mut |ui| {
        ws.send(ui, &rt, None, &selection, 0, State::Closed);
    });
    // A second Send while still connecting replaces the queued message
    // instead of opening another connection.
    let session = ws.session.as_ref().map(|s| s as *const _);
    frame(&ctx, &mut |ui| {
        ws.send(ui, &rt, None, &selection, 0, State::Connecting);
    });
    assert_eq!(ws.session.as_ref().map(|s| s as *const _), session);
    assert!(connected(&mut ws, &ctx, &rt));
    assert_eq!(state_after(&mut ws, &ctx, &rt, 150), State::Connected);
    assert!(ws.queued.is_none());
    let history = ws.session.as_ref().unwrap().snapshot();
    let sent = history
        .events
        .iter()
        .filter(|e| e.direction == Direction::Out)
        .count();
    assert_eq!(sent, 1, "the queued message went once");
    Ok(())
}

/// Bruno disconnects on a change of the interpolated URL, 400 ms after
/// typing stops, and never for an empty URL.
#[test]
fn clearing_the_url_keeps_the_connection() -> Result<()> {
    let rt = Runtime::new()?;
    let address = echo_server(&rt)?;
    let ctx = ctx();
    let selection = Selection::default();
    let mut ws = Workspace::default();
    ws.doc.request.url = format!("ws://{address}/");
    ws.doc.request.auth_type = "none".into();
    frame(&ctx, &mut |ui| {
        ws.send(ui, &rt, None, &selection, 0, State::Closed);
    });
    assert!(connected(&mut ws, &ctx, &rt));
    ws.doc.request.url.clear();
    assert_eq!(state_after(&mut ws, &ctx, &rt, 300), State::Connected);
    Ok(())
}

/// PR-167: a change of a variable the URL uses disconnects too (the
/// interpolated URL changes), but saving the same value does not.
#[test]
fn a_variable_value_change_disconnects() -> Result<()> {
    let rt = Runtime::new()?;
    let address = echo_server(&rt)?;
    let ctx = ctx();
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    std::fs::write(
        root.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"c\",\"type\":\"collection\"}",
    )?;
    std::fs::create_dir_all(root.join("environments"))?;
    let env = root.join("environments/a.bru");
    let write_host = |host: &str| std::fs::write(&env, format!("vars {{\n  host: {host}\n}}\n"));
    write_host(&address.to_string())?;
    let selection = Selection {
        environment: Some("a.bru".into()),
        ..Default::default()
    };
    let mut ws = Workspace::default();
    ws.doc.request.url = "ws://{{host}}/".into();
    ws.doc.request.auth_type = "none".into();
    frame(&ctx, &mut |ui| {
        ws.send(ui, &rt, Some(&root), &selection, 0, State::Closed);
    });
    let state = |ws: &mut Workspace, ms: u64| {
        let end = std::time::Instant::now() + Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            frame(&ctx, &mut |ui| ws.show(ui, &rt, Some(&root), &selection));
            std::thread::sleep(Duration::from_millis(5));
        }
        ws.session
            .as_ref()
            .map_or(State::Closed, |s| s.snapshot().state)
    };
    assert_eq!(state(&mut ws, 600), State::Connected);
    // The same value written again: still connected.
    write_host(&address.to_string())?;
    assert_eq!(state(&mut ws, 900), State::Connected);
    // Another value: the connection ends once the new URL has held.
    write_host("127.0.0.1:1")?;
    assert_eq!(state(&mut ws, 1500), State::Closed);
    Ok(())
}
