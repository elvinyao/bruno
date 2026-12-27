//! B19 QA (sidebar): adversarial checks of drag and drop, reorder numbers
//! against Bruno's getReorderedItemsInTargetDirectory, multi-selection,
//! bulk delete, Clone Collection, folder Ignore, preview tabs, the
//! sidebar width preference, search highlight and count, the row
//! shortcuts and the B19 dialogs' hold on shortcuts. Tests marked
//! `#[ignore = "B19 QA: …"]` show a real difference from Bruno.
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

/// A BRU collection `api` with `config` as its bruno.json and `requests`
/// (name, seq) at its root.
fn collection_with(dir: &Path, config: &str, requests: &[(&str, usize)]) -> Result<PathBuf> {
    let root = dir.join("api");
    fs::create_dir_all(&root)?;
    fs::write(root.join("bruno.json"), config)?;
    for (name, seq) in requests {
        fs::write(root.join(format!("{name}.bru")), request(name, *seq))?;
    }
    Ok(bruno_files::paths::canonical(&root)?)
}

const CONFIG: &str =
    "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\"\n}\n";

fn collection(dir: &Path, requests: &[(&str, usize)]) -> Result<PathBuf> {
    collection_with(dir, CONFIG, requests)
}

fn folder(parent: &Path, name: &str, seq: usize) -> Result<PathBuf> {
    let dir = parent.join(name);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("folder.bru"), folder_file(name, seq))?;
    Ok(dir)
}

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

fn seq_of(path: &Path) -> Option<String> {
    let file = if path.is_dir() {
        ["folder.bru", "folder.yml"]
            .iter()
            .map(|f| path.join(f))
            .find(|f| f.is_file())?
    } else {
        path.to_owned()
    };
    let text = fs::read_to_string(file).ok()?;
    text.lines()
        .find_map(|l| l.trim().strip_prefix("seq: ").map(str::to_owned))
}

fn row(h: &Harness, name: &str) -> Pos2 {
    find_in(h, name, in_sidebar)
        .unwrap_or_else(|| panic!("no row {name}: {:?}", h.painted_texts()))
        .center()
}

/// Wait for the sidebar's background work and the rescan after it.
fn settle(h: &mut Harness) {
    h.until("the sidebar job", |h| {
        h.app.side_state.jobs == 0 && h.app.c.scan.is_none()
    });
    h.frames(2);
}

/// Mark the active tab edited with `url`, as typing would.
fn edit_active(h: &mut Harness, url: &str) {
    let active = h.app.c.active;
    let tab = &mut h.app.c.tabs[active];
    tab.request.url = url.into();
    tab.dirty = true;
    h.frames(2);
}

fn open_row(h: &mut Harness, name: &str, path: &Path) {
    let at = row(h, name);
    h.click_at(at);
    h.until("the tab", |h| {
        !h.app.file_pending && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
    h.frames(5);
}

// ---- reorder numbers against Bruno ---------------------------------

/// Bruno's getReorderedItemsInTargetDirectory numbers the folder with the
/// dragged item still in it: sortByNameThenSequence over every item, then
/// the move. Folders without a folder.bru have no seq and take the
/// alphabetical slots. In `d`(1), `x`(2) and the plain folders `p`, `q`,
/// Bruno's order is d, x, p, q; `d` dropped above `p` gives x, d, p, q.
#[test]
fn qa_reorder_with_unsequenced_folders_matches_bruno() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("d", 1), ("x", 2)])?;
    for name in ["p", "q"] {
        fs::create_dir(root.join(name))?;
        fs::write(root.join(name).join("r.bru"), request("r", 1))?;
    }
    let d = root.join("d.bru");
    let (moves, result) = fsops::drop_items(
        &root,
        std::slice::from_ref(&d),
        &root.join("p"),
        true,
        Drop::Above,
    );
    result?;
    assert!(moves.is_empty());
    assert_eq!(
        (
            seq_of(&root.join("x.bru")),
            seq_of(&d),
            seq_of(&root.join("p")),
            seq_of(&root.join("q"))
        ),
        (
            Some("1".into()),
            Some("2".into()),
            Some("3".into()),
            Some("4".into())
        ),
        "Bruno writes x 1, d 2, p 3, q 4"
    );
    Ok(())
}

/// The plain all-sequenced case agrees with Bruno: every drop position
/// in a, b, c, d gives Bruno's numbers and writes only changed files.
#[test]
fn qa_reorder_every_position_matches_bruno() -> Result<()> {
    // Bruno's result for (dragged, target, below) over a, b, c, d.
    fn bruno(order: &[&str], dragged: &str, target: &str, below: bool) -> Vec<String> {
        let mut items: Vec<&str> = order.to_vec();
        let target_index = items.iter().position(|i| *i == target).unwrap();
        let dragged_index = items.iter().position(|i| *i == dragged).unwrap();
        let mut new_index = if below {
            target_index + 1
        } else {
            target_index
        };
        if dragged_index < new_index {
            new_index -= 1;
        }
        let item = items.remove(dragged_index);
        items.insert(new_index, item);
        items.into_iter().map(str::to_owned).collect()
    }
    let names = ["a", "b", "c", "d"];
    for dragged in names {
        for target in names {
            if dragged == target {
                continue;
            }
            for below in [false, true] {
                let dir = tempfile::tempdir()?;
                let root = collection(dir.path(), &[("a", 1), ("b", 2), ("c", 3), ("d", 4)])?;
                let path = |n: &str| root.join(format!("{n}.bru"));
                let before: Vec<_> = names.iter().map(|n| fs::read(path(n)).unwrap()).collect();
                let drop = if below { Drop::Below } else { Drop::Above };
                fsops::drop_items(&root, &[path(dragged)], &path(target), false, drop).1?;
                let expected = bruno(&names, dragged, target, below);
                for (n, name) in names.iter().enumerate() {
                    let want = expected.iter().position(|e| e == name).unwrap() + 1;
                    assert_eq!(
                        seq_of(&path(name)),
                        Some(want.to_string()),
                        "{dragged} {} {target}: {name}",
                        if below { "below" } else { "above" }
                    );
                    if want == n + 1 {
                        assert_eq!(fs::read(path(name))?, before[n], "{name} rewritten");
                    }
                }
            }
        }
    }
    Ok(())
}

/// A folder on the ignore list is not in Bruno's tree, so a reorder or a
/// delete next to it never renumbers it or writes into it.
#[test]
fn qa_reorder_and_delete_leave_ignored_folders_alone() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let config = "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\",\n  \"ignore\": [\"legacy\"]\n}\n";
    let root = collection_with(dir.path(), config, &[("a", 1), ("b", 3), ("c", 4)])?;
    let legacy = folder(&root, "legacy", 2)?;
    fs::write(legacy.join("old.bru"), request("old", 1))?;
    let legacy_file = fs::read(legacy.join("folder.bru"))?;
    // b above a: Bruno renumbers its own items a, b, c only.
    let (b, a) = (root.join("b.bru"), root.join("a.bru"));
    fsops::drop_items(&root, std::slice::from_ref(&b), &a, false, Drop::Above).1?;
    assert_eq!(
        (seq_of(&b), seq_of(&a), seq_of(&root.join("c.bru"))),
        (Some("1".into()), Some("2".into()), Some("3".into()))
    );
    assert_eq!(fs::read(legacy.join("folder.bru"))?, legacy_file);
    fsops::delete_item(&root, &a)?;
    assert_eq!(fs::read(legacy.join("folder.bru"))?, legacy_file);
    Ok(())
}

/// OpenCollection: a reorder changes the seq lines and nothing else, in
/// request files and in folder.yml.
#[test]
fn qa_yml_reorder_changes_only_seq() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("y");
    fs::create_dir(&root)?;
    fs::write(
        root.join("opencollection.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: Y\n",
    )?;
    let root = bruno_files::paths::canonical(&root)?;
    let mut made = Vec::new();
    for name in ["one", "two", "three"] {
        made.push(fsops::create_request(
            &root,
            &root,
            name,
            name,
            fsops::RequestKind::Http,
            "GET",
            "http://x",
        )?);
    }
    let sub = root.join("sub");
    fs::create_dir(&sub)?;
    fs::write(
        sub.join("folder.yml"),
        "# keep\ninfo:\n  name: sub\n  type: folder\n  seq: 9\nrequest:\n  auth: inherit\n",
    )?;
    let before: Vec<String> = made
        .iter()
        .map(|p| fs::read_to_string(p).unwrap())
        .collect();
    let folder_before = fs::read_to_string(sub.join("folder.yml"))?;
    // three above one.
    fsops::drop_items(
        &root,
        std::slice::from_ref(&made[2]),
        &made[0],
        false,
        Drop::Above,
    )
    .1?;
    let strip = |text: &str| {
        text.lines()
            .filter(|l| !l.trim_start().starts_with("seq:"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    for (path, old) in made.iter().zip(&before) {
        let new = fs::read_to_string(path)?;
        assert_eq!(strip(&new), strip(old), "{}", path.display());
    }
    let order: Vec<_> = made.iter().map(|p| seq_of(p)).collect();
    // Bruno: the folder (seq 9 → after all) and three, one, two.
    assert_eq!(
        order,
        [Some("2".into()), Some("3".into()), Some("1".into())],
        "{order:?}"
    );
    let folder_after = fs::read_to_string(sub.join("folder.yml"))?;
    assert_eq!(strip(&folder_after), strip(&folder_before));
    assert!(folder_after.starts_with("# keep\n"), "{folder_after}");
    Ok(())
}

// ---- drag and drop in the frame ------------------------------------

/// Press at `from`, move to `to`, report the cursor seen over `to` and
/// let go there.
fn drag_and_watch(h: &mut Harness, from: Pos2, to: Pos2) -> egui::CursorIcon {
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.hover(from);
    h.step(vec![press(from, true)]);
    for i in 1..=10 {
        let t = i as f32 / 10.;
        h.step(vec![Event::PointerMoved(from + (to - from) * t)]);
    }
    h.step(vec![Event::PointerMoved(to)]);
    let cursor = h.cursor;
    h.step(vec![press(to, false)]);
    h.frames(3);
    cursor
}

#[test]
fn qa_a_folder_never_drops_into_its_own_descendant_or_onto_itself() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("zz", 1)])?;
    let top = folder(&root, "top", 1)?;
    let child = folder(&top, "child", 1)?;
    let grand = folder(&child, "grand", 1)?;
    fs::write(grand.join("leaf.bru"), request("leaf", 1))?;
    let mut h = opened(&root, "top")?;
    h.app.c.sidebar.expand(&grand);
    h.frames(3);
    h.wait_for("leaf");
    let snapshot = || -> Vec<PathBuf> {
        let mut all = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                if e.path().is_dir() {
                    stack.push(e.path());
                }
                all.push(e.path());
            }
        }
        all.sort();
        all
    };
    let before = snapshot();
    // Onto its grandchild's middle (Inside) and onto its own leaf request.
    for target in ["grand", "child", "leaf"] {
        let (from, to) = (row(&h, "top"), row(&h, target));
        let cursor = drag_and_watch(&mut h, from, to);
        assert_eq!(cursor, egui::CursorIcon::NotAllowed, "onto {target}");
        assert_eq!(h.app.side_state.jobs, 0, "onto {target}: nothing dropped");
    }
    // Onto itself: a short drag that stays on its own row.
    let at = row(&h, "top");
    drag_and_watch(&mut h, at, at + vec2(30., 0.));
    h.frames(3);
    assert_eq!(h.app.side_state.jobs, 0);
    assert_eq!(snapshot(), before, "no file moved");
    assert_eq!(seq_of(&top), Some("1".into()));
    // Even when the frame were to send it, the file layer refuses.
    let (moves, result) = fsops::drop_items(
        &root,
        std::slice::from_ref(&top),
        &grand,
        true,
        Drop::Inside,
    );
    assert!(moves.is_empty() && result.is_ok());
    assert!(fsops::move_into(&root, &top, &grand).is_err());
    assert!(fsops::move_into(&root, &top, &top).is_err() || top.is_dir());
    assert_eq!(snapshot(), before);
    Ok(())
}

/// A folder holding an open, edited request moves into another folder:
/// the tab follows the new path with its edits and saves there.
#[test]
fn qa_moving_a_folder_keeps_the_edited_tab_inside_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("zz", 1)])?;
    let src = folder(&root, "src", 1)?;
    let dst = folder(&root, "dst", 2)?;
    let inner = src.join("inner.bru");
    fs::write(&inner, request("inner", 1))?;
    let mut h = opened(&root, "src")?;
    let ctx = h.ctx.clone();
    h.app.open(&ctx, &inner);
    h.until("the tab", |h| {
        !h.app.file_pending && h.app.c.tabs[h.app.c.active].path() == Some(inner.as_path())
    });
    edit_active(&mut h, "http://example.test/edited");
    let drag_to = row(&h, "dst");
    h.drag(row(&h, "src"), drag_to);
    settle(&mut h);
    let moved = dst.join("src").join("inner.bru");
    assert!(moved.is_file() && !src.exists());
    let tab = h
        .app
        .c
        .tabs
        .iter()
        .find(|t| t.path() == Some(moved.as_path()))
        .expect("the tab follows the folder");
    assert!(tab.dirty);
    assert_eq!(tab.request.url, "http://example.test/edited");
    let i = h
        .app
        .c
        .tabs
        .iter()
        .position(|t| t.path() == Some(moved.as_path()))
        .unwrap();
    h.app.c.active = i;
    h.frames(2);
    h.key(Key::S, primary());
    h.until("the save", |_| {
        fs::read_to_string(&moved).is_ok_and(|t| t.contains("/edited"))
    });
    assert!(!src.exists(), "the save did not recreate the old folder");
    Ok(())
}

/// The target folder already holds a file and a folder of the same names:
/// Bruno's getUniqueTargetPath numbers them; the edited tab follows the
/// numbered file.
#[test]
fn qa_move_onto_taken_names_numbers_and_keeps_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("same", 1)])?;
    let dst = folder(&root, "dst", 1)?;
    fs::write(dst.join("same.bru"), request("other", 1))?;
    let taken_bytes = fs::read(dst.join("same.bru"))?;
    let twin = folder(&root, "twin", 2)?;
    fs::write(twin.join("t.bru"), request("t", 1))?;
    folder(&dst, "twin", 2)?;
    let same = root.join("same.bru");
    let mut h = opened(&root, "dst")?;
    open_row(&mut h, "same", &same);
    edit_active(&mut h, "http://example.test/kept");
    let to = row(&h, "dst");
    h.drag(row(&h, "same"), to);
    settle(&mut h);
    let numbered = dst.join("same 1.bru");
    assert!(numbered.is_file() && !same.exists());
    assert_eq!(fs::read(dst.join("same.bru"))?, taken_bytes, "untouched");
    let tab = &h.app.c.tabs[h.app.c.active];
    assert_eq!(tab.path(), Some(numbered.as_path()));
    assert!(tab.dirty && tab.request.url.ends_with("/kept"));
    // A folder too: twin → dst/twin 1.
    let (moves, result) =
        fsops::drop_items(&root, std::slice::from_ref(&twin), &dst, true, Drop::Inside);
    result?;
    assert_eq!(moves, [(twin.clone(), dst.join("twin 1"))]);
    assert!(dst.join("twin 1").join("t.bru").is_file());
    assert!(dst.join("twin").join("folder.bru").is_file());
    Ok(())
}

// ---- multi-selection -----------------------------------------------

/// Shift+click selects the visible rows between the anchor and the row:
/// a collapsed folder's contents are not visible, so not selected (Bruno's
/// getVisibleSidebarUidsInOrder); an open folder's are.
#[test]
fn qa_shift_range_skips_the_contents_of_collapsed_folders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ra", 1), ("rb", 2)])?;
    let shut = folder(&root, "shut", 1)?;
    fs::write(shut.join("hidden.bru"), request("hidden", 1))?;
    let open = folder(&root, "open", 2)?;
    fs::write(open.join("shown.bru"), request("shown", 1))?;
    let mut h = opened(&root, "rb")?;
    h.app.c.sidebar.expand(&open);
    h.frames(3);
    h.wait_for("shown");
    assert!(find_in(&h, "hidden", in_sidebar).is_none());
    // The order on screen, top to bottom.
    let names = ["shut", "open", "shown", "ra", "rb"];
    let mut ys: Vec<(f32, &str)> = names.iter().map(|n| (row(&h, n).y, *n)).collect();
    ys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let order: Vec<&str> = ys.iter().map(|(_, n)| *n).collect();
    let path_of = |n: &str| match n {
        "shut" => shut.clone(),
        "open" => open.clone(),
        "shown" => open.join("shown.bru"),
        other => root.join(format!("{other}.bru")),
    };
    let (first, last) = (order[0], order[order.len() - 1]);
    h.click_held(row(&h, first), primary());
    h.click_held(row(&h, last), Modifiers::SHIFT);
    let expected: Vec<PathBuf> = order.iter().map(|n| path_of(n)).collect();
    assert_eq!(h.app.shell.selected, expected);
    assert!(!h.app.shell.selected.contains(&shut.join("hidden.bru")));
    // Shift+click again from the same anchor shrinks the range.
    h.click_held(row(&h, order[1]), Modifiers::SHIFT);
    assert_eq!(h.app.shell.selected, expected[..2].to_vec());
    // The anchor stays where the Cmd/Ctrl+click put it, as in Bruno.
    h.click_held(row(&h, last), Modifiers::SHIFT);
    assert_eq!(h.app.shell.selected, expected);
    Ok(())
}

/// Bulk delete where one item fails (it is already gone): the others are
/// still deleted, the failure is reported, and the folder is renumbered.
#[test]
fn qa_bulk_delete_goes_on_after_a_failing_item() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1), ("b", 2), ("c", 3), ("d", 4)])?;
    let mut h = opened(&root, "d")?;
    let ghost = root.join("ghost.bru");
    let entry = |p: PathBuf, name: &str| (root.clone(), p, false, name.to_owned());
    h.app.side_state.dialog = Some(sidebar_ops::SidebarDialog::DeleteMany {
        entries: vec![
            entry(root.join("a.bru"), "a"),
            entry(ghost, "ghost"),
            entry(root.join("c.bru"), "c"),
        ],
    });
    h.wait_for("Delete Requests");
    h.frames(1);
    assert!(h.shows("3 requests"), "{:?}", h.painted_texts());
    let confirm = h
        .painted
        .iter()
        .filter(|(t, r)| t == "Delete" && !in_sidebar(*r))
        .map(|(_, r)| *r)
        .next_back()
        .expect("Delete button");
    h.click_at(confirm.center());
    h.until("the deletes", |h| {
        !root.join("a.bru").exists()
            && !root.join("c.bru").exists()
            && h.app.toasts.texts().iter().any(|t| t.contains("ghost"))
    });
    settle(&mut h);
    assert_eq!(
        (seq_of(&root.join("b.bru")), seq_of(&root.join("d.bru"))),
        (Some("1".into()), Some("2".into()))
    );
    assert!(find_in(&h, "a", in_sidebar).is_none() && find_in(&h, "b", in_sidebar).is_some());
    Ok(())
}

// ---- Clone Collection ----------------------------------------------

#[test]
fn qa_clone_into_taken_folder_and_inside_the_source() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1)])?;
    let f = folder(&root, "f", 2)?;
    fs::write(f.join("b.bru"), request("b", 1))?;
    // A file (not a folder) already has the name: numbered, nothing lost.
    let location = dir.path().join("loc");
    fs::create_dir(&location)?;
    fs::write(location.join("copy"), "a file")?;
    fs::create_dir(location.join("copy 1"))?;
    fs::write(location.join("copy 1").join("mine.txt"), "mine")?;
    let copy = crate::collnew::clone("copy", "copy", &location, &root)?;
    assert_eq!(copy, location.join("copy 2"));
    assert_eq!(fs::read_to_string(location.join("copy"))?, "a file");
    assert_eq!(fs::read_dir(location.join("copy 1"))?.count(), 1);
    assert!(copy.join("f").join("b.bru").is_file());
    // Into a folder inside the source: the copy holds the source's files
    // once and never itself.
    let inside = root.join("f");
    let nested = crate::collnew::clone("nested", "nested", &inside, &root)?;
    assert_eq!(nested, inside.join("nested"));
    assert!(nested.join("a.bru").is_file());
    assert!(nested.join("f").join("b.bru").is_file());
    assert!(
        !nested.join("f").join("nested").exists(),
        "no copy of itself"
    );
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(nested.join("bruno.json"))?)?;
    assert_eq!(config["name"], "nested");
    // The source's own files are as they were.
    assert_eq!(fs::read_to_string(root.join("a.bru"))?, request("a", 1));
    assert_eq!(fs::read_to_string(root.join("bruno.json"))?, CONFIG);
    // Into the source itself.
    let at_root = crate::collnew::clone("api", "api", &root, &root)?;
    assert_eq!(at_root, root.join("api"));
    assert!(!at_root.join("api").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn qa_clone_skips_links_and_accepts_a_linked_location() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("a", 1)])?;
    let outside = dir.path().join("outside");
    fs::create_dir(&outside)?;
    fs::write(outside.join("secret.bru"), request("secret", 1))?;
    std::os::unix::fs::symlink(&outside, root.join("linked-dir"))?;
    std::os::unix::fs::symlink(outside.join("secret.bru"), root.join("linked.bru"))?;
    // A link loop does not hang the copy.
    std::os::unix::fs::symlink(&root, root.join("loop"))?;
    let real = dir.path().join("real-loc");
    fs::create_dir(&real)?;
    let link_loc = dir.path().join("link-loc");
    std::os::unix::fs::symlink(&real, &link_loc)?;
    let copy = crate::collnew::clone("c", "c", &link_loc, &root)?;
    assert!(real.join("c").join("a.bru").is_file());
    assert!(!copy.join("linked-dir").exists() && !copy.join("linked.bru").exists());
    assert!(!copy.join("loop").exists());
    Ok(())
}

/// A name that needs quoting in YAML round-trips as the collection title.
#[test]
fn qa_clone_yml_name_with_quotes_and_colons_round_trips() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("y");
    fs::create_dir(&src)?;
    fs::write(
        src.join("opencollection.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: Y\n  version: '2'\n",
    )?;
    let location = dir.path().join("copies");
    fs::create_dir(&location)?;
    for name in [
        "He said \"hi\": #1",
        "日本語 コピー",
        "back\\slash",
        "- dash",
        "yes",
    ] {
        let copy = crate::collnew::clone(name, "copy", &location, &src)?;
        let tree = crate::workspace::Tree::scan(&copy)?;
        assert_eq!(
            tree.title,
            name,
            "{}",
            fs::read_to_string(copy.join("opencollection.yml"))?
        );
        let text = fs::read_to_string(copy.join("opencollection.yml"))?;
        assert!(text.contains("  version: '2'\n"), "{text}");
    }
    Ok(())
}

/// Bruno's ↺ (IconArrowBackUp) only leaves edit mode: the folder name the
/// user typed stays until the name changes again.
#[test]
fn qa_clone_dialog_back_arrow_keeps_the_typed_folder_name() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let mut h = opened(&root, "ping")?;
    h.app.clone_collection_dialog();
    h.wait_for("Clone Collection");
    h.click("✎");
    h.frames(2);
    if let Some(sidebar_ops::SidebarDialog::CloneCollection { form, .. }) =
        &mut h.app.side_state.dialog
    {
        assert!(form.editing);
        form.folder = "custom-folder".into();
    }
    h.frames(2);
    h.click("↺");
    h.frames(2);
    match &h.app.side_state.dialog {
        Some(sidebar_ops::SidebarDialog::CloneCollection { form, .. }) => {
            assert!(!form.editing);
            assert_eq!(form.folder, "custom-folder");
        }
        _ => panic!("dialog closed"),
    }
    Ok(())
}

/// Labels and button order of the Clone Collection dialog, as Bruno's
/// CloneCollection and Modal (Cancel left of the confirm button).
#[test]
fn qa_clone_dialog_labels_and_errors_follow_bruno() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let mut h = opened(&root, "ping")?;
    h.app.clone_collection_dialog();
    h.wait_for("Clone Collection");
    for label in [
        "Name",
        "Location",
        "Browse",
        "Folder Name",
        "Cancel",
        "Create",
    ] {
        assert!(h.find(label).is_some(), "{label}: {:?}", h.painted_texts());
    }
    let (cancel, create) = (h.find("Cancel").unwrap(), h.find("Create").unwrap());
    assert!(cancel.center().x < create.center().x);
    assert!(h.shows("api copy"));
    // Empty name, Create: Bruno's Yup messages under each field.
    if let Some(sidebar_ops::SidebarDialog::CloneCollection { form, .. }) =
        &mut h.app.side_state.dialog
    {
        form.name.clear();
        form.folder.clear();
        form.location.clear();
    }
    h.frames(2);
    h.click("Create");
    h.frames(2);
    for error in [
        "collection name is required",
        "folder name is required",
        "location is required",
    ] {
        assert!(h.shows(error), "{error}: {:?}", h.painted_texts());
    }
    assert!(h.app.side_state.dialog.is_some(), "the form stays");
    // 256 characters (counted as Bruno counts, UTF-16) is too long.
    let long = "é".repeat(256);
    assert_eq!(
        crate::collnew::clone_errors(&long, "f", "/l"),
        [("name", "must be 255 characters or less".to_owned())]
    );
    assert!(crate::collnew::clone_errors(&"é".repeat(255), "f", "/l").is_empty());
    Ok(())
}

// ---- Ignore --------------------------------------------------------

#[test]
fn qa_ignore_then_rescan_and_restore() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let old = folder(&root, "old", 1)?;
    fs::write(old.join("x.bru"), request("x", 1))?;
    let older = folder(&root, "older", 2)?;
    fs::write(older.join("y.bru"), request("y", 1))?;
    let deep = folder(&older, "old", 1)?;
    fs::write(deep.join("z.bru"), request("z", 1))?;
    let list = crate::collconfig::ignore_folder(&root, &old)?;
    assert_eq!(list, ["old"]);
    let tree = crate::workspace::Tree::scan(&root)?;
    let has = |p: &Path| tree.rows.iter().any(|r| r.path == p);
    assert!(!has(&old) && !has(&old.join("x.bru")));
    // Only the entry itself and what is under it: not `older`, not
    // `older/old`.
    assert!(has(&older) && has(&deep) && has(&deep.join("z.bru")));
    // Not the collection, not outside it.
    assert!(crate::collconfig::ignore_folder(&root, &root).is_err());
    assert!(crate::collconfig::ignore_folder(&root, dir.path()).is_err());
    // A nested folder is written with forward slashes.
    let list = crate::collconfig::ignore_folder(&root, &deep)?;
    assert_eq!(list, ["old", "older/old"]);
    assert!(!crate::workspace::Tree::scan(&root)?
        .rows
        .iter()
        .any(|r| r.path == deep));
    // The user removes the entries by hand: the next scan shows them.
    fs::write(root.join("bruno.json"), CONFIG)?;
    let tree = crate::workspace::Tree::scan(&root)?;
    assert!(tree.rows.iter().any(|r| r.path == old));
    assert!(tree.rows.iter().any(|r| r.path == deep));
    // A Windows-style entry hides the folder too (Bruno normalises `\`).
    fs::write(
        root.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"api\",\"type\":\"collection\",\"ignore\":[\"older\\\\old\"]}",
    )?;
    let tree = crate::workspace::Tree::scan(&root)?;
    assert!(!tree.rows.iter().any(|r| r.path == deep));
    assert!(tree.rows.iter().any(|r| r.path == older));
    Ok(())
}

/// Ignore in the frame while a request in the folder has unsaved edits:
/// refused (D36 ③); the edits and the list are untouched.
#[test]
fn qa_ignore_refuses_a_folder_with_unsaved_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let f = folder(&root, "legacy", 2)?;
    let inner = f.join("inner.bru");
    fs::write(&inner, request("inner", 1))?;
    let mut h = opened(&root, "legacy")?;
    let ctx = h.ctx.clone();
    h.app.open(&ctx, &inner);
    h.until("the tab", |h| {
        !h.app.file_pending && h.app.c.tabs[h.app.c.active].path() == Some(inner.as_path())
    });
    edit_active(&mut h, "http://example.test/draft");
    h.app
        .item_command(&ctx, crate::sidebar::Command::Ignore, f.clone(), true);
    h.wait_for("Ignore Folder");
    let ignore = h
        .painted
        .iter()
        .filter(|(t, _)| t == "Ignore")
        .map(|(_, r)| *r)
        .next_back()
        .unwrap();
    let cancel = h.find("Cancel").unwrap();
    assert!(cancel.center().x < ignore.center().x, "Cancel, then Ignore");
    h.click_at(ignore.center());
    h.frames(3);
    assert_eq!(fs::read_to_string(root.join("bruno.json"))?, CONFIG);
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.path() == Some(inner.as_path()) && t.dirty));
    assert!(h.app.toasts.texts().iter().any(|t| t.contains("unsaved")));
    Ok(())
}

// ---- preview tabs --------------------------------------------------

#[test]
fn qa_preview_tabs_survive_a_restart_and_are_replaced_after_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("one", 1), ("two", 2), ("three", 3)])?;
    let path = |n: &str| root.join(format!("{n}.bru"));
    let mut h = opened(&root, "three")?;
    // one kept (double click), two as preview.
    open_row(&mut h, "one", &path("one"));
    let at = row(&h, "one");
    h.click_at(at);
    h.click_at(at);
    h.frames(5);
    open_row(&mut h, "two", &path("two"));
    let state: Vec<(PathBuf, bool)> = h
        .app
        .c
        .tabs
        .iter()
        .filter_map(|t| Some((t.path()?.to_owned(), t.preview)))
        .collect();
    assert_eq!(state, [(path("one"), false), (path("two"), true)]);
    h.app.remember_tabs();
    // The saved preferences, read back as the next start reads them.
    let saved: crate::workspace::Preferences =
        serde_json::from_value(serde_json::to_value(&h.app.prefs)?)?;
    drop(h);
    let mut h = Harness::new()?;
    h.app.prefs.tabs = saved.tabs;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the tabs", |h| {
        h.app.c.scan.is_none()
            && !h.app.file_pending
            && h.app.c.tabs.iter().filter(|t| t.path().is_some()).count() == 2
    });
    h.frames(5);
    let state: Vec<(PathBuf, bool)> = h
        .app
        .c
        .tabs
        .iter()
        .filter_map(|t| Some((t.path()?.to_owned(), t.preview)))
        .collect();
    assert_eq!(state, [(path("one"), false), (path("two"), true)]);
    // The restored preview is replaced by the next sidebar open; the kept
    // tab stays.
    open_row(&mut h, "three", &path("three"));
    let paths: Vec<PathBuf> = h
        .app
        .c
        .tabs
        .iter()
        .filter_map(|t| t.path().map(Path::to_owned))
        .collect();
    assert_eq!(paths, [path("one"), path("three")]);
    // An edited preview is never replaced: its edits stay.
    edit_active(&mut h, "http://example.test/edited");
    assert!(!h.app.c.tabs[h.app.c.active].preview);
    open_row(&mut h, "two", &path("two"));
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.path() == Some(path("three").as_path()) && t.dirty));
    Ok(())
}

// ---- sidebar width preference ---------------------------------------

#[test]
fn qa_corrupt_sidebar_preferences_fall_back_to_defaults() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("preferences.json");
    let load = |json: &str| {
        fs::write(&file, json).unwrap();
        crate::workspace::Preferences::load_from(&file)
    };
    for json in [
        r#"{"sidebar": {"width": "wide", "collapsed": 3}}"#,
        r#"{"sidebar": {"width": -40}}"#,
        r#"{"sidebar": {"width": 250.5}}"#,
        r#"{"sidebar": {"width": 99999999999}}"#,
        r#"{"sidebar": "narrow"}"#,
        r#"{"sidebar": null}"#,
        r#"{"sidebar": [1, 2]}"#,
    ] {
        let (prefs, error) = load(json);
        assert!(error.is_none(), "{json}: the rest of the file is kept");
        assert_eq!(prefs.app.sidebar.width(), 250., "{json}");
        assert!(!prefs.app.sidebar.collapsed, "{json}");
    }
    // One bad value costs only itself.
    let (prefs, _) = load(r#"{"sidebar": {"width": "x", "collapsed": true}}"#);
    assert!(prefs.app.sidebar.collapsed);
    assert_eq!(prefs.app.sidebar.width(), 250.);
    // Out-of-range numbers are kept but used within 220–600.
    let (prefs, _) = load(r#"{"sidebar": {"width": 0}}"#);
    assert_eq!(prefs.app.sidebar.width(), 220.);
    let (prefs, _) = load(r#"{"sidebar": {"width": 4000}}"#);
    assert_eq!(prefs.app.sidebar.width(), 600.);
    // Round trip.
    let mut prefs = crate::workspace::Preferences::default();
    prefs.app.sidebar.width = 333;
    prefs.app.sidebar.collapsed = true;
    prefs.save_to(&file)?;
    let (back, _) = crate::workspace::Preferences::load_from(&file);
    assert_eq!(back.app.sidebar, prefs.app.sidebar);
    Ok(())
}

/// A stored width out of the limits is drawn clamped, and its handle sits
/// at the clamped edge.
#[test]
fn qa_out_of_range_width_is_drawn_clamped_and_drags_from_there() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("ping", 1)])?;
    let mut h = opened(&root, "ping")?;
    h.app.prefs.app.sidebar.width = 5000;
    h.frames(3);
    // The handle is at 600: a drag from there to 402 sets 404 (x + 2).
    h.drag(pos2(600., 420.), pos2(402., 420.));
    assert!(!h.app.hide_sidebar);
    assert_eq!(h.app.prefs.app.sidebar.width, 404);
    h.app.prefs.app.sidebar.width = 3;
    h.frames(3);
    h.drag(pos2(220., 420.), pos2(298., 420.));
    assert_eq!(h.app.prefs.app.sidebar.width, 300);
    Ok(())
}

// ---- search --------------------------------------------------------

fn marked(title: &str, filter: &str) -> Vec<String> {
    let job =
        crate::sidebar::highlight_job(title, filter, FontId::proportional(13.), Color32::WHITE);
    assert_eq!(job.text, title, "the text is kept whole");
    job.sections
        .iter()
        .filter(|s| s.format.background != Color32::TRANSPARENT)
        .map(|s| job.text[s.byte_range.clone()].to_owned())
        .collect()
}

#[test]
fn qa_highlight_takes_regex_specials_and_cjk_literally() {
    assert_eq!(marked("a+b (v1.0)* [x]", "(v1.0)*"), ["(v1.0)*"]);
    assert_eq!(marked("a+b (v1.0)*", "a+b"), ["a+b"]);
    assert!(marked("aab v100", "a+b").is_empty());
    assert!(marked("anything", ".*").is_empty());
    assert_eq!(marked("$^|\\?", "\\?"), ["\\?"]);
    assert_eq!(marked("获取用户列表 用户", " 用户 "), ["用户", "用户"]);
    assert_eq!(marked("ユーザー取得", "ユーザー"), ["ユーザー"]);
    assert_eq!(marked("Ｕｓｅｒ list", "ｕｓｅｒ"), ["Ｕｓｅｒ"]);
    // Emoji and combining marks stay whole.
    assert_eq!(marked("🚀 Launch 🚀", "🚀"), ["🚀", "🚀"]);
    assert_eq!(marked("café cafe\u{301}", "cafe\u{301}"), ["cafe\u{301}"]);
    // Overlapping candidates: left to right, no overlap (as split()).
    assert_eq!(marked("aaaa", "aa"), ["aa", "aa"]);
    assert_eq!(marked("aaa", "aa"), ["aa"]);
}

/// JavaScript's `u` + `i` RegExp folds case by Unicode simple case
/// folding: σ, ς and Σ all match each other.
#[test]
fn qa_highlight_folds_final_sigma_like_javascript() {
    assert_eq!(marked("ΟΔΟΣ", "οδος"), ["ΟΔΟΣ"]);
}

#[test]
fn qa_search_count_with_regex_specials_cjk_and_folders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[])?;
    for (name, seq) in [("获取用户", 1), ("a+b (v1)", 2), ("plain", 3)] {
        fs::write(
            root.join(format!("{}.bru", fsops::sanitize_name(name))),
            request(name, seq),
        )?;
    }
    let users = folder(&root, "users", 1)?;
    fs::write(users.join("list.bru"), request("list", 1))?;
    let mut h = opened(&root, "plain")?;
    for (filter, count) in [
        ("用户", "1 match"),
        ("(v1)", "1 match"),
        ("a+b", "1 match"),
        (".*", "0 matches"),
        ("[", "0 matches"),
    ] {
        h.app.shell.set_filter(filter);
        h.frames(3);
        assert!(h.shows(count), "{filter}: {:?}", h.painted_texts());
    }
    // A folder row is never counted: "users" finds the request under it
    // (SH-060 path matching) but not the folder itself.
    h.app.shell.set_filter("users");
    h.frames(3);
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    // The matching CJK row is shown with its match marked.
    h.app.shell.set_filter("用户");
    h.frames(3);
    assert!(find_in(&h, "获取用户", in_sidebar).is_some() || h.shows("用户"));
    assert!(find_in(&h, "plain", in_sidebar).is_none());
    Ok(())
}

// ---- shortcuts -----------------------------------------------------

/// Cmd/Ctrl+D clones only from a focused row: typed in the search box or
/// in the URL box it clones nothing.
#[test]
fn qa_clone_shortcut_does_nothing_while_typing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("alpha", 1)])?;
    let alpha = root.join("alpha.bru");
    let mut h = opened(&root, "alpha")?;
    open_row(&mut h, "alpha", &alpha);
    // The row has focus; then the search box takes it.
    h.click_at(row(&h, "alpha"));
    h.frames(2);
    h.app.shell.search();
    h.frames(3);
    h.type_text("al");
    h.frames(2);
    h.key(Key::D, primary());
    h.frames(5);
    // The URL box.
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    let at = h.wait_for(&url);
    h.click_at(at.center());
    h.frames(2);
    h.key(Key::D, primary());
    h.frames(5);
    let names: Vec<_> = fs::read_dir(&root)?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!names.iter().any(|n| n.contains("copy")), "{names:?}");
    assert!(h.app.dialog.is_none() && h.app.side_state.dialog.is_none());
    Ok(())
}

/// Each B19 dialog holds the global shortcuts and the focused row's
/// shortcuts: nothing saves, opens Preferences, closes a tab, clones or
/// replaces the dialog while it is up.
#[test]
fn qa_b19_dialogs_hold_global_and_row_shortcuts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("alpha", 1), ("beta", 2)])?;
    let legacy = folder(&root, "legacy", 3)?;
    let alpha = root.join("alpha.bru");
    let mut h = opened(&root, "legacy")?;
    open_row(&mut h, "alpha", &alpha);
    edit_active(&mut h, "http://example.test/draft");
    let kinds = ["ignore", "delete", "clone"];
    for kind in kinds {
        // Focus the collection row, then open the dialog.
        h.click_at(row(&h, "api"));
        h.frames(2);
        let ctx = h.ctx.clone();
        match kind {
            "ignore" => {
                h.app
                    .item_command(&ctx, crate::sidebar::Command::Ignore, legacy.clone(), true)
            }
            "delete" => {
                h.app.side_state.dialog = Some(sidebar_ops::SidebarDialog::DeleteMany {
                    entries: vec![(root.clone(), root.join("beta.bru"), false, "beta".into())],
                })
            }
            _ => h.app.clone_collection_dialog(),
        }
        h.frames(3);
        assert!(h.app.modal_open(), "{kind}");
        let which = |h: &Harness| match &h.app.side_state.dialog {
            Some(sidebar_ops::SidebarDialog::Ignore { .. }) => "ignore",
            Some(sidebar_ops::SidebarDialog::DeleteMany { .. }) => "delete",
            Some(sidebar_ops::SidebarDialog::CloneCollection { .. }) => "clone",
            None => "none",
        };
        let tabs = h.app.c.tabs.len();
        let before = fs::read_to_string(&alpha)?;
        for key in [Key::S, Key::Comma, Key::W, Key::D, Key::R, Key::N, Key::T] {
            h.key(key, primary());
            h.frames(2);
            assert_eq!(which(&h), kind, "{kind}: Ctrl+{key:?} changed the dialog");
        }
        h.frames(3);
        assert_eq!(fs::read_to_string(&alpha)?, before, "{kind}: saved");
        assert!(h.app.c.page != Page::Preferences, "{kind}");
        assert_eq!(h.app.c.tabs.len(), tabs, "{kind}: tabs changed");
        assert!(h.app.dialog.is_none(), "{kind}: another dialog opened");
        assert!(root.join("beta.bru").is_file() && legacy.is_dir());
        // Escape closes it.
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(3);
        assert_eq!(which(&h), "none", "{kind}: Escape");
    }
    assert!(h.app.c.tabs.iter().any(|t| t.dirty));
    assert!(fs::read_dir(dir.path())?.count() == 1, "no clone was made");
    Ok(())
}

/// Escape that closes a dialog belongs to the dialog: the search box and
/// its text stay.
#[test]
fn qa_escape_closing_a_dialog_keeps_the_search() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("alpha", 1)])?;
    let legacy = folder(&root, "legacy", 2)?;
    fs::write(legacy.join("x.bru"), request("x", 1))?;
    let mut h = opened(&root, "alpha")?;
    h.app.shell.search();
    h.app.shell.set_filter("alp");
    h.frames(3);
    assert!(h.shows("1 match"));
    let ctx = h.ctx.clone();
    h.app
        .item_command(&ctx, crate::sidebar::Command::Ignore, legacy.clone(), true);
    h.wait_for("Ignore Folder");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert!(h.app.side_state.dialog.is_none());
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    Ok(())
}

/// The bulk menu's labels and order (Bruno's BulkActionsDropdown) for a
/// folder and a request: "Collapse Selected"/"Expand Selected", then
/// "Delete".
#[test]
fn qa_bulk_menu_labels_and_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), &[("alpha", 1)])?;
    let f = folder(&root, "fold", 1)?;
    fs::write(f.join("x.bru"), request("x", 1))?;
    let mut h = opened(&root, "fold")?;
    h.click_held(row(&h, "fold"), primary());
    h.click_held(row(&h, "alpha"), primary());
    let at = row(&h, "alpha");
    h.click_with(at, PointerButton::Secondary);
    let expand = h.wait_for("Expand Selected");
    let delete = h
        .painted
        .iter()
        .filter(|(t, _)| t == "Delete")
        .map(|(_, r)| *r)
        .next()
        .expect("Delete");
    assert!(expand.center().y < delete.center().y);
    assert!(!h.shows("Remove Selected"));
    Ok(())
}
