//! Fix round 2: WebSocket and gRPC pages keep their files saveable after
//! the app's own writes and ask Reload / Overwrite / Cancel on a stale
//! save, as request tabs do; every dialog holds back global shortcuts.
use super::*;
use std::{fs, time::Duration};

fn request(name: &str, seq: usize, url: &str) -> String {
    format!("meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: {url}\n  body: none\n  auth: none\n}}\n")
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

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    app: App,
    ctx: egui::Context,
}

fn fixture() -> Fixture {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("api");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )
    .unwrap();
    fs::write(root.join("a.bru"), request("A", 1, "https://a.test")).unwrap();
    crate::ws::create_request_file(&root.join("socket.bru"), "Socket", "ws://one.test").unwrap();
    crate::grpc::create_request_file(&root.join("call.bru"), "Call", "grpc://one.test").unwrap();
    // After a.bru in the folder's order, so deleting it renumbers both.
    for (name, seq) in [("call.bru", 2), ("socket.bru", 3)] {
        let path = root.join(name);
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("seq: 1", &format!("seq: {seq}"))).unwrap();
    }
    let root = bruno_files::paths::canonical(&root).unwrap();
    let mut app = App::new(&ctx).unwrap();
    app.request_open(&ctx, root.clone());
    pump(&mut app, &ctx, |app| {
        app.c.scan.is_none() && app.c.root.is_some()
    });
    Fixture {
        _dir: dir,
        root,
        app,
        ctx,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ws,
    Grpc,
}

impl Fixture {
    fn open(&mut self, kind: Kind) -> PathBuf {
        let (name, page) = match kind {
            Kind::Ws => ("socket.bru", Page::WebSocket),
            Kind::Grpc => ("call.bru", Page::Grpc),
        };
        let path = self.root.join(name);
        self.app.open(&self.ctx, &path);
        pump(&mut self.app, &self.ctx, |app| {
            !app.file_pending && app.c.page == page
        });
        path
    }

    fn edit(&mut self, kind: Kind, url: &str) {
        match kind {
            Kind::Ws => self.app.c.ws.doc.edit_url(url),
            Kind::Grpc => self.app.c.grpc.doc.edit_url(url),
        }
    }

    fn url(&self, kind: Kind) -> String {
        match kind {
            Kind::Ws => self.app.c.ws.doc.url().to_owned(),
            Kind::Grpc => self.app.c.grpc.doc.url().to_owned(),
        }
    }

    fn dirty(&self, kind: Kind) -> bool {
        match kind {
            Kind::Ws => self.app.c.ws.is_dirty(),
            Kind::Grpc => self.app.c.grpc.dirty(),
        }
    }

    fn save(&mut self, path: &Path) {
        self.app
            .protocol_file(&self.ctx, FileAction::Save(path.to_owned()));
        pump(&mut self.app, &self.ctx, |app| !app.file_pending);
    }

    fn rescan_and_refresh(&mut self) {
        let before = self.app.tab_refreshes;
        self.app.rescan(&self.ctx);
        pump(&mut self.app, &self.ctx, |app| {
            app.c.scan.is_none() && app.tab_refreshes > before
        });
    }
}

fn still_saves_after_a_renumbering(kind: Kind) {
    let mut f = fixture();
    let path = f.open(kind);
    f.edit(kind, "ws://edited.test");
    let before = fs::read_to_string(&path).unwrap();
    // The app deletes a sibling: the open file is renumbered on disk.
    crate::fsops::delete_item(&f.root, &f.root.join("a.bru")).unwrap();
    assert_ne!(fs::read_to_string(&path).unwrap(), before);
    f.rescan_and_refresh();
    f.save(&path);
    assert!(f.app.error.is_none(), "{:?}", f.app.error);
    assert!(f.app.stale_protocol.is_none());
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("ws://edited.test"), "{text}");
    assert!(!f.dirty(kind));
}

#[test]
fn a_websocket_page_still_saves_after_a_delete_renumbers_its_file() {
    still_saves_after_a_renumbering(Kind::Ws);
}

#[test]
fn a_grpc_page_still_saves_after_a_delete_renumbers_its_file() {
    still_saves_after_a_renumbering(Kind::Grpc);
}

fn reads_again_without_edits(kind: Kind) {
    let mut f = fixture();
    let path = f.open(kind);
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("one.test", "synced.test");
    fs::write(&path, text).unwrap();
    f.rescan_and_refresh();
    assert!(f.url(kind).contains("synced.test"), "{}", f.url(kind));
    assert!(!f.dirty(kind));
}

#[test]
fn a_websocket_page_without_edits_reads_its_changed_file_again() {
    reads_again_without_edits(Kind::Ws);
}

#[test]
fn a_grpc_page_without_edits_reads_its_changed_file_again() {
    reads_again_without_edits(Kind::Grpc);
}

fn stale_save_asks(kind: Kind) {
    let mut f = fixture();
    let path = f.open(kind);
    let theirs = |tag: &str| {
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("one.test", &format!("{tag}.test"));
        fs::write(&path, text).unwrap();
    };
    let which = match kind {
        Kind::Ws => stale::Protocol::Ws,
        Kind::Grpc => stale::Protocol::Grpc,
    };
    f.edit(kind, "ws://mine.test");
    theirs("theirs");
    f.save(&path);
    assert_eq!(f.app.stale_protocol, Some(which));
    assert!(f.app.error.is_none(), "{:?}", f.app.error);
    assert!(fs::read_to_string(&path).unwrap().contains("theirs.test"));
    // Overwrite: the page's request goes over the file as it is now.
    f.app.resolve_stale_protocol(&f.ctx, true);
    pump(&mut f.app, &f.ctx, |app| !app.file_pending);
    assert!(f.app.error.is_none(), "{:?}", f.app.error);
    assert!(fs::read_to_string(&path).unwrap().contains("mine.test"));
    assert!(!f.dirty(kind));
    // Reload: the page drops its edits and shows the file.
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("mine.test", "theirs-again.test");
    fs::write(&path, text).unwrap();
    f.edit(kind, "ws://dropped.test");
    f.save(&path);
    assert_eq!(f.app.stale_protocol, Some(which));
    f.app.resolve_stale_protocol(&f.ctx, false);
    pump(&mut f.app, &f.ctx, |app| !app.file_pending);
    assert!(f.url(kind).contains("theirs-again.test"), "{}", f.url(kind));
    assert!(!f.dirty(kind));
    assert!(f.app.stale_protocol.is_none());
}

#[test]
fn a_stale_websocket_save_asks_and_overwrite_or_reload_settle_it() {
    stale_save_asks(Kind::Ws);
}

#[test]
fn a_stale_grpc_save_asks_and_overwrite_or_reload_settle_it() {
    stale_save_asks(Kind::Grpc);
}

#[test]
fn the_stale_dialog_names_the_websocket_request() {
    let mut f = fixture();
    let path = f.open(Kind::Ws);
    f.edit(Kind::Ws, "ws://mine.test");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("one.test", "theirs.test");
    fs::write(&path, text).unwrap();
    f.save(&path);
    let mut text = String::new();
    for _ in 0..3 {
        let output = f.ctx.run(Default::default(), |ctx| f.app.stale_dialog(ctx));
        text.clear();
        for shape in &output.shapes {
            if let egui::epaint::Shape::Text(t) = &shape.shape {
                text.push_str(&t.galley.job.text);
                text.push('\n');
            }
        }
    }
    for label in ["The file changed on disk", "Socket", "Reload", "Overwrite"] {
        assert!(text.contains(label), "{label}: {text}");
    }
}

/// Ctrl+\ (Collapse Sidebar under the Windows keymap) through the app's
/// global shortcut gate: whether the sidebar flipped.
fn shortcut_fires(app: &mut App, ctx: &egui::Context) -> bool {
    use crate::prefs::keymap::{set_active, Keymap, Os, UserBindings};
    set_active(Keymap::new(true, &UserBindings::new(), Os::Windows));
    let before = app.hide_sidebar;
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Backslash,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.global_shortcuts(ctx));
    app.hide_sidebar != before
}

#[test]
fn every_dialog_holds_back_the_global_shortcuts() {
    let mut f = fixture();
    let root = f.root.clone();
    assert!(!f.app.modal_open());
    assert!(shortcut_fires(&mut f.app, &f.ctx), "no dialog: it fires");
    type Open = Box<dyn Fn(&mut App)>;
    let modals: Vec<(&str, Open)> = vec![
        ("confirm", Box::new(|app| app.confirm = Some(Confirm::Quit))),
        (
            "stale request save",
            Box::new(|app| app.stale_save = Some(1)),
        ),
        (
            "stale protocol save",
            Box::new(|app| app.stale_protocol = Some(stale::Protocol::Grpc)),
        ),
        (
            "create collection",
            Box::new(|app| app.open_create_collection("x")),
        ),
        (
            "install packages",
            Box::new(|app| {
                app.package_report = Some(install_packages::PackageDialog {
                    report: crate::npminstall::Report::from_value(&serde_json::json!({})),
                    root: PathBuf::new(),
                    installing: None,
                    result: None,
                    copied: None,
                    cancel: Default::default(),
                })
            }),
        ),
        (
            "example dialog",
            Box::new(|app| {
                app.example_dialog = Some(examples::ExampleDialog::Delete {
                    path: PathBuf::new(),
                    index: 0,
                    expected: Box::default(),
                    name: "e".into(),
                })
            }),
        ),
        (
            "item dialog",
            Box::new(|app| {
                app.dialog = Some(items::Dialog::Delete {
                    path: PathBuf::new(),
                    directory: false,
                    name: "a".into(),
                })
            }),
        ),
        ("from cURL", Box::new(|app| app.curl.open = true)),
        (
            "untitled save dialog",
            Box::new(|app| {
                app.untitled = Some(untitled_save::Flow {
                    root: None,
                    queue: Default::default(),
                    asking: Some((1, "r".into())),
                    then: untitled_save::Then::Save,
                    saved: false,
                    form: None,
                    cancelled: false,
                })
            }),
        ),
        (
            "open collection",
            Box::new(|app| app.workspace_ui.open_modal = true),
        ),
        (
            "welcome",
            Box::new(|app| {
                app.workspace_ui.welcome = Some(welcome::Welcome {
                    step: 0,
                    location: String::new(),
                })
            }),
        ),
        (
            "OpenAPI modal",
            Box::new(move |app| {
                let mut tab = crate::openapi_sync::ui::SyncTab::new(root.clone(), None);
                tab.modal = Some(crate::openapi_sync::ui::Modal::Disconnect);
                app.c.openapi = Some(tab);
            }),
        ),
    ];
    for (name, open) in modals {
        let mut f = fixture();
        open(&mut f.app);
        assert!(f.app.modal_open(), "{name}");
        assert!(!shortcut_fires(&mut f.app, &f.ctx), "{name} let it through");
    }
}

#[test]
fn a_sidebar_delete_runs_off_the_ui_thread_and_rescans() {
    let mut f = fixture();
    let path = f.root.join("a.bru");
    f.app
        .delete_in_background(&f.ctx, &f.root.clone(), &path, "A");
    pump(&mut f.app, &f.ctx, |app| {
        !path.exists()
            && app.c.scan.is_none()
            && !app.c.sidebar.tree.rows.iter().any(|r| r.path == path)
    });
    assert!(
        f.app.toasts.texts().is_empty(),
        "{:?}",
        f.app.toasts.texts()
    );
}

#[test]
#[should_panic(expected = "only the active workspace's own code switches workspaces")]
fn a_workspace_switch_from_a_parked_collection_is_refused_in_release_builds_too() {
    let mut f = fixture();
    let other = f._dir.path().join("other");
    f.app.background = true;
    f.app.switch_workspace(&f.ctx, other);
}

#[test]
fn one_sanitize_name_with_javascripts_whitespace() {
    // JS `\s` holds U+FEFF but not U+0085.
    for (name, want) in [
        ("\u{feff} -a/b?\u{85}", "a-b-\u{85}"),
        ("  name. . ", "name"),
        ("-x<y>", "x-y-"),
    ] {
        assert_eq!(crate::fsops::sanitize_name(name), want, "{name:?}");
        assert_eq!(
            crate::transfer::common::sanitize_name(name),
            want,
            "{name:?}"
        );
    }
}
