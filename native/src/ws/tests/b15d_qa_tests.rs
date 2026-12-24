//! QA B15d: WebSocket OAuth 2.0 storage and handshake placement against
//! bruno-filestore / bruno-lang and `ws-event-handlers.js`.
use super::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

async fn token_server(listener: &TcpListener, body: &str) -> Result<()> {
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
    Ok(())
}

fn set(req: &mut Request, name: &str, value: &str) {
    match req.auth.iter_mut().find(|f| f.name == name) {
        Some(f) => f.value = value.into(),
        None => req.auth.push(field(name, value)),
    }
}

fn get<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.auth
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.value.as_str())
}

/// The OAuth 2.0 panel's Token Placement switch to URL.
fn place_in_url(req: &mut Request) {
    set(req, "token_placement", "url");
    req.auth.retain(|f| f.name != "token_header_prefix");
    set(req, "token_query_key", "access_token");
}

const YML: &str = "\
info:
  name: Live
  type: websocket
  seq: 3

websocket:
  url: ws://localhost:1/live
  headers:
    - name: X-Chat
      value: yes
  message:
    - title: hello
      selected: true
      message:
        type: json
        data: '{}'
  auth:
    type: oauth2
    flow: client_credentials
    accessTokenUrl: https://id.test/token
    credentials:
      clientId: app
      clientSecret: s3
      placement: body
    tokenConfig:
      id: credentials
      source: access_token
      placement:
        header: Bearer
    settings:
      autoFetchToken: true
      autoRefreshToken: false

docs: |-
  # Live
";

#[test]
fn yml_oauth2_edit_keeps_unrelated_content() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("live.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.auth_type, "oauth2");
    assert_eq!(get(&doc.request, "client_secret"), Some("s3"));
    set(&mut doc.request, "client_id", "other");
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    let auth = &node["websocket"]["auth"];
    assert_eq!(auth["credentials"]["clientId"].as_str(), Some("other"));
    assert_eq!(auth["credentials"]["clientSecret"].as_str(), Some("s3"));
    assert_eq!(
        auth["accessTokenUrl"].as_str(),
        Some("https://id.test/token")
    );
    assert_eq!(auth["settings"]["autoFetchToken"].as_bool(), Some(true));
    assert_eq!(
        node["websocket"]["headers"][0]["name"].as_str(),
        Some("X-Chat")
    );
    assert_eq!(
        node["websocket"]["message"][0]["title"].as_str(),
        Some("hello")
    );
    assert_eq!(node["docs"].as_str(), Some("# Live"));
    assert_eq!(node["info"]["seq"].as_u64(), Some(3));
    Ok(())
}

#[test]
fn yml_token_placement_switch_round_trips() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("live.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    place_in_url(&mut doc.request);
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    let placement = &node["websocket"]["auth"]["tokenConfig"]["placement"];
    assert_eq!(placement["query"].as_str(), Some("access_token"), "{text}");
    assert!(placement.get("header").is_none(), "{text}");
    let doc = Document::open(&path)?;
    assert_eq!(get(&doc.request, "token_placement"), Some("url"));
    // And back to the header.
    let mut doc = doc;
    set(&mut doc.request, "token_placement", "header");
    doc.request.auth.retain(|f| f.name != "token_query_key");
    set(&mut doc.request, "token_header_prefix", "Token");
    doc.save(&path)?;
    let doc = Document::open(&path)?;
    assert_eq!(get(&doc.request, "token_placement"), Some("header"));
    assert_eq!(get(&doc.request, "token_header_prefix"), Some("Token"));
    Ok(())
}

const BRU: &str = "meta {
  name: Live
  type: ws
  seq: 3
}

ws {
  url: ws://localhost:1/live
  body: ws
  auth: oauth2
}

headers {
  X-Chat: yes
}

auth:oauth2 {
  grant_type: client_credentials
  access_token_url: https://id.test/token
  client_id: app
  client_secret: s3
  token_placement: header
  token_header_prefix: Bearer
  auto_fetch_token: true
}

body:ws {
  name: hello
  type: json
  content: '''
    {}
  '''
}

docs {
  # Live
}
";

#[test]
fn bru_oauth2_edit_keeps_the_other_blocks() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("live.bru");
    fs::write(&path, BRU)?;
    let mut doc = Document::open(&path)?;
    place_in_url(&mut doc.request);
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let block = |t: &str, name: &str| -> String {
        let start = t.find(&format!("{name} {{")).unwrap();
        let end = start + t[start..].find("\n}\n").unwrap();
        t[start..end].to_owned()
    };
    for name in ["meta", "ws", "headers", "body:ws", "docs"] {
        assert_eq!(block(&text, name), block(BRU, name), "{name}\n{text}");
    }
    let auth = block(&text, "auth:oauth2");
    assert!(auth.contains("token_placement: url"), "{auth}");
    assert!(auth.contains("token_query_key: access_token"), "{auth}");
    assert!(!auth.contains("token_header_prefix"), "{auth}");
    assert!(auth.contains("client_secret: s3"), "{auth}");
    Ok(())
}

/// Leaving OAuth 2.0 in a .yml writes the new mode, not the nested mapping.
#[test]
fn yml_leaving_oauth2_for_bearer_drops_the_mapping() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("live.yml");
    fs::write(&path, YML)?;
    let mut doc = Document::open(&path)?;
    doc.request.select_auth("bearer");
    set(&mut doc.request, "token", "t1");
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    let node: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    assert_eq!(node["websocket"]["auth"]["type"].as_str(), Some("bearer"));
    assert_eq!(node["websocket"]["auth"]["token"].as_str(), Some("t1"));
    assert!(!text.contains("clientId"), "{text}");
    Ok(())
}

/// A request header `Authorization` is replaced by the token, as
/// `wsRequest.headers['Authorization'] = ...` does.
#[test]
fn header_placement_replaces_a_request_authorization_header() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let ws = TcpListener::bind("127.0.0.1:0").await?;
        let issuer = TcpListener::bind("127.0.0.1:0").await?;
        let mut req = Request {
            url: format!("ws://{}/live", ws.local_addr()?),
            ..Default::default()
        };
        req.headers.push(field("Authorization", "Basic old"));
        req.headers.push(field("X-Keep", "1"));
        req.select_auth("oauth2");
        set(
            &mut req,
            "access_token_url",
            &format!("http://{}/token", issuer.local_addr()?),
        );
        set(&mut req, "client_id", "app");
        let session = Session::start_with(
            &rt,
            &egui::Context::default(),
            Some(Default::default()),
            &req,
            None,
            None,
            &Selection::default(),
        );
        token_server(&issuer, r#"{"access_token":"h-1"}"#).await?;
        let (stream, _) = ws.accept().await?;
        let _socket = accept_hdr_async(stream, |upgrade: &Upgrade, response: Response| {
            let values: Vec<_> = upgrade.headers().get_all("authorization").iter().collect();
            assert_eq!(values, ["Bearer h-1"]);
            assert_eq!(upgrade.headers()["x-keep"], "1");
            Ok(response)
        })
        .await?;
        wait(&session, |h| h.state == State::Connected).await;
        session.disconnect();
        Ok(())
    })
}

/// Query placement with the key already in the URL: `searchParams.set`
/// replaces it in place (Bruno means to; its WS handler sets the token on
/// the source request's URL, see the report).
#[test]
fn query_placement_replaces_the_key_in_place() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let ws = TcpListener::bind("127.0.0.1:0").await?;
        let issuer = TcpListener::bind("127.0.0.1:0").await?;
        let mut req = Request {
            url: format!("ws://{}/live?access_token=old&x=1", ws.local_addr()?),
            ..Default::default()
        };
        req.select_auth("oauth2");
        set(
            &mut req,
            "access_token_url",
            &format!("http://{}/token", issuer.local_addr()?),
        );
        set(&mut req, "client_id", "app");
        place_in_url(&mut req);
        let session = Session::start_with(
            &rt,
            &egui::Context::default(),
            Some(Default::default()),
            &req,
            None,
            None,
            &Selection::default(),
        );
        token_server(&issuer, r#"{"access_token":"q-1"}"#).await?;
        let (stream, _) = ws.accept().await?;
        let _socket = accept_hdr_async(stream, |upgrade: &Upgrade, response: Response| {
            assert_eq!(upgrade.uri().query(), Some("access_token=q-1&x=1"));
            Ok(response)
        })
        .await?;
        wait(&session, |h| h.state == State::Connected).await;
        session.disconnect();
        Ok(())
    })
}
