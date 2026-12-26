//! B15c: Create Collection's files, form checks and the sample collection.
use super::collnew::*;
use crate::transfer::write::FileFormat;
use std::fs;

#[test]
fn bru_collections_get_bruno_json_like_json_stringify() {
    assert_eq!(
        bruno_json("Orders API"),
        "{\n  \"version\": \"1\",\n  \"name\": \"Orders API\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\"\n  ]\n}"
    );
    // JSON escapes, and non-ASCII kept as is (JSON.stringify).
    assert!(bruno_json("say \"hi\" 東京").contains(r#""name": "say \"hi\" 東京""#));
}

#[test]
fn yml_collections_get_bruno_s_opencollection_yml() {
    assert_eq!(
        opencollection_yml("Orders API"),
        "opencollection: 1.0.0\n\ninfo:\n  name: Orders API\nbundled: false\nextensions:\n  bruno:\n    ignore:\n      - node_modules\n      - .git\n"
    );
    // The file reads back as a collection with that name.
    let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&opencollection_yml("a: b")).unwrap();
    assert_eq!(doc["info"]["name"].as_str(), Some("a: b"));
}

#[test]
fn yaml_strings_are_plain_unless_they_would_read_back_differently() {
    for plain in [
        "it's \"x\"",
        "Orders API",
        "東京 API",
        "v1.2 beta",
        "a-b",
        "C#",
        "key:value",
        "what?",
        "-x",
        "50%",
        // The yaml package writes a document marker after `key: ` plain.
        "---doc",
    ] {
        assert_eq!(yaml_string(plain), plain, "{plain}");
    }
    let cases = [
        ("true", "\"true\""),
        ("NULL", "\"NULL\""),
        ("~", "\"~\""),
        ("123", "\"123\""),
        ("-1.5", "\"-1.5\""),
        ("1e3", "\"1e3\""),
        ("0x1F", "\"0x1F\""),
        (".inf", "\".inf\""),
        ("a: b", "\"a: b\""),
        ("a #b", "\"a #b\""),
        ("trailing ", "\"trailing \""),
        ("ends:", "\"ends:\""),
        ("- item", "\"- item\""),
        ("-", "\"-\""),
        ("#tag", "\"#tag\""),
        ("@me", "\"@me\""),
        ("[x]", "\"[x]\""),
        ("'quoted'", "\"'quoted'\""),
        // Only a double quote to escape: single quotes, as the yaml
        // package's quotedString picks.
        ("\"quoted\"", "'\"quoted\"'"),
        ("\"x\" it's", "\"\\\"x\\\" it's\""),
        ("back\\slash: x", "\"back\\\\slash: x\""),
    ];
    for (value, quoted) in cases {
        assert_eq!(yaml_string(value), quoted, "{value}");
        let back: String = serde_yaml_ng::from_str(&yaml_string(value)).unwrap();
        assert_eq!(back, value);
    }
    assert_eq!(yaml_string(""), "\"\"");
    assert_eq!(yaml_string("a\u{1}b"), "\"a\\x01b\"");
}

#[test]
fn the_form_checks_match_bruno_s_schema() {
    let errors = create_errors("", "", "");
    assert_eq!(
        errors,
        vec![
            ("name", "Collection name is required".to_owned()),
            ("folder", "Folder name is required".to_owned()),
            ("location", "Location is required".to_owned()),
        ]
    );
    assert_eq!(
        create_errors("   ", "x", "/tmp")[0].1,
        "Collection name is required"
    );
    let long = "é".repeat(256);
    assert_eq!(
        create_errors(&long, &long, "/tmp"),
        vec![
            ("name", "Must be 255 characters or less".to_owned()),
            ("folder", "Must be 255 characters or less".to_owned()),
        ]
    );
    let bad = create_errors("ok", "a/b", "/tmp");
    assert_eq!(bad.len(), 1);
    assert!(bad[0].1.contains("Invalid character '/'"), "{bad:?}");
    assert!(create_errors("ok", "ok", "/tmp").is_empty());
}

#[test]
fn creating_writes_the_config_and_gitignore() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let yml = create(" Orders API ", "orders", dir.path(), FileFormat::Yml)?;
    assert_eq!(yml, dir.path().join("orders"));
    assert_eq!(
        fs::read_to_string(yml.join("opencollection.yml"))?,
        opencollection_yml("Orders API")
    );
    assert_eq!(
        fs::read_to_string(yml.join(".gitignore"))?,
        DEFAULT_GITIGNORE
    );
    assert!(!yml.join("bruno.json").exists());
    let tree = crate::workspace::Tree::scan(&yml)?;
    assert!(tree.rows.is_empty());
    let bru = create("Users", "users", dir.path(), FileFormat::Bru)?;
    assert_eq!(
        fs::read_to_string(bru.join("bruno.json"))?,
        bruno_json("Users")
    );
    assert!(!bru.join("opencollection.yml").exists());
    crate::workspace::Tree::scan(&bru)?;
    Ok(())
}

#[test]
fn an_empty_folder_is_reused_and_a_taken_one_numbered() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("api"))?;
    assert_eq!(
        create("API", "api", dir.path(), FileFormat::Yml)?,
        dir.path().join("api")
    );
    // Not empty now: the next one is numbered like mkdirUnique.
    assert_eq!(
        create("API", "api", dir.path(), FileFormat::Yml)?,
        dir.path().join("api 1")
    );
    // A file of that name counts as taken too.
    fs::write(dir.path().join("notes"), "x")?;
    assert_eq!(
        create("N", "notes", dir.path(), FileFormat::Bru)?,
        dir.path().join("notes 1")
    );
    // A missing location is made.
    let deep = dir.path().join("a/b");
    assert_eq!(create("D", "d", &deep, FileFormat::Bru)?, deep.join("d"));
    Ok(())
}

#[test]
fn bad_input_is_refused_before_anything_is_written() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    assert!(create("  ", "x", dir.path(), FileFormat::Yml).is_err());
    assert!(create("x", "x", std::path::Path::new(""), FileFormat::Yml).is_err());
    // The folder name is sanitized first, as Bruno does: "a/b" becomes "a-b".
    assert_eq!(
        create("x", "a/b", dir.path(), FileFormat::Yml)?,
        dir.path().join("a-b")
    );
    assert!(create("x", "CON", dir.path(), FileFormat::Yml).is_err());
    assert!(create("x", "...", dir.path(), FileFormat::Yml).is_err());
    assert!(!dir.path().join("CON").exists());
    Ok(())
}

#[test]
fn unique_names_follow_find_unique_folder_name() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    assert_eq!(unique_name(UNTITLED, dir.path()), "Untitled Collection");
    fs::create_dir(dir.path().join("Untitled Collection"))?;
    assert_eq!(unique_name(UNTITLED, dir.path()), "Untitled Collection - 1");
    fs::create_dir(dir.path().join("Untitled Collection - 1"))?;
    assert_eq!(unique_name(UNTITLED, dir.path()), "Untitled Collection - 2");
    // Compared by the sanitized folder.
    fs::create_dir(dir.path().join("a-b"))?;
    assert_eq!(unique_name("a/b", dir.path()), "a/b - 1");
    Ok(())
}

#[test]
fn the_inline_creator_decides_like_bruno() {
    use InlineOutcome::*;
    assert_eq!(inline_outcome(" API ", false, "/x"), Create("API".into()));
    assert_eq!(
        inline_outcome("  ", false, "/x"),
        Error {
            message: "Collection name is required".into(),
            close: false
        }
    );
    assert_eq!(inline_outcome("", true, "/x"), Cancel);
    // The name itself must be a valid file name.
    match inline_outcome("a/b", false, "/x") {
        Error { message, close } => {
            assert!(message.contains("Invalid character '/'"));
            assert!(!close);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        inline_outcome("a/b", true, "/x"),
        Error { close: true, .. }
    ));
    assert_eq!(
        inline_outcome("API", false, ""),
        Error {
            message: "Please set a default location in Preferences > General".into(),
            close: true
        }
    );
}

#[test]
fn the_sample_collection_is_bruno_s() -> anyhow::Result<()> {
    // The copy matches Bruno's file when the repository has it.
    let js = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../packages/bruno-electron/resources/data/sample-collection.json");
    if let Ok(text) = fs::read_to_string(js) {
        assert_eq!(SAMPLE_JSON, text);
    }
    let dir = tempfile::tempdir()?;
    let root = import_sample(dir.path())?;
    assert_eq!(
        root,
        bruno_files::paths::canonical(dir.path())?.join("Sample API Collection")
    );
    let tree = crate::workspace::Tree::scan(&root)?;
    assert_eq!(tree.rows.len(), 1);
    let request = &tree.rows[0];
    assert_eq!(request.title, "Get Users");
    let text = fs::read_to_string(&request.path)?;
    assert!(
        text.contains("https://jsonplaceholder.typicode.com/users"),
        "{text}"
    );
    assert!(
        text.contains("This request retrieves a list of users"),
        "{text}"
    );
    // A second one is numbered.
    let again = import_sample(dir.path())?;
    assert!(again.ends_with("Sample API Collection - 1"), "{again:?}");
    assert!(sample_disabled(Some("true")));
    assert!(!sample_disabled(Some("1")) && !sample_disabled(None));
    Ok(())
}

#[test]
fn del_c1_and_unicode_line_breaks_are_escaped_and_read_back() {
    for (value, quoted) in [
        ("\u{7f}del", "\"\\x7fdel\""),
        ("\u{85}nel", "\"\\Nnel\""),
        ("a\u{9f}b", "\"a\\x9fb\""),
        ("\u{2028}ls", "\"\\Lls\""),
        ("a\u{2029}b", "\"a\\Pb\""),
        ("it's \u{2028}", "\"it's \\L\""),
    ] {
        assert_eq!(yaml_string(value), quoted, "{value:?}");
        let back: String = serde_yaml_ng::from_str(&yaml_string(value)).unwrap();
        assert_eq!(back, value);
    }
}
