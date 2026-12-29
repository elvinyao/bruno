//! B21 part 2 QA through the real frame (`eframe::App::update`): omitting
//! a default header on a request file without a settings block, and the
//! errors card's source link opening the script that threw.
use super::smoke_tests::{find_in, in_sidebar, opened, primary, Harness};
use super::*;
use egui::PointerButton;
use std::fs;
use std::time::Duration;

fn open_ping(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

/// Ping is a plain request file with no settings block, like every
/// request this app creates: unchecking User-Agent and saving writes
/// Bruno's list.
#[test]
fn qa_smoke_omit_default_header_on_a_file_without_settings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    h.app.c.tabs[h.app.c.active].section = crate::editor::Section::Headers;
    h.until("the additional headers", |h| {
        h.shows("Show Additional Headers (5)")
    });
    h.click("Show Additional Headers (5)");
    h.wait_for("Inherited & Runtime Headers (5)");
    let ua = find_in(&h, "User-Agent", |r| !in_sidebar(r)).expect("the User-Agent row");
    h.click_at(egui::pos2(ua.left() - 16., ua.center().y));
    h.frames(2);
    assert_eq!(
        h.app.c.tabs[h.app.c.active].request.settings.omit_headers,
        ["User-Agent"]
    );
    h.key(egui::Key::S, primary());
    let deadline = std::time::Instant::now() + crate::test_time::scaled(Duration::from_secs(5));
    let mut saved = String::new();
    while std::time::Instant::now() < deadline {
        h.frames(1);
        saved = fs::read_to_string(&path)?;
        if saved.contains("omitHeaders") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        saved.contains("  omitHeaders: [\n    User-Agent\n  ]\n"),
        "{saved}\n{:?}",
        h.painted_texts()
    );
    assert!(!h.app.c.tabs[h.app.c.active].dirty);
    Ok(())
}

/// RS-078: the errors card's `file:line` opens the script tab that threw
/// (Bruno's useJumpToErrorSource), for the post-response script too.
#[test]
fn qa_smoke_error_location_opens_the_script() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let text =
        fs::read_to_string(&path)? + "\nscript:post-response {\n  const a = 1;\n  missing();\n}\n";
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    let root = path.parent().unwrap().to_path_buf();
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the script", |h| {
        h.app.c.tabs[h.app.c.active]
            .request
            .post_script
            .contains("missing")
    });
    h.app.c.tabs[h.app.c.active].section = crate::editor::Section::Headers;
    h.click("Send");
    h.until("the response", |h| {
        let tab = &h.app.c.tabs[h.app.c.active];
        tab.running.is_none() && tab.reply.is_some()
    });
    let link = h.wait_for("ping.bru:2");
    assert!(h.shows("ReferenceError"), "{:?}", h.painted_texts());
    assert!(h.shows("Post-Response"), "{:?}", h.painted_texts());
    h.click_at(link.center());
    h.frames(2);
    assert!(
        matches!(
            h.app.c.tabs[h.app.c.active].section,
            crate::editor::Section::Post
        ),
        "the post-response script opens"
    );
    // Show/Hide stack trace toggles the frames.
    h.click("Show stack trace");
    h.wait_for("Hide stack trace");
    assert!(h.shows("ping.bru:2:"), "{:?}", h.painted_texts());
    let _ = PointerButton::Primary;
    Ok(())
}
