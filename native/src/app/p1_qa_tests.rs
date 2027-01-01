//! P0/P1 QA: adversarial checks of the batch's user-visible changes
//! against Bruno (dotenv build f522d89): input while a scan holds the app
//! (D53②), the narrow-window layout, Cmd/Ctrl+N targets, the sections'
//! defaults, the HTTP body menu, the quit question for every kind of
//! unsaved item, and the tab strip's single close and reveal.
use super::smoke_tests::{find_in, glyph, in_sidebar, primary, Harness, LinkedDir};
use super::*;
use egui::Event;
use std::fs;

fn request(name: &str, seq: usize) -> String {
    format!(
        "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: http://example.test/{name}\n  body: none\n  auth: none\n}}\n"
    )
}

/// A BRU collection `api`: `top`, a folder `users` holding `list`, a
/// WebSocket `Socket`, a gRPC `Call` and a `Local` environment.
fn tree(dir: &Path) -> Result<PathBuf> {
    let root = dir.join("api");
    fs::create_dir_all(root.join("users"))?;
    fs::create_dir_all(root.join("environments"))?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    fs::write(root.join("top.bru"), request("top", 1))?;
    fs::write(
        root.join("users").join("folder.bru"),
        "meta {\n  name: users\n  seq: 2\n}\n",
    )?;
    fs::write(root.join("users").join("list.bru"), request("list", 1))?;
    crate::ws::create_request_file(&root.join("socket.bru"), "Socket", "ws://127.0.0.1:9/a")?;
    crate::grpc::create_request_file(&root.join("call.bru"), "Call", "grpc://127.0.0.1:9")?;
    for (name, seq) in [("socket.bru", 3), ("call.bru", 4)] {
        let path = root.join(name);
        let text = fs::read_to_string(&path)?;
        fs::write(&path, text.replace("seq: 1", &format!("seq: {seq}")))?;
    }
    fs::write(
        root.join("environments").join("Local.bru"),
        "vars {\n  host: one\n}\n",
    )?;
    Ok(bruno_files::paths::canonical(&root)?)
}

fn opened(root: &Path) -> Result<Harness> {
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.to_owned());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.wait_for("top");
    Ok(h)
}

fn row(h: &Harness, name: &str) -> Option<Rect> {
    h.painted
        .iter()
        .rev()
        .find(|(t, r)| t == name && in_sidebar(*r) && r.top() > 100.)
        .map(|(_, r)| *r)
}

fn open_row(h: &mut Harness, name: &str, path: &Path) {
    let at = row(h, name).unwrap();
    h.click_at(at.center());
    h.until("the tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
    h.frames(3);
}

/// A key press and release in two frames, not waiting for any scan (a
/// user types on through the spinner).
fn press_now(h: &mut Harness, key: Key, modifiers: Modifiers) {
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    h.step(vec![event(true)]);
    h.step(vec![event(false)]);
}

fn url_box(h: &mut Harness) -> Rect {
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    h.wait_for(&url)
}

/// Click into the URL box and put the cursor at its end.
fn focus_url(h: &mut Harness) {
    let at = url_box(h);
    h.click_at(at.center());
    h.key(Key::End, Modifiers::NONE);
}

fn idle(h: &mut Harness) -> bool {
    h.app.files_idle() && h.app.c.scan.is_none()
}

// ---- input while a scan holds the app (D53②) -----------------------------

/// Bruno never blocks typing while it saves or its watcher updates the
/// tree: the letters typed right after Cmd/Ctrl+S land in the URL box,
/// and the box keeps the focus.
#[test]
fn keys_typed_right_after_a_save_reach_the_url() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    focus_url(&mut h);
    h.type_text("/a");
    h.frames(2);
    assert_eq!(h.app.c.tabs[h.app.c.active].request.url, format!("{url}/a"));
    press_now(&mut h, Key::S, primary());
    for letter in ["b", "c"] {
        h.step(vec![Event::Text(letter.into())]);
    }
    h.until("the save and its rescan", idle);
    h.frames(3);
    // Typing on once the spinner is gone.
    h.step(vec![Event::Text("d".into())]);
    h.frames(2);
    assert!(fs::read_to_string(&top)?.contains("example.test/top/a"));
    assert_eq!(
        h.app.c.tabs[h.app.c.active].request.url,
        format!("{url}/abcd"),
        "typed letters were lost"
    );
    Ok(())
}

/// Hold the active collection in a scan that never lands: a rescan
/// (`first` false, as after a save, a Refresh or a file change) or a
/// first load.
fn hold_scan(h: &mut Harness, first: bool) {
    h.app.c.scan = Some(u64::MAX);
    h.app.c.scan_first = first;
}

/// A rescan holds nothing back (D53②): letters, Cmd/Ctrl+S, a paste and
/// a click all land while it runs, and the URL box keeps the focus. The
/// letters typed while the save is written keep the tab unsaved.
#[test]
fn input_during_a_rescan_lands() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    focus_url(&mut h);
    h.type_text("/a");
    h.frames(2);
    hold_scan(&mut h, false);
    assert!(!h.app.scan_holds() && !h.app.shortcuts_held());
    press_now(&mut h, Key::S, primary());
    for letter in ["b", "c"] {
        h.step(vec![Event::Text(letter.into())]);
    }
    h.step(vec![Event::Paste("d".into())]);
    h.frames(2);
    assert_eq!(
        h.app.c.tabs[h.app.c.active].request.url,
        format!("{url}/abcd")
    );
    assert!(
        h.ctx.memory(|m| m.focused().is_some()),
        "the URL box lost the focus"
    );
    h.until("the save", |h| h.app.files_idle());
    let saved = fs::read_to_string(&top)?;
    assert!(saved.contains("example.test/top/a"), "{saved}");
    assert!(!saved.contains("example.test/top/abcd"), "{saved}");
    let tab = &h.app.c.tabs[h.app.c.active];
    assert!(tab.dirty, "letters typed during the save are unsaved");
    assert_eq!(tab.request.url, format!("{url}/abcd"));
    // A second Cmd/Ctrl+S, while the save's own rescan runs, writes the
    // rest.
    hold_scan(&mut h, false);
    press_now(&mut h, Key::S, primary());
    h.until("the second save", |h| h.app.files_idle());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    assert!(fs::read_to_string(&top)?.contains("example.test/top/abcd"));
    assert!(!h.app.c.tabs[h.app.c.active].dirty);
    // A click in the sidebar during a rescan opens the request.
    let ctx = h.ctx.clone();
    h.app.rescan(&ctx);
    hold_scan(&mut h, false);
    let at = row(&h, "Socket").unwrap();
    h.hover(at.center());
    for pressed in [true, false] {
        h.step(vec![Event::PointerButton {
            pos: at.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    h.until("the clicked request", |h| h.app.c.page == Page::WebSocket);
    h.app.c.scan = None;
    Ok(())
}

/// A first load still holds the app back: neither the keys typed nor
/// Cmd/Ctrl+S reach the page behind it.
#[test]
fn a_first_load_holds_keys_and_shortcuts() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    focus_url(&mut h);
    h.type_text("/a");
    h.frames(2);
    let before = fs::read_to_string(&top)?;
    hold_scan(&mut h, true);
    assert!(h.app.scan_holds() && h.app.shortcuts_held());
    press_now(&mut h, Key::S, primary());
    h.step(vec![Event::Text("b".into())]);
    h.step(vec![Event::Paste("c".into())]);
    h.frames(3);
    assert!(h.app.files_idle(), "Cmd/Ctrl+S fired during the first load");
    assert_eq!(fs::read_to_string(&top)?, before);
    assert_eq!(h.app.c.tabs[h.app.c.active].request.url, format!("{url}/a"));
    h.app.c.scan = None;
    Ok(())
}

/// Auto-save writes without a rescan: typing goes on in the same box
/// after it saved, nothing typed is lost and the file gets it all.
#[test]
fn auto_save_keeps_the_focus_and_every_letter() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    h.app.prefs.app.auto_save = crate::prefs::AutoSave {
        enabled: true,
        interval: 500,
    };
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    focus_url(&mut h);
    h.step(vec![Event::Text("/a".into())]);
    h.until("the auto-save", |h| {
        !h.app.c.tabs[h.app.c.active].dirty
            && fs::read_to_string(&top).is_ok_and(|t| t.contains("example.test/top/a"))
    });
    assert!(!h.app.scan_holds(), "auto-save started a scan");
    h.step(vec![Event::Text("b".into())]);
    h.frames(2);
    assert_eq!(
        h.app.c.tabs[h.app.c.active].request.url,
        format!("{url}/ab")
    );
    h.until("the second auto-save", |_| {
        fs::read_to_string(&top).is_ok_and(|t| t.contains("example.test/top/ab"))
    });
    Ok(())
}

/// Save All in Workspace (Alt+Shift+S) rescans afterwards: an edit made
/// through the keyboard right after it is not lost from the draft that
/// was saved, and the saved file holds what was typed before.
#[test]
fn save_all_then_rescan_keeps_the_saved_text() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    focus_url(&mut h);
    h.type_text("/x");
    h.frames(2);
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.frames(1);
    h.key(Key::S, alt_shift);
    h.until("the save all", |h| {
        idle(h) && !h.app.has_collection_drafts()
    });
    assert!(fs::read_to_string(&top)?.contains("example.test/top/x"));
    // The tab still shows what was saved (the rescan did not reload an
    // older copy).
    assert!(h.app.c.tabs[h.app.c.active].request.url.ends_with("/top/x"));
    Ok(())
}

/// A rescan of a collection whose folder went away ends; the app is not
/// held behind the overlay for good.
#[test]
fn a_rescan_of_a_missing_folder_lets_the_app_go() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let moved = dir.path().join("api-moved");
    fs::rename(&root, &moved)?;
    let ctx = h.ctx.clone();
    h.app.rescan(&ctx);
    // A rescan holds nothing back (only a first load does, D53②).
    assert!(h.app.c.scan.is_some() && !h.app.scan_holds());
    h.until("the scan to end", |h| h.app.c.scan.is_none());
    // The pointer works again: the Collections header folds.
    let header = find_in(&h, "Collections", in_sidebar).unwrap();
    h.click_at(header.center());
    h.frames(2);
    assert!(h.app.shell.section_collapsed);
    fs::rename(&moved, &root)?;
    Ok(())
}

/// The quit question still answers while a scan runs (the overlay gives
/// way to it): Cancel keeps the draft, the app open.
#[test]
fn quit_during_a_scan_is_answerable() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/draft".into();
    h.app.c.tabs[active].dirty = true;
    // Hold the scan (a big collection) while the window is closed.
    let ctx = h.ctx.clone();
    h.app.rescan(&ctx);
    h.request_close();
    h.frames(1);
    assert!(h.shows("Hold on.."), "{:?}", h.painted_texts());
    assert!(!h.app.scan_holds(), "the overlay must give way");
    let cancel = h
        .painted
        .iter()
        .rev()
        .find(|(t, _)| t == "Cancel")
        .map(|(_, r)| *r)
        .unwrap();
    // Straight away, without waiting for the scan.
    h.hover(cancel.center());
    let press = |pressed| Event::PointerButton {
        pos: cancel.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.step(vec![press(true)]);
    h.step(vec![press(false)]);
    h.frames(2);
    assert!(h.app.confirm.is_none());
    assert!(!h.app.quitting);
    h.until("the scan", idle);
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.dirty && t.request.url == "http://example.test/draft"));
    Ok(())
}

// ---- narrow window (RQ-037) ----------------------------------------------

/// One frame of the real app in a window `width` wide.
fn step_sized(h: &mut Harness, width: f32, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 820.))),
        events,
        ..Default::default()
    };
    let mut frame = eframe::Frame::_new_kittest();
    let app = &mut h.app;
    let output = h
        .ctx
        .run(input, |ctx| eframe::App::update(app, ctx, &mut frame));
    h.painted = super::b16_qa_tests::texts(&output);
}

/// Bruno keeps side by side however narrow the window, and a window
/// that narrows floors the request pane at MIN_LEFT_PANE_WIDTH (350 px),
/// taking the room from the response.
#[test]
fn a_narrow_window_keeps_both_panes_usable() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    h.app.stacked = false;
    for width in [900., 700., 560.] {
        for _ in 0..6 {
            step_sized(&mut h, width, vec![]);
        }
        let side =
            egui::containers::panel::PanelState::load(&h.ctx, egui::Id::new("response-side"))
                .expect("side by side")
                .rect;
        assert!(side.right() <= width + 0.5, "{width}: {side:?}");
        let send = h
            .painted
            .iter()
            .find(|(t, r)| t == "Send" && !in_sidebar(*r))
            .map(|(_, r)| *r);
        let send = send.unwrap_or_else(|| panic!("{width}: no Send {:?}", h.painted));
        assert!(
            send.right() <= width,
            "{width}: Send {send:?} off the screen"
        );
        // The request pane keeps room left of the response pane.
        let params = find_in(&h, "Params", |r| !in_sidebar(r)).expect("the request tabs");
        assert!(
            params.right() < side.left() && side.left() - params.left() >= 280.,
            "{width}: request pane squeezed: Params {params:?}, response {side:?}"
        );
        assert!(!h.app.stacked);
    }
    Ok(())
}

/// The layout is the app's (Preferences > Display), not a collection's:
/// reopening a collection leaves it as the user last set it.
#[test]
fn reopening_a_collection_keeps_the_layout() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    for stacked in [true, false] {
        let mut h = opened(&root)?;
        open_row(&mut h, "top", &top);
        h.app.stacked = !stacked;
        h.frames(3);
        h.app.remove_now(&root);
        h.frames(2);
        h.app.stacked = stacked;
        h.frames(2);
        let ctx = h.ctx.clone();
        h.app.request_open(&ctx, root.clone());
        h.until("the collection again", |h| {
            h.app.c.scan.is_none() && h.app.c.root.as_deref() == Some(root.as_path())
        });
        h.until("its tab", |h| {
            h.app.c.tabs[h.app.c.active].path() == Some(top.as_path())
        });
        h.frames(3);
        assert_eq!(h.app.stacked, stacked);
        assert_eq!(h.app.prefs.app.layout.stacked(), stacked);
    }
    Ok(())
}

// ---- Cmd/Ctrl+N (SH-221 / RQ-034) ---------------------------------------

fn new_request_dir(h: &Harness) -> Option<PathBuf> {
    match &h.app.dialog {
        Some(super::items::Dialog::NewRequest { dir, .. }) => Some(dir.clone()),
        _ => None,
    }
}

/// resolveNewRequestTarget: Folder Settings → that folder; an untitled
/// request → the collection root; a WebSocket page → its folder.
#[test]
fn new_request_shortcut_targets_like_resolve_new_request_target() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let users = root.join("users");
    let mut h = opened(&root)?;
    let ctx = h.ctx.clone();
    // Folder Settings of users.
    h.app.open_folder_settings(users.clone(), None);
    h.frames(3);
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.key(Key::N, primary());
    h.frames(2);
    assert_eq!(new_request_dir(&h), Some(users.clone()));
    h.app.dialog = None;
    h.frames(2);
    // An untitled request: the root.
    h.app.new_tab();
    h.frames(2);
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.key(Key::N, primary());
    h.frames(2);
    assert_eq!(new_request_dir(&h), Some(root.clone()));
    h.app.dialog = None;
    h.frames(2);
    // A WebSocket request at the root.
    h.app.open(&ctx, &root.join("socket.bru"));
    h.until("the page", |h| {
        h.app.files_idle() && h.app.c.page == Page::WebSocket
    });
    h.frames(2);
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.key(Key::N, primary());
    h.frames(2);
    assert_eq!(new_request_dir(&h), Some(root.clone()));
    Ok(())
}

/// SH-221 / RQ-034: with a sidebar request row focused, Cmd/Ctrl+N does
/// nothing (Bruno's row keeps the keys); on a folder row it opens New
/// Request there.
#[test]
fn new_request_shortcut_on_a_focused_request_row_does_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    let ctx = h.ctx.clone();
    open_row(&mut h, "top", &top);
    // A click on the row gives it the focus (again, once its tab is open
    // and the editor has settled).
    h.until("the row focused", |h| {
        if h.app.shell.focused(&ctx).is_some() {
            return true;
        }
        let at = row(h, "top").unwrap();
        h.click_at(at.center());
        h.frames(2);
        h.app.shell.focused(&ctx).is_some()
    });
    let focused = h.app.shell.focused(&ctx);
    assert_eq!(focused, Some((top.clone(), false)), "the row has the focus");
    let tabs = h.app.c.tabs.len();
    h.key(Key::N, primary());
    h.frames(2);
    assert!(new_request_dir(&h).is_none(), "New Request opened");
    assert_eq!(h.app.c.tabs.len(), tabs);
    Ok(())
}

/// Cmd/Ctrl+S on the blank tab left once the last tab closes does
/// nothing: there is no request to save.
#[test]
fn save_shortcut_on_the_blank_tab_after_the_last_close_does_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let ids: Vec<u64> = h.app.c.tabs.iter().map(|t| t.id).collect();
    h.app.close_now(&ids, false);
    h.frames(2);
    assert_eq!(h.app.c.tabs.len(), 1);
    assert!(h.app.c.tabs[0].empty());
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.app.c.page = Page::Requests;
    h.frames(1);
    h.key(Key::S, primary());
    h.frames(3);
    assert!(
        h.app.untitled.is_none(),
        "Save Request opened for the blank tab"
    );
    assert!(h.app.files_idle());
    // A new request made with "+" still asks where it goes.
    h.app.new_tab();
    h.frames(2);
    h.key(Key::S, primary());
    h.frames(2);
    assert!(h.app.untitled.is_some(), "the Save Request modal");
    Ok(())
}

// ---- sections (SH-044) ---------------------------------------------------

/// Bruno's accordion state lives in the window: API Specs and Mock
/// Servers start folded on every start, whatever the last session did.
#[test]
fn spec_and_mock_sections_start_folded_after_a_restart() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    {
        let mut h = opened(&root)?;
        let mocks = h.wait_for("Mock Servers");
        h.click_at(mocks.center());
        h.frames(2);
        assert!(!h.app.mocks.collapsed);
        // Still open after another frame and a collection fold.
        let header = find_in(&h, "Collections", in_sidebar).unwrap();
        h.click_at(header.center());
        h.frames(2);
        assert!(!h.app.mocks.collapsed && h.app.shell.section_collapsed);
        h.app.store();
    }
    let h = Harness::new()?;
    assert!(h.app.api_specs.collapsed && h.app.mocks.collapsed);
    assert!(!h.app.shell.section_collapsed, "Collections opens");
    Ok(())
}

// ---- HTTP body menu (MS-329 / RQ-073) --------------------------------------

/// The Body mode menu of an HTTP request has Bruno's groups and no
/// GraphQL entry.
#[test]
fn body_mode_menu_has_no_graphql() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let url = url_box(&mut h);
    let body = find_in(&h, "Body", |r| !in_sidebar(r) && r.top() > url.bottom()).unwrap();
    h.click_at(body.center());
    h.frames(2);
    let mode = find_in(&h, "No Body", |r| !in_sidebar(r) && r.top() > url.bottom())
        .expect("the mode menu");
    h.click_at(mode.center());
    h.frames(3);
    for label in [
        "Form",
        "Multipart Form",
        "Form URL Encoded",
        "Raw",
        "JSON",
        "XML",
        "TEXT",
        "SPARQL",
    ] {
        assert!(h.find(label).is_some(), "{label}: {:?}", h.painted_texts());
    }
    assert!(!h.shows("GraphQL"), "{:?}", h.painted_texts());
    // The Other group is below the menu's fold: scrolled to, it follows
    // SPARQL with no GraphQL in between.
    let sparql = h.find("SPARQL").unwrap();
    let binary = h.scroll_to("File / Binary", sparql.center());
    assert!(binary.top() > h.find("SPARQL").map_or(0., |r| r.top()));
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    // A GraphQL request's Body shows no mode menu at all.
    h.app.new_transient("GraphQL");
    let active = h.app.c.active;
    h.app.c.tabs[active].section = crate::editor::Section::Body;
    h.frames(4);
    assert_eq!(h.app.c.tabs[active].request.body_type, "graphql");
    // "GraphQL" names the section's own tab only, never a mode menu.
    let graphql = h
        .painted
        .iter()
        .filter(|(t, r)| t == "GraphQL" && !in_sidebar(*r) && r.top() > 120.)
        .count();
    assert_eq!(graphql, 1, "{:?}", h.painted);
    for label in ["No Body", "Multipart Form", "JSON", "Form URL Encoded"] {
        assert!(
            find_in(&h, label, |r| !in_sidebar(r) && r.top() > 120.).is_none(),
            "{label}: {:?}",
            h.painted
        );
    }
    Ok(())
}

// ---- quit (SH-030) -------------------------------------------------------

/// A global .env draft, as the workspace's .env editor keeps it.
fn dirty_global_dotenv(app: &mut App) {
    let mut doc = crate::dotenvrows::Doc::new(".env", String::new(), true);
    doc.raw = "TOKEN=draft\n".into();
    app.global.dotenv.doc = Some(doc);
    assert!(app.global.dirty());
}

struct Drafts {
    top: PathBuf,
    socket: PathBuf,
    call: PathBuf,
    env: PathBuf,
}

/// Drafts of an HTTP request, a WebSocket and a gRPC request with files,
/// and of the Local environment.
fn make_drafts(h: &mut Harness, root: &Path) -> Result<Drafts> {
    let ctx = h.ctx.clone();
    let top = root.join("top.bru");
    let socket = root.join("socket.bru");
    let call = root.join("call.bru");
    open_row(h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/top-edited".into();
    h.app.c.tabs[active].dirty = true;
    h.app.open(&ctx, &socket);
    h.until("the socket", |h| {
        h.app.files_idle() && h.app.c.page == Page::WebSocket
    });
    h.app.c.ws.doc.edit_url("ws://127.0.0.1:9/edited");
    h.app.open(&ctx, &call);
    h.until("the call", |h| {
        h.app.files_idle() && h.app.c.page == Page::Grpc
    });
    h.app.c.grpc.doc.edit_url("grpc://127.0.0.1:19");
    let mut env = bruno_files::EnvironmentDocument::open(root, "Local.bru")?;
    for (_, field) in env.variables_mut() {
        field.value = "two".into();
    }
    assert!(env.is_dirty());
    h.app.c.env_editor.doc = Some(env);
    h.app.c.page = Page::Requests;
    h.frames(2);
    assert!(h.app.c.ws.is_dirty() && h.app.c.grpc.dirty() && h.app.c.env_editor.dirty());
    Ok(Drafts {
        top,
        socket,
        call,
        env: root.join("environments").join("Local.bru"),
    })
}

fn ask_quit(h: &mut Harness) {
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    h.wait_for("Hold on..");
}

fn click_last(h: &mut Harness, text: &str) {
    let at = h
        .painted
        .iter()
        .rev()
        .find(|(t, _)| t == text)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("{text}: {:?}", h.painted));
    h.click_at(at.center());
}

/// Every kind is listed with Bruno's prefix and the request's method;
/// Cancel keeps everything as it was and the app open.
#[test]
fn quit_lists_every_kind_and_cancel_keeps_them() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let d = make_drafts(&mut h, &root)?;
    h.app.new_tab();
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/new".into();
    h.app.c.tabs[active].dirty = true;
    dirty_global_dotenv(&mut h.app);
    h.frames(2);
    let before: Vec<String> = [&d.top, &d.socket, &d.call, &d.env]
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    ask_quit(&mut h);
    for text in [
        "Request: top",
        "Request: Untitled",
        "Request: Socket",
        "Request: Call",
        "Collection Environment: ",
        "Global Environment: .env",
        "Save All",
    ] {
        assert!(h.shows(text), "{text}: {:?}", h.painted_texts());
    }
    // "following 6 items?"
    assert!(h.find("6").is_some(), "{:?}", h.painted_texts());
    assert!(h.find("WS").is_some() && h.find("gRPC").is_some());
    click_last(&mut h, "Cancel");
    h.frames(2);
    assert!(h.app.confirm.is_none() && !h.app.quitting);
    let after: Vec<String> = [&d.top, &d.socket, &d.call, &d.env]
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    assert_eq!(before, after);
    assert!(h.app.c.ws.is_dirty() && h.app.c.grpc.dirty() && h.app.c.env_editor.dirty());
    assert!(h.app.global.dirty());
    assert_eq!(h.app.c.tabs.iter().filter(|t| t.dirty).count(), 2);
    Ok(())
}

/// Escape is the quit question's Cancel.
#[test]
fn escape_cancels_the_quit_question() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    make_drafts(&mut h, &root)?;
    ask_quit(&mut h);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    assert!(h.app.confirm.is_none() && !h.app.quitting);
    assert!(!h.shows("Hold on.."));
    assert!(h.app.c.ws.is_dirty());
    Ok(())
}

/// Don't Save quits and writes nothing.
#[test]
fn quit_dont_save_quits_and_writes_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let d = make_drafts(&mut h, &root)?;
    let before: Vec<String> = [&d.top, &d.socket, &d.call, &d.env]
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    ask_quit(&mut h);
    click_last(&mut h, "Don't Save");
    h.until("the quit", |h| h.app.quitting);
    let after: Vec<String> = [&d.top, &d.socket, &d.call, &d.env]
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    assert_eq!(before, after);
    Ok(())
}

/// Save All writes the HTTP, WebSocket and gRPC requests and the
/// environment, then quits.
#[test]
fn quit_save_all_writes_every_kind_and_quits() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let d = make_drafts(&mut h, &root)?;
    ask_quit(&mut h);
    click_last(&mut h, "Save All");
    h.until("the quit", |h| h.app.quitting);
    assert!(fs::read_to_string(&d.top)?.contains("example.test/top-edited"));
    assert!(fs::read_to_string(&d.socket)?.contains("ws://127.0.0.1:9/edited"));
    assert!(fs::read_to_string(&d.call)?.contains("grpc://127.0.0.1:19"));
    assert!(fs::read_to_string(&d.env)?.contains("host: two"));
    Ok(())
}

/// An unsaved new request stops the quit: Save Request asks where it
/// goes (Bruno's transient save), the other drafts are written.
#[test]
fn quit_save_all_with_a_new_request_asks_and_stays() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let top = root.join("top.bru");
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/top-edited".into();
    h.app.c.tabs[active].dirty = true;
    h.app.new_tab();
    let active = h.app.c.active;
    h.app.c.tabs[active].dirty = true;
    h.frames(2);
    ask_quit(&mut h);
    click_last(&mut h, "Save All");
    // The request file is written in the background first, so the
    // Save Request modal can take a few frames on a slow runner.
    h.until("the Save Request modal", |h| {
        h.app.untitled.is_some() || h.app.quitting
    });
    assert!(!h.app.quitting);
    assert!(h.app.untitled.is_some(), "the Save Request modal");
    h.until("the saves", idle);
    assert!(fs::read_to_string(&top)?.contains("example.test/top-edited"));
    Ok(())
}

/// Bruno saves a new (transient) WebSocket request on quit's Save All
/// through Save Request, like any transient request. Here it is listed,
/// but Save All only says to save it on its own page.
#[test]
fn quit_save_all_offers_to_save_a_new_websocket_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let target = root.join("new-socket.bru");
    let answer = target.clone();
    crate::picker::fake_save_files(&h.ctx, move || Some(answer.clone()));
    let mut doc = crate::ws::Document::default();
    doc.edit_url("ws://127.0.0.1:9/new");
    h.app.c.ws.doc = doc;
    h.frames(2);
    ask_quit(&mut h);
    assert!(h.find("WS").is_some(), "{:?}", h.painted_texts());
    click_last(&mut h, "Save");
    h.until("the file", |h| {
        target.is_file() || !h.app.toasts.texts().is_empty()
    });
    h.frames(5);
    assert!(target.is_file(), "toasts: {:?}", h.app.toasts.texts());
    Ok(())
}

/// SH-030's row says Save saves the global environment: a global .env
/// draft listed as "Global Environment: .env" is written too.
#[test]
fn quit_save_all_writes_a_global_dotenv_draft() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    // A workspace's own .env (the default workspace has none).
    let globals = dir.path().join("workspace");
    fs::create_dir_all(&globals)?;
    h.app.global.root = Some(bruno_files::paths::canonical(&globals)?);
    h.app.global.default = false;
    dirty_global_dotenv(&mut h.app);
    h.frames(2);
    ask_quit(&mut h);
    assert!(h.shows("Global Environment: .env"));
    click_last(&mut h, "Save");
    h.until("the quit", |h| h.app.quitting);
    assert!(!h.app.global.dirty(), "toasts: {:?}", h.app.toasts.texts());
    assert!(fs::read_to_string(globals.join(".env"))?.contains("TOKEN=draft"));
    Ok(())
}

/// Inspect on an example row goes to that example's tab; on an
/// environment row, to the collection's Environments.
#[test]
fn quit_inspect_goes_to_the_example_and_the_environments() -> Result<()> {
    use super::quit_dialog::Inspect;
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let top = root.join("top.bru");
    for name in ["first", "second"] {
        let example = bruno_files::Example {
            name: name.into(),
            ..Default::default()
        };
        let page =
            crate::example_page::ExamplePage::new(top.clone(), 0, "top".into(), example, true);
        h.app.c.examples.push(page);
    }
    h.app.c.examples[1].draft.description = "unsaved".into();
    assert!(!h.app.c.examples[0].dirty() && h.app.c.examples[1].dirty());
    let mut env = bruno_files::EnvironmentDocument::open(&root, "Local.bru")?;
    for (_, field) in env.variables_mut() {
        field.value = "two".into();
    }
    h.app.c.env_editor.doc = Some(env);
    assert!(h.app.c.env_editor.dirty());
    let items = h.app.quit_items();
    let example = items
        .iter()
        .find_map(|i| match &i.inspect {
            Some(target @ Inspect::Example(..)) => Some(target.clone()),
            _ => None,
        })
        .expect("the example row");
    assert!(example == Inspect::Example(root.clone(), 1));
    let environments = items
        .iter()
        .find(|i| i.prefix == "Collection Environment: ")
        .and_then(|i| i.inspect.clone())
        .expect("the environment row");
    h.app.c.active_example = 0;
    h.app.inspect(example);
    assert_eq!(h.app.c.page, Page::Example);
    assert_eq!(h.app.c.active_example, 1);
    h.app.inspect(environments);
    assert_eq!(h.app.c.page, Page::Overview);
    assert!(h.app.c.collection_section == super::collection::Section::Environments);
    Ok(())
}

/// Quit's Save All writes request files off the UI thread and quits only
/// once they have landed.
#[test]
fn quit_save_all_waits_for_the_background_writes() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/background".into();
    h.app.c.tabs[active].dirty = true;
    let ctx = h.ctx.clone();
    h.app.save_and_quit(&ctx);
    assert_eq!(h.app.saves, 1, "the write runs off the UI thread");
    assert!(!h.app.quitting, "quit waits for the write");
    h.until("the quit", |h| h.app.quitting);
    assert!(fs::read_to_string(&top)?.contains("example.test/background"));
    Ok(())
}

/// A write that fails (here the file changed on disk since it was read)
/// keeps the app open with the draft.
#[test]
fn quit_save_all_stays_open_when_a_write_fails() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/mine".into();
    h.app.c.tabs[active].dirty = true;
    fs::write(&top, request("top", 7))?;
    let ctx = h.ctx.clone();
    h.app.save_and_quit(&ctx);
    h.until("the write", |h| h.app.files_idle());
    h.frames(5);
    assert!(!h.app.quitting);
    assert!(h.app.stale_save.is_some(), "the stale question");
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.dirty && t.request.url.ends_with("/mine")));
    Ok(())
}

// ---- tab strip (RQ-005 / RQ-006 / RQ-009) ----------------------------------

fn tab_chip(h: &Harness, name: &str) -> Option<Rect> {
    find_in(h, name, |r| {
        !in_sidebar(r) && r.top() < 120. && r.top() > 36.
    })
}

/// The tab's context menu Close asks with ConfirmRequestClose; Close
/// Others with one dirty tab among the others uses the list instead.
#[test]
fn context_menu_close_and_close_others_ask_the_right_question() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let list = root.join("users").join("list.bru");
    let mut h = opened(&root)?;
    let ctx = h.ctx.clone();
    h.app.pin_tab(&ctx, &top);
    h.until("top", |h| {
        idle(h) && h.app.c.tabs.iter().any(|t| t.path() == Some(top.as_path()))
    });
    h.app.pin_tab(&ctx, &list);
    h.until("list", |h| {
        idle(h)
            && h.app
                .c
                .tabs
                .iter()
                .any(|t| t.path() == Some(list.as_path()))
    });
    for tab in &mut h.app.c.tabs {
        if tab.path() == Some(top.as_path()) {
            tab.dirty = true;
        }
    }
    h.frames(3);
    let chip = tab_chip(&h, "top").expect("top's tab");
    h.click_with(chip.center(), egui::PointerButton::Secondary);
    h.frames(2);
    for label in [
        "New Request",
        "Clone Request",
        "Revert Changes",
        "Close",
        "Close Others",
        "Close to the Left",
        "Close to the Right",
        "Close Saved",
        "Close All",
    ] {
        assert!(h.find(label).is_some(), "{label}: {:?}", h.painted_texts());
    }
    h.click("Close");
    h.wait_for("You have unsaved changes in request ");
    click_last(&mut h, "Cancel");
    h.frames(2);
    assert!(h.app.c.tabs.iter().any(|t| t.path() == Some(top.as_path())));
    // Close Others from list's tab: top (dirty) is among the others.
    let chip = tab_chip(&h, "list").expect("list's tab");
    h.click_with(chip.center(), egui::PointerButton::Secondary);
    h.frames(2);
    h.click("Close Others");
    h.frames(2);
    assert!(
        !h.shows("You have unsaved changes in request "),
        "{:?}",
        h.painted_texts()
    );
    assert!(h.shows("Do you want to save"), "{:?}", h.painted_texts());
    click_last(&mut h, "Cancel");
    h.frames(2);
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.path() == Some(top.as_path()) && t.dirty));
    Ok(())
}

/// A click on an inactive tab only focuses it (Bruno reveals only an
/// already active tab): the sidebar folder stays folded.
#[test]
fn a_click_on_an_inactive_tab_does_not_reveal() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let list = root.join("users").join("list.bru");
    let users = root.join("users");
    let mut h = opened(&root)?;
    let ctx = h.ctx.clone();
    h.app.pin_tab(&ctx, &list);
    h.until("list", |h| {
        idle(h)
            && h.app
                .c
                .tabs
                .iter()
                .any(|t| t.path() == Some(list.as_path()))
    });
    h.app.pin_tab(&ctx, &top);
    h.until("top", |h| {
        idle(h) && h.app.c.tabs[h.app.c.active].path() == Some(top.as_path())
    });
    h.frames(2);
    h.app.c.sidebar.collapse_all();
    h.app.c.sidebar.expand_collection();
    h.frames(2);
    assert!(h.app.c.sidebar.is_closed(&users));
    let chip = tab_chip(&h, "list").expect("list's tab");
    h.click_at(chip.center());
    h.frames(3);
    assert_eq!(h.app.c.tabs[h.app.c.active].path(), Some(list.as_path()));
    assert!(
        h.app.c.sidebar.is_closed(&users),
        "revealed on the first click"
    );
    // The second click (now active) reveals.
    let chip = tab_chip(&h, "list").expect("list's tab");
    h.click_at(chip.center());
    h.frames(3);
    assert!(!h.app.c.sidebar.is_closed(&users));
    Ok(())
}

/// The left chevron scrolls back; neither scrolls past the ends.
#[test]
fn tab_chevrons_scroll_both_ways_within_the_ends() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    for i in 0..14 {
        fs::write(
            root.join(format!("r{i:02}.bru")),
            request(&format!("req {i:02}"), 10 + i),
        )?;
    }
    let mut h = opened(&root)?;
    let ctx = h.ctx.clone();
    for i in 0..14 {
        let path = root.join(format!("r{i:02}.bru"));
        h.app.pin_tab(&ctx, &path);
        h.until("the tab", |h| {
            idle(h)
                && h.app
                    .c
                    .tabs
                    .iter()
                    .any(|t| t.path() == Some(path.as_path()))
        });
    }
    // Make the first tab active so the strip starts at the left.
    h.app.c.active = 0;
    h.frames(20);
    assert!(h.app.strip.overflow);
    let chevron = |h: &Harness, icon| {
        h.painted
            .iter()
            .rev()
            .find(|(t, r)| *t == glyph(icon) && !in_sidebar(*r) && r.top() < 120. && r.top() > 36.)
            .map(|(_, r)| *r)
    };
    let start = h.app.strip.offset;
    for _ in 0..40 {
        let right = chevron(&h, Icon::ChevronRight).expect("right chevron");
        h.click_at(right.center());
    }
    h.frames(20);
    let far = h.app.strip.offset;
    assert!(far > start, "{start} {far}");
    let right = chevron(&h, Icon::ChevronRight).expect("right chevron");
    h.click_at(right.center());
    h.frames(20);
    assert!(
        (h.app.strip.offset - far).abs() < 1.,
        "scrolled past the end"
    );
    let left = chevron(&h, Icon::ChevronLeft).expect("left chevron");
    h.click_at(left.center());
    h.frames(20);
    assert!(h.app.strip.offset < far, "{far} {}", h.app.strip.offset);
    for _ in 0..60 {
        let left = chevron(&h, Icon::ChevronLeft).expect("left chevron");
        h.click_at(left.center());
    }
    h.frames(20);
    assert!(h.app.strip.offset.abs() < 1., "{}", h.app.strip.offset);
    Ok(())
}

/// A second collection `other` with one request `solo`.
fn other(dir: &Path) -> Result<PathBuf> {
    let root = dir.join("other");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"other","type":"collection"}"#,
    )?;
    fs::write(root.join("solo.bru"), request("solo", 1))?;
    Ok(bruno_files::paths::canonical(&root)?)
}

/// Quit's Save All writes a parked collection's request drafts too.
#[test]
fn quit_save_all_writes_a_parked_collections_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let second = other(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root)?;
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/parked".into();
    h.app.c.tabs[active].dirty = true;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, second.clone());
    h.until("the second collection", |h| {
        idle(h) && h.app.c.root.as_deref() == Some(second.as_path())
    });
    h.frames(2);
    ask_quit(&mut h);
    assert!(h.shows("Request: top"), "{:?}", h.painted_texts());
    click_last(&mut h, "Save");
    h.until("the quit", |h| h.app.quitting);
    assert!(fs::read_to_string(&top)?.contains("example.test/parked"));
    Ok(())
}

/// Bruno's closeWithSave asks where each transient request goes, in
/// every collection. A parked collection's new request only gets the
/// "remaining changes" toast here.
#[test]
fn quit_save_all_asks_for_a_parked_collections_new_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let second = other(dir.path())?;
    let mut h = opened(&root)?;
    h.app.new_tab();
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/new".into();
    h.app.c.tabs[active].dirty = true;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, second.clone());
    h.until("the second collection", |h| {
        idle(h) && h.app.c.root.as_deref() == Some(second.as_path())
    });
    h.frames(2);
    ask_quit(&mut h);
    assert!(h.shows("Request: Untitled"), "{:?}", h.painted_texts());
    click_last(&mut h, "Save");
    h.frames(5);
    assert!(!h.app.quitting);
    assert!(
        h.app.untitled.is_some(),
        "no Save Request; toasts {:?}",
        h.app.toasts.texts()
    );
    Ok(())
}

/// A collection's delete finishes (and stops holding the window) even
/// while its dialog is not drawn.
#[test]
fn a_collection_delete_finishes_without_its_dialog() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root)?;
    let job = std::thread::spawn(|| -> Result<()> { Ok(()) });
    h.app.workspace_ui.deleting = Some((dir.path().join("gone"), job));
    h.app.workspace_ui.dialog = None;
    assert!(h.app.close_busy());
    h.until("the delete", |h| h.app.workspace_ui.deleting.is_none());
    assert!(!h.app.close_busy());
    assert!(h.app.workspace_ui.deleted.is_none());
    Ok(())
}
