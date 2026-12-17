use bruno_files::{read_environment, EnvironmentDocument as Env, Error, Field};
use std::fs;
use tempfile::{tempdir, TempDir};

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Default::default()
    }
}

fn open(name: &str, source: &str) -> (TempDir, Env) {
    let root = tempdir().unwrap();
    let dir = root.path().join("environments");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(name), source).unwrap();
    let doc = Env::open(root.path(), name).unwrap();
    (root, doc)
}

#[test]
fn create_edit_toggle_and_remove_without_clobber() {
    let root = tempdir().unwrap();
    for name in ["Dev local.bru", "Dev local.yml", "Dev local.yaml"] {
        let mut doc = Env::create(
            root.path(),
            name,
            vec![field("a", "one"), field("b", "two")],
        )
        .unwrap();
        assert!(!doc.is_dirty());
        assert!(Env::create(root.path(), name, vec![]).is_err());
        let (_, first) = doc.variables_mut().next().unwrap();
        first.name = "renamed".into();
        first.value = "new\nvalue".into();
        first.description = "one: '1'".into();
        first.enabled = false;
        doc.remove(1).unwrap();
        doc.push(field("added", "{{process.env.TEST}}"));
        doc.push(field("transient", "x"));
        doc.remove(2).unwrap();
        doc.save().unwrap();
        let mut again = Env::open(root.path(), name).unwrap();
        assert!(again.variables().eq(doc.variables()));
        assert_eq!(again.variables().count(), 2);
        again.variables_mut().next().unwrap().1.enabled = true;
        again.save().unwrap();
        assert!(read_environment(doc.path()).unwrap()[0].enabled);
        again.remove(0).unwrap();
        again.remove(0).unwrap();
        again.save().unwrap();
        assert!(read_environment(doc.path()).unwrap().is_empty());
    }
}

#[test]
fn empty_environments_keep_secrets_and_unrelated_text_when_adding_first_row() {
    for (name, input) in [
        ("qa.bru", "color: green\nvars:secret [\n  TOKEN\n]\n"),
        ("qa.yml", "name: 'qa' # local\ncolor: green\n"),
    ] {
        let (_dir, mut doc) = open(name, input);
        doc.save().unwrap();
        assert_eq!(fs::read_to_string(doc.path()).unwrap(), input);
        doc.push(field("url", "https://example.org"));
        doc.save().unwrap();
        let output = fs::read_to_string(doc.path()).unwrap();
        assert!(output.starts_with(input));
        assert_eq!(
            read_environment(doc.path()).unwrap(),
            [field("url", "https://example.org")]
        );
    }
}

#[test]
fn only_local_fields_are_written_and_parent_resolution_is_preserved() {
    for ext in ["bru", "yml"] {
        let name = format!("dev.{ext}");
        let base = format!("base.{ext}");
        let (root, mut doc) = open(
            &name,
            &fs::read_to_string(format!("tests/fixtures/{name}")).unwrap(),
        );
        let parent = root.path().join("environments").join(&base);
        let original = fs::read(format!("tests/fixtures/{base}")).unwrap();
        fs::write(&parent, &original).unwrap();
        assert_eq!(doc.parent_name(), Some("base"));
        assert_eq!(doc.secret_names(), ["overridden_plain"]);
        assert!(!doc.variables().any(|f| f.name == "base_only"));
        doc.variables_mut().next().unwrap().1.enabled = false;
        doc.save().unwrap();
        let merged = read_environment(doc.path()).unwrap();
        assert!(merged.contains(&field("api_url", "https://base.example.com")));
        assert!(!merged.iter().any(|f| f.name == "overridden_plain"));
        assert!(!fs::read_to_string(doc.path())
            .unwrap()
            .contains("base_only"));
        assert_eq!(fs::read(&parent).unwrap(), original);
    }
}

#[test]
fn bru_preserves_metadata_secret_annotations_and_crlf() {
    let text = "\u{feff}color: blue\nextends: prod\nvars {\n  @description('local')\n  @number\n  ~port: 80\n  other: ok\n}\nvars:secret [\n  @description('keep, unchanged')\n  token,\n  ~disabled\n]\nvars:externalsecrets:vault {\n  remote: reference\n}\n".replace('\n', "\r\n");
    let (_dir, mut doc) = open("dev.bru", &text);
    assert_eq!(doc.secret_names(), ["token", "disabled"]);
    let (_, row) = doc.variables_mut().next().unwrap();
    assert_eq!(row.description, "local");
    row.name = "httpPort".into();
    row.value = "81".into();
    row.enabled = true;
    doc.save().unwrap();
    assert_eq!(
        fs::read_to_string(doc.path()).unwrap(),
        text.replace("~port: 80", "httpPort: 81")
    );
}

#[test]
fn yaml_preserves_interleaved_placeholders_comments_and_typed_values() {
    let input = r#"name: Local
color: 'blue'
extends: base
variables:
  - name: remove
    value: '1'
  - name: token
    secret: true # keep
    description: placeholder
  - name: timeout
    value: {type: number, data: '42'}
    description: {content: seconds, type: text/plain}
    extension: [1, 2]
  - {name: disabled, secret: true, disabled: true}
externalSecrets: {type: vault}
"#;
    let (_dir, mut doc) = open("Local.yml", input);
    assert_eq!(doc.secret_names(), ["token", "disabled"]);
    doc.remove(0).unwrap();
    let (_, row) = doc.variables_mut().next().unwrap();
    assert_eq!(row.description, "seconds");
    row.description = "ms".into();
    row.enabled = false;
    row.name = "delay".into();
    row.value = "420".into();
    doc.push(field("new", "hello"));
    doc.save().unwrap();
    let out = fs::read_to_string(doc.path()).unwrap();
    for text in [
        "color: 'blue'",
        "extends: base",
        "secret: true # keep\n    description: placeholder",
        "type: number",
        "type: text/plain",
        "extension: [1, 2]",
        "{name: disabled, secret: true, disabled: true}",
        "externalSecrets: {type: vault}",
    ] {
        assert!(out.contains(text), "{text}");
    }
    assert_eq!(doc.variables().count(), 2);
    assert_eq!(doc.variables().next().unwrap().name, "delay");
}

#[test]
fn unsafe_edits_leave_disk_and_draft_intact() {
    for (name, input) in [
        ("a.bru", "vars {\n  @internal\n  num: 1\n}\nvars:secret [\n  ~key\n]\n"),
        ("a.yml", "variables: [{name: num, value: 1, unknown: 2}, {name: key, secret: true, disabled: true}]\n"),
    ] {
        let (_dir, mut doc) = open(name, input);
        doc.push(field("key", "bad"));
        assert!(matches!(doc.save(), Err(Error::Invalid(_))));
        doc.remove(1).unwrap();
        doc.remove(0).unwrap();
        assert!(matches!(doc.save(), Err(Error::Unsupported(_))));
        assert!(doc.is_dirty());
        assert_eq!(fs::read_to_string(doc.path()).unwrap(), input);
    }
}

#[test]
fn concurrent_and_missing_files_are_stale() {
    for name in ["dev.bru", "dev.yaml"] {
        let root = tempdir().unwrap();
        let mut writer = Env::create(root.path(), name, vec![field("name", "a")]).unwrap();
        let mut old = Env::open(root.path(), name).unwrap();
        writer.variables_mut().next().unwrap().1.value = "b".into();
        writer.save().unwrap();
        old.push(field("another", "value"));
        assert!(matches!(old.save(), Err(Error::Stale)));
        assert!(old.is_dirty());
        assert_eq!(
            read_environment(writer.path()).unwrap(),
            [field("name", "b")]
        );
        fs::remove_file(writer.path()).unwrap();
        assert!(matches!(writer.save(), Err(Error::Stale)));
    }
}

#[test]
fn invalid_and_linked_paths_are_refused() {
    let root = tempdir().unwrap();
    for name in [
        "../outside.bru",
        "sub/x.yaml",
        "..\\outside.yml",
        "file.txt",
        ".bru",
        "workspace.yml",
    ] {
        assert!(Env::create(root.path(), name, vec![]).is_err());
    }
    #[cfg(unix)]
    {
        let other = tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), root.path().join("environments")).unwrap();
        assert!(Env::create(root.path(), "outside.yml", vec![]).is_err());
        assert!(!other.path().join("outside.yml").exists());
    }
}

#[test]
fn secret_slots_give_where_each_secret_sits_among_the_variables() {
    let (_a, doc) = open(
        "a.bru",
        "vars:secret [\n  s1\n]\nvars {\n  a: 1\n  b: 2\n}\nvars:secret [\n  s2\n]\n",
    );
    assert_eq!(doc.secret_names(), ["s1", "s2"]);
    assert_eq!(doc.secret_slots(), [0, 0]);
    let (_b, doc) = open("b.bru", "vars {\n  a: 1\n}\nvars:secret [\n  s\n]\n");
    assert_eq!(doc.secret_slots(), [1]);
    let (_c, doc) = open(
        "c.yml",
        "name: c\nvariables:\n  - name: a\n    value: '1'\n  - name: s\n    secret: true\n  - name: b\n    value: '2'\n",
    );
    assert_eq!(doc.secret_names(), ["s"]);
    assert_eq!(doc.secret_slots(), [1]);
}
