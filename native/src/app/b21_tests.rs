//! B21: prompt variables, inherited auth, request tab drag, the Open
//! collection modal's Git page and the GraphQL Variables section, driven
//! through the real frame.
use super::smoke_tests::{opened, primary, Harness};
use super::workspace_ui::OpenPage;
use super::*;
use egui::Key;
use std::fs;

fn open_ping(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

#[test]
fn smoke_prompt_variables_ask_then_send_the_typed_value() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, seen) = opened(dir.path(), "/items/{{?Item Id}}")?;
    open_ping(&mut h, &path);
    h.click("Send");
    h.wait_for("Input Required");
    assert!(h.shows("Item Id") && h.shows("Continue") && h.shows("Cancel"));
    // Nothing went out while the form is up.
    assert!(seen.lock().unwrap().is_empty());
    assert!(h.app.modal_open());
    // Cancel sends nothing.
    h.click("Cancel");
    h.frames(3);
    assert!(!h.shows("Input Required"));
    assert!(seen.lock().unwrap().is_empty());
    assert!(h.app.c.tabs[h.app.c.active].running.is_none());

    h.click("Send");
    h.wait_for("Input Required");
    // The first field has the focus.
    h.frames(2);
    h.type_text("42");
    h.click("Continue");
    h.until("the response", |h| {
        let tab = &h.app.c.tabs[h.app.c.active];
        tab.running.is_none() && tab.reply.is_some()
    });
    assert_eq!(seen.lock().unwrap().as_slice(), ["/items/42"]);
    // Asked again and cancelled: the last response stays (Bruno asks
    // before it clears anything).
    let sent_at = h.app.c.tabs[h.app.c.active].sent_at;
    h.click("Send");
    h.wait_for("Input Required");
    h.click("Cancel");
    h.frames(3);
    let tab = &h.app.c.tabs[h.app.c.active];
    assert!(tab.running.is_none() && tab.before_prompt.is_none());
    assert!(matches!(&tab.reply, Some(Ok(reply)) if reply.status == 200));
    assert_eq!(tab.sent_at, sent_at);
    assert_eq!(seen.lock().unwrap().len(), 1);
    // The next send asks again, as Bruno does.
    h.key(Key::Enter, primary());
    h.wait_for("Input Required");
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.until("the second response", |_| seen.lock().unwrap().len() == 2);
    assert_eq!(seen.lock().unwrap()[1], "/items/");
    Ok(())
}

#[test]
fn prompt_values_reach_no_runner_send_and_stay_literal() -> Result<()> {
    use std::io::{BufRead, BufReader, Write};
    // A server that records the X-Id header of each request.
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(&stream);
            let mut header = None;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("x-id") {
                        header = Some(value.trim().to_owned());
                    }
                }
            }
            let _ = (&stream)
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok");
            let _ = tx.send(header);
        }
    });
    // Even when the app's own engine asks, the runner's never does: the
    // placeholder goes out as written, as in Bruno's runner.
    let mut session = crate::engine::Engine::new()?;
    session.prompts = crate::prompts::Prompts::Ask;
    let (engine, _) = session.for_run();
    assert_eq!(engine.prompts, crate::prompts::Prompts::Off);
    let req = Request {
        url: format!("{base}/run"),
        headers: vec![bruno_files::Field {
            name: "X-Id".into(),
            value: "{{?Id}}".into(),
            enabled: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let runtime = tokio::runtime::Runtime::new()?;
    let reply = runtime.block_on(engine.send(req, None, None, Default::default()))?;
    assert_eq!(reply.status, 200);
    let seen = rx.recv_timeout(crate::test_time::scaled(std::time::Duration::from_secs(10)))?;
    assert_eq!(seen.as_deref(), Some("{{?Id}}"));
    Ok(())
}

#[test]
fn smoke_inherited_auth_shows_its_source_and_opens_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_path_buf();
    fs::write(
        root.join("collection.bru"),
        "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: collection-token\n}\n",
    )?;
    let text = fs::read_to_string(&path)?.replace("auth: none", "auth: inherit");
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the inherit mode", |h| {
        h.app.c.tabs[h.app.c.active].request.auth_type == "inherit"
    });
    h.click("Auth");
    h.wait_for("Auth inherited from");
    h.wait_for("Collection:");
    // The inherited token shows, read-only.
    h.until("the inherited fields", |h| {
        h.shows("Bearer Token") && h.shows("Token")
    });
    h.click("Bearer Token");
    h.until("the collection's Auth", |h| {
        h.app.c.page == Page::Overview && h.app.c.collection_section == collection::Section::Auth
    });

    // A folder that sets its own auth is the source for a request in it.
    let folder = root.join("users");
    fs::create_dir(&folder)?;
    fs::write(
        folder.join("folder.bru"),
        "meta {\n  name: Users\n}\n\nauth {\n  mode: basic\n}\n\nauth:basic {\n  username: u\n  password: p\n}\n",
    )?;
    let source = crate::folderconfig::request_inherited(&root, &folder.join("list.bru"));
    assert_eq!(source.folder.as_deref(), Some(folder.as_path()));
    assert_eq!(source.mode, "basic");
    assert!(source
        .auth
        .iter()
        .any(|f| f.name == "username" && f.value == "u"));
    let top = crate::folderconfig::request_inherited(&root, &path);
    assert_eq!((top.folder, top.mode.as_str()), (None, "bearer"));
    Ok(())
}

#[test]
fn smoke_request_tabs_drag_to_reorder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    h.app.c.tabs[h.app.c.active].preview = false;
    h.app.new_tab();
    h.frames(2);
    let names: Vec<String> = h
        .app
        .c
        .tabs
        .iter()
        .map(|t| t.request.name.clone())
        .collect();
    assert_eq!(names.len(), 2);
    let active = h.app.c.tabs[h.app.c.active].id;
    let strip = |r: Rect| !super::smoke_tests::in_sidebar(r) && r.top() < 140.;
    let first = super::smoke_tests::find_in(&h, &names[0], strip).expect("the first tab");
    let second = super::smoke_tests::find_in(&h, &names[1], strip).expect("the second tab");
    h.drag(first.center(), second.center());
    let after: Vec<String> = h
        .app
        .c
        .tabs
        .iter()
        .map(|t| t.request.name.clone())
        .collect();
    assert_eq!(after, [names[1].clone(), names[0].clone()]);
    // The active tab stays active.
    assert_eq!(h.app.c.tabs[h.app.c.active].id, active);
    // Nothing of the drag outlives it.
    assert!(!egui::DragAndDrop::has_any_payload(&h.ctx));
    Ok(())
}

/// A tab closed while it is dragged leaves no drag behind: a later press
/// elsewhere moved over a tab reorders nothing.
#[test]
fn smoke_a_tab_drag_never_goes_stale() -> Result<()> {
    use egui::{Event, PointerButton};
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    h.app.c.tabs[h.app.c.active].preview = false;
    h.app.new_tab();
    h.app.new_tab();
    h.frames(2);
    let ids = |h: &Harness| h.app.c.tabs.iter().map(|t| t.id).collect::<Vec<_>>();
    let before = ids(&h);
    assert_eq!(before.len(), 3);
    let strip = |r: Rect| !super::smoke_tests::in_sidebar(r) && r.top() < 140.;
    let name = |h: &Harness, i: usize| h.app.c.tabs[i].request.name.clone();
    let first = super::smoke_tests::find_in(&h, &name(&h, 0), strip).expect("the first tab");
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    // Start dragging the third tab, close it mid-drag, release in the
    // response pane.
    let third = super::smoke_tests::find_in(&h, &name(&h, 2), strip).expect("the third tab");
    h.hover(third.center());
    h.step(vec![button(third.center(), true)]);
    for dx in [10., 20., 30.] {
        h.step(vec![Event::PointerMoved(third.center() + vec2(dx, 0.))]);
    }
    let ctx = h.ctx.clone();
    h.app.close_tabs(&ctx, vec![before[2]]);
    let away = pos2(900., 600.);
    h.step(vec![Event::PointerMoved(away)]);
    h.step(vec![button(away, false)]);
    h.frames(2);
    assert!(!egui::DragAndDrop::has_any_payload(&h.ctx));
    assert_eq!(ids(&h), before[..2]);
    // A press in the strip's "Collection" chip moved over the first tab.
    let collection = super::smoke_tests::find_in(&h, "Collection", strip).expect("the chip");
    h.hover(collection.center());
    h.step(vec![button(collection.center(), true)]);
    for i in 1..=8 {
        let t = i as f32 / 8.;
        h.step(vec![Event::PointerMoved(
            collection.center() + (first.center() - collection.center()) * t,
        )]);
    }
    h.step(vec![button(first.center(), false)]);
    h.frames(2);
    assert_eq!(ids(&h), before[..2]);
    Ok(())
}

#[test]
fn smoke_open_collection_git_page_is_the_inline_clone_form() -> Result<()> {
    let mut h = Harness::new()?;
    h.app.open_collection_modal(Some(OpenPage::Git));
    h.wait_for("Clone from Git");
    for text in ["Repository URL", "Clone to location", "Clone", "Cancel"] {
        h.wait_for(text);
    }
    // One tab: no tab header, as Bruno shows none.
    assert!(!h.shows("From Git repo URL"));
    assert!(h.app.git_clone.is_none());
    // Another page drops the form; coming back starts afresh.
    h.click("Recents");
    h.until("Recents", |h| {
        h.app.workspace_ui.open_page == OpenPage::Recents
    });
    assert!(h.app.workspace_ui.git_page.is_none());
    h.click("Git");
    h.wait_for("Repository URL");
    h.click("Cancel");
    h.until("the modal to close", |h| !h.app.workspace_ui.open_modal);
    assert!(h.app.workspace_ui.git_page.is_none());
    Ok(())
}

#[test]
fn smoke_graphql_variables_section_opens_and_drags() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/graphql")?;
    let text = fs::read_to_string(&path)?
        .replace("get {", "post {")
        .replace("body: none", "body: graphql")
        + "\nbody:graphql {\n  query { a }\n}\n\nbody:graphql:vars {\n  {\"id\": 1}\n}\n";
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    let root = path.parent().unwrap().to_path_buf();
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the GraphQL body", |h| {
        h.app.c.tabs[h.app.c.active].request.body_type == "graphql"
    });
    h.app.c.tabs[h.app.c.active].section = editor::Section::Body;
    let header = h.wait_for("⏵ Variables");
    // Bruno's Variables section starts closed and opens on its header.
    assert!(!h.shows("{\"id\": 1}"));
    h.click_at(header.center());
    h.wait_for("⏷ Variables");
    h.until("the variables editor", |h| h.shows("\"id\""));
    assert!(h.app.c.tabs[h.app.c.active].graphql.variables_open);
    // Dragging the bar right down to the header closes it again.
    let header = h.wait_for("⏷ Variables");
    // The bar is the section's top edge, just above its header.
    let top = pos2(header.center().x + 100., header.top() - 5.);
    h.drag(top, pos2(top.x, 805.));
    assert!(!h.app.c.tabs[h.app.c.active].graphql.variables_open);
    Ok(())
}

fn select_and_right_click(h: &mut Harness, text: &str, area: impl Fn(Rect) -> bool) {
    let at = super::smoke_tests::find_in(h, text, area).expect("the text");
    h.drag(
        at.left_center() - vec2(1., 0.),
        at.right_center() + vec2(3., 0.),
    );
    h.frames(1);
    h.click_with(at.center(), egui::PointerButton::Secondary);
    h.frames(1);
}

/// "Set as variable" to the request: once the variable is written the
/// selection becomes {{name}} and the request is saved with both (Bruno's
/// `saveRequest` after the replace).
#[test]
fn smoke_set_as_variable_saves_the_request_with_the_replacement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let text = fs::read_to_string(&path)?
        .replace("get {", "post {")
        .replace("body: none", "body: text")
        + "\nbody:text {\n  4242\n}\n";
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    let root = path.parent().unwrap().to_path_buf();
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the text body", |h| {
        h.app.c.tabs[h.app.c.active].request.body_type == "text"
    });
    h.app.c.tabs[h.app.c.active].section = editor::Section::Body;
    h.frames(3);
    select_and_right_click(&mut h, "4242", |r| {
        !super::smoke_tests::in_sidebar(r) && r.top() > 150.
    });
    h.click("Set as variable");
    h.wait_for("Variable name");
    h.frames(2);
    h.type_text("answer");
    h.frames(1);
    h.click("Set Variable");
    h.until("the file with the variable and the reference", |_| {
        fs::read_to_string(&path)
            .is_ok_and(|t| t.contains("answer: 4242") && t.contains("{{answer}}"))
    });
    h.until("the tab to be saved", |h| {
        !h.app.c.tabs[h.app.c.active].dirty
    });
    Ok(())
}

/// A variable that cannot be written answers the editor with a failure
/// (its popover stays and its text is left alone) and says why.
#[test]
fn set_as_variable_that_fails_answers_failed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    let focus = h.app.var_focus();
    let ctx = h.ctx.clone();
    let id = egui::Id::new("some-editor");
    // No environment is selected.
    h.app.set_from_selection(
        &ctx,
        &focus,
        id,
        "answer",
        "4242",
        crate::varpanel::AddScope::Environment,
    );
    assert_eq!(
        crate::codeedit::take_set_as_variable_answer(&ctx, id),
        Some(crate::codeedit::SetAsVariableSaved::Failed)
    );
    h.wait_for("Environment not found");
    // A request variable is written at once; the request is saved after
    // the replace.
    h.app.set_from_selection(
        &ctx,
        &focus,
        id,
        "answer",
        "4242",
        crate::varpanel::AddScope::Request,
    );
    assert_eq!(
        crate::codeedit::take_set_as_variable_answer(&ctx, id),
        Some(crate::codeedit::SetAsVariableSaved::Done { save_request: true })
    );
    assert!(!fs::read_to_string(&path)?.contains("answer"));
    Ok(())
}

/// Single-line fields offer it too (Bruno's SingleLineEditor): a selection
/// in the URL becomes {{name}}.
#[test]
fn smoke_set_as_variable_from_the_url() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    h.frames(2);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    select_and_right_click(&mut h, &url, |r| {
        !super::smoke_tests::in_sidebar(r) && r.top() > 40. && r.top() < 200.
    });
    h.click("Set as variable");
    h.wait_for("Variable name");
    h.frames(2);
    h.type_text("base");
    h.frames(1);
    h.click("Set Variable");
    h.until("the URL to change", |h| {
        h.app.c.tabs[h.app.c.active].request.url == "{{base}}"
    });
    assert!(h.app.c.tabs[h.app.c.active]
        .request
        .vars
        .iter()
        .any(|v| v.name == "base" && v.value == url));
    Ok(())
}

/// Bruno's supportsSetAsVariable: not for a GraphQL request.
#[test]
fn smoke_no_set_as_variable_for_graphql() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/graphql")?;
    let text = fs::read_to_string(&path)?
        .replace("get {", "post {")
        .replace("body: none", "body: graphql")
        + "\nbody:graphql {\n  query { abc }\n}\n";
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    let root = path.parent().unwrap().to_path_buf();
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the GraphQL body", |h| {
        h.app.c.tabs[h.app.c.active].request.body_type == "graphql"
    });
    h.app.c.tabs[h.app.c.active].section = editor::Section::Body;
    h.frames(3);
    select_and_right_click(&mut h, "query { abc }", |r| {
        !super::smoke_tests::in_sidebar(r) && r.top() > 150.
    });
    h.frames(2);
    assert!(!h.shows("Set as variable"));
    // Nor in its URL, where an HTTP request offers it (see
    // smoke_set_as_variable_from_the_url).
    h.key(Key::Escape, Modifiers::NONE);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    select_and_right_click(&mut h, &url, |r| {
        !super::smoke_tests::in_sidebar(r) && r.top() > 40. && r.top() < 200.
    });
    h.frames(2);
    assert!(!h.shows("Set as variable"));
    Ok(())
}
