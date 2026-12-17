//! Color, parent and rename are written at once and keep the variable draft.
use bruno_files::{read_environment_color, EnvironmentDocument as Env, Field};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Default::default()
    }
}

#[test]
fn bru_color_is_read_written_last_replaced_and_removed() {
    let root = tempdir().unwrap();
    let dir = root.path().join("environments");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("dev.bru");
    fs::write(&path, "extends: base\nvars {\n  host: a\n}\n").unwrap();
    fs::write(dir.join("base.bru"), "vars {\n}\n").unwrap();
    let mut doc = Env::open(root.path(), "dev.bru").unwrap();
    assert_eq!(doc.color(), None);
    doc.save_color(Some("#CE4F3B")).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "extends: base\nvars {\n  host: a\n}\ncolor: #CE4F3B\n"
    );
    assert_eq!(
        read_environment_color(&path).unwrap().as_deref(),
        Some("#CE4F3B")
    );
    doc.save_color(Some("#2e8a54")).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "extends: base\nvars {\n  host: a\n}\ncolor: #2e8a54\n"
    );
    let reopened = Env::open(root.path(), "dev.bru").unwrap();
    assert_eq!(reopened.color(), Some("#2e8a54"));
    doc.save_color(None).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "extends: base\nvars {\n  host: a\n}\n"
    );
    assert!(doc.save_color(Some("red\nvars {")).is_err());
}

#[test]
fn yaml_color_round_trips_after_name_and_keeps_other_keys() {
    let root = tempdir().unwrap();
    let dir = root.path().join("environments");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("dev.yml");
    let original = "name: dev\n# comment\nvariables:\n  - name: host\n    value: a\n";
    fs::write(&path, original).unwrap();
    let mut doc = Env::open(root.path(), "dev.yml").unwrap();
    doc.save_color(Some("#346AB2")).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "name: dev\ncolor: \"#346AB2\"\n# comment\nvariables:\n  - name: host\n    value: a\n"
    );
    assert_eq!(
        Env::open(root.path(), "dev.yml").unwrap().color(),
        Some("#346AB2")
    );
    doc.save_color(Some("#C77A0F")).unwrap();
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("color: \"#C77A0F\"\n"));
    doc.save_color(None).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn color_and_parent_writes_keep_the_unsaved_draft() {
    for ext in ["bru", "yml"] {
        let root = tempdir().unwrap();
        Env::create(
            root.path(),
            &format!("base.{ext}"),
            vec![field("port", "80")],
        )
        .unwrap();
        let mut doc =
            Env::create(root.path(), &format!("dev.{ext}"), vec![field("host", "a")]).unwrap();
        doc.variables_mut().next().unwrap().1.value = "draft".into();
        doc.push(field("extra", "1"));
        doc.save_color(Some("#8D44B2")).unwrap();
        doc.save_parent(Some("base")).unwrap();
        assert!(doc.is_dirty());
        assert_eq!(doc.parent_name(), Some("base"));
        let on_disk = Env::open(root.path(), &format!("dev.{ext}")).unwrap();
        assert_eq!(on_disk.variables().next().unwrap().value, "a");
        assert_eq!(on_disk.parent_name(), Some("base"));
        assert_eq!(on_disk.color(), Some("#8D44B2"));
        assert!(doc
            .inherited_variables()
            .unwrap()
            .any(|r| r.field.name == "port"));
        doc.save().unwrap();
        let saved = Env::open(root.path(), &format!("dev.{ext}")).unwrap();
        let names: Vec<_> = saved.variables().map(|f| f.value.clone()).collect();
        assert_eq!(names, ["draft", "1"]);
        assert_eq!(saved.color(), Some("#8D44B2"));
        assert_eq!(saved.parent_name(), Some("base"));
        doc.save_parent(None).unwrap();
        assert_eq!(
            Env::open(root.path(), &format!("dev.{ext}"))
                .unwrap()
                .parent_name(),
            None
        );
        assert!(doc.save_parent(Some("missing")).is_err());
    }
}

#[test]
fn rename_moves_the_file_yaml_name_and_children_and_keeps_the_draft() {
    for ext in ["bru", "yml"] {
        let root = tempdir().unwrap();
        let mut base = Env::create(
            root.path(),
            &format!("base.{ext}"),
            vec![field("port", "80")],
        )
        .unwrap();
        let mut child = Env::create(root.path(), &format!("qa.{ext}"), vec![]).unwrap();
        child.save_parent(Some("base")).unwrap();
        Env::create(root.path(), &format!("other.{ext}"), vec![]).unwrap();
        base.save_color(Some("#CE4F3B")).unwrap();
        base.variables_mut().next().unwrap().1.value = "81".into();
        assert!(base.rename("other").is_err());
        base.rename("shared").unwrap();
        let dir = root.path().join("environments");
        assert!(!dir.join(format!("base.{ext}")).exists());
        assert_eq!(base.name(), "shared");
        assert!(base.is_dirty());
        let text = fs::read_to_string(dir.join(format!("shared.{ext}"))).unwrap();
        if ext == "yml" {
            assert!(text.starts_with("name: \"shared\"\n"), "{text}");
        }
        let qa = Env::open(root.path(), &format!("qa.{ext}")).unwrap();
        assert_eq!(qa.parent_name(), Some("shared"));
        base.save().unwrap();
        let saved = Env::open(root.path(), &format!("shared.{ext}")).unwrap();
        assert_eq!(saved.variables().next().unwrap().value, "81");
        assert_eq!(saved.color(), Some("#CE4F3B"));
    }
}

#[test]
fn variable_data_types_round_trip_in_both_formats() {
    for ext in ["bru", "yml"] {
        let root = tempdir().unwrap();
        let typed = Field {
            data_type: "number".into(),
            ..field("port", "80")
        };
        let mut doc = Env::create(root.path(), &format!("dev.{ext}"), vec![typed]).unwrap();
        doc.variables_mut().next().unwrap().1.data_type = "boolean".into();
        doc.variables_mut().next().unwrap().1.value = "true".into();
        doc.save().unwrap();
        let reopened = Env::open(root.path(), &format!("dev.{ext}")).unwrap();
        let row = reopened.variables().next().unwrap();
        assert_eq!(
            (row.data_type.as_str(), row.value.as_str()),
            ("boolean", "true")
        );
    }
}
