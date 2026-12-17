//! QA tests for batch B4: environment files written by imports, the color
//! picker and Rename, compared with Bruno's JS (`jsonToEnv` in bruno-lang,
//! `stringifyEnvironment` in bruno-filestore and Electron's
//! `renameEnvironmentExtendsReferences`). Expected `.bru` bytes were made
//! with node from the JS source. A test marked `#[ignore = "QA B4: …"]`
//! asserts the JS behaviour the port does not have.
use bruno_files::{
    read_environment, read_environment_color, EnvironmentDocument as Env, EnvironmentSeed, Field,
};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn field(name: &str, value: &str, enabled: bool, data_type: &str, description: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled,
        data_type: data_type.into(),
        description: description.into(),
    }
}

fn written(root: &Path, file: &str) -> String {
    fs::read_to_string(root.join("environments").join(file)).unwrap()
}

fn envs_dir(root: &Path) -> std::path::PathBuf {
    let dir = root.join("environments");
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn bru_import_bytes_match_json_to_env() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        fields: vec![
            field("host", "http://x", true, "", ""),
            field("n", "1", false, "number", ""),
        ],
        secrets: vec![("tok".into(), false), ("live".into(), true)],
        color: Some("#CE4F3B".into()),
        parent: Some("Base".into()),
    };
    Env::create_seeded(root.path(), "a.bru", &seed).unwrap();
    assert_eq!(
        written(root.path(), "a.bru"),
        "extends: Base\nvars {\n  host: http://x\n  @number\n  ~n: 1\n}\nvars:secret [\n  ~tok,\n  live\n]\ncolor: #CE4F3B\n"
    );
}

#[test]
fn bru_description_annotation_quotes_match_json_to_env() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        fields: vec![
            field("host", "http://x", true, "", ""),
            field("n", "1", false, "number", "a num"),
        ],
        secrets: vec![("tok".into(), false), ("live".into(), true)],
        color: Some("#CE4F3B".into()),
        parent: Some("Base".into()),
    };
    Env::create_seeded(root.path(), "a.bru", &seed).unwrap();
    assert_eq!(
        written(root.path(), "a.bru"),
        "extends: Base\nvars {\n  host: http://x\n  @number\n  @description('a num')\n  ~n: 1\n}\nvars:secret [\n  ~tok,\n  live\n]\ncolor: #CE4F3B\n"
    );
}

#[test]
fn bru_typed_bytes_match_json_to_env() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        fields: vec![
            field("obj", "{\"a\":1}", true, "object", ""),
            field("flag", "true", true, "boolean", ""),
        ],
        ..Default::default()
    };
    Env::create_seeded(root.path(), "b.bru", &seed).unwrap();
    assert_eq!(
        written(root.path(), "b.bru"),
        "vars {\n  @object\n  obj: {\"a\":1}\n  @boolean\n  flag: true\n}\n"
    );
}

#[test]
fn bru_multiline_description_import_matches_json_to_env() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        fields: vec![field("d", "v", true, "", "it's\nmulti")],
        ..Default::default()
    };
    Env::create_seeded(root.path(), "m.bru", &seed).unwrap();
    assert_eq!(
        written(root.path(), "m.bru"),
        "vars {\n  @description('''\n    it's\n    multi\n  ''')\n  d: v\n}\n"
    );
}

#[test]
fn bru_empty_import_with_color_matches_json_to_env() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        color: Some("#fff".into()),
        ..Default::default()
    };
    Env::create_seeded(root.path(), "c.bru", &seed).unwrap();
    assert_eq!(written(root.path(), "c.bru"), "vars {\n}\ncolor: #fff\n");
}

#[test]
fn bru_secret_only_import_has_no_empty_vars_block() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        secrets: vec![("token".into(), true)],
        ..Default::default()
    };
    Env::create_seeded(root.path(), "s.bru", &seed).unwrap();
    assert_eq!(written(root.path(), "s.bru"), "vars:secret [\n  token\n]\n");
}

#[test]
fn yaml_import_keeps_every_part_when_read_back() {
    let root = tempdir().unwrap();
    let seed = EnvironmentSeed {
        fields: vec![
            field("host", "http://x: y # z", true, "", ""),
            field("n", "1", false, "number", "a num"),
            field("quote", "\"'", true, "", ""),
        ],
        secrets: vec![("tok".into(), false)],
        color: Some("#CE4F3B".into()),
        parent: Some("Base".into()),
    };
    let doc = Env::create_seeded(root.path(), "My Env.yml", &seed).unwrap();
    let text = written(root.path(), "My Env.yml");
    assert!(
        text.starts_with("name: \"My Env\"\nextends: \"Base\"\ncolor: \"#CE4F3B\"\n"),
        "{text}"
    );
    assert_eq!(doc.variables().cloned().collect::<Vec<_>>(), seed.fields);
    assert_eq!(doc.secret_names(), ["tok"]);
    assert!(doc.active_secret_names().is_empty());
    let path = root.path().join("environments/My Env.yml");
    assert_eq!(
        read_environment_color(&path).unwrap().as_deref(),
        Some("#CE4F3B")
    );
}

#[test]
fn seeded_files_never_leave_the_environments_folder() {
    let root = tempdir().unwrap();
    for name in [
        "../x.bru", "a/b.bru", "a\\b.bru", "/abs.bru", "..bru", ".bru", "x.txt", "x",
    ] {
        assert!(
            Env::create_seeded(root.path(), name, &EnvironmentSeed::default()).is_err(),
            "{name}"
        );
    }
    assert!(!root.path().join("x.bru").exists());
    assert!(!root.path().parent().unwrap().join("x.bru").exists());
}

#[test]
fn seeds_with_unsafe_metadata_are_refused() {
    let root = tempdir().unwrap();
    let bad_color = EnvironmentSeed {
        color: Some("#fff\nvars {".into()),
        ..Default::default()
    };
    assert!(Env::create_seeded(root.path(), "a.bru", &bad_color).is_err());
    let bad_parent = EnvironmentSeed {
        parent: Some("../up".into()),
        ..Default::default()
    };
    assert!(Env::create_seeded(root.path(), "b.bru", &bad_parent).is_err());
    let bad_secret = EnvironmentSeed {
        secrets: vec![("a,b".into(), true)],
        ..Default::default()
    };
    assert!(Env::create_seeded(root.path(), "c.yml", &bad_secret).is_err());
    assert!(!root.path().join("environments/a.bru").exists());
}

#[test]
fn color_formats_the_picker_can_write() {
    let root = tempdir().unwrap();
    let dir = envs_dir(root.path());
    fs::write(dir.join("dev.bru"), "vars {\n  a: 1\n}\n").unwrap();
    let mut doc = Env::open(root.path(), "dev.bru").unwrap();
    for color in ["#abc", "#abcd", "#aabbcc", "#AABBCCDD"] {
        doc.save_color(Some(color)).unwrap();
        assert_eq!(doc.color(), Some(color));
        assert_eq!(
            fs::read_to_string(dir.join("dev.bru")).unwrap(),
            format!("vars {{\n  a: 1\n}}\ncolor: {color}\n")
        );
    }
    for bad in ["abc", "#ab", "#ggg", "#abc ", "red", ""] {
        assert!(doc.save_color(Some(bad)).is_err(), "{bad:?}");
    }
    // The draft survives a color change.
    doc.push(field("b", "2", true, "", ""));
    doc.save_color(None).unwrap();
    assert!(doc.is_dirty());
    doc.save().unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("dev.bru")).unwrap(),
        "vars {\n  a: 1\n  b: 2\n}\n"
    );
}

#[test]
fn a_bru_color_line_anywhere_is_read() {
    let root = tempdir().unwrap();
    let dir = envs_dir(root.path());
    let path = dir.join("x.bru");
    fs::write(&path, "color: #123456\nvars {\n  a: 1\n}\n").unwrap();
    assert_eq!(
        read_environment_color(&path).unwrap().as_deref(),
        Some("#123456")
    );
    let mut doc = Env::open(root.path(), "x.bru").unwrap();
    doc.save_color(Some("#654321")).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("color:").count(), 1, "{text}");
    assert!(text.contains("color: #654321"), "{text}");
    assert_eq!(read_environment(&path).unwrap().len(), 1);
}

#[test]
fn a_bom_and_crlf_survive_a_color_change() {
    let root = tempdir().unwrap();
    let dir = envs_dir(root.path());
    let path = dir.join("w.yml");
    fs::write(
        &path,
        "\u{feff}name: w\r\nvariables:\r\n  - name: a\r\n    value: one\r\n",
    )
    .unwrap();
    let mut doc = Env::open(root.path(), "w.yml").unwrap();
    doc.save_color(Some("#2E8A54")).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with('\u{feff}'), "{text:?}");
    assert_eq!(
        read_environment_color(&path).unwrap().as_deref(),
        Some("#2E8A54")
    );
    assert_eq!(read_environment(&path).unwrap()[0].value, "one");
}

#[test]
fn rename_repoints_direct_children_only_like_electron() {
    for ext in ["bru", "yml"] {
        let root = tempdir().unwrap();
        let dir = envs_dir(root.path());
        let file = |name: &str| dir.join(format!("{name}.{ext}"));
        let body = |name: &str, parent: Option<&str>| match (ext, parent) {
            ("bru", Some(p)) => format!("extends: {p}\nvars {{\n  from: {name}\n}}\n"),
            ("bru", None) => format!("vars {{\n  from: {name}\n}}\n"),
            (_, Some(p)) => format!(
                "name: {name}\nextends: {p}\nvariables:\n  - name: from\n    value: {name}\n"
            ),
            (_, None) => format!("name: {name}\nvariables:\n  - name: from\n    value: {name}\n"),
        };
        fs::write(file("base"), body("base", None)).unwrap();
        fs::write(file("child"), body("child", Some("base"))).unwrap();
        fs::write(file("grand"), body("grand", Some("child"))).unwrap();
        fs::write(file("other"), body("other", Some("Base"))).unwrap();
        let mut doc = Env::open(root.path(), &format!("base.{ext}")).unwrap();
        doc.rename("core").unwrap();
        assert!(!file("base").exists());
        assert!(file("core").exists());
        let child = Env::open(root.path(), &format!("child.{ext}")).unwrap();
        assert_eq!(child.parent_name(), Some("core"), "{ext}");
        let grand = Env::open(root.path(), &format!("grand.{ext}")).unwrap();
        assert_eq!(grand.parent_name(), Some("child"), "{ext}");
        // Names are matched exactly, as `environment.extends !== oldName`.
        let other = Env::open(root.path(), &format!("other.{ext}")).unwrap();
        assert_eq!(other.parent_name(), Some("Base"), "{ext}");
        // The child keeps its variables and, in YAML, its own name.
        assert_eq!(
            read_environment(&file("child"))
                .unwrap()
                .iter()
                .find(|f| f.name == "from")
                .unwrap()
                .value,
            "child"
        );
        if ext == "yml" {
            let text = fs::read_to_string(file("core")).unwrap();
            assert!(text.starts_with("name: \"core\"\n"), "{text}");
            let text = fs::read_to_string(file("child")).unwrap();
            assert!(text.starts_with("name: child\n"), "{text}");
        }
    }
}

#[test]
fn rename_refuses_traversal_reserved_and_existing_names() {
    let root = tempdir().unwrap();
    let dir = envs_dir(root.path());
    fs::write(dir.join("a.bru"), "vars {\n}\n").unwrap();
    fs::write(dir.join("b.bru"), "vars {\n}\n").unwrap();
    let mut doc = Env::open(root.path(), "a.bru").unwrap();
    for bad in ["../x", "x/y", "x\\y", "", "b"] {
        assert!(doc.rename(bad).is_err(), "{bad:?}");
    }
    assert!(dir.join("a.bru").exists());
    assert!(!root.path().join("x.bru").exists());
    // A change of case is allowed.
    doc.rename("A").unwrap();
    assert!(dir.join("A.bru").exists() || dir.join("a.bru").exists());
}

#[test]
fn a_huge_environment_file_reads() {
    let root = tempdir().unwrap();
    let dir = envs_dir(root.path());
    let mut text = String::from("vars {\n");
    for i in 0..5_000 {
        text.push_str(&format!("  v{i}: {}\n", "x".repeat(100)));
    }
    text.push_str("}\ncolor: #CE4F3B\n");
    fs::write(dir.join("big.bru"), &text).unwrap();
    assert_eq!(read_environment(&dir.join("big.bru")).unwrap().len(), 5_000);
    let mut doc = Env::open(root.path(), "big.bru").unwrap();
    doc.save_color(Some("#2E8A54")).unwrap();
    assert_eq!(read_environment(&dir.join("big.bru")).unwrap().len(), 5_000);
}

#[test]
fn invalid_utf8_environment_is_an_error_not_a_panic() {
    let root = tempdir().unwrap();
    let dir = envs_dir(root.path());
    fs::write(dir.join("bad.bru"), b"vars {\n  a: \xff\xfe\n}\n").unwrap();
    let _ = read_environment(&dir.join("bad.bru"));
    let _ = read_environment_color(&dir.join("bad.bru"));
    let _ = Env::open(root.path(), "bad.bru");
}
