//! QA B14a: several open collections. State leakage and races between
//! the active collection (in the app's fields) and the parked ones
//! (`CollectionState`s), against Bruno's sidebar, tabs and collections slices.
use super::slots::RemovalChoice;
use super::*;
use std::{
    collections::HashSet,
    fs,
    time::{Duration, Instant},
};

/// A collection named `name` with one request, `ping.bru`, sending to
/// `url`; its post-response vars store the reply's `token` field.
fn collection_at(parent: &Path, name: &str, url: &str) -> Result<PathBuf> {
    let root = parent.join(name);
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )?;
    fs::write(
        root.join("ping.bru"),
        format!(
            "meta {{\n  name: ping {name}\n  seq: 1\n}}\n\nget {{\n  url: {url}\n}}\n\n\
             vars:post-response {{\n  token: res.body.token\n}}\n"
        ),
    )?;
    Ok(bruno_files::paths::canonical(&root)?)
}

fn collection(parent: &Path, name: &str) -> Result<PathBuf> {
    collection_at(parent, name, &format!("http://localhost:1/{name}"))
}

fn app(ctx: &egui::Context) -> Result<App> {
    crate::theme::install(ctx);
    App::new(ctx)
}

fn pump(app: &mut App, ctx: &egui::Context, mut done: impl FnMut(&mut App) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(15)),
            "timed out waiting"
        );
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn scanned(app: &mut App) -> bool {
    let mut all = true;
    app.each_collection(|app| all &= app.c.scan.is_none() && app.c.root.is_some());
    all
}

fn open_all(app: &mut App, ctx: &egui::Context, roots: &[PathBuf]) {
    for root in roots {
        app.open_collection(ctx, root.clone(), None);
    }
    pump(app, ctx, scanned);
}

/// Open `ping.bru` of the active collection and wait for its tab.
fn open_ping(app: &mut App, ctx: &egui::Context) -> u64 {
    let path = app.c.root.clone().unwrap().join("ping.bru");
    app.open(ctx, &path);
    pump(app, ctx, |app| !app.file_pending);
    app.c.tabs[app.c.active].id
}

/// A server answering `{"token":"<path>"}` with a cookie named after the
/// path, after `delay`.
fn serve(app: &App, delay: Duration) -> Result<String> {
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let base = format!("http://{}", listener.local_addr()?);
    app.runtime.spawn(async move {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut lines = BufReader::new(&mut socket).lines();
                let first = lines.next_line().await.ok().flatten().unwrap_or_default();
                while lines
                    .next_line()
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|l| !l.is_empty())
                {}
                let path = first
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .to_owned();
                tokio::time::sleep(delay).await;
                let body = format!(r#"{{"token":"{path}"}}"#);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Set-Cookie: seen_{path}=1; Path=/\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    Ok(base)
}

fn cookie_names(app: &App) -> Vec<String> {
    app.c
        .engine
        .cookie_client()
        .cookies()
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn qa_a_reply_for_a_parked_collection_lands_in_its_tab_and_session_only() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let base = serve(&app, Duration::from_millis(300))?;
    let dir = tempfile::tempdir()?;
    let a = collection_at(dir.path(), "alpha", &format!("{base}/alpha"))?;
    let b = collection_at(dir.path(), "beta", &format!("{base}/beta"))?;
    open_all(&mut app, &ctx, &[a.clone(), b.clone()]);
    app.activate(0);
    let alpha_tab = open_ping(&mut app, &ctx);
    app.send(&ctx, false, false);
    assert!(app.c.tabs[app.c.active].running.is_some());
    // Beta comes up while alpha's request is on its way.
    app.activate(1);
    let beta_tab = open_ping(&mut app, &ctx);
    pump(&mut app, &ctx, |app| {
        app.with_parked(0, |app| app.c.tabs.iter().all(|t| t.running.is_none()))
    });
    // Beta's tab got nothing; alpha's tab got its reply.
    assert!(app.c.tabs.iter().all(|t| t.reply.is_none()));
    assert!(app.c.tabs.iter().all(|t| t.id != alpha_tab));
    assert_eq!(app.c.engine.runtime_var("token"), None);
    assert!(cookie_names(&app).is_empty(), "{:?}", cookie_names(&app));
    app.with_parked(0, |app| {
        let tab = app.c.tabs.iter().find(|t| t.id == alpha_tab).unwrap();
        assert!(matches!(tab.reply, Some(Ok(_))));
        assert_eq!(app.c.engine.runtime_var("token").as_deref(), Some("alpha"));
        assert_eq!(cookie_names(app), ["seen_alpha"]);
    });
    // Beta's own send lands in beta while alpha is parked.
    app.send(&ctx, false, false);
    pump(&mut app, &ctx, |app| {
        app.c.tabs.iter().all(|t| t.running.is_none())
    });
    assert_eq!(app.c.engine.runtime_var("token").as_deref(), Some("beta"));
    assert_eq!(cookie_names(&app), ["seen_beta"]);
    assert!(matches!(
        app.c.tabs.iter().find(|t| t.id == beta_tab).unwrap().reply,
        Some(Ok(_))
    ));
    app.activate(0);
    assert_eq!(app.c.engine.runtime_var("token").as_deref(), Some("alpha"));
    assert!(app
        .c
        .tabs
        .iter()
        .any(|t| t.id == alpha_tab && t.reply.is_some()));
    Ok(())
}

#[test]
fn qa_a_reply_for_a_removed_collection_is_dropped() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let base = serve(&app, Duration::from_millis(200))?;
    let dir = tempfile::tempdir()?;
    let a = collection_at(dir.path(), "alpha", &format!("{base}/alpha"))?;
    let b = collection_at(dir.path(), "beta", &format!("{base}/beta"))?;
    open_all(&mut app, &ctx, &[a.clone(), b.clone()]);
    app.activate(0);
    open_ping(&mut app, &ctx);
    app.send(&ctx, false, false);
    app.activate(1);
    app.remove_now(&a);
    std::thread::sleep(Duration::from_millis(400));
    for _ in 0..20 {
        app.receive(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.collections.len(), 1);
    assert_eq!(app.c.root.as_ref(), Some(&b));
    assert!(app.c.tabs.iter().all(|t| t.reply.is_none()));
    assert_eq!(app.c.engine.runtime_var("token"), None);
    Ok(())
}

#[test]
fn qa_a_runner_keeps_running_while_another_collection_is_active() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let base = serve(&app, Duration::from_millis(100))?;
    let dir = tempfile::tempdir()?;
    let a = collection_at(dir.path(), "alpha", &format!("{base}/alpha"))?;
    let b = collection_at(dir.path(), "beta", &format!("{base}/beta"))?;
    open_all(&mut app, &ctx, &[a.clone(), b.clone()]);
    app.activate(0);
    app.run_collection(&ctx);
    let engine = app.c.engine.clone();
    let mut runner = app.c.runner.take().unwrap();
    runner.run_all(&app.runtime, &engine);
    app.c.runner = Some(runner);
    assert!(app.c.runner.as_ref().unwrap().running());
    app.activate(1);
    assert!(app.c.runner.is_none());
    // Give the run time to finish while parked.
    std::thread::sleep(Duration::from_millis(600));
    for _ in 0..10 {
        app.receive(&ctx);
    }
    assert_eq!(app.c.engine.runtime_var("token"), None);
    assert!(cookie_names(&app).is_empty());
    app.activate(0);
    // `cancel` reads what the run sent; a finished run hands its
    // variables back to alpha's session.
    app.c.runner.as_mut().unwrap().cancel();
    assert!(app.c.runner.as_ref().unwrap().has_results());
    assert!(!app.c.runner.as_ref().unwrap().running());
    assert_eq!(app.c.engine.runtime_var("token").as_deref(), Some("alpha"));
    assert_eq!(cookie_names(&app), ["seen_alpha"]);
    Ok(())
}

/// A small deterministic generator for the interleaving test.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The collection's own name, from its root folder ("c2").
fn own_name(root: &Path) -> String {
    root.file_name().unwrap().to_string_lossy().into_owned()
}

/// Everything that must hold between steps: each collection's fields
/// carry only its own markers, and every tab is in exactly one place.
fn check_invariants(app: &mut App, step: usize) {
    let n = app.collections.len();
    match app.current {
        Some(i) => {
            assert!(i < n, "step {step}: current {i} of {n}");
            for (j, open) in app.collections.iter().enumerate() {
                assert_eq!(
                    open.parked.is_none(),
                    j == i,
                    "step {step}: only the active collection is unparked"
                );
            }
        }
        None => assert!(app.collections.iter().all(|o| o.parked.is_some())),
    }
    let mut ids = HashSet::new();
    for i in 0..n {
        let root = app.collections[i].root.clone();
        let name = own_name(&root);
        let mut check = |app: &mut App| {
            if let Some(scanned) = &app.c.root {
                assert_eq!(*scanned, root, "step {step}: root of slot {i}");
                assert_eq!(
                    app.c.sidebar.tree.title, name,
                    "step {step}: tree of {name}"
                );
            }
            if let Some(env) = &app.c.selection.environment {
                assert_eq!(*env, format!("{name}.bru"), "step {step}: selection");
            }
            assert!(
                app.c.env_search.is_empty() || app.c.env_search == name,
                "step {step}: env search {} in {name}",
                app.c.env_search
            );
            for tab in &app.c.tabs {
                assert!(ids.insert(tab.id), "step {step}: tab {} twice", tab.id);
                if let Some(path) = tab.path() {
                    assert!(path.starts_with(&root), "step {step}: {path:?} in {name}");
                }
                if tab.request.url.contains("/c") {
                    assert!(
                        tab.request.url.ends_with(&format!("/{name}"))
                            || tab.request.url.contains(&format!("/{name}?")),
                        "step {step}: url {} in {name}",
                        tab.request.url
                    );
                }
            }
            if let Some(token) = app.c.engine.runtime_var("token") {
                assert_eq!(token, name, "step {step}: runtime var in {name}");
            }
            for cookie in cookie_names(app) {
                assert_eq!(
                    cookie,
                    format!("seen_{name}"),
                    "step {step}: cookie in {name}"
                );
            }
        };
        if Some(i) == app.current {
            check(app);
        } else {
            app.with_parked(i, check);
        }
    }
    assert!(!app.background);
}

#[test]
fn qa_random_interleavings_keep_every_collection_to_itself() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let base = serve(&app, Duration::from_millis(30))?;
    let dir = tempfile::tempdir()?;
    let roots: Vec<PathBuf> = (0..4)
        .map(|i| {
            let name = format!("c{i}");
            let root = collection_at(dir.path(), &name, &format!("{base}/{name}"))?;
            fs::create_dir_all(root.join("environments"))?;
            fs::write(
                root.join("environments").join(format!("{name}.bru")),
                format!("vars {{\n  owner: {name}\n}}\n"),
            )?;
            Ok(root)
        })
        .collect::<Result<_>>()?;
    open_all(&mut app, &ctx, &roots);
    // Each collection's own markers, set once: a changed environment
    // would rightly reset its session on the next file check.
    for (i, root) in roots.iter().enumerate() {
        app.activate(i);
        let name = own_name(root);
        app.c.selection.environment = Some(format!("{name}.bru"));
        app.c.env_search = name;
        app.store();
    }
    let checked = |app: &mut App| {
        let mut all = true;
        app.each_collection(|app| all &= app.c.monitor.last.is_some());
        all
    };
    app.each_collection(|app| app.check_files(&ctx));
    pump(&mut app, &ctx, checked);
    let mut replies = 0;
    for seed in [0x9e37_79b9_7f4a_7c15_u64, 7, 0xdead_beef, 42, 1234567] {
        let mut rng = Rng(seed);
        for step in 0..120 {
            let op = rng.below(13);
            let n = app.collections.len();
            match op {
                0 | 1 if n > 0 => {
                    app.activate(rng.below(n));
                }
                2 if app.c.root.is_some() => {
                    open_ping(&mut app, &ctx);
                }
                3 if app.c.root.is_some() => {
                    app.new_tab();
                    let name = own_name(app.c.root.as_ref().unwrap());
                    app.c.tabs[app.c.active].request.url = format!("http://127.0.0.1:1/{name}");
                    app.c.tabs[app.c.active].dirty = true;
                }
                4 if app.c.root.is_some() => {
                    let name = own_name(app.c.root.as_ref().unwrap());
                    let tab = &mut app.c.tabs[app.c.active];
                    if tab.file.is_some() {
                        tab.request.url = format!("{base}/{name}?step={step}");
                        tab.dirty = true;
                    }
                }
                5 if app.c.root.is_some() => {
                    if app.c.tabs[app.c.active].file.is_some() {
                        let name = own_name(app.c.root.as_ref().unwrap());
                        app.c.tabs[app.c.active].request.url = format!("{base}/{name}");
                        app.send(&ctx, false, false);
                    }
                }
                6 => {
                    for _ in 0..rng.below(4) {
                        app.receive(&ctx);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                7 => {
                    app.check_files(&ctx);
                    for i in app.parked_indices() {
                        app.with_parked(i, |app| app.check_files(&ctx));
                    }
                }
                8 if n > 1 => {
                    let i = rng.below(n);
                    let root = app.collections[i].root.clone();
                    app.remove_now(&root);
                }
                9 => {
                    let missing: Vec<&PathBuf> = roots
                        .iter()
                        .filter(|r| app.collection_index(r).is_none())
                        .collect();
                    if !missing.is_empty() {
                        let root = missing[rng.below(missing.len())].clone();
                        app.open_collection(&ctx, root, None);
                    }
                }
                10 if n > 1 => {
                    let (from, to) = (rng.below(n), rng.below(n));
                    app.move_collection(from, to);
                }
                11 => app.collection_sort = app.collection_sort.next(),
                12 if app.c.root.is_some() => {
                    let ids: Vec<u64> = app.c.tabs.iter().map(|t| t.id).collect();
                    let id = ids[rng.below(ids.len())];
                    app.close_now(&[id], true);
                }
                _ => {}
            }
            check_invariants(&mut app, step);
            app.each_collection(|app| {
                replies += app
                    .c
                    .tabs
                    .iter()
                    .filter(|t| matches!(t.reply, Some(Ok(_))))
                    .count();
            });
            // The stored list follows the sidebar.
            assert_eq!(app.prefs.open, app.open_paths(), "step {step}");
        }
        // Let every send and scan end, then look again.
        pump(&mut app, &ctx, |app| {
            let mut idle = scanned(app);
            app.each_collection(|app| idle &= app.c.tabs.iter().all(|t| t.running.is_none()));
            idle
        });
        check_invariants(&mut app, usize::MAX);
    }
    // The steps did reach the server and the background handlers.
    assert!(replies > 20, "only {replies} replies seen");
    Ok(())
}

/// Unsaved global environment work (a .env draft of the workspace).
fn dirty_global(app: &mut App) {
    let mut doc = crate::dotenvrows::Doc::new(".env", String::new(), true);
    doc.raw = "TOKEN=draft\n".into();
    app.global.dotenv.doc = Some(doc);
    assert!(app.global.dirty());
}

#[test]
fn qa_opening_a_collection_keeps_other_collections_closed_tabs_and_clipboard() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let b = collection(dir.path(), "beta")?;
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, std::slice::from_ref(&a));
    let id = open_ping(&mut app, &ctx);
    app.close_now(&[id], true);
    app.clipboard = Some(a.join("ping.bru"));
    assert_eq!(app.closed_tabs, [a.join("ping.bru")]);
    dirty_global(&mut app);
    app.open_collection(&ctx, b.clone(), None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_ref(), Some(&b));
    assert_eq!(app.closed_tabs, [a.join("ping.bru")], "reopen history lost");
    assert_eq!(app.clipboard, Some(a.join("ping.bru")), "clipboard lost");
    Ok(())
}

#[test]
fn qa_a_background_first_scan_with_a_global_draft_leaves_the_active_collection_alone() -> Result<()>
{
    // Restoring a session scans the other collections in the background;
    // the active one keeps its tab even with a global draft.
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let b = collection(dir.path(), "beta")?;
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, std::slice::from_ref(&a));
    let id = open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].dirty = true;
    dirty_global(&mut app);
    let slot = slots::CollectionState::new(app.next())?;
    app.collections.push(slots::Open {
        root: b.clone(),
        parked: Some(Box::new(slot)),
    });
    app.with_parked(1, |app| app.scan(&ctx, b.clone()));
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_ref(), Some(&a));
    assert!(app.c.tabs.iter().any(|t| t.id == id && t.dirty));
    assert!(app.global.dirty(), "the global draft stays");
    app.with_parked(1, |app| assert_eq!(app.c.root.as_ref(), Some(&b)));
    Ok(())
}

/// A frame whose input holds a typed character, like typing in an editor.
fn typing(ctx: &egui::Context, f: impl FnMut(&egui::Context)) {
    let input = RawInput {
        events: vec![egui::Event::Text("x".into())],
        ..Default::default()
    };
    let _ = ctx.run(input, f);
}

#[test]
fn qa_typing_in_one_collection_does_not_hold_back_another_ones_auto_save() -> Result<()> {
    let ctx = egui::Context::default();
    let (dir, mut app) = {
        let dir = tempfile::tempdir()?;
        let mut app = app(&ctx)?;
        let roots = [
            collection(dir.path(), "alpha")?,
            collection(dir.path(), "beta")?,
        ];
        open_all(&mut app, &ctx, &roots);
        (dir, app)
    };
    app.prefs.app.auto_save = crate::prefs::AutoSave {
        enabled: true,
        interval: 500,
    };
    app.activate(0);
    open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/auto".into();
    app.c.tabs[app.c.active].dirty = true;
    app.c.tabs[app.c.active].edited_at = Some(Instant::now() - Duration::from_millis(600));
    app.activate(1);
    // The user types in beta for a while; alpha's delay has long passed.
    for _ in 0..3 {
        typing(&ctx, |ctx| {
            app.auto_save(ctx);
            for i in app.parked_indices() {
                app.with_parked(i, |app| app.auto_save(ctx));
            }
        });
        std::thread::sleep(Duration::from_millis(250));
    }
    let saved = fs::read_to_string(dir.path().join("alpha/ping.bru"))?;
    assert!(saved.contains("/auto"), "alpha was not auto-saved");
    Ok(())
}

#[test]
fn qa_auto_save_writes_a_parked_collections_request_when_nobody_types() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let mut app = app(&ctx)?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    open_all(&mut app, &ctx, &roots);
    app.prefs.app.auto_save = crate::prefs::AutoSave {
        enabled: true,
        interval: 500,
    };
    app.activate(0);
    open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/auto".into();
    app.c.tabs[app.c.active].dirty = true;
    app.c.tabs[app.c.active].edited_at = Some(Instant::now() - Duration::from_millis(600));
    app.activate(1);
    open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/beta-draft".into();
    app.c.tabs[app.c.active].dirty = true;
    let _ = ctx.run(RawInput::default(), |ctx| {
        for i in app.parked_indices() {
            app.with_parked(i, |app| app.auto_save(ctx));
        }
    });
    assert!(fs::read_to_string(roots[0].join("ping.bru"))?.contains("/auto"));
    // Beta's own draft was not touched by alpha's save.
    assert!(app.c.tabs[app.c.active].dirty);
    assert!(!fs::read_to_string(roots[1].join("ping.bru"))?.contains("beta-draft"));
    Ok(())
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

fn draw(app: &mut App, ctx: &egui::Context) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        SidePanel::left("files").show(ctx, |ui| app.side(ui));
        CentralPanel::default().show(ctx, |ui| {
            app.collection_bar(ui);
            app.strip(ui);
            app.content(ui);
        });
        app.removal_dialog(ctx);
    })
}

#[cfg(unix)]
#[test]
fn qa_a_collection_opened_through_a_symlink_is_the_same_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let link = dir.path().join("alias");
    std::os::unix::fs::symlink(&a, &link)?;
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, std::slice::from_ref(&link));
    app.open_collection(&ctx, a.clone(), None);
    app.open_collection(&ctx, dir.path().join("alpha/../alpha"), None);
    assert_eq!(app.collections.len(), 1);
    assert_eq!(app.collections[0].root, a);
    // A request reached through the link opens in it.
    app.open(&ctx, &link.join("ping.bru"));
    pump(&mut app, &ctx, |app| !app.file_pending);
    assert_eq!(
        app.c.tabs[app.c.active].path(),
        Some(a.join("ping.bru").as_path())
    );
    // A stored list naming it both ways opens it once.
    let mut app = self::app(&ctx)?;
    app.prefs.open = vec![link.clone(), a.clone()];
    app.prefs.last = Some(link);
    app.start_with(&ctx, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.collections.len(), 1);
    assert_eq!(app.c.root.as_ref(), Some(&a));
    app.store();
    assert_eq!(app.prefs.open, std::slice::from_ref(&a));
    assert_eq!(app.prefs.last, Some(a));
    Ok(())
}

/// `outer` with `inner` as a collection inside one of its folders.
fn nested(ctx: &egui::Context) -> Result<(tempfile::TempDir, App, PathBuf, PathBuf)> {
    let dir = tempfile::tempdir()?;
    let outer = collection(dir.path(), "outer")?;
    let inner = collection(&outer, "inner")?;
    let mut app = app(ctx)?;
    open_all(&mut app, ctx, &[outer.clone(), inner.clone()]);
    Ok((dir, app, outer, inner))
}

#[test]
fn qa_a_collection_inside_another_ones_folder_owns_its_requests() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, outer, inner) = nested(&ctx)?;
    assert_eq!(app.collections.len(), 2);
    assert_eq!(app.owner_of_path(&inner.join("ping.bru")), Some(1));
    assert_eq!(app.owner_of_path(&outer.join("ping.bru")), Some(0));
    // A path that only shares a name prefix is not inside.
    assert_eq!(
        app.owner_of_path(&outer.with_file_name("outer-2").join("x.bru")),
        None
    );
    // The inner request opened from the outer collection opens in inner.
    app.activate(0);
    app.open(&ctx, &inner.join("ping.bru"));
    pump(&mut app, &ctx, |app| !app.file_pending);
    assert_eq!(app.current, Some(1));
    assert_eq!(app.c.root.as_ref(), Some(&inner));
    assert_eq!(
        app.c.tabs[app.c.active].path(),
        Some(inner.join("ping.bru").as_path())
    );
    app.with_parked(0, |app| {
        assert!(app.c.tabs.iter().all(|t| t.path().is_none()));
    });
    Ok(())
}

#[test]
fn qa_removing_an_outer_collection_keeps_the_inner_ones_history_and_clipboard() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, outer, inner) = nested(&ctx)?;
    app.activate(1);
    let id = open_ping(&mut app, &ctx);
    app.close_now(&[id], true);
    app.clipboard = Some(inner.join("ping.bru"));
    app.remove_now(&outer);
    assert_eq!(app.c.root.as_ref(), Some(&inner));
    assert_eq!(app.closed_tabs, [inner.join("ping.bru")]);
    assert_eq!(app.clipboard, Some(inner.join("ping.bru")));
    Ok(())
}

#[test]
fn qa_a_collection_whose_folder_was_deleted_can_still_be_removed() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.activate(0);
    open_ping(&mut app, &ctx);
    app.activate(1);
    fs::remove_dir_all(&roots[0])?;
    // File checks and a refresh of the parked, deleted collection fail
    // quietly in it; beta is untouched.
    for i in app.parked_indices() {
        app.with_parked(i, |app| {
            app.c.monitor.last = None;
            app.check_files(&ctx);
        });
    }
    app.with_parked(0, |app| app.scan(&ctx, roots[0].clone()));
    pump(&mut app, &ctx, |app| {
        app.with_parked(0, |app| {
            app.c.scan.is_none() && app.c.monitor.last.is_some()
        })
    });
    assert_eq!(app.c.root.as_ref(), Some(&roots[1]));
    assert_eq!(app.collections.len(), 2);
    // Its draft-less removal goes straight through.
    app.request_remove(vec![roots[0].clone()]);
    app.removal_choice(&ctx, RemovalChoice::Remove);
    assert_eq!(app.collections.len(), 1);
    assert_eq!(app.prefs.open, [roots[1].clone()]);
    // Removing the active one whose folder is gone leaves the app empty.
    fs::remove_dir_all(&roots[1])?;
    app.remove_now(&roots[1]);
    assert!(app.collections.is_empty());
    assert_eq!(app.c.root, None);
    // A session naming only deleted folders starts empty.
    let mut app = self::app(&ctx)?;
    app.prefs.open = roots.to_vec();
    app.prefs.last = Some(roots[0].clone());
    app.start_with(&ctx, None);
    assert!(app.collections.is_empty());
    Ok(())
}

#[test]
fn qa_drafts_of_every_kind_survive_switching_and_are_counted_for_removal() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.activate(0);
    let id = open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/draft".into();
    app.c.tabs[app.c.active].dirty = true;
    let mut doc = crate::dotenvrows::Doc::new(".env", String::new(), true);
    doc.raw = "A=1\n".into();
    app.c.dotenv_pane.doc = Some(doc);
    app.activate(1);
    assert!(!app.has_drafts(), "beta shows none of alpha's drafts");
    assert!(app.c.dotenv_pane.doc.is_none());
    let drafts = app.drafts_of(&roots[0]);
    assert_eq!(drafts.requests, [(id, "ping.bru".to_string())]);
    assert_eq!(drafts.collections, 1);
    assert_eq!(app.drafts_of(&roots[1]).count(), 0);
    // The drafts survive switching back.
    app.activate(0);
    assert!(app.c.dotenv_pane.dirty());
    assert_eq!(
        app.c.tabs[app.c.active].request.url,
        "http://localhost:1/draft"
    );
    assert!(app.c.tabs[app.c.active].dirty);
    // Save and Remove writes the request and the .env draft, like
    // Bruno's saveMultipleRequests and environment saves, then removes.
    app.activate(1);
    app.request_remove(vec![roots[0].clone()]);
    app.removal_choice(&ctx, RemovalChoice::SaveAll);
    assert_eq!(app.collections.len(), 1);
    assert!(fs::read_to_string(roots[0].join("ping.bru"))?.contains("/draft"));
    assert_eq!(fs::read_to_string(roots[0].join(".env"))?, "A=1\n");
    Ok(())
}

#[test]
fn qa_removing_a_collection_before_its_first_scan_ends() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots[..1]);
    let id = open_ping(&mut app, &ctx);
    app.open_collection(&ctx, roots[1].clone(), None);
    assert_eq!(app.current, Some(1));
    // Removed at once: its scan result must not land in alpha.
    app.remove_now(&roots[1]);
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..10 {
        app.receive(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.collections.len(), 1);
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    assert_eq!(app.c.sidebar.tree.title, "alpha");
    assert!(app.c.tabs.iter().any(|t| t.id == id));
    Ok(())
}

#[test]
fn qa_pages_git_panels_and_runner_tabs_stay_with_their_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.activate(0);
    app.show_git();
    assert!(app.c.page == Page::Git);
    app.activate(1);
    assert!(app.c.git.is_none());
    assert!(app.c.page != Page::Git);
    app.run_collection(&ctx);
    app.activate(0);
    assert!(app.c.page == Page::Git);
    assert_eq!(
        app.c.git.as_ref().map(|g| g.root().to_owned()),
        Some(roots[0].clone())
    );
    assert!(!app.c.runner_tab);
    app.activate(1);
    assert!(app.c.page == Page::Runner);
    assert!(app.c.runner_tab);
    Ok(())
}

#[test]
fn qa_sidebar_collapse_state_is_per_collection_and_survives_switching() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.activate(0);
    app.c.sidebar.collapse_all();
    app.activate(1);
    assert!(!app.c.sidebar.shown_rows().is_empty());
    app.activate(0);
    assert!(app.c.sidebar.shown_rows().is_empty());
    // A rescan keeps it.
    app.scan(&ctx, roots[0].clone());
    pump(&mut app, &ctx, scanned);
    assert!(app.c.sidebar.shown_rows().is_empty());
    let text = painted(&{
        draw(&mut app, &ctx);
        draw(&mut app, &ctx)
    });
    assert!(!text.contains("ping alpha"));
    assert!(text.contains("ping beta"));
    Ok(())
}

#[test]
fn qa_a_newly_opened_collection_starts_collapsed_like_bruno() -> Result<()> {
    // Bruno's createCollection runs collapseAllItemsInCollection; the
    // collection that comes up (Open Collection, or the last active one of
    // a restored session) is expanded with expandCollection, its folders
    // staying collapsed.
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    fs::create_dir_all(roots[1].join("users"))?;
    fs::write(
        roots[1].join("users/list.bru"),
        "meta {\n  name: list\n  seq: 1\n}\n\nget {\n  url: http://x/\n}\n",
    )?;
    let mut app = app(&ctx)?;
    app.prefs.open = roots.to_vec();
    app.prefs.last = Some(roots[1].clone());
    app.start_with(&ctx, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_ref(), Some(&roots[1]));
    app.with_parked(0, |app| assert!(app.c.sidebar.shown_rows().is_empty()));
    // Beta's row is open, its folder closed: the folder and ping show.
    let rows: Vec<String> = app
        .c
        .sidebar
        .shown_rows()
        .iter()
        .map(|&i| app.c.sidebar.tree.rows[i].title.clone())
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(!rows.iter().any(|t| t == "list"));
    // Opening a collection expands it.
    let gamma = collection(dir.path(), "gamma")?;
    app.open_collection(&ctx, gamma, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.sidebar.shown_rows().len(), 1);
    Ok(())
}

#[test]
fn qa_search_shows_a_collection_whose_name_matches() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "payments")?,
        collection(dir.path(), "beta")?,
    ];
    fs::write(
        roots[0].join("ping.bru"),
        "meta {\n  name: list\n  seq: 1\n}\n\nget {\n  url: http://x/\n}\n",
    )?;
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.shell.set_filter("paym");
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    // Its row shows, without its requests (none match).
    assert!(text.contains("payments"), "{text}");
    assert!(!text.lines().any(|line| line == "list"), "{text}");
    Ok(())
}

#[test]
fn qa_closing_the_active_collection_goes_to_a_neighbour_with_tabs() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
        collection(dir.path(), "gamma")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.activate(0);
    open_ping(&mut app, &ctx);
    app.activate(2);
    // Beta has no request tab open: Bruno skips it.
    app.remove_now(&roots[2]);
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    // With no other collection holding tabs, the start page comes up
    // (Bruno's workspace overview); beta stays open.
    app.remove_now(&roots[0]);
    assert_eq!(app.current, None);
    assert_eq!(app.c.root, None);
    assert_eq!(app.collections.len(), 1);
    app.activate(0);
    assert_eq!(app.c.root.as_ref(), Some(&roots[1]));
    Ok(())
}

#[test]
fn qa_a_session_restores_every_collections_tabs_and_order_and_keeps_old_preferences() -> Result<()>
{
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
        collection(dir.path(), "gamma")?,
    ];
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    for i in [0, 2] {
        app.activate(i);
        open_ping(&mut app, &ctx);
        app.remember_tabs();
    }
    app.activate(1);
    app.c.selection.environment = Some("Beta.bru".into());
    app.store();
    app.move_collection(2, 0);
    let saved = serde_json::to_string(&app.prefs)?;
    // The next start.
    let mut next = self::app(&ctx)?;
    next.prefs = serde_json::from_str(&saved)?;
    next.start_with(&ctx, None);
    pump(&mut next, &ctx, |app| {
        scanned(app) && app.with_parked(0, |app| !app.c.tabs[app.c.active].empty())
    });
    let order: Vec<PathBuf> = next.collections.iter().map(|o| o.root.clone()).collect();
    assert_eq!(
        order,
        [roots[2].clone(), roots[0].clone(), roots[1].clone()]
    );
    assert_eq!(next.c.root.as_ref(), Some(&roots[1]));
    assert_eq!(next.c.selection.environment.as_deref(), Some("Beta.bru"));
    // Parked collections came back with their own tabs.
    for (i, root) in [(0, &roots[2]), (1, &roots[0])] {
        next.with_parked(i, |app| {
            assert_eq!(
                app.c.tabs[app.c.active].path(),
                Some(root.join("ping.bru").as_path())
            );
        });
    }
    // A file from before B14 keeps every other key when written again.
    let old = serde_json::json!({
        "last": roots[0],
        "selections": { roots[0].to_string_lossy(): { "environment": "Local.bru" } },
        "tabs": {},
        "global_environments": {},
    });
    let mut app = self::app(&ctx)?;
    app.prefs = serde_json::from_value(old)?;
    app.start_with(&ctx, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.selection.environment.as_deref(), Some("Local.bru"));
    app.store();
    let written = serde_json::to_value(&app.prefs)?;
    assert_eq!(written["open"], serde_json::json!([roots[0]]));
    assert_eq!(written["last"], serde_json::json!(roots[0]));
    assert_eq!(
        written["selections"][roots[0].to_string_lossy().as_ref()]["environment"],
        "Local.bru"
    );
    Ok(())
}

/// A collection with `count` requests in five folders.
fn big(parent: &Path, name: &str, count: usize) -> Result<PathBuf> {
    let root = collection(parent, name)?;
    for i in 0..count {
        let folder = root.join(format!("f{}", i % 5));
        fs::create_dir_all(&folder)?;
        fs::write(
            folder.join(format!("r{i}.bru")),
            format!(
                "meta {{\n  name: {name} r{i}\n  seq: {i}\n}}\n\nget {{\n  url: http://x/{i}\n}}\n"
            ),
        )?;
    }
    Ok(root)
}

#[test]
fn qa_twenty_open_collections_keep_a_frame_cheap() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots: Vec<PathBuf> = (0..20)
        .map(|i| big(dir.path(), &format!("col{i:02}"), 200))
        .collect::<Result<_>>()?;
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    assert_eq!(app.collections.len(), 20);
    draw(&mut app, &ctx);
    let frames = 10;
    let start = Instant::now();
    for _ in 0..frames {
        app.receive(&ctx);
        app.check_files(&ctx);
        for i in app.parked_indices() {
            app.with_parked(i, |app| app.check_files(&ctx));
            app.with_parked(i, |app| app.auto_save(&ctx));
        }
        draw(&mut app, &ctx);
    }
    let per_frame = start.elapsed() / frames;
    // Every collection expanded: 20 x 205 rows. Debug build, generous.
    assert!(
        per_frame < crate::test_time::scaled(Duration::from_millis(400)),
        "{per_frame:?} per frame"
    );
    eprintln!(
        "20 collections x 200 requests: {per_frame:?} per debug frame, Slot is {} bytes",
        std::mem::size_of::<slots::CollectionState>()
    );
    // Swapping one in is cheap too.
    let start = Instant::now();
    for i in 0..200 {
        app.activate(i % 20);
    }
    assert!(
        start.elapsed() < crate::test_time::scaled(Duration::from_secs(2)),
        "{:?}",
        start.elapsed()
    );
    Ok(())
}

#[test]
fn qa_a_websocket_request_stays_with_its_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
    ];
    let chat = roots[0].join("chat.bru");
    fs::write(
        &chat,
        "meta {\n  name: chat alpha\n  type: ws\n  seq: 2\n}\n\nws {\n  url: ws://127.0.0.1:1/alpha\n  auth: inherit\n}\n",
    )?;
    let mut app = app(&ctx)?;
    open_all(&mut app, &ctx, &roots);
    app.activate(0);
    app.open(&ctx, &chat);
    pump(&mut app, &ctx, |app| !app.file_pending);
    assert!(app.c.page == Page::WebSocket);
    assert_eq!(app.c.ws.doc.path.as_ref(), Some(&chat));
    app.activate(1);
    assert!(app.c.page != Page::WebSocket);
    assert_eq!(app.c.ws.doc.path, None);
    // Going back to it from beta (the sidebar row, a reopened tab).
    app.open(&ctx, &chat);
    assert_eq!(app.current, Some(0));
    assert!(app.c.page == Page::WebSocket);
    app.activate(1);
    app.remember_tabs();
    let beta = app.prefs.tabs.get(&roots[1]).cloned();
    // Writing alpha's tabs from the background leaves beta's alone.
    app.prefs.tabs.remove(&roots[0]);
    app.with_parked(0, |app| app.remember_tabs());
    assert!(app.prefs.tabs.contains_key(&roots[0]));
    assert!(app.prefs.tabs.get(&roots[1]).cloned() == beta);
    Ok(())
}
