//! QA B15d: gRPC OAuth 2.0 storage (bruno-lang `auth:oauth2`,
//! bruno-filestore `toOpenCollectionOAuth2`) and token placement
//! (`placeOAuth2Token`).
use super::document::Document;
use super::hooks::with_query;
use anyhow::Result;
use std::fs;

fn value<'a>(doc: &'a Document, name: &str) -> Option<&'a str> {
    doc.request
        .auth_fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.value.as_str())
}

/// What the OAuth 2.0 panel does when Token Placement changes
/// (`oauth2/ui.rs`): swap the prefix for the query key.
fn place_in_url(doc: &mut Document) {
    doc.request.set_auth_field("token_placement", "url".into());
    doc.request
        .auth_fields
        .retain(|f| f.name != "token_header_prefix");
    doc.request
        .set_auth_field("token_query_key", "access_token".into());
}

const YML: &str = "\
info:
  name: Echo
  type: grpc
  seq: 4
  tags:
    - smoke

grpc:
  url: grpc://localhost:50051
  method: /echo.Echo/Say
  methodType: unary
  protoFilePath: protos/echo.proto
  metadata:
    - name: x-trace
      value: abc
    - name: x-off
      value: '1'
      disabled: true
  message:
    - title: first
      message: '{\"a\": 1}'
  auth:
    type: oauth2
    flow: client_credentials
    accessTokenUrl: https://id.test/token
    credentials:
      clientId: app
      clientSecret: s3
      placement: body
    scope: read
    tokenConfig:
      id: credentials
      source: access_token
      placement:
        header: Bearer
    settings:
      autoFetchToken: true
      autoRefreshToken: false

runtime:
  scripts:
    - type: before-request
      code: bru.setVar('a', 1)

docs: |-
  # Echo
  Say hello
";

/// Changing one OAuth 2.0 setting in a .yml leaves every other line alone.
#[test]
fn yml_oauth2_edit_changes_only_that_setting() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.auth, "oauth2");
    assert_eq!(value(&doc, "client_id"), Some("app"));
    assert_eq!(value(&doc, "token_placement"), Some("header"));
    assert_eq!(value(&doc, "auto_refresh_token"), Some("false"));
    doc.request.set_auth_field("client_id", "other".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let before: Vec<&str> = YML.lines().collect();
    let after: Vec<&str> = text.lines().collect();
    let changed: Vec<(usize, &str, &str)> = before
        .iter()
        .zip(&after)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| (i, *a, *b))
        .collect();
    assert_eq!(before.len(), after.len(), "{text}");
    assert_eq!(changed.len(), 1, "{text}");
    assert_eq!(changed[0].0, 26, "{text}");
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    assert_eq!(
        node["grpc"]["auth"]["credentials"]["clientId"].as_str(),
        Some("other")
    );
    Ok(())
}

/// bruno-filestore's `stringifyYml` writes plain scalars (`defaultStringType:
/// 'PLAIN'`); the edited value should look like the lines around it.
#[test]
fn yml_oauth2_edit_writes_plain_scalars() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth_field("client_id", "other".into());
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(text.contains("\n      clientId: other\n"), "{text}");
    Ok(())
}

/// Unknown keys inside the OAuth 2.0 mapping (Bruno keeps
/// `additionalParameters` there) survive an edit.
#[test]
fn yml_oauth2_edit_keeps_additional_parameters() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    let text = YML.replace(
        "    scope: read\n",
        "    scope: read\n    additionalParameters:\n      - name: audience\n        value: api\n        placement: body\n",
    );
    fs::write(&path, &text)?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth_field("scope", "write".into());
    doc.save(&path)?;
    let saved = fs::read_to_string(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&saved)?;
    assert_eq!(node["grpc"]["auth"]["scope"].as_str(), Some("write"));
    assert!(saved.contains("name: audience"), "{saved}");
    assert!(saved.contains("docs: |-"), "{saved}");
    Ok(())
}

/// Token Placement Header → URL in a .yml: Bruno writes
/// `tokenConfig.placement.query` only.
#[test]

fn yml_token_placement_switch_round_trips() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    place_in_url(&mut doc);
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    let placement = &node["grpc"]["auth"]["tokenConfig"]["placement"];
    assert_eq!(placement["query"].as_str(), Some("access_token"), "{text}");
    assert!(placement.get("header").is_none(), "{text}");
    let doc = Document::open(&path)?;
    assert_eq!(value(&doc, "token_placement"), Some("url"));
    assert_eq!(value(&doc, "token_query_key"), Some("access_token"));
    assert_eq!(value(&doc, "token_header_prefix"), None);
    Ok(())
}

/// Password grant: `resource_owner_password_credentials` with a
/// `resourceOwner` mapping in .yml, `password` in .bru.
#[test]
fn password_grant_round_trips_in_both_formats() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("Echo.{ext}"));
        let mut doc = Document::new();
        doc.request.name = "Echo".into();
        doc.request.url = "grpc://h:1".into();
        doc.request.set_auth("oauth2");
        doc.request.set_auth_field("grant_type", "password".into());
        doc.request.set_auth_field("username", "me".into());
        doc.request.set_auth_field("password", "pw".into());
        doc.save(&path)?;
        let text = fs::read_to_string(&path)?;
        if ext == "yml" {
            assert!(
                text.contains("flow: resource_owner_password_credentials"),
                "{text}"
            );
            let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
            assert_eq!(
                node["grpc"]["auth"]["resourceOwner"]["username"].as_str(),
                Some("me")
            );
        } else {
            assert!(text.contains("grant_type: password"), "{text}");
        }
        let doc = Document::open(&path)?;
        assert_eq!(value(&doc, "grant_type"), Some("password"), "{ext}");
        assert_eq!(value(&doc, "password"), Some("pw"), "{ext}");
    }
    Ok(())
}

const BRU: &str = "meta {
  name: Echo
  type: grpc
  seq: 2
}

grpc {
  url: grpc://localhost:50051
  method: /echo.Echo/Say
  body: grpc
  auth: oauth2
}

metadata {
  x-trace: abc
  ~x-off: 1
}

auth:oauth2 {
  grant_type: client_credentials
  access_token_url: https://id.test/token
  refresh_token_url:
  client_id: app
  client_secret: s3
  scope: read
  credentials_placement: body
  credentials_id: credentials
  token_placement: header
  token_header_prefix: Bearer
  auto_fetch_token: true
  auto_refresh_token: false
}

body:grpc {
  name: first
  content: '''
    {\"a\": 1}
  '''
}

vars:pre-request {
  token: abc
}

script:pre-request {
  bru.setVar('a', 1)
}

docs {
  # Echo
}
";

/// The .bru OAuth 2.0 block is rewritten, the other blocks are not.
#[test]
fn bru_oauth2_edit_keeps_the_other_blocks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.bru");
    fs::write(&path, BRU)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(value(&doc, "scope"), Some("read"));
    place_in_url(&mut doc);
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let block = |t: &str, name: &str| -> String {
        let start = t.find(&format!("{name} {{")).unwrap();
        let end = start + t[start..].find("\n}\n").unwrap();
        t[start..end].to_owned()
    };
    for name in [
        "meta",
        "grpc",
        "metadata",
        "body:grpc",
        "vars:pre-request",
        "script:pre-request",
        "docs",
    ] {
        assert_eq!(block(&text, name), block(BRU, name), "{name}\n{text}");
    }
    let auth = block(&text, "auth:oauth2");
    assert!(auth.contains("token_placement: url"), "{auth}");
    assert!(auth.contains("token_query_key: access_token"), "{auth}");
    assert!(!auth.contains("token_header_prefix"), "{auth}");
    let doc = Document::open(&path)?;
    assert_eq!(value(&doc, "token_placement"), Some("url"));
    Ok(())
}

/// Leaving OAuth 2.0 for Inherit writes `auth: inherit` (.yml scalar) and
/// drops the nested mapping.
#[test]
fn leaving_oauth2_for_inherit_drops_the_mapping() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    doc.request.set_auth("inherit");
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    assert_eq!(node["grpc"]["auth"].as_str(), Some("inherit"), "{text}");
    assert!(!text.contains("clientId"), "{text}");
    assert!(text.contains("x-trace"), "{text}");
    Ok(())
}

/// `url.searchParams.set` keeps an existing key where it is.
#[test]
fn query_placement_keeps_the_key_in_place() {
    assert_eq!(
        with_query("grpc://h:1/svc?token=old&a=1", "token", "new"),
        "grpc://h:1/svc?token=new&a=1"
    );
}

#[test]
fn query_placement_on_a_url_without_path_or_query() {
    assert_eq!(
        with_query("grpc://localhost:50051", "access_token", "t k"),
        "grpc://localhost:50051?access_token=t+k"
    );
    // A URL with an unresolved host is left alone, as Bruno's catch does.
    assert_eq!(with_query("{{host}}/svc", "k", "v"), "{{host}}/svc");
}

/// `groupResultsByMessage` groups consecutive results only: results for
/// message 1, 2, then 1 again make three groups.
#[test]
fn message_groups_are_consecutive_runs_like_bruno() {
    use super::response::{message_groups, Response};
    let ok = |name: &str| bruno_script::TestResult {
        name: name.into(),
        passed: true,
        error: None,
    };
    let mut r = Response::default();
    r.add_tests("grpc:before-message-send", Some(0), vec![ok("a"), ok("b")]);
    r.add_tests("grpc:before-message-send", Some(1), vec![ok("c")]);
    r.add_tests("grpc:before-message-send", Some(0), vec![ok("d")]);
    r.add_tests("grpc:before-message-send", Some(1), vec![]);
    let i = super::response::SECTIONS
        .iter()
        .position(|(k, _)| *k == "grpc:before-message-send")
        .unwrap();
    assert_eq!(
        message_groups(&r.result_messages[i]),
        vec![(Some(0), 0..2), (Some(1), 2..3), (Some(0), 3..4)]
    );
    let order: Vec<&str> = r.results[i].iter().map(|t| t.name.as_str()).collect();
    assert_eq!(order, ["a", "b", "c", "d"]);
    // A call hook's results replace the earlier ones; per-message ones stay.
    r.add_tests("grpc:after-call-end", None, vec![ok("x")]);
    r.add_tests("grpc:after-call-end", None, vec![ok("y")]);
    let end = super::response::SECTIONS
        .iter()
        .position(|(k, _)| *k == "grpc:after-call-end")
        .unwrap();
    assert_eq!(r.results[end].len(), 1);
    assert_eq!(r.results[i].len(), 4);
}
