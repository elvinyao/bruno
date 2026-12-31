//! B17 QA: running mock servers while their files change on disk, as the
//! JS workspace watcher handles them. Servers bind 127.0.0.1 port 0 and
//! are stopped at the end.
use super::*;
use crate::mock::server::Status;
use crate::mock::store::{InstanceInput, SourceType};
use crate::mock::ui::{Host, ResponseForm};
use std::{fs, time::Duration};

fn app_in(ctx: &egui::Context, workspace: &Path) -> App {
    crate::theme::install(ctx);
    let mut app = App::new(ctx).unwrap();
    app.workspace = workspace.to_owned();
    app.mocks.servers.ephemeral = true;
    app
}

fn with_host<R>(app: &mut App, f: impl FnOnce(&mut crate::mock::ui::Mocks, &Host<'_>) -> R) -> R {
    let refs = app.mock_collections();
    let host = Host {
        workspace: &app.workspace,
        runtime: &app.runtime,
        collections: &refs,
        specs: &[],
    };
    f(&mut app.mocks, &host)
}

/// A running standalone server with one response at `/`; its file and
/// port.
fn running(app: &mut App) -> (String, PathBuf, u16) {
    let uid = with_host(app, |mocks, host| {
        let uid = mocks
            .save_instance(
                host,
                &InstanceInput {
                    name: "Disk".into(),
                    port: 4100,
                    source_type: SourceType::Manual,
                    ..Default::default()
                },
            )
            .unwrap()
            .uid;
        mocks
            .create_response(
                host,
                &ResponseForm {
                    server: uid.clone(),
                    name: "Root".into(),
                    status: 201,
                    body_type: "text".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        mocks.start(host, &uid);
        uid
    });
    let path = app.mocks.store.path_of(&app.workspace, &uid).unwrap();
    let port = app.mocks.servers.get(&uid).unwrap().port;
    (uid, path, port)
}

fn status_of(app: &App, port: u16, path: &str) -> Option<u16> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    app.runtime.block_on(async {
        client
            .get(format!("http://127.0.0.1:{port}{path}"))
            .send()
            .await
            .ok()
            .map(|r| r.status().as_u16())
    })
}

/// Tick (the once-a-second disk check) until `done` or five seconds.
fn tick_until(app: &mut App, mut done: impl FnMut(&mut App) -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)) {
        let workspace = app.workspace.clone();
        app.mocks.tick(&workspace);
        if done(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_running_server_follows_its_file_edited_on_disk() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let (uid, path, port) = running(&mut app);
    assert_eq!(status_of(&app, port, "/"), Some(201));
    // Edited by hand: CRLF, another route, unrelated content kept.
    let text = fs::read_to_string(&path).unwrap();
    let edited = text
        .replace("url: /\n", "url: /edited\n")
        .replace('\n', "\r\n");
    assert_ne!(edited, text);
    fs::write(&path, &edited).unwrap();
    assert!(tick_until(&mut app, |app| status_of(app, port, "/edited") == Some(201)));
    assert_eq!(status_of(&app, port, "/"), Some(404));
    assert!(app.mocks.servers.get(&uid).is_some());
    app.mocks.servers.stop_all();
}

#[test]
fn a_running_server_stops_when_its_file_is_deleted() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let (uid, path, port) = running(&mut app);
    fs::remove_file(&path).unwrap();
    assert!(tick_until(&mut app, |app| app
        .mocks
        .servers
        .get(&uid)
        .is_none()));
    assert!(app.mocks.instances.is_empty());
    assert!(tick_until(&mut app, |app| app.mocks.status(&uid) == Status::Stopped));
    assert!(crate::mock::server::port_free(port));
}

#[test]
fn a_running_server_keeps_going_while_its_file_is_broken() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let (uid, path, port) = running(&mut app);
    fs::write(&path, "mockserver: 2.0.0\ninfo: [unclosed\n").unwrap();
    // Give the disk check a few rounds.
    tick_until(&mut app, |_| false);
    assert!(
        app.mocks.servers.get(&uid).is_some(),
        "the server was stopped"
    );
    assert_eq!(status_of(&app, port, "/"), Some(201));
    assert_eq!(app.mocks.instances.len(), 1);
    app.mocks.servers.stop_all();
}
