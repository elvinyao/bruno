//! B23: invalid request files (InvalidFilesBadge, Overview count and
//! "Following requests were not loaded"), global search, the Search
//! Sidebar shortcut, the app menu's View and Help items, the Support
//! dialog and the Markdown toolbar of Docs editors.
use super::smoke_tests::{collection, primary, Harness, LinkedDir};
use super::*;
use crate::workspace::{check_request, size_label};
use std::fs;

/// A .bru request the parser refuses: its HTTP block never closes.
const BROKEN: &str = "meta {\n  name: Broken\n  seq: 2\n}\n\nget {\n  url: https://x.test\n";

/// `collection` plus `broken.bru` and a folder holding `deep.bru`, both
/// unreadable, opened through the app's own open flow.
fn with_invalid(dir: &Path) -> Result<(Harness, PathBuf)> {
    let (root, _) = collection(dir, "http://127.0.0.1:9/ping")?;
    fs::write(root.join("broken.bru"), BROKEN)?;
    fs::create_dir(root.join("users"))?;
    fs::write(root.join("users/folder.bru"), "meta {\n  name: Users\n}\n")?;
    fs::write(
        root.join("users/deep.bru"),
        BROKEN.replace("Broken", "Deep"),
    )?;
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.validity.is_none() && h.app.c.root.is_some()
    });
    h.wait_for("Ping");
    Ok((h, root))
}

#[test]
fn the_scan_records_request_files_that_fail_to_load() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, request) = collection(dir.path(), "https://x.test")?;
    assert_eq!(check_request(&request), None);
    let broken = root.join("broken.bru");
    fs::write(&broken, BROKEN)?;
    let found = check_request(&broken).expect("the broken file");
    assert_eq!(found.size, BROKEN.len() as u64);
    assert!(!found.message.is_empty());
    // A folder, a missing file and a file from Bruno's size limit on are
    // not checked.
    assert_eq!(check_request(&root), None);
    assert_eq!(check_request(&root.join("missing.bru")), None);
    let big = root.join("big.bru");
    let file = fs::File::create(&big)?;
    file.set_len(crate::workspace::MAX_CHECKED_SIZE)?;
    assert_eq!(check_request(&big), None);
    fs::remove_file(&big)?;
    fs::create_dir(root.join("a"))?;
    fs::write(root.join("a/folder.bru"), "meta {\n  name: A\n}\n")?;
    fs::write(root.join("a/x.bru"), BROKEN)?;
    // WebSocket and gRPC requests are read by their own parsers.
    fs::write(
        root.join("socket.bru"),
        "meta {\n  name: Socket\n  type: ws\n  seq: 3\n}\n\nws {\n  url: ws://localhost:1\n}\n",
    )?;
    let mut tree = Tree::scan(&root)?;
    tree.check_invalid(&root);
    let paths: Vec<_> = tree.invalid.iter().map(|f| f.path.clone()).collect();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert!(paths.contains(&broken));
    assert!(paths.contains(&root.join("a/x.bru")));
    assert_eq!(tree.invalid_count(&root), 2);
    assert_eq!(tree.invalid_count(&root.join("a")), 1);
    assert_eq!(tree.invalid_count(&root.join("environments")), 0);
    // Invalid files stay in the sidebar under their file name.
    assert!(tree.rows.iter().any(|r| r.path == broken));
    Ok(())
}

#[test]
fn sizes_read_as_bruno_shows_them() {
    assert_eq!(size_label(0), "0 KB");
    assert_eq!(size_label(512), "0.5 KB");
    assert_eq!(size_label(1536), "1.5 KB");
    assert_eq!(size_label(1024 * 1024), "1 MB");
    assert_eq!(size_label(2_621_440), "2.5 MB");
    assert_eq!(size_label(1234), "1.21 KB");
    assert_eq!(size_label(3 * 1024 * 1024 * 1024), "3 GB");
}

#[test]
fn many_files_are_checked_in_order_on_several_threads() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, _) = collection(dir.path(), "https://x.test")?;
    for i in 0..150 {
        let text = if i % 50 == 7 {
            BROKEN.to_owned()
        } else {
            format!(
                "meta {{\n  name: r{i:03}\n  seq: {}\n}}\n\nget {{\n  url: https://x.test\n}}\n",
                i + 2
            )
        };
        fs::write(root.join(format!("r{i:03}.bru")), text)?;
    }
    let mut tree = Tree::scan(&root)?;
    tree.check_invalid(&root);
    let names: Vec<_> = tree
        .invalid
        .iter()
        .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["r007.bru", "r057.bru", "r107.bru"]);
    Ok(())
}

/// Through the real frame: the sidebar shows the badge on the collection
/// and the folder, its tooltip's "See here" opens the Overview with the
/// count and the not-loaded card, and a row of the card opens the file.
#[test]
fn invalid_files_badge_and_not_loaded_card_in_the_frame() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, root) = with_invalid(dir.path())?;
    assert_eq!(h.app.c.sidebar.tree.invalid.len(), 2);
    // The collection row's badge reads 2; the folder's reads 1.
    let title = h.wait_for("api");
    let badge = h
        .painted
        .iter()
        .find(|(t, r)| t == "2" && (r.center().y - title.center().y).abs() < 8.)
        .map(|(_, r)| *r)
        .expect("the collection's badge");
    let users = h.wait_for("Users");
    assert!(h
        .painted
        .iter()
        .any(|(t, r)| t == "1" && (r.center().y - users.center().y).abs() < 8.));
    h.hover(badge.center());
    h.until("the badge's tooltip", |h| {
        h.shows("You have 2 invalid files.")
    });
    let see = h.wait_for("See here");
    h.click_at(see.center());
    h.until("the Overview", |h| {
        h.app.c.page == Page::Overview
            && h.app.c.collection_section == collection::Section::Overview
    });
    h.wait_for("Following requests were not loaded");
    assert!(
        h.shows("3 requests in collection · 2 invalid"),
        "{:?}",
        h.painted_texts()
    );
    // "See here" scrolls the card into view.
    let row = h.wait_for("broken.bru");
    h.wait_for("Pathname");
    h.wait_for("Size");
    h.wait_for("users/deep.bru");
    h.frames(30);
    let row = h.find("broken.bru").unwrap_or(row);
    assert!(h.shows(&size_label(BROKEN.len() as u64)));
    h.click_at(row.center());
    // Opening it fails as any unreadable request does: the error names it.
    let broken = root.join("broken.bru");
    h.until("the open to fail", |h| {
        !h.app.file_pending
            && h.app
                .error
                .as_deref()
                .is_some_and(|e| e.contains(&broken.display().to_string()))
    });
    Ok(())
}

/// Fixing the file on disk clears the badge after the next scan.
#[test]
fn a_fixed_file_leaves_the_list_after_a_rescan() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, root) = with_invalid(dir.path())?;
    fs::write(
        root.join("broken.bru"),
        "meta {\n  name: Broken\n  seq: 2\n}\n\nget {\n  url: https://x.test\n}\n",
    )?;
    fs::remove_file(root.join("users/deep.bru"))?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| {
        h.app.c.scan.is_none()
            && h.app.c.validity.is_none()
            && h.app.c.sidebar.tree.invalid.is_empty()
    });
    h.app.c.page = Page::Overview;
    h.frames(3);
    assert!(!h.shows("Following requests were not loaded"));
    assert!(!h.shows("invalid"));
    Ok(())
}

/// Through the real frame: Cmd/Ctrl+K opens Global Search with the
/// documentation entry and the collection, typing finds the request by
/// name, and a click on it opens its tab.
#[test]
fn global_search_opens_and_picks_a_request_in_the_frame() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let request = h.app.c.root.clone().unwrap().join("ping.bru");
    h.key(Key::K, primary());
    h.wait_for(global_search::PLACEHOLDER);
    assert!(h.app.modal_open());
    h.wait_for("Bruno Documentation");
    h.wait_for("Browse the official Bruno documentation");
    assert!(h.find("Collection").is_some());
    for hint in ["to navigate", "to select", "to close"] {
        assert!(h.find(hint).is_some(), "{hint}");
    }
    h.type_text("pin");
    h.until("the request result", |h| {
        h.app
            .overlay
            .global_search
            .as_ref()
            .is_some_and(|s| s.results.iter().any(|r| r.path == request))
    });
    // The second line of a request result is its URL.
    let url = h.wait_for("http://127.0.0.1:9/ping");
    assert!(h.find("GET").is_some());
    h.click_at(url.center());
    h.until("the request's tab", |h| {
        h.app.overlay.global_search.is_none()
            && h.app.c.page == Page::Requests
            && h.app.c.tabs.get(h.app.c.active).and_then(|t| t.path()) == Some(&request)
    });
    Ok(())
}

#[test]
fn global_search_keys_documentation_and_no_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    h.app.open_global_search();
    h.wait_for(global_search::PLACEHOLDER);
    let count = h.app.overlay.global_search.as_ref().unwrap().results.len();
    assert_eq!(count, 2, "documentation and the collection");
    // ↑ wraps to the last result, ↓ back to the first.
    h.key(Key::ArrowUp, Modifiers::NONE);
    assert_eq!(h.app.overlay.global_search.as_ref().unwrap().selected, 1);
    h.key(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.app.overlay.global_search.as_ref().unwrap().selected, 0);
    h.key(Key::End, Modifiers::NONE);
    assert_eq!(h.app.overlay.global_search.as_ref().unwrap().selected, 1);
    h.key(Key::Home, Modifiers::NONE);
    assert_eq!(h.app.overlay.global_search.as_ref().unwrap().selected, 0);
    h.type_text("zzzq");
    h.wait_for("No results found for \"zzzq\".\n\nThe item might not exist yet, or its collection isn’t mounted. Press Enter here (or open it from the sidebar) to mount the collection automatically.");
    // The clear button empties the box and the list.
    let input = h
        .ctx
        .read_response(Id::new("global-search-input"))
        .unwrap()
        .rect;
    let x = super::smoke_tests::glyph(Icon::X);
    let clear = h
        .painted
        .iter()
        .find(|(t, r)| *t == x && (r.center().y - input.center().y).abs() < 12.)
        .map(|(_, r)| r.center())
        .expect("the clear button");
    h.click_at(clear);
    h.until("the cleared box", |h| {
        h.app
            .overlay
            .global_search
            .as_ref()
            .is_some_and(|s| s.query.is_empty() && s.results.is_empty())
    });
    assert!(h.shows("No collections are currently mounted or visible."));
    // The box gave up the keyboard with the button, as in Bruno: keys do
    // nothing until it is clicked again.
    assert!(!h
        .ctx
        .memory(|m| m.has_focus(Id::new("global-search-input"))));
    h.type_text("x");
    h.frames(1);
    assert!(h
        .app
        .overlay
        .global_search
        .as_ref()
        .unwrap()
        .query
        .is_empty());
    h.click_at(input.center());
    h.frames(1);
    // "docs" finds the documentation entry; Enter opens it in the browser.
    h.type_text("docs");
    h.until("the documentation result", |h| {
        h.app.overlay.global_search.as_ref().is_some_and(|s| {
            s.results.first().map(|r| r.kind) == Some(crate::globalsearch::Kind::Documentation)
        })
    });
    let _ = crate::links::take_opened();
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.app.overlay.global_search.is_none());
    assert_eq!(
        crate::links::take_opened(),
        [crate::links::Link::SearchDocs.url()]
    );
    // Escape closes it.
    h.app.open_global_search();
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlay.global_search.is_none());
    Ok(())
}

#[test]
fn global_search_finds_folders_and_collections_and_opens_them() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, root) = with_invalid(dir.path())?;
    h.app.c.sidebar.collapse_all();
    h.app.open_global_search();
    h.frames(2);
    h.type_text("users");
    // The list changes 300 ms after the last keystroke (Bruno's debounce).
    assert_eq!(
        h.app.overlay.global_search.as_ref().unwrap().results.len(),
        2
    );
    h.until("the folder result", |h| {
        h.app.overlay.global_search.as_ref().is_some_and(|s| {
            s.results.first().map(|r| r.kind) == Some(crate::globalsearch::Kind::Folder)
        })
    });
    h.wait_for("api/Users");
    h.key(Key::Enter, Modifiers::NONE);
    let users = root.join("users");
    h.until("the folder settings", |h| h.app.c.page == Page::Folder);
    assert!(!h.app.c.sidebar.is_closed(&users));
    h.app.open_global_search();
    h.frames(2);
    h.type_text("api");
    h.until("the collection result", |h| {
        h.app.overlay.global_search.as_ref().is_some_and(|s| {
            s.results.first().map(|r| r.kind) == Some(crate::globalsearch::Kind::Collection)
        })
    });
    h.key(Key::Enter, Modifiers::NONE);
    h.until("the collection settings", |h| {
        h.app.c.page == Page::Overview
    });
    Ok(())
}

#[test]
fn search_sidebar_shortcut_toggles_the_box_but_not_while_typing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    h.key(Key::F, primary());
    h.frames(2);
    assert!(h.app.shell.is_searching());
    // The box has focus now: the keys stay with it.
    h.key(Key::F, primary());
    h.frames(2);
    assert!(h.app.shell.is_searching());
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.frames(1);
    h.key(Key::F, primary());
    h.frames(2);
    assert!(!h.app.shell.is_searching());
    Ok(())
}

#[test]
fn search_finds_requests_in_every_open_collection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let other = dir.path().join("second");
    fs::create_dir_all(&other)?;
    fs::write(
        other.join("bruno.json"),
        r#"{"version":"1","name":"second","type":"collection"}"#,
    )?;
    fs::write(
        other.join("orders.bru"),
        "meta {\n  name: Orders\n  seq: 1\n}\n\npost {\n  url: https://shop.test/orders\n}\n",
    )?;
    let other = bruno_files::paths::canonical(&other)?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, other.clone());
    h.until("the second collection", |h| {
        h.app.c.scan.is_none() && h.app.c.root.as_deref() == Some(other.as_path())
    });
    // Back to the first; the second is parked and still searched.
    let first = h
        .app
        .collection_index(&h.app.collections[0].root.clone())
        .unwrap();
    h.app.activate(first);
    let hits = h.app.run_global_search("orders");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, other.join("orders.bru"));
    assert_eq!(hits[0].method, "POST");
    Ok(())
}

fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// Open the Menu button's popup and the submenu `menu` in it.
fn open_submenu(h: &mut Harness, menu: &str) {
    let glyph = super::smoke_tests::glyph(Icon::Menu);
    h.click(&glyph);
    let at = h.wait_for(menu);
    h.hover(at.center());
    h.click_at(at.center());
}

#[test]
fn help_menu_opens_about_and_the_documentation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let _ = crate::links::take_opened();
    open_submenu(&mut h, "Help");
    h.click("About Bruno");
    h.until("About Bruno", |h| h.app.overlay.about);
    h.wait_for(concat!("Bruno ", env!("CARGO_PKG_VERSION")));
    h.wait_for(&format!("©{} Bruno Software Inc", app_menu::current_year()));
    assert!(h.app.modal_open());
    h.click("Close");
    h.until("About to close", |h| !h.app.overlay.about);
    open_submenu(&mut h, "Help");
    h.wait_for("About Bruno");
    // The menu paints over the Overview, which has its own heading.
    let at = h
        .painted
        .iter()
        .rev()
        .find(|(t, _)| t == "Documentation")
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(at.center());
    h.frames(2);
    assert_eq!(
        crate::links::take_opened(),
        [crate::links::Link::Docs.url()]
    );
    Ok(())
}

#[test]
fn view_menu_and_keys_toggle_full_screen_and_developer_tools() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let full = |commands: &[egui::ViewportCommand]| {
        commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(true)))
    };
    let commands = h.step_events_commands(vec![key_event(Key::F11, Modifiers::NONE, true)]);
    assert!(full(&commands), "{commands:?}");
    h.frames(1);
    let devtools = if cfg!(target_os = "macos") {
        Modifiers::ALT | Modifiers::MAC_CMD | Modifiers::COMMAND
    } else {
        Modifiers::CTRL | Modifiers::SHIFT | Modifiers::COMMAND
    };
    let open = h.app.devtools.open;
    h.key(Key::I, devtools);
    assert_ne!(h.app.devtools.open, open);
    // The menu entries, too.
    open_submenu(&mut h, "View");
    for label in [
        "Toggle Developer Tools",
        "Actual Size",
        "Zoom In",
        "Zoom Out",
        "Toggle Full Screen",
    ] {
        h.wait_for(label);
    }
    h.click("Toggle Developer Tools");
    assert_eq!(h.app.devtools.open, open);
    // F11 does nothing while a dialog is up.
    h.app.open_global_search();
    h.frames(2);
    let commands = h.step_events_commands(vec![key_event(Key::F11, Modifiers::NONE, true)]);
    assert!(!full(&commands));
    Ok(())
}

#[test]
fn force_quit_skips_the_unsaved_changes_question() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    h.app.new_tab();
    h.app.c.tabs.last_mut().unwrap().dirty = true;
    h.frames(2);
    // A plain close asks.
    h.request_close();
    h.frames(1);
    assert!(matches!(h.app.confirm, Some(Confirm::Quit)));
    h.app.confirm = None;
    h.frames(1);
    let glyph = super::smoke_tests::glyph(Icon::Menu);
    h.click(&glyph);
    let at = h.wait_for("Force Quit");
    h.hover(at.center());
    let press = |pressed| egui::Event::PointerButton {
        pos: at.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.step_events_commands(vec![press(true)]);
    let commands = h.step_events_commands(vec![press(false)]);
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Close)),
        "{commands:?}"
    );
    assert!(h.app.quitting);
    let commands = h.request_close();
    assert!(!commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(h.app.confirm.is_none());
    Ok(())
}

#[test]
fn github_button_opens_the_repository() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let _ = crate::links::take_opened();
    let rect = h
        .ctx
        .read_response(Id::new("github-repository"))
        .unwrap()
        .rect;
    h.click_at(rect.center());
    assert_eq!(
        crate::links::take_opened(),
        [crate::links::Link::Github.url()]
    );
    Ok(())
}

#[test]
fn rosetta_banner_shows_until_dismissed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    assert!(!h.shows("WARNING:"));
    h.app
        .overlay
        .rosetta
        .store(true, std::sync::atomic::Ordering::Relaxed);
    h.frames(2);
    h.wait_for("WARNING:");
    h.wait_for(app_menu::ROSETTA_TEXT);
    h.click("×");
    h.frames(2);
    assert!(h.app.overlay.rosetta_dismissed);
    assert!(!h.shows("WARNING:"));
    Ok(())
}

#[test]
fn a_panicking_frame_shows_the_error_page_and_returns() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    h.app.overlay.panic_next_frame = true;
    h.frames(2);
    h.wait_for("Oops! Something went wrong");
    h.wait_for("Stack Trace");
    h.wait_for("a test panic");
    assert!(!h.shows("Ping"));
    let _ = crate::links::take_opened();
    h.click(crate::links::Link::Issues.url());
    assert_eq!(
        crate::links::take_opened(),
        [crate::links::Link::Issues.url()]
    );
    h.click("Return to App");
    h.wait_for("Ping");
    assert!(h.app.overlay.crash.is_none());
    Ok(())
}

/// Two untitled tabs with edits, in the open collection.
fn two_untitled(h: &mut Harness) -> (u64, u64) {
    let mut ids = vec![];
    for url in ["https://first.test", "https://second.test"] {
        h.app.new_tab();
        let tab = h.app.c.tabs.last_mut().unwrap();
        tab.request.url = url.into();
        tab.dirty = true;
        ids.push(tab.id);
    }
    (ids[0], ids[1])
}

#[test]
fn unsaved_transient_requests_list_and_discard_all_in_the_frame() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let (first, second) = two_untitled(&mut h);
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![first, second]);
    h.wait_for("Unsaved Transient Requests");
    h.wait_for("You have unsaved transient requests");
    h.wait_for("You have 2 requests that need to be saved.");
    h.wait_for("Transient Requests (2)");
    h.wait_for("These requests need to be saved before you can proceed.");
    assert!(h.app.modal_open());
    h.click("Discard All");
    h.until("the tabs to close", |h| {
        h.app.overlay.transient_summary.is_none()
            && !h.app.c.tabs.iter().any(|t| t.id == first || t.id == second)
    });
    assert!(h.app.toasts.texts().contains(&"Discarded 2 requests"));
    Ok(())
}

#[test]
fn a_row_save_asks_for_that_request_then_the_last_one_alone() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, root) = with_invalid(dir.path())?;
    let (first, second) = two_untitled(&mut h);
    let answers = std::sync::Mutex::new(std::collections::VecDeque::from([
        Some(root.join("first")),
        None,
    ]));
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    crate::picker::fake_save_files(&h.ctx, move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("an unexpected dialog")
    });
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![first, second]);
    h.wait_for("Transient Requests (2)");
    let save = h
        .painted
        .iter()
        .find(|(t, _)| t == "Save")
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(save.center());
    // The first is written and stays open; with one left, its own save
    // dialog comes next, and Cancel there leaves it unsaved.
    h.until("both dialogs", |h| {
        asked.load(std::sync::atomic::Ordering::SeqCst) == 2
            && h.app.untitled.is_none()
            && h.app.overlay.transient_summary.is_none()
    });
    assert!(root.join("first.bru").is_file());
    let saved = h.app.c.tabs.iter().find(|t| t.id == first).unwrap();
    assert!(!saved.dirty);
    let kept = h.app.c.tabs.iter().find(|t| t.id == second).unwrap();
    assert!(kept.dirty && kept.file.is_none());
    Ok(())
}

#[test]
fn the_new_transient_request_menu_offers_every_type() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    h.app.new_tab();
    h.frames(3);
    let plus = super::smoke_tests::glyph(Icon::Plus);
    // The tab strip's "+" is the lowest one on the right of the sidebar.
    let at = h
        .painted
        .iter()
        .filter(|(t, r)| *t == plus && r.left() > 260.)
        .map(|(_, r)| *r)
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    let tabs = h.app.c.tabs.len();
    h.click_with(at.center(), egui::PointerButton::Secondary);
    for kind in ["HTTP", "GraphQL", "gRPC", "WebSocket"] {
        h.wait_for(kind);
    }
    h.click("GraphQL");
    h.until("the GraphQL tab", |h| h.app.c.tabs.len() == tabs + 1);
    let tab = h.app.c.tabs.last().unwrap();
    assert_eq!(tab.request.body_type, "graphql");
    assert_eq!(tab.request.method, "POST");
    assert!(!tab.dirty);
    h.app.new_transient("WebSocket");
    assert!(h.app.c.page == Page::WebSocket);
    h.app.new_transient("gRPC");
    assert!(h.app.c.page == Page::Grpc);
    Ok(())
}

/// Through the real frame: a request's Docs editor, a word typed and
/// selected with the keyboard, then the toolbar's Bold.
#[test]
fn markdown_toolbar_bold_on_a_selection_in_the_frame() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _root) = with_invalid(dir.path())?;
    let request = h.app.c.root.clone().unwrap().join("ping.bru");
    let ctx = h.ctx.clone();
    h.app.open(&ctx, &request);
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests
            && h.app.c.tabs.get(h.app.c.active).and_then(|t| t.path()) == Some(&request)
    });
    // Docs is past the sub-tab strip's fold at this width.
    let active = h.app.c.active;
    h.app.c.tabs[active].section = Section::Docs;
    h.app.c.tabs[active].pane.docs_editing = true;
    // Focus the editor below the toolbar and type.
    let normal = h.wait_for("Normal");
    // The editor's first line, right of its line number.
    let line = h
        .painted
        .iter()
        .find(|(t, r)| t == "1" && r.top() > normal.bottom())
        .map(|(_, r)| *r)
        .expect("the editor's line number");
    h.click_at(pos2(line.right() + 150., line.center().y));
    h.type_text("hello");
    h.until("the typed text", |h| {
        h.app.c.tabs[h.app.c.active].request.docs == "hello"
    });
    // Shift+Home selects the word.
    h.key(Key::Home, Modifiers::SHIFT);
    h.frames(2);
    let bold = h
        .painted
        .iter()
        .find(|(t, r)| t == "B" && (r.center().y - normal.center().y).abs() < 10.)
        .map(|(_, r)| *r)
        .expect("the Bold button");
    h.click_at(bold.center());
    h.until("the bold text", |h| {
        h.app.c.tabs[h.app.c.active].request.docs == "**hello**"
    });
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    // The toolbar's Undo takes it back; at this width it is under
    // "More formatting options".
    let more = h
        .painted
        .iter()
        .find(|(t, r)| t == "\u{2026}" && (r.center().y - normal.center().y).abs() < 10.)
        .map(|(_, r)| *r)
        .expect("the overflow menu");
    h.click_at(more.center());
    h.click("Undo");
    h.until("the undone text", |h| {
        h.app.c.tabs[h.app.c.active].request.docs == "hello"
    });
    Ok(())
}

#[test]
fn markdown_toolbar_link_popover_and_heading_menu() -> Result<()> {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut text = String::from("see docs");
    let frame = |ctx: &egui::Context, text: &mut String, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            ..Default::default()
        };
        let mut id = Id::NULL;
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.push_id("md-test", |ui| {
                    id = ui.id().with("code");
                    crate::editor::markdown(ui, text, "");
                });
            });
        });
        (super::b16_qa_tests::texts(&output), id)
    };
    let (painted, id) = frame(&ctx, &mut text, vec![]);
    assert!(painted.iter().any(|(t, _)| t == "Normal"));
    // Not in a table: no table menu (only the insert button's label).
    assert_eq!(painted.iter().filter(|(t, _)| t == "Table").count(), 1);
    // Select "docs" and press Link.
    let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(4),
            egui::text::CCursor::new(8),
        )));
    state.store(&ctx, id);
    let link = painted
        .iter()
        .find(|(t, _)| t == "Link")
        .map(|(_, r)| r.center())
        .unwrap();
    let click = |pos: Pos2| {
        vec![
            vec![egui::Event::PointerMoved(pos)],
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ]
    };
    for events in click(link) {
        frame(&ctx, &mut text, events);
    }
    let (painted, _) = frame(&ctx, &mut text, vec![]);
    assert!(painted
        .iter()
        .any(|(t, _)| t == "Text to display" || t == "docs"));
    assert!(
        painted.iter().any(|(t, _)| t == "https://example.com"),
        "{painted:?}"
    );
    assert!(painted.iter().any(|(t, _)| t == "Insert"));
    // Type the URL into the focused-on-click URL box, then Insert.
    let url = painted
        .iter()
        .find(|(t, _)| t == "https://example.com")
        .map(|(_, r)| r.center())
        .unwrap();
    for events in click(url) {
        frame(&ctx, &mut text, events);
    }
    frame(
        &ctx,
        &mut text,
        vec![egui::Event::Text("https://d.test".into())],
    );
    let (painted, _) = frame(&ctx, &mut text, vec![]);
    let insert = painted
        .iter()
        .find(|(t, _)| t == "Insert")
        .map(|(_, r)| r.center())
        .unwrap();
    for events in click(insert) {
        frame(&ctx, &mut text, events);
    }
    assert_eq!(text, "see [docs](https://d.test)");
    // The heading menu lists Normal and Heading 1–6.
    let (painted, _) = frame(&ctx, &mut text, vec![]);
    let normal = painted
        .iter()
        .find(|(t, _)| t == "Normal")
        .map(|(_, r)| r.center())
        .unwrap();
    for events in click(normal) {
        frame(&ctx, &mut text, events);
    }
    let (painted, _) = frame(&ctx, &mut text, vec![]);
    for label in crate::mdtoolbar::HEADINGS {
        assert!(painted.iter().any(|(t, _)| t == label), "{label}");
    }
    let h2 = painted
        .iter()
        .find(|(t, _)| t == "Heading 2")
        .map(|(_, r)| r.center())
        .unwrap();
    for events in click(h2) {
        frame(&ctx, &mut text, events);
    }
    assert_eq!(text, "## see [docs](https://d.test)");
    Ok(())
}
