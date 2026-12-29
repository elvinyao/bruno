//! B21 part 2, through the real frame (`eframe::App::update`).
use super::smoke_tests::{collection, find_in, in_sidebar, serve, Harness};
use super::*;
use egui::PointerButton;
use std::fs;

#[test]
fn smoke_runner_skip_request_from_a_pre_request_script() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = Harness::new()?;
    let (base, seen) = serve(&h.app)?;
    let (root, ping) = collection(dir.path(), &format!("{base}/ping"))?;
    // Ping skips itself; Pong is sent and then stops the run; Last never runs.
    let mut text = fs::read_to_string(&ping)?;
    text.push_str("\nscript:pre-request {\n  bru.runner.skipRequest();\n}\n");
    fs::write(&ping, text)?;
    for (name, seq, script) in [
        (
            "Pong",
            2,
            "\nscript:post-response {\n  bru.runner.stopExecution();\n}\n",
        ),
        ("Last", 3, ""),
    ] {
        fs::write(
            root.join(format!("{name}.bru")),
            format!(
                "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: {base}/{name}\n  body: none\n  auth: none\n}}\n{script}"
            ),
        )?;
    }
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root);
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.wait_for("Ping");
    let api = find_in(&h, "api", in_sidebar).expect("collection row");
    h.click_with(api.center(), PointerButton::Secondary);
    h.click("Run");
    h.until("the runner page", |h| h.app.c.page == Page::Runner);
    h.click("Run 3 Requests");
    h.until("the run to end", |h| {
        h.app
            .c
            .runner
            .as_ref()
            .is_some_and(|r| r.has_results() && !r.running())
    });
    h.frames(3);
    assert_eq!(*seen.lock().unwrap(), ["/Pong"]);
    let texts = h.painted_texts();
    let count = |label: &str| {
        let at = texts.iter().position(|t| *t == label).expect(label);
        texts[at + 1]
    };
    assert_eq!(count("All"), "2", "{texts:?}");
    assert_eq!(count("Skipped"), "1", "{texts:?}");
    assert_eq!(count("Passed"), "1", "{texts:?}");
    assert!(h.shows("collection run was terminated!"), "{texts:?}");
    // The skipped row's status opens Bruno's SkippedRequest view.
    let status = h
        .find("skipped - request skipped via pre-request script")
        .expect("the skipped row's status");
    let row = find_in(&h, "Ping", |r| !in_sidebar(r)).expect("the skipped request");
    assert!((row.center().y - status.center().y).abs() < 6.);
    assert!(
        find_in(&h, "Last", |r| !in_sidebar(r)).is_none(),
        "{texts:?}"
    );
    h.click_at(status.center());
    h.wait_for("Request skipped");
    Ok(())
}

fn open_ping(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

/// Drag across the painted `text` in `area`, then right-click on it.
fn select_and_right_click(h: &mut Harness, text: &str, area: impl Fn(egui::Rect) -> bool) {
    let at = find_in(h, text, area).unwrap_or_else(|| panic!("{text:?}: {:?}", h.painted_texts()));
    h.drag(
        at.left_center() - egui::vec2(1., 0.),
        at.right_center() + egui::vec2(3., 0.),
    );
    h.frames(1);
    h.click_with(at.center(), PointerButton::Secondary);
    h.frames(1);
}

/// RS-062: text selected in the response body is set as a variable; the
/// read-only body is left as it was (Bruno's read-only CodeMirror).
#[test]
fn smoke_set_as_variable_from_selected_response_text() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = super::smoke_tests::opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    h.click("Send");
    h.until("the response", |h| {
        let tab = &h.app.c.tabs[h.app.c.active];
        tab.running.is_none() && tab.reply.is_some()
    });
    h.frames(3);
    // The body "hello /ping" is one row of the response editor.
    select_and_right_click(&mut h, "hello /ping", |r| r.left() > 700. && r.top() > 150.);
    h.click("Set as variable");
    h.wait_for("Variable name");
    // The value summary is the selection.
    assert!(h.shows("hello /ping"));
    h.frames(2);
    h.type_text("greeting");
    h.frames(1);
    h.click("Set Variable");
    h.until("the request variable", |h| {
        h.app.c.tabs[h.app.c.active]
            .request
            .vars
            .iter()
            .any(|v| v.name == "greeting" && v.value == "hello /ping")
    });
    h.frames(2);
    assert!(!h.shows("Variable name"), "the popover closes");
    assert!(h.shows("hello /ping"), "the body is unchanged");
    Ok(())
}

/// The selection in the response body is copied with Ctrl/Cmd+C.
#[test]
fn smoke_response_selection_copies() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = super::smoke_tests::opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    h.click("Send");
    h.until("the response", |h| {
        let tab = &h.app.c.tabs[h.app.c.active];
        tab.running.is_none() && tab.reply.is_some()
    });
    h.frames(3);
    let at = find_in(&h, "hello /ping", |r| r.left() > 700. && r.top() > 150.).expect("body");
    // Drag across the whole row, then copy.
    h.drag(
        at.left_center() - egui::vec2(1., 0.),
        at.right_center() + egui::vec2(3., 0.),
    );
    h.frames(1);
    assert_eq!(copy(&mut h), ["hello /ping"]);
    // A double click (well after the last clicks) picks the word, as
    // CodeMirror does.
    h.frames(60);
    let word = egui::pos2(at.left() + 6., at.center().y);
    h.click_at(word);
    h.click_at(word);
    assert_eq!(copy(&mut h), ["hello"]);
    Ok(())
}

/// What a Copy event (Ctrl/Cmd+C) in the next frame puts on the clipboard.
fn copy(h: &mut Harness) -> Vec<String> {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1300., 820.),
        )),
        events: vec![egui::Event::Copy],
        ..Default::default()
    };
    let Harness { ctx, app, .. } = h;
    let mut frame = eframe::Frame::_new_kittest();
    let output = ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut frame));
    output
        .platform_output
        .commands
        .into_iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
        .collect()
}

/// RQ-154: in a script editor the selection becomes Bruno's accessor
/// (`bru.getRequestVar('name')`), spliced into the string it sits in.
#[test]
fn smoke_set_as_variable_in_a_script_inserts_the_accessor() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = super::smoke_tests::opened(dir.path(), "/ping")?;
    let text = fs::read_to_string(&path)?
        + "\nscript:pre-request {\n  req.setHeader('X-Token', 'Bearer abc123');\n}\n";
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    let root = path.parent().unwrap().to_path_buf();
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the script", |h| {
        h.app.c.tabs[h.app.c.active]
            .request
            .pre_script
            .contains("abc123")
    });
    h.app.c.tabs[h.app.c.active].section = crate::editor::Section::Pre;
    h.frames(3);
    // The editor lays the line out as one galley; select by character
    // positions within it.
    let line = find_in(&h, "req.setHeader('X-Token', 'Bearer abc123');", |r| {
        !in_sidebar(r) && r.top() > 150.
    })
    .expect("the script line");
    let width = line.width() / "req.setHeader('X-Token', 'Bearer abc123');".chars().count() as f32;
    let start = "req.setHeader('X-Token', 'Bearer ".chars().count() as f32;
    let from = egui::pos2(line.left() + width * start + 1., line.center().y);
    let to = egui::pos2(line.left() + width * (start + 6.) - 1., line.center().y);
    h.drag(from, to);
    h.frames(1);
    h.click_with(
        egui::pos2((from.x + to.x) / 2., from.y),
        PointerButton::Secondary,
    );
    h.frames(1);
    h.click("Set as variable");
    h.wait_for("Variable name");
    h.frames(2);
    h.type_text("token");
    h.frames(1);
    h.click("Set Variable");
    h.until("the accessor in the script", |h| {
        h.app.c.tabs[h.app.c.active].request.pre_script
            == "req.setHeader('X-Token', `Bearer ${bru.getRequestVar('token')}`);"
    });
    h.until("the file with the variable and the accessor", |_| {
        fs::read_to_string(&path).is_ok_and(|t| {
            t.contains("token: abc123") && t.contains("${bru.getRequestVar('token')}")
        })
    });
    Ok(())
}

/// RQ-085–087: "Show Additional Headers" lists the inherited and default
/// headers; a default's checkbox writes `omitHeaders`, and an inherited
/// one's link opens its folder's Headers.
#[test]
fn smoke_additional_headers_show_inherited_and_omit_defaults() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut h = Harness::new()?;
    let (base, _) = serve(&h.app)?;
    let (root, _) = collection(dir.path(), &format!("{base}/ping"))?;
    fs::write(
        root.join("collection.bru"),
        "headers {\n  X-Coll: from-collection\n  X-Shared: outer\n}\n",
    )?;
    fs::create_dir(root.join("f"))?;
    fs::write(
        root.join("f").join("folder.bru"),
        "meta {\n  name: Inner\n}\n\nheaders {\n  X-Shared: inner\n}\n",
    )?;
    let path = root.join("f").join("Leaf.bru");
    fs::write(
        &path,
        format!("meta {{\n  name: Leaf\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: {base}/leaf\n  body: none\n  auth: none\n}}\n\nsettings {{\n  encodeUrl: true\n  timeout: 0\n}}\n"),
    )?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.click("Inner");
    h.click("Leaf");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests
            && h.app.c.tabs[h.app.c.active].path() == Some(path.as_path())
    });
    h.app.c.tabs[h.app.c.active].section = crate::editor::Section::Headers;
    // The files around the request are read off the UI thread.
    h.until("the inherited headers", |h| {
        h.shows("Show Additional Headers (7)")
    });
    h.click("Show Additional Headers (7)");
    h.wait_for("Inherited & Runtime Headers (7)");
    h.wait_for("Request Headers (0)");
    for name in [
        "X-Coll",
        "X-Shared",
        "User-Agent",
        "Accept-Encoding",
        "Host",
    ] {
        assert!(h.shows(name), "{name}: {:?}", h.painted_texts());
    }
    // The folder's X-Shared wins over the collection's.
    assert!(
        h.shows("inner") && !h.shows("outer"),
        "{:?}",
        h.painted_texts()
    );
    // Unchecking User-Agent omits it.
    let ua = find_in(&h, "User-Agent", |r| !in_sidebar(r)).expect("the User-Agent row");
    h.click_at(egui::pos2(ua.left() - 16., ua.center().y));
    h.frames(2);
    let tab = &h.app.c.tabs[h.app.c.active];
    assert_eq!(tab.request.settings.omit_headers, ["User-Agent"]);
    assert!(tab.dirty);
    h.key(egui::Key::S, super::smoke_tests::primary());
    h.until("the saved list", |_| {
        fs::read_to_string(&path)
            .is_ok_and(|t| t.contains("  omitHeaders: [\n    User-Agent\n  ]\n}"))
    });
    // Hide them again: the plain table.
    h.click("Hide Additional Headers");
    h.wait_for("Show Additional Headers (7)");
    assert!(!h.shows("Inherited & Runtime Headers (7)"));
    // The inherited row's link opens the folder's Headers settings.
    h.click("Show Additional Headers (7)");
    h.wait_for("Inherited & Runtime Headers (7)");
    let shared = find_in(&h, "X-Shared", |r| !in_sidebar(r)).expect("the X-Shared row");
    // The link sits in the action column, where the defaults' info icons are.
    let info = find_in(&h, "i", |r| {
        !in_sidebar(r) && r.center().y > shared.center().y
    })
    .expect("a default row's info icon");
    let link = egui::Rect::from_center_size(
        egui::pos2(info.center().x, shared.center().y),
        egui::vec2(4., 4.),
    );
    h.click_at(link.center());
    h.until("the folder settings", |h| h.app.c.page == Page::Folder);
    assert_eq!(
        h.app.c.folder.as_ref().map(|f| f.tab),
        Some(crate::folderconfig::FolderTab::Headers)
    );
    Ok(())
}

/// RQ-039: a tab whose file was deleted on disk shows Bruno's
/// RequestNotFound (its banner and "Close Tab") once the open tabs are read
/// again, and Close Tab closes it.
#[test]
fn smoke_deleted_request_file_shows_request_not_found() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _seen) = super::smoke_tests::opened(dir.path(), "/ping")?;
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(request.as_path())
    });
    let id = h.app.c.tabs[h.app.c.active].id;
    fs::remove_file(&request)?;
    let ctx = h.ctx.clone();
    h.app.refresh_open_tabs(&ctx);
    h.until("the tab to see its file is gone", |h| {
        h.app.c.tabs.iter().any(|t| t.id == id && t.missing)
    });
    h.wait_for("Request no longer exists");
    assert!(h.shows(
        "This can happen when the file associated with this request was deleted on your filesystem."
    ));
    h.click("Close Tab");
    h.until("the tab to close", |h| {
        !h.app.c.tabs.iter().any(|t| t.id == id)
    });
    Ok(())
}

/// RQ-042: File Mode shows the request file as text; Save writes the text
/// exactly as typed and the tab's request follows it; text that does not
/// read as a request keeps File Mode on.
#[test]
fn smoke_file_mode_edits_and_saves_the_raw_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _seen) = super::smoke_tests::opened(dir.path(), "/ping")?;
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(request.as_path())
    });
    h.app.toggle_file_mode();
    assert!(h.app.c.file_mode);
    h.frames(3);
    assert!(
        h.painted_texts().iter().any(|t| t.contains("seq: 1")),
        "{:?}",
        h.painted_texts()
    );
    let before = fs::read_to_string(&request)?;
    let typed = before.replace("/ping", "/typed") + "\n\n";
    let active = h.app.c.active;
    h.app.c.tabs[active].raw = Some(typed.clone());
    h.app.c.tabs[active].dirty = true;
    let ctx = h.ctx.clone();
    h.app.save(&ctx)?;
    h.until("the save", |h| h.app.c.tabs[active].raw.is_none());
    assert_eq!(fs::read_to_string(&request)?, typed);
    assert!(h.app.c.tabs[active].request.url.ends_with("/typed"));
    assert!(!h.app.c.tabs[active].dirty);
    // Broken text: Code Mode is refused until it is fixed.
    h.app.c.tabs[active].raw = Some("get {\n".into());
    h.app.toggle_file_mode();
    assert!(h.app.c.file_mode);
    h.app.c.tabs[active].raw = None;
    h.app.toggle_file_mode();
    assert!(!h.app.c.file_mode);
    Ok(())
}

/// RQ-038: dragging the request/response divider to within 80 px of the
/// window's right edge collapses the response pane to Bruno's indicator;
/// clicking the indicator expands it again.
#[test]
fn smoke_drag_divider_to_edge_collapses_the_response_pane() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _seen) = super::smoke_tests::opened(dir.path(), "/ping")?;
    h.app.stacked = false;
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(request.as_path())
    });
    h.frames(3);
    let panel = egui::containers::panel::PanelState::load(&h.ctx, egui::Id::new("response-side"))
        .expect("the response panel");
    let screen = h.ctx.screen_rect();
    let handle = egui::pos2(panel.rect.left(), panel.rect.center().y);
    h.drag(handle, egui::pos2(screen.right() - 20., handle.y));
    let id = h.app.c.tabs[h.app.c.active].id;
    let key = egui::Id::new(("pane-collapsed", id));
    assert_eq!(
        h.ctx.data(|d| d.get_temp::<Collapsed>(key)),
        Some(Collapsed::Response)
    );
    h.frames(2);
    assert!(h.shows("R"), "the indicator's label");
    // A click on the strip at the right edge expands the pane.
    h.click_at(egui::pos2(screen.right() - 14., screen.center().y));
    h.frames(2);
    assert_eq!(h.ctx.data(|d| d.get_temp::<Collapsed>(key)), None);
    Ok(())
}
