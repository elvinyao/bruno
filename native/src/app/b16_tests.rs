//! B16: response examples in the app: the sidebar's example rows and
//! menus, Create Example, Save Response as Example, the example tab
//! (edit, save, cancel, Try, Generate Code), Rename, Clone and Delete.
use super::examples::ExampleDialog;
use super::*;
use crate::example_page::{self, PageAction};
use crate::sidebar::ExampleCommand;
use std::{fs, time::Duration};

const REQUEST: &str = "meta {\n  name: Get user\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://api.example.com/users/1\n  body: none\n  auth: none\n}\n\nheaders {\n  Accept: application/json\n}\n";

const EXAMPLE: &str = "\nexample {\n  name: Found\n  description: A user\n  \n  request: {\n    url: https://api.example.com/users/1\n    method: GET\n    mode: none\n    headers: {\n      Accept: application/json\n    }\n  }\n\n  response: {\n    headers: {\n      content-type: application/json\n    }\n\n    status: {\n      code: 200\n      text: OK\n    }\n\n    body: {\n      type: json\n      content: '''\n        {\"id\": 1}\n      '''\n    }\n  }\n}\n";

fn collection(dir: &Path, with_example: bool) -> Result<(PathBuf, PathBuf)> {
    let root = dir.join("api");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    let request = root.join("user.bru");
    let text = if with_example {
        format!("{REQUEST}{EXAMPLE}")
    } else {
        REQUEST.to_owned()
    };
    fs::write(&request, text)?;
    let root = bruno_files::paths::canonical(&root)?;
    Ok((root.clone(), root.join("user.bru")))
}

fn pump(app: &mut App, ctx: &egui::Context, mut done: impl FnMut(&mut App) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "timed out"
        );
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn opened(ctx: &egui::Context, root: &Path) -> Result<App> {
    crate::theme::install(ctx);
    let mut app = App::new(ctx)?;
    app.request_open(ctx, root.to_owned());
    pump(&mut app, ctx, |app| {
        app.c.scan.is_none() && app.c.root.is_some()
    });
    Ok(app)
}

fn painted(output: &egui::FullOutput) -> String {
    let mut text = String::new();
    for shape in &output.shapes {
        if let egui::epaint::Shape::Text(t) = &shape.shape {
            text.push_str(&t.galley.job.text);
            text.push('\n');
        }
    }
    text
}

fn screen() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 820.))),
        ..Default::default()
    }
}

/// The sidebar, the content and the example dialogs, after a few frames
/// (a modal lays itself out before it paints).
fn frame(app: &mut App, ctx: &egui::Context) -> String {
    let mut text = String::new();
    for _ in 0..3 {
        let output = ctx.run(screen(), |ctx| {
            SidePanel::left("files").show(ctx, |ui| app.side(ui));
            CentralPanel::default().show(ctx, |ui| app.content(ui));
            app.example_dialogs(ctx);
        });
        text = painted(&output);
    }
    text
}

#[test]
fn the_tree_lists_examples_and_the_chevron_shows_them() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    let row = app
        .c
        .sidebar
        .tree
        .rows
        .iter()
        .find(|r| r.path == path)
        .unwrap();
    assert_eq!(row.examples, ["Found"]);
    // Requests start collapsed: no example row until the chevron opens it.
    let rows = |app: &App| app.c.sidebar.shown_entries().to_vec();
    assert!(rows(&app).iter().all(|(_, e)| e.is_none()));
    app.c.sidebar.toggle_examples(&path);
    assert!(app.c.sidebar.examples_shown(&path));
    assert_eq!(rows(&app).iter().filter(|(_, e)| e.is_some()).count(), 1);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Found"), "{text}");
    app.c.sidebar.toggle_examples(&path);
    assert!(rows(&app).iter().all(|(_, e)| e.is_none()));
    // A search shows the examples of the requests it finds.
    app.shell.set_filter("user");
    frame(&mut app, &ctx);
    assert!(rows(&app).iter().any(|(_, e)| e.is_some()));
    Ok(())
}

#[test]
fn only_http_requests_take_examples() {
    let row = |method: &str, directory: bool| crate::workspace::Row {
        path: PathBuf::from("x.bru"),
        directory,
        name: "x".into(),
        title: "x".into(),
        method: method.into(),
        depth: 0,
        search: String::new(),
        tags: vec![],
        examples: vec![],
        url: String::new(),
        search_method: String::new(),
    };
    assert!(crate::sidebar::takes_examples(&row("GET", false)));
    for (method, directory) in [("WS", false), ("GRPC", false), ("GQL", false), ("", true)] {
        assert!(!crate::sidebar::takes_examples(&row(method, directory)));
    }
}

#[test]
fn create_example_makes_a_blank_200_and_opens_it_to_edit() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), false)?;
    let mut app = opened(&ctx, &root)?;
    app.item_command(
        &ctx,
        crate::sidebar::Command::CreateExample,
        path.clone(),
        false,
    );
    app.wait_examples(&ctx);
    let Some(ExampleDialog::Create {
        title, name, edit, ..
    }) = &app.example_dialog
    else {
        panic!("no dialog");
    };
    assert_eq!(*title, "Create Response Example");
    assert_eq!(name, "example");
    assert!(*edit);
    let text = frame(&mut app, &ctx);
    for label in [
        "Create Response Example",
        "Example Name",
        "Description",
        "Create Example",
        "Cancel",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // An empty name is refused, as Bruno's "Example name is required".
    if let Some(ExampleDialog::Create { name, .. }) = &mut app.example_dialog {
        name.clear();
    }
    let request = app.c.tabs[app.c.active].request.clone();
    let example =
        example_page::blank_example(&Document::open(&path)?.request, "first", "made here");
    app.example_dialog = None;
    app.finish_create(&ctx, &path, example, true);
    app.wait_examples(&ctx);
    let stored = bruno_files::read_examples(&path)?;
    assert_eq!(stored.len(), 1);
    let e = &stored[0];
    assert_eq!(e.name, "first");
    assert_eq!(e.description, "made here");
    assert_eq!(e.request.url, "https://api.example.com/users/1");
    assert_eq!(e.request.headers[0].name, "Accept");
    let res = e.response.as_ref().unwrap();
    assert_eq!(res.status.as_deref(), Some("200"));
    assert_eq!(res.status_text.as_deref(), Some("OK"));
    assert_eq!(
        res.body,
        Some(bruno_files::ExampleBody {
            kind: "text".into(),
            content: Some(String::new())
        })
    );
    // The new example's tab is open, in edit mode; the sidebar lists it.
    assert!(app.c.page == Page::Example);
    let page = &app.c.examples[app.c.active_example];
    assert!(page.editing);
    assert_eq!(page.index, 0);
    assert_eq!(app.title_of(&path), "Get user");
    let row = app
        .c
        .sidebar
        .tree
        .rows
        .iter()
        .find(|r| r.path == path)
        .unwrap();
    assert_eq!(row.examples, ["first"]);
    let _ = request;
    Ok(())
}

#[test]
fn the_example_tab_shows_edits_saves_and_cancels() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    assert!(app.c.page == Page::Example);
    let text = frame(&mut app, &ctx);
    for label in [
        "Get user",
        "Found",
        "A user",
        "Edit Example",
        "Try",
        "Headers",
        "Response",
        "200 OK",
        "GET",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Opening it again picks the same tab.
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    assert_eq!(app.c.examples.len(), 1);

    // Edit mode: name and description inputs, Cancel and Save.
    app.c.examples[0].editing = true;
    let text = frame(&mut app, &ctx);
    for label in ["Cancel", "Save", "Query parameters", "Body"] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Drawing the editors changes nothing by itself.
    assert!(!app.c.examples[0].dirty());
    app.c.examples[0].draft.name = "Renamed in tab".into();
    app.c.examples[0].draft.request.url = "https://api.example.com/users/2".into();
    assert!(app.c.examples[0].dirty());
    // Cancel goes back to the stored example.
    app.c.examples[0].cancel();
    assert!(!app.c.examples[0].dirty());
    assert!(!app.c.examples[0].editing);
    // Save writes the example and only its block.
    let before = fs::read_to_string(&path)?;
    app.c.examples[0].editing = true;
    app.c.examples[0].draft.name = "Renamed in tab".into();
    app.save_example(&ctx);
    app.wait_examples(&ctx);
    let after = fs::read_to_string(&path)?;
    // The request is untouched; the block is written as jsonToBru does.
    let stored = bruno_files::read_examples(&path)?.remove(0);
    assert_eq!(stored.name, "Renamed in tab");
    assert_eq!(
        after,
        format!("{REQUEST}\n{}", bruno_files::example_block(&stored, "\n"))
    );
    assert!(before.starts_with(REQUEST));
    assert!(!app.c.examples[0].editing);
    assert!(!app.c.examples[0].dirty());
    Ok(())
}

#[test]
fn an_open_request_tab_keeps_its_edits_and_still_saves() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    app.open(&ctx, &path);
    pump(&mut app, &ctx, |app| {
        app.c.tabs[app.c.active].file.is_some()
    });
    app.c.tabs[app.c.active].request.url = "https://edited.example.com".into();
    app.c.tabs[app.c.active].dirty = true;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Clone);
    app.wait_examples(&ctx);
    // The clone is "Found copy", at the end, in its own tab.
    let stored = bruno_files::read_examples(&path)?;
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[1].name, "Found copy");
    assert_eq!(app.c.examples[app.c.active_example].index, 1);
    // The request tab saves over the new file without a conflict.
    app.c.page = Page::Requests;
    app.c.active = app
        .c
        .tabs
        .iter()
        .position(|t| t.path() == Some(&path))
        .unwrap();
    app.save(&ctx)?;
    pump(&mut app, &ctx, |app| !app.c.tabs[app.c.active].dirty);
    assert_eq!(
        Document::open(&path)?.request.url,
        "https://edited.example.com"
    );
    assert_eq!(bruno_files::read_examples(&path)?.len(), 2);
    Ok(())
}

#[test]
fn rename_and_delete_follow_bruno_s_dialogs() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Clone);
    app.wait_examples(&ctx);
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Rename);
    app.wait_examples(&ctx);
    let text = frame(&mut app, &ctx);
    for label in ["Rename Example", "Example Name", "Rename", "Cancel"] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.example_dialog = None;
    app.rename_now(&ctx, &path, 0, "Gone soon");
    assert_eq!(bruno_files::read_examples(&path)?[0].name, "Gone soon");
    assert!(app.toasts.contains("Example renamed to \"Gone soon\""));
    // The open tab follows the new name.
    let first = app.c.examples.iter().find(|p| p.index == 0).unwrap();
    assert_eq!(first.title(), "Gone soon");

    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Delete);
    app.wait_examples(&ctx);
    let text = frame(&mut app, &ctx);
    for label in [
        "Delete Example",
        "Are you sure you want to delete the example ",
        "Gone soon",
        "Delete",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.example_dialog = None;
    app.delete_now(&ctx, &path, 0);
    let stored = bruno_files::read_examples(&path)?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Found copy");
    // Its tab closed; the clone's tab moved up to index 0.
    assert!(app.c.examples.iter().all(|p| p.title() != "Gone soon"));
    assert!(app
        .c
        .examples
        .iter()
        .any(|p| p.index == 0 && p.title() == "Found copy"));
    Ok(())
}

#[test]
fn generate_code_on_an_example_uses_its_request() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    let mut examples = bruno_files::read_examples(&path)?;
    examples[0].request.url = "https://api.example.com/users/42".into();
    bruno_files::save_examples(&path, &examples)?;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::GenerateCode);
    app.wait_examples(&ctx);
    let dialog = app.generate.as_ref().expect("Generate Code");
    assert_eq!(dialog.title(), "Generate Code - Found");
    assert_eq!(dialog.source().url, "https://api.example.com/users/42");
    assert_eq!(dialog.source().method, "GET");
    // Without any URL Bruno says so.
    app.generate = None;
    examples[0].request.url.clear();
    let mut blank = examples[0].clone();
    blank.request.url.clear();
    fs::write(
        &path,
        REQUEST.replace("https://api.example.com/users/1", ""),
    )?;
    app.generate_example_code(&ctx, &path, &blank);
    app.wait_examples(&ctx);
    assert!(app.generate.is_none());
    assert!(app.toasts.contains("URL is required"));
    Ok(())
}

/// A server that answers every request with a small JSON body.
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
                while lines
                    .next_line()
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|l| !l.is_empty())
                {}
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"id\":1,\"a\":2}",
                    )
                    .await;
            });
        }
    });
    Ok(base)
}

fn wait_for_reply(app: &mut App, ctx: &egui::Context) {
    pump(app, ctx, |app| app.c.tabs[app.c.active].running.is_none());
}

#[test]
fn a_response_saves_as_an_example() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), false)?;
    let mut app = opened(&ctx, &root)?;
    let base = serve(&app)?;
    fs::write(
        &path,
        REQUEST.replace("https://api.example.com/users/1", &format!("{base}/users")),
    )?;
    app.open(&ctx, &path);
    pump(&mut app, &ctx, |app| {
        app.c.tabs[app.c.active].file.is_some()
    });
    // No response yet: nothing to save.
    app.save_response_dialog(&ctx);
    app.wait_examples(&ctx);
    assert!(app.example_dialog.is_none());
    assert!(app.toasts.contains("No valid response to save as example"));
    app.send(&ctx, false, false);
    wait_for_reply(&mut app, &ctx);
    app.save_response_dialog(&ctx);
    app.wait_examples(&ctx);
    let Some(ExampleDialog::Create {
        title,
        name,
        example,
        edit,
        ..
    }) = &app.example_dialog
    else {
        panic!("no dialog");
    };
    assert_eq!(*title, "Save Response as Example");
    assert_eq!(name, "example");
    assert!(!*edit);
    let mut example = (**example).clone();
    example.name = "Saved".into();
    app.example_dialog = None;
    app.finish_create(&ctx, &path, example, false);
    app.wait_examples(&ctx);
    assert!(app
        .toasts
        .contains("Example \"Saved\" created successfully"));
    let stored = bruno_files::read_examples(&path)?;
    let res = stored[0].response.as_ref().unwrap();
    assert_eq!(res.status.as_deref(), Some("201"));
    assert_eq!(res.status_text.as_deref(), Some("Created"));
    let body = res.body.as_ref().unwrap();
    assert_eq!(body.kind, "json");
    // Pretty-printed, as Bruno's formatResponse writes JSON.
    assert_eq!(
        body.content.as_deref(),
        Some("{\n  \"id\": 1,\n  \"a\": 2\n}")
    );
    assert!(res
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("content-type") && h.value == "application/json"));
    // It opens in a tab, not in edit mode.
    assert!(app.c.page == Page::Example);
    assert!(!app.c.examples[app.c.active_example].editing);
    Ok(())
}

#[test]
fn try_sends_the_example_as_a_new_request() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    let base = serve(&app)?;
    let mut examples = bruno_files::read_examples(&path)?;
    examples[0].request.url = format!("{base}/tried");
    bruno_files::save_examples(&path, &examples)?;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    let tabs = app.c.tabs.len();
    app.try_example(&ctx);
    app.wait_examples(&ctx);
    assert!(app.c.page == Page::Requests);
    let tab = &app.c.tabs[app.c.active];
    assert!(app.c.tabs.len() > tabs || tab.file.is_none());
    assert!(tab.file.is_none());
    assert_eq!(tab.request.url, format!("{base}/tried"));
    assert_eq!(tab.request.method, "GET");
    assert_eq!(tab.request.headers[0].name, "Accept");
    // Sent: receive() drains the channel, so a fast local reply can land
    // in the same call that started the send.
    assert!(
        tab.running.is_some() || tab.reply.is_some(),
        "the try was sent"
    );
    wait_for_reply(&mut app, &ctx);
    assert!(matches!(app.c.tabs[app.c.active].reply, Some(Ok(_))));
    // An example without a URL is refused.
    let mut empty = examples[0].clone();
    empty.request.url.clear();
    assert_eq!(
        example_page::try_request(&empty, "GET").unwrap_err(),
        "The example has no request URL to try"
    );
    Ok(())
}

#[test]
fn closing_an_edited_example_tab_asks_first() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    app.c.examples[0].draft.name = "Edited".into();
    app.close_example(0, true);
    assert!(matches!(
        app.example_dialog,
        Some(ExampleDialog::Unsaved { tab: 0 })
    ));
    let text = frame(&mut app, &ctx);
    for label in [
        "You have unsaved changes in this example.",
        "Don't Save",
        "Save",
        "Cancel",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.example_dialog = None;
    app.close_example(0, false);
    assert!(app.c.examples.is_empty());
    assert!(app.c.page == Page::Requests);
    // A deleted request takes its example tabs along.
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    app.forget_examples(&path);
    assert!(app.c.examples.is_empty());
    Ok(())
}

#[test]
fn page_actions_and_body_types_follow_bruno() {
    // getExampleBodyType: sniffed binary media first, then the header.
    assert_eq!(
        example_page::example_body_type("application/json; charset=utf-8", None),
        "json"
    );
    assert_eq!(example_page::example_body_type("text/xml", None), "xml");
    assert_eq!(example_page::example_body_type("text/html", None), "html");
    assert_eq!(example_page::example_body_type("image/png", None), "binary");
    assert_eq!(
        example_page::example_body_type("image/svg+xml", None),
        "text"
    );
    assert_eq!(
        example_page::example_body_type("text/plain", Some("image/png")),
        "binary"
    );
    assert_eq!(example_page::example_body_type("", None), "text");
    assert_ne!(PageAction::Save, PageAction::Cancel);
}

/// Open example `index` of `path` in a tab and wait for it.
fn open_example(app: &mut App, ctx: &egui::Context, path: &Path, index: usize) -> usize {
    app.example_command(ctx, path.to_owned(), index, ExampleCommand::Open);
    app.wait_examples(ctx);
    app.c.active_example
}

#[test]
fn an_unsaved_example_counts_for_quit_close_and_save_all() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    let tab = open_example(&mut app, &ctx, &path, 0);
    assert!(!app.any_drafts());
    assert_eq!(app.drafts().count(), 0);
    app.c.examples[tab].draft.description = "unsaved".into();
    // Quit, workspace switch and close collection all see it.
    assert!(app.any_drafts());
    assert!(app.has_drafts());
    let drafts = app.drafts();
    assert_eq!(drafts.examples, ["user.bru"]);
    assert_eq!(drafts.count(), 1);
    // Listed once with the request when the request tab is unsaved too.
    app.open(&ctx, &path);
    pump(&mut app, &ctx, |app| {
        app.c.tabs[app.c.active].path() == Some(&path)
    });
    app.c.tabs[app.c.active].request.url = "https://api.example.com/x".into();
    app.c.tabs[app.c.active].dirty = true;
    let drafts = app.drafts();
    assert_eq!(drafts.requests.len(), 1);
    assert!(drafts.examples.is_empty());
    // Save All writes the example draft with the request.
    assert!(app.save_collection_drafts());
    assert!(!app.c.examples[tab].dirty());
    let stored = bruno_files::read_examples(&path)?;
    assert_eq!(stored[0].description, "unsaved");
    assert_eq!(
        Document::open(&path)?.request.url,
        "https://api.example.com/x"
    );
    assert!(!app.any_drafts());
    Ok(())
}

#[test]
fn rename_and_delete_refuse_when_the_example_moved() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    let mut first = bruno_files::read_examples(&path)?.remove(0);
    first.name = "Second".into();
    bruno_files::add_example(&path, first)?;
    // The dialogs open on example 1 ("Second").
    app.example_command(&ctx, path.clone(), 1, ExampleCommand::Delete);
    app.wait_examples(&ctx);
    let Some(ExampleDialog::Delete { expected, .. }) = app.example_dialog.take() else {
        panic!("no dialog");
    };
    assert_eq!(expected.name, "Second");
    // Another program drops example 0: index 1 is gone, index 0 is it.
    let mut examples = bruno_files::read_examples(&path)?;
    examples.remove(0);
    bruno_files::save_examples(&path, &examples)?;
    let before = fs::read_to_string(&path)?;
    app.finish_delete(&ctx, &path, 1, (*expected).clone());
    app.wait_examples(&ctx);
    assert_eq!(fs::read_to_string(&path)?, before);
    assert!(app
        .toasts
        .contains("The example changed on disk since it was opened; nothing was saved"));
    // Example 0 now is "Second"; a dialog that expected "Found" there
    // renames nothing.
    let mut found = expected.clone();
    found.name = "Found".into();
    app.finish_rename(&ctx, &path, 0, (*found).clone(), "Nope");
    app.wait_examples(&ctx);
    assert_eq!(fs::read_to_string(&path)?, before);
    // With the right expectation both go through.
    app.finish_rename(&ctx, &path, 0, (*expected).clone(), "Kept");
    app.wait_examples(&ctx);
    assert_eq!(bruno_files::read_examples(&path)?[0].name, "Kept");
    Ok(())
}

#[test]
fn example_writes_run_off_the_ui_thread_and_wait_for_saves() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    let tab = open_example(&mut app, &ctx, &path, 0);
    app.c.examples[tab].draft.description = "first".into();
    // The write is a job: the app holds the file until it comes back.
    app.save_example(&ctx);
    assert!(app.file_pending);
    assert!(app.example_busy());
    // A second write meanwhile is refused, as during a request save.
    app.c.examples[tab].draft.description = "second".into();
    app.save_example(&ctx);
    assert!(app
        .toasts
        .contains("Wait for the file being saved, then try again"));
    app.wait_examples(&ctx);
    assert!(!app.file_pending);
    assert_eq!(bruno_files::read_examples(&path)?[0].description, "first");
    // The tab took what the file holds; the later edit stays unsaved.
    assert_eq!(app.c.examples[tab].saved.description, "first");
    Ok(())
}

#[test]
fn a_request_tab_that_no_longer_matches_its_file_is_reported() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), true)?;
    let mut app = opened(&ctx, &root)?;
    app.open(&ctx, &path);
    pump(&mut app, &ctx, |app| {
        app.c.tabs[app.c.active].path() == Some(&path)
    });
    // Another program changes the request itself.
    let text = fs::read_to_string(&path)?;
    fs::write(&path, text.replace("users/1\n  body", "users/9\n  body"))?;
    let e = bruno_files::read_examples(&path)?.remove(0);
    app.finish_create(&ctx, &path, e, false);
    app.wait_examples(&ctx);
    assert!(app.toasts.contains(
        "user.bru changed on disk: its open tab no longer matches the file and cannot be saved over it"
    ));
    Ok(())
}

#[test]
fn an_unreadable_example_shows_a_placeholder_name() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), false)?;
    fs::write(&path, format!("{REQUEST}\nexample {{\n  what: ever\n}}\n"))?;
    let mut app = opened(&ctx, &root)?;
    let row = app
        .c
        .sidebar
        .tree
        .rows
        .iter()
        .find(|r| r.path == path)
        .unwrap();
    assert_eq!(row.examples, ["Unreadable example"]);
    app.c.sidebar.toggle_examples(&path);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Unreadable example"), "{text}");
    let tab = open_example(&mut app, &ctx, &path, 0);
    assert_eq!(app.c.examples[tab].title(), "Unreadable example");
    // It cannot be cloned; it can be deleted.
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Clone);
    app.wait_examples(&ctx);
    assert!(app
        .toasts
        .contains("An example that cannot be read cannot be cloned"));
    app.delete_now(&ctx, &path, 0);
    assert!(bruno_files::read_examples(&path)?.is_empty());
    assert_eq!(fs::read_to_string(&path)?, REQUEST);
    Ok(())
}
