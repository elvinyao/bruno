//! B22 QA: API Spec files and workspace.yml entries (apispec.rs).
use super::*;
use std::fs;

const PETS: &str = "openapi: 3.0.0\ninfo:\n  title: Pets\n  version: 1.0.0\npaths:\n  /pets:\n    get:\n      summary: List pets\n";

fn workspace() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Team")).unwrap();
    (dir, ws)
}

fn listed(ws: &Path) -> Vec<(String, PathBuf)> {
    list(ws).0.into_iter().map(|s| (s.name, s.path)).collect()
}

#[test]
fn qa_create_never_replaces_and_refuses_paths_in_the_name() {
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    // Same name again: refused, the file keeps its bytes.
    fs::write(&path, "mine").unwrap();
    assert!(create(&ws, "pets.yaml", &loc, PETS).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
    // A name that holds a folder or climbs out.
    for bad in ["../x.yaml", "a/b.yaml", "/abs.yaml", "x.txt", ""] {
        assert!(create(&ws, bad, &loc, PETS).is_err(), "{bad}");
    }
    assert!(!ws.join("x.yaml").exists());
    assert_eq!(listed(&ws).len(), 1);
}

#[test]
fn qa_clone_with_a_clashing_name_keeps_the_existing_file() {
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let src = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    fs::write(loc.join("Copy.yaml"), "keep").unwrap();
    assert!(clone(&ws, &src, "Copy", &loc).is_err());
    assert_eq!(fs::read_to_string(loc.join("Copy.yaml")).unwrap(), "keep");
    assert_eq!(listed(&ws).len(), 1);
    // Names that sanitize to nothing or hold control characters.
    for bad in ["", "   ", "a\nb", "\u{7f}"] {
        assert!(clone(&ws, &src, bad, &loc).is_err(), "{bad:?}");
    }
}

#[test]
fn qa_clone_outside_the_workspace_lists_an_absolute_path_that_resolves() {
    let (d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let src = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    let outside = d.path().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    let copy = clone(&ws, &src, "Far", &outside).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), fs::read(&src).unwrap());
    let specs = listed(&ws);
    assert!(
        specs.iter().any(|(n, p)| n == "Far" && p == &copy),
        "{specs:?}"
    );
}

#[test]
fn qa_clone_of_an_unlisted_spec_is_refused_as_bruno_does() {
    // Bruno's cloneApiSpec runs assertKnownApiSpec on the source.
    let (d, ws) = workspace();
    let stray = d.path().join("stray.yaml");
    fs::write(&stray, PETS).unwrap();
    let loc = default_location(&ws, false, "").unwrap();
    let result = clone(&ws, &stray, "Copy", &loc);
    assert!(result.is_err(), "an unlisted source was cloned");
}

#[test]
fn qa_rename_changes_only_the_name() {
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    crate::workspaces::rename_spec(&ws, &path, "  Animals  ").unwrap();
    assert_eq!(listed(&ws), [("Animals".to_owned(), path.clone())]);
    assert_eq!(fs::read_to_string(&path).unwrap(), PETS);
    assert!(crate::workspaces::rename_spec(&ws, &path, " ").is_err());
    assert!(crate::workspaces::rename_spec(&ws, &path, "a\tb").is_err());
    assert!(crate::workspaces::rename_spec(&ws, &ws.join("nope.yaml"), "x").is_err());
}

#[test]
fn qa_remove_unlists_and_keeps_the_file() {
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    assert!(crate::workspaces::remove_spec(&ws, &path).unwrap());
    assert!(listed(&ws).is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), PETS);
}

#[test]
fn qa_delete_of_a_spec_whose_file_is_already_gone_unlists_it() {
    // Bruno: fs.rm(target, { force: true }) succeeds on a missing file and
    // the entry is removed from workspace.yml.
    let (d, ws) = workspace();
    let trash = d.path().join("trash");
    fs::create_dir_all(&trash).unwrap();
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash));
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &loc, PETS).unwrap();
    fs::remove_file(&path).unwrap();
    let result = delete(&ws, &path);
    assert!(result.is_ok(), "{result:?}");
    assert!(listed(&ws).is_empty());
}

#[test]
fn qa_delete_of_an_unlisted_file_is_refused_and_the_file_stays() {
    let (d, ws) = workspace();
    let trash = d.path().join("trash");
    fs::create_dir_all(&trash).unwrap();
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash));
    let stray = d.path().join("stray.yaml");
    fs::write(&stray, PETS).unwrap();
    assert!(delete(&ws, &stray).is_err());
    assert!(stray.is_file());
}

#[test]
fn qa_workspace_yml_keeps_its_collections_and_other_specs() {
    let (d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let a = create(&ws, "a.yaml", &loc, PETS).unwrap();
    let b = create(
        &ws,
        "b.json",
        &loc,
        "{\"openapi\":\"3.0.0\",\"info\":{\"title\":\"B\"}}",
    )
    .unwrap();
    let outside = d.path().join("o");
    fs::create_dir_all(&outside).unwrap();
    let c = clone(&ws, &a, "C", &outside).unwrap();
    crate::workspaces::remove_spec(&ws, &b).unwrap();
    let names: Vec<String> = listed(&ws).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["Pets", "C"]);
    assert!(listed(&ws).iter().any(|(_, p)| p == &c));
    // Opening a listed file again does not add a second entry.
    open_file(&ws, &a).unwrap();
    assert_eq!(listed(&ws).len(), 2);
}

#[test]
fn qa_outline_keeps_file_order_for_yaml_and_json() {
    let yaml = "openapi: 3.0.0\ninfo:\n  title: T\n  version: 2\npaths:\n  /z:\n    post: {summary: zp}\n    get: {summary: zg}\n  /a:\n    delete: {}\n    x-ext: {}\n    parameters: []\n";
    let Outline {
        title,
        version,
        ops,
        ..
    } = outline(yaml).unwrap();
    assert_eq!((title.as_str(), version.as_str()), ("T", "2"));
    let got: Vec<(String, String)> = ops
        .iter()
        .map(|o| (o.method.clone(), o.path.clone()))
        .collect();
    assert_eq!(
        got,
        [
            ("POST".into(), "/z".into()),
            ("GET".into(), "/z".into()),
            ("DELETE".into(), "/a".into())
        ]
    );
    let json = r#"{"openapi":"3.1.0","info":{"title":"J","version":"1"},"paths":{"/z":{"put":{}},"/a":{"get":{}}}}"#;
    let ops = outline(json).unwrap().ops;
    assert_eq!(ops[0].path, "/z");
    assert_eq!(outline("").unwrap_err(), PREVIEW_EMPTY);
    assert_eq!(outline("{ nope").unwrap_err(), PREVIEW_INVALID);
    assert_eq!(outline("a: 1").unwrap_err(), PREVIEW_NOT_OPENAPI);
}

/// A spec of `n` paths, each with three operations.
pub(crate) fn big_spec(n: usize) -> String {
    let mut s = String::from("openapi: 3.0.0\ninfo:\n  title: Big\n  version: 1.0.0\npaths:\n");
    for i in 0..n {
        s.push_str(&format!(
            "  /items/{i}:\n    get:\n      summary: Get item {i}\n      responses:\n        '200':\n          description: ok\n          content:\n            application/json:\n              schema:\n                type: object\n                properties:\n                  id: {{type: integer}}\n                  name: {{type: string}}\n    put:\n      summary: Put {i}\n    delete:\n      summary: Delete {i}\n"
        ));
    }
    s
}

#[test]
fn qa_outline_of_a_large_spec_fits_in_a_frame() {
    // The page asks for the outline on every frame: a large spec is parsed
    // once, off the UI thread, and later frames read the cached result.
    let text = big_spec(3000);
    assert!(text.len() > ui::INLINE_OUTLINE_BYTES);
    let (_d, ws) = workspace();
    let loc = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "big.yaml", &loc, &text).unwrap();
    let ctx = eframe::egui::Context::default();
    let mut specs = ApiSpecs::default();
    specs.refresh(&ctx, &ws);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !specs.files.contains_key(&path) {
        assert!(std::time::Instant::now() < deadline, "the list");
        specs.tick(&ctx, &ws);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The first frame starts the parse and returns at once.
    let start = std::time::Instant::now();
    assert!(specs.outline_for(&ctx, &path).is_none());
    assert!(
        start.elapsed() < crate::test_time::scaled(std::time::Duration::from_millis(16)),
        "{:?}",
        start.elapsed()
    );
    while specs.outline_for(&ctx, &path).is_none() {
        assert!(std::time::Instant::now() < deadline, "the outline");
        specs.tick(&ctx, &ws);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Every later frame: no parse, no copy.
    let jobs = specs.jobs;
    let start = std::time::Instant::now();
    for _ in 0..100 {
        let outline = specs.outline_for(&ctx, &path).unwrap().as_ref().unwrap();
        assert_eq!(outline.ops.len(), 9000);
    }
    let took = start.elapsed();
    assert_eq!(specs.jobs, jobs, "a parse was started again");
    assert!(
        took < crate::test_time::scaled(std::time::Duration::from_millis(16)),
        "{} KB spec: 100 frames took {took:?}",
        text.len() / 1024
    );
}
