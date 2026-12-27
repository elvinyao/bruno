//! QA for parity batch B6a (the collection runner page), checked against
//! Bruno's RunnerResults, RunConfigurationPanel, TagPicker,
//! IncludeExcludeTags, RunCollectionItem and the electron
//! `renderer:run-collection-folder` handler.

use super::plan::*;
use super::{Plan, Runner};
use crate::{engine::Engine, workspace::Selection, workspace::Tree};
use anyhow::Result;
use bruno_files::{Document, Request};
use eframe::egui::Context;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::runtime::Runtime;

type Seen = Arc<Mutex<Vec<(String, Instant)>>>;

/// `GET /{status}` answers that status with the reason phrase "X";
/// `/hang` never answers.
fn serve(runtime: &Runtime) -> Result<(String, Seen)> {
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

fn runtime() -> Result<Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?)
}

fn write(root: &Path, file: &str, request: Request) -> Result<()> {
    if let Some(parent) = root.join(file).parent() {
        fs::create_dir_all(parent)?;
    }
    Document::create(&root.join(file), request)?;
    Ok(())
}

fn get(root: &Path, file: &str, url: String) -> Result<()> {
    let name = Path::new(file)
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into();
    write(
        root,
        file,
        Request {
            name,
            url,
            ..Default::default()
        },
    )
}

/// A `.bru` request with a sequence number and extra blocks.
fn bru(root: &Path, file: &str, seq: u32, url: &str, extra: &str) -> Result<()> {
    let name = Path::new(file).file_stem().unwrap().to_string_lossy();
    if let Some(parent) = root.join(file).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        root.join(file),
        format!("meta {{\n  name: {name}\n  seq: {seq}\n}}\n\nget {{\n  url: {url}\n}}\n{extra}"),
    )?;
    Ok(())
}

fn grpc(root: &Path, file: &str, seq: u32) -> Result<()> {
    let name = Path::new(file).file_stem().unwrap().to_string_lossy();
    fs::write(
        root.join(file),
        format!("meta {{\n  name: {name}\n  type: grpc\n  seq: {seq}\n}}\n"),
    )?;
    Ok(())
}

fn finish(runner: &mut Runner) -> Result<()> {
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(10));
    while runner.running() {
        anyhow::ensure!(Instant::now() < deadline, "run did not end");
        std::thread::sleep(Duration::from_millis(5));
        runner.poll();
    }
    Ok(())
}

fn statuses(runner: &Runner) -> Vec<(String, Status)> {
    runner.run.as_ref().map_or(vec![], |run| {
        run.entries
            .iter()
            .map(|e| (e.item.name.clone(), e.verdict.status.clone()))
            .collect()
    })
}

fn whole(delay: u64, configured: bool) -> Plan {
    Plan {
        scope: Scope {
            folder: None,
            recursive: true,
        },
        delay,
        configured,
    }
}

fn start(runner: &mut Runner, runtime: &Runtime, plan: Plan) -> Result<()> {
    runner.start(
        &Context::default(),
        runtime,
        &Engine::new()?,
        &Selection::default(),
        plan,
    );
    Ok(())
}

fn item(path: &str, kind: Kind, tags: &[&str]) -> Item {
    let path = PathBuf::from("/c").join(path);
    let folder = Path::new(path.strip_prefix("/c").unwrap())
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    Item {
        name: path.file_stem().unwrap().to_string_lossy().into_owned(),
        path,
        method: "GET".into(),
        kind,
        folder,
        tags: tags.iter().map(|t| t.to_string()).collect(),
    }
}

fn tags(include: &[&str], exclude: &[&str]) -> Tags {
    Tags {
        include: include.iter().map(|t| t.to_string()).collect(),
        exclude: exclude.iter().map(|t| t.to_string()).collect(),
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn stems(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn names(items: &[&Item]) -> Vec<String> {
    items.iter().map(|i| i.name.clone()).collect()
}

/// Every text an egui frame painted.
fn painted(output: &eframe::egui::FullOutput) -> Vec<String> {
    use eframe::egui::Shape;
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => out.push(text.galley.text().to_owned()),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// Draw the Runner tab once; the painted texts.
fn frame(ctx: &Context, runner: &mut Runner, runtime: &Runtime, width: f32) -> Vec<String> {
    use eframe::egui::{CentralPanel, RawInput, Rect};
    let engine = Engine::new().unwrap();
    let selection = Selection::default();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            Default::default(),
            eframe::egui::vec2(width, 800.),
        )),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            runner.show(ui, runtime, &engine, &selection, false);
        });
    });
    painted(&output)
}

// ---------------------------------------------------------------- tags

#[test]
fn tag_filter_is_case_sensitive_and_handles_empty_lists() {
    // isRequestTagsIncluded: exact string match.
    assert!(!tags(&["Smoke"], &[]).admits(&strings(&["smoke"])));
    assert!(tags(&[], &["Smoke"]).admits(&strings(&["smoke"])));
    // A request without tags passes an exclude-only filter and fails an
    // include filter.
    assert!(tags(&[], &["wip"]).admits(&[]));
    assert!(!tags(&["smoke"], &["wip"]).admits(&[]));
    // Exclusion wins over inclusion.
    assert!(!tags(&["a"], &["b"]).admits(&strings(&["a", "b"])));
    assert!(tags(&["a"], &["b"]).admits(&strings(&["a", "c"])));
    // Unicode tags compare exactly.
    assert!(tags(&["日本語"], &[]).admits(&strings(&["日本語"])));
    assert!(!tags(&["über"], &[]).admits(&strings(&["Über"])));
    // `disabled` only applies the tag filter once a list is non-empty.
    let i = item("a.bru", Kind::Http, &[]);
    assert!(!disabled(&i, &Tags::default()));
    assert!(disabled(&i, &tags(&["x"], &[])));
    assert!(!disabled(&i, &tags(&[], &["x"])));
    assert!(disabled(
        &item("w.bru", Kind::WebSocket, &[]),
        &Tags::default()
    ));
    assert!(!disabled(
        &item("g.bru", Kind::Graphql, &[]),
        &Tags::default()
    ));
}

#[test]
fn folder_tags_reach_every_request_below_them() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("a/b/c"))?;
    fs::write(
        root.join("a/folder.bru"),
        "meta {\n  name: a\n  tags: [\n    outer\n  ]\n}\n",
    )?;
    fs::write(
        root.join("a/b/c/folder.bru"),
        "meta {\n  name: c\n  tags: [\n    inner\n  ]\n}\n",
    )?;
    get(root, "a/b/c/deep.bru", "http://x".into())?;
    get(root, "a/b/mid.bru", "http://x".into())?;
    // A sibling whose name starts like the folder inherits nothing.
    get(root, "ab.bru", "http://x".into())?;
    let tree = Tree::scan(root)?;
    let items = catalog(&tree, root);
    let find = |name: &str| items.iter().find(|i| i.name == name).unwrap();
    let mut deep = find("deep").tags.clone();
    deep.sort();
    assert_eq!(deep, ["inner", "outer"]);
    assert_eq!(find("mid").tags, ["outer"]);
    assert!(find("ab").tags.is_empty());
    assert_eq!(&*tree.all_tags(), ["inner", "outer"]);
    // Excluding a folder tag removes everything under it.
    let t = tags(&[], &["outer"]);
    let scope = Scope {
        folder: None,
        recursive: true,
    };
    assert_eq!(names(&queue(&items, &scope, &t, None)), ["ab"]);
    Ok(())
}

#[test]
fn tag_picker_checks_match_the_js_regex() {
    let ok = |t: &str| check_tag(t, &[]).is_ok();
    // TAG_NAME_REGEX = /^[\p{L}\p{N}_-](?:[\p{L}\p{N}_\s-]*[\p{L}\p{N}_-])?$/u
    for valid in [
        "a",
        "_",
        "-",
        "smoke",
        "smoke test",
        "a\tb",
        "a  b",
        "über-tag",
        "日本語",
        "テスト_1",
        "١٢٣",
        "Ⅻ",
        "v2",
        "  padded  ",
    ] {
        assert!(ok(valid), "{valid:?} should be valid");
    }
    for invalid in ["", "   ", "a!", "a.b", "a/b", "🚀", "tag🚀", "#x", "a,b"] {
        assert!(!ok(invalid), "{invalid:?} should be invalid");
    }
    // The duplicate check runs on the trimmed text, against this side only.
    assert_eq!(
        check_tag(" smoke ", &strings(&["smoke"])).unwrap_err(),
        "Tag \"smoke\" already exists"
    );
    // The character check comes before the duplicate check.
    assert_eq!(
        check_tag("a!", &strings(&["a!"])).unwrap_err(),
        "Tags must only contain letters, numbers, spaces, \"-\", \"_\""
    );
}

#[test]
fn tag_picker_whitespace_matches_js_regex_exactly() {
    // JS `\s` holds U+FEFF but not U+0085; String.prototype.trim likewise.
    assert!(check_tag("a\u{FEFF}b", &[]).is_ok());
    assert!(check_tag("a\u{0085}", &[]).is_err());
}

#[test]
fn include_exclude_validation_order_and_sorting() {
    let available = strings(&["beta", "alpha", "gamma", "Δ"]);
    let mut t = Tags::default();
    // Unknown, then include, then exclude, as handleValidation.
    assert_eq!(t.validate("ALPHA", &available), Err("Tag does not exist"));
    assert!(t.add("gamma", Side::Exclude, &available));
    assert!(t.add("beta", Side::Include, &available));
    assert!(t.add("alpha", Side::Include, &available));
    assert!(t.add("Δ", Side::Include, &available));
    // `[...list, tag].sort()`: UTF-16 code unit order.
    assert_eq!(t.include, ["alpha", "beta", "Δ"]);
    assert_eq!(
        t.validate("gamma", &available),
        Err("Tag is already in the exclude list")
    );
    assert_eq!(
        t.validate(" beta ", &available),
        Err("Tag is already in the include list")
    );
    // Adding nothing or an unknown tag changes nothing.
    assert!(!t.add("  ", Side::Include, &available));
    assert!(!t.add("nope", Side::Exclude, &available));
    assert_eq!(t.exclude, ["gamma"]);
    // Removing trims and only touches its side.
    assert!(!t.remove("gamma", Side::Include));
    assert!(t.remove(" gamma ", Side::Exclude));
    assert!(t.exclude.is_empty());
    // Hints keep the available order and drop both lists.
    assert_eq!(t.hints(&available), ["gamma"]);
}

// ------------------------------------------------------------ selection

/// Bruno's drop handler and moveItem, as written in RunConfigurationPanel.
fn js_drop(order: &[usize], dragged: usize, index: usize, below: bool) -> Vec<usize> {
    let mut order = order.to_vec();
    if order[index] == dragged {
        return order;
    }
    let drag_index = order.iter().position(|&x| x == dragged).unwrap();
    let mut target = index + usize::from(below);
    if drag_index < target {
        target -= 1;
    }
    if drag_index == target {
        return order;
    }
    let x = order.remove(drag_index);
    order.insert(target, x);
    order
}

#[test]
fn drop_matches_bruno_for_every_position() {
    let n = 5;
    let items: Vec<Item> = (0..n)
        .map(|i| item(&format!("{i}.bru"), Kind::Http, &[]))
        .collect();
    let none = Tags::default();
    for dragged in 0..n {
        for index in 0..n {
            for below in [false, true] {
                let mut config = Config::default();
                config.sync(&items, &none);
                // Deselect one so the selection order is checked too.
                config.toggle(&items[(dragged + 2) % n], &none);
                config.drop_at(&items[dragged].path, index, below);
                let expected = js_drop(&(0..n).collect::<Vec<_>>(), dragged, index, below);
                let got: Vec<usize> = stems(&config.order)
                    .iter()
                    .map(|s| s.parse().unwrap())
                    .collect();
                assert_eq!(got, expected, "drag {dragged} to {index} below {below}");
                let selected: Vec<usize> = stems(&config.selected)
                    .iter()
                    .map(|s| s.parse().unwrap())
                    .collect();
                let want: Vec<usize> = expected
                    .iter()
                    .copied()
                    .filter(|&x| x != (dragged + 2) % n)
                    .collect();
                assert_eq!(selected, want);
            }
        }
    }
    // Out-of-range targets and unknown paths are ignored.
    let mut config = Config::default();
    config.sync(&items, &none);
    config.drop_at(&items[0].path, 99, false);
    config.drop_at(Path::new("/elsewhere.bru"), 1, false);
    assert_eq!(stems(&config.order), ["0", "1", "2", "3", "4"]);
}

#[test]
fn select_all_label_and_counts_with_nothing_runnable() {
    // Only WebSocket and gRPC: "0 of 0 selected" and "Deselect All", as
    // `selectedItems.length === enabledCount` holds for 0 === 0.
    let items = vec![
        item("w.bru", Kind::WebSocket, &[]),
        item("g.bru", Kind::Grpc, &[]),
    ];
    let none = Tags::default();
    let mut config = Config::default();
    config.sync(&items, &none);
    assert_eq!(config.enabled_count(&items, &none), 0);
    assert!(config.selected.is_empty());
    assert!(config.all_selected(&items, &none));
    config.select_all(&items, &none);
    assert!(config.selected.is_empty());
    for i in &items {
        config.toggle(i, &none);
    }
    assert!(config.selected.is_empty());
    // An empty collection.
    let mut empty = Config::default();
    empty.sync(&[], &none);
    assert!(empty.order.is_empty() && empty.selected.is_empty());
}

#[test]
fn select_all_under_a_filter_keeps_pending_reselects() {
    let items = vec![
        item("a.bru", Kind::Http, &["smoke"]),
        item("b.bru", Kind::Http, &[]),
        item("c.bru", Kind::Http, &["smoke"]),
    ];
    let none = Tags::default();
    let smoke = tags(&["smoke"], &[]);
    let mut config = Config::default();
    config.sync(&items, &none);
    // Filter b out, deselect a, then Select All: a and c.
    config.tags_changed(&items, &smoke);
    config.toggle(&items[0], &smoke);
    assert_eq!(stems(&config.selected), ["c"]);
    config.select_all(&items, &smoke);
    assert_eq!(stems(&config.selected), ["a", "c"]);
    // Clearing the filter brings b back, in order.
    config.tags_changed(&items, &none);
    assert_eq!(stems(&config.selected), ["a", "b", "c"]);
    // Reset clears the pending list too (handleReset).
    config.tags_changed(&items, &smoke);
    config.reset(&items, &smoke);
    assert_eq!(stems(&config.selected), ["a", "c"]);
    config.tags_changed(&items, &none);
    assert_eq!(stems(&config.selected), ["a", "c"]);
    // A request deselected by hand before a filter stays deselected after.
    let mut config = Config::default();
    config.sync(&items, &none);
    config.toggle(&items[1], &none);
    config.tags_changed(&items, &smoke);
    config.tags_changed(&items, &none);
    assert_eq!(stems(&config.selected), ["a", "c"]);
}

#[test]
fn selection_follows_a_reordered_list_and_a_rescan() {
    let items = vec![
        item("a.bru", Kind::Http, &[]),
        item("b.bru", Kind::Http, &[]),
        item("c.bru", Kind::Http, &[]),
    ];
    let none = Tags::default();
    let mut config = Config::default();
    config.sync(&items, &none);
    config.drop_at(&items[2].path, 0, false);
    config.toggle(&items[1], &none);
    config.toggle(&items[1], &none);
    // Re-selecting puts b back in list order, not at the end.
    assert_eq!(stems(&config.selected), ["c", "a", "b"]);
    // A rescan with the same items keeps order and selection.
    config.sync(&items, &none);
    assert_eq!(stems(&config.order), ["c", "a", "b"]);
    assert_eq!(stems(&config.selected), ["c", "a", "b"]);
    // A renamed request (new path) drops from the selection.
    let mut renamed = items.clone();
    renamed[0] = item("a2.bru", Kind::Http, &[]);
    config.sync(&renamed, &none);
    assert_eq!(stems(&config.order), ["c", "b", "a2"]);
    assert_eq!(stems(&config.selected), ["c", "b"]);
}

#[test]
fn untouched_configuration_selects_new_requests_like_js() {
    // RunConfigurationPanel re-selects every enabled request on each
    // collection change while `runnerConfiguration` is still null, i.e.
    // before any toggle, drag, Select All, Reset or run.
    let items = vec![item("a.bru", Kind::Http, &[])];
    let none = Tags::default();
    let mut config = Config::default();
    config.sync(&items, &none);
    let mut more = items.clone();
    more.push(item("b.bru", Kind::Http, &[]));
    config.sync(&more, &none);
    assert_eq!(stems(&config.selected), ["a", "b"]);
}

// ---------------------------------------------------------------- queue

#[test]
fn queue_scopes_use_whole_path_components() {
    let items = vec![
        item("f/one.bru", Kind::Http, &[]),
        item("f/sub/two.bru", Kind::Http, &[]),
        item("foo/three.bru", Kind::Http, &[]),
        item("f.bru", Kind::Http, &[]),
    ];
    let none = Tags::default();
    let scope = |recursive| Scope {
        folder: Some(PathBuf::from("/c/f")),
        recursive,
    };
    assert_eq!(
        names(&queue(&items, &scope(true), &none, None)),
        ["one", "two"]
    );
    assert_eq!(names(&queue(&items, &scope(false), &none, None)), ["one"]);
    // A selection naming requests outside the scope runs only the scope's
    // selected ones, in selected order.
    let selected = vec![
        items[2].path.clone(),
        items[1].path.clone(),
        items[0].path.clone(),
    ];
    assert_eq!(
        names(&queue(&items, &scope(true), &none, Some(&selected))),
        ["two", "one"]
    );
    // A selection the tags filter out entirely runs nothing.
    let t = tags(&["none"], &[]);
    assert!(queue(&items, &scope(true), &t, Some(&selected)).is_empty());
    // An empty folder scope.
    let empty = Scope {
        folder: Some(PathBuf::from("/c/missing")),
        recursive: true,
    };
    assert!(queue(&items, &empty, &none, None).is_empty());
    assert_eq!(runnable_count(&items, &empty, &none), 0);
}

#[test]
fn recursive_catalog_order_matches_sort_folder() -> Result<()> {
    // sortFolder: subfolders first (by sequence, then name), then the
    // folder's requests by seq; flattenRequests uses the same order.
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("zeta"))?;
    fs::create_dir_all(root.join("alpha"))?;
    bru(root, "top2.bru", 2, "http://x", "")?;
    bru(root, "top1.bru", 1, "http://x", "")?;
    bru(root, "zeta/z1.bru", 1, "http://x", "")?;
    bru(root, "alpha/a2.bru", 2, "http://x", "")?;
    bru(root, "alpha/a1.bru", 1, "http://x", "")?;
    let tree = Tree::scan(root)?;
    let items = catalog(&tree, root);
    let all: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(all, ["a1", "a2", "z1", "top1", "top2"]);
    let mut config = Config::default();
    config.sync(&items, &Tags::default());
    assert_eq!(stems(&config.selected), ["a1", "a2", "z1", "top1", "top2"]);
    Ok(())
}

// ------------------------------------------------------------ results

fn verdict(status: Status, tests_failed: bool) -> Verdict {
    Verdict {
        status,
        tests_failed,
    }
}

#[test]
fn result_buckets_match_all_tests_passed_and_any_test_failed() {
    let completed_ok = verdict(Status::Completed, false);
    let completed_failing = verdict(Status::Completed, true);
    let error = verdict(Status::Error("boom".into()), false);
    let skipped = verdict(Status::Skipped("gRPC request skipped".into()), false);
    let running = verdict(Status::Running, false);
    // allTestsPassed / anyTestFailed / status === 'skipped'.
    assert!(completed_ok.passed() && !completed_ok.failed() && !completed_ok.skipped());
    assert!(!completed_failing.passed() && completed_failing.failed());
    assert!(!error.passed() && error.failed() && !error.skipped());
    assert!(!skipped.passed() && !skipped.failed() && skipped.skipped());
    // 'running' skips the test statuses: neither passed nor failed.
    assert!(!running.passed() && !running.failed() && !running.skipped());
    let all = [completed_ok, completed_failing, error, skipped, running];
    let counts: Vec<usize> = Filter::ALL.iter().map(|f| f.count(&all)).collect();
    assert_eq!(counts, [5, 1, 2, 1]);
    // Test rows under an item: Passed shows passing rows, Failed failing
    // rows, All and Skipped every row.
    assert!(Filter::Passed.shows_test(true) && !Filter::Passed.shows_test(false));
    assert!(!Filter::Failed.shows_test(true) && Filter::Failed.shows_test(false));
    assert!(Filter::All.shows_test(false) && Filter::Skipped.shows_test(false));
    assert_eq!(
        Filter::ALL.map(Filter::label),
        ["All", "Passed", "Failed", "Skipped"]
    );
}

#[test]
#[ignore = "D11: a queued request is not counted as Passed (JS counts it)"]
fn queued_request_counts_as_passed_like_js() {
    // RunnerResults only skips the test statuses for error, skipped and
    // running items, so a 'queued' item has every status 'pass' and
    // allTestsPassed is true: it shows a check mark and counts as Passed.
    let queued = verdict(Status::Queued, false);
    assert!(queued.passed());
    assert_eq!(Filter::Passed.count([&queued]), 1);
}

#[test]
fn matched_tags_and_display_names() {
    let t = tags(&["b", "a"], &["c"]);
    // `item.tags` sorted, then the included ones.
    assert_eq!(t.matched(&strings(&["z", "b", "c", "a"])), ["a", "b"]);
    assert!(tags(&[], &["c"]).matched(&strings(&["c"])).is_empty());
    assert_eq!(
        item("x/y/req.bru", Kind::Http, &[]).display_name(),
        "x/y/req"
    );
    assert_eq!(item("req.bru", Kind::Http, &[]).display_name(), "req");
    let mut i = item("a.bru", Kind::Http, &[]);
    for (method, badge) in [
        ("DELETE", "DEL"),
        ("OPTIONS", "OPT"),
        ("CONNECT", "CON"),
        ("TRACE", "TRACE"),
        ("HEAD", "HEAD"),
        ("get", "GET"),
        ("", ""),
    ] {
        i.method = method.into();
        assert_eq!(i.badge(), badge, "{method}");
    }
}

#[test]
fn delay_reads_like_number_of_the_typed_text() {
    // `Number(delay)` then `delay > 0`.
    for (text, ms) in [
        ("", 0),
        ("0", 0),
        ("5", 5),
        (" 7 ", 7),
        ("250.9", 250),
        ("1e3", 1000),
        ("-5", 0),
        ("abc", 0),
        ("1.2.3", 0),
        (".", 0),
        ("5.", 5),
        (".5", 0),
        ("NaN", 0),
        ("inf", 0),
    ] {
        assert_eq!(delay_ms(text), ms, "{text:?}");
    }
}

// ------------------------------------------------------------- engine

#[test]
fn skipped_grpc_requests_take_no_delay() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    // grpc first: the first sent request is still "first" (no delay).
    grpc(root, "g1.bru", 1)?;
    get(root, "a.bru", format!("{base}/200/a"))?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let started = Instant::now();
    start(&mut runner, &runtime, whole(400, false))?;
    finish(&mut runner)?;
    let ended = started.elapsed();
    let times: Vec<Instant> = seen.lock().unwrap().iter().map(|(_, t)| *t).collect();
    assert_eq!(times.len(), 1);
    assert!(
        times[0] - started
            < crate::test_time::scaled_below(
                Duration::from_millis(300),
                Duration::from_millis(400)
            ),
        "no delay"
    );
    // ... and no delay after the last request.
    assert!(
        ended
            < crate::test_time::scaled_below(
                Duration::from_millis(350),
                Duration::from_millis(400)
            ),
        "ended after {ended:?}"
    );
    let names: Vec<String> = statuses(&runner).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), 2);
    Ok(())
}

#[test]
fn delay_is_waited_once_between_requests_around_a_skipped_one() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    bru(root, "a.bru", 1, &format!("{base}/200/a"), "")?;
    grpc(root, "g.bru", 2)?;
    bru(root, "b.bru", 3, &format!("{base}/200/b"), "")?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    start(&mut runner, &runtime, whole(300, false))?;
    finish(&mut runner)?;
    let result = statuses(&runner);
    let order: Vec<&str> = result.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(order, ["a", "g", "b"]);
    assert_eq!(result[1].1, Status::Skipped("gRPC request skipped".into()));
    let times: Vec<Instant> = seen.lock().unwrap().iter().map(|(_, t)| *t).collect();
    assert_eq!(times.len(), 2);
    let gap = times[1] - times[0];
    assert!(gap >= Duration::from_millis(295), "gap {gap:?}");
    assert!(
        gap < crate::test_time::scaled_below(
            Duration::from_millis(580),
            Duration::from_millis(600)
        ),
        "delay waited twice: {gap:?}"
    );
    Ok(())
}

#[test]
fn cancel_right_away_and_after_the_end() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    get(root, "a.bru", format!("{base}/hang/a"))?;
    get(root, "b.bru", format!("{base}/200/b"))?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    // Cancel before anything was polled: the run ends at once and nothing
    // is left running or queued.
    start(&mut runner, &runtime, whole(0, true))?;
    runner.cancel();
    assert!(!runner.running());
    for (_, status) in statuses(&runner) {
        assert!(
            !matches!(status, Status::Queued | Status::Running),
            "{status:?}"
        );
    }
    std::thread::sleep(Duration::from_millis(200));
    runner.poll();
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|(l, _)| !l.contains("/200/b")));

    // Cancelling a finished run changes nothing.
    fs::remove_file(root.join("a.bru"))?;
    runner.refresh(&Tree::scan(root)?);
    start(&mut runner, &runtime, whole(0, true))?;
    finish(&mut runner)?;
    let before = statuses(&runner);
    assert_eq!(before, [("b".to_string(), Status::Completed)]);
    runner.cancel();
    assert_eq!(statuses(&runner), before);
    Ok(())
}

/// Requests whose tests, post-response or pre-request script throw, and a
/// plain one after them.
fn throwing_scripts(root: &Path, base: &str) -> Result<()> {
    let url = |name: &str| format!("{base}/200/{name}");
    let script = |block: &str, body: &str| format!("\n{block} {{\n  {body}\n}}\n");
    bru(
        root,
        "t.bru",
        1,
        &url("t"),
        &script("tests", "throw new Error('boom in tests');"),
    )?;
    bru(
        root,
        "p.bru",
        2,
        &url("p"),
        &script("script:post-response", "throw new Error('boom in post');"),
    )?;
    bru(
        root,
        "q.bru",
        3,
        &url("q"),
        &script("script:pre-request", "throw new Error('boom in pre');"),
    )?;
    bru(root, "ok.bru", 4, &url("ok"), "")?;
    Ok(())
}

#[test]
fn a_pre_request_script_error_fails_the_request_and_the_run_goes_on() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    throwing_scripts(root, &base)?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    start(&mut runner, &runtime, whole(0, true))?;
    finish(&mut runner)?;
    let run = runner.run.as_ref().unwrap();
    let by = |name: &str| run.entries.iter().find(|e| e.item.name == name).unwrap();
    let q = by("q");
    assert!(
        matches!(&q.verdict.status, Status::Error(e) if e.contains("boom in pre")),
        "{:?}",
        q.verdict
    );
    assert!(q.verdict.failed() && q.reply.is_none());
    assert!(by("ok").verdict.passed());
    let lines: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect();
    assert!(lines.iter().any(|l| l.contains("/200/ok")));
    assert!(!lines.iter().any(|l| l.contains("/200/q")), "{lines:?}");
    Ok(())
}

#[test]
fn script_errors_after_the_response_count_as_failed_like_bruno() -> Result<()> {
    // appendScriptErrorResult adds a failing "Test Script Error" /
    // "Post-Response Script Error" row, so anyTestFailed holds and the row
    // shows under the item.
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    throwing_scripts(root, &base)?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    start(&mut runner, &runtime, whole(0, true))?;
    finish(&mut runner)?;
    let run = runner.run.as_ref().unwrap();
    let by = |name: &str| run.entries.iter().find(|e| e.item.name == name).unwrap();
    assert!(by("t").verdict.failed(), "{:?}", by("t").verdict);
    assert!(by("p").verdict.failed(), "{:?}", by("p").verdict);
    assert!(!by("t").verdict.passed() && !by("p").verdict.passed());
    Ok(())
}

#[test]
fn a_configured_run_sends_only_the_selection_in_its_order() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for name in ["a", "b", "c", "d"] {
        get(root, &format!("{name}.bru"), format!("{base}/200/{name}"))?;
    }
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let path = |n: &str| root.join(format!("{n}.bru"));
    let items = runner.items.clone();
    let find = |n: &str| items.iter().find(|i| i.path == path(n)).unwrap().clone();
    runner.config.toggle(&find("b"), &runner.tags.clone());
    runner.config.drop_at(&path("d"), 0, false);
    assert_eq!(stems(&runner.config.selected), ["d", "a", "c"]);
    start(&mut runner, &runtime, whole(0, true))?;
    finish(&mut runner)?;
    let lines: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect();
    assert_eq!(
        lines,
        [
            "GET /200/d HTTP/1.1",
            "GET /200/a HTTP/1.1",
            "GET /200/c HTTP/1.1"
        ]
    );
    // Run Again repeats the configured run with the delay it had.
    seen.lock().unwrap().clear();
    runner.run_again(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
    );
    assert_eq!(runner.run.as_ref().unwrap().plan.delay, 0);
    finish(&mut runner)?;
    assert_eq!(seen.lock().unwrap().len(), 3);
    Ok(())
}

#[test]
#[ignore = "D11: Run Again replays the last scope and delay (JS: recursive, Runner tab delay)"]
fn run_again_of_a_folder_run_is_recursive_like_js() -> Result<()> {
    // runAgain: runCollectionFolder(uid, runnerInfo.folderUid, true,
    // Number(savedDelay), tags, savedSelectedItems).
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    get(root, "f/one.bru", format!("{base}/200/one"))?;
    get(root, "f/sub/two.bru", format!("{base}/200/two"))?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let plan = Plan {
        scope: Scope {
            folder: Some(root.join("f")),
            recursive: false,
        },
        delay: 0,
        configured: false,
    };
    start(&mut runner, &runtime, plan)?;
    finish(&mut runner)?;
    assert_eq!(seen.lock().unwrap().len(), 1);
    seen.lock().unwrap().clear();
    runner.run_again(
        &Context::default(),
        &runtime,
        &Engine::new()?,
        &Selection::default(),
    );
    finish(&mut runner)?;
    assert_eq!(seen.lock().unwrap().len(), 2);
    Ok(())
}

// ----------------------------------------------------------------- page

#[test]
fn page_texts_follow_the_configuration() -> Result<()> {
    let runtime = runtime()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    get(root, "a.bru", "http://127.0.0.1:1/a".into())?;
    grpc(root, "g.bru", 9)?;
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let texts = frame(&ctx, &mut runner, &runtime, 1200.);
    let has = |texts: &[String], s: &str| texts.iter().any(|t| t == s);
    assert!(has(&texts, "1 of 1 selected"), "{texts:?}");
    assert!(has(&texts, "Deselect All"));
    assert!(has(&texts, "Run 1 Request"));
    assert!(has(&texts, "2"), "request count includes gRPC");
    let a = runner.items[0].clone();
    runner.config.toggle(&a, &Tags::default());
    let texts = frame(&ctx, &mut runner, &runtime, 1200.);
    assert!(has(&texts, "0 of 1 selected"));
    assert!(has(&texts, "Select All"));
    assert!(has(&texts, "Run 0 Requests"));

    // An empty collection.
    let empty = tempfile::tempdir()?;
    let mut runner = Runner::new(empty.path(), &Tree::scan(empty.path())?);
    let texts = frame(&ctx, &mut runner, &runtime, 1200.);
    assert!(has(&texts, "0 of 0 selected"));
    assert!(has(&texts, "No requests found in this collection"));
    assert!(has(&texts, " requests in this collection."));
    Ok(())
}

#[test]
fn status_link_reads_code_dash_text() -> Result<()> {
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    get(root, "a.bru", format!("{base}/404/a"))?;
    get(root, "b.bru", "http://127.0.0.1:1/refused".into())?;
    grpc(root, "g.bru", 9)?;
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    start(&mut runner, &runtime, whole(0, false))?;
    finish(&mut runner)?;
    let texts = frame(&ctx, &mut runner, &runtime, 1400.);
    let has = |s: &str| texts.iter().any(|t| t.trim() == s);
    assert!(has("404 - Not Found") || has("404 - X"), "{texts:?}");
    assert!(has("(request failed)"));
    assert!(has("skipped - gRPC request skipped"));
    Ok(())
}

#[test]
fn status_link_uses_the_servers_status_text() -> Result<()> {
    // `{responseReceived.status} - {responseReceived.statusText}`, where
    // statusText is the server's reason phrase (here "X").
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    get(root, "a.bru", format!("{base}/200/a"))?;
    get(root, "b.bru", format!("{base}/299/b"))?;
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    start(&mut runner, &runtime, whole(0, false))?;
    finish(&mut runner)?;
    let texts = frame(&ctx, &mut runner, &runtime, 1400.);
    let has = |s: &str| texts.iter().any(|t| t.trim() == s);
    assert!(has("200 - X"), "{texts:?}");
    assert!(has("299 - X"), "{texts:?}");
    Ok(())
}

// ----------------------------------------------------------- big sizes

fn big_catalog(n: usize) -> Vec<Item> {
    (0..n)
        .map(|i| {
            let tag = if i % 3 == 0 { "smoke" } else { "slow" };
            item(
                &format!("f{}/r{i}.bru", i % 50),
                Kind::Http,
                &[tag, "unicode-タグ"],
            )
        })
        .collect()
}

/// Linear work on 5,000 requests takes a few milliseconds; quadratic paths
/// take seconds. The budgets leave room for a loaded machine running the
/// tests in parallel.
fn budget(debug_ms: u64, release_ms: u64) -> Duration {
    crate::test_time::scaled(Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    }))
}

#[test]
fn five_thousand_requests_plan_quickly() {
    let items = big_catalog(5_000);
    let none = Tags::default();
    let smoke = tags(&["smoke"], &["unicode-タグ-x"]);
    let budget = budget(750, 150);
    let timed = |what: &str, f: &mut dyn FnMut()| {
        let at = Instant::now();
        f();
        let spent = at.elapsed();
        assert!(spent < budget, "{what} took {spent:?}");
    };
    let mut config = Config::default();
    timed("first sync", &mut || config.sync(&items, &none));
    timed("rescan sync", &mut || config.sync(&items, &none));
    timed("tag filter on", &mut || config.tags_changed(&items, &smoke));
    timed("tag filter off", &mut || config.tags_changed(&items, &none));
    timed("Deselect All", &mut || config.select_all(&items, &none));
    timed("Select All", &mut || config.select_all(&items, &none));
    timed("drop", &mut || config.drop_at(&items[4_999].path, 0, false));
    let scope = Scope {
        folder: None,
        recursive: true,
    };
    let mut queued = 0;
    timed("queue", &mut || {
        queued = queue(&items, &scope, &none, Some(&config.selected)).len()
    });
    assert_eq!(queued, 5_000);
}

#[test]
fn five_thousand_requests_toggle_and_drop_quickly() {
    // The paths that are linear already stay so.
    let items = big_catalog(5_000);
    let none = Tags::default();
    let mut config = Config::default();
    config.sync(&items, &none);
    let at = Instant::now();
    config.toggle(&items[10], &none);
    config.toggle(&items[10], &none);
    config.drop_at(&items[4_999].path, 0, false);
    let spent = at.elapsed();
    assert!(
        spent < crate::test_time::scaled(Duration::from_millis(250)),
        "took {spent:?}"
    );
    assert_eq!(config.selected.len(), 5_000);
    assert_eq!(stems(&config.order)[0], "r4999");
    let scope = Scope {
        folder: None,
        recursive: true,
    };
    // Without a selection the queue is a linear filter.
    let at = Instant::now();
    assert_eq!(queue(&items, &scope, &none, None).len(), 5_000);
    assert!(at.elapsed() < crate::test_time::scaled(Duration::from_millis(250)));
}

#[test]
fn five_thousand_requests_draw_a_frame_quickly() {
    // What the configuration page computes every frame before drawing:
    // Config::ordered, then is_selected for each row. Release build: about
    // 1.3 s per frame for 5,000 requests.
    let items = big_catalog(5_000);
    let none = Tags::default();
    let mut config = Config::default();
    config.sync(&items, &none);
    let at = Instant::now();
    let ordered = config.ordered(&items);
    let mut selected = 0;
    for item in &ordered {
        if config.is_selected(&item.path) && !disabled(item, &none) {
            selected += 1;
        }
    }
    let _ = config.all_selected(&items, &none);
    assert_eq!(selected, 5_000);
    let spent = at.elapsed();
    assert!(spent < budget(500, 100), "per-frame work took {spent:?}");
}

#[test]
fn folder_dialog_counts_only_http_and_graphql() {
    let items = vec![
        item("f/a.bru", Kind::Http, &["smoke"]),
        item("f/g.bru", Kind::Graphql, &[]),
        item("f/w.bru", Kind::WebSocket, &["smoke"]),
        item("f/r.bru", Kind::Grpc, &["smoke"]),
        item("f/sub/b.bru", Kind::Http, &["smoke"]),
    ];
    let scope = |recursive| Scope {
        folder: Some(PathBuf::from("/c/f")),
        recursive,
    };
    let none = Tags::default();
    assert_eq!(runnable_count(&items, &scope(false), &none), 2);
    assert_eq!(runnable_count(&items, &scope(true), &none), 3);
    let smoke = tags(&["smoke"], &[]);
    assert_eq!(runnable_count(&items, &scope(false), &smoke), 1);
    assert_eq!(runnable_count(&items, &scope(true), &smoke), 2);
    // The run itself still lists WebSocket and gRPC (as skipped).
    assert_eq!(queue(&items, &scope(false), &smoke, None).len(), 3);
}

#[test]
fn reset_keeps_the_result_filter_like_js() -> Result<()> {
    // resetRunner clears the run, tags, configuration and delay, but
    // `activeFilter` is component state it does not touch.
    let dir = tempfile::tempdir()?;
    let mut runner = Runner::new(dir.path(), &Tree::scan(dir.path())?);
    runner.filter = Filter::Failed;
    runner.reset();
    assert_eq!(runner.filter, Filter::Failed);
    Ok(())
}
