//! QA for B16 (response examples) in the app: Save Response as Example
//! then edit, save and cancel; an unsaved request draft across every
//! example operation; the quit check; the sidebar's virtualised example
//! rows, chevron and selection; Try and Generate Code on an example.
use super::examples::ExampleDialog;
use super::*;
use crate::sidebar::ExampleCommand;
use bruno_files::{Example, ExampleBody, ExampleResponse, Field};
use std::{fs, time::Duration};

const REQUEST: &str = "meta {\n  name: Get user\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://api.example.com/users/1\n  body: none\n  auth: none\n}\n\nheaders {\n  Accept: application/json\n}\n\nscript:pre-request {\n  if (true) {\n    bru.setVar(\"x\", 1);\n  }\n}\n\ntests {\n  test(\"ok\", () => {});\n}\n\ndocs {\n  # Docs\n}\n";

fn example(name: &str, url: &str) -> Example {
    Example {
        name: name.into(),
        request: Request {
            url: url.into(),
            method: "GET".into(),
            body_type: "none".into(),
            headers: vec![Field {
                name: "Accept".into(),
                value: "application/json".into(),
                ..Field::default()
            }],
            ..Request::default()
        },
        response: Some(ExampleResponse {
            status: Some("200".into()),
            status_text: Some("OK".into()),
            headers: vec![],
            body: Some(ExampleBody {
                kind: "json".into(),
                content: Some("{\"id\": 1}".into()),
            }),
        }),
        ..Example::default()
    }
}

/// A collection whose `user.bru` holds `examples` examples.
fn collection(dir: &Path, examples: usize) -> Result<(PathBuf, PathBuf)> {
    let root = dir.join("api");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    let mut text = REQUEST.to_owned();
    for n in 0..examples {
        text.push('\n');
        text.push_str(&bruno_files::example_block(
            &example(&format!("ex {n}"), "https://api.example.com/users/1"),
            "\n",
        ));
    }
    fs::write(root.join("user.bru"), text)?;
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

/// Let file events and rescans land.
fn settle(app: &mut App, ctx: &egui::Context) {
    for _ in 0..40 {
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    pump(app, ctx, |app| app.c.scan.is_none());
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

fn open_tab(app: &mut App, ctx: &egui::Context, path: &Path) {
    app.open(ctx, path);
    pump(app, ctx, |app| {
        app.c.tabs[app.c.active].path() == Some(path)
    });
}

fn screen(events: Vec<egui::Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 820.))),
        events,
        ..Default::default()
    }
}

/// Painted texts with where they were painted.
pub(super) fn texts(output: &egui::FullOutput) -> Vec<(String, Rect)> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(t) => Some((
                t.galley.job.text.clone(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

fn run(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
    let output = ctx.run(screen(events), |ctx| {
        SidePanel::left("files").show(ctx, |ui| app.side(ui));
        CentralPanel::default().show(ctx, |ui| app.content(ui));
        app.example_dialogs(ctx);
    });
    texts(&output)
}

fn frame(app: &mut App, ctx: &egui::Context) -> Vec<(String, Rect)> {
    let mut out = vec![];
    for _ in 0..3 {
        out = run(app, ctx, vec![]);
    }
    out
}

fn click(app: &mut App, ctx: &egui::Context, pos: Pos2) {
    use egui::{Event, Modifiers, PointerButton};
    run(app, ctx, vec![Event::PointerMoved(pos)]);
    let press = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    run(app, ctx, vec![press(true)]);
    run(app, ctx, vec![press(false)]);
    run(app, ctx, vec![]);
}

pub(super) fn painted<'a>(texts: &'a [(String, Rect)], text: &str) -> Option<&'a Rect> {
    texts.iter().find(|(t, _)| t == text).map(|(_, r)| r)
}

/// A server that answers with `answer` until the app goes away.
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
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nX-Brace: }}\r\nContent-Length: 13\r\nConnection: close\r\n\r\n}\n~tilde\n}} x",
                    )
                    .await;
            });
        }
    });
    Ok(base)
}

#[test]
fn qa_a_saved_response_example_edits_cancels_and_saves() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 0)?;
    let mut app = opened(&ctx, &root)?;
    let base = serve(&app)?;
    let source = REQUEST.replace("https://api.example.com/users/1", &format!("{base}/u"));
    fs::write(&path, &source)?;
    settle(&mut app, &ctx);
    open_tab(&mut app, &ctx, &path);
    app.send(&ctx, false, false);
    pump(&mut app, &ctx, |app| {
        app.c.tabs[app.c.active].running.is_none()
    });
    app.save_response_dialog(&ctx);
    app.wait_examples(&ctx);
    let Some(ExampleDialog::Create { example, .. }) = &app.example_dialog else {
        panic!(
            "no dialog: {:?} {:?}",
            app.c.tabs[app.c.active]
                .reply
                .as_ref()
                .map(|r| r.as_ref().err().map(|e| format!("{e:#}"))),
            app.c.tabs[app.c.active].request.url
        );
    };
    let mut example = (**example).clone();
    example.name = "From response".into();
    app.example_dialog = None;
    app.finish_create(&ctx, &path, example, false);
    app.wait_examples(&ctx);
    // Only the example block was added; the body with braces and tildes
    // reads back as received.
    let text = fs::read_to_string(&path)?;
    assert!(text.starts_with(&source), "{text}");
    let stored = bruno_files::read_examples(&path)?.remove(0);
    let body = stored.response.as_ref().unwrap().body.clone().unwrap();
    assert_eq!(body.content.as_deref(), Some("}\n~tilde\n}} x"));
    assert!(stored
        .response
        .as_ref()
        .unwrap()
        .headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case("x-brace") && h.value == "}}"));

    // Edit, then Cancel: the draft goes back and nothing is written.
    let page = app.c.active_example;
    assert!(app.c.page == Page::Example);
    app.c.examples[page].editing = true;
    frame(&mut app, &ctx);
    let draft = &mut app.c.examples[page].draft;
    draft.name = "Edited".into();
    draft.response.as_mut().unwrap().status = Some("500".into());
    assert!(app.c.examples[page].dirty());
    app.c.examples[page].cancel();
    assert_eq!(app.c.examples[page].draft, stored);
    assert_eq!(fs::read_to_string(&path)?, text);

    // Edit, then Save: only the block changes and the tab is clean.
    app.c.examples[page].editing = true;
    let draft = &mut app.c.examples[page].draft;
    draft.name = "Edited".into();
    draft.response.as_mut().unwrap().status = Some("500".into());
    app.save_example(&ctx);
    app.wait_examples(&ctx);
    let after = fs::read_to_string(&path)?;
    assert!(after.starts_with(&source), "{after}");
    let back = bruno_files::read_examples(&path)?.remove(0);
    assert_eq!(back.name, "Edited");
    assert_eq!(back.status_code(), Some(500));
    assert_eq!(
        back.response.unwrap().body.unwrap().content.as_deref(),
        Some("}\n~tilde\n}} x")
    );
    assert!(!app.c.examples[page].dirty());
    assert!(!app.c.examples[page].editing);
    // The request tab saw nothing change.
    let tab = app.c.tabs.iter().find(|t| t.path() == Some(&path)).unwrap();
    assert!(!tab.dirty);
    Ok(())
}

#[test]
fn qa_an_unsaved_request_draft_survives_every_example_operation() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 1)?;
    let mut app = opened(&ctx, &root)?;
    open_tab(&mut app, &ctx, &path);
    let tab_id = app.c.tabs[app.c.active].id;
    app.c.tabs[app.c.active].request.url = "https://draft.example.com".into();
    app.c.tabs[app.c.active].request.docs = "draft docs".into();
    app.c.tabs[app.c.active].dirty = true;
    let check = |app: &mut App, ctx: &egui::Context, step: &str| {
        settle(app, ctx);
        let tab = app.c.tabs.iter().find(|t| t.id == tab_id).expect(step);
        assert!(tab.dirty, "{step}");
        assert_eq!(tab.request.url, "https://draft.example.com", "{step}");
        assert_eq!(tab.request.docs, "draft docs", "{step}");
        // The file's request is still the saved one.
        assert_eq!(
            Document::open(tab.path().unwrap()).unwrap().request.url,
            "https://api.example.com/users/1",
            "{step}"
        );
    };
    // Create from the request menu: the example copies the draft.
    app.create_example_dialog(&ctx, path.clone());
    app.wait_examples(&ctx);
    let Some(ExampleDialog::Create { example, .. }) = &app.example_dialog else {
        panic!("no dialog");
    };
    let mut created = (**example).clone();
    assert_eq!(created.request.url, "https://draft.example.com");
    created.name = "Created".into();
    app.example_dialog = None;
    app.finish_create(&ctx, &path, created, true);
    app.wait_examples(&ctx);
    check(&mut app, &ctx, "create");
    app.rename_now(&ctx, &path, 0, "Renamed");
    check(&mut app, &ctx, "rename");
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Clone);
    app.wait_examples(&ctx);
    check(&mut app, &ctx, "clone");
    app.open_example_page(&ctx, &path, 1, true);
    app.wait_examples(&ctx);
    let page = app.c.active_example;
    app.c.examples[page].draft.description = "saved from the tab".into();
    app.save_example(&ctx);
    app.wait_examples(&ctx);
    check(&mut app, &ctx, "save example");
    app.delete_now(&ctx, &path, 0);
    check(&mut app, &ctx, "delete");
    let names: Vec<_> = bruno_files::read_examples(&path)?
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["Created", "Renamed copy"]);
    // The draft saves over all of it and keeps the examples.
    app.c.page = Page::Requests;
    app.c.active = app.c.tabs.iter().position(|t| t.id == tab_id).unwrap();
    app.save(&ctx)?;
    pump(&mut app, &ctx, |app| !app.c.tabs[app.c.active].dirty);
    let saved = Document::open(&path)?.request;
    assert_eq!(saved.url, "https://draft.example.com");
    assert_eq!(saved.docs, "draft docs");
    let after = bruno_files::read_examples(&path)?;
    assert_eq!(after.len(), 2);
    assert_eq!(after[0].description, "saved from the tab");
    // Scripts and tests were not touched by any of it.
    let text = fs::read_to_string(&path)?;
    assert!(
        text.contains("script:pre-request {\n  if (true) {\n    bru.setVar(\"x\", 1);\n  }\n}\n")
    );
    assert!(text.contains("tests {\n  test(\"ok\", () => {});\n}\n"));
    Ok(())
}

#[test]
fn qa_an_example_tab_follows_deletes_of_earlier_examples() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 3)?;
    let mut app = opened(&ctx, &root)?;
    app.open_example_page(&ctx, &path, 2, true);
    app.wait_examples(&ctx);
    let page = app.c.active_example;
    app.c.examples[page].draft.description = "unsaved".into();
    app.delete_now(&ctx, &path, 0);
    // The tab now points at index 1 and keeps its unsaved edit.
    let p = &app.c.examples[page];
    assert_eq!(p.index, 1);
    assert_eq!(p.saved.name, "ex 2");
    assert_eq!(p.draft.description, "unsaved");
    assert!(p.dirty());
    app.save_example(&ctx);
    app.wait_examples(&ctx);
    let stored = bruno_files::read_examples(&path)?;
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[1].name, "ex 2");
    assert_eq!(stored[1].description, "unsaved");
    assert_eq!(stored[0].description, "");
    Ok(())
}

#[test]
fn qa_quitting_with_an_unsaved_example_edit_asks() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let (root, path) = collection(dir.path(), 1).unwrap();
    let mut app = opened(&ctx, &root).unwrap();
    assert!(!app.any_drafts());
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    app.c.examples[0].draft.name = "Edited".into();
    assert!(app.c.examples[0].dirty());
    assert!(app.any_drafts());
}

#[test]
fn qa_many_example_rows_are_virtualised_and_follow_the_chevron() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 400)?;
    let mut app = opened(&ctx, &root)?;
    let row = app
        .c
        .sidebar
        .tree
        .rows
        .iter()
        .find(|r| r.path == path)
        .unwrap();
    assert_eq!(row.examples.len(), 400);
    assert_eq!(row.examples[399], "ex 399");
    let entries = |app: &App| app.c.sidebar.shown_entries().to_vec();
    let tree_rows = entries(&app).len();
    assert!(entries(&app).iter().all(|(_, e)| e.is_none()));
    app.c.sidebar.toggle_examples(&path);
    let shown = entries(&app);
    assert_eq!(shown.len(), tree_rows + 400);
    // In file order, right below their request.
    let at = shown
        .iter()
        .position(|(i, e)| app.c.sidebar.tree.rows[*i].path == path && e.is_none())
        .unwrap();
    for n in 0..400 {
        assert_eq!(shown[at + 1 + n].1, Some(n));
    }
    // Only the rows in view are painted.
    let start = std::time::Instant::now();
    let texts = frame(&mut app, &ctx);
    assert!(painted(&texts, "ex 0").is_some());
    assert!(painted(&texts, "ex 399").is_none());
    let painted_rows = texts.iter().filter(|(t, _)| t.starts_with("ex ")).count();
    assert!(painted_rows < 60, "{painted_rows} example rows painted");
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(20)));

    // Clicking an example row opens that example, not the request.
    let at = *painted(&texts, "ex 3").unwrap();
    click(&mut app, &ctx, at.center());
    app.wait_examples(&ctx);
    assert!(app.c.page == Page::Example);
    assert_eq!(app.c.examples[app.c.active_example].index, 3);
    assert_eq!(app.c.examples[app.c.active_example].saved.name, "ex 3");

    // Deleting all but one keeps the list right; collapsing the
    // collection hides every row.
    let keep = bruno_files::read_examples(&path)?[..1].to_vec();
    bruno_files::save_examples(&path, &keep)?;
    app.c
        .sidebar
        .set_examples(&path, keep.iter().map(|e| e.name.clone()).collect());
    assert_eq!(entries(&app).len(), tree_rows + 1);
    app.c.sidebar.toggle_examples(&path);
    assert_eq!(entries(&app).len(), tree_rows);
    Ok(())
}

#[test]
fn qa_the_chevron_toggles_examples_and_the_name_opens_the_request() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 2)?;
    let mut app = opened(&ctx, &root)?;
    let texts = frame(&mut app, &ctx);
    let chevron = char::from_u32(crate::theme::Icon::ChevronRight as u32)
        .unwrap()
        .to_string();
    let name = *painted(&texts, "Get user").expect("request row");
    // The request's chevron: the right-pointing one on the request's row.
    let arrow = texts
        .iter()
        .filter(|(t, r)| *t == chevron && (r.center().y - name.center().y).abs() < 4.)
        .map(|(_, r)| *r)
        .next()
        .expect("request chevron");
    click(&mut app, &ctx, arrow.center());
    assert!(app.c.sidebar.examples_shown(&path));
    assert!(
        app.c.tabs.iter().all(|t| t.path() != Some(&path)),
        "the chevron opened the request"
    );
    let texts = frame(&mut app, &ctx);
    assert!(painted(&texts, "ex 1").is_some());
    // The chevron again hides them.
    let arrow = texts
        .iter()
        .filter(|(t, r)| *t != "Get user" && (r.center().y - name.center().y).abs() < 4.)
        .filter(|(t, _)| t.chars().count() == 1)
        .map(|(_, r)| *r)
        .next()
        .expect("open chevron");
    click(&mut app, &ctx, arrow.center());
    assert!(!app.c.sidebar.examples_shown(&path));
    // The name opens the request and leaves the examples as they are.
    click(&mut app, &ctx, name.center());
    pump(&mut app, &ctx, |app| {
        app.c.tabs.iter().any(|t| t.path() == Some(&path))
    });
    assert!(!app.c.sidebar.examples_shown(&path));
    Ok(())
}

#[test]
fn qa_search_shows_examples_without_a_chevron() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 2)?;
    let mut app = opened(&ctx, &root)?;
    app.shell.set_filter("get");
    let texts = frame(&mut app, &ctx);
    assert!(painted(&texts, "ex 0").is_some());
    assert!(painted(&texts, "ex 1").is_some());
    let chevron = char::from_u32(crate::theme::Icon::ChevronRight as u32)
        .unwrap()
        .to_string();
    let down = char::from_u32(crate::theme::Icon::ChevronDown as u32)
        .unwrap()
        .to_string();
    let name = texts
        .iter()
        .find(|(t, _)| t.contains("Get user") || t == "Get")
        .map(|(_, r)| *r);
    if let Some(name) = name {
        assert!(!texts.iter().any(|(t, r)| (*t == chevron || *t == down)
            && (r.center().y - name.center().y).abs() < 4.
            && r.center().x > 40.));
    }
    // A search that misses the request hides its examples too.
    app.shell.set_filter("nothing matches");
    let texts = frame(&mut app, &ctx);
    assert!(painted(&texts, "ex 0").is_none());
    let _ = path;
    Ok(())
}

#[test]
fn qa_try_sends_the_examples_own_request() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 0)?;
    let mut app = opened(&ctx, &root)?;
    let base = serve(&app)?;
    let mut e = example("Posted", &format!("{base}/tried/:id"));
    e.request.method = "post".into();
    e.request.path_params = vec![Field {
        name: "id".into(),
        value: "9".into(),
        ..Field::default()
    }];
    e.request.params = vec![Field {
        name: "q".into(),
        value: "1".into(),
        ..Field::default()
    }];
    e.request.body_type = "json".into();
    e.request.body = "{\"a\": 1}".into();
    bruno_files::add_example(&path, e.clone())?;
    settle(&mut app, &ctx);
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    // An unsaved edit on the example tab is what Try sends (Bruno tries
    // the draft example).
    let page = app.c.active_example;
    app.c.examples[page].draft.request.headers.push(Field {
        name: "X-Draft".into(),
        value: "yes".into(),
        ..Field::default()
    });
    let before = fs::read_to_string(&path)?;
    app.try_example(&ctx);
    app.wait_examples(&ctx);
    let tab = &app.c.tabs[app.c.active];
    assert!(tab.file.is_none());
    assert_eq!(tab.request.method, "POST");
    assert_eq!(tab.request.url, format!("{base}/tried/:id"));
    assert_eq!(tab.request.path_params[0].value, "9");
    assert_eq!(tab.request.params[0].name, "q");
    assert_eq!(tab.request.body_type, "json");
    assert_eq!(tab.request.body, "{\"a\": 1}");
    assert!(tab.request.headers.iter().any(|h| h.name == "X-Draft"));
    assert!(tab.running.is_some());
    pump(&mut app, &ctx, |app| {
        app.c.tabs[app.c.active].running.is_none()
    });
    assert!(matches!(app.c.tabs[app.c.active].reply, Some(Ok(_))));
    // Trying writes nothing.
    assert_eq!(fs::read_to_string(&path)?, before);
    Ok(())
}

#[test]
fn qa_try_without_an_example_method_uses_the_saved_request_method() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 0)?;
    let mut app = opened(&ctx, &root)?;
    let mut e = example("No method", "http://127.0.0.1:9/x");
    e.request.method.clear();
    bruno_files::add_example(&path, e)?;
    settle(&mut app, &ctx);
    open_tab(&mut app, &ctx, &path);
    app.c.tabs[app.c.active].request.method = "DELETE".into();
    app.c.tabs[app.c.active].dirty = true;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    app.try_example(&ctx);
    app.wait_examples(&ctx);
    assert_eq!(app.c.tabs[app.c.active].request.method, "GET");
    Ok(())
}

#[test]
fn qa_generate_code_uses_the_example_request_with_the_request_auth() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 0)?;
    fs::write(
        &path,
        REQUEST.replace("auth: none", "auth: bearer").replace(
            "headers {",
            "auth:bearer {\n  token: secret\n}\n\nheaders {",
        ),
    )?;
    let mut app = opened(&ctx, &root)?;
    let mut e = example("Gen", "https://api.example.com/gen");
    e.request.method = "put".into();
    e.request.headers = vec![Field {
        name: "X-Example".into(),
        value: "1".into(),
        ..Field::default()
    }];
    e.request.body_type = "json".into();
    e.request.body = "{\"g\": 1}".into();
    bruno_files::add_example(&path, e)?;
    settle(&mut app, &ctx);
    // From the sidebar menu: the stored example.
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::GenerateCode);
    app.wait_examples(&ctx);
    let dialog = app.generate.as_ref().expect("Generate Code");
    assert_eq!(dialog.title(), "Generate Code - Gen");
    let source = dialog.source();
    assert_eq!(source.url, "https://api.example.com/gen");
    assert_eq!(source.method, "PUT");
    assert_eq!(source.headers.len(), 1);
    assert_eq!(source.headers[0].name, "X-Example");
    assert_eq!(source.body_type, "json");
    assert_eq!(source.body, "{\"g\": 1}");
    // Auth is the request's (resolveInheritedAuth).
    assert_eq!(source.auth_type, "bearer");
    // From the example tab: its unsaved draft.
    app.generate = None;
    app.example_command(&ctx, path.clone(), 0, ExampleCommand::Open);
    app.wait_examples(&ctx);
    let page = app.c.active_example;
    app.c.examples[page].draft.request.url = "https://api.example.com/draft".into();
    let draft = app.c.examples[page].draft.clone();
    app.generate_example_code(&ctx, &path, &draft);
    app.wait_examples(&ctx);
    assert_eq!(
        app.generate.as_ref().unwrap().source().url,
        "https://api.example.com/draft"
    );
    Ok(())
}

#[test]
fn qa_create_dialog_names_skip_taken_ones_and_trim() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), 0)?;
    let mut app = opened(&ctx, &root)?;
    for expected in ["example", "example (1)", "example (2)"] {
        app.create_example_dialog(&ctx, path.clone());
        app.wait_examples(&ctx);
        let Some(ExampleDialog::Create { name, example, .. }) = &app.example_dialog else {
            panic!("no dialog");
        };
        assert_eq!(name, expected);
        let mut e = (**example).clone();
        e.name = name.clone();
        app.example_dialog = None;
        app.finish_create(&ctx, &path, e, false);
        app.wait_examples(&ctx);
    }
    // A rename to a name with a line break is refused and changes nothing.
    let before = fs::read_to_string(&path)?;
    app.rename_now(&ctx, &path, 0, "two\nlines");
    assert_eq!(fs::read_to_string(&path)?, before);
    assert_eq!(bruno_files::read_examples(&path)?[0].name, "example");
    // Duplicate names are allowed, as in Bruno.
    app.rename_now(&ctx, &path, 1, "example");
    let names: Vec<_> = bruno_files::read_examples(&path)?
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["example", "example", "example (2)"]);
    Ok(())
}

#[test]
fn qa_an_example_tab_does_not_overwrite_another_example_after_an_outside_change() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let (root, path) = collection(dir.path(), 3).unwrap();
    let mut app = opened(&ctx, &root).unwrap();
    app.open_example_page(&ctx, &path, 1, true);
    app.wait_examples(&ctx);
    // Another program (git pull, an editor) drops example 0.
    let mut examples = bruno_files::read_examples(&path).unwrap();
    examples.remove(0);
    bruno_files::save_examples(&path, &examples).unwrap();
    settle(&mut app, &ctx);
    for _ in 0..3 {
        app.check_files(&ctx);
        settle(&mut app, &ctx);
    }
    let page = app.c.active_example;
    app.c.examples[page].draft.description = "edited ex 1".into();
    app.save_example(&ctx);
    app.wait_examples(&ctx);
    let names: Vec<_> = bruno_files::read_examples(&path)
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    // "ex 2" must still be there.
    assert!(names.contains(&"ex 2".to_string()), "{names:?}");
    // The save was refused, the edit kept; the tab now follows "ex 1" to
    // its new place and the next save writes it there.
    assert_eq!(names, ["ex 1", "ex 2"]);
    assert!(app
        .toasts
        .contains("The example changed on disk since it was opened; nothing was saved"));
    let p = &app.c.examples[page];
    assert!(p.dirty());
    assert_eq!((p.index, p.saved.name.as_str()), (0, "ex 1"));
    app.save_example(&ctx);
    app.wait_examples(&ctx);
    let stored = bruno_files::read_examples(&path).unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].name, "ex 1");
    assert_eq!(stored[0].description, "edited ex 1");
    assert_eq!(stored[1].name, "ex 2");
    assert_eq!(stored[1].description, "");
}
