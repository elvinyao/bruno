// Request docs, tags, pre-request variable data types and the inherited
// timeout, in the shapes Bruno's bru-lang and filestore write them.
use bruno_files::*;
use std::fs;
use tempfile::{tempdir, TempDir};

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Field::default()
    }
}
fn typed(name: &str, value: &str, data_type: &str) -> Field {
    Field {
        data_type: data_type.into(),
        ..field(name, value)
    }
}
fn doc(name: &str, input: &str) -> (TempDir, Document) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, input).unwrap();
    (dir, Document::open(&path).unwrap())
}
fn save(doc: &mut Document) -> String {
    let expected = doc.request.clone();
    doc.save().unwrap();
    assert!(!doc.is_dirty());
    assert_eq!(Document::open(doc.path()).unwrap().request, expected);
    fs::read_to_string(doc.path()).unwrap()
}

const PLAIN_BRU: &str = "meta {\n  name: Plain\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://example.com\n  body: none\n  auth: none\n}\n\nvars:pre-request {\n  a: 1\n}\n";
const PLAIN_YML: &str = "info:\n  name: Plain\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\nruntime:\n  variables:\n    - name: a\n      value: '1'\n";

const RICH_BRU: &str = "meta {
  name: Typed
  type: http
  seq: 1
  tags: [
    smoke
    regression
  ]
}

get {
  url: https://example.com
  body: none
  auth: none
}

vars:pre-request {
  @number
  count: 42
  @boolean
  @description('flag')
  flag: true
  plain: x
}

settings {
  encodeUrl: false
  timeout: inherit
}

docs {
  # Title

  Some *text*
}
";

const RICH_YML: &str = "info:
  name: Typed
  type: http
  seq: 1
  tags:
    - smoke
    - regression
http:
  method: GET
  url: https://example.com
runtime:
  variables:
    - name: count
      value:
        type: number
        data: '42'
    - name: flag
      value:
        type: boolean
        data: 'true'
      description: flag
    - name: plain
      value: x
settings:
  encodeUrl: true
  timeout: inherit
docs: |-
  # Title

  Some *text*
";

#[test]
fn files_without_docs_tags_or_types_gain_no_noise() {
    for (name, input) in [("a.bru", PLAIN_BRU), ("a.yml", PLAIN_YML)] {
        let (_dir, mut d) = doc(name, input);
        assert_eq!(d.request.docs, "");
        assert!(d.request.tags.is_empty());
        assert_eq!(d.request.vars, vec![field("a", "1")]);
        assert_eq!(d.request.settings.timeout_ms, None);
        assert_eq!(d.render().unwrap(), input);
        d.request.vars[0].value = "2".into();
        let out = save(&mut d);
        assert_eq!(out, input.replace("a: 1", "a: 2").replace("'1'", "\"2\""));
    }
}

#[test]
fn reads_docs_tags_types_and_inherited_timeout() {
    for (name, input) in [("a.bru", RICH_BRU), ("a.yml", RICH_YML)] {
        let (_dir, d) = doc(name, input);
        let r = &d.request;
        assert_eq!(r.docs, "# Title\n\nSome *text*", "{name}");
        assert_eq!(r.tags, ["smoke", "regression"]);
        assert_eq!(
            r.vars,
            vec![
                typed("count", "42", "number"),
                Field {
                    description: "flag".into(),
                    ..typed("flag", "true", "boolean")
                },
                field("plain", "x"),
            ]
        );
        assert_eq!(r.settings.timeout_ms, None);
        assert_eq!(d.render().unwrap(), input);
    }
}

#[test]
fn bru_edits_write_bruno_shapes() {
    let (_dir, mut d) = doc("a.bru", RICH_BRU);
    d.request.tags.push("new-tag".into());
    d.request.vars[0].data_type = "object".into();
    d.request.vars[0].value = "{\n  \"a\": 1\n}".into();
    d.request.vars[1].data_type.clear();
    d.request.vars[2].data_type = "number".into();
    d.request.vars.push(Field {
        description: "d".into(),
        ..typed("added", "false", "boolean")
    });
    d.request.docs = "# Changed".into();
    d.request.settings.timeout_ms = Some(500);
    let out = save(&mut d);
    let expected = RICH_BRU
        .replace("    regression\n  ]", "    regression\n    new-tag\n  ]")
        .replace(
            "  @number\n  count: 42",
            "  @object\n  count: '''\n    {\n      \"a\": 1\n    }\n  '''",
        )
        .replace(
            "  @boolean\n  @description('flag')",
            "  @description('flag')",
        )
        .replace(
            "  plain: x\n",
            "  @number\n  plain: x\n  @boolean\n  @description(\"d\")\n  added: false\n",
        )
        .replace("timeout: inherit", "timeout: 500")
        .replace("  # Title\n\n  Some *text*\n", "  # Changed\n");
    assert_eq!(out, expected);

    // Rename and delete typed rows, clear tags and docs, inherit again.
    d.request.vars[0].name = "renamed".into();
    d.request.vars.remove(3);
    d.request.vars.remove(2);
    d.request.tags.clear();
    d.request.docs.clear();
    d.request.settings.timeout_ms = None;
    let out = save(&mut d);
    assert!(!out.contains("tags"), "{out}");
    assert!(!out.contains("docs"), "{out}");
    assert!(!out.contains("plain") && !out.contains("added"), "{out}");
    assert!(out.contains("  @object\n  renamed: '''"), "{out}");
    assert!(out.contains("timeout: inherit"), "{out}");
    assert!(out.ends_with("timeout: inherit\n}\n"), "{out}");
}

#[test]
fn bru_rejects_tags_bruno_cannot_list() {
    let (_dir, mut d) = doc("a.bru", PLAIN_BRU);
    d.request.tags = vec!["two words".into()];
    assert!(matches!(d.save(), Err(Error::Invalid(_))));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), PLAIN_BRU);
}

#[test]
fn bru_adds_tags_docs_and_a_settings_block_to_a_plain_file() {
    let (_dir, mut d) = doc("a.bru", PLAIN_BRU);
    d.request.tags = vec!["smoke".into(), "日本語".into()];
    d.request.docs = "Hello\n\n- item".into();
    d.request.settings.encode_url = true;
    let out = save(&mut d);
    assert!(out.starts_with(
        "meta {\n  name: Plain\n  type: http\n  seq: 1\n  tags: [\n    smoke\n    日本語\n  ]\n}\n"
    ));
    assert!(out.contains("settings {\n  encodeUrl: true\n  timeout: inherit\n}\n"));
    assert!(out.ends_with("docs {\n  Hello\n  \n  - item\n}\n"), "{out}");
}

#[test]
fn yaml_edits_write_opencollection_shapes() {
    let (_dir, mut d) = doc("a.yml", RICH_YML);
    d.request.tags = vec!["smoke".into(), "with space".into()];
    d.request.vars[0].data_type.clear();
    d.request.vars[1].data_type = "object".into();
    d.request.vars[1].name = "renamed".into();
    d.request.vars[2].data_type = "number".into();
    d.request.vars.push(typed("added", "1", "number"));
    d.request.docs = "# Changed".into();
    d.request.settings.timeout_ms = Some(500);
    let out = save(&mut d);
    // save() checks the reloaded request; the raw text keeps other content.
    for text in [
        "with space",
        "renamed",
        "type: \"object\"",
        "data: 'true'",
        "timeout: 500",
        "Changed",
    ] {
        assert!(out.contains(text), "{text}\n{out}");
    }
    assert!(out.contains("info:\n  name: Typed\n  type: http\n  seq: 1\n"));
    d.request.tags.clear();
    d.request.docs.clear();
    d.request.vars.truncate(1);
    d.request.settings.timeout_ms = None;
    let out = save(&mut d);
    assert!(!out.contains("tags") && !out.contains("Changed"), "{out}");
    assert!(out.contains("timeout: \"inherit\""), "{out}");
}

#[test]
fn yaml_adds_docs_tags_and_settings_to_a_plain_file() {
    let (_dir, mut d) = doc("a.yml", PLAIN_YML);
    d.request.tags = vec!["smoke".into()];
    d.request.docs = "Hello".into();
    d.request.vars[0].data_type = "number".into();
    d.request.settings.follow_redirects = false;
    let out = save(&mut d);
    for text in [
        "tags:",
        "- smoke",
        "docs: Hello",
        // A plain value that gains a type becomes a block, as Bruno writes it.
        "      value:\n        type: number\n        data: '1'\n",
        "timeout: inherit",
    ] {
        assert!(out.contains(text), "{text}\n{out}");
    }
    // Back to the implicit string type: the value returns to the key's line.
    d.request.vars[0].data_type.clear();
    let out = save(&mut d);
    assert!(out.contains("    - name: a\n      value: \"1\"\n"), "{out}");
}

#[test]
fn collection_scope_variables_keep_their_data_type() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"c\"}",
    )
    .unwrap();
    fs::write(
        dir.path().join("collection.bru"),
        "vars:pre-request {\n  @number\n  n: 1\n}\n",
    )
    .unwrap();
    let mut settings = CollectionSettings::open(dir.path()).unwrap();
    assert_eq!(settings.scope().vars, vec![typed("n", "1", "number")]);
    settings.scope_mut().vars[0].data_type = "boolean".into();
    settings.scope_mut().vars[0].value = "true".into();
    settings.save().unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("collection.bru")).unwrap(),
        "vars:pre-request {\n  @boolean\n  n: true\n}\n"
    );
}
