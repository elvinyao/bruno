use super::*;
use bruno_files::Request;
use std::{
    fs,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub(super) type Seen = Arc<Mutex<Vec<(String, Instant)>>>;

/// A server answering `GET /{status}` with that status; `/hang` never
/// answers. Every request line is recorded with its arrival time.
pub(super) fn serve(runtime: &Runtime) -> Result<(String, Seen)> {
    let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let base = format!("http://{}", listener.local_addr()?);
    let seen: Seen = Default::default();
    let log = seen.clone();
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(&mut socket).lines();
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                log.lock().unwrap().push((line.clone(), Instant::now()));
                while lines
                    .next_line()
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|l| !l.is_empty())
                {}
                let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
                if path.starts_with("/hang") {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    return;
                }
                let status: u16 = path
                    .trim_start_matches('/')
                    .split('/')
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(200);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    Ok((base, seen))
}

pub(super) fn runtime() -> Result<Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?)
}

fn request(root: &Path, file: &str, url: String, tests: &str, tags: &[&str]) -> Result<()> {
    let request = Request {
        name: Path::new(file)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into(),
        url,
        tests: tests.into(),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        ..Default::default()
    };
    if let Some(parent) = root.join(file).parent() {
        fs::create_dir_all(parent)?;
    }
    Document::create(&root.join(file), request)?;
    Ok(())
}

/// Poll until the run ends.
pub(super) fn finish(runner: &mut Runner) -> Result<()> {
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(10));
    while runner.running() {
        anyhow::ensure!(Instant::now() < deadline, "run did not end");
        std::thread::sleep(Duration::from_millis(10));
        runner.poll();
    }
    Ok(())
}

pub(super) fn statuses(runner: &Runner) -> Vec<(String, Status)> {
    runner.run.as_ref().map_or(vec![], |run| {
        run.entries
            .iter()
            .map(|e| (e.item.name.clone(), e.verdict.status.clone()))
            .collect()
    })
}

pub(super) fn configured(delay: u64) -> Plan {
    Plan {
        scope: Scope {
            folder: None,
            recursive: true,
        },
        delay,
        configured: true,
    }
}

#[test]
fn runs_continue_after_failures_in_the_configured_order() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let fail = "test('ok', () => expect(res.status).to.equal(200));";
    request(root, "a.bru", format!("{base}/500/a"), fail, &[])?;
    request(root, "b.bru", "http://127.0.0.1:1/refused".into(), "", &[])?;
    request(root, "c.bru", format!("{base}/200/c"), fail, &[])?;
    fs::write(
        root.join("d.bru"),
        "meta {\n  name: d\n  type: grpc\n  seq: 9\n}\n",
    )?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    assert_eq!(runner.config.selected.len(), 3, "gRPC is not selectable");
    // Move c first: the run follows the configured order.
    let c = runner
        .items
        .iter()
        .find(|i| i.name == "c")
        .unwrap()
        .path
        .clone();
    runner.config.drop_at(&c, 0, false);
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
        configured(0),
    );
    finish(&mut runner)?;
    let result = statuses(&runner);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0], ("c".into(), Status::Completed));
    assert_eq!(result[1], ("a".into(), Status::Completed));
    assert!(matches!(&result[2], (name, Status::Error(_)) if name == "b"));
    let run = runner.run.as_ref().unwrap();
    assert!(run.entries[0].verdict.passed());
    assert!(run.entries[1].verdict.failed() && run.entries[1].verdict.tests_failed);
    assert!(run.entries[2].verdict.failed());
    // Each result keeps its own timeline entry, a refused one included.
    for (entry, url) in run.entries.iter().zip([
        format!("{base}/200/c"),
        format!("{base}/500/a"),
        "http://127.0.0.1:1/refused".into(),
    ]) {
        let trace = entry.trace.as_deref().expect("a traced result");
        let urls: Vec<_> = trace.exchanges.iter().map(|e| e.url.as_str()).collect();
        assert_eq!(urls, [url.as_str()]);
    }
    assert!(run.entries[2].trace.as_ref().unwrap().exchanges[0]
        .error
        .is_some());
    let lines: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect();
    assert_eq!(lines, ["GET /200/c HTTP/1.1", "GET /500/a HTTP/1.1"]);
    Ok(())
}

#[test]
fn delay_waits_between_requests_but_not_before_the_first() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for name in ["a", "b", "c"] {
        request(
            root,
            &format!("{name}.bru"),
            format!("{base}/200/{name}"),
            "",
            &[],
        )?;
    }
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let started = Instant::now();
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
        configured(150),
    );
    finish(&mut runner)?;
    let times: Vec<Instant> = seen.lock().unwrap().iter().map(|(_, t)| *t).collect();
    assert_eq!(times.len(), 3);
    assert!(
        times[0] - started
            < crate::test_time::scaled_below(
                Duration::from_millis(140),
                Duration::from_millis(150)
            ),
        "no delay first"
    );
    assert!(times[1] - times[0] >= Duration::from_millis(145));
    assert!(times[2] - times[1] >= Duration::from_millis(145));
    Ok(())
}

#[test]
fn cancel_stops_the_run_at_once() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    request(root, "a.bru", format!("{base}/200/a"), "", &[])?;
    request(root, "b.bru", format!("{base}/hang"), "", &[])?;
    request(root, "c.bru", format!("{base}/200/c"), "", &[])?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
        configured(0),
    );
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(5));
    while seen.lock().unwrap().len() < 2 {
        anyhow::ensure!(Instant::now() < deadline, "b never sent");
        std::thread::sleep(Duration::from_millis(10));
    }
    runner.poll();
    let at = Instant::now();
    runner.cancel();
    assert!(at.elapsed() < crate::test_time::scaled(Duration::from_millis(100)));
    assert!(!runner.running());
    let result = statuses(&runner);
    assert_eq!(result[0], ("a".into(), Status::Completed));
    assert_eq!(result[1], ("b".into(), Status::Error("canceled".into())));
    assert_eq!(result.len(), 2);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(seen.lock().unwrap().len(), 2, "c is never sent");

    // A run waiting for its delay ends with that request skipped.
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
        configured(5_000),
    );
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(5));
    while statuses(&runner).len() < 2 {
        anyhow::ensure!(Instant::now() < deadline, "b never queued");
        std::thread::sleep(Duration::from_millis(10));
        runner.poll();
    }
    runner.cancel();
    assert_eq!(
        statuses(&runner)[1],
        (
            "b".into(),
            Status::Skipped("Runner execution cancelled".into())
        )
    );
    Ok(())
}

#[test]
fn tags_and_folder_scope_choose_what_runs() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("users/admin"))?;
    fs::write(
        root.join("users/folder.bru"),
        "meta {\n  name: users\n  tags: [\n    team\n  ]\n}\n",
    )?;
    request(
        root,
        "users/list.bru",
        format!("{base}/200/list"),
        "",
        &["smoke"],
    )?;
    request(
        root,
        "users/wip.bru",
        format!("{base}/200/wip"),
        "",
        &["smoke", "wip"],
    )?;
    request(
        root,
        "users/admin/get.bru",
        format!("{base}/200/get"),
        "",
        &[],
    )?;
    fs::write(
        root.join("users/live.bru"),
        "meta {\n  name: live\n  type: grpc\n  seq: 9\n}\n",
    )?;
    request(root, "top.bru", format!("{base}/200/top"), "", &["smoke"])?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let available = runner.available.clone();
    assert_eq!(available, ["smoke", "team", "wip"]);
    // Include a folder tag, exclude a request tag: inheritance counts.
    runner.tags.add("team", plan::Side::Include, &available);
    runner.tags.add("wip", plan::Side::Exclude, &available);
    runner.tags_changed();
    let selected: Vec<String> = runner
        .config
        .selected
        .iter()
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(selected, ["get", "list"]);
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
        configured(0),
    );
    finish(&mut runner)?;
    let names: Vec<String> = statuses(&runner).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["get", "list"]);

    // A folder's own requests, without subfolders: gRPC shows as skipped.
    seen.lock().unwrap().clear();
    runner.tags = Tags::default();
    let plan = Plan {
        scope: Scope {
            folder: Some(root.join("users")),
            recursive: false,
        },
        delay: 0,
        configured: false,
    };
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
        plan,
    );
    finish(&mut runner)?;
    let result = statuses(&runner);
    let names: Vec<&str> = result.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["list", "wip", "live"]);
    assert_eq!(result[2].1, Status::Skipped("gRPC request skipped".into()));
    assert_eq!(seen.lock().unwrap().len(), 2);

    // Run Again repeats the folder run; Reset forgets the run and tags.
    runner.tags.add("wip", plan::Side::Exclude, &available);
    runner.run_again(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
    );
    finish(&mut runner)?;
    let names: Vec<String> = statuses(&runner).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["list", "live"]);
    runner.reset();
    assert!(runner.run.is_none() && runner.tags.is_empty());
    assert_eq!(runner.config.selected.len(), 4);
    Ok(())
}

#[test]
fn runs_share_runtime_values_and_use_the_dotenv() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join(".env"), "USER=default")?;
    fs::write(root.join(".env.bob"), "USER=bob")?;
    let first = Request {
        name: "first".into(),
        url: format!("{base}/200/{{{{process.env.USER}}}}"),
        post_script: "bru.setVar('id', res.getBody());".into(),
        ..Default::default()
    };
    Document::create(&root.join("1.bru"), first)?;
    let second = Request {
        name: "second".into(),
        url: format!("{base}/200/items/{{{{id}}}}"),
        ..Default::default()
    };
    Document::create(&root.join("2.yml"), second)?;
    let selection = Selection {
        dotenv: Some(".env.bob".into()),
        ..Default::default()
    };
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.start(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &selection,
        configured(0),
    );
    finish(&mut runner)?;
    let lines: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect();
    assert_eq!(
        lines,
        ["GET /200/bob HTTP/1.1", "GET /200/items/ok HTTP/1.1"]
    );
    Ok(())
}

/// Draw the Runner tab and the folder dialog in every state at two widths.
#[test]
fn pages_draw_in_every_state() -> Result<()> {
    use eframe::egui::{CentralPanel, RawInput, Rect};
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let check = "test('ok', () => expect(res.status).to.equal(200));";
    request(root, "f/a.bru", format!("{base}/200/a"), check, &["smoke"])?;
    request(root, "f/b.bru", format!("{base}/404/b"), check, &[])?;
    request(root, "c.bru", "http://127.0.0.1:1/refused".into(), "", &[])?;
    fs::write(
        root.join("d.bru"),
        "meta {\n  name: d\n  type: grpc\n  seq: 9\n}\n",
    )?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let engine = Engine::new()?;
    let selection = Selection::default();
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let frame = |runner: &mut Runner, width: f32| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Default::default(),
                eframe::egui::vec2(width, 700.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                runner.show(ui, &runtime, &engine, &selection, false);
            });
            let _ = runner.show_dialog(ctx, &runtime, &engine, &selection, false);
        });
    };
    runner
        .tags
        .add("smoke", plan::Side::Include, &runner.available.clone());
    runner.open_folder_dialog(&root.join("f"));
    for width in [480., 1200.] {
        frame(&mut runner, width);
    }
    runner.tags = Tags::default();
    let plan = Plan {
        scope: Scope {
            folder: None,
            recursive: true,
        },
        delay: 0,
        configured: false,
    };
    runner.start(&ctx, &runtime, &engine, &selection, plan);
    finish(&mut runner)?;
    assert_eq!(runner.run.as_ref().unwrap().entries.len(), 4);
    for detail in [None, Some(0), Some(1), Some(2), Some(3)] {
        for filter in Filter::ALL {
            runner.detail = detail;
            if let Some(reply) =
                detail.and_then(|i| runner.run.as_ref().unwrap().entries[i].reply.as_deref())
            {
                runner.viewer.on_reply(reply);
            }
            runner.filter = filter;
            for width in [480., 1200.] {
                frame(&mut runner, width);
            }
        }
    }
    runner.open_folder_dialog(&root.join("f"));
    frame(&mut runner, 900.);
    Ok(())
}

/// Bruno's `appendScriptErrorResult`: a post-response or tests script that
/// throws fails the request and adds a labelled row under it.
#[test]
fn script_errors_add_failed_rows_like_bruno() -> Result<()> {
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    request(
        root,
        "t.bru",
        format!("{base}/200/t"),
        "test('fine', () => {}); throw new Error('boom in tests');",
        &[],
    )?;
    let post = Request {
        name: "p".into(),
        url: format!("{base}/200/p"),
        post_script: "throw new Error('boom in post');".into(),
        ..Default::default()
    };
    Document::create(&root.join("p.bru"), post)?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.run_all(&runtime, &Engine::new()?);
    finish(&mut runner)?;
    let run = runner.run.as_ref().unwrap();
    let by = |name: &str| run.entries.iter().find(|e| e.item.name == name).unwrap();
    let (t, p) = (by("t"), by("p"));
    assert!(t.verdict.failed() && p.verdict.failed());
    assert_eq!(Filter::Failed.count([&t.verdict, &p.verdict]), 2);
    let row = |rows: &[TestRow]| rows.last().cloned().unwrap();
    let tests = row(&t.reply.as_ref().unwrap().results.tests);
    assert_eq!(tests.name, "Test Script Error");
    assert!(!tests.passed);
    assert!(
        tests.error.as_deref().unwrap().contains("boom in tests"),
        "{tests:?}"
    );
    assert!(!tests.error.as_deref().unwrap().contains("Tests script"));
    let post = row(&p.reply.as_ref().unwrap().results.post);
    assert_eq!(post.name, "Post-Response Script Error");
    assert!(post.error.as_deref().unwrap().contains("boom in post"));
    Ok(())
}

/// A worker's messages that were already on their way when the run was
/// cancelled change nothing.
#[test]
fn messages_after_a_cancel_change_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    request(root, "a.bru", "http://127.0.0.1:1/a".into(), "", &[])?;
    request(root, "b.bru", "http://127.0.0.1:1/b".into(), "", &[])?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let (tx, rx) = mpsc::channel();
    let (_, vars) = Engine::new()?.for_run();
    runner.run = Some(Run {
        task: None,
        rx,
        queue: runner.items.clone(),
        entries: Vec::new(),
        ended: false,
        plan: configured(0),
        vars: Some(vars),
        status_text: None,
    });
    tx.send(Msg::Queued(0))?;
    tx.send(Msg::Running(0))?;
    runner.poll();
    runner.cancel();
    assert!(!runner.running());
    tx.send(Msg::Done(0, Box::new(Err(anyhow::anyhow!("late")))))?;
    tx.send(Msg::Queued(1))?;
    tx.send(Msg::Running(1))?;
    drop(tx);
    for _ in 0..2 {
        runner.poll();
        runner.cancel();
    }
    assert_eq!(
        statuses(&runner),
        [("a".to_string(), Status::Error(CANCELLED_REQUEST.into()))]
    );
    Ok(())
}

/// Like Bruno's runner, a run starts from the session's runtime variables
/// and hands what it sets back: at the end, and on cancel what it set so
/// far.
#[test]
fn runs_start_from_and_hand_back_runtime_variables() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let engine = Engine::new()?;
    let seed = Request {
        url: format!("{base}/200/seed"),
        post_script: "bru.setVar('seed', 's1'); bru.setVar('gone', 'x');".into(),
        ..Default::default()
    };
    runtime.block_on(engine.send(seed, None, None, Selection::default()))?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let set = Request {
        name: "a".into(),
        url: format!("{base}/200/{{{{seed}}}}"),
        post_script: "bru.setVar('token', 'abc'); bru.deleteVar('gone');".into(),
        ..Default::default()
    };
    Document::create(&root.join("a.bru"), set)?;
    request(
        root,
        "b.bru",
        format!("{base}/200/use/{{{{token}}}}"),
        "",
        &[],
    )?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.run_all(&runtime, &engine);
    finish(&mut runner)?;
    let lines: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect();
    assert!(
        lines.contains(&"GET /200/s1 HTTP/1.1".to_string()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"GET /200/use/abc HTTP/1.1".to_string()),
        "{lines:?}"
    );
    assert_eq!(engine.runtime_var("token").as_deref(), Some("abc"));
    assert_eq!(engine.runtime_var("gone"), None);
    assert_eq!(engine.runtime_var("seed").as_deref(), Some("s1"));

    // Cancelled after the first request: its variable is handed back.
    let engine = Engine::new()?;
    fs::remove_file(root.join("b.bru"))?;
    request(root, "b.bru", format!("{base}/hang/b"), "", &[])?;
    runner.refresh(&Tree::scan(root)?);
    runner.run_all(&runtime, &engine);
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(10));
    while !statuses(&runner)
        .first()
        .is_some_and(|(_, status)| *status == Status::Completed)
    {
        anyhow::ensure!(Instant::now() < deadline, "first request did not end");
        std::thread::sleep(Duration::from_millis(10));
        runner.poll();
    }
    assert_eq!(engine.runtime_var("token"), None);
    runner.cancel();
    assert_eq!(engine.runtime_var("token").as_deref(), Some("abc"));
    Ok(())
}

/// Each request's path and Cookie header.
type Cookies = Arc<Mutex<Vec<(String, String)>>>;

/// A server for cookies: `/set/{name}` sets `{name}=1`; every request's
/// Cookie header is recorded by path.
fn cookie_server(runtime: &Runtime) -> Result<(String, Cookies)> {
    let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let base = format!("http://{}", listener.local_addr()?);
    let seen: Cookies = Default::default();
    let log = seen.clone();
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(&mut socket).lines();
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
                let mut cookie = String::new();
                while let Ok(Some(header)) = lines.next_line().await {
                    if header.is_empty() {
                        break;
                    }
                    if let Some(value) = header.strip_prefix("cookie: ") {
                        cookie = value.to_owned();
                    }
                }
                log.lock().unwrap().push((path.clone(), cookie));
                let set = path
                    .strip_prefix("/set/")
                    .map(|name| format!("Set-Cookie: {name}=1; Path=/\r\n"))
                    .unwrap_or_default();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\n{set}Content-Length: 2\r\nConnection: close\r\n\r\nok"
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    Ok((base, seen))
}

/// Runs use the session's cookie jar, both ways, as Bruno's runner does.
#[test]
fn runs_share_the_sessions_cookies() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = cookie_server(&runtime)?;
    let engine = Engine::new()?;
    let get = |url: String| Request {
        url,
        ..Default::default()
    };
    runtime.block_on(engine.send(
        get(format!("{base}/set/app")),
        None,
        None,
        Selection::default(),
    ))?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    request(root, "a.bru", format!("{base}/set/run"), "", &[])?;
    request(root, "b.bru", format!("{base}/echo/run"), "", &[])?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.run_all(&runtime, &engine);
    finish(&mut runner)?;
    runtime.block_on(engine.send(
        get(format!("{base}/echo/app")),
        None,
        None,
        Selection::default(),
    ))?;
    let seen = seen.lock().unwrap().clone();
    let cookie = |path: &str| {
        seen.iter()
            .find(|(p, _)| p == path)
            .map(|(_, c)| c.clone())
            .unwrap_or_default()
    };
    assert!(cookie("/echo/run").contains("app=1"), "{seen:?}");
    assert!(cookie("/echo/app").contains("run=1"), "{seen:?}");
    Ok(())
}
