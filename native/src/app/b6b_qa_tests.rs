//! QA B6b: a request tab's timeline across sends, against Bruno's
//! ResponsePane (stored timeline rows written by finishExchange, which
//! also runs for a cancelled send with statusText REQUEST_CANCELLED).
use super::*;
use std::time::{Duration, Instant};

/// A server whose `/hang` never answers and whose other paths answer 200.
fn serve(app: &App) -> Result<String> {
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let base = format!("http://{}", listener.local_addr()?);
    app.runtime.spawn(async move {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut lines = BufReader::new(&mut socket).lines();
                let first = lines.next_line().await.ok().flatten().unwrap_or_default();
                while lines
                    .next_line()
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|l| !l.is_empty())
                {}
                if first.contains("/hang") {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    return;
                }
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await;
            });
        }
    });
    Ok(base)
}

fn wait_for_reply(app: &mut App, ctx: &egui::Context) -> Result<()> {
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(10));
    while app.c.tabs[app.c.active].running.is_some() {
        anyhow::ensure!(Instant::now() < deadline, "the send did not end");
        std::thread::sleep(Duration::from_millis(10));
        app.receive(ctx);
    }
    Ok(())
}

#[test]
fn sends_add_entries_and_a_failure_keeps_the_pane() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx)?;
    let base = serve(&app)?;
    app.c.tabs[app.c.active].request.url = format!("{base}/ok");
    app.send(&ctx, false, false);
    wait_for_reply(&mut app, &ctx)?;
    assert!(matches!(app.c.tabs[app.c.active].reply, Some(Ok(_))));
    // A refused send adds its own entry; the pane keeps the timeline.
    app.c.tabs[app.c.active].request.url = "http://127.0.0.1:1/refused".into();
    app.send(&ctx, false, false);
    wait_for_reply(&mut app, &ctx)?;
    let tab = &app.c.tabs[app.c.active];
    assert!(matches!(tab.reply, Some(Err(_))));
    assert!(tab.viewer.has_timeline());
    Ok(())
}

#[test]
fn a_cancelled_send_is_kept_in_the_timeline() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx)?;
    let base = serve(&app)?;
    app.c.tabs[app.c.active].request.url = format!("{base}/hang");
    app.send(&ctx, false, false);
    std::thread::sleep(Duration::from_millis(300));
    app.receive(&ctx);
    // The Cancel button: send() again while running stops the send.
    app.send(&ctx, false, false);
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(2));
    while Instant::now() < deadline && !app.c.tabs[app.c.active].viewer.has_timeline() {
        std::thread::sleep(Duration::from_millis(20));
        app.receive(&ctx);
    }
    assert!(app.c.tabs[app.c.active].viewer.has_timeline());
    Ok(())
}
