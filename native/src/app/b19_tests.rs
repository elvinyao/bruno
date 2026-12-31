//! B19 (sidebar): collapse by drag and its preferences, search count and
//! highlight, "+ Add request", preview tabs, Clone Collection, folder
//! Ignore, Run on a WebSocket request, multi-selection and its bulk menu,
//! drag and drop of requests and folders, and the item menus' order.
use super::smoke_tests::{find_in, in_sidebar, primary, Harness};
use super::*;
use crate::fsops::{self, Drop};
use egui::{Event, PointerButton};
use std::fs;

fn request(name: &str, seq: usize) -> String {
    format!(
        "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: http://example.test/{name}\n  body: none\n  auth: none\n}}\n"
    )
}

fn folder_file(name: &str, seq: usize) -> String {
    format!("meta {{\n  name: {name}\n  seq: {seq}\n}}\n")
}

/// A BRU collection `api` holding `requests` (name, seq) at its root.
fn collection(dir: &Path, requests: &[(&str, usize)]) -> Result<PathBuf> {
    let root = dir.join("api");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\",\n  \"ignore\": [\"node_modules\", \".git\"]\n}\n",
    )?;
    for (name, seq) in requests {
        fs::write(root.join(format!("{name}.bru")), request(name, *seq))?;
    }
    Ok(bruno_files::paths::canonical(&root)?)
}

/// The harness with `root` opened and its sidebar painted.
fn opened(root: &Path, shown: &str) -> Result<Harness> {
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.to_owned());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.wait_for(shown);
    Ok(h)
}

fn seq_of(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    text.lines()
        .find_map(|l| l.trim().strip_prefix("seq: ").map(str::to_owned))
        .unwrap_or_default()
}

// ---- file operations -----------------------------------------------

#[test]
fn sh063_unique_request_names_follow_generate_unique_request_name() -> Result<()> {
    let dir = tempfile::tempdir()?;
    assert_eq!(
        fsops::unique_request_name(dir.path(), "Untitled"),
        "Untitled"
    );
    fs::write(dir.path().join("Untitled.bru"), "")?;
    assert_eq!(
        fsops::unique_request_name(dir.path(), "Untitled"),
        "Untitled1"
    );
    fs::write(dir.path().join("Untitled7.YML"), "")?;
    fs::write(dir.path().join("Untitled copy.bru"), "")?;
    fs::create_dir(dir.path().join("Untitled9.bru"))?;
    assert_eq!(
        fsops::unique_request_name(dir.path(), "Untitled"),
        "Untitled8"
    );
    Ok(())
}

#[test]
fn sh115_drop_zones_and_drop_rules_match_bruno() {
    // A folder row: upper 30% above, lower 30% below, the rest inside.
    assert_eq!(Drop::at(true, 0., 100., 29.), Drop::Above);
    assert_eq!(Drop::at(true, 0., 100., 50.), Drop::Inside);
    assert_eq!(Drop::at(true, 0., 100., 71.), Drop::Below);
    // A request row: halves.
    assert_eq!(Drop::at(false, 10., 20., 19.), Drop::Above);
    assert_eq!(Drop::at(false, 10., 20., 21.), Drop::Below);
    let root = Path::new("c");
    let folder = root.join("f");
    let child = folder.join("x.bru");
    assert!(fsops::can_drop(&child, &folder, true, Drop::Inside));
    assert!(!fsops::can_drop(&child, &child, false, Drop::Above));
    assert!(!fsops::can_drop(
        &child,
        &root.join("a.bru"),
        false,
        Drop::Inside
    ));
    // Not into itself or anything inside it.
    assert!(!fsops::can_drop(&folder, &child, false, Drop::Above));
    assert!(!fsops::can_drop(
        &folder,
        &folder.join("sub"),
        true,
        Drop::Inside
    ));
    assert_eq!(
        fsops::drop_dir(&child, false, Drop::Below).as_deref(),
        Some(folder.as_path())
    );
}

#[test]
fn sh115_reorder_writes_only_changed_sequences() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2), ("c", 3)])?;
    let (a, b, c) = (root.join("a.bru"), root.join("b.bru"), root.join("c.bru"));
    // c above a: c 1, a 2, b 3.
    let (moves, result) =
        fsops::drop_items(&root, std::slice::from_ref(&c), &a, false, Drop::Above);
    result?;
    assert!(moves.is_empty(), "a reorder moves no file");
    assert_eq!(
        (seq_of(&c), seq_of(&a), seq_of(&b)),
        ("1".into(), "2".into(), "3".into())
    );
    // Only the seq line changed.
    assert_eq!(fs::read_to_string(&c)?, request("c", 1));
    // b below c: c 1, b 2, a 3.
    let before_c = fs::read_to_string(&c)?;
    fsops::drop_items(&root, std::slice::from_ref(&b), &c, false, Drop::Below).1?;
    assert_eq!(
        (seq_of(&c), seq_of(&b), seq_of(&a)),
        ("1".into(), "2".into(), "3".into())
    );
    assert_eq!(
        fs::read_to_string(&c)?,
        before_c,
        "an unchanged item is not written"
    );
    Ok(())
}

#[test]
fn sh116_drop_into_a_folder_moves_numbers_collisions_and_renumbers_the_source() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2), ("c", 3)])?;
    let folder = root.join("f");
    fs::create_dir(&folder)?;
    fs::write(folder.join("folder.bru"), folder_file("f", 4))?;
    fs::write(folder.join("a.bru"), request("other", 1))?;
    let a = root.join("a.bru");
    let bytes = fs::read(&a)?;
    let (moves, result) =
        fsops::drop_items(&root, std::slice::from_ref(&a), &folder, true, Drop::Inside);
    result?;
    let moved = folder.join("a 1.bru");
    assert_eq!(moves, [(a.clone(), moved.clone())]);
    assert!(!a.exists());
    assert_eq!(
        fs::read(&moved)?,
        bytes,
        "an Inside drop keeps the file's bytes"
    );
    // The folder it left is numbered again: b 1, c 2 (f stays a folder).
    assert_eq!(
        (seq_of(&root.join("b.bru")), seq_of(&root.join("c.bru"))),
        ("1".into(), "2".into())
    );
    // Several items below a target keep their order after it.
    let (b, c) = (root.join("b.bru"), root.join("c.bru"));
    let (moves, result) =
        fsops::drop_items(&root, &[b.clone(), c.clone()], &moved, false, Drop::Below);
    result?;
    assert_eq!(moves.len(), 2);
    let (fb, fc, fa) = (
        folder.join("b.bru"),
        folder.join("c.bru"),
        folder.join("a.bru"),
    );
    assert!(fb.is_file() && fc.is_file());
    // In f, "a 1.bru" (named a) and a.bru (named other) shared seq 1 and
    // sort by name: a 1, then b and c right after it, then other.
    assert_eq!(
        (seq_of(&moved), seq_of(&fb), seq_of(&fc), seq_of(&fa)),
        ("1".into(), "2".into(), "3".into(), "4".into())
    );
    // A folder never goes into itself or below itself.
    let sub = folder.join("sub");
    fs::create_dir(&sub)?;
    fs::write(sub.join("folder.bru"), folder_file("sub", 1))?;
    assert!(fsops::move_into(&root, &folder, &sub).is_err());
    let (moves, result) = fsops::drop_items(
        &root,
        std::slice::from_ref(&folder),
        &sub,
        true,
        Drop::Inside,
    );
    assert!(moves.is_empty() && result.is_ok());
    assert!(sub.is_dir());
    Ok(())
}

#[test]
fn sh116_moves_stay_inside_the_collection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1)])?;
    let outside = dir.path().join("outside");
    fs::create_dir(&outside)?;
    assert!(fsops::move_into(&root, &root.join("a.bru"), &outside).is_err());
    assert!(fsops::move_into(&root, &root, &outside).is_err());
    assert!(root.join("a.bru").is_file());
    #[cfg(unix)]
    {
        // A link is never moved, and a linked folder is no target.
        std::os::unix::fs::symlink(&outside, root.join("linked"))?;
        assert!(fsops::move_into(&root, &root.join("a.bru"), &root.join("linked")).is_err());
        std::os::unix::fs::symlink(root.join("a.bru"), root.join("l.bru"))?;
        fs::create_dir(root.join("f"))?;
        assert!(fsops::move_into(&root, &root.join("l.bru"), &root.join("f")).is_err());
        assert!(fs::read_dir(&outside)?.next().is_none());
    }
    Ok(())
}

#[test]
fn sh106_ignore_writes_the_list_and_the_scan_hides_the_folder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1)])?;
    let folder = root.join("old").join("v1");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("x.bru"), request("x", 1))?;
    assert!(crate::workspace::Tree::scan(&root)?
        .rows
        .iter()
        .any(|r| r.path == folder));
    let list = crate::collconfig::ignore_folder(&root, &folder)?;
    assert_eq!(list, ["node_modules", ".git", "old/v1"]);
    // Once only.
    crate::collconfig::ignore_folder(&root, &folder)?;
    let text = fs::read_to_string(root.join("bruno.json"))?;
    assert_eq!(
        text,
        "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\",\n    \"old/v1\"\n  ]\n}\n"
    );
    let tree = crate::workspace::Tree::scan(&root)?;
    assert!(tree.rows.iter().all(|r| !r.path.starts_with(&folder)));
    assert!(folder.join("x.bru").is_file(), "the files stay");
    // `old/v10` is not under `old/v1`.
    assert!(!crate::collconfig::is_ignored(&list, "old/v10"));
    assert!(crate::collconfig::is_ignored(&list, "old/v1/deeper"));
    // OpenCollection: extensions.bruno.ignore, other bytes kept.
    let yml = dir.path().join("yml");
    fs::create_dir(&yml)?;
    let source = "opencollection: 1.0.0\n\ninfo:\n  name: Y # kept\nextensions:\n  bruno:\n    ignore:\n      - node_modules\n";
    fs::write(yml.join("opencollection.yml"), source)?;
    fs::create_dir(yml.join("legacy"))?;
    crate::collconfig::ignore_folder(&yml, &yml.join("legacy"))?;
    let text = fs::read_to_string(yml.join("opencollection.yml"))?;
    assert!(text.contains("name: Y # kept"), "{text}");
    assert!(text.contains("- node_modules\n      - legacy"), "{text}");
    Ok(())
}

#[test]
fn sh136_clone_collection_copies_request_files_and_names_the_copy() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1)])?;
    fs::create_dir_all(root.join("f"))?;
    fs::write(root.join("f").join("folder.bru"), folder_file("f", 2))?;
    fs::write(root.join("f").join("b.bru"), request("b", 1))?;
    fs::create_dir_all(root.join("environments"))?;
    fs::write(
        root.join("environments").join("Local.bru"),
        "vars {\n  x: 1\n}\n",
    )?;
    fs::write(root.join(".env"), "SECRET=1\n")?;
    fs::write(root.join("notes.txt"), "n")?;
    let location = dir.path().join("copies");
    fs::create_dir(&location)?;
    let copy = crate::collnew::clone("api copy", "api copy", &location, &root)?;
    assert_eq!(copy, location.join("api copy"));
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(copy.join("bruno.json"))?)?;
    assert_eq!(config["name"], "api copy");
    assert_eq!(config["ignore"][1], ".git");
    for file in ["a.bru", "f/folder.bru", "f/b.bru", "environments/Local.bru"] {
        assert_eq!(
            fs::read(copy.join(file))?,
            fs::read(root.join(file))?,
            "{file}"
        );
    }
    // Bruno copies only the collection's request-format files.
    assert!(!copy.join(".env").exists() && !copy.join("notes.txt").exists());
    // A taken folder name is numbered.
    let again = crate::collnew::clone("api copy", "api copy", &location, &root)?;
    assert_eq!(again, location.join("api copy 1"));
    // Bruno's form checks.
    assert_eq!(
        crate::collnew::clone_errors("", "x", ""),
        [
            ("name", "collection name is required".to_owned()),
            ("location", "location is required".to_owned())
        ]
    );
    assert_eq!(
        crate::collnew::clone_errors("n", "", "/l")[0],
        ("folder", "folder name is required".to_owned())
    );
    // OpenCollection: the name changes in place.
    let yml = dir.path().join("y");
    fs::create_dir(&yml)?;
    fs::write(
        yml.join("opencollection.yml"),
        "opencollection: 1.0.0\n# note\ninfo:\n  name: Y\n",
    )?;
    fs::write(yml.join("r.yml"), "info:\n  name: r\n")?;
    let copy = crate::collnew::clone("Y copy", "Y copy", &location, &yml)?;
    // Only the name changes (written quoted, D36); the rest stays.
    assert_eq!(
        fs::read_to_string(copy.join("opencollection.yml"))?,
        "opencollection: 1.0.0\n# note\ninfo:\n  name: \"Y copy\"\n"
    );
    assert!(copy.join("r.yml").is_file());
    Ok(())
}

#[test]
fn sh059_search_matches_are_marked_case_insensitively() {
    let job = crate::sidebar::highlight_job(
        "Get User users",
        " user ",
        FontId::proportional(13.),
        Color32::WHITE,
    );
    let marked: Vec<&str> = job
        .sections
        .iter()
        .filter(|s| s.format.background != Color32::TRANSPARENT)
        .map(|s| &job.text[s.byte_range.clone()])
        .collect();
    assert_eq!(marked, ["User", "user"]);
    assert_eq!(job.text, "Get User users");
    let plain =
        crate::sidebar::highlight_job("Ünïcode", "", FontId::proportional(13.), Color32::WHITE);
    assert_eq!(plain.sections.len(), 1);
    let unicode =
        crate::sidebar::highlight_job("ÄBC äbc", "äb", FontId::proportional(13.), Color32::WHITE);
    assert_eq!(
        unicode
            .sections
            .iter()
            .filter(|s| s.format.background != Color32::TRANSPARENT)
            .count(),
        2
    );
}

#[test]
fn sh114_delete_wording_follows_delete_collection_items() {
    let entry =
        |name: &str, folder: bool| (PathBuf::new(), PathBuf::from(name), folder, name.to_owned());
    let w = |entries: &[(PathBuf, PathBuf, bool, String)]| sidebar_ops::delete_wording(entries);
    assert_eq!(
        w(&[entry("a", false)]),
        ("Delete Request".into(), "a".into())
    );
    assert_eq!(
        w(&[entry("a", false), entry("b", false)]),
        ("Delete Requests".into(), "2 requests".into())
    );
    assert_eq!(
        w(&[entry("f", true), entry("g", true)]),
        ("Delete Folders".into(), "2 folders".into())
    );
    assert_eq!(
        w(&[entry("f", true), entry("a", false)]),
        ("Delete Items".into(), "1 folder and 1 request".into())
    );
}

// ---- menus ---------------------------------------------------------

fn menu_labels(draw: impl FnOnce(&mut Ui)) -> Vec<String> {
    let ctx = egui::Context::default();
    let mut draw = Some(draw);
    let output = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            if let Some(draw) = draw.take() {
                draw(ui)
            }
        });
    });
    super::b16_qa_tests::texts(&output)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| t.chars().any(char::is_alphabetic) && !t.contains('+') && !t.contains('⌘'))
        .collect()
}

#[test]
fn sh108_item_menus_follow_bruno_order() {
    let row = |method: &str, directory: bool| crate::workspace::Row {
        path: PathBuf::from("x"),
        directory,
        name: "x".into(),
        title: "x".into(),
        method: method.into(),
        depth: 0,
        search: String::new(),
        tags: vec![],
        examples: vec![],
        url: String::new(),
        search_method: String::new(),
    };
    let reveal = fsops::reveal_label();
    let folder = menu_labels(|ui| {
        crate::sidebar::item_menu_for_tests(ui, &row("", true), true);
    });
    assert_eq!(
        folder,
        [
            "New Request",
            "New Folder",
            "Run",
            "Clone",
            "Copy",
            "Paste",
            "Rename",
            reveal,
            "Ignore",
            "Info",
            "Settings",
            "Open in Terminal",
            "Delete"
        ]
    );
    let ws = menu_labels(|ui| {
        crate::sidebar::item_menu_for_tests(ui, &row("WS", false), false);
    });
    assert_eq!(
        ws,
        ["Clone", "Copy", "Rename", "Run", reveal, "Info", "Delete"]
    );
    let http = menu_labels(|ui| {
        crate::sidebar::item_menu_for_tests(ui, &row("GET", false), false);
    });
    assert_eq!(
        http,
        [
            "Clone",
            "Copy",
            "Rename",
            "Generate Code",
            "Create Example",
            reveal,
            "Info",
            "Delete"
        ]
    );
}

// ---- the frame -----------------------------------------------------

#[test]
fn sh041_dragging_the_handle_collapses_reopens_and_persists() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let mut h = opened(&root, "ping")?;
    let y = 420.;
    assert!(!h.app.hide_sidebar);
    // Narrower than the threshold: collapsed, kept in the preferences.
    h.drag(pos2(250., y), pos2(100., y));
    assert!(h.app.hide_sidebar);
    assert!(h.app.prefs.app.sidebar.collapsed);
    assert_eq!(h.app.prefs.app.sidebar.width, 250, "the width stays");
    assert!(find_in(&h, "ping", in_sidebar).is_none());
    // Hovering the collapsed handle: Bruno's tooltip.
    h.ctx.style_mut(|s| {
        s.interaction.tooltip_delay = 0.;
        s.interaction.show_tooltips_only_when_still = false;
    });
    for _ in 0..4 {
        h.hover(pos2(1., y));
    }
    assert!(
        h.shows("Show sidebar") && h.shows("Drag to resize"),
        "{:?}",
        h.painted_texts()
    );
    // A plain click opens it again.
    h.click_at(pos2(1., y));
    assert!(!h.app.hide_sidebar && !h.app.prefs.app.sidebar.collapsed);
    // Dragged wider: the new width is kept (220–600).
    h.drag(pos2(250., y), pos2(330., y));
    assert_eq!(h.app.prefs.app.sidebar.width, 332);
    h.drag(pos2(332., y), pos2(1000., y));
    assert_eq!(h.app.prefs.app.sidebar.width, 600);
    // Dragged out of a collapsed sidebar: open again at the dragged width.
    h.drag(pos2(600., y), pos2(60., y));
    assert!(h.app.hide_sidebar);
    h.drag(pos2(1., y), pos2(298., y));
    assert!(!h.app.hide_sidebar);
    assert_eq!(h.app.prefs.app.sidebar.width, 300);
    // The title bar button says what it does and is remembered too.
    assert!(h.shows("Hide sidebar") || h.find("Hide sidebar").is_none());
    let saved = serde_json::to_value(&h.app.prefs)?;
    assert_eq!(saved["sidebar"]["width"], 300);
    assert_eq!(saved["sidebar"]["collapsed"], false);
    Ok(())
}

#[test]
fn sh058_search_counts_matches_and_shows_matching_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(
        dir.path(),
        &[("users", 1), ("user detail", 2), ("orders", 3)],
    )?;
    let mut h = opened(&root, "orders")?;
    h.app.shell.set_filter("user");
    h.frames(3);
    assert!(h.shows("2 matches"), "{:?}", h.painted_texts());
    assert!(find_in(&h, "orders", in_sidebar).is_none());
    h.app.shell.set_filter("  ORDERS ");
    h.frames(3);
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    h.app.shell.set_filter("nothing");
    h.frames(3);
    assert!(h.shows("0 matches"));
    Ok(())
}

#[test]
fn sh063_add_request_rows_create_untitled_requests() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[])?;
    let mut h = opened(&root, "+ Add request")?;
    h.click("+ Add request");
    h.click("HTTP");
    let first = root.join("Untitled.bru");
    h.until("the request", |h| {
        first.is_file() && h.app.c.tabs[h.app.c.active].path() == Some(first.as_path())
    });
    assert!(fs::read_to_string(&first)?.contains("name: Untitled"));
    // Bruno's OPEN_REQUEST task opens it as a preview (preview ?? true).
    assert!(h.app.c.tabs[h.app.c.active].preview);
    // The collection is no longer empty: no root row; an empty folder
    // shows its own once opened.
    let folder = root.join("f");
    fs::create_dir(&folder)?;
    fs::write(folder.join("folder.bru"), folder_file("f", 2))?;
    let ctx = h.ctx.clone();
    h.app.rescan(&ctx);
    h.until("the folder", |h| {
        h.app.c.scan.is_none() && h.find("f").is_some()
    });
    // The collection has a request now: no root row; the new, open and
    // empty folder shows its own.
    h.app.c.sidebar.expand(&folder);
    h.frames(2);
    h.click("+ Add request");
    h.click("GraphQL");
    let gql = folder.join("Untitled.bru");
    h.until("the GraphQL request", |h| {
        gql.is_file() && h.app.c.tabs[h.app.c.active].path() == Some(gql.as_path())
    });
    let text = fs::read_to_string(&gql)?;
    assert!(
        text.contains("type: graphql") && text.contains("post {"),
        "{text}"
    );
    Ok(())
}

#[test]
fn sh091_requests_open_as_preview_tabs_and_a_double_click_keeps_them() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("one", 1), ("two", 2), ("three", 3)])?;
    let mut h = opened(&root, "three")?;
    let path = |n: &str| root.join(format!("{n}.bru"));
    let open = |h: &mut Harness, name: &str| {
        let at = find_in(h, name, in_sidebar).unwrap();
        h.click_at(at.center());
        let p = path(name);
        h.until("the tab", |h| {
            h.app.c.tabs[h.app.c.active].path() == Some(p.as_path())
        });
        h.frames(20);
    };
    open(&mut h, "one");
    assert!(h.app.c.tabs[h.app.c.active].preview);
    // The next request takes the preview tab's place.
    open(&mut h, "two");
    assert_eq!(
        h.app.c.tabs.iter().filter(|t| t.path().is_some()).count(),
        1
    );
    // A double click on the row keeps it.
    let at = find_in(&h, "two", in_sidebar).unwrap();
    h.click_at(at.center());
    h.click_at(at.center());
    assert!(!h.app.c.tabs[h.app.c.active].preview);
    h.frames(20);
    open(&mut h, "three");
    let paths: Vec<_> = h.app.c.tabs.iter().filter_map(|t| t.path()).collect();
    assert_eq!(paths, [path("two").as_path(), path("three").as_path()]);
    // An edit keeps a preview tab too.
    assert!(h.app.c.tabs[h.app.c.active].preview);
    h.app.c.tabs[h.app.c.active].dirty = true;
    h.frames(1);
    assert!(!h.app.c.tabs[h.app.c.active].preview);
    h.app.c.tabs[h.app.c.active].dirty = false;
    // A double click on the tab keeps it as well.
    open(&mut h, "one");
    assert!(h.app.c.tabs[h.app.c.active].preview);
    let chip = h
        .painted
        .iter()
        .filter(|(t, r)| t == "one" && !in_sidebar(*r))
        .map(|(_, r)| *r)
        .next()
        .expect("tab");
    h.click_at(chip.center());
    h.click_at(chip.center());
    assert!(!h.app.c.tabs[h.app.c.active].preview);
    // The previews are remembered with the tabs.
    open(&mut h, "two");
    let id = h
        .app
        .c
        .tabs
        .iter()
        .find(|t| t.path() == Some(path("three").as_path()))
        .unwrap()
        .id;
    if let Some(tab) = h.app.c.tabs.iter_mut().find(|t| t.id == id) {
        tab.preview = true;
    }
    h.app.remember_tabs();
    let saved = serde_json::to_value(&h.app.prefs.tabs[&root])?;
    assert_eq!(saved["previews"], serde_json::json!(["three.bru"]));
    Ok(())
}

#[test]
fn sh074_clone_collection_from_the_focused_row_shortcut() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let mut h = opened(&root, "ping")?;
    // Focus the collection row, then Cmd/Ctrl+D.
    let row = find_in(&h, "api", in_sidebar).expect("collection row");
    h.click_at(row.center());
    h.key(Key::D, primary());
    h.wait_for("Clone Collection");
    let location = dir.path().join("copies");
    fs::create_dir(&location)?;
    match &mut h.app.side_state.dialog {
        Some(sidebar_ops::SidebarDialog::CloneCollection { form, .. }) => {
            assert_eq!(form.name, "api copy");
            assert_eq!(form.folder, "api copy");
            form.location = location.to_string_lossy().into_owned();
        }
        _ => panic!("no Clone Collection dialog"),
    }
    assert!(h.app.modal_open());
    h.click("Create");
    let copy = bruno_files::paths::canonical(&location)?.join("api copy");
    h.until("the clone to open", |h| {
        h.app.side_state.dialog.is_none()
            && h.app.collections.iter().any(|c| c.root == copy)
            && h.app.c.scan.is_none()
    });
    assert!(copy.join("ping.bru").is_file());
    assert_eq!(h.app.c.sidebar.tree.title, "api copy");
    Ok(())
}

#[test]
fn sh106_ignore_folder_confirms_then_hides_and_closes_its_tabs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let folder = root.join("legacy");
    fs::create_dir(&folder)?;
    fs::write(folder.join("folder.bru"), folder_file("legacy", 2))?;
    fs::write(folder.join("old.bru"), request("old", 1))?;
    let mut h = opened(&root, "legacy")?;
    let ctx = h.ctx.clone();
    h.app.open(&ctx, &folder.join("old.bru"));
    let old = folder.join("old.bru");
    h.until("the tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(old.as_path())
    });
    h.app
        .item_command(&ctx, crate::sidebar::Command::Ignore, folder.clone(), true);
    h.wait_for("Ignore Folder");
    assert!(h.shows("bruno.json") && h.shows("legacy"));
    assert!(h.shows(". The folder and its files are not deleted. To restore it later, remove the entry from the "));
    h.click("Ignore");
    h.until("the folder to go", |h| {
        h.app.c.scan.is_none() && find_in(h, "legacy", in_sidebar).is_none()
    });
    assert!(h.app.c.tabs.iter().all(|t| t.path() != Some(old.as_path())));
    assert!(fs::read_to_string(root.join("bruno.json"))?.contains("\"legacy\""));
    assert!(old.is_file());
    Ok(())
}

#[test]
fn sh102_run_opens_a_websocket_request_and_connects() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let socket = root.join("live.bru");
    crate::ws::create_request_file(&socket, "live", "ws://127.0.0.1:9/")?;
    let mut h = opened(&root, "live")?;
    let ctx = h.ctx.clone();
    h.app
        .item_command(&ctx, crate::sidebar::Command::Run, socket.clone(), false);
    h.until("the page", |h| {
        h.app.c.page == Page::WebSocket && h.app.c.ws.doc.path.as_deref() == Some(socket.as_path())
    });
    h.frames(3);
    assert!(!h.app.c.ws.run, "the run was taken");
    assert!(h.app.side_state.run_pending.is_none());
    Ok(())
}

#[test]
fn sh113_selection_clicks_ranges_escape_and_background() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2), ("c", 3), ("d", 4)])?;
    let mut h = opened(&root, "d")?;
    let row = |h: &Harness, n: &str| {
        find_in(h, n, in_sidebar)
            .unwrap_or_else(|| panic!("{n}: {:?}", h.painted))
            .center()
    };
    let path = |n: &str| root.join(format!("{n}.bru"));
    // A plain click opens and sets the anchor; Shift+click selects the
    // range, opening nothing more.
    let a = row(&h, "a");
    h.click_at(a);
    h.until("the tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(root.join("a.bru").as_path())
            && !h.app.file_pending
    });
    h.frames(2);
    let c = row(&h, "c");
    h.click_held(c, Modifiers::SHIFT);
    assert_eq!(h.app.shell.selected, [path("a"), path("b"), path("c")]);
    // Cmd/Ctrl+click toggles one.
    let b = row(&h, "b");
    h.click_held(b, primary());
    assert_eq!(h.app.shell.selected, [path("a"), path("c")]);
    // Escape clears.
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.shell.selected.is_empty());
    // The list's bare background clears too.
    h.click_held(b, primary());
    assert_eq!(h.app.shell.selected, [path("b")]);
    h.click_held(row(&h, "d"), primary());
    assert_eq!(h.app.shell.selected, [path("b"), path("d")]);
    // Below the last row, in the list's own area.
    h.click_at(row(&h, "d") + vec2(0., 80.));
    assert!(h.app.shell.selected.is_empty());
    // A plain click clears and opens.
    h.click_held(b, primary());
    h.frames(20);
    h.click_at(row(&h, "d"));
    assert!(h.app.shell.selected.is_empty());
    let d = root.join("d.bru");
    h.until("d to open", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(d.as_path())
    });
    Ok(())
}

#[test]
fn sh114_bulk_menu_collapses_folders_and_removes_collections() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    for name in ["f1", "f2"] {
        let folder = root.join(name);
        fs::create_dir(&folder)?;
        fs::write(folder.join("folder.bru"), folder_file(name, 2))?;
        fs::write(folder.join("inner.bru"), request(&format!("in {name}"), 1))?;
    }
    let mut h = opened(&root, "f2")?;
    let f1 = find_in(&h, "f1", in_sidebar).unwrap().center();
    let f2 = find_in(&h, "f2", in_sidebar).unwrap().center();
    h.click_held(f1, primary());
    h.click_held(f2, primary());
    // Both start closed: "Expand Selected"; no Delete of a mix with none.
    h.click_with(f1, PointerButton::Secondary);
    h.click("Expand Selected");
    h.frames(2);
    assert!(h.shows("in f1") && h.shows("in f2"));
    assert!(h.app.shell.selected.is_empty());
    // Folders and a request: Collapse Selected and Delete.
    let f1 = find_in(&h, "f1", in_sidebar).unwrap().center();
    let ping = find_in(&h, "ping", in_sidebar).unwrap().center();
    h.click_held(f1, primary());
    h.click_held(ping, primary());
    h.click_with(ping, PointerButton::Secondary);
    h.wait_for("Collapse Selected");
    assert!(h.shows("Delete"));
    h.click("Collapse Selected");
    h.frames(2);
    assert!(!h.shows("in f1") && h.shows("in f2"));
    // Collections alone: Remove Selected closes them.
    let other = collection(&dir.path().join("second"), &[("x", 1)])?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, other.clone());
    h.until("the second collection", |h| {
        h.app.c.scan.is_none() && h.app.collections.len() == 2
    });
    h.frames(3);
    let rows: Vec<Rect> = h
        .painted
        .iter()
        .filter(|(t, r)| t == "api" && in_sidebar(*r))
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(rows.len(), 2, "{:?}", h.painted_texts());
    h.click_held(rows[0].center(), primary());
    h.click_held(rows[1].center(), primary());
    h.click_with(rows[0].center(), PointerButton::Secondary);
    h.click("Remove Selected");
    h.wait_for("Remove Collections");
    Ok(())
}

#[test]
fn sh118_a_selection_with_the_collection_cannot_be_dragged() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2)])?;
    let mut h = opened(&root, "b")?;
    let collection_row = find_in(&h, "api", in_sidebar).unwrap().center();
    let a = find_in(&h, "a", in_sidebar).unwrap().center();
    let b = find_in(&h, "b", in_sidebar).unwrap().center();
    h.click_held(collection_row, primary());
    h.click_held(a, primary());
    // Drag `a` towards `b`, checking the cursor on the way.
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.hover(a);
    h.step(vec![press(a, true)]);
    for i in 1..=10 {
        let t = i as f32 / 10.;
        h.step(vec![Event::PointerMoved(a + (b - a) * t + vec2(0., 6.))]);
    }
    assert_eq!(h.cursor, egui::CursorIcon::NotAllowed);
    h.step(vec![press(b + vec2(0., 6.), false)]);
    h.frames(3);
    assert_eq!(h.app.side_state.jobs, 0, "nothing was dropped");
    assert_eq!(
        (seq_of(&root.join("a.bru")), seq_of(&root.join("b.bru"))),
        ("1".into(), "2".into())
    );
    // Dragged alone, `a` goes below `b`.
    h.key(Key::Escape, Modifiers::NONE);
    h.drag(a, b + vec2(0., 6.));
    h.until("the reorder", |h| {
        h.app.side_state.jobs == 0 && h.app.c.scan.is_none()
    });
    assert_eq!(
        (seq_of(&root.join("b.bru")), seq_of(&root.join("a.bru"))),
        ("1".into(), "2".into())
    );
    Ok(())
}

#[test]
fn sh119_the_focused_row_takes_the_item_shortcuts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2)])?;
    let mut h = opened(&root, "b")?;
    let a = find_in(&h, "a", in_sidebar).unwrap().center();
    h.click_at(a);
    let path = root.join("a.bru");
    h.until("the tab", |h| {
        !h.app.file_pending && h.app.c.tabs[h.app.c.active].path() == Some(path.as_path())
    });
    // Rename on the focused row (clicked again: the new tab's editor
    // takes the keyboard when it opens).
    h.frames(20);
    h.click_at(a);
    h.frames(2);
    h.key(Key::R, primary());
    h.wait_for("Rename Request");
    h.key(Key::Escape, Modifiers::NONE);
    h.until("the dialog to close", |h| h.app.dialog.is_none());
    // Clone on the focused row: one click, "a copy".
    let a = find_in(&h, "a", in_sidebar).unwrap().center();
    h.click_at(a);
    h.frames(2);
    h.key(Key::D, primary());
    let copy = root.join("a copy.bru");
    h.until("the clone", |h| copy.is_file() && h.app.c.scan.is_none());
    Ok(())
}

// ---- rework ----------------------------------------------------------

/// Ignore refuses while a WebSocket or gRPC page or an example tab under
/// the folder holds unsaved edits (they would be dropped with the tabs).
#[test]
fn sh106_ignore_refuses_unsaved_socket_grpc_and_example_drafts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let folder = root.join("legacy");
    fs::create_dir(&folder)?;
    fs::write(folder.join("folder.bru"), folder_file("legacy", 2))?;
    let socket = folder.join("live.bru");
    crate::ws::create_request_file(&socket, "live", "ws://127.0.0.1:9/")?;
    let old = folder.join("old.bru");
    fs::write(&old, request("old", 1))?;
    let mut h = opened(&root, "legacy")?;
    let ctx = h.ctx.clone();
    let config = fs::read(root.join("bruno.json"))?;
    let ignore = |h: &mut Harness| {
        let ctx = h.ctx.clone();
        h.app
            .item_command(&ctx, crate::sidebar::Command::Ignore, folder.clone(), true);
        h.wait_for("Ignore Folder");
        h.click("Ignore");
        h.frames(3);
    };
    // A WebSocket page with an edited URL.
    h.app.open(&ctx, &socket);
    h.until("the page", |h| {
        h.app.c.ws.doc.path.as_deref() == Some(socket.as_path())
    });
    h.app.c.ws.doc.edit_url("ws://127.0.0.1:9/edited");
    ignore(&mut h);
    assert_eq!(fs::read(root.join("bruno.json"))?, config);
    assert!(h.app.c.ws.is_dirty(), "the edit is kept");
    assert!(h
        .app
        .toasts
        .texts()
        .iter()
        .any(|t| t.contains("unsaved changes")));
    // An edited example of a request in the folder.
    h.app.c.ws = Default::default();
    h.app.c.examples.push(crate::example_page::ExamplePage::new(
        old.clone(),
        0,
        "old".into(),
        Default::default(),
        true,
    ));
    h.app.c.examples[0].draft.name = "edited".into();
    ignore(&mut h);
    assert_eq!(fs::read(root.join("bruno.json"))?, config);
    assert_eq!(h.app.c.examples.len(), 1, "the example tab stays");
    // Nothing unsaved: it goes.
    h.app.c.examples.clear();
    ignore(&mut h);
    assert!(fs::read_to_string(root.join("bruno.json"))?.contains("\"legacy\""));
    Ok(())
}

/// Only the sidebar's single click and a new or cloned request open a
/// preview; other opens keep their tab. A preview tab holding a reply or a running request is not
/// replaced, and sending keeps it.
#[test]
fn sh091_only_sidebar_clicks_preview_and_replies_are_kept() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("one", 1), ("two", 2), ("three", 3)])?;
    let mut h = opened(&root, "three")?;
    let path = |n: &str| root.join(format!("{n}.bru"));
    let click = |h: &mut Harness, name: &str| {
        let at = find_in(h, name, in_sidebar).unwrap();
        h.click_at(at.center());
        let p = path(name);
        h.until("the tab", |h| {
            h.app.c.tabs[h.app.c.active].path() == Some(p.as_path())
        });
        h.frames(20);
    };
    // Opened another way (reopen, OpenAPI, a collection's requested
    // file): kept.
    let ctx = h.ctx.clone();
    let one = path("one");
    h.app.open(&ctx, &one);
    h.until("the tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(one.as_path())
    });
    assert!(!h.app.c.tabs[h.app.c.active].preview);
    // A preview with a reply stays when the next request opens.
    click(&mut h, "two");
    assert!(h.app.c.tabs[h.app.c.active].preview);
    let active = h.app.c.active;
    h.app.c.tabs[active].reply = Some(Err(anyhow::anyhow!("refused")));
    click(&mut h, "three");
    let paths: Vec<_> = h.app.c.tabs.iter().filter_map(|t| t.path()).collect();
    assert_eq!(
        paths,
        [
            path("one").as_path(),
            path("two").as_path(),
            path("three").as_path()
        ]
    );
    // Sending from a preview keeps it.
    assert!(h.app.c.tabs[h.app.c.active].preview);
    h.app.c.tabs[h.app.c.active].request.url = "http://127.0.0.1:9/".into();
    h.app.send(&ctx, false, false);
    assert!(!h.app.c.tabs[h.app.c.active].preview);
    Ok(())
}

/// While a drop's files move, a second drop, a workspace switch and a
/// switch to another collection wait (with a toast), and quitting is
/// held; tabs of the same collection in a workspace switched away from
/// follow the move too.
#[test]
fn sh116_a_running_move_holds_switches_and_reaches_parked_workspaces() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2)])?;
    let target = root.join("f");
    fs::create_dir(&target)?;
    fs::write(target.join("folder.bru"), folder_file("f", 3))?;
    let other = dir.path().join("other");
    fs::create_dir(&other)?;
    fs::write(
        other.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"other\",\"type\":\"collection\"}",
    )?;
    fs::write(other.join("o.bru"), request("o", 1))?;
    // A workspace that holds the same collection.
    let ws = dir.path().join("ws");
    fs::create_dir(&ws)?;
    let mut config = crate::workspaces::Config::new("Two");
    config.collections.push(crate::workspaces::Entry {
        name: Some("api".into()),
        path: Some(root.to_string_lossy().into_owned()),
        remote: None,
    });
    fs::write(ws.join(crate::workspaces::FILE), config.generate())?;
    let ws = bruno_files::paths::canonical(&ws)?;
    let mut h = opened(&root, "a")?;
    let ctx = h.ctx.clone();
    let default = h.app.workspace.clone();
    let a = root.join("a.bru");
    let opened_a = |h: &mut Harness| {
        let ctx = h.ctx.clone();
        h.app.open(&ctx, &a);
        h.until("the tab", |h| {
            h.app.c.tabs[h.app.c.active].path() == Some(a.as_path())
        });
    };
    h.app.open_workspace(&ctx, &ws)?;
    h.until("the workspace's collection", |h| {
        h.app.c.root.as_deref() == Some(root.as_path()) && h.app.c.scan.is_none()
    });
    opened_a(&mut h);
    h.app.switch_workspace(&ctx, default.clone());
    h.until("the default workspace", |h| {
        h.app.c.root.as_deref() == Some(root.as_path()) && h.app.c.scan.is_none()
    });
    opened_a(&mut h);
    h.app.request_open(&ctx, other.clone());
    h.until("the other collection", |h| {
        h.app.c.scan.is_none() && h.app.collections.len() == 2
    });
    let api = h.app.collection_index(&root).unwrap();
    h.app.activate(api);
    // The move starts; nothing is received until the next frame.
    h.app
        .drop_items(&ctx, vec![a.clone()], target.clone(), true, Drop::Inside);
    assert_eq!(h.app.side_state.move_jobs, 1);
    h.app.drop_items(
        &ctx,
        vec![root.join("b.bru")],
        target.clone(),
        true,
        Drop::Inside,
    );
    assert_eq!(h.app.side_state.move_jobs, 1, "the second drop waits");
    h.app.switch_workspace(&ctx, ws.clone());
    assert_eq!(h.app.workspace, default, "the workspace switch waits");
    assert!(h
        .app
        .toasts
        .texts()
        .contains(&"Wait for the items to finish moving"));
    let moved = target.join("a.bru");
    h.until("the move", |h| {
        h.app.side_state.jobs == 0 && h.app.c.scan.is_none() && moved.is_file()
    });
    assert!(root.join("b.bru").is_file(), "the second drop did nothing");
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.path() == Some(moved.as_path())));
    let parked = h.app.with_workspace(0, |app| {
        app.c
            .tabs
            .iter()
            .filter_map(|t| t.path().map(Path::to_owned))
            .collect::<Vec<_>>()
    });
    assert!(parked.contains(&moved), "{parked:?}");
    assert!(!parked.contains(&a), "{parked:?}");
    Ok(())
}

/// The sidebar's Run is dropped when its open ends without the page:
/// a WebSocket page whose Discard prompt was answered "Keep editing", or
/// a file that turned out to be an HTTP request.
#[test]
fn sh102_run_is_dropped_when_its_open_is_cancelled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let first = root.join("first.bru");
    crate::ws::create_request_file(&first, "first", "ws://127.0.0.1:9/a")?;
    let second = root.join("second.bru");
    crate::ws::create_request_file(&second, "second", "ws://127.0.0.1:9/b")?;
    let mut h = opened(&root, "second")?;
    let ctx = h.ctx.clone();
    h.app.open(&ctx, &first);
    h.until("the page", |h| {
        h.app.c.ws.doc.path.as_deref() == Some(first.as_path())
    });
    h.app.c.ws.doc.edit_url("ws://127.0.0.1:9/edited");
    h.app
        .item_command(&ctx, crate::sidebar::Command::Run, second.clone(), false);
    h.wait_for("Discard WebSocket changes?");
    assert!(
        h.app.side_state.run_pending.is_some(),
        "it waits for the answer"
    );
    h.click("Keep editing");
    h.frames(3);
    assert!(h.app.side_state.run_pending.is_none());
    assert!(!h.app.c.ws.run);
    assert_eq!(h.app.c.ws.doc.path.as_deref(), Some(first.as_path()));
    // Run on an HTTP request: nothing to connect.
    let ping = root.join("ping.bru");
    h.app.run_item(&ctx, ping.clone());
    h.until("the tab", |h| {
        h.app.c.tabs[h.app.c.active].path() == Some(ping.as_path())
    });
    h.frames(2);
    assert!(h.app.side_state.run_pending.is_none());
    Ok(())
}
