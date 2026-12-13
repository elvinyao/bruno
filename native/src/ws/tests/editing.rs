use super::*;

fn save_and_reopen(doc: &mut Document, path: &Path) -> Result<String> {
    let expected = doc.request.clone();
    assert!(doc.dirty());
    doc.save(path)?;
    assert!(!doc.dirty());
    *doc = Document::open(path)?;
    assert_eq!(doc.request, expected);
    Ok(fs::read_to_string(path)?)
}

#[test]
fn create_and_switch_auth_and_pre_request_in_both_formats() -> Result<()> {
    let dir = tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("demo.{ext}"));
        let mut doc = Document::default();
        doc.request.url = "ws://localhost/".into();
        doc.request.select_auth("basic");
        doc.request.auth[0].value = "{{user}}".into();
        doc.request.auth[1].value = "demo: #value".into();
        doc.request.pre_script = "if (true) {\n  req.setHeader('x-demo', 'ok');\n}\n".into();
        save_and_reopen(&mut doc, &path)?;
        doc.request.select_auth("bearer");
        doc.request.auth[0].value = "{{bearer}}".into();
        doc.request.pre_script = "req.setUrl('ws://localhost/new');".into();
        let text = save_and_reopen(&mut doc, &path)?;
        assert!(!text.contains("demo: #value"));
        doc.request.select_auth("apikey");
        doc.request.auth[0].value = "X-Demo".into();
        doc.request.auth[1].value = "{{demo}}".into();
        doc.request.pre_script.clear();
        let text = save_and_reopen(&mut doc, &path)?;
        assert!(!text.contains("setUrl") && !text.contains("{{bearer}}"));
        doc.request.auth[2].value = "query".into();
        let text = save_and_reopen(&mut doc, &path)?;
        assert_eq!(text.contains("queryparams"), ext == "bru");
        doc.request.select_auth("none");
        assert!(!save_and_reopen(&mut doc, &path)?.contains("{{demo}}"));
        doc.request.select_auth("inherit");
        save_and_reopen(&mut doc, &path)?;
    }
    Ok(())
}

#[test]
fn preserve_bru_comments_and_other_scripts_in_crlf_source() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("edit.bru");
    let source = "\u{feff}meta {\n  name: Demo\n  type: ws\n}\nws {\n  url: ws://localhost\n  auth: basic\n}\nauth:basic {\n  # keep\n  username:   demo\n  password: before\n  extra: abc\n}\nscript:pre-request {\n  old();\n}\nscript:post-response {\n  keep();\n}\n".replace('\n',"\r\n");
    fs::write(&path, &source)?;
    let mut doc = Document::open(&path)?;
    doc.request.auth[1].value = "{{password}}".into();
    doc.request.pre_script = "first();\n\nsecond();".into();
    let text = save_and_reopen(&mut doc, &path)?;
    assert_eq!(
        text,
        source
            .replace("before", "{{password}}")
            .replace("old();", "first();\r\n\r\n  second();")
    );
    Ok(())
}

#[test]
fn preserve_yaml_comments_and_runtime_neighbors() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("edit.yaml");
    let source = r#"info: {name: Demo, type: websocket}
websocket:
  url: ws://localhost
  auth:
    mode: bearer
    # keep token location
    token: old # keep
    extra: [a, b]
runtime:
  scripts:
    - {type: before-request, disabled: true, code: "skip();"}
    - type: before-request
      code: |-
        old();
      extra: preserve
    # keep scripts
    - type: after-response
      code: "keep();"
  variables: [{name: test, value: '1'}]
settings: {timeout: 10}
"#;
    fs::write(&path, source)?;
    let mut doc = Document::open(&path)?;
    doc.request.auth[0].value = "{{demo}}".into();
    doc.request.pre_script = "first();\nnext();".into();
    let text = save_and_reopen(&mut doc, &path)?;
    assert_eq!(
        text,
        source
            .replace("token: old", "token: \"{{demo}}\"")
            .replace("old();", "first();\n        next();")
    );
    doc.request.select_auth("none");
    assert!(doc.save(&path).is_err());
    assert_eq!(fs::read_to_string(path)?, text);
    Ok(())
}

#[test]
fn insert_missing_auth_and_script_without_replacing_other_entries() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("edit.yaml");
    for runtime in [
        "",
        "runtime: {variables: []}\n",
        "runtime:\n  scripts: []\n",
        "runtime: {scripts: [{type: after-response, code: 'keep();'}]}\n",
        "runtime:\n  scripts:\n    # existing\n    - type: after-response\n      code: 'keep();'\n",
    ] {
        let mut source =
            "info: {name: Demo, type: websocket}\nwebsocket: {url: 'ws://localhost'}\n".to_owned();
        source.push_str(runtime);
        fs::write(&path, source)?;
        let mut doc = Document::open(&path)?;
        doc.request.select_auth("bearer");
        doc.request.auth[0].value = "test".into();
        doc.request.pre_script = "run();".into();
        let text = save_and_reopen(&mut doc, &path)?;
        if runtime.contains("keep") {
            assert!(text.contains("code: 'keep();'"));
        }
        doc.request.select_auth("none");
        doc.request.pre_script = "edited();".into();
        save_and_reopen(&mut doc, &path)?;
    }
    Ok(())
}
