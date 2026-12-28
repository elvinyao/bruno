//! QA B21: prompt variables, inherited auth, request tab drag, "Set as
//! variable" and the Open collection modal's Git page, through the real
//! frame and against Bruno's JS.
use super::smoke_tests::{find_in, in_sidebar, opened, Harness};
use super::workspace_ui::OpenPage;
use super::*;
use egui::{Key, PointerButton};
use std::fs;

fn open_ping(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

fn active(h: &Harness) -> &Tab {
    &h.app.c.tabs[h.app.c.active]
}

/// Escape closes the form like Cancel: nothing goes out.
#[test]
fn smoke_prompt_escape_cancels_the_send() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, seen) = opened(dir.path(), "/x/{{?Id}}")?;
    open_ping(&mut h, &path);
    h.click("Send");
    h.wait_for("Input Required");
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert!(!h.shows("Input Required"));
    assert!(!h.app.modal_open());
    std::thread::sleep(std::time::Duration::from_millis(100));
    h.frames(2);
    assert!(seen.lock().unwrap().is_empty());
    assert!(active(&h).running.is_none());
    Ok(())
}

/// Two prompts, each with its label and field in Bruno's order; the
/// values go into this send only: the request, its file and its tab stay
/// as they were.
#[test]
fn smoke_two_prompts_fill_each_field_and_leave_the_request_alone() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, seen) = opened(dir.path(), "/a/{{?First}}/{{?Second}}")?;
    let before = fs::read_to_string(&path)?;
    open_ping(&mut h, &path);
    h.click("Send");
    h.wait_for("Input Required");
    let first = h.wait_for("First");
    let second = h.wait_for("Second");
    let hints: Vec<Rect> = h
        .painted
        .iter()
        .filter(|(t, _)| t == "Enter value")
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(hints.len(), 2, "one field per prompt");
    // Each label's field is the next one below it.
    let below = |label: Rect| {
        *hints
            .iter()
            .filter(|r| r.top() > label.top())
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .expect("a field below the label")
    };
    let (first_field, second_field) = (below(first), below(second));
    h.frames(2);
    h.click_at(first_field.center());
    h.type_text("one");
    h.frames(1);
    h.click_at(second_field.center());
    h.type_text("two");
    h.frames(1);
    h.click("Continue");
    h.until("the send", |_| !seen.lock().unwrap().is_empty());
    assert_eq!(seen.lock().unwrap()[0], "/a/one/two");
    h.until("the response", |h| active(h).running.is_none());
    assert!(active(&h)
        .request
        .url
        .ends_with("/a/{{?First}}/{{?Second}}"));
    assert!(!active(&h).dirty);
    assert_eq!(fs::read_to_string(&path)?, before);
    Ok(())
}

/// A prompt asked while another request tab is open still sends the tab
/// that asked.
#[test]
fn smoke_prompt_continue_sends_the_tab_that_asked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, seen) = opened(dir.path(), "/p/{{?Id}}")?;
    open_ping(&mut h, &path);
    active_mut(&mut h).preview = false;
    let asked = active(&h).id;
    h.click("Send");
    h.wait_for("Input Required");
    h.frames(2);
    h.type_text("9");
    h.click("Continue");
    h.until("the send", |_| !seen.lock().unwrap().is_empty());
    assert_eq!(seen.lock().unwrap()[0], "/p/9");
    assert_eq!(active(&h).id, asked);
    Ok(())
}

fn active_mut(h: &mut Harness) -> &mut Tab {
    let i = h.app.c.active;
    &mut h.app.c.tabs[i]
}

/// Bruno's getEffectiveAuthSource: the nearest folder whose own auth sets
/// a mode other than Inherit (a folder file without an auth block sets
/// none, so it is passed over), else the collection.
#[test]
fn inherited_auth_source_walks_up_like_bruno() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("api");
    fs::create_dir_all(root.join("a/b/c"))?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    fs::write(
        root.join("collection.bru"),
        "auth {\n  mode: apikey\n}\n\nauth:apikey {\n  key: k\n  value: v\n  placement: header\n}\n",
    )?;
    fs::write(
        root.join("a/folder.bru"),
        "meta {\n  name: A\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: from-a\n}\n",
    )?;
    fs::write(
        root.join("a/b/folder.bru"),
        "meta {\n  name: B\n}\n\nauth {\n  mode: inherit\n}\n",
    )?;
    // No auth block at all: Bruno's folder auth is {} and is skipped.
    fs::write(root.join("a/b/c/folder.bru"), "meta {\n  name: C\n}\n")?;
    let request = root.join("a/b/c/r.bru");
    let source = crate::folderconfig::request_inherited(&root, &request);
    assert_eq!(source.folder.as_deref(), Some(root.join("a").as_path()));
    assert_eq!(source.mode, "bearer");
    assert!(source
        .auth
        .iter()
        .any(|f| f.name == "token" && f.value == "from-a"));

    // A folder set to No Auth is a source of its own (Bruno skips only
    // Inherit here), so the request shows "No Auth" from it.
    fs::write(
        root.join("a/b/folder.bru"),
        "meta {\n  name: B\n}\n\nauth {\n  mode: none\n}\n",
    )?;
    let source = crate::folderconfig::request_inherited(&root, &request);
    assert_eq!(source.folder.as_deref(), Some(root.join("a/b").as_path()));
    assert_eq!(source.mode, "none");

    // Nothing in the folders: the collection's.
    let top = crate::folderconfig::request_inherited(&root, &root.join("r.bru"));
    assert_eq!((top.folder, top.mode.as_str()), (None, "apikey"));
    // A collection without auth: Bruno's mode is none.
    fs::write(root.join("collection.bru"), "meta {\n  name: api\n}\n")?;
    let top = crate::folderconfig::request_inherited(&root, &root.join("r.bru"));
    assert_eq!(top.mode, "none");
    Ok(())
}

/// The inherited view names the folder by its display name (Bruno's
/// `i.name`) and the link hover reads "Open {mode} auth in {name}".
#[test]
fn smoke_inherited_auth_from_a_folder_names_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_path_buf();
    let folder = root.join("users");
    fs::create_dir(&folder)?;
    fs::write(
        folder.join("folder.bru"),
        "meta {\n  name: Team Users\n}\n\nauth {\n  mode: basic\n}\n\nauth:basic {\n  username: alice\n  password: p\n}\n",
    )?;
    let moved = folder.join("ping.bru");
    let text = fs::read_to_string(&path)?.replace("auth: none", "auth: inherit");
    fs::write(&moved, text)?;
    fs::remove_file(&path)?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    h.app.c.sidebar.expand(&folder);
    h.frames(2);
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && active(h).path() == Some(moved.as_path())
    });
    h.click("Auth");
    h.wait_for("Auth inherited from");
    h.wait_for("Team Users:");
    h.until("the inherited username", |h| h.shows("alice"));
    // The link opens the folder's Auth settings.
    let link =
        find_in(&h, "Basic Auth", |r| !in_sidebar(r) && r.top() > 200.).expect("the mode link");
    h.click_at(link.center());
    h.until("the folder settings", |h| {
        h.app.c.folder.as_ref().is_some_and(|p| p.dir == folder)
    });
    Ok(())
}

/// Three tabs: dragging the first onto the last puts it last, and the
/// active tab (another one) stays active.
#[test]
fn smoke_drag_first_of_three_tabs_to_the_end() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    active_mut(&mut h).preview = false;
    h.app.new_tab();
    active_mut(&mut h).request.name = "Second".into();
    h.app.new_tab();
    active_mut(&mut h).request.name = "Third".into();
    // The middle tab is the active one.
    h.app.c.active = 1;
    h.frames(3);
    let strip = |r: Rect| !in_sidebar(r) && r.top() < 140.;
    let ids: Vec<u64> = h.app.c.tabs.iter().map(|t| t.id).collect();
    let first = find_in(&h, "Ping", strip).expect("Ping tab");
    let third = find_in(&h, "Third", strip).expect("Third tab");
    h.drag(first.center(), third.center());
    let names: Vec<&str> = h
        .app
        .c
        .tabs
        .iter()
        .map(|t| t.request.name.as_str())
        .collect();
    assert_eq!(names, ["Second", "Third", "Ping"]);
    assert_eq!(active(&h).id, ids[1]);
    Ok(())
}

/// Select the body editor's whole text, right-click it and open the
/// "Set as variable" popover.
fn set_as_variable_on_body(h: &mut Harness, body: &str) -> Rect {
    let at = find_in(h, body, |r| !in_sidebar(r) && r.top() > 150.).expect("the body text");
    // Drag across the text to select it.
    h.drag(
        at.left_center() - vec2(1., 0.),
        at.right_center() + vec2(3., 0.),
    );
    h.frames(1);
    h.click_with(at.center(), PointerButton::Secondary);
    h.frames(1);
    h.click("Set as variable");
    h.wait_for("Variable name");
    h.frames(2);
    at
}

/// A text body: select all, "Set as variable", a name: the selection
/// becomes {{name}} and the request gets the variable, typed as it reads.
#[test]
fn smoke_set_as_variable_from_the_body_to_the_request() -> Result<()> {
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
    h.until("the text body", |h| active(h).request.body_type == "text");
    active_mut(&mut h).section = editor::Section::Body;
    h.frames(3);
    set_as_variable_on_body(&mut h, "4242");
    // Bruno's default scope is the request; the badge says so.
    assert!(h.shows("Request"));
    assert!(h.shows("Set Variable") && h.shows("Cancel"));
    h.type_text("answer");
    h.frames(1);
    h.click("Set Variable");
    h.until("the body to change", |h| {
        active(h).request.body.contains("{{answer}}")
    });
    assert_eq!(active(&h).request.body.trim(), "{{answer}}");
    let var = active(&h)
        .request
        .vars
        .iter()
        .find(|v| v.name == "answer")
        .cloned()
        .expect("the request variable");
    assert_eq!(var.value, "4242");
    // Bruno's inferDataTypeFromText: a number.
    assert_eq!(var.data_type, "number");
    Ok(())
}

/// The same name again in the same scope: "Overwrite" and Bruno's
/// "Replaces the existing …" warning.
#[test]
fn smoke_set_as_variable_existing_name_offers_overwrite() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let text = fs::read_to_string(&path)?
        .replace("get {", "post {")
        .replace("body: none", "body: text")
        + "\nbody:text {\n  hello\n}\n\nvars:pre-request {\n  greeting: old\n}\n";
    fs::write(&path, text)?;
    let ctx = h.ctx.clone();
    let root = path.parent().unwrap().to_path_buf();
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    open_ping(&mut h, &path);
    h.until("the vars", |h| !active(h).request.vars.is_empty());
    active_mut(&mut h).section = editor::Section::Body;
    h.frames(5);
    set_as_variable_on_body(&mut h, "hello");
    h.type_text("greeting");
    h.frames(3);
    h.until("the overwrite warning", |h| {
        h.shows("Replaces the existing \"greeting\" in")
    });
    h.wait_for("Overwrite");
    assert!(!h.shows("Set Variable"));
    h.click("Overwrite");
    h.until("the body to change", |h| {
        active(h).request.body.contains("{{greeting}}")
    });
    let values: Vec<&str> = active(&h)
        .request
        .vars
        .iter()
        .filter(|v| v.name == "greeting")
        .map(|v| v.value.as_str())
        .collect();
    assert_eq!(values, ["hello"], "replaced, not added twice");
    Ok(())
}

/// The Open collection modal's Git page: while a clone runs the other
/// pages are locked; closing the modal stops Git and removes the
/// half-made folder.
#[test]
fn smoke_git_page_close_stops_the_clone_and_removes_its_folder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // A server that takes the connection and never answers: the clone
    // waits on it.
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let held = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    {
        let held = held.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                held.lock().unwrap().push(stream);
            }
        });
    }
    let mut h = Harness::new()?;
    h.app.prefs.app.general.default_location = dir.path().to_string_lossy().into_owned();
    h.app.open_collection_modal(Some(OpenPage::Git));
    let url = h.wait_for("Repository URL");
    h.frames(2);
    // The URL field is right under its label.
    let field = pos2(url.left() + 120., url.bottom() + 16.);
    h.click_at(field);
    h.type_text(&format!("https://127.0.0.1:{port}/team/api.git"));
    h.frames(2);
    h.click("Clone");
    let target = dir.path().join("api");
    h.until("the clone to start", |h| {
        h.app
            .workspace_ui
            .git_page
            .as_ref()
            .is_some_and(|d| d.busy())
    });
    // Recents is locked while it runs.
    let recents = h.wait_for("Recents");
    h.click_at(recents.center());
    h.frames(2);
    assert_eq!(h.app.workspace_ui.open_page, OpenPage::Git);
    assert!(h.app.workspace_ui.git_page.is_some());
    // Closing the modal (Cancel) stops it.
    h.click("Cancel");
    h.until("the modal to close", |h| !h.app.workspace_ui.open_modal);
    assert!(h.app.workspace_ui.git_page.is_none());
    let start = std::time::Instant::now();
    while target.exists() {
        assert!(
            start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(20)),
            "the half-made clone stayed"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Ok(())
}

/// What "Set as variable" does with a request scope (CardAction::
/// SetFromSelection → define_variable): the tab gets the variable, typed,
/// and the request file is written with it, as Bruno's saveRequest does.
/// D39⑤ says the tab is not saved; this records what happens.
#[test]
fn request_scope_variable_from_a_selection_is_written_to_the_tab_and_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    open_ping(&mut h, &path);
    let focus = h.app.var_focus();
    let ctx = h.ctx.clone();
    h.app.define_variable(
        &ctx,
        &focus,
        "answer",
        "4242",
        crate::varpanel::AddScope::Request,
        Some(crate::varpanel::infer_data_type("4242")),
    );
    let var = active(&h)
        .request
        .vars
        .iter()
        .find(|v| v.name == "answer")
        .cloned()
        .expect("the request variable");
    assert_eq!(
        (var.value.as_str(), var.data_type.as_str()),
        ("4242", "number")
    );
    h.until("the file to be written", |_| {
        fs::read_to_string(&path).is_ok_and(|t| t.contains("answer: 4242"))
    });
    h.until("the tab to be saved", |h| !active(h).dirty);
    Ok(())
}
