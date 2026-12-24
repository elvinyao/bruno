//! B15d: OAuth 2.0 on gRPC requests (Bruno's GrpcAuthMode `OAuth 2.0`).
use super::collection::Collection;
use super::document::{Document, Row};
use super::hooks::{with_query, Hooks};
use anyhow::Result;
use std::fs;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn value<'a>(doc: &'a Document, name: &str) -> Option<&'a str> {
    doc.request
        .auth_fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.value.as_str())
}

/// Answer one token request with `body`; return the request's form.
async fn token_server(listener: &TcpListener, body: &str) -> Result<String> {
    let (socket, _) = listener.accept().await?;
    let mut reader = BufReader::new(socket);
    let mut len = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse()?;
        }
    }
    let mut form = vec![0; len];
    reader.read_exact(&mut form).await?;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    reader.get_mut().write_all(response.as_bytes()).await?;
    Ok(String::from_utf8(form)?)
}

#[test]
fn choosing_oauth2_starts_from_bruno_defaults() {
    let mut doc = Document::new();
    doc.request.set_auth("oauth2");
    assert_eq!(doc.request.auth, "oauth2");
    assert_eq!(value(&doc, "grant_type"), Some("client_credentials"));
    assert_eq!(value(&doc, "token_placement"), Some("header"));
    assert_eq!(value(&doc, "token_header_prefix"), Some("Bearer"));
    assert_eq!(value(&doc, "auto_fetch_token"), Some("true"));
}

#[test]
fn oauth2_round_trips_in_bru_and_yml() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("Echo.{ext}"));
        let mut doc = Document::new();
        doc.request.name = "Echo".into();
        doc.request.url = "grpc://localhost:50051".into();
        doc.request.set_auth("oauth2");
        doc.request
            .set_auth_field("access_token_url", "https://id.test/token".into());
        doc.request.set_auth_field("client_id", "app".into());
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        if ext == "bru" {
            assert!(text.contains("auth: oauth2"), "{text}");
            assert!(text.contains("auth:oauth2 {"), "{text}");
            assert!(
                text.contains("access_token_url: https://id.test/token"),
                "{text}"
            );
        } else {
            assert!(text.contains("type: oauth2"), "{text}");
            assert!(text.contains("flow: client_credentials"), "{text}");
            assert!(
                text.contains("accessTokenUrl: https://id.test/token"),
                "{text}"
            );
            assert!(text.contains("clientId: app"), "{text}");
        }
        let mut reopened = Document::open(&path)?;
        assert_eq!(reopened.request.auth, "oauth2", "{ext}");
        assert_eq!(value(&reopened, "client_id"), Some("app"), "{ext}");
        assert_eq!(
            value(&reopened, "access_token_url"),
            Some("https://id.test/token")
        );
        reopened.request.set_auth_field("client_id", "other".into());
        reopened.save(&path)?;
        assert_eq!(value(&Document::open(&path)?, "client_id"), Some("other"));
        // Leaving OAuth 2.0 drops its settings.
        let mut doc = Document::open(&path)?;
        doc.request.set_auth("bearer");
        doc.request.set_auth_field("token", "t".into());
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        assert!(!text.contains("client"), "{ext}: {text}");
        assert_eq!(Document::open(&path)?.request.auth, "bearer");
    }
    Ok(())
}

#[test]
fn reads_opencollection_oauth2_written_by_bruno() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    fs::write(
        &path,
        "info:\n  name: Echo\n  type: grpc\ngrpc:\n  url: grpc://x:1\n  auth:\n    type: oauth2\n    flow: resource_owner_password_credentials\n    accessTokenUrl: https://id.test/token\n    resourceOwner:\n      username: me\n      password: pw\n    tokenConfig:\n      placement:\n        query: token\n",
    )?;
    let doc = Document::open(&path)?;
    assert_eq!(doc.request.auth, "oauth2");
    assert_eq!(value(&doc, "grant_type"), Some("password"));
    assert_eq!(value(&doc, "username"), Some("me"));
    assert_eq!(value(&doc, "token_placement"), Some("url"));
    assert_eq!(value(&doc, "token_query_key"), Some("token"));
    Ok(())
}

#[test]
fn query_placement_sets_the_url_parameter() {
    assert_eq!(
        with_query("grpc://h:1/svc?a=1&token=old", "token", "new"),
        "grpc://h:1/svc?a=1&token=new"
    );
    assert_eq!(with_query("not a url", "k", "v"), "not a url");
}

#[tokio::test]
async fn a_call_fetches_the_token_and_sends_it_as_metadata() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.bru");
    fs::write(
        &path,
        "meta {\n  name: Echo\n  type: grpc\n}\n\ngrpc {\n  url: grpc://localhost:1\n  auth: oauth2\n}\n\nauth:oauth2 {\n  grant_type: client_credentials\n  access_token_url: {{issuer}}/token\n  client_id: app\n  client_secret: s3\n  token_placement: header\n  token_header_prefix: Bearer\n  auto_fetch_token: true\n}\n",

    )?;
    let mut req = Document::open(&path)?.request;
    req.vars.insert("issuer".into(), base);
    req.metadata.push(Row {
        name: "authorization".into(),
        value: "old".into(),
        ..Default::default()
    });
    let collection = Collection {
        root: Some(dir.path().into()),
        path: Some(path),
        tokens: Some(Default::default()),
        ..Default::default()
    };
    let state = collection.resolve(&mut req)?;
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut hooks = Hooks::new(state, Default::default(), tx);
    hooks.oauth = collection.oauth(None);
    let (form, prepared) = tokio::join!(
        token_server(&listener, r#"{"access_token":"tok-1","expires_in":3600}"#),
        hooks.prepare(&mut req, false)
    );
    prepared?;
    let form = form?;
    assert!(form.contains("grant_type=client_credentials"), "{form}");
    assert_eq!(req.metadata.len(), 1);
    assert_eq!(req.metadata[0].name, "authorization");
    assert_eq!(req.metadata[0].value, "Bearer tok-1");
    // The token stays in the session: the next call reuses it.
    let mut again = Document::open(collection.path.as_ref().unwrap())?.request;
    again.vars = req.vars.clone();
    let state = collection.resolve(&mut again)?;
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut hooks = Hooks::new(state, Default::default(), tx);
    hooks.oauth = collection.oauth(None);
    hooks.prepare(&mut again, false).await?;
    assert_eq!(again.metadata[0].value, "Bearer tok-1");
    Ok(())
}

#[tokio::test]
async fn inherited_collection_oauth2_applies_and_needs_a_collection() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("opencollection.yml"),
        format!("opencollection: 1.0.0\ninfo:\n  name: C\nrequest:\n  auth:\n    type: oauth2\n    flow: client_credentials\n    accessTokenUrl: {base}/token\n    credentials:\n      clientId: app\n    tokenConfig:\n      placement:\n        query: access_token\n"),
    )?;
    let path = dir.path().join("Echo.bru");
    fs::write(
        &path,
        "meta {\n  name: Echo\n  type: grpc\n}\n\ngrpc {\n  url: grpc://localhost:1\n  auth: inherit\n}\n",
    )?;
    let mut req = Document::open(&path)?.request;
    let collection = Collection {
        root: Some(dir.path().into()),
        path: Some(path.clone()),
        tokens: Some(Default::default()),
        ..Default::default()
    };
    let state = collection.resolve(&mut req)?;
    assert_eq!(req.auth, "oauth2");
    let mut without = req.clone();
    let other_state = collection.resolve(&mut without)?;
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut hooks = Hooks::new(state, Default::default(), tx);
    hooks.oauth = collection.oauth(None);
    let (_, prepared) = tokio::join!(
        token_server(&listener, r#"{"access_token":"inh"}"#),
        hooks.prepare(&mut req, false)
    );
    prepared?;
    assert_eq!(req.url, "grpc://localhost:1?access_token=inh");
    assert!(req.metadata.is_empty());
    // Opened outside a collection there are no session tokens.
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut hooks = Hooks::new(other_state, Default::default(), tx);
    let error = hooks.prepare(&mut without, false).await.unwrap_err();
    assert!(error.to_string().contains("OAuth 2.0"), "{error}");
    Ok(())
}

fn result(name: &str, passed: bool) -> bruno_script::TestResult {
    bruno_script::TestResult {
        name: name.into(),
        passed,
        error: (!passed).then(|| "expected 1 to equal 2".into()),
    }
}

#[test]
fn test_results_are_sectioned_by_hook_and_grouped_by_message() {
    use super::response::{message_groups, section_title, Response, SECTIONS};
    let mut r = Response::default();
    assert_eq!(r.test_count(), 0);
    r.add_tests("grpc:before-call-start", None, vec![result("a", true)]);
    r.add_tests(
        "grpc:after-message-receive",
        Some(0),
        vec![result("m", true)],
    );
    r.add_tests(
        "grpc:after-message-receive",
        Some(0),
        vec![result("n", false)],
    );
    r.add_tests(
        "grpc:after-message-receive",
        Some(1),
        vec![result("m", true)],
    );
    // The call's hooks replace their results; per-message hooks add.
    r.add_tests(
        "grpc:before-call-start",
        None,
        vec![result("b", true), result("c", false)],
    );
    assert_eq!(r.results[0].len(), 2);
    assert_eq!(r.test_count(), 5);
    assert_eq!(
        section_title(SECTIONS[0].1, &r.results[0]),
        "Before Call Start Tests (2), Passed: 1, Failed: 1"
    );
    assert_eq!(
        section_title(SECTIONS[2].1, &r.results[2]),
        "After Message Receive Tests (3), Passed: 2, Failed: 1"
    );
    let groups = message_groups(&r.result_messages[2]);
    assert_eq!(groups, vec![(Some(0), 0..2), (Some(1), 2..3)]);
    assert_eq!(message_groups(&r.result_messages[0]), vec![(None, 0..2)]);
    // Sections with results start open; a toggle sticks.
    assert!(r.section_open(0));
    assert!(!r.section_open(1));
    r.toggled[0] = Some(false);
    let mut next = Response::default();
    next = r.carry(next);
    assert!(!next.section_open(0));
    assert_eq!(next.test_count(), 0);
    assert_eq!(
        super::response::phase_key("grpc:after-call-end"),
        "grpc:after-call-end"
    );
    assert_eq!(super::response::phase_key("unknown"), "tests");
}

#[tokio::test]
async fn hooks_report_their_tests_with_the_message_index() -> Result<()> {
    use super::Event;
    use serde_json::json;
    let mut req = Document::new().request;
    req.add_script(
        "grpc:before-message-send",
        "test('send', () => expect(1).to.equal(1));",
    );
    req.add_script(
        "grpc:after-message-receive",
        "test('recv', () => expect(1).to.equal(2));",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let mut hooks = Hooks::new(Default::default(), Default::default(), tx);
    hooks.sending(&req, json!({"a": 1})).await?;
    hooks.sending(&req, json!({"a": 2})).await?;
    hooks.received(&req, json!({"b": 1})).await;
    let mut seen = vec![];
    for event in rx.try_iter() {
        if let Event::Script {
            phase,
            message,
            tests,
            ..
        } = event
        {
            seen.push((phase, message, tests.len(), tests.first().map(|t| t.passed)));
        }
    }
    assert_eq!(
        seen,
        vec![
            ("grpc:before-message-send", Some(0), 1, Some(true)),
            ("grpc:before-message-send", Some(1), 1, Some(true)),
            ("grpc:after-message-receive", Some(0), 1, Some(false)),
        ]
    );
    Ok(())
}

const OAUTH2_YML: &str = "info:\n  name: Echo\n  type: grpc\n  seq: 1\n\ngrpc:\n  url: grpc://h:1\n  method: /e.E/Say\n  auth:\n    type: oauth2\n    flow: client_credentials\n    accessTokenUrl: https://id.test/token\n    credentials:\n      clientId: app\n      vendorHint: keep\n";

/// Leaving OAuth 2.0 refuses to drop keys Bruno's fields do not cover,
/// as HTTP's `set_auth` does; known-only mappings switch as before.
#[test]
fn leaving_oauth2_keeps_unknown_nested_keys() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    fs::write(&path, OAUTH2_YML)?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth("inherit");
    let err = doc.save(&path).unwrap_err();
    assert!(err.to_string().contains("extra metadata"), "{err}");
    assert_eq!(fs::read_to_string(&path)?, OAUTH2_YML);

    fs::write(&path, OAUTH2_YML.replace("      vendorHint: keep\n", ""))?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth("inherit");
    doc.save(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&fs::read_to_string(&path)?)?;
    assert_eq!(node["grpc"]["auth"].as_str(), Some("inherit"));
    Ok(())
}

/// Switching into OAuth 2.0 checks the old mapping's keys like WebSocket.
#[test]
fn entering_oauth2_keeps_unknown_keys_of_the_old_mode() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    let text = "info:\n  name: Echo\n  type: grpc\n  seq: 1\n\ngrpc:\n  url: grpc://h:1\n  method: /e.E/Say\n  auth:\n    type: bearer\n    token: abc\n    vendorHint: keep\n";
    fs::write(&path, text)?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth("oauth2");
    let err = doc.save(&path).unwrap_err();
    assert!(err.to_string().contains("extra metadata"), "{err}");
    assert_eq!(fs::read_to_string(&path)?, text);

    fs::write(&path, text.replace("    vendorHint: keep\n", ""))?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth("oauth2");
    doc.save(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&fs::read_to_string(&path)?)?;
    assert_eq!(node["grpc"]["auth"]["type"].as_str(), Some("oauth2"));
    Ok(())
}

/// The edited OAuth 2.0 value is written plain where YAML allows it and
/// quoted where a plain scalar would read back differently.
#[test]
fn oauth2_values_are_plain_unless_quoting_is_needed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    let text = OAUTH2_YML.replace("      vendorHint: keep\n", "");
    for (want, line) in [
        ("other", "clientId: other\n"),
        ("123", "clientId: \"123\"\n"),
        ("true", "clientId: \"true\"\n"),
        ("a: b", "clientId: \"a: b\"\n"),
        ("say \"hi\"", "clientId: say \"hi\"\n"),
        ("\"hi\" there", "clientId: '\"hi\" there'\n"),
        ("", "clientId: \"\"\n"),
    ] {
        fs::write(&path, &text)?;
        let mut doc = Document::open(&path)?;
        doc.request.set_auth_field("client_id", want.into());
        doc.save(&path)?;
        let saved = fs::read_to_string(&path)?;
        assert!(saved.contains(line), "{want:?}\n{saved}");
        let doc = Document::open(&path)?;
        assert_eq!(value(&doc, "client_id"), Some(want));
    }
    Ok(())
}

/// A long stream's Tests tab is one line per row (headers, `Message N`,
/// results, error lines), drawn only where on screen: the frame's shapes
/// stay few however many results arrive, and collapsing keeps the header.
#[test]
fn tests_tab_lays_out_only_the_rows_on_screen() {
    use super::response::{Response, Tab, TestLine, SECTIONS};
    use eframe::egui;
    let result = |n: usize| bruno_script::TestResult {
        name: format!("t{n}"),
        passed: n.is_multiple_of(2),
        error: (n % 2 == 1).then(|| "bad\nsecond line".into()),
    };
    let mut r = Response::default();
    for m in 0..2000 {
        r.add_tests("grpc:after-message-receive", Some(m), vec![result(m)]);
    }
    let i = SECTIONS
        .iter()
        .position(|(k, _)| *k == "grpc:after-message-receive")
        .unwrap();
    let lines = r.test_lines();
    assert_eq!(lines[0], TestLine::Section(i));
    assert_eq!(lines[1], TestLine::Message(0));
    assert_eq!(lines[2], TestLine::Result(i, 0));
    assert_eq!(
        &lines[3..7],
        [
            TestLine::Message(1),
            TestLine::Result(i, 1),
            TestLine::Error(i, 1, 0),
            TestLine::Error(i, 1, 1)
        ]
    );
    // Header + per message (label + result) + 1000 × 2 error lines + gap.
    assert_eq!(lines.len(), 1 + 2000 * 2 + 2000 + 1);
    r.tab = Tab::Tests;
    let ctx = egui::Context::default();
    crate::theme::set_fonts(&ctx, None);
    let shapes = |r: &mut Response| {
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                r.show(ui);
            });
        });
        output.shapes.len()
    };
    let mut short = Response::default();
    for m in 0..200 {
        short.add_tests("grpc:after-message-receive", Some(m), vec![result(m)]);
    }
    short.tab = Tab::Tests;
    let (long, short) = (shapes(&mut r), shapes(&mut short));
    assert!(
        long <= short + 8,
        "{long} shapes for 2000 results, {short} for 200"
    );
    r.toggled[i] = Some(false);
    assert_eq!(r.test_lines(), [TestLine::Section(i)]);
}
