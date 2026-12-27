//! Fix round 1: open tabs stay saveable after the app's own writes; a
//! save that finds its file changed asks Reload / Overwrite / Cancel; an
//! OpenAPI sync waits while the collection has unsaved requests.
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
    fs::write(root.join("b.bru"), request("B", 2, "https://b.test")).unwrap();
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

impl Fixture {
    /// Open `name` in a tab and edit its URL.
    fn edit(&mut self, name: &str, url: &str) -> PathBuf {
        let path = self.root.join(name);
        self.app.open(&self.ctx, &path);
        let p = path.clone();
        pump(&mut self.app, &self.ctx, |app| {
            app.c.tabs[app.c.active].path() == Some(&p)
        });
        let tab = &mut self.app.c.tabs[self.app.c.active];
        tab.request.url = url.into();
        tab.dirty = true;
        path
    }

    fn rescan_and_refresh(&mut self) {
        let before = self.app.tab_refreshes;
        self.app.rescan(&self.ctx);
        pump(&mut self.app, &self.ctx, |app| {
            app.c.scan.is_none() && app.tab_refreshes > before
        });
    }

    fn save(&mut self) {
        self.app.save(&self.ctx).unwrap();
        pump(&mut self.app, &self.ctx, |app| !app.file_pending);
    }
}

#[test]
fn a_tab_still_saves_after_a_delete_renumbers_its_file() {
    let mut f = fixture();
    let b = f.edit("b.bru", "https://edited.test");
    // The app deletes a sibling: b.bru is renumbered on disk.
    crate::fsops::delete_item(&f.root, &f.root.join("a.bru")).unwrap();
    assert!(fs::read_to_string(&b).unwrap().contains("seq: 1"));
    f.rescan_and_refresh();
    f.save();
    assert!(f.app.error.is_none(), "{:?}", f.app.error);
    assert!(f.app.stale_save.is_none());
    let text = fs::read_to_string(&b).unwrap();
    assert!(text.contains("url: https://edited.test"), "{text}");
    assert!(text.contains("seq: 1"), "{text}");
}

#[test]
fn a_tab_without_edits_reads_its_file_again_after_the_app_changes_it() {
    let mut f = fixture();
    let b = f.root.join("b.bru");
    f.app.open(&f.ctx, &b);
    let p = b.clone();
    pump(&mut f.app, &f.ctx, |app| {
        app.c.tabs[app.c.active].path() == Some(&p)
    });
    // Something the app does (an OpenAPI sync) rewrites the request.
    fs::write(&b, request("B", 2, "https://synced.test")).unwrap();
    f.rescan_and_refresh();
    assert_eq!(
        f.app.c.tabs[f.app.c.active].request.url,
        "https://synced.test"
    );
    // And it saves over the new file.
    f.app.c.tabs[f.app.c.active].request.url = "https://mine.test".into();
    f.app.c.tabs[f.app.c.active].dirty = true;
    f.save();
    assert!(f.app.error.is_none(), "{:?}", f.app.error);
    assert!(fs::read_to_string(&b)
        .unwrap()
        .contains("https://mine.test"));
}

#[test]
fn a_stale_save_asks_and_overwrite_or_reload_settle_it() {
    let mut f = fixture();
    let b = f.edit("b.bru", "https://mine.test");
    // The file's request changed under the edited tab.
    fs::write(
        &b,
        format!(
            "{}\ndocs {{\n  Theirs\n}}\n",
            request("B", 2, "https://theirs.test")
        ),
    )
    .unwrap();
    f.save();
    let id = f.app.c.tabs[f.app.c.active].id;
    assert_eq!(f.app.stale_save, Some(id));
    assert!(f.app.error.is_none(), "{:?}", f.app.error);
    // Cancel keeps the edits and the file.
    f.app.stale_save = None;
    assert!(f.app.c.tabs[f.app.c.active].dirty);
    // Overwrite: the tab's request goes over the file as it is now.
    f.save();
    assert_eq!(f.app.stale_save, Some(id));
    f.app.resolve_stale(&f.ctx, true);
    pump(&mut f.app, &f.ctx, |app| !app.file_pending);
    let text = fs::read_to_string(&b).unwrap();
    assert!(text.contains("https://mine.test"), "{text}");
    assert!(!f.app.c.tabs[f.app.c.active].dirty);
    // Reload: the tab drops its edits and shows the file.
    fs::write(&b, request("B", 2, "https://theirs-again.test")).unwrap();
    f.app.c.tabs[f.app.c.active].request.url = "https://dropped.test".into();
    f.app.c.tabs[f.app.c.active].dirty = true;
    f.save();
    assert_eq!(f.app.stale_save, Some(id));
    f.app.resolve_stale(&f.ctx, false);
    pump(&mut f.app, &f.ctx, |app| !app.file_pending);
    assert_eq!(
        f.app.c.tabs[f.app.c.active].request.url,
        "https://theirs-again.test"
    );
    assert!(!f.app.c.tabs[f.app.c.active].dirty);
    assert!(fs::read_to_string(&b).unwrap().contains("theirs-again"));
}

#[test]
fn the_stale_save_dialog_offers_reload_overwrite_and_cancel() {
    let mut f = fixture();
    let b = f.edit("b.bru", "https://mine.test");
    fs::write(&b, request("B", 2, "https://theirs.test")).unwrap();
    f.save();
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
    for label in ["The file changed on disk", "Reload", "Overwrite", "Cancel"] {
        assert!(text.contains(label), "{label}: {text}");
    }
}

#[test]
fn tab_drafts_of_the_collection_hold_back_an_openapi_sync() {
    let mut f = fixture();
    assert!(!f.app.tab_drafts_in(&f.root));
    f.edit("b.bru", "https://mine.test");
    assert!(f.app.tab_drafts_in(&f.root));
    let mut tab = crate::openapi_sync::ui::SyncTab::new(f.root.clone(), None);
    tab.drafts = true;
    tab.ask(crate::openapi_sync::ui::ActionKind::Delete(
        Default::default(),
    ));
    tab.confirm_action();
    assert_eq!(tab.notice(), Some(crate::openapi_sync::ui::DRAFTS_BLOCK));
    tab.drafts = false;
    let mut tab = crate::openapi_sync::ui::SyncTab::new(f.root.clone(), None);
    tab.ask(crate::openapi_sync::ui::ActionKind::Delete(
        Default::default(),
    ));
    tab.confirm_action();
    assert_eq!(tab.notice(), None);
}
