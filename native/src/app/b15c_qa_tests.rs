//! QA B15c: a new user's first start (the sample collection and the
//! welcome flags) and the Install packages dialog, through the app.
//!
//! Tests that need their own HOME (or PATH) run in a child test process
//! started from this test binary, with HOME pointed at a temp folder under
//! /tmp, so the real home folder and the other tests never see them. The
//! child tests do nothing unless QA_B15C_CHILD names their scenario.
use super::install_packages::PackageDialog;
use super::*;
use std::{fs, time::Duration};

const CHILD: &str = "QA_B15C_CHILD";

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("qa-b15c-app-")
        .tempdir_in(if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        })
        .unwrap()
}

fn app(ctx: &egui::Context) -> Result<App> {
    crate::theme::install(ctx);
    App::new(ctx)
}

fn pump(app: &mut App, ctx: &egui::Context, mut done: impl FnMut(&mut App) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "timed out waiting"
        );
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn scanned(app: &mut App) -> bool {
    let mut all = true;
    app.each_collection(|app| {
        all &= app.c.scan.is_none() && (app.c.root.is_some() || app.current.is_none())
    });
    all
}

/// Every file under `dir` with its bytes.
#[cfg(unix)]
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// A home folder whose XDG Documents folder is `~/Documents`.
#[cfg(unix)]
fn home_with_documents() -> tempfile::TempDir {
    let home = tmp();
    fs::create_dir_all(home.path().join(".config")).unwrap();
    fs::create_dir_all(home.path().join("Documents")).unwrap();
    fs::write(
        home.path().join(".config/user-dirs.dirs"),
        "XDG_DOCUMENTS_DIR=\"$HOME/Documents\"\n",
    )
    .unwrap();
    home
}

/// Run the child test `name` with `HOME` set to `home` and `extra` env.
fn run_child(name: &str, scenario: &str, home: &Path, extra: &[(&str, &str)]) {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            &format!("app::b15c_qa_tests::{name}"),
            "--test-threads=1",
            "--nocapture",
        ])
        .env(CHILD, scenario)
        // The child has a home of its own, so it saves preferences.
        .env("BRUNO_TEST_SAVE_PREFS", "1")
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_DOCUMENTS_DIR")
        .env_remove("DISABLE_SAMPLE_COLLECTION_IMPORT");
    for (k, v) in extra {
        command.env(k, v);
    }
    let output = command.output().unwrap();
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "child {scenario} failed:\n{text}");
    assert!(
        text.contains("1 passed"),
        "child {scenario} did not run:\n{text}"
    );
}

fn scenario() -> Option<String> {
    std::env::var(CHILD).ok()
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap())
}

// ------------------------------------------------------------ first start

// HOME and XDG user-dirs choose the Documents folder only on Unix.
#[cfg(unix)]
#[test]
fn qa_a_new_user_gets_the_sample_once_in_documents_bruno() {
    let home = home_with_documents();
    run_child("child_first_start", "new", home.path(), &[]);
}

// HOME and XDG user-dirs choose the Documents folder only on Unix.
#[cfg(unix)]
#[test]
fn qa_an_existing_documents_bruno_folder_is_never_overwritten() {
    let home = home_with_documents();
    let bruno = home.path().join("Documents/bruno");
    let mine = bruno.join("Sample API Collection");
    fs::create_dir_all(mine.join("requests")).unwrap();
    fs::write(
        mine.join("opencollection.yml"),
        "opencollection: 1.0.0\n\ninfo:\n  name: Mine\n",
    )
    .unwrap();
    fs::write(mine.join("requests/a.yml"), "my request").unwrap();
    fs::write(bruno.join("notes.md"), "keep me").unwrap();
    let before = snapshot(&bruno);
    run_child("child_first_start", "existing-docs", home.path(), &[]);
    let after: Vec<_> = snapshot(&bruno)
        .into_iter()
        .filter(|(p, _)| !p.starts_with(bruno.join("Sample API Collection - 1")))
        .collect();
    assert_eq!(after, before, "the user's files are untouched");
    assert!(bruno
        .join("Sample API Collection - 1/opencollection.yml")
        .is_file());
}

// HOME and XDG user-dirs choose the Documents folder only on Unix.
#[cfg(unix)]
#[test]
fn qa_an_existing_user_gets_no_sample_and_no_folder() {
    let home = home_with_documents();
    run_child("child_first_start", "existing-user", home.path(), &[]);
    assert!(!home.path().join("Documents/bruno").exists());
}

// HOME and XDG user-dirs choose the Documents folder only on Unix.
#[cfg(unix)]
#[test]
fn qa_disable_sample_collection_import_writes_nothing() {
    let home = home_with_documents();
    run_child(
        "child_first_start",
        "disabled",
        home.path(),
        &[("DISABLE_SAMPLE_COLLECTION_IMPORT", "true")],
    );
    assert!(!home.path().join("Documents/bruno").exists());
}

#[test]
#[ignore = "QA B15c: with no user-dirs.dirs, Electron's getPath('documents') is ~/Documents (so JS uses ~/Documents/bruno); directories::UserDirs gives none and the sample goes into the app's config folder"]
fn qa_without_xdg_user_dirs_the_sample_goes_to_home_documents_like_electron() {
    let home = tmp();
    run_child("child_first_start", "no-xdg", home.path(), &[]);
}

#[test]
#[ignore = "QA B15c: JS onboardUser on a failed sample import only marks the user as launched (no welcome modal); Rust swallows the error and still shows the welcome modal"]
fn qa_a_failed_sample_import_skips_the_welcome_like_js() {
    let home = tmp();
    // Neither ~/Documents/bruno nor the app's own folder can be made.
    fs::create_dir_all(home.path().join("Documents")).unwrap();
    fs::write(home.path().join("Documents/bruno"), "a file").unwrap();
    fs::write(home.path().join(".config"), "a file").unwrap();
    run_child("child_first_start", "failed", home.path(), &[]);
}

#[test]
fn child_first_start() -> Result<()> {
    let Some(scenario) = scenario() else {
        return Ok(());
    };
    let home = home();
    // The child runs with a temp HOME only.
    assert!(home.starts_with("/tmp"), "{home:?}");
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    assert!(!app.prefs.app.onboarding.has_launched_before);
    let bruno = home.join("Documents/bruno");
    match scenario.as_str() {
        "new" | "existing-docs" => {
            let expected = if scenario == "new" {
                "Sample API Collection"
            } else {
                "Sample API Collection - 1"
            };
            app.start_with(&ctx, None);
            pump(&mut app, &ctx, scanned);
            let sample = crate::workspaces::canonical(&bruno.join(expected));
            assert!(sample.join("opencollection.yml").is_file());
            assert_eq!(app.c.root.as_ref(), Some(&sample), "the sample opens");
            assert!(
                app.workspace_ui.welcome.is_some(),
                "the welcome modal shows"
            );
            assert!(app.prefs.app.onboarding.has_launched_before);
            assert_eq!(app.prefs.app.onboarding.has_seen_welcome_modal, Some(false));
            // Saved: the next start gets no second sample.
            let saved = crate::workspace::Preferences::load();
            assert!(saved.app.onboarding.has_launched_before);
            let mut next = self::app(&ctx)?;
            next.start_with(&ctx, None);
            let samples = fs::read_dir(&bruno)?
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("Sample API Collection")
                })
                .count();
            assert_eq!(samples, if scenario == "new" { 1 } else { 2 });
        }
        "existing-user" => {
            let old = tempfile::tempdir_in("/tmp")?;
            let root = old.path().join("old");
            fs::create_dir_all(&root)?;
            fs::write(
                root.join("bruno.json"),
                r#"{"version":"1","name":"old","type":"collection"}"#,
            )?;
            app.prefs.open = vec![root];
            app.start_with(&ctx, None);
            assert!(app.workspace_ui.welcome.is_none());
            assert!(app.prefs.app.onboarding.has_launched_before);
            assert_eq!(app.prefs.app.onboarding.has_seen_welcome_modal, None);
        }
        "disabled" => {
            app.start_with(&ctx, None);
            assert!(app.workspace_ui.welcome.is_some());
            assert!(app.prefs.app.onboarding.has_launched_before);
            assert!(app.collections.is_empty() && app.c.root.is_none());
        }
        "no-xdg" => {
            app.start_with(&ctx, None);
            assert!(
                bruno
                    .join("Sample API Collection/opencollection.yml")
                    .is_file(),
                "JS writes the sample into ~/Documents/bruno"
            );
        }
        "failed" => {
            app.start_with(&ctx, None);
            assert!(app.prefs.app.onboarding.has_launched_before);
            assert!(
                app.workspace_ui.welcome.is_none(),
                "JS shows no welcome after a failed onboarding"
            );
        }
        other => panic!("unknown scenario {other}"),
    }
    Ok(())
}

// ------------------------------------------------------- install packages

fn screen(events: Vec<egui::Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        events,
        ..Default::default()
    }
}

fn draw(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
    let _ = ctx.run(screen(events), |ctx| {
        CentralPanel::default().show(ctx, |_| {});
        app.package_dialog(ctx);
    });
}

fn escape() -> egui::Event {
    egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn qa_install_dialog_never_runs_by_itself_and_escape_skips() -> Result<()> {
    let dir = tmp();
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    app.package_report = PackageDialog::for_import(&report, dir.path());
    for _ in 0..5 {
        draw(&mut app, &ctx, vec![]);
    }
    assert!(app.package_report.as_ref().unwrap().installing.is_none());
    assert!(app.package_report.as_ref().unwrap().result.is_none());
    draw(&mut app, &ctx, vec![escape()]);
    draw(&mut app, &ctx, vec![]);
    assert!(app.package_report.is_none(), "Escape is Skip");
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

#[test]
#[ignore = "QA B15c: in JS Skip (and the modal's close) still work while npm runs (the install goes on in the background); Rust never leaves npm running unseen, so while it runs Skip and Escape are off and Cancel stops npm and its children (B15c fix 2)"]
fn qa_install_dialog_can_be_skipped_while_installing_like_js() {
    let dir = tmp();
    let ctx = egui::Context::default();
    let mut app = app(&ctx).unwrap();
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    let mut dialog = PackageDialog::for_import(&report, dir.path()).unwrap();
    dialog.installing = Some(std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(2));
        crate::npminstall::Outcome::default()
    }));
    app.package_report = Some(dialog);
    draw(&mut app, &ctx, vec![]);
    draw(&mut app, &ctx, vec![escape()]);
    draw(&mut app, &ctx, vec![]);
    assert!(app.package_report.is_none());
}

#[cfg(unix)]
#[test]
fn qa_install_runs_on_request_in_the_collection_folder_with_node_from_path() {
    let bin = tmp();
    let log = bin.path().join("log");
    fake_node_on(bin.path(), &log);
    let home = home_with_documents();
    run_child(
        "child_install",
        "fake-node",
        home.path(),
        &[
            ("PATH", &format!("{}:/usr/bin:/bin", bin.path().display())),
            ("QA_B15C_LOG", &log.display().to_string()),
        ],
    );
}

#[cfg(unix)]
#[test]
fn qa_install_without_node_reports_npm_not_found() {
    let empty = tmp();
    let home = home_with_documents();
    run_child(
        "child_install",
        "no-node",
        home.path(),
        &[("PATH", &empty.path().display().to_string())],
    );
}

/// A `node` that runs npm's "CLI" with sh, and a "CLI" that logs.
#[cfg(unix)]
fn fake_node_on(bin: &Path, log: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(bin.join("node_modules/npm/bin")).unwrap();
    let node = bin.join("node");
    fs::write(&node, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        bin.join("node_modules/npm/bin/npm-cli.js"),
        format!(
            "pwd > '{log}'; for a in \"$@\"; do echo \"[$a]\" >> '{log}'; done\n",
            log = log.display()
        ),
    )
    .unwrap();
}

#[test]
fn child_install() -> Result<()> {
    let Some(scenario) = scenario() else {
        return Ok(());
    };
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let parent = tempfile::tempdir_in("/tmp")?;
    let root = parent.path().join("imported 東京");
    fs::create_dir(&root)?;
    let report = serde_json::json!({"needsInstall": ["left-pad", "@scope/pkg"]});
    app.package_report = PackageDialog::for_import(&report, &root);
    draw(&mut app, &ctx, vec![]);
    assert!(app.package_report.as_ref().unwrap().installing.is_none());
    // The Install button's action.
    app.package_report.as_mut().unwrap().start_install(&ctx);
    let start = std::time::Instant::now();
    while app.package_report.as_ref().unwrap().installing.is_some() {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)));
        draw(&mut app, &ctx, vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    let result = app.package_report.as_ref().unwrap().result.clone().unwrap();
    match scenario.as_str() {
        "fake-node" => {
            assert!(result.success, "{result:?}");
            let log = fs::read_to_string(std::env::var("QA_B15C_LOG")?)?;
            let lines: Vec<&str> = log.lines().collect();
            assert_eq!(
                lines,
                [
                    bruno_files::paths::canonical(&root)?.to_str().unwrap(),
                    "[install]",
                    "[--save]",
                    "[left-pad]",
                    "[@scope/pkg]"
                ]
            );
            assert!(app.toasts.contains("Installed 2 packages"));
            assert_eq!(app.package_report.as_ref().unwrap().confirm_label(), "Done");
        }
        "no-node" => {
            assert_eq!(result.error_code, Some("NPM_NOT_FOUND"));
            assert_eq!(
                result.failure_message(),
                "npm was not found on your PATH. Install Node.js/npm, then retry or run the command manually."
            );
            assert!(app
                .toasts
                .contains("npm install failed. See details below."));
            assert!(app.package_report.as_ref().unwrap().shows_skip());
        }
        other => panic!("unknown scenario {other}"),
    }
    Ok(())
}

// ------------------------------------------- Cancel and close (B15c fixes)

/// Where the text `label` was drawn in the last frame.
#[cfg(unix)]
fn text_rect(output: &egui::FullOutput, label: &str) -> Option<Rect> {
    fn find(shape: &egui::Shape, label: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|c| find(&c.shape, label))
}

#[cfg(unix)]
fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    ctx.run(screen(events), |ctx| {
        CentralPanel::default().show(ctx, |_| {});
        app.package_dialog(ctx);
    })
}

/// Click the button labelled `label`.
#[cfg(unix)]
fn click(app: &mut App, ctx: &egui::Context, label: &str) {
    let output = frame(app, ctx, vec![]);
    let at = text_rect(&output, label)
        .unwrap_or_else(|| panic!("no {label:?} drawn"))
        .center();
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(app, ctx, vec![egui::Event::PointerMoved(at)]);
    frame(app, ctx, vec![button(true)]);
    frame(app, ctx, vec![button(false)]);
}

/// A dialog whose install runs a fake npm that starts a child and waits;
/// the pid files of both are under `scripts`.
#[cfg(unix)]
fn running_dialog(scripts: &Path, collection: &Path) -> PackageDialog {
    use std::os::unix::fs::PermissionsExt;
    let bin = scripts.join("bin");
    fs::create_dir_all(bin.join("node_modules/npm/bin")).unwrap();
    let node = bin.join("node");
    fs::write(&node, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
    let cli = bin.join("node_modules/npm/bin/npm-cli.js");
    let pids = scripts.join("pids");
    fs::write(
        &cli,
        format!(
            "sleep 30 & echo $! > '{p}.child'; echo $$ > '{p}'; wait\n",
            p = pids.display()
        ),
    )
    .unwrap();
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    let mut dialog = PackageDialog::for_import(&report, collection).unwrap();
    let cancel = dialog.cancel.clone();
    let invocation = crate::npminstall::Invocation { node, cli };
    let root = collection.to_owned();
    dialog.installing = Some(std::thread::spawn(move || {
        crate::npminstall::run_with(
            Some(&invocation),
            &root,
            &["left-pad".to_owned()],
            crate::npminstall::TIMEOUT,
            crate::npminstall::MAX_OUTPUT,
            &cancel,
        )
    }));
    dialog
}

#[cfg(unix)]
fn pid_of(path: &Path) -> String {
    let start = std::time::Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(path) {
            if text.ends_with('\n') {
                return text.trim().to_owned();
            }
        }
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
            "no {path:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn ended(pid: &str) -> bool {
    let start = std::time::Instant::now();
    loop {
        let alive = std::process::Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        if !alive {
            return true;
        }
        if start.elapsed() > crate::test_time::scaled(Duration::from_secs(3)) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
#[test]
fn the_cancel_button_stops_npm_and_what_it_started() -> Result<()> {
    let scripts = tmp();
    let collection = tmp();
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.package_report = Some(running_dialog(scripts.path(), collection.path()));
    let npm_pid = pid_of(&scripts.path().join("pids"));
    let child = pid_of(&scripts.path().join("pids.child"));
    // While npm runs there is no Skip, and Escape does not close it.
    frame(&mut app, &ctx, vec![]);
    let output = frame(&mut app, &ctx, vec![]);
    assert!(text_rect(&output, "Skip").is_none());
    assert!(text_rect(&output, "Installing…").is_some());
    frame(&mut app, &ctx, vec![escape()]);
    assert!(app.package_report.is_some());
    click(&mut app, &ctx, "Cancel");
    let start = std::time::Instant::now();
    while app.package_report.as_ref().unwrap().installing.is_some() {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
            "cancel took too long"
        );
        frame(&mut app, &ctx, vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ended(&npm_pid), "npm ended");
    assert!(ended(&child), "npm's child ended");
    let dialog = app.package_report.as_ref().unwrap();
    assert_eq!(
        dialog.result.as_ref().unwrap().error_code,
        Some("CANCELLED")
    );
    assert_eq!(dialog.confirm_label(), "Install 1 package");
    assert!(dialog.shows_skip());
    assert!(app.toasts.contains("npm install cancelled"));
    let output = frame(&mut app, &ctx, vec![]);
    assert!(text_rect(&output, "Skip").is_some());
    Ok(())
}

#[cfg(unix)]
#[test]
fn closing_the_dialog_or_the_app_never_leaves_npm_running() -> Result<()> {
    let scripts = tmp();
    let collection = tmp();
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.package_report = Some(running_dialog(scripts.path(), collection.path()));
    let npm_pid = pid_of(&scripts.path().join("pids"));
    let child = pid_of(&scripts.path().join("pids.child"));
    frame(&mut app, &ctx, vec![]);
    // The app going away drops the dialog.
    drop(app);
    assert!(ended(&npm_pid), "npm ended");
    assert!(ended(&child), "npm's child ended");
    Ok(())
}

// ------------------------------------------------ New Request is still there

/// The sidebar's + now makes a collection (as in Bruno); New Request is
/// still reached by its shortcut and the collection's and tab's menus.
#[test]
fn qa_new_request_is_still_reachable_where_bruno_offers_it() -> Result<()> {
    let dir = tmp();
    let root = dir.path().join("api");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_collection(&ctx, root.clone(), None);
    pump(&mut app, &ctx, scanned);
    let modifiers = if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD | Modifiers::COMMAND
    } else {
        Modifiers::CTRL | Modifiers::COMMAND
    };
    let input = RawInput {
        events: vec![egui::Event::Key {
            key: Key::N,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let tabs = app.c.tabs.len();
    let _ = ctx.run(input, |ctx| app.shortcuts(ctx));
    // With no sidebar folder focused Bruno's RequestTab opens the New
    // Request dialog where the active tab is: here the collection root
    // (P1, SH-221); on a focused folder, in that folder.
    assert_eq!(app.c.tabs.len(), tabs, "the newRequest shortcut");
    // Compare canonically: on macOS the temp dir lives under /private.
    let canon = |p: &std::path::Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    assert!(matches!(
        app.dialog,
        Some(super::items::Dialog::NewRequest { ref dir, .. }) if canon(dir) == canon(&root)
    ));
    // The collection's own menu and a folder's still list it (their
    // labels come from the sidebar's menu builders).
    let source = include_str!("../sidebar.rs");
    let root_menu = &source[source.find("fn root_menu").unwrap()..];
    assert!(root_menu[..root_menu.find("fn generates_code").unwrap()]
        .contains(r#"add(ui, "New Request", Some(Key::N), Command::NewRequest)"#));
    let item_menu = &source[source.find("fn item_menu").unwrap()..];
    let item_menu = &item_menu[..item_menu.find("\n}\n").unwrap()];
    assert!(item_menu.contains(r#"add(ui, "New Request", Some(Key::N), Command::NewRequest)"#));
    let chrome = include_str!("chrome.rs");
    assert!(chrome.contains("TabCommand::NewRequest,"));
    Ok(())
}
