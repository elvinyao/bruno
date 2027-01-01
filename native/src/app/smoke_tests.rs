//! End-to-end smoke tests of the real frame: every frame here goes
//! through `eframe::App::update`, the function the window calls, with
//! synthetic pointer and keyboard input aimed at widgets found by the
//! text they paint. Only opening the collection goes through the app's
//! open call, standing in for the system folder picker.
use super::b16_qa_tests::{painted, texts};
use super::*;
use egui::{Event, PointerButton};
use std::{
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How long a flow may wait for an event before it fails. Generous:
/// the loops end as soon as the event lands.
pub(super) const WAIT: Duration = Duration::from_secs(30);

pub(super) struct Harness {
    pub(super) ctx: egui::Context,
    frame: eframe::Frame,
    pub(super) app: App,
    /// What the last frame painted, with where.
    pub(super) painted: Vec<(String, Rect)>,
    /// Modifier keys held down between events.
    pub(super) held: Modifiers,
    /// The cursor the last frame asked for.
    pub(super) cursor: egui::CursorIcon,
}

impl Harness {
    pub(super) fn new() -> Result<Self> {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let app = App::new(&ctx)?;
        let mut h = Self {
            ctx,
            frame: eframe::Frame::_new_kittest(),
            app,
            painted: vec![],
            held: Modifiers::NONE,
            cursor: egui::CursorIcon::Default,
        };
        // First-run and "what's new" screens are not what these flows
        // test; the welcome modal is closed as a user would skip it.
        h.app.workspace_ui.welcome = None;
        // Auto-save another test turned on must not save these flows' edits.
        h.app.prefs.app.auto_save = Default::default();
        h.frames(3);
        Ok(h)
    }

    /// One frame of the real app with `events`.
    pub(super) fn step(&mut self, events: Vec<Event>) {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => {
                    Some(*modifiers)
                }
                _ => None,
            })
            .unwrap_or(self.held);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 820.))),
            modifiers,
            events,
            ..Default::default()
        };
        let Self {
            ctx, frame, app, ..
        } = self;
        let output = ctx.run(input, |ctx| eframe::App::update(app, ctx, frame));
        self.painted = texts(&output);
        self.cursor = output.platform_output.cursor_icon;
    }

    /// One frame in which the window is asked to close (its close
    /// button), returning the commands the frame sent to the window.
    pub(super) fn request_close(&mut self) -> Vec<egui::ViewportCommand> {
        self.step_viewport(vec![egui::ViewportEvent::Close])
    }

    /// One frame, returning the commands it sent to the window.
    pub(super) fn step_commands(&mut self) -> Vec<egui::ViewportCommand> {
        self.step_viewport(vec![])
    }

    fn step_viewport(&mut self, events: Vec<egui::ViewportEvent>) -> Vec<egui::ViewportCommand> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 820.))),
            ..Default::default()
        };
        input.viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                events,
                ..Default::default()
            },
        );
        let Self {
            ctx, frame, app, ..
        } = self;
        let output = ctx.run(input, |ctx| eframe::App::update(app, ctx, frame));
        self.painted = texts(&output);
        self.cursor = output.platform_output.cursor_icon;
        output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }

    /// One frame with `events`, returning the commands it sent to the
    /// window.
    pub(super) fn step_events_commands(
        &mut self,
        events: Vec<Event>,
    ) -> Vec<egui::ViewportCommand> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 820.))),
            events,
            ..Default::default()
        };
        let Self {
            ctx, frame, app, ..
        } = self;
        let output = ctx.run(input, |ctx| eframe::App::update(app, ctx, frame));
        self.painted = texts(&output);
        output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }

    pub(super) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.step(vec![]);
        }
    }

    /// Run frames until `done`, failing after [`WAIT`].
    pub(super) fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        loop {
            self.step(vec![]);
            if done(self) {
                return;
            }
            assert!(
                start.elapsed() < crate::test_time::scaled(WAIT),
                "timed out waiting for {what}; painted: {:?}",
                self.painted.iter().map(|(t, _)| t).collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Run frames until the variable writes started so far are done.
    pub(super) fn settle_vars(&mut self) {
        self.until("the variable writes", |h| h.app.vars.jobs == 0);
    }

    pub(super) fn find(&self, text: &str) -> Option<Rect> {
        painted(&self.painted, text).copied()
    }

    pub(super) fn shows(&self, text: &str) -> bool {
        self.painted.iter().any(|(t, _)| t.contains(text))
    }

    /// Where `text` is painted, waiting for it to appear.
    pub(super) fn wait_for(&mut self, text: &str) -> Rect {
        let mut at = None;
        self.until(&format!("{text:?} painted"), |h| {
            at = h.find(text);
            at.is_some()
        });
        at.unwrap()
    }

    /// Wait while a collection scan holds the app back (D53②): a user
    /// sees the loading spinner and waits before clicking or typing.
    pub(super) fn settle_scan(&mut self) {
        if self.app.scan_holds() {
            self.until("the scan to finish", |h| !h.app.scan_holds());
        }
    }

    pub(super) fn hover(&mut self, pos: Pos2) {
        self.step(vec![Event::PointerMoved(pos)]);
    }

    /// Scroll the area under `at` down, as a mouse wheel does, until
    /// `text` is painted whole on the screen (a widget below the fold is
    /// not painted at all), and return where it is.
    pub(super) fn scroll_to(&mut self, text: &str, at: Pos2) -> Rect {
        self.hover(at);
        let mut found = None;
        self.until(&format!("{text:?} scrolled into view"), |h| {
            found = h.find(text).filter(|r| r.bottom() < 800.);
            if found.is_none() {
                h.step(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -60.),
                    modifiers: Modifiers::NONE,
                }]);
            }
            found.is_some()
        });
        // Let a smooth scroll come to rest before the click.
        self.frames(20);
        self.find(text).unwrap_or_else(|| found.unwrap())
    }

    pub(super) fn click_with(&mut self, pos: Pos2, button: PointerButton) {
        self.settle_scan();
        self.hover(pos);
        let press = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.step(vec![press(true)]);
        self.step(vec![press(false)]);
        self.frames(1);
    }

    pub(super) fn click_at(&mut self, pos: Pos2) {
        self.click_with(pos, PointerButton::Primary);
    }

    /// A primary click at `pos` with `modifiers` held.
    pub(super) fn click_held(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.settle_scan();
        self.held = modifiers;
        self.hover(pos);
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        self.step(vec![press(true)]);
        self.step(vec![press(false)]);
        self.held = Modifiers::NONE;
        self.frames(1);
    }

    /// Press at `from`, move to `to` in small steps and let go there.
    pub(super) fn drag(&mut self, from: Pos2, to: Pos2) {
        self.settle_scan();
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.hover(from);
        self.step(vec![button(from, true)]);
        for i in 1..=12 {
            let t = i as f32 / 12.;
            self.step(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        self.step(vec![Event::PointerMoved(to)]);
        self.step(vec![button(to, false)]);
        self.frames(2);
    }

    /// Click the widget painting `text`.
    pub(super) fn click(&mut self, text: &str) {
        let at = self.wait_for(text);
        self.click_at(at.center());
    }

    pub(super) fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.settle_scan();
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.step(vec![event(true)]);
        self.step(vec![event(false)]);
    }

    pub(super) fn type_text(&mut self, text: &str) {
        self.settle_scan();
        self.step(vec![Event::Text(text.into())]);
    }

    pub(super) fn painted_texts(&self) -> Vec<&str> {
        self.painted.iter().map(|(t, _)| t.as_str()).collect()
    }
}

/// Cmd on macOS, Ctrl elsewhere, as the default keymap binds them.
pub(super) fn primary() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD | Modifiers::COMMAND
    } else {
        Modifiers::CTRL | Modifiers::COMMAND
    }
}

/// A glyph of the app's icon font, as it is painted.
pub(super) fn glyph(icon: Icon) -> String {
    char::from_u32(icon as u32).unwrap().to_string()
}

/// The paths a test server was asked for, in order.
pub(super) type Seen = Arc<Mutex<Vec<String>>>;

/// A 127.0.0.1 server that answers every request with `hello <path>`
/// and records the paths it was asked for.
pub(super) fn serve(app: &App) -> Result<(String, Seen)> {
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
    let base = format!("http://{}", listener.local_addr()?);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    app.runtime.spawn(async move {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = log.clone();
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
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                log.lock().unwrap().push(path.clone());
                let body = format!("hello {path}");
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    Ok((base, seen))
}

/// A collection `api` holding `ping.bru`, a GET of `url`, and a `Local`
/// environment setting `path` to `env-value`.
pub(super) fn collection(dir: &Path, url: &str) -> Result<(PathBuf, PathBuf)> {
    let root = dir.join("api");
    fs::create_dir_all(root.join("environments"))?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    fs::write(
        root.join("ping.bru"),
        format!(
            "meta {{\n  name: Ping\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: {url}\n  body: none\n  auth: none\n}}\n"
        ),
    )?;
    fs::write(
        root.join("environments").join("Local.bru"),
        "vars {\n  path: env-value\n}\n",
    )?;
    let root = bruno_files::paths::canonical(&root)?;
    let request = root.join("ping.bru");
    Ok((root, request))
}

/// A temporary folder spelled as macOS and Windows runners spell theirs:
/// reached through a link on Unix (macOS's `/var` is a link to
/// `/private/var`; Windows' `%TEMP%` has 8.3 names such as `RUNNER~1`),
/// so a test that mixes the spelling it made with the real path the app
/// keeps fails on Linux too. Dropped with both folders.
pub(super) struct LinkedDir {
    path: PathBuf,
    _real: tempfile::TempDir,
    _link: tempfile::TempDir,
}

impl LinkedDir {
    pub(super) fn new() -> Result<Self> {
        let real = tempfile::tempdir()?;
        let link = tempfile::tempdir()?;
        #[cfg(unix)]
        let path = {
            let path = link.path().join("linked");
            std::os::unix::fs::symlink(real.path(), &path)?;
            path
        };
        #[cfg(not(unix))]
        let path = real.path().to_owned();
        Ok(Self {
            path,
            _real: real,
            _link: link,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

/// A folder in `dir` with a name as long as a macOS runner's temporary
/// path, so labels showing it wrap as they do there.
pub(super) fn long_folder(dir: &Path) -> Result<PathBuf> {
    let long = dir.join("a-folder-name-as-long-as-the-temporary-paths-of-macos-runners");
    fs::create_dir_all(&long)?;
    Ok(long)
}

/// A harness with a 127.0.0.1 server and a collection whose request
/// GETs `base` + `path`, opened through the app's own open flow with
/// the sidebar painted.
pub(super) fn opened(dir: &Path, path: &str) -> Result<(Harness, PathBuf, Seen)> {
    let mut h = Harness::new()?;
    let (base, seen) = serve(&h.app)?;
    let (root, request) = collection(dir, &format!("{base}{path}"))?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root);
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.wait_for("Ping");
    Ok((h, request, seen))
}

/// Click the request in the sidebar and wait for its tab.
pub(super) fn open_request(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

/// Click Send and wait for the painted response.
fn send(h: &mut Harness) {
    h.click("Send");
    h.until("the response", |h| {
        let tab = &h.app.c.tabs[h.app.c.active];
        tab.running.is_none() && tab.reply.is_some()
    });
    h.frames(3);
}

/// The first painted `text` that lies in `area`.
pub(super) fn find_in(h: &Harness, text: &str, area: impl Fn(Rect) -> bool) -> Option<Rect> {
    h.painted
        .iter()
        .find(|(t, r)| t == text && area(*r))
        .map(|(_, r)| *r)
}

/// Whether `rect` is in the sidebar (left of the main area).
pub(super) fn in_sidebar(rect: Rect) -> bool {
    rect.center().x < 240.
}

/// The request's tab in the strip: right of the sidebar, near the top.
fn tab_chip(h: &Harness) -> Option<Rect> {
    let url = find_in(h, "GET", |r| !in_sidebar(r) && r.center().y > 120.)?;
    find_in(h, "Ping", |r| {
        !in_sidebar(r) && r.center().y < url.center().y - 10.
    })
}

/// Click the URL box, put the cursor at its end and type `text`.
pub(super) fn type_into_url(h: &mut Harness, url: &str, text: &str) {
    let at = h.wait_for(url);
    h.click_at(at.center());
    h.key(Key::End, Modifiers::NONE);
    h.type_text(text);
    h.frames(2);
}

#[test]
fn smoke_click_request_and_send_shows_the_response() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, seen) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &path);
    send(&mut h);
    assert_eq!(*seen.lock().unwrap(), ["/ping"]);
    // The response panel paints the status and the body.
    assert!(h.find("200 OK").is_some(), "{:?}", h.painted_texts());
    assert!(h.shows("hello /ping"), "{:?}", h.painted_texts());
    Ok(())
}

#[test]
fn smoke_typed_url_edit_and_save_shortcut_write_the_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let before = fs::read_to_string(&path)?;
    open_request(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "?q=1");
    let tab = &h.app.c.tabs[h.app.c.active];
    assert_eq!(tab.request.url, format!("{url}?q=1"));
    assert!(tab.dirty, "typing did not mark the tab dirty");
    h.key(Key::S, primary());
    h.until("the save", |h| {
        !h.app.c.tabs[h.app.c.active].dirty
            && fs::read_to_string(&path).is_ok_and(|text| text.contains("/ping?q=1"))
    });
    let after = fs::read_to_string(&path)?;
    // Only the URL line changed (and the query block it implies).
    assert_eq!(
        after
            .replace("/ping?q=1", "/ping")
            .lines()
            .take(9)
            .collect::<Vec<_>>(),
        before.lines().take(9).collect::<Vec<_>>()
    );
    assert!(after.contains("params:query {\n  q: 1\n}"), "{after}");
    h.frames(3);
    assert!(!h.app.c.tabs[h.app.c.active].dirty);
    Ok(())
}

#[test]
fn smoke_environment_selector_switches_the_sent_value() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, seen) = opened(dir.path(), "/{{path}}")?;
    open_request(&mut h, &path);
    assert!(h.app.c.selection.environment.is_none());
    // The selector: click it, then the environment in its list.
    h.click("No Environment");
    // A collection opened after the start page lists its own
    // environments first, as Bruno's selector does.
    let local = h.wait_for("Local");
    assert!(!h.shows("Create your first global environment"));
    h.click_at(local.center());
    h.until("the environment to apply", |h| {
        h.app
            .c
            .selection
            .environment
            .as_deref()
            .is_some_and(|file| Path::new(file).file_stem() == Some("Local".as_ref()))
    });
    // The selector now paints the environment's name.
    h.wait_for("Local");
    assert!(h.find("No Environment").is_none());
    send(&mut h);
    assert_eq!(*seen.lock().unwrap(), ["/env-value"]);
    assert!(h.shows("hello /env-value"), "{:?}", h.painted_texts());
    Ok(())
}

#[test]
fn smoke_runner_runs_the_collection_and_shows_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _path, seen) = opened(dir.path(), "/ping")?;
    // The collection's context menu in the sidebar: Run.
    let api = find_in(&h, "api", in_sidebar).expect("collection row");
    h.click_with(api.center(), PointerButton::Secondary);
    h.click("Run");
    h.until("the runner page", |h| h.app.c.page == Page::Runner);
    h.click("Run 1 Request");
    h.until("the run to end", |h| {
        h.app
            .c
            .runner
            .as_ref()
            .is_some_and(|r| r.has_results() && !r.running())
    });
    h.frames(3);
    assert_eq!(*seen.lock().unwrap(), ["/ping"]);
    // The results: the filter counts and the request's row with its status.
    let texts = h.painted_texts();
    let count = |label: &str| {
        let at = texts.iter().position(|t| *t == label).expect(label);
        texts[at + 1]
    };
    assert_eq!(count("All"), "1", "{texts:?}");
    assert_eq!(count("Passed"), "1", "{texts:?}");
    assert_eq!(count("Failed"), "0", "{texts:?}");
    let status = h.find("200 - OK").expect("status of the run's request");
    let row = find_in(&h, "Ping", |r| !in_sidebar(r)).expect("the run's request");
    assert!((row.center().y - status.center().y).abs() < 6.);
    Ok(())
}

#[test]
fn smoke_closing_a_dirty_tab_asks_and_holds_shortcuts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let before = fs::read_to_string(&path)?;
    open_request(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "/draft");
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    // Hovering the tab shows its close button at the right end.
    let chip = tab_chip(&h).expect("request tab");
    h.hover(chip.center());
    h.frames(1);
    let close = find_in(&h, &glyph(Icon::X), |r| {
        (r.center().y - chip.center().y).abs() < 6. && r.center().x > chip.right()
    })
    .expect("close button on hover");
    h.click_at(close.center());
    h.wait_for("Hold on..");
    assert!(matches!(h.app.confirm, Some(Confirm::CloseTabs(_))));
    // While the dialog is up the global shortcuts do nothing: no save,
    // no Preferences, the tab stays.
    h.key(Key::S, primary());
    h.key(Key::Comma, primary());
    h.key(Key::W, primary());
    h.frames(3);
    assert!(h.find("Hold on..").is_some());
    assert_eq!(fs::read_to_string(&path)?, before);
    assert!(h.app.c.page != Page::Preferences);
    assert_eq!(h.app.c.tabs.len(), 1);
    assert!(h.app.c.tabs[0].dirty);
    // Don't Save closes the tab and leaves the file as it was.
    h.click("Don't Save");
    h.until("the tab to close", |h| {
        h.app.confirm.is_none() && h.app.c.tabs.iter().all(|t| t.path() != Some(&path))
    });
    assert!(h.find("Hold on..").is_none());
    assert_eq!(fs::read_to_string(&path)?, before);
    Ok(())
}

#[test]
fn smoke_closing_a_dirty_untitled_tab_saves_through_the_off_thread_dialog() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let target = root.join("fresh.bru");
    // The system save dialog, held up until the test answers it.
    let opened_dialogs = Arc::new(Mutex::new(0));
    let (answer, wait) = std::sync::mpsc::channel::<Option<PathBuf>>();
    let wait = Mutex::new(wait);
    {
        let opened_dialogs = opened_dialogs.clone();
        crate::picker::fake_save_files(&h.ctx, move || {
            *opened_dialogs.lock().unwrap() += 1;
            wait.lock().unwrap().recv().unwrap()
        });
    }
    h.app.new_tab();
    let id = h.app.c.tabs[h.app.c.active].id;
    h.frames(2);
    // An untitled request with an edit: its URL box is empty.
    h.app.c.tabs[h.app.c.active].request.url = "https://fresh.test".into();
    h.app.c.tabs[h.app.c.active].dirty = true;
    h.frames(2);
    h.key(Key::W, primary());
    h.wait_for("Hold on..");
    let save = h.wait_for("Save");
    h.click_at(save.center());
    h.wait_for("Request name");
    // The frame keeps drawing; the shortcuts do nothing while the Save
    // Request modal is up (the stand-in user fills it in on its thread).
    h.key(Key::S, primary());
    h.key(Key::Comma, primary());
    h.frames(3);
    assert_eq!(*opened_dialogs.lock().unwrap(), 1);
    assert!(h.app.c.page != Page::Preferences);
    assert!(h.app.c.tabs.iter().any(|t| t.id == id && t.dirty));
    // Cancel: the tab stays open with its changes.
    answer.send(None).unwrap();
    h.until("the dialog to end", |h| h.app.untitled.is_none());
    h.frames(2);
    assert!(!h.shows("Request name"));
    assert!(h.app.c.tabs.iter().any(|t| t.id == id && t.dirty));
    // Again, with a path: the file is written and the tab closes.
    h.key(Key::W, primary());
    h.click("Save");
    h.wait_for("Request name");
    answer.send(Some(target.clone())).unwrap();
    h.until("the tab to close", |h| {
        h.app.untitled.is_none() && h.app.c.tabs.iter().all(|t| t.id != id)
    });
    assert_eq!(*opened_dialogs.lock().unwrap(), 2);
    assert!(fs::read_to_string(&target)?.contains("https://fresh.test"));
    Ok(())
}

/// B19: drag the open, edited request onto a folder row. The file moves
/// into the folder (off the UI thread), the tab follows it with its edits
/// and Save writes them to the new file.
#[test]
fn smoke_drag_a_request_into_a_folder_moves_it_and_keeps_the_tab() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_owned();
    let folder = root.join("users");
    fs::create_dir(&folder)?;
    fs::write(
        folder.join("folder.bru"),
        "meta {\n  name: users\n  seq: 1\n}\n",
    )?;
    let ctx = h.ctx.clone();
    h.app.rescan(&ctx);
    h.wait_for("users");
    open_request(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "?moved=1");
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    let from = find_in(&h, "Ping", in_sidebar).expect("request row");
    let to = find_in(&h, "users", in_sidebar).expect("folder row");
    h.drag(from.center(), to.center());
    let moved = folder.join("ping.bru");
    h.until("the move", |h| {
        h.app.side_state.jobs == 0 && h.app.c.scan.is_none() && moved.is_file()
    });
    assert!(!path.exists(), "the old file is gone");
    let tab = &h.app.c.tabs[h.app.c.active];
    assert_eq!(tab.path(), Some(moved.as_path()));
    assert!(tab.dirty, "the tab keeps its edits");
    assert!(tab.request.url.ends_with("?moved=1"));
    h.key(Key::S, primary());
    h.until("the save", |h| {
        !h.app.c.tabs[h.app.c.active].dirty
            && fs::read_to_string(&moved).is_ok_and(|t| t.contains("?moved=1"))
    });
    assert!(!path.exists());
    Ok(())
}

/// B19: Cmd/Ctrl+click two requests, right-click one of them: the bulk
/// menu's Delete asks "Delete Requests" for both and removes the files.
#[test]
fn smoke_multi_select_and_bulk_delete() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_owned();
    for (name, seq) in [("alpha", 2), ("beta", 3)] {
        fs::write(
            root.join(format!("{name}.bru")),
            format!("meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: http://x\n  body: none\n  auth: none\n}}\n"),
        )?;
    }
    let ctx = h.ctx.clone();
    h.app.rescan(&ctx);
    h.wait_for("beta");
    let alpha = find_in(&h, "alpha", in_sidebar).expect("alpha row");
    let beta = find_in(&h, "beta", in_sidebar).expect("beta row");
    h.click_held(alpha.center(), primary());
    h.click_held(beta.center(), primary());
    assert_eq!(h.app.shell.selected.len(), 2, "{:?}", h.app.shell.selected);
    // A selection click opens nothing.
    assert!(h.app.c.tabs.iter().all(|t| t.path().is_none()));
    h.click_with(alpha.center(), PointerButton::Secondary);
    h.wait_for("Delete");
    // Plain requests have nothing to collapse: Delete alone, and the
    // bulk menu replaces the item menu.
    assert!(!h.shows("Collapse Selected") && !h.shows("Rename"));
    h.click("Delete");
    h.wait_for("Delete Requests");
    assert!(h.shows("2 requests"), "{:?}", h.painted_texts());
    let confirm = h
        .painted
        .iter()
        .filter(|(t, _)| t == "Delete")
        .map(|(_, r)| *r)
        .next_back()
        .expect("Delete button");
    h.click_at(confirm.center());
    h.until("the deletes", |_| {
        !root.join("alpha.bru").exists() && !root.join("beta.bru").exists()
    });
    assert!(path.exists(), "the unselected request stays");
    assert!(h.app.shell.selected.is_empty());
    Ok(())
}
