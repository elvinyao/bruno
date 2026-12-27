//! Saving untitled requests from the close question: the save dialog
//! runs off the UI thread, one request after the other, and Cancel in it
//! keeps every tab open with its changes.
use super::*;
use std::{
    collections::VecDeque,
    fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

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
    let root = bruno_files::paths::canonical(&root).unwrap();
    let mut app = App::new(&ctx).unwrap();
    app.request_open(&ctx, root.clone());
    let mut f = Fixture {
        _dir: dir,
        root,
        app,
        ctx,
    };
    f.pump(|app| app.c.scan.is_none() && app.c.root.is_some());
    f
}

impl Fixture {
    /// Run the app's per-frame work until `done`.
    fn pump(&mut self, mut done: impl FnMut(&mut App) -> bool) {
        let start = std::time::Instant::now();
        while !done(&mut self.app) {
            assert!(
                start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
                "timed out"
            );
            self.app.receive(&self.ctx);
            self.app.picked(&self.ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A new untitled tab with an edited URL.
    fn untitled(&mut self, url: &str) -> u64 {
        self.app.new_tab();
        let tab = self.app.c.tabs.last_mut().unwrap();
        tab.request.url = url.into();
        tab.dirty = true;
        tab.id
    }

    fn tab(&self, id: u64) -> Option<&Tab> {
        self.app.c.tabs.iter().find(|tab| tab.id == id)
    }

    /// Wait for the saves to end and the collection's scan after them.
    fn settle(&mut self) {
        self.pump(|app| app.untitled.is_none() && app.c.scan.is_none() && !app.file_pending);
    }
}

/// Answer the save dialogs with `answers` in order, counting them and
/// noting which files already existed when each was asked.
fn answers(
    ctx: &egui::Context,
    answers: Vec<Option<PathBuf>>,
    watch: Vec<PathBuf>,
) -> Arc<Mutex<Vec<Vec<bool>>>> {
    let queue = Mutex::new(VecDeque::from(answers));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    crate::picker::fake_save_files(ctx, move || {
        log.lock()
            .unwrap()
            .push(watch.iter().map(|p| p.exists()).collect());
        queue
            .lock()
            .unwrap()
            .pop_front()
            .expect("an unexpected dialog")
    });
    asked
}

#[test]
fn save_on_close_writes_the_chosen_file_then_closes_the_tab() {
    let mut f = fixture();
    let id = f.untitled("https://one.test");
    let path = f.root.join("one.bru");
    let asked = answers(&f.ctx, vec![Some(f.root.join("one"))], vec![]);
    f.app.save_and_close(&f.ctx, vec![id]);
    // The dialog is up: the app keeps running and its shortcuts hold back.
    assert!(f.app.untitled.is_some());
    assert!(f.app.modal_open());
    f.settle();
    assert_eq!(asked.lock().unwrap().len(), 1);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("https://one.test"), "{text}");
    assert!(text.contains("name: one"), "{text}");
    assert!(f.tab(id).is_none(), "the tab closed");
    assert!(!f.app.modal_open());
    assert!(
        f.app.toasts.texts().is_empty(),
        "{:?}",
        f.app.toasts.texts()
    );
}

#[test]
fn cancel_in_the_dialog_keeps_the_tab_open_with_its_changes() {
    let mut f = fixture();
    let id = f.untitled("https://kept.test");
    let asked = answers(&f.ctx, vec![None], vec![]);
    f.app.save_and_close(&f.ctx, vec![id]);
    f.settle();
    assert_eq!(asked.lock().unwrap().len(), 1);
    let tab = f.tab(id).expect("the tab stays open");
    assert!(tab.dirty);
    assert!(tab.file.is_none());
    assert_eq!(tab.request.url, "https://kept.test");
    assert!(f.app.confirm.is_none());
    assert!(!f.app.modal_open());
    let files: Vec<_> = fs::read_dir(&f.root)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files, ["bruno.json"], "nothing was written");
}

#[test]
fn two_untitled_tabs_are_asked_one_after_the_other_then_both_close() {
    let mut f = fixture();
    let first = f.untitled("https://first.test");
    let second = f.untitled("https://second.test");
    let (a, b) = (f.root.join("a.bru"), f.root.join("b.bru"));
    let asked = answers(
        &f.ctx,
        vec![Some(a.clone()), Some(b.clone())],
        vec![a.clone(), b.clone()],
    );
    f.app.save_and_close(&f.ctx, vec![first, second]);
    f.settle();
    // The second dialog came only once the first request was written.
    assert_eq!(
        *asked.lock().unwrap(),
        [vec![false, false], vec![true, false]]
    );
    assert!(fs::read_to_string(&a)
        .unwrap()
        .contains("https://first.test"));
    assert!(fs::read_to_string(&b)
        .unwrap()
        .contains("https://second.test"));
    assert!(f.tab(first).is_none() && f.tab(second).is_none());
}

#[test]
fn cancel_on_the_second_dialog_closes_no_tab() {
    let mut f = fixture();
    let first = f.untitled("https://first.test");
    let second = f.untitled("https://second.test");
    let a = f.root.join("a.bru");
    answers(&f.ctx, vec![Some(a.clone()), None], vec![]);
    f.app.save_and_close(&f.ctx, vec![first, second]);
    f.settle();
    // The first is saved and stays open, clean; the second keeps its changes.
    assert!(a.is_file());
    let saved = f.tab(first).expect("first stays open");
    assert!(!saved.dirty);
    assert_eq!(saved.path(), Some(a.as_path()));
    let kept = f.tab(second).expect("second stays open");
    assert!(kept.dirty && kept.file.is_none());
}

#[test]
fn a_second_save_while_the_dialog_is_up_opens_no_second_dialog() {
    let mut f = fixture();
    let id = f.untitled("https://once.test");
    let path = f.root.join("once.bru");
    let opened = Arc::new(AtomicUsize::new(0));
    let (release, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    {
        let opened = opened.clone();
        let path = path.clone();
        crate::picker::fake_save_files(&f.ctx, move || {
            opened.fetch_add(1, Ordering::SeqCst);
            wait.lock().unwrap().recv().unwrap();
            Some(path.clone())
        });
    }
    f.app.save_and_close(&f.ctx, vec![id]);
    // Pressed again, from the close question or as Save.
    f.app.save_and_close(&f.ctx, vec![id]);
    f.app.c.active = f.app.c.tabs.iter().position(|t| t.id == id).unwrap();
    f.app.save(&f.ctx).unwrap();
    assert!(!f
        .app
        .save_untitled(&f.ctx, vec![id], untitled_save::Then::Save, false));
    for _ in 0..5 {
        f.app.picked(&f.ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(f.app.modal_open());
    assert!(f.tab(id).is_some_and(|t| t.dirty));
    release.send(()).unwrap();
    f.settle();
    assert_eq!(opened.load(Ordering::SeqCst), 1);
    assert!(path.is_file());
    assert!(f.tab(id).is_none());
}

#[test]
fn save_of_an_untitled_tab_asks_off_the_ui_thread_and_keeps_the_tab() {
    let mut f = fixture();
    let id = f.untitled("https://plain.test");
    let path = f.root.join("plain.bru");
    answers(&f.ctx, vec![Some(path.clone())], vec![]);
    f.app.c.active = f.app.c.tabs.iter().position(|t| t.id == id).unwrap();
    f.app.save(&f.ctx).unwrap();
    f.settle();
    let tab = f.tab(id).expect("Save keeps the tab open");
    assert!(!tab.dirty);
    assert_eq!(tab.path(), Some(path.as_path()));
    assert_eq!(tab.request.name, "plain");
}

#[test]
fn a_path_outside_the_collection_is_refused_and_the_tab_stays() {
    let mut f = fixture();
    let id = f.untitled("https://out.test");
    let outside = f._dir.path().join("out.bru");
    answers(&f.ctx, vec![Some(outside.clone())], vec![]);
    f.app.save_and_close(&f.ctx, vec![id]);
    f.settle();
    assert!(!outside.exists());
    assert!(f.tab(id).is_some_and(|t| t.dirty));
    let toasts = f.app.toasts.texts();
    assert!(
        toasts
            .iter()
            .any(|t| t.contains("Choose a path inside the active collection")),
        "{toasts:?}"
    );
}
