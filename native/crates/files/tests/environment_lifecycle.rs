use bruno_files::{read_environment, EnvironmentDocument as Env, Error, Field};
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
fn select_reparent_clear_and_edit_without_materializing_inherited_rows() {
    for ext in ["bru", "yml", "yaml"] {
        let root = tempdir().unwrap();
        let create =
            |name: &str, vars| Env::create(root.path(), &format!("{name}.{ext}"), vars).unwrap();
        let base = create("base", vec![field("url", "old"), field("port", "80")]);
        let mut qa = create("qa", vec![field("url", "new")]);
        qa.set_parent(Some("base")).unwrap();
        qa.save().unwrap();
        let mut doc = create("dev", vec![field("url", "local")]);
        doc.set_parent(Some("qa")).unwrap();
        assert!(doc.is_dirty());
        let inherited = doc.inherited_variables().unwrap().collect::<Vec<_>>();
        assert_eq!(inherited.len(), 1);
        assert_eq!(inherited[0].field.value, "80");
        assert_eq!(inherited[0].source, "base");
        doc.variables_mut().next().unwrap().1.enabled = false;
        assert!(doc
            .inherited_variables()
            .unwrap()
            .any(|r| r.source == "qa" && r.field.value == "new"));
        doc.save().unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(doc.variables().count(), 1);
        assert!(!fs::read_to_string(doc.path()).unwrap().contains("port"));
        assert!(read_environment(doc.path())
            .unwrap()
            .contains(&field("url", "new")));
        assert_eq!(base.dependents().unwrap(), ["qa"]);
        assert!(base.delete().is_err());
        doc.set_parent(Some("base")).unwrap();
        doc.save().unwrap();
        assert_eq!(base.dependents().unwrap(), ["dev", "qa"]);
        doc.set_parent(None).unwrap();
        doc.save().unwrap();
        assert_eq!(doc.parent_name(), None);
        assert!(!fs::read_to_string(doc.path()).unwrap().contains("extends"));
        assert_eq!(doc.variables().count(), 1);
        qa.delete().unwrap();
        base.delete().unwrap();
        assert!(!base.path().exists());
    }
}

#[test]
fn missing_invalid_and_cyclic_references_never_replace_a_valid_choice() {
    let root = tempdir().unwrap();
    let mut dev = Env::create(root.path(), "dev.bru", vec![]).unwrap();
    let dir = dev.path().parent().unwrap().to_owned();
    for (name, parent) in [
        ("child", "dev"),
        ("grandchild", "child"),
        ("missing", "absent"),
        ("cycle", "cycle2"),
        ("cycle2", "cycle"),
    ] {
        fs::write(
            dir.join(format!("{name}.bru")),
            format!("extends: {parent}\n"),
        )
        .unwrap();
    }
    Env::create(root.path(), "other.yml", vec![]).unwrap();
    let base = Env::create(root.path(), "base.bru", vec![]).unwrap();
    assert_eq!(dev.parent_candidates().unwrap(), ["base"]);
    dev.set_parent(Some("base")).unwrap();
    for invalid in [
        "dev",
        "child",
        "grandchild",
        "cycle",
        "missing",
        "absent",
        "../outside",
        "other",
    ] {
        assert!(dev.set_parent(Some(invalid)).is_err());
        assert_eq!(dev.parent_name(), Some("base"));
    }
    fs::write(base.path(), "extends: dev\n").unwrap();
    assert!(dev.save().is_err());
    fs::remove_file(base.path()).unwrap();
    assert!(dev.save().is_err());
    assert!(dev.is_dirty());
    assert_eq!(fs::read_to_string(dev.path()).unwrap(), "vars {\n}\n");
    for name in ["missing.bru", "cycle.bru"] {
        let mut broken = Env::open(root.path(), name).unwrap();
        assert!(broken.inherited_variables().is_err());
        broken.set_parent(None).unwrap();
        broken.save().unwrap();
        assert!(broken.parent_name().is_none());
    }
}

#[test]
fn duplicate_and_edit_preserve_opaque_metadata_and_only_change_root_keys() {
    for ext in ["bru", "yml", "yaml"] {
        let root = tempdir().unwrap();
        let parent = Env::create(root.path(), &format!("base.{ext}"), vec![]).unwrap();
        let name = format!("local.{ext}");
        let path = parent.path().with_file_name(&name);
        let input = if ext == "bru" {
            "color: red\nvars {\n  extends: nested\n  @number\n  port: 42\n}\nvars:secret [\n  secret\n]\nextends: base\n"
        } else {
            "---\n'name': 'local' # identity\nmetadata: {name: nested, extends: nested}\n'extends': base # keep\nvariables:\n  - {name: secret, secret: true}\n  - {name: port, value: {type: number, data: '42'}}\n...\n"
        };
        let input = format!("\u{feff}{}", input.replace('\n', "\r\n"));
        fs::write(&path, &input).unwrap();
        let doc = Env::open(root.path(), &name).unwrap();
        let target = format!("Copy 1.{ext}");
        let mut copy = doc.duplicate(&target).unwrap();
        assert_eq!(copy.parent_name(), Some("base"));
        assert_eq!(copy.secret_names(), ["secret"]);
        let expected = input.replace("'local'", "\"Copy 1\"");
        assert_eq!(fs::read_to_string(copy.path()).unwrap(), expected);
        assert!(doc.duplicate(&target).is_err());
        assert!(doc.duplicate(&format!("../bad.{ext}")).is_err());
        assert!(doc.duplicate(&format!("collection.{ext}")).is_err());
        copy.set_parent(None).unwrap();
        copy.save().unwrap();
        let after = fs::read_to_string(copy.path()).unwrap();
        assert!(after.contains("extends: nested"));
        assert!(!after.contains("base"));
        if ext != "bru" {
            assert!(after.contains("# keep"));
        }
        copy.set_parent(Some("base")).unwrap();
        copy.save().unwrap();
        assert_eq!(copy.parent_name(), Some("base"));
        assert_eq!(fs::read_to_string(path).unwrap(), input);
    }
}

#[test]
fn flow_yaml_inheritance_masks_active_secrets_and_respects_disabled_shadows() {
    let root = tempdir().unwrap();
    let base = Env::create(root.path(), "base.yaml", vec![]).unwrap();
    fs::write(base.path(), "variables: [{name: key, secret: true, value: hidden}, {name: a, value: active}, {name: b, disabled: true, value: inactive}]").unwrap();
    let child = base.path().with_file_name("dev.yaml");
    fs::write(
        &child,
        "{variables: [{name: a, secret: true, disabled: true}], extra: test}\n",
    )
    .unwrap();
    let mut doc = Env::open(root.path(), "dev.yaml").unwrap();
    doc.set_parent(Some("base")).unwrap();
    doc.save().unwrap();
    let rows = doc.inherited_variables().unwrap().collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .any(|r| r.secret && r.field.name == "key" && r.field.value.is_empty()));
    assert!(rows.iter().any(|r| r.field.value == "active"));
    let mut copy = doc.duplicate("new.yaml").unwrap();
    copy.set_parent(None).unwrap();
    copy.save().unwrap();
    let output = fs::read_to_string(copy.path()).unwrap();
    assert!(output.contains("extra: test"));
    assert!(output.contains("name: \"new\""));
    assert!(!output.contains("extends"));
}

#[test]
fn lifecycle_rechecks_snapshot_and_dependencies_at_confirmation_time() {
    let root = tempdir().unwrap();
    let mut doc = Env::create(root.path(), "dev.yml", vec![]).unwrap();
    doc.push(field("new", "val"));
    assert!(doc.delete().is_err());
    assert!(doc.duplicate("new.yml").is_err());
    doc.save().unwrap();
    assert!(doc.dependents().unwrap().is_empty());
    let other = doc.path().with_file_name("other.yml");
    fs::write(&other, "name: other\nextends: dev\n").unwrap();
    assert!(doc.delete().is_err());
    fs::write(&other, "invalid: [").unwrap();
    assert!(doc.delete().is_err());
    fs::remove_file(other).unwrap();
    fs::write(doc.path(), "name: changed\n").unwrap();
    assert!(matches!(doc.delete(), Err(Error::Stale)));
    assert!(matches!(doc.duplicate("new.yml"), Err(Error::Stale)));
    assert_eq!(fs::read_to_string(doc.path()).unwrap(), "name: changed\n");
    assert!(!doc.path().with_file_name("new.yml").exists());
    fs::remove_file(doc.path()).unwrap();
    assert!(matches!(doc.delete(), Err(Error::Stale)));
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_be_opened_as_parents_or_replaced_by_lifecycle_actions() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let mut doc = Env::create(root.path(), "dev.bru", vec![]).unwrap();
    let outside = root.path().join("other.bru");
    let original = fs::read(doc.path()).unwrap();
    fs::write(&outside, &original).unwrap();
    let link = doc.path().with_file_name("link.bru");
    symlink(&outside, &link).unwrap();
    assert!(doc.parent_candidates().unwrap().is_empty());
    assert!(doc.set_parent(Some("link")).is_err());
    assert!(doc.duplicate("link.bru").is_err());
    assert!(doc.delete().is_err());
    fs::remove_file(doc.path()).unwrap();
    symlink(&outside, doc.path()).unwrap();
    assert!(doc.delete().is_err());
    assert!(doc.duplicate("copy.bru").is_err());
    assert!(doc.save().is_err());
    assert!(doc.path().is_symlink());
    assert_eq!(fs::read(&outside).unwrap(), original);
}

#[test]
fn racing_reciprocal_parent_edits_cannot_commit_a_cycle() {
    let root = tempdir().unwrap();
    let mut a = Env::create(root.path(), "a.yml", vec![]).unwrap();
    let mut b = Env::create(root.path(), "b.yml", vec![]).unwrap();
    a.set_parent(Some("b")).unwrap();
    b.set_parent(Some("a")).unwrap();
    let first = std::thread::spawn(move || a.save());
    let second = b.save();
    assert_ne!(first.join().unwrap().is_ok(), second.is_ok());
    assert!(read_environment(b.path()).is_ok());
}
