//! QA tests for batch B1 sidebar file operations. Each test runs against both
//! a Bruno (`.bru`) and an OpenCollection (`.yml`) collection where the
//! operation applies to both. A test marked `#[ignore]` asserts Electron
//! behaviour that the port deliberately does not follow; its reason says why.
use super::*;
use crate::workspace::Tree;

const FORMATS: [Format; 2] = [Format::Bru, Format::Yml];

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    ext: &'static str,
}

fn fixture(format: Format) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    match format {
        Format::Bru => fs::write(
            tmp.path().join("bruno.json"),
            "{\n  \"version\": \"1\",\n  \"name\": \"API\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\"\n  ]\n}\n",
        )
        .unwrap(),
        Format::Yml => fs::write(
            tmp.path().join("opencollection.yml"),
            "# top comment\nopencollection: 1.0.0\ninfo:\n  name: API\n  summary: kept\nconfig:\n  proxy: false\n",
        )
        .unwrap(),
    }
    let root = tmp.path().canonicalize().unwrap();
    Fixture {
        _tmp: tmp,
        root,
        ext: format.extension(),
    }
}

fn request(f: &Fixture, dir: &Path, name: &str) -> PathBuf {
    create_request(
        &f.root,
        dir,
        name,
        &sanitize_name(name),
        RequestKind::Http,
        "POST",
        "https://example.com/users",
    )
    .unwrap()
}

fn folder(f: &Fixture, parent: &Path, name: &str) -> PathBuf {
    create_folder(&f.root, parent, name, &sanitize_name(name)).unwrap()
}

fn seq_of(path: &Path) -> Option<u64> {
    let text = fs::read_to_string(path).unwrap();
    text.lines()
        .find_map(|l| l.trim().strip_prefix("seq:"))
        .and_then(|v| v.trim().parse().ok())
}

fn folder_file_of(dir: &Path, ext: &str) -> PathBuf {
    dir.join(format!("folder.{ext}"))
}

fn titles_in(tree: &Tree, dir: &Path) -> Vec<String> {
    tree.rows
        .iter()
        .filter(|r| r.path.parent() == Some(dir))
        .map(|r| r.title.clone())
        .collect()
}

/// What App::paste and App's one-click Clone do: the next free "copy" display
/// name among the destination's sidebar titles, then a unique file name.
fn paste(f: &Fixture, source: &Path, dir: &Path) -> PathBuf {
    let tree = Tree::scan(&f.root).unwrap();
    let title = tree
        .rows
        .iter()
        .find(|r| r.path == source)
        .map(|r| r.title.clone())
        .unwrap();
    let name = next_copy_name(&title, &titles_in(&tree, dir));
    copy_item(&f.root, source, dir, &name, Target::Unique).unwrap()
}

// ---------------------------------------------------------------- names

#[test]
fn sanitize_matches_common_sanitize_name() {
    // Expected values are what @usebruno/common sanitizeName returns.
    let cases = [
        (r#"a<b>c:d"e/f\g|h?i*j"#, "a-b-c-d-e-f-g-h-i-j"),
        ("   leading", "leading"),
        ("--x", "x"),
        (" - x", "x"),
        ("x. . ", "x"),
        ("trailing...", "trailing"),
        ("in.ner.dots", "in.ner.dots"),
        ("tab\there", "tab-here"),
        ("nul\u{0}x", "nul-x"),
        ("名前/テスト", "名前-テスト"),
        ("用户 列表", "用户 列表"),
        ("ユーザー一覧", "ユーザー一覧"),
        ("/", ""),
        ("", ""),
        ("-/-", ""),
        ("a\u{3000}", "a"), // ideographic space is \s in JS
    ];
    for (input, expected) in cases {
        assert_eq!(sanitize_name(input), expected, "sanitize_name({input:?})");
    }
}

#[test]
fn name_errors_match_common_validate_name_error() {
    let special = |c: &str| {
        format!("Special characters aren't allowed in the name. Invalid character '{c}'.")
    };
    let cases: Vec<(&str, Option<String>)> = vec![
        ("ok name", None),
        ("ユーザー取得", None),
        ("获取 用户", None),
        ("a", None),
        ("x.y", None),
        ("CON.txt", None),
        ("COM10", None),
        ("", Some("Name cannot be empty.".into())),
        ("con", Some("Name cannot be a reserved device name.".into())),
        (
            "Lpt0",
            Some("Name cannot be a reserved device name.".into()),
        ),
        ("AUX", Some("Name cannot be a reserved device name.".into())),
        ("a/b", Some(special("/"))),
        ("a\\b", Some(special("\\"))),
        ("a:b", Some(special(":"))),
        ("a*b?", Some(special("*"))),
        ("a\"b", Some(special("\""))),
        ("a<b", Some(special("<"))),
        ("a>b", Some(special(">"))),
        ("a|b", Some(special("|"))),
        ("a?", Some(special("?"))),
        ("/a/", Some(special("/"))),
        (" x", Some(special(" "))),
        ("x ", Some(special(" "))),
        ("-x", Some(special("-"))),
        ("-", Some(special("-"))),
        ("x.", Some(special("."))),
        (".", Some(special("."))),
        ("..", Some(special("."))),
        ("a\tb", Some(special("\t"))),
    ];
    for (input, expected) in cases {
        assert_eq!(name_error(input), expected, "name_error({input:?})");
    }
    assert!(name_error(&"a".repeat(255)).is_none());
    assert_eq!(
        name_error(&"a".repeat(256)).as_deref(),
        Some("Name cannot exceed 255 characters.")
    );
    // 255 CJK characters are within the limit in JS (one UTF-16 unit each).
    assert!(name_error(&"名".repeat(255)).is_none());
}

#[test]
fn name_length_counts_utf16_units_like_js() {
    assert!(name_error(&"😀".repeat(128)).is_some());
}

#[test]
fn filename_errors_cover_reserved_and_required() {
    assert_eq!(
        filename_error("", false, true).as_deref(),
        Some("filename is required")
    );
    assert_eq!(
        filename_error("   ", true, true).as_deref(),
        Some("foldername is required")
    );
    // Yup .trim() validates the trimmed value.
    assert!(filename_error("  padded  ", false, false).is_none());
    for reserved in ["collection", "folder"] {
        assert!(filename_error(reserved, false, false)
            .unwrap()
            .contains("reserved"));
    }
    assert!(filename_error("Collection", false, false).is_none());
    assert!(filename_error("ENVIRONMENTS", true, true).is_some());
    assert!(filename_error("environments", false, true).is_none());
}

#[test]
fn root_folder_name_containing_environments_is_reserved_like_js() {
    // NewFolder/index.js: !value.trim().toLowerCase().includes('environments')
    assert!(filename_error("My Environments", true, true).is_some());
}

#[test]
fn folder_rename_to_reserved_name_is_rejected_like_js() {
    // CloneCollectionItem / RenameCollectionItem apply 'not-reserved' to every item type.
    assert!(filename_error("folder", true, false).is_some());
    assert!(filename_error("collection", true, false).is_some());
}

#[test]
fn display_name_rules() {
    assert!(display_name_error("A: b / c ? *").is_none());
    assert!(display_name_error("名前").is_none());
    assert!(display_name_error("").is_some());
    assert!(display_name_error("a\nb").is_some());
    assert!(display_name_error("a\rb").is_some());
    assert!(display_name_error(&"x".repeat(255)).is_none());
    assert!(display_name_error(&"x".repeat(256)).is_some());
}

#[test]
fn copy_names_match_common_next_copy_name() {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(next_copy_name("A", &[]), "A copy");
    assert_eq!(next_copy_name("A", &names(&["A copy"])), "A copy 2");
    assert_eq!(
        next_copy_name("A copy 2", &names(&["A", "A copy", "A copy 2"])),
        "A copy 3"
    );
    // A gap is reused.
    assert_eq!(
        next_copy_name("A", &names(&["A copy", "A copy 3"])),
        "A copy 2"
    );
    assert_eq!(next_copy_name("A copy copy", &[]), "A copy");
    assert_eq!(next_copy_name("A copy 2 copy", &[]), "A copy");
    assert_eq!(next_copy_name("Item 2", &[]), "Item 2 copy");
    assert_eq!(next_copy_name("A copy2", &[]), "A copy2 copy");
    assert_eq!(next_copy_name("A copy 0", &[]), "A copy");
    // Only ASCII digits count, like JS \d.
    assert_eq!(next_copy_name("A copy ２", &[]), "A copy ２ copy");
    assert_eq!(next_copy_name(" copy", &[]), " copy copy");
    assert_eq!(
        next_copy_name("ログイン", &names(&["ログイン copy"])),
        "ログイン copy 2"
    );
    assert_eq!(strip_copy_suffix("用户 copy 12 copy"), "用户");
    assert_eq!(strip_copy_suffix("x Copy"), "x Copy");
}

// ------------------------------------------------------------- creating

#[test]
fn create_request_with_unicode_and_special_display_names() {
    for format in FORMATS {
        let f = fixture(format);
        for (name, file) in [
            ("ユーザー取得", "ユーザー取得"),
            ("获取用户", "获取用户"),
            ("Users: create {id}", "Users- create {id}"),
            ("a # b", "a # b"),
            ("'quoted' \"name\"", "'quoted' -name-"),
            ("😀 emoji", "😀 emoji"),
        ] {
            let path = create_request(
                &f.root,
                &f.root,
                name,
                &sanitize_name(name),
                RequestKind::Http,
                "GET",
                "",
            )
            .unwrap();
            assert_eq!(path, f.root.join(format!("{file}.{}", f.ext)));
            assert_eq!(Document::open(&path).unwrap().request.name, name);
        }
        let tree = Tree::scan(&f.root).unwrap();
        assert!(tree.rows.iter().any(|r| r.title == "ユーザー取得"));
    }
}

#[test]
fn create_request_rejects_invalid_filenames_without_writing() {
    for format in FORMATS {
        let f = fixture(format);
        for bad in [
            "a/b",
            "a\\b",
            "a:b",
            "a*b",
            "a?b",
            "a\"b",
            "a<b",
            "a>b",
            "a|b",
            "con",
            "-x",
            "x.",
            "..",
            "../evil",
            "folder",
            "collection",
            "",
        ] {
            let result =
                create_request(&f.root, &f.root, "Name", bad, RequestKind::Http, "GET", "");
            assert!(result.is_err(), "{bad:?} was accepted in {format:?}");
        }
        assert!(create_request(&f.root, &f.root, " ", "ok", RequestKind::Http, "GET", "").is_err());
        let entries: Vec<_> = fs::read_dir(&f.root).unwrap().collect();
        assert_eq!(entries.len(), 1, "only the collection file remains");
        assert!(!f.root.parent().unwrap().join("evil.bru").exists());
    }
}

#[test]
fn create_request_trims_filename_and_sets_sequence_after_siblings() {
    for format in FORMATS {
        let f = fixture(format);
        fs::create_dir(f.root.join("environments")).unwrap();
        fs::create_dir(f.root.join(".git")).unwrap();
        fs::write(f.root.join("notes.txt"), "x").unwrap();
        let first = create_request(
            &f.root,
            &f.root,
            "First",
            "  padded  ",
            RequestKind::Http,
            "TRACE",
            "",
        )
        .unwrap();
        assert_eq!(first, f.root.join(format!("padded.{}", f.ext)));
        // environments, dot folders and other files are not siblings.
        assert_eq!(seq_of(&first), Some(1));
        let users = folder(&f, &f.root, "Users");
        assert_eq!(seq_of(&folder_file_of(&users, f.ext)), Some(2));
        let third = request(&f, &f.root, "Third");
        // JS: seq = folders + requests + 1.
        assert_eq!(seq_of(&third), Some(3));
        let inner = request(&f, &users, "Inner");
        assert_eq!(seq_of(&inner), Some(1));
        let doc = Document::open(&first).unwrap();
        assert_eq!(doc.request.method, "TRACE");
        assert_eq!(doc.request.auth_type, "inherit");
    }
}

#[test]
fn create_request_never_replaces_an_existing_file() {
    for format in FORMATS {
        let f = fixture(format);
        let path = request(&f, &f.root, "Users");
        let before = fs::read_to_string(&path).unwrap();
        let again = create_request(
            &f.root,
            &f.root,
            "Other",
            "Users",
            RequestKind::Http,
            "GET",
            "",
        );
        // Like Electron's writeFileUnique: a numbered name, nothing replaced.
        assert_eq!(again.unwrap(), f.root.join(format!("Users 1.{}", f.ext)));
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }
}

#[test]
fn create_request_suffixes_taken_filename_like_js() {
    for format in FORMATS {
        let f = fixture(format);
        request(&f, &f.root, "Users");
        let path = create_request(
            &f.root,
            &f.root,
            "Users",
            "Users",
            RequestKind::Http,
            "GET",
            "",
        )
        .unwrap();
        assert_eq!(path, f.root.join(format!("Users 1.{}", f.ext)));
    }
}

#[test]
fn create_request_with_252_char_filename_like_js() {
    let f = fixture(Format::Bru);
    let long = "a".repeat(252);
    let path = create_request(
        &f.root,
        &f.root,
        "Long",
        &long,
        RequestKind::Http,
        "GET",
        "",
    );
    assert!(path.is_ok(), "{path:?}");
}

#[test]
fn graphql_requests_are_post() {
    for format in FORMATS {
        let f = fixture(format);
        let path = create_request(
            &f.root,
            &f.root,
            "Q",
            "q",
            RequestKind::Graphql,
            "TRACE",
            "",
        )
        .unwrap();
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.request.body_type, "graphql");
        assert_eq!(doc.request.method, "POST");
    }
}

#[test]
fn create_folder_writes_folder_file_and_rejects_bad_names() {
    for format in FORMATS {
        let f = fixture(format);
        let dir = create_folder(&f.root, &f.root, "ユーザー", "ユーザー").unwrap();
        let file = folder_file_of(&dir, f.ext);
        assert!(file.is_file());
        assert_eq!(seq_of(&file), Some(1));
        let tree = Tree::scan(&f.root).unwrap();
        assert_eq!(titles_in(&tree, &f.root), ["ユーザー"]);
        // Empty Bruno folders stay visible.
        assert!(tree.rows.iter().any(|r| r.path == dir && r.directory));
        let text = fs::read_to_string(&file).unwrap();
        if format == Format::Bru {
            assert_eq!(
                text,
                "meta {\n  name: ユーザー\n  seq: 1\n}\n\nauth {\n  mode: inherit\n}\n"
            );
        } else {
            let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
            assert_eq!(value["info"]["name"].as_str(), Some("ユーザー"));
            assert_eq!(value["info"]["type"].as_str(), Some("folder"));
            assert_eq!(value["request"]["auth"].as_str(), Some("inherit"));
        }
        // A display name that YAML or Bru would misread still round-trips.
        let tricky = create_folder(&f.root, &f.root, "a: b # c", "tricky").unwrap();
        let tree = Tree::scan(&f.root).unwrap();
        assert!(tree
            .rows
            .iter()
            .any(|r| r.path == tricky && r.title == "a: b # c"));
        for bad in ["", "   ", "con", "environments", "Environments"] {
            assert!(
                create_folder(&f.root, &f.root, "X", bad).is_err(),
                "{bad:?} accepted"
            );
        }
        // Not reserved below the root.
        assert!(create_folder(&f.root, &dir, "Env", "environments").is_ok());
        // Typed characters are sanitized in the directory name.
        let sanitized = create_folder(&f.root, &f.root, "A/B", " A/B ").unwrap();
        assert_eq!(sanitized, f.root.join("A-B"));
        // A taken name is numbered (mkdirUnique).
        let numbered = create_folder(&f.root, &f.root, "X", "ユーザー").unwrap();
        assert_eq!(numbered, f.root.join("ユーザー 1"));
        assert!(create_folder(&f.root, &f.root, "X", "..").is_err());
    }
}

#[test]
fn create_folder_suffixes_taken_name_like_js() {
    let f = fixture(Format::Bru);
    folder(&f, &f.root, "Users");
    let second = create_folder(&f.root, &f.root, "Users", "Users").unwrap();
    assert_eq!(second, f.root.join("Users 1"));
}

#[test]
fn paths_outside_the_collection_are_rejected() {
    for format in FORMATS {
        let f = fixture(format);
        let outside = tempfile::tempdir().unwrap();
        let outside = outside.path().canonicalize().unwrap();
        assert!(create_request(&f.root, &outside, "X", "x", RequestKind::Http, "GET", "").is_err());
        assert!(create_folder(&f.root, &outside, "X", "x").is_err());
        let source = request(&f, &f.root, "Users");
        assert!(copy_item(&f.root, &source, &outside, "X", Target::Unique).is_err());
        let stray = outside.join("stray.bru");
        fs::write(&stray, "meta {\n  name: s\n}\n").unwrap();
        assert!(delete_item(&f.root, &stray).is_err());
        assert!(stray.exists());
        assert!(rename_item(&f.root, &stray, "Y", Some("y")).is_err());
        assert!(rename_item(&f.root, &source, "Y", Some("../escaped")).is_err());
        assert!(fs::read_dir(&outside).unwrap().count() == 1);
    }
}

// -------------------------------------------------------- clone / paste

#[test]
fn clone_request_keeps_content_and_changes_only_name_and_seq() {
    for format in FORMATS {
        let f = fixture(format);
        let users = folder(&f, &f.root, "Users");
        let source = request(&f, &users, "Get user");
        let mut doc = Document::open(&source).unwrap();
        doc.request.headers = vec![bruno_files::Field {
            name: "X-Token".into(),
            value: "abc".into(),
            enabled: true,
            ..Default::default()
        }];
        doc.request.body_type = "json".into();
        doc.request.body = "{\n  \"a\": 1\n}".into();
        doc.request.pre_script = "bru.setVar('x', 1);".into();
        doc.save().unwrap();
        folder(&f, &users, "Nested");

        let clone = copy_item(&f.root, &source, &users, "Get user copy", Target::Unique).unwrap();
        assert_eq!(clone, users.join(format!("Get user copy.{}", f.ext)));
        let original = Document::open(&source).unwrap().request;
        let copied = Document::open(&clone).unwrap().request;
        assert_eq!(copied.name, "Get user copy");
        let mut expected = original.clone();
        expected.name = copied.name.clone();
        assert_eq!(copied, expected);
        // JS: request seq = requests in the folder (folders excluded) + 1.
        assert_eq!(seq_of(&clone), Some(2));
        // The source is untouched.
        assert_eq!(Document::open(&source).unwrap().request.name, "Get user");
    }
}

#[test]
fn clone_with_exact_filename_validates_and_never_overwrites() {
    for format in FORMATS {
        let f = fixture(format);
        let source = request(&f, &f.root, "Users");
        let other = request(&f, &f.root, "Other");
        let before = fs::read_to_string(&other).unwrap();
        let numbered = copy_item(&f.root, &source, &f.root, "X", Target::Exact("Other")).unwrap();
        assert_eq!(numbered, f.root.join(format!("Other 1.{}", f.ext)));
        assert_eq!(fs::read_to_string(&other).unwrap(), before);
        for bad in ["a/b", "con", "folder", "", " "] {
            assert!(copy_item(&f.root, &source, &f.root, "X", Target::Exact(bad)).is_err());
        }
        assert!(copy_item(&f.root, &source, &f.root, "", Target::Unique).is_err());
        assert!(copy_item(&f.root, &source, &f.root, "a\nb", Target::Unique).is_err());
        let typed = copy_item(
            &f.root,
            &source,
            &f.root,
            "日本語",
            Target::Exact(" 日本語 "),
        )
        .unwrap();
        assert_eq!(typed, f.root.join(format!("日本語.{}", f.ext)));
    }
}

#[test]
fn clone_dialog_with_taken_filename_is_suffixed_like_js() {
    let f = fixture(Format::Bru);
    let source = request(&f, &f.root, "Users");
    // A file named like the default clone name exists, with another title.
    create_request(
        &f.root,
        &f.root,
        "Other",
        "Users copy",
        RequestKind::Http,
        "GET",
        "",
    )
    .unwrap();
    let clone = copy_item(
        &f.root,
        &source,
        &f.root,
        "Users copy",
        Target::Exact("Users copy"),
    )
    .unwrap();
    assert_eq!(clone, f.root.join("Users copy 1.bru"));
}

#[test]
fn unique_copy_sanitizes_display_name_for_the_file() {
    for format in FORMATS {
        let f = fixture(format);
        let source = request(&f, &f.root, "Users");
        let copy = copy_item(&f.root, &source, &f.root, "a/b: c? copy", Target::Unique).unwrap();
        assert_eq!(copy, f.root.join(format!("a-b- c- copy.{}", f.ext)));
        assert_eq!(Document::open(&copy).unwrap().request.name, "a/b: c? copy");
        // A display name that sanitizes to nothing is rejected.
        assert!(copy_item(&f.root, &source, &f.root, "///", Target::Unique).is_err());
    }
}

#[test]
fn paste_request_into_same_folder_twice() {
    for format in FORMATS {
        let f = fixture(format);
        let source = request(&f, &f.root, "Login");
        let one = paste(&f, &source, &f.root);
        let two = paste(&f, &source, &f.root);
        assert_eq!(one, f.root.join(format!("Login copy.{}", f.ext)));
        assert_eq!(two, f.root.join(format!("Login copy 2.{}", f.ext)));
        assert_eq!(Document::open(&two).unwrap().request.name, "Login copy 2");
        // Pasting a copy takes the next slot of the original's base name.
        let three = paste(&f, &one, &f.root);
        assert_eq!(Document::open(&three).unwrap().request.name, "Login copy 3");
        assert_eq!(seq_of(&one), Some(2));
        assert_eq!(seq_of(&two), Some(3));
        assert_eq!(seq_of(&three), Some(4));
        let tree = Tree::scan(&f.root).unwrap();
        assert_eq!(
            titles_in(&tree, &f.root),
            ["Login", "Login copy", "Login copy 2", "Login copy 3"]
        );
    }
}

#[test]
fn paste_into_another_folder_still_adds_copy_like_js() {
    for format in FORMATS {
        let f = fixture(format);
        let source = request(&f, &f.root, "ログイン");
        let target = folder(&f, &f.root, "Other");
        let pasted = paste(&f, &source, &target);
        assert_eq!(pasted, target.join(format!("ログイン copy.{}", f.ext)));
        assert_eq!(seq_of(&pasted), Some(1));
    }
}

#[test]
fn display_title_collision_with_different_file_name_gets_numbered_file() {
    for format in FORMATS {
        let f = fixture(format);
        let source = request(&f, &f.root, "Login");
        // Another request already uses the file name the copy would get.
        create_request(
            &f.root,
            &f.root,
            "Unrelated",
            "Login copy",
            RequestKind::Http,
            "GET",
            "",
        )
        .unwrap();
        let pasted = paste(&f, &source, &f.root);
        assert_eq!(pasted, f.root.join(format!("Login copy 1.{}", f.ext)));
        assert_eq!(Document::open(&pasted).unwrap().request.name, "Login copy");
    }
}

#[test]
fn clone_nested_folder_copies_bruno_files_only() {
    for format in FORMATS {
        let f = fixture(format);
        let ext = f.ext;
        let users = folder(&f, &f.root, "Users");
        let admin = folder(&f, &users, "Admin");
        let deep = folder(&f, &admin, "深い");
        request(&f, &users, "List");
        request(&f, &deep, "Get");
        fs::write(users.join("notes.txt"), "not bruno").unwrap();
        fs::write(users.join(".env"), "SECRET=1").unwrap();
        fs::create_dir(users.join("node_modules")).unwrap();
        fs::write(users.join("node_modules").join("x.bru"), "meta {\n}\n").unwrap();
        request(&f, &f.root, "Root request");

        let copy = paste(&f, &users, &f.root);
        assert_eq!(copy, f.root.join("Users copy"));
        assert!(copy.join(format!("List.{ext}")).is_file());
        assert!(copy
            .join("Admin")
            .join("深い")
            .join(format!("Get.{ext}"))
            .is_file());
        assert!(!copy.join("notes.txt").exists());
        assert!(!copy.join(".env").exists());
        assert!(!copy.join("node_modules").exists());
        // The copy's folder file has the new name and goes last at the root.
        let meta = folder_file_of(&copy, ext);
        assert_eq!(seq_of(&meta), Some(3));
        // Nested folder files are copied unchanged.
        assert_eq!(
            fs::read_to_string(folder_file_of(&copy.join("Admin"), ext)).unwrap(),
            fs::read_to_string(folder_file_of(&admin, ext)).unwrap()
        );
        let tree = Tree::scan(&f.root).unwrap();
        assert!(tree
            .rows
            .iter()
            .any(|r| r.path == copy && r.title == "Users copy"));
        assert_eq!(
            Tree::scan(&f.root)
                .unwrap()
                .rows
                .iter()
                .filter(|r| r.title == "Get")
                .count(),
            2
        );

        // Second paste into the same parent.
        let again = paste(&f, &users, &f.root);
        assert_eq!(again, f.root.join("Users copy 2"));
        // Into itself or its descendants is refused and leaves nothing behind.
        assert!(copy_item(&f.root, &users, &users, "Loop", Target::Unique).is_err());
        assert!(copy_item(&f.root, &users, &deep, "Loop", Target::Unique).is_err());
        assert!(!users.join("Loop").exists() && !deep.join("Loop").exists());
        // Into a sibling folder is fine.
        let sibling = folder(&f, &f.root, "Sibling");
        let inside = paste(&f, &users, &sibling);
        assert!(inside.join("Admin").join("深い").is_dir());
    }
}

#[test]
fn clone_folder_without_folder_file_creates_one() {
    for format in FORMATS {
        let f = fixture(format);
        let plain = f.root.join("plain");
        fs::create_dir(&plain).unwrap();
        request(&f, &plain, "A");
        let copy = copy_item(&f.root, &plain, &f.root, "plain copy", Target::Unique).unwrap();
        let meta = folder_file_of(&copy, f.ext);
        assert!(meta.is_file());
        let tree = Tree::scan(&f.root).unwrap();
        assert!(tree
            .rows
            .iter()
            .any(|r| r.path == copy && r.title == "plain copy"));
    }
}

#[test]
fn copying_missing_or_linked_items_fails() {
    let f = fixture(Format::Bru);
    let missing = f.root.join("missing.bru");
    assert!(copy_item(&f.root, &missing, &f.root, "X", Target::Unique).is_err());
    assert!(copy_item(&f.root, &f.root, &f.root, "X", Target::Unique).is_err());
    #[cfg(unix)]
    {
        let target = request(&f, &f.root, "Real");
        let link = f.root.join("link.bru");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(copy_item(&f.root, &link, &f.root, "X", Target::Unique).is_err());
        assert!(delete_item(&f.root, &link).is_err());
        assert!(target.exists());
    }
}

// ---------------------------------------------------------------- rename

#[test]
fn rename_to_the_same_name_changes_nothing() {
    for format in FORMATS {
        let f = fixture(format);
        let path = request(&f, &f.root, "Users");
        let before = fs::read(&path).unwrap();
        let same = rename_item(&f.root, &path, "Users", None).unwrap();
        assert_eq!(same, path);
        let same = rename_item(&f.root, &path, "Users", Some("Users")).unwrap();
        assert_eq!(same, path);
        assert_eq!(fs::read(&path).unwrap(), before);
        let dir = folder(&f, &f.root, "Team");
        let meta = folder_file_of(&dir, f.ext);
        let before = fs::read(&meta).unwrap();
        assert_eq!(rename_item(&f.root, &dir, "Team", None).unwrap(), dir);
        assert_eq!(fs::read(&meta).unwrap(), before);
    }
}

#[test]
fn rename_request_name_only_and_file_only() {
    for format in FORMATS {
        let f = fixture(format);
        let path = request(&f, &f.root, "Users");
        let mut doc = Document::open(&path).unwrap();
        doc.request.body_type = "json".into();
        doc.request.body = "{}".into();
        doc.save().unwrap();
        let seq = seq_of(&path);

        let kept = rename_item(&f.root, &path, "ユーザー: 一覧 # 1", None).unwrap();
        assert_eq!(kept, path);
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.request.name, "ユーザー: 一覧 # 1");
        assert_eq!(doc.request.body, "{}");
        assert_eq!(seq_of(&path), seq, "rename keeps the sequence");

        let moved = rename_item(&f.root, &path, "ユーザー: 一覧 # 1", Some("ユーザー")).unwrap();
        assert_eq!(moved, f.root.join(format!("ユーザー.{}", f.ext)));
        assert!(!path.exists());
        let doc = Document::open(&moved).unwrap();
        assert_eq!(doc.request.name, "ユーザー: 一覧 # 1");
        assert_eq!(doc.request.body, "{}");

        // Leading and trailing spaces in the typed file name are trimmed.
        let trimmed = rename_item(&f.root, &moved, "U", Some("  spaced  ")).unwrap();
        assert_eq!(trimmed, f.root.join(format!("spaced.{}", f.ext)));
    }
}

#[test]
fn rename_round_trips_names_with_format_special_characters() {
    for format in FORMATS {
        let f = fixture(format);
        let path = request(&f, &f.root, "Users");
        for name in [
            "a: b",
            "#hash",
            "{braces}",
            "x }",
            "'single'",
            "\"double\"",
            "- dash",
            "名前：テスト",
            "😀 emoji",
            "trailing \\",
            "yes",
            "123",
            "null",
            "~tilde",
        ] {
            rename_item(&f.root, &path, name, None).unwrap();
            assert_eq!(
                Document::open(&path).unwrap().request.name,
                name,
                "{format:?} {name:?}"
            );
            let tree = Tree::scan(&f.root).unwrap();
            assert_eq!(titles_in(&tree, &f.root), [name], "{format:?} {name:?}");
        }
    }
}

#[test]
fn rename_rejects_bad_targets_and_leaves_files_intact() {
    for format in FORMATS {
        let f = fixture(format);
        let path = request(&f, &f.root, "Users");
        let other = request(&f, &f.root, "Other");
        let before = fs::read_to_string(&other).unwrap();
        // A taken name is numbered (getUniqueRenamePath); "Other" is kept.
        let numbered = rename_item(&f.root, &path, "Users", Some("Other")).unwrap();
        assert_eq!(numbered, f.root.join(format!("Other 1.{}", f.ext)));
        assert_eq!(fs::read_to_string(&other).unwrap(), before);
        let path = rename_item(&f.root, &numbered, "Users", Some("Users")).unwrap();
        for bad in ["a/b", "..", ".", "folder", "con", "x.", "", " "] {
            assert!(
                rename_item(&f.root, &path, "X", Some(bad)).is_err(),
                "{bad:?}"
            );
        }
        assert!(rename_item(&f.root, &path, "", None).is_err());
        assert!(rename_item(&f.root, &path, "a\nb", None).is_err());
        assert!(path.is_file());
        assert_eq!(Document::open(&path).unwrap().request.name, "Users");
        assert!(rename_item(&f.root, &f.root, "X", None).is_err());
        assert!(rename_item(&f.root, &f.root.join("missing.bru"), "X", None).is_err());
    }
}

#[test]
fn rename_to_taken_filename_is_suffixed_like_js() {
    let f = fixture(Format::Bru);
    let path = request(&f, &f.root, "Users");
    request(&f, &f.root, "Other");
    let moved = rename_item(&f.root, &path, "Other", Some("Other")).unwrap();
    assert_eq!(moved, f.root.join("Other 1.bru"));
}

#[test]
fn case_only_rename_moves_the_file() {
    for format in FORMATS {
        let f = fixture(format);
        let path = request(&f, &f.root, "users");
        let moved = rename_item(&f.root, &path, "Users", Some("Users")).unwrap();
        assert_eq!(moved, f.root.join(format!("Users.{}", f.ext)));
        let names: Vec<_> = fs::read_dir(&f.root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(['u', 'U']))
            .collect();
        assert_eq!(names, [format!("Users.{}", f.ext)]);
        assert_eq!(Document::open(&moved).unwrap().request.name, "Users");
    }
}

#[test]
fn rename_folder_display_name_and_directory() {
    for format in FORMATS {
        let f = fixture(format);
        let ext = f.ext;
        folder(&f, &f.root, "First");
        let team = folder(&f, &f.root, "Team");
        let nested = folder(&f, &team, "Nested");
        let inner = request(&f, &nested, "Inner");
        let inner_text = fs::read_to_string(&inner).unwrap();
        let meta = folder_file_of(&team, ext);
        assert_eq!(seq_of(&meta), Some(2));

        // Display name only.
        assert_eq!(rename_item(&f.root, &team, "チーム", None).unwrap(), team);
        assert_eq!(seq_of(&meta), Some(2), "folder rename keeps seq");
        let tree = Tree::scan(&f.root).unwrap();
        assert!(tree
            .rows
            .iter()
            .any(|r| r.path == team && r.title == "チーム"));

        // Directory too: children move with it unchanged.
        let moved = rename_item(&f.root, &team, "チーム", Some("チーム")).unwrap();
        assert_eq!(moved, f.root.join("チーム"));
        assert!(!team.exists());
        let moved_inner = moved.join("Nested").join(format!("Inner.{ext}"));
        assert_eq!(fs::read_to_string(&moved_inner).unwrap(), inner_text);
        assert_eq!(seq_of(&folder_file_of(&moved, ext)), Some(2));

        // Taken directory names are numbered; reserved root names are refused.
        let numbered = rename_item(&f.root, &moved, "X", Some("First")).unwrap();
        assert_eq!(numbered, f.root.join("First 1"));
        let moved = rename_item(&f.root, &numbered, "チーム", Some("チーム")).unwrap();
        assert!(rename_item(&f.root, &moved, "X", Some("environments")).is_err());
        assert!(moved.is_dir() && f.root.join("First").is_dir());
        // "environments" is only reserved at the root.
        let sub = rename_item(&f.root, &moved.join("Nested"), "Env", Some("environments"));
        assert!(sub.is_ok(), "{sub:?}");
    }
}

#[test]
fn rename_folder_without_folder_file_creates_one_in_collection_format() {
    for format in FORMATS {
        let f = fixture(format);
        let plain = f.root.join("plain");
        fs::create_dir(&plain).unwrap();
        request(&f, &plain, "A");
        rename_item(&f.root, &plain, "Plain Folder", None).unwrap();
        let meta = folder_file_of(&plain, f.ext);
        assert!(meta.is_file());
        let tree = Tree::scan(&f.root).unwrap();
        assert!(tree
            .rows
            .iter()
            .any(|r| r.path == plain && r.title == "Plain Folder"));
    }
}

#[test]
fn rename_folder_updates_existing_folder_yaml_variant() {
    let f = fixture(Format::Yml);
    let dir = f.root.join("legacy");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("folder.yaml"),
        "# keep me\ninfo:\n  name: Legacy\n  type: folder\n  seq: 4\nrequest:\n  auth: inherit\n",
    )
    .unwrap();
    rename_item(&f.root, &dir, "Renamed", None).unwrap();
    assert!(!dir.join("folder.yml").exists(), "no second folder file");
    let text = fs::read_to_string(dir.join("folder.yaml")).unwrap();
    assert!(text.starts_with("# keep me\n"), "{text}");
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
    assert_eq!(value["info"]["name"].as_str(), Some("Renamed"));
    assert_eq!(value["info"]["seq"].as_u64(), Some(4));
}

#[test]
fn renamed_path_keeps_request_extension() {
    let p = Path::new("/c/dir/a.yml");
    assert_eq!(renamed_path(p, false, " b "), Path::new("/c/dir/b.yml"));
    assert_eq!(
        renamed_path(Path::new("/c/dir/x"), true, "y"),
        Path::new("/c/dir/y")
    );
    assert_eq!(
        renamed_path(Path::new("/c/dir/noext"), false, "z"),
        Path::new("/c/dir/z.bru")
    );
}

// ---------------------------------------------------------------- delete

#[test]
fn delete_request_and_folder_with_contents() {
    for format in FORMATS {
        let f = fixture(format);
        let team = folder(&f, &f.root, "Team");
        let nested = folder(&f, &team, "Nested");
        let inner = request(&f, &nested, "Inner");
        fs::write(team.join("notes.txt"), "x").unwrap();
        let top = request(&f, &f.root, "Top");

        delete_item(&f.root, &inner).unwrap();
        assert!(!inner.exists() && nested.is_dir());
        delete_item(&f.root, &team).unwrap();
        assert!(!team.exists());
        assert!(top.exists());
        // Missing items, non-request files and folder files are refused.
        assert!(delete_item(&f.root, &team).is_err());
        fs::write(f.root.join("notes.txt"), "x").unwrap();
        assert!(delete_item(&f.root, &f.root.join("notes.txt")).is_err());
        let other = folder(&f, &f.root, "Other");
        let meta = folder_file_of(&other, f.ext);
        assert!(delete_item(&f.root, &meta).is_err());
        assert!(meta.exists());
        let config = if format == Format::Bru {
            "bruno.json"
        } else {
            "opencollection.yml"
        };
        assert!(delete_item(&f.root, &f.root.join(config)).is_err());
        assert!(f.root.join(config).exists());
        assert!(delete_item(&f.root, &f.root).is_err());
    }
}

#[test]
fn delete_resequences_remaining_siblings_like_js() {
    let f = fixture(Format::Bru);
    let _a = request(&f, &f.root, "A");
    let b = request(&f, &f.root, "B");
    let c = request(&f, &f.root, "C");
    assert_eq!(seq_of(&c), Some(3));
    delete_item(&f.root, &b).unwrap();
    assert_eq!(seq_of(&c), Some(2));
}

// ----------------------------------------------------- collection rename

#[test]
fn rename_bru_collection_preserves_key_order() {
    let f = fixture(Format::Bru);
    rename_collection(&f.root, "X").unwrap();
    let text = fs::read_to_string(f.root.join("bruno.json")).unwrap();
    assert_eq!(
        text,
        "{\n  \"version\": \"1\",\n  \"name\": \"X\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\"\n  ]\n}\n"
    );
}

#[test]
fn rename_bru_collection_keeps_settings_and_formatting() {
    let f = fixture(Format::Bru);
    rename_collection(&f.root, "日本語コレクション").unwrap();
    let text = fs::read_to_string(f.root.join("bruno.json")).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["name"], "日本語コレクション");
    assert_eq!(value["version"], "1");
    assert_eq!(value["type"], "collection");
    assert_eq!(value["ignore"][1], ".git");
    // Two-space indentation and the trailing newline, like stringifyJson.
    assert!(
        text.contains("\n  \"name\": \"日本語コレクション\""),
        "{text}"
    );
    assert!(text.ends_with("}\n"));
    assert_eq!(Tree::scan(&f.root).unwrap().title, "日本語コレクション");
    // Project decision: the name is trimmed (JS keeps it as typed, see
    // rename_collection_keeps_spaces_like_js).
    rename_collection(&f.root, "  spaced  ").unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(f.root.join("bruno.json")).unwrap()).unwrap();
    assert_eq!(value["name"], "spaced");
    assert!(rename_collection(&f.root, "").is_err());
    assert!(rename_collection(&f.root, "   ").is_err());
    assert!(rename_collection(&f.root, "a\nb").is_err());
    // A config without a trailing newline keeps that.
    fs::write(
        f.root.join("bruno.json"),
        "{\"name\":\"A\",\"version\":\"1\"}",
    )
    .unwrap();
    rename_collection(&f.root, "B").unwrap();
    let text = fs::read_to_string(f.root.join("bruno.json")).unwrap();
    assert!(!text.ends_with('\n'));
}

#[test]
#[ignore = "Project decision (B1 review): collection names are trimmed and blank names rejected; JS keeps them as typed"]
fn rename_collection_keeps_spaces_like_js() {
    let f = fixture(Format::Bru);
    rename_collection(&f.root, "  spaced  ").unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(f.root.join("bruno.json")).unwrap()).unwrap();
    assert_eq!(value["name"], "  spaced  ");
}

#[test]
fn rename_bru_collection_without_config_or_with_bad_json_fails_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(rename_collection(tmp.path(), "X").is_err());
    fs::write(tmp.path().join("bruno.json"), "[1, 2]").unwrap();
    assert!(rename_collection(tmp.path(), "X").is_err());
    assert_eq!(
        fs::read_to_string(tmp.path().join("bruno.json")).unwrap(),
        "[1, 2]"
    );
    fs::write(tmp.path().join("bruno.json"), "{ broken").unwrap();
    assert!(rename_collection(tmp.path(), "X").is_err());
}

#[test]
fn rename_yml_collection_preserves_other_settings_and_comments() {
    let f = fixture(Format::Yml);
    for name in ["Service: v2 # beta", "サービス", "yes", "padded"] {
        rename_collection(&f.root, &format!("  {name}")).unwrap();
        let text = fs::read_to_string(f.root.join("opencollection.yml")).unwrap();
        assert!(text.starts_with("# top comment\n"), "{text}");
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(value["info"]["name"].as_str(), Some(name), "{text}");
        assert_eq!(value["info"]["summary"].as_str(), Some("kept"));
        assert_eq!(value["config"]["proxy"].as_bool(), Some(false));
        assert_eq!(value["opencollection"].as_str(), Some("1.0.0"));
    }
    assert!(!f.root.join("bruno.json").exists());
}

#[test]
fn rename_yaml_extension_collection_and_missing_info() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("opencollection.yaml");
    fs::write(&path, "opencollection: 1.0.0\n").unwrap();
    rename_collection(tmp.path(), "New").unwrap();
    let value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(value["info"]["name"].as_str(), Some("New"));
    assert_eq!(Format::of(tmp.path()), Format::Yml);
    fs::write(&path, "- not a mapping\n").unwrap();
    assert!(rename_collection(tmp.path(), "X").is_err());
}

#[test]
fn sibling_counts_skip_environments_hidden_and_symlinks() {
    for format in FORMATS {
        let f = fixture(format);
        fs::create_dir(f.root.join("environments")).unwrap();
        fs::create_dir(f.root.join(".hidden")).unwrap();
        fs::create_dir(f.root.join("node_modules")).unwrap();
        fs::write(f.root.join("collection.bru"), "").unwrap();
        fs::write(f.root.join(".env"), "").unwrap();
        let team = folder(&f, &f.root, "Team");
        request(&f, &f.root, "A");
        request(&f, &team, "B");
        fs::create_dir(team.join("environments")).unwrap();
        assert_eq!(sibling_counts(&f.root, &f.root), (2, 1));
        // "environments" below the root is an ordinary folder.
        assert_eq!(sibling_counts(&f.root, &team), (2, 1));
    }
}

#[test]
fn unique_path_numbering_and_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    assert_eq!(unique_path(dir, "a", "bru").unwrap(), dir.join("a.bru"));
    fs::write(dir.join("a.bru"), "").unwrap();
    assert_eq!(unique_path(dir, "a", "bru").unwrap(), dir.join("a 1.bru"));
    fs::create_dir(dir.join("d")).unwrap();
    assert_eq!(unique_path(dir, "d", "").unwrap(), dir.join("d 1"));
    fs::write(dir.join("b.bru"), "").unwrap();
    for n in 1..MAX_DUPLICATE_NAMES {
        fs::write(dir.join(format!("b {n}.bru")), "").unwrap();
    }
    let error = unique_path(dir, "b", "bru").unwrap_err().to_string();
    assert!(
        error.contains("Too many items named \"b\" (limit 200)"),
        "{error}"
    );
}

#[test]
fn b13_create_request_from_curl_in_both_formats() {
    for format in FORMATS {
        let f = fixture(format);
        let mut request = crate::curl::request_from_curl(
            "curl -X PUT 'https://e.com/u?id=1' -H 'X-A: 1' -H 'content-type: application/json' -d '{\"n\":\"ü\"}' -u a:b",
            false,
        )
        .unwrap();
        request.name = "Imported ü".into();
        let path = create_request_from(&f.root, &f.root, "Imported ü", request).unwrap();
        assert_eq!(path, f.root.join(format!("Imported ü.{}", f.ext)));
        let doc = Document::open(&path).unwrap().request;
        assert_eq!(doc.name, "Imported ü");
        assert_eq!(doc.method, "PUT");
        assert_eq!(doc.url, "https://e.com/u?id=1");
        assert_eq!(doc.params.len(), 1);
        assert_eq!(doc.headers.len(), 2);
        assert_eq!(doc.body_type, "json");
        assert!(doc.body.contains("\"n\": \"ü\""));
        assert_eq!(doc.auth_type, "basic");
        // A second one takes the next file name; bad names are refused.
        let again = crate::curl::request_from_curl("curl https://e.com/graphql", true).unwrap();
        let mut named = again.clone();
        named.name = "Imported ü".into();
        let second = create_request_from(&f.root, &f.root, "Imported ü", named).unwrap();
        assert_ne!(second, path);
        assert_eq!(
            Document::open(&second).unwrap().request.body_type,
            "graphql"
        );
        let mut blank = again;
        blank.name = " ".into();
        assert!(create_request_from(&f.root, &f.root, "x", blank).is_err());
    }
}
