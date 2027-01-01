//! B23 rework: panics inside a collection swap, closing from the error
//! page, the request validity check off the scan, Force Quit while busy
//! and closing several never-saved tabs (D35).
use super::smoke_tests::{collection, open_request, opened, Harness};
use super::*;
use std::fs;

/// A second collection `other` next to `api`, opened and active; `api`
/// is parked with its dirty tab.
fn two_open(dir: &Path) -> Result<(Harness, PathBuf, PathBuf)> {
    let (mut h, request, _) = opened(dir, "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url.push_str("?kept=1");
    h.app.c.tabs[active].dirty = true;
    let api = h.app.c.root.clone().unwrap();
    let other = dir.join("other");
    fs::create_dir_all(&other)?;
    let (other, _) = collection(&other, "https://other.test")?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, other.clone());
    h.until("the second collection", |h| {
        h.app.c.scan.is_none() && h.app.c.root.as_ref() == Some(&other)
    });
    h.frames(2);
    Ok((h, api, other))
}

/// A panic inside `with_parked` puts the active collection back before
/// the error page shows: Return to App finds both collections' tabs and
/// drafts as they were.
#[test]
fn a_panic_inside_a_parked_swap_keeps_every_collection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, api, other) = two_open(dir.path())?;
    let other_tabs = h.app.c.tabs.len();
    h.app.overlay.panic_in_parked = true;
    h.frames(2);
    h.wait_for("Oops! Something went wrong");
    assert_eq!(h.app.c.root.as_ref(), Some(&other));
    assert!(!h.app.background);
    let i = h.app.collection_index(&api).unwrap();
    assert!(h.app.collections[i].parked.is_some());
    h.click("Return to App");
    h.frames(3);
    assert!(h.app.overlay.crash.is_none());
    assert_eq!(h.app.c.root.as_ref(), Some(&other));
    assert_eq!(h.app.c.tabs.len(), other_tabs);
    let kept = h.app.with_parked(i, |app| {
        app.c
            .tabs
            .iter()
            .any(|t| t.dirty && t.request.url.ends_with("?kept=1"))
    });
    assert!(kept, "the parked collection's draft");
    assert!(h.app.any_drafts());
    Ok(())
}

/// The direct call: the swap is undone during the unwind.
#[test]
fn with_parked_undoes_the_swap_on_panic() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, api, other) = two_open(dir.path())?;
    let i = h.app.collection_index(&api).unwrap();
    let app = &mut h.app;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.with_parked(i, |app| {
            assert_eq!(app.c.root.as_ref(), Some(&api));
            panic!("inside");
        })
    }));
    assert!(result.is_err());
    assert_eq!(h.app.c.root.as_ref(), Some(&other));
    assert!(!h.app.background);
    assert!(h.app.collections[i].parked.is_some());
    Ok(())
}

/// Closing the window from the error page asks about unsaved edits, and
/// Discard there closes it.
#[test]
fn the_error_page_asks_before_closing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].dirty = true;
    h.app.overlay.panic_next_frame = true;
    h.frames(2);
    h.wait_for("Oops! Something went wrong");
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(matches!(h.app.confirm, Some(Confirm::Quit)));
    // The error page keeps the plain question (no Inspect or Save All
    // into the app that failed): Discard quits.
    h.wait_for("Discard unsaved changes?");
    assert!(!h.shows("Hold on.."));
    h.click("Discard");
    let commands = h.step_commands();
    assert!(h.app.quitting);
    let commands = [commands, h.request_close()].concat();
    assert!(!commands.contains(&egui::ViewportCommand::CancelClose));
    Ok(())
}

/// Writes on their way hold a close from the error page too.
#[test]
fn the_error_page_waits_for_pending_writes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _request, _) = opened(dir.path(), "/ping")?;
    h.app.overlay.panic_next_frame = true;
    h.frames(2);
    h.wait_for("Oops! Something went wrong");
    h.app.file_pending = true;
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    h.app.file_pending = false;
    Ok(())
}

/// Force Quit while work holds the window: the window closes once the
/// work is done, and nothing is left set that would let a later close
/// skip the question.
#[test]
fn force_quit_while_busy_closes_when_the_work_ends() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].dirty = true;
    h.app.side_state.jobs = 1;
    let ctx = h.ctx.clone();
    h.app.force_quit(&ctx);
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(!h.app.quitting);
    h.app.side_state.jobs = 0;
    let commands = h.step_commands();
    assert!(
        commands.contains(&egui::ViewportCommand::Close),
        "{commands:?}"
    );
    assert!(h.app.quitting && h.app.confirm.is_none());
    Ok(())
}

/// A quit answered while busy is not left set: once it has closed the
/// window nothing is pending, and a fresh app state asks again.
#[test]
fn a_quit_held_by_work_does_not_stay_set() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].dirty = true;
    h.app.quitting = true;
    h.app.side_state.jobs = 1;
    h.request_close();
    assert!(!h.app.quitting && h.app.quit_when_idle);
    h.app.side_state.jobs = 0;
    h.frames(1);
    assert!(h.app.quitting && !h.app.quit_when_idle);
    Ok(())
}

/// `api` with twenty more requests, one of them broken, opened and its
/// first validity check done.
fn many(dir: &Path) -> Result<(Harness, PathBuf)> {
    let (root, _) = collection(dir, "https://x.test")?;
    for i in 0..20 {
        let text = if i == 7 {
            "meta {\n  name: r7\n  seq: 9\n}\n\nget {\n  url: https://x.test\n".to_owned()
        } else {
            format!(
                "meta {{\n  name: r{i}\n  seq: {}\n}}\n\nget {{\n  url: https://x.test/{i}\n}}\n",
                i + 2
            )
        };
        fs::write(root.join(format!("r{i:02}.bru")), text)?;
    }
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the collection and its check", |h| {
        h.app.c.scan.is_none() && h.app.c.validity.is_none() && h.app.c.root.is_some()
    });
    Ok((h, root))
}

/// A rescan after one file changed parses only that file; the others are
/// answered from the cache, and a fix shows.
#[test]
fn a_rescan_parses_only_the_changed_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, root) = many(dir.path())?;
    assert_eq!(h.app.c.validity_parsed, 21);
    assert_eq!(h.app.c.sidebar.tree.invalid.len(), 1);
    // Nothing changed: nothing is parsed.
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| {
        h.app.c.scan.is_none() && h.app.c.validity.is_none()
    });
    assert_eq!(h.app.c.validity_parsed, 0);
    assert_eq!(h.app.c.sidebar.tree.invalid.len(), 1);
    fs::write(
        root.join("r07.bru"),
        "meta {\n  name: r7\n  seq: 9\n}\n\nget {\n  url: https://x.test/fixed\n}\n",
    )?;
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| {
        h.app.c.scan.is_none() && h.app.c.validity.is_none()
    });
    assert_eq!(h.app.c.validity_parsed, 1);
    assert!(h.app.c.sidebar.tree.invalid.is_empty());
    Ok(())
}

/// The check runs without holding the app: shortcuts work while it does,
/// the badge of the last check stays until it answers, and a newer scan
/// cancels it.
#[test]
fn shortcuts_work_while_the_check_runs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, root) = many(dir.path())?;
    h.app
        .validity_hold
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the scan", |h| h.app.c.scan.is_none());
    let (first, cancel) = h.app.c.validity.clone().expect("the check runs");
    assert_eq!(h.app.c.sidebar.tree.invalid.len(), 1, "kept meanwhile");
    assert!(!h.app.shortcuts_held());
    h.frames(2);
    h.key(egui::Key::K, super::smoke_tests::primary());
    h.frames(2);
    assert!(h.app.overlay.global_search.is_some());
    h.key(egui::Key::Escape, egui::Modifiers::NONE);
    h.frames(2);
    // A newer scan cancels the waiting check.
    h.app.scan(&ctx, root.clone());
    h.until("the second scan", |h| h.app.c.scan.is_none());
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    assert_ne!(h.app.c.validity.as_ref().map(|v| v.0), Some(first));
    h.app
        .validity_hold
        .store(false, std::sync::atomic::Ordering::Relaxed);
    h.until("the check", |h| h.app.c.validity.is_none());
    assert_eq!(h.app.c.sidebar.tree.invalid.len(), 1);
    Ok(())
}

/// A file whose check panics counts invalid; the others keep their
/// answers.
#[test]
fn a_panicking_check_counts_that_file_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, request) = collection(dir.path(), "https://x.test")?;
    let paths: Vec<PathBuf> = (0..80)
        .map(|i| {
            let p = root.join(format!("p{i:02}.bru"));
            fs::write(&p, fs::read(&request).unwrap()).unwrap();
            p
        })
        .collect();
    let poison = paths[41].clone();
    crate::workspace::panic_on_check(Some(poison.clone()));
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let found = crate::workspace::check_requests(&paths, &Default::default(), &cancel);
    crate::workspace::panic_on_check(None);
    let found = found.expect("not cancelled");
    let invalid: Vec<_> = found.invalid.iter().map(|f| f.path.clone()).collect();
    assert_eq!(invalid, [poison]);
    assert_eq!(found.parsed, 80);
    Ok(())
}

/// Only the collection format's extension is a request there (Bruno's
/// hasRequestExtension): a docker-compose.yml in a .bru collection gets
/// no badge, and a .bru file in a YML collection none either.
#[test]
fn only_the_collection_format_is_checked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, _) = collection(dir.path(), "https://x.test")?;
    fs::write(
        root.join("docker-compose.yml"),
        "services:\n  web:\n    image: x\n",
    )?;
    fs::write(root.join("broken.bru"), "meta {\n  name: B\n")?;
    let mut tree = Tree::scan(&root)?;
    tree.check_invalid(&root);
    let names: Vec<_> = tree.invalid.iter().map(|f| f.path.clone()).collect();
    assert_eq!(names, [root.join("broken.bru")]);
    // The same files under a YML collection.
    fs::write(
        root.join("opencollection.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: api\n",
    )?;
    let mut tree = Tree::scan(&root)?;
    tree.check_invalid(&root);
    let names: Vec<_> = tree.invalid.iter().map(|f| f.path.clone()).collect();
    assert_eq!(names, [root.join("docker-compose.yml")]);
    Ok(())
}

fn untitled(h: &mut Harness, url: &str) -> u64 {
    h.app.new_tab();
    let tab = h.app.c.tabs.last_mut().unwrap();
    tab.request.url = url.into();
    tab.dirty = true;
    tab.id
}

/// D35 with the list: a saved request's edit and two untitled ones. No
/// tab closes while the list is up; once both are saved (the second in
/// its own dialog) every tab of the close closes.
#[test]
fn every_tab_closes_once_the_transient_ones_are_saved() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    let saved_tab = h.app.c.tabs[active].id;
    h.app.c.tabs[active].request.url.push_str("?edited=1");
    h.app.c.tabs[active].dirty = true;
    let a = untitled(&mut h, "https://a.test");
    let b = untitled(&mut h, "https://b.test");
    let root = h.app.c.root.clone().unwrap();
    let answers = std::sync::Mutex::new(std::collections::VecDeque::from([
        Some(root.join("one")),
        Some(root.join("two")),
    ]));
    crate::picker::fake_save_files(&h.ctx, move || {
        answers.lock().unwrap().pop_front().expect("a third dialog")
    });
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![saved_tab, a, b]);
    h.wait_for("Transient Requests (2)");
    assert!(h.app.c.tabs.iter().any(|t| t.id == saved_tab));
    let save = h
        .painted
        .iter()
        .find(|(t, _)| t == "Save")
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(save.center());
    h.until("all saved and closed", |h| {
        h.app.untitled.is_none()
            && h.app.overlay.transient_summary.is_none()
            && !h
                .app
                .c
                .tabs
                .iter()
                .any(|t| [saved_tab, a, b].contains(&t.id))
    });
    assert!(root.join("one.bru").is_file() && root.join("two.bru").is_file());
    Ok(())
}

/// The list's ✕ closes none of the tabs, the saved one included.
#[test]
fn closing_the_list_closes_no_tab() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    let saved_tab = h.app.c.tabs[active].id;
    let a = untitled(&mut h, "https://a.test");
    let b = untitled(&mut h, "https://b.test");
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![saved_tab, a, b]);
    let title = h.wait_for("Unsaved Transient Requests");
    let x = super::smoke_tests::glyph(Icon::X);
    let close = h
        .painted
        .iter()
        .find(|(t, r)| *t == x && (r.center().y - title.center().y).abs() < 12.)
        .map(|(_, r)| r.center())
        .expect("the close button");
    h.click_at(close);
    h.frames(3);
    assert!(h.app.overlay.transient_summary.is_none());
    for id in [saved_tab, a, b] {
        assert!(h.app.c.tabs.iter().any(|t| t.id == id));
    }
    Ok(())
}

/// Bruno's Window menu (Electron's role labels): Minimize and Close
/// Window, which asks like any close; View's role labels too; Shift+F11
/// is not F11.
#[test]
fn window_menu_and_exact_accelerators() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _request, _) = opened(dir.path(), "/ping")?;
    let glyph = super::smoke_tests::glyph(Icon::Menu);
    h.click(&glyph);
    let view = h.wait_for("View");
    let window = h.wait_for("Window");
    let help = h.wait_for("Help");
    assert!(view.top() < window.top() && window.top() < help.top());
    h.hover(window.center());
    h.click_at(window.center());
    let minimize = h.wait_for("Minimize");
    let close = h.wait_for("Close Window");
    assert!(minimize.top() < close.top());
    h.hover(minimize.center());
    let press = |pressed| egui::Event::PointerButton {
        pos: minimize.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.step_events_commands(vec![press(true)]);
    let commands = h.step_events_commands(vec![press(false)]);
    assert!(
        commands.contains(&egui::ViewportCommand::Minimized(true)),
        "{commands:?}"
    );
    h.key(egui::Key::Escape, egui::Modifiers::NONE);
    h.frames(2);
    let key = |modifiers| egui::Event::Key {
        key: egui::Key::F11,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let commands = h.step_events_commands(vec![key(egui::Modifiers::SHIFT)]);
    assert!(!commands
        .iter()
        .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(_))));
    let commands = h.step_events_commands(vec![key(egui::Modifiers::NONE)]);
    assert!(commands
        .iter()
        .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(_))));
    Ok(())
}

/// "See here" scrolls the not-loaded card to the top once; the flag is
/// not kept and no repaint is asked for after it.
#[test]
fn see_here_scrolls_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, root) = many(dir.path())?;
    for i in 0..30 {
        fs::write(root.join(format!("x{i:02}.bru")), "meta {\n  name: x\n")?;
    }
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| {
        h.app.c.scan.is_none() && h.app.c.validity.is_none()
    });
    assert_eq!(h.app.c.sidebar.tree.invalid.len(), 31);
    let i = h.app.collection_index(&root).unwrap();
    h.app.overlay.scroll_to_not_loaded = true;
    h.app.activate(i);
    h.app.root_command(&ctx, crate::sidebar::Command::Settings);
    h.app.c.collection_section = collection::Section::Overview;
    h.frames(3);
    assert!(!h.app.overlay.scroll_to_not_loaded && h.app.overlay.not_loaded_offset.is_none());
    let card = h.wait_for("Following requests were not loaded");
    assert!(card.top() < 200., "{card:?}");
    Ok(())
}
