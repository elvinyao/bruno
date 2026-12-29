//! B22 rework: API Spec reads, saves, deletes and the page's watcher.
use super::*;
use eframe::egui;
use std::fs;
use std::time::{Duration, Instant};

const PETS: &str = "openapi: 3.0.0\ninfo:\n  title: Pets\n  version: 1.0.0\nservers:\n  - url: https://api.test/v1\n    description: Production\n  - url: http://127.0.0.1:9\npaths:\n  /pets:\n    get:\n      summary: List pets\n";

fn workspace() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Team")).unwrap();
    (dir, ws)
}

fn with_trash(dir: &Path) -> PathBuf {
    let trash = dir.join("trash");
    fs::create_dir_all(&trash).unwrap();
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash.clone()));
    trash
}

#[test]
fn the_outline_lists_the_servers() {
    let outline = outline(PETS).unwrap();
    assert_eq!(
        outline.servers,
        [
            ("https://api.test/v1".to_owned(), "Production".to_owned()),
            ("http://127.0.0.1:9".to_owned(), String::new())
        ]
    );
    assert_eq!(outline.ops.len(), 1);
}

#[test]
fn delete_never_trashes_a_folder_a_listed_entry_points_at() {
    let (d, ws) = workspace();
    let trash = with_trash(d.path());
    let folder = ws.join("apispec").join("folder.yaml");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    crate::workspaces::add_spec(&ws, "Folder", &folder).unwrap();
    let error = delete(&ws, &folder).unwrap_err().to_string();
    assert!(error.contains("is not a file"), "{error}");
    assert_eq!(fs::read_to_string(folder.join("keep.txt")).unwrap(), "keep");
    assert!(crate::workspaces::has_spec(&ws, &folder));
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 0);
    // An entry without a spec's extension is refused before the disk.
    let other = ws.join("notes");
    fs::create_dir_all(&other).unwrap();
    crate::workspaces::add_spec(&ws, "Notes", &other).unwrap();
    assert!(delete(&ws, &other).is_err());
    assert!(other.is_dir());
}

#[cfg(unix)]
#[test]
fn delete_refuses_a_listed_link_and_keeps_its_target() {
    let (d, ws) = workspace();
    let trash = with_trash(d.path());
    let target = d.path().join("real.yaml");
    fs::write(&target, PETS).unwrap();
    let link = ws.join("link.yaml");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    crate::workspaces::add_spec(&ws, "Link", &link).unwrap();
    assert!(delete(&ws, &link).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), PETS);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 0);
}

#[test]
fn reads_refuse_folders_and_files_over_the_cap() {
    let (d, ws) = workspace();
    let folder = ws.join("dir.yaml");
    fs::create_dir_all(&folder).unwrap();
    crate::workspaces::add_spec(&ws, "Dir", &folder).unwrap();
    let big = d.path().join("big.yaml");
    fs::File::create(&big)
        .unwrap()
        .set_len(MAX_SPEC_BYTES + 1)
        .unwrap();
    crate::workspaces::add_spec(&ws, "Big", &big).unwrap();
    let (_, files) = list(&ws);
    assert!(files[&folder]
        .as_ref()
        .unwrap_err()
        .contains("is not a file"));
    assert!(files[&big].as_ref().unwrap_err().contains("larger than"));
    assert!(read_spec(&big).is_err());
    // Opening such a file lists nothing.
    let other = d.path().join("dir2.json");
    fs::create_dir_all(&other).unwrap();
    assert!(open_file(&ws, &other).is_err());
    assert!(!crate::workspaces::has_spec(&ws, &other));
}

#[cfg(unix)]
#[test]
fn a_listed_device_is_refused_at_once() {
    let (_d, ws) = workspace();
    let zero = PathBuf::from("/dev/zero");
    crate::workspaces::add_spec(&ws, "Zero", &zero).unwrap();
    let start = Instant::now();
    let (_, files) = list(&ws);
    assert!(files[&zero].is_err());
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(read_spec(&zero).is_err());
}

#[test]
fn save_refuses_a_file_changed_on_disk_and_keeps_it() {
    let (d, _ws) = workspace();
    let path = d.path().join("pets.yaml");
    fs::write(&path, PETS).unwrap();
    save(&path, Some(PETS), "openapi: 3.0.1\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "openapi: 3.0.1\n");
    // Someone else wrote the file since it was read.
    fs::write(&path, "theirs").unwrap();
    let error = save(&path, Some("openapi: 3.0.1\n"), "mine").unwrap_err();
    assert!(is_stale(&error), "{error:#}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
    // A file that is gone is not made again from a stale read.
    fs::remove_file(&path).unwrap();
    assert!(is_stale(&save(&path, Some("theirs"), "mine").unwrap_err()));
    assert!(!path.exists());
    // A folder is never replaced.
    let folder = d.path().join("dir.yaml");
    fs::create_dir_all(&folder).unwrap();
    assert!(save(&folder, None, "x").is_err());
    assert!(folder.is_dir());
}

#[cfg(unix)]
#[test]
fn save_writes_through_a_link_and_keeps_it() {
    let (d, _ws) = workspace();
    let target = d.path().join("real.yaml");
    fs::write(&target, PETS).unwrap();
    let link = d.path().join("link.yaml");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    save(&link, Some(PETS), "openapi: 3.1.0\n").unwrap();
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "openapi: 3.1.0\n");
}

/// One frame of the section's bookkeeping, with the window focused or not.
fn tick(ctx: &egui::Context, specs: &mut ApiSpecs, ws: &Path, focused: bool) {
    let input = egui::RawInput {
        focused,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| specs.tick(ctx, ws));
}

fn until(
    ctx: &egui::Context,
    specs: &mut ApiSpecs,
    ws: &Path,
    what: &str,
    done: impl Fn(&ApiSpecs) -> bool,
) {
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(20));
    while !done(specs) {
        assert!(Instant::now() < deadline, "waiting for {what}");
        tick(ctx, specs, ws, true);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn raw(specs: &ApiSpecs, path: &Path) -> Option<String> {
    specs.files.get(path).and_then(|l| l.raw.clone().ok())
}

#[test]
fn an_external_edit_shows_up_when_the_window_gets_focus() {
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    let ctx = egui::Context::default();
    let mut specs = ApiSpecs::default();
    until(&ctx, &mut specs, &ws, "the list", |s| {
        s.jobs == 0 && raw(s, &path).as_deref() == Some(PETS)
    });
    let generation = specs.files[&path].generation;
    assert!(specs.outline_for(&ctx, &path).is_some());
    let changed = PETS.replace("title: Pets", "title: Cats");
    fs::write(&path, &changed).unwrap();
    // Away and back: the file is read again.
    tick(&ctx, &mut specs, &ws, false);
    until(&ctx, &mut specs, &ws, "the edit", |s| {
        s.jobs == 0 && raw(s, &path).as_deref() == Some(changed.as_str())
    });
    assert_ne!(specs.files[&path].generation, generation);
    let outline = specs.outline_for(&ctx, &path).unwrap().as_ref().unwrap();
    assert_eq!(outline.title, "Cats");
}

#[test]
fn a_save_over_an_external_edit_asks_for_a_second_save() {
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    let ctx = egui::Context::default();
    let mut specs = ApiSpecs::default();
    until(&ctx, &mut specs, &ws, "the list", |s| {
        s.jobs == 0 && raw(s, &path).is_some()
    });
    let mine = format!("{PETS}# mine\n");
    specs.files.get_mut(&path).unwrap().draft = Some(mine.clone());
    fs::write(&path, "theirs: 1\n").unwrap();
    // The rescan sees their edit; the draft stays.
    tick(&ctx, &mut specs, &ws, false);
    until(&ctx, &mut specs, &ws, "their edit", |s| {
        s.jobs == 0 && raw(s, &path).as_deref() == Some("theirs: 1\n")
    });
    assert!(specs.dirty(&path));
    specs.save(&ctx, &path);
    until(&ctx, &mut specs, &ws, "the refused save", |s| {
        s.toasts.iter().any(|(_, t)| t == CHANGED_ON_DISK)
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs: 1\n");
    assert!(specs.dirty(&path));
    until(&ctx, &mut specs, &ws, "the rescan", |s| s.jobs == 0);
    // Saving again replaces their edit, as asked.
    specs.toasts.clear();
    specs.save(&ctx, &path);
    until(&ctx, &mut specs, &ws, "the save", |s| {
        s.jobs == 0 && !s.toasts.is_empty()
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), mine);
    assert!(!specs.dirty(&path));
}
