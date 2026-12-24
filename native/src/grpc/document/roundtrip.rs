use super::*;
use crate::grpc::{collection::Collection, hooks::Hooks, Event};
use serde_json::json;
use std::sync::mpsc;

fn reopen(doc: &mut Document, path: &Path) -> Result<()> {
    doc.save(path)?;
    let disk = Document::open(path)?;
    assert!(doc.request == disk.request);
    assert!(!disk.dirty());
    *doc = disk;
    Ok(())
}

#[tokio::test]
async fn saved_hooks_and_auth_reach_quickjs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("demo.{ext}"));
        let mut doc = Document::new();
        doc.request.set_auth("basic");
        doc.request.set_auth_field("username", "{{user}}".into());
        doc.request.set_auth_field("password", "{{pass}}".into());
        for (phase, _) in PHASES {
            doc.request.add_script(phase, "throw new Error('old');");
        }
        reopen(&mut doc, &path)?;
        let scripts=[
            "if (bru.grpc.request.authMode === 'apikey') {\n  bru.setVar('demo', 'hooked');\n}",
            "bru.setVar('sent', bru.grpc.request.message.data.text);",
            "bru.setVar('reply', bru.grpc.response.message.data.echo);",
            "bru.setVar('done', bru.grpc.response.statusCode);\n",
            "test('saved', () => {\n  expect(bru.getVar('reply')).to.equal(bru.getVar('sent'));\n  expect(bru.getVar('done')).to.equal('0');\n});",
        ];
        for ((phase, _), code) in PHASES.into_iter().zip(scripts) {
            doc.request.scripts.insert(phase.into(), code.into());
        }
        doc.request.set_auth("apikey");
        doc.request.set_auth_field("key", "x-example".into());
        doc.request.set_auth_field("value", "{{demo}}".into());
        reopen(&mut doc, &path)?;
        let mut req = doc.request.clone();
        let state = Collection::default().resolve(&mut req)?;
        let (tx, rx) = mpsc::channel();
        let mut hooks = Hooks::new(state, Default::default(), tx);
        hooks.begin(&mut req).await?;
        assert!(req
            .metadata
            .iter()
            .any(|f| f.name == "x-example" && f.value == "hooked"));
        hooks.sending(&req, json!({"text":"hello"})).await?;
        hooks.received(&req, json!({"echo":"hello"})).await;
        hooks.end(&req, &Ok(())).await;
        let mut count = 0;
        let mut passes = 0;
        for event in rx.try_iter() {
            if let Event::Script {
                error,
                passed,
                failed,
                text,
                ..
            } = event
            {
                assert!(!error && failed == 0, "{text}");
                count += 1;
                passes += passed;
            }
        }
        assert_eq!((count, passes), (5, 1));
        doc.request.scripts.remove("tests");
        reopen(&mut doc, &path)?;
        doc.request.scripts.clear();
        for mode in ["inherit", "bearer", "none", "inline", "basic"] {
            doc.request.set_auth(mode);
            reopen(&mut doc, &path).with_context(|| format!("{ext} {mode}"))?;
            assert_eq!(doc.request.auth, mode);
            assert!(doc.request.scripts.is_empty());
        }
    }
    Ok(())
}

#[test]
fn keeps_disabled_and_unrelated_source() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let yaml = r#"info: {type: grpc, name: Echo}
grpc:
  url: "{{host}}"
  auth:
    token: '{{old}}' # variable
    type: bearer # mode
    vendor: {note: keep}
runtime:
  scripts:
    - type: grpc:before-call-start
      disabled: true
      code: 'throw 0' # disabled
    - type: grpc:before-call-start
      extra: keep
      code: |- # source
        console.log('old');
    # unrelated
    - type: custom
      code: 'external()'
    - type: tests
      code: 'test("old", () => {})'
  variables: [{name: host, value: localhost}]
settings: {unknown: true}
"#;
    let bru = r#"meta {
  type: grpc
}
grpc {
  auth: bearer
  custom: untouched
}
auth:bearer {
  # variable
  token: {{old}}
  vendor: keep
}
script:grpc:before-call-start {
  console.log('old');
}
script:custom {
  external()
}
tests {
  test("old", () => {})
}
"#;
    for (ext, source, keep) in [
        (
            "yml",
            yaml,
            vec![
                "# mode",
                "# variable",
                "vendor: {note: keep}",
                "disabled: true\n      code: 'throw 0' # disabled",
                "extra: keep",
                "# source",
                "# unrelated",
                "code: 'external()'",
                "settings: {unknown: true}",
            ],
        ),
        (
            "bru",
            bru,
            vec![
                "custom: untouched",
                "# variable",
                "vendor: keep",
                "script:custom {\n  external()\n}",
            ],
        ),
    ] {
        let path = dir.path().join(format!("keep.{ext}"));
        fs::write(&path, format!("\u{feff}{}", source.replace('\n', "\r\n")))?;
        let mut doc = Document::open(&path)?;
        doc.request.set_auth_field("token", "{{changed}}".into());
        doc.request.scripts.insert(
            "grpc:before-call-start".into(),
            "const x = 1;\nconsole.log(x);".into(),
        );
        doc.request.scripts.remove("tests");
        doc.request
            .add_script("grpc:after-call-end", "console.log('finished');");
        reopen(&mut doc, &path)?;
        let text = fs::read_to_string(&path)?;
        assert!(text.starts_with('\u{feff}'));
        assert!(!text.replace("\r\n", "").contains('\n'));
        for needle in keep {
            assert!(
                text.contains(&needle.replace('\n', "\r\n")),
                "{needle} missing in {text}"
            );
        }
        assert!(!text.contains("{{old}}"));
        assert!(!text.contains("test(\"old\""));
        doc.request.scripts.clear();
        doc.request.set_auth("basic");
        reopen(&mut doc, &path)?;
        assert!(fs::read_to_string(&path)?.contains("vendor:"));
    }
    Ok(())
}

#[test]
fn flow_collections_preserve_disabled_rows_and_inline_metadata() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("flow.yaml");
    let disabled = "{type: tests, disabled: true, code: 'throw 1'}";
    let source="info: {type: grpc}\ngrpc: {auth: {type: bearer, token: '{{demo}}'}, url: '{{host}}'} # endpoint\nruntime: {scripts: [{type: tests, code: 'old()'}, DISABLED, {type: 'grpc:after-call-end', code: 'after()'}]}\n";
    fs::write(&path, source.replace("DISABLED", disabled))?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth("inherit");
    doc.request.scripts.clear();
    doc.request
        .add_script("grpc:before-call-start", "console.log('prepare');");
    reopen(&mut doc, &path)?;
    let text = fs::read_to_string(&path)?;
    assert!(text.contains(disabled));
    assert!(text.contains("# endpoint"));
    assert_eq!(
        serde_yaml_ng::from_str::<Value>(&text)?["grpc"]["auth"],
        "inherit"
    );
    doc.request.set_auth("basic");
    doc.request.set_auth_field("username", "{{user}}".into());
    doc.request
        .set_auth_field("password", "{{password}}".into());
    doc.request.scripts.clear();
    reopen(&mut doc, &path)?;
    assert!(fs::read_to_string(&path)?.contains(disabled));
    Ok(())
}

#[test]
fn removing_last_hook_keeps_yaml_comments() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("single.yaml");
    fs::write(&path,"info: {type: grpc}\ngrpc:\n  auth:\n    type: bearer # token type\n    token: '{{demo}}' # token input\nruntime:\n  scripts:\n    - type: tests # kind\n      code: |- # script\n        console.log('example');\n  # settings\n  variables: []\n")?;
    let mut doc = Document::open(&path)?;
    doc.request.scripts.clear();
    doc.request.set_auth("inherit");
    reopen(&mut doc, &path)?;
    let text = fs::read_to_string(&path)?;
    for comment in [
        "# token type",
        "# token input",
        "# kind",
        "# script",
        "# settings",
    ] {
        assert!(text.contains(comment), "{comment} missing in {text}");
    }
    Ok(())
}

#[test]
fn wsse_auth_round_trips() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("wsse.{ext}"));
        let mut doc = Document::new();
        doc.request.set_auth("wsse");
        doc.request.set_auth_field("username", "bob".into());
        doc.request.set_auth_field("password", "{{pw}}".into());
        reopen(&mut doc, &path)?;
        assert_eq!(doc.request.auth, "wsse");
        assert_eq!(doc.request.auth_fields.len(), 2);
        let text = std::fs::read_to_string(&path)?;
        assert!(text.contains("wsse"), "{text}");
    }
    Ok(())
}
