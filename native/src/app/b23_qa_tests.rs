//! B23 QA: invalid request files in the scan (checked against what
//! Bruno's own parsers accept), global search and Search Sidebar in the
//! frame, the "Unsaved Transient Requests" list, and the error page.
use super::smoke_tests::{collection, open_request, opened, primary, Harness, LinkedDir};
use super::*;
use crate::workspace::{check_request, Tree, MAX_CHECKED_SIZE};
use std::fs;

/// Whether the scan marks `bytes`, written as `name`, invalid; with its
/// reason.
fn verdict(dir: &Path, name: &str, bytes: &[u8]) -> Option<String> {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    check_request(&path).map(|f| f.message)
}

const GOOD: &str = "meta {\n  name: A\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x.test\n  body: none\n  auth: none\n}\n";
const YML: &str =
    "info:\n  name: A\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x.test\n";

/// Files Bruno's watcher loads without `item.error` (bruno-lang's grammar
/// accepts them, the request parsers add no check) that the scan already
/// treats the same way.
#[test]
fn request_variants_bruno_accepts_are_not_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bru: Vec<(&str, String)> = vec![
        ("crlf", GOOD.replace('\n', "\r\n")),
        ("no_final_newline", GOOD.trim_end().to_owned()),
        ("tabs", GOOD.replace("  ", "\t")),
        ("custom_method", "meta {\n  name: A\n  seq: 1\n}\n\nhttp {\n  method: PURGE\n  url: https://x.test\n}\n".into()),
        ("options", GOOD.replace("get {", "options {")),
        ("trace", GOOD.replace("get {", "trace {")),
        ("connect", GOOD.replace("get {", "connect {")),
        ("seq_text", GOOD.replace("seq: 1", "seq: abc")),
        ("no_seq_no_name", GOOD.replace("  seq: 1\n", "").replace("  name: A\n", "")),
        ("tags", GOOD.replace("seq: 1", "seq: 1\n  tags: [\n    smoke\n    a-b\n  ]")),
        ("multiline", format!("{GOOD}\nheaders {{\n  x: '''\n    a\n    b\n  '''\n}}\n")),
        ("annotations", format!("{GOOD}\nvars:pre-request {{\n  @description(\"found in C:\\Users\")\n  key:value\n  @description(\"height of 2' \")\n  key2:value\n}}\n")),
        ("quoted_disabled_key", format!("{GOOD}\nheaders {{\n  ~\"a b\": 1\n}}\n")),
        ("empty_and_blank_dicts", format!("{GOOD}\nheaders {{\n}}\n\nparams:query {{\n\n  a: 1\n\n}}\n")),
        ("body_crlf", format!("{GOOD}\nbody:json {{\n  {{\"a\": 1}}\n}}\n").replace('\n', "\r\n")),
        ("multipart", format!("{GOOD}\nbody:multipart-form {{\n  f: @file(a.txt) @contentType(text/plain)\n}}\n")),
        ("settings", format!("{GOOD}\nsettings {{\n  encodeUrl: true\n  timeout: 0\n}}\n")),
        ("graphql", "meta {\n  name: A\n  type: graphql\n  seq: 1\n}\n\npost {\n  url: https://x.test\n  body: graphql\n}\n".into()),
        ("braces_in_value", format!("{GOOD}\nheaders {{\n  x: {{{{a}}}}\n}}\n")),
    ];
    for (name, text) in bru {
        assert_eq!(
            verdict(d, &format!("{name}.bru"), text.as_bytes()),
            None,
            "{name}"
        );
    }
    let yml: Vec<(&str, Vec<u8>)> = vec![
        ("crlf", YML.replace('\n', "\r\n").into()),
        // The `yaml` package drops a byte-order mark.
        ("bom", [&[0xEF, 0xBB, 0xBF][..], YML.as_bytes()].concat()),
        ("unknown_key", format!("{YML}foo: bar\n").into()),
        ("lower_method", YML.replace("GET", "get").into()),
        ("seq_string", YML.replace("seq: 1", "seq: '1'").into()),
        ("anchor", format!("{YML}x: &i\n  a: 1\ny: *i\n").into()),
        ("graphql", b"info:\n  name: A\n  type: graphql\n  seq: 1\ngraphql:\n  method: POST\n  url: https://x.test\n".to_vec()),
        ("websocket", b"info:\n  name: A\n  type: websocket\n  seq: 1\nwebsocket:\n  url: ws://x.test\n".to_vec()),
        ("grpc", b"info:\n  name: A\n  type: grpc\n  seq: 1\ngrpc:\n  url: x.test:1\n  method: a.B/C\n".to_vec()),
    ];
    for (name, bytes) in yml {
        assert_eq!(verdict(d, &format!("{name}.yml"), &bytes), None, "{name}");
    }
}

/// Files Bruno marks with `item.error` that the scan marks invalid too.
#[test]
fn files_both_reject_are_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (name, text) in [
        // tagend is a newline then `}`: a one-line block does not parse.
        ("one_line.bru", "meta { name: A }\n".to_owned()),
        // A `}` at the start of a line ends a text block early.
        (
            "script_brace.bru",
            format!("{GOOD}\nscript:pre-request {{\n  if (a) {{\n}}\n}}\n"),
        ),
        ("unterminated.bru", GOOD.trim_end_matches("}\n").to_owned()),
        // No `info.type`: parseItem throws "Invalid item: missing type".
        ("empty.yml", String::new()),
        ("info_only.yml", "info:\n  name: A\n".into()),
        ("list.yml", "- a\n- b\n".into()),
        ("scalar.yml", "hello\n".into()),
        ("tabs.yml", YML.replace("  ", "\t")),
    ] {
        assert!(verdict(d, name, text.as_bytes()).is_some(), "{name}");
    }
}

/// bruno-lang's grammar accepts a file with no method block (an empty
/// file too): `parseBruRequest` reads method "" and no URL, and the
/// watcher loads it as a request with no error. The scan marks it
/// invalid ("expected an HTTP request"), as it does bruno-lang's own
/// fixtures `bruToJson-*-body.bru` and `annotations.bru`.
#[test]
fn bru_without_a_method_block_is_not_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (name, text) in [
        ("meta_only.bru", "meta {\n  name: A\n  seq: 1\n}\n"),
        (
            "meta_typed.bru",
            "meta {\n  name: A\n  type: http\n  seq: 1\n}\n",
        ),
        ("empty.bru", ""),
        (
            "example_only.bru",
            "meta {\n  name: A\n  type: http\n}\n\nexample {\n  name: E\n}\n",
        ),
    ] {
        assert_eq!(verdict(d, name, text.as_bytes()), None, "{name}");
    }
}

/// `parseBruRequest` reads any other `meta.type` as an HTTP request, and
/// `type: app` as an App item (Bruno's Apps; not in this port, SH-196).
/// Neither gets `item.error`; the scan lists both as invalid.
#[test]
fn app_and_unknown_types_are_not_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let cases: [(&str, &[u8]); 4] = [
        (
            "app.bru",
            b"meta {\n  name: A\n  type: app\n  seq: 1\n}\n\napp {\n  code: x\n}\n",
        ),
        (
            "other.bru",
            b"meta {\n  name: A\n  type: foo\n  seq: 1\n}\n\nget {\n  url: https://x.test\n}\n",
        ),
        (
            "app.yml",
            b"info:\n  name: A\n  type: app\n  seq: 1\napp:\n  code: x\n",
        ),
        ("script.yml", b"type: script\nscript: console.log(1)\n"),
    ];
    let wrong: Vec<_> = cases
        .iter()
        .filter_map(|(name, bytes)| verdict(d, name, bytes).map(|m| format!("{name}: {m}")))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The watcher reads every file with `readFileSync(path, 'utf8')`, which
/// replaces bytes that are not UTF-8: a Latin-1 or Shift_JIS file loads.
#[test]
fn non_utf8_requests_are_not_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let latin1 = [GOOD.as_bytes(), b"\ndocs {\n  caf\xe9\n}\n"].concat();
    assert_eq!(verdict(d, "latin1.bru", &latin1), None);
    // 日本 in Shift_JIS.
    let sjis = [YML.as_bytes(), b"docs: \x93\xfa\x96\x7b\n"].concat();
    assert_eq!(verdict(d, "sjis.yml", &sjis), None);
}

/// A WebSocket or gRPC request without its `ws` / `grpc` block: Bruno
/// reads it with no URL; the scan says "Missing ws block". The same for
/// a .yml HTTP request without its `http:` map (parseHttpRequest reads
/// `http?.url`).
#[test]
fn requests_without_their_transport_block_are_not_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (name, text) in [
        ("ws.bru", "meta {\n  name: A\n  type: ws\n  seq: 1\n}\n"),
        ("grpc.bru", "meta {\n  name: A\n  type: grpc\n  seq: 1\n}\n"),
        ("http.yml", "info:\n  name: A\n  type: http\n  seq: 1\n"),
    ] {
        assert_eq!(verdict(d, name, text.as_bytes()), None, "{name}");
    }
}

/// The other way round: files Bruno lists with `item.error` that the scan
/// shows as good requests. Ohm's whitespace does not cover U+FEFF and
/// node keeps the mark, so a .bru with a BOM does not parse; an unknown
/// block is outside the grammar; a .yml without `info.type` throws.
#[test]
fn files_bruno_rejects_are_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let bom = [&[0xEF, 0xBB, 0xBF][..], GOOD.as_bytes()].concat();
    let unknown = format!("{GOOD}\nfoo {{\n  a: b\n}}\n");
    let untyped = YML.replace("  type: http\n", "");
    let cases: [(&str, &[u8]); 3] = [
        ("bom.bru", &bom),
        ("unknown.bru", unknown.as_bytes()),
        ("untyped.yml", untyped.as_bytes()),
    ];
    let accepted: Vec<_> = cases
        .iter()
        .filter(|(name, bytes)| verdict(d, name, bytes).is_none())
        .map(|(name, _)| *name)
        .collect();
    assert!(accepted.is_empty(), "{accepted:?}");
}

/// Bruno parses files below MAX_FILE_SIZE (2.5 MB) and leaves the rest
/// unparsed; the scan checks exactly the same ones.
#[test]
fn the_size_limit_is_bruno_s() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let broken = |size: u64| {
        let mut text =
            "meta {\n  name: Big\n  seq: 1\n}\n\nget {\n  url: https://x.test\n".to_owned();
        while (text.len() as u64) < size {
            text.push_str("  x: y\n");
        }
        text.truncate(size as usize - 1);
        text.push('\n');
        text
    };
    let below = broken(MAX_CHECKED_SIZE - 1);
    assert_eq!(below.len() as u64, MAX_CHECKED_SIZE - 1);
    assert!(
        verdict(d, "below.bru", below.as_bytes()).is_some(),
        "one byte under the limit is checked"
    );
    let at = broken(MAX_CHECKED_SIZE);
    assert_eq!(verdict(d, "at.bru", at.as_bytes()), None);
}

/// 5000 requests in folders, a few broken: the scan finds exactly those,
/// in sidebar order, in reasonable time.
#[test]
fn five_thousand_files_scan_in_time() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, _) = collection(dir.path(), "https://x.test")?;
    let mut broken = vec![];
    for f in 0..50 {
        let folder = root.join(format!("f{f:02}"));
        fs::create_dir(&folder)?;
        for r in 0..100 {
            let path = folder.join(format!("r{r:03}.bru"));
            if r == 42 && f % 10 == 3 {
                fs::write(&path, "meta {\n  name: x\n}\n\nget {\n  url: y\n")?;
                broken.push(path);
            } else {
                fs::write(
                    &path,
                    format!("meta {{\n  name: r{r}\n  seq: {}\n}}\n\nget {{\n  url: https://x.test/{f}/{r}\n}}\n\nheaders {{\n  a: b\n}}\n\nscript:pre-request {{\n  bru.setVar('a', 1);\n}}\n", r + 1),
                )?;
            }
        }
    }
    let start = std::time::Instant::now();
    let mut tree = Tree::scan(&root)?;
    tree.check_invalid(&root);
    let took = start.elapsed();
    assert_eq!(tree.rows.iter().filter(|r| !r.directory).count(), 5001);
    let found: Vec<_> = tree.invalid.iter().map(|f| f.path.clone()).collect();
    assert_eq!(found, broken);
    assert_eq!(tree.invalid_count(&root), 5);
    assert!(
        took < crate::test_time::scaled(std::time::Duration::from_secs(20)),
        "{took:?}"
    );
    eprintln!("B23 QA: 5000-file scan took {took:?}");
    Ok(())
}

/// Opening a 5000-file collection: the scan runs off the UI thread, so
/// frames keep coming while it runs.
#[test]
fn opening_a_large_collection_does_not_block_frames() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, _) = collection(dir.path(), "https://x.test")?;
    let words = "word ".repeat(200);
    for r in 0..5000 {
        fs::write(
            root.join(format!("r{r:04}.bru")),
            format!("meta {{\n  name: r{r:04}\n  seq: {}\n}}\n\nget {{\n  url: https://x.test/{r}\n}}\n\ndocs {{\n  {words}\n}}\n", r + 1),
        )?;
    }
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    // The scan is handed to a background job: nothing is read yet when
    // request_open returns (a fast runner may finish it within a frame).
    assert!(
        h.app.c.scan.is_some() && h.app.c.root.is_none(),
        "the scan ran on the UI thread"
    );
    let mut slowest = std::time::Duration::ZERO;
    let mut frames = 0;
    let start = std::time::Instant::now();
    while h.app.c.scan.is_some() || h.app.c.root.is_none() {
        let t = std::time::Instant::now();
        h.frames(1);
        slowest = slowest.max(t.elapsed());
        frames += 1;
        assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(60)));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    eprintln!(
        "B23 QA: open took {:?} over {frames} frames, slowest {slowest:?}",
        start.elapsed()
    );
    assert!(
        slowest
            < crate::test_time::scaled_below(
                std::time::Duration::from_millis(500),
                std::time::Duration::from_secs(2)
            ),
        "slowest frame {slowest:?}"
    );
    h.wait_for("r0000");
    Ok(())
}

/// Bruno binds Cmd/Ctrl+K with Mousetrap and marks CodeMirror inputs
/// `mousetrap`, so the shortcut works while typing in the URL editor.
#[test]
fn global_search_opens_from_the_url_editor() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    let at = h.wait_for(&url);
    h.click_at(at.center());
    h.frames(2);
    assert!(h.ctx.wants_keyboard_input(), "the URL editor has focus");
    h.key(Key::K, primary());
    h.frames(2);
    assert!(h.app.overlay.global_search.is_some());
    // While it is open, the shortcut does not start it over.
    h.type_text("pin");
    h.frames(2);
    h.key(Key::K, primary());
    h.frames(2);
    assert_eq!(
        h.app
            .overlay
            .global_search
            .as_ref()
            .map(|s| s.query.as_str()),
        Some("pin")
    );
    // The URL did not take the typed text.
    assert_eq!(h.app.c.tabs[h.app.c.active].request.url, url);
    Ok(())
}

/// Mousetrap's default stopCallback ignores keys typed in a plain input
/// (the sidebar's search box has no `mousetrap` class): Cmd/Ctrl+K there
/// does not open global search in Bruno.
#[test]
fn global_search_shortcut_waits_in_a_plain_input() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _request, _) = opened(dir.path(), "/ping")?;
    h.key(Key::F, primary());
    h.frames(2);
    assert!(h.app.shell.is_searching() && h.ctx.wants_keyboard_input());
    h.key(Key::K, primary());
    h.frames(2);
    assert!(h.app.overlay.global_search.is_none());
    Ok(())
}

/// A request in a collapsed folder two levels down: picked by keyboard,
/// its folders open in the sidebar and its tab opens. Emptying the box
/// lists the collections at once (no debounce); Enter on no results
/// keeps the modal; PageDown/PageUp move by five.
#[test]
fn global_search_keys_reveal_and_immediate_empty_list() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (root, _) = collection(dir.path(), "https://x.test")?;
    let deep = root.join("a/b");
    fs::create_dir_all(&deep)?;
    fs::write(root.join("a/folder.bru"), "meta {\n  name: A\n}\n")?;
    fs::write(deep.join("folder.bru"), "meta {\n  name: B\n}\n")?;
    for i in 0..8 {
        fs::write(
            deep.join(format!("n{i}.bru")),
            format!("meta {{\n  name: Needle {i}\n  seq: {}\n}}\n\nget {{\n  url: https://n.test/{i}\n}}\n", i + 1),
        )?;
    }
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the collection", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.app.c.sidebar.collapse_all();
    h.frames(2);
    h.key(Key::K, primary());
    h.frames(2);
    h.type_text("needle");
    h.until("the results", |h| {
        h.app
            .overlay
            .global_search
            .as_ref()
            .is_some_and(|s| s.results.len() == 8)
    });
    let sel = |h: &Harness| h.app.overlay.global_search.as_ref().unwrap().selected;
    h.key(Key::PageDown, Modifiers::NONE);
    assert_eq!(sel(&h), 5);
    h.key(Key::PageDown, Modifiers::NONE);
    assert_eq!(sel(&h), 7);
    h.key(Key::PageUp, Modifiers::NONE);
    assert_eq!(sel(&h), 2);
    h.key(Key::Enter, Modifiers::NONE);
    let picked = deep.join("n2.bru");
    h.until("the picked request's tab", |h| {
        h.app.overlay.global_search.is_none()
            && h.app.c.tabs.get(h.app.c.active).and_then(|t| t.path()) == Some(picked.as_path())
    });
    assert!(!h.app.c.sidebar.is_closed(&root.join("a")));
    assert!(!h.app.c.sidebar.is_closed(&deep));
    // Backspace to empty: the collections come back in the same frame.
    h.key(Key::K, primary());
    h.frames(2);
    h.type_text("zz");
    h.frames(1);
    h.key(Key::Backspace, Modifiers::NONE);
    h.key(Key::Backspace, Modifiers::NONE);
    let s = h.app.overlay.global_search.as_ref().unwrap();
    assert!(s.query.is_empty());
    assert_eq!(s.results.len(), 2, "documentation and the collection");
    // Enter with no results does nothing.
    h.type_text("qqqqq");
    h.until("no results", |h| {
        h.app
            .overlay
            .global_search
            .as_ref()
            .is_some_and(|s| s.results.is_empty() && s.query == "qqqqq")
    });
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert!(h.app.overlay.global_search.is_some());
    Ok(())
}

fn untitled(h: &mut Harness, url: &str) -> u64 {
    h.app.new_tab();
    let tab = h.app.c.tabs.last_mut().unwrap();
    tab.request.url = url.into();
    tab.dirty = true;
    tab.id
}

/// The list's close button (Bruno's handleCancel) leaves every tab open
/// and unsaved; Escape does not close it (disableEscapeKey).
#[test]
fn transient_list_close_keeps_the_tabs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _request, _) = opened(dir.path(), "/ping")?;
    let a = untitled(&mut h, "https://a.test");
    let b = untitled(&mut h, "https://b.test");
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![a, b]);
    let title = h.wait_for("Unsaved Transient Requests");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    assert!(h.app.overlay.transient_summary.is_some());
    let x = super::smoke_tests::glyph(Icon::X);
    let close = h
        .painted
        .iter()
        .find(|(t, r)| *t == x && (r.center().y - title.center().y).abs() < 12.)
        .map(|(_, r)| r.center())
        .expect("the close button");
    h.click_at(close);
    h.frames(3);
    assert!(h.app.overlay.transient_summary.is_none() && h.app.untitled.is_none());
    for id in [a, b] {
        let tab = h.app.c.tabs.iter().find(|t| t.id == id).expect("kept open");
        assert!(tab.dirty && tab.file.is_none());
    }
    Ok(())
}

/// Close with a saved request's edit and three untitled ones: Save
/// writes the saved one and lists the three (D51); each row's Save
/// writes that one; with one left, its own dialog comes; cancelling it
/// closes no tab (D35).
#[test]
fn close_all_saves_files_and_lists_the_transient_ones() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    let saved_tab = h.app.c.tabs[active].id;
    h.app.c.tabs[active].request.url.push_str("?edited=1");
    h.app.c.tabs[active].dirty = true;
    let a = untitled(&mut h, "https://a.test");
    let b = untitled(&mut h, "https://b.test");
    let c = untitled(&mut h, "https://c.test");
    let root = h.app.c.root.clone().unwrap();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = asked.clone();
    let answers = std::sync::Mutex::new(std::collections::VecDeque::from([
        Some(root.join("third")),
        Some(root.join("first")),
        None,
    ]));
    crate::picker::fake_save_files(&h.ctx, move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("an unexpected dialog")
    });
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![saved_tab, a, b, c]);
    h.wait_for("Transient Requests (3)");
    assert!(fs::read_to_string(&request)?.contains("edited=1"));
    // D35: the saved one stays open until the list is done.
    assert!(h.app.c.tabs.iter().any(|t| t.id == saved_tab && !t.dirty));
    let saves = |h: &Harness| -> Vec<Rect> {
        h.painted
            .iter()
            .filter(|(t, _)| t == "Save")
            .map(|(_, r)| *r)
            .collect()
    };
    let rows = saves(&h);
    assert_eq!(rows.len(), 3);
    h.click_at(rows[2].center());
    h.until("the third saved", |h| {
        h.app.untitled.is_none() && root.join("third.bru").is_file()
    });
    h.wait_for("Transient Requests (2)");
    let rows = saves(&h);
    h.click_at(rows[0].center());
    h.until("the first saved", |_| root.join("first.bru").is_file());
    // One left: its own dialog, not the list; it is cancelled.
    h.until("the last dialog", |h| {
        asked.load(std::sync::atomic::Ordering::SeqCst) == 3
            && h.app.untitled.is_none()
            && h.app.overlay.transient_summary.is_none()
    });
    for id in [a, c] {
        let tab = h
            .app
            .c
            .tabs
            .iter()
            .find(|t| t.id == id)
            .expect("stays open");
        assert!(!tab.dirty && tab.file.is_some());
    }
    let left = h.app.c.tabs.iter().find(|t| t.id == b).expect("stays open");
    assert!(left.dirty && left.file.is_none());
    assert!(h.app.c.tabs.iter().any(|t| t.id == saved_tab));
    Ok(())
}

/// D35 still holds for a single untitled tab: Save asks where, writes it
/// and closes the tab.
#[test]
fn one_untitled_tab_saves_and_closes_as_before() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _request, _) = opened(dir.path(), "/ping")?;
    let a = untitled(&mut h, "https://a.test");
    let root = h.app.c.root.clone().unwrap();
    let to = root.join("only");
    crate::picker::fake_save_files(&h.ctx, move || Some(to.clone()));
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![a]);
    h.frames(1);
    assert!(h.app.overlay.transient_summary.is_none());
    h.until("saved and closed", |h| {
        h.app.untitled.is_none() && !h.app.c.tabs.iter().any(|t| t.id == a)
    });
    assert!(root.join("only.bru").is_file());
    Ok(())
}

/// The error page replaces the app, but a request to close the window
/// must still ask about unsaved edits: the frame that would ask is
/// skipped while the page shows, so the window closes and the edits are
/// lost.
#[test]
fn closing_from_the_error_page_still_asks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].dirty = true;
    h.frames(1);
    h.app.overlay.panic_next_frame = true;
    h.frames(2);
    h.wait_for("Oops! Something went wrong");
    let commands = h.request_close();
    assert!(
        commands.contains(&egui::ViewportCommand::CancelClose),
        "{commands:?}"
    );
    Ok(())
}

/// Return to App after a panic: tabs, their edits and an open global
/// search are as they were.
#[test]
fn the_error_page_returns_to_the_same_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url.push_str("?kept=1");
    h.app.c.tabs[active].dirty = true;
    h.key(Key::K, primary());
    h.frames(2);
    h.type_text("pin");
    h.frames(2);
    let tabs = h.app.c.tabs.len();
    h.app.overlay.panic_next_frame = true;
    h.frames(2);
    h.wait_for("Oops! Something went wrong");
    assert!(!h.shows(super::global_search::PLACEHOLDER));
    h.type_text("xyz");
    h.click("Return to App");
    h.frames(3);
    assert!(h.app.overlay.crash.is_none());
    assert_eq!(h.app.c.tabs.len(), tabs);
    let tab = h
        .app
        .c
        .tabs
        .iter()
        .find(|t| t.path() == Some(request.as_path()))
        .unwrap();
    assert!(tab.dirty && tab.request.url.ends_with("?kept=1"));
    assert_eq!(
        h.app
            .overlay
            .global_search
            .as_ref()
            .map(|s| s.query.as_str()),
        Some("pin")
    );
    Ok(())
}

/// The Menu's View and Help entries in Bruno's order (labels per D49),
/// and F11.
#[test]
fn view_and_help_menus_in_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _request, _) = opened(dir.path(), "/ping")?;
    let glyph = super::smoke_tests::glyph(Icon::Menu);
    h.click(&glyph);
    let view = h.wait_for("View");
    let help = h.wait_for("Help");
    let quit = h.wait_for("Quit");
    let force = h.wait_for("Force Quit");
    assert!(view.top() < help.top() && help.top() < quit.top() && quit.top() < force.top());
    h.hover(view.center());
    h.click_at(view.center());
    let labels = [
        "Toggle Developer Tools",
        "Actual Size",
        "Zoom In",
        "Zoom Out",
        "Toggle Full Screen",
    ];
    let tops: Vec<f32> = labels.iter().map(|l| h.wait_for(l).top()).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    let commands = h.step_events_commands(vec![egui::Event::Key {
        key: Key::F11,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(
        commands.contains(&egui::ViewportCommand::Fullscreen(true)),
        "{commands:?}"
    );
    Ok(())
}
