mod auth;
mod b13;
mod b13_qa;
mod b13b;
mod b13b_qa_tests;
mod b15;
mod b15_qa;
mod b15d;
mod b15d_qa_tests;
mod editing;

use super::*;
use anyhow::Result;
use eframe::egui;
use futures_util::{SinkExt, StreamExt};
use std::{fs, time::Duration};
use tempfile::tempdir;
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    accept_async, accept_hdr_async,
    tungstenite::{
        handshake::server::{Request as Upgrade, Response},
        Message,
    },
};

fn field(name: &str, value: &str) -> Field {
    Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    }
}

#[test]
fn workspace_replaces_documents_only_after_confirming_edits() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("blank.yml");
    fs::write(
        &path,
        "info: {name: Blank, type: websocket}\nwebsocket: {url: 'ws://localhost'}\n",
    )?;
    let mut ws = Workspace::default();
    ws.open(Box::new(Document::open(&path)?));
    assert_eq!(ws.doc.request.name, "Blank");
    ws.doc.request.messages[0].data = "hello".to_owned();
    ws.doc.request.headers.push(field("X-Chat", "yes"));
    ws.save(&Context::default(), Some(dir.path()));
    let Some(FileAction::Save(target)) = ws.file_action.take() else {
        panic!("save not queued")
    };
    ws.doc.save(&target)?;
    assert!(!ws.is_dirty(), "{:?}", ws.error);
    ws.doc.request.name = "Draft".into();
    ws.open(Box::new(Document::open(&path)?));
    assert!(ws.pending.is_some());
    assert_eq!(ws.doc.request.name, "Draft");
    let action = ws.pending.take().unwrap();
    ws.perform(action);
    assert_eq!(ws.doc.request.name, "Blank");
    assert_eq!(ws.doc.request.messages[0].data, "hello");
    assert_eq!(ws.doc.request.headers[0].value, "yes");
    let other = dir.path().join("http.bru");
    fs::write(
        &other,
        "meta {\n  name: HTTP\n  type: http\n}\nget {\n  url: http://localhost\n}\n",
    )?;
    assert!(Document::open(&other).is_err());
    assert_eq!(ws.doc.path.as_deref(), Some(path.as_path()));
    Ok(())
}

#[test]
fn session_drop_releases_connection_and_bad_url_closes_cleanly() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let ctx = egui::Context::default();
        let selection = Selection::default();
        let mut req = Request {
            url: format!("ws://{}", listener.local_addr()?),
            ..Default::default()
        };
        let session = Session::start(&rt, &ctx, &req, None, None, &selection);
        let (stream, _) = listener.accept().await?;
        let mut socket = accept_async(stream).await?;
        wait(&session, |h| h.state == State::Connected).await;
        drop(session);
        assert!(socket.next().await.unwrap()?.is_close());
        req.url = "http://localhost".into();
        let invalid = Session::start(&rt, &ctx, &req, None, None, &selection);
        let h = wait(&invalid, |h| h.state == State::Closed).await;
        assert!(h
            .events
            .iter()
            .any(|e| e.direction == Direction::Error && e.text.contains("ws://")));
        Ok(())
    })
}

#[test]
fn create_edit_reopen_and_detect_disk_changes() -> Result<()> {
    let dir = tempdir()?;
    for ext in ["bru", "yaml", "yml"] {
        let path = dir.path().join(format!("echo.{ext}"));
        let mut doc = Document::default();
        doc.request.name = "Echo".into();
        doc.request.url = "ws://{{host}}/echo".into();
        doc.request.messages[0].data = "你好\n  {{var}}\n".into();
        doc.save(&path)?;
        assert!(!doc.dirty());
        assert!(Document::default().save(&path).is_err());
        let mut edited = Document::open(&path)?;
        assert_eq!(edited.request, doc.request);
        edited.request.headers = vec![
            field("X-Test", "{{var}}"),
            Field {
                enabled: false,
                ..field("X-Ignored", "a")
            },
        ];
        edited.request.messages.push(Payload {
            name: "bytes".into(),
            kind: "binary".into(),
            data: "AAH/".into(),
        });
        edited.request.selected = 1;
        edited.request.url.push_str("?q=1");
        edited.request.name = "Echo again".into();
        edited.save(&path)?;
        let mut reopened = Document::open(&path)?;
        assert_eq!(edited.request, reopened.request);
        reopened.request.messages.remove(0);
        reopened.request.selected = 0;
        reopened.request.headers.clear();
        reopened.save(&path)?;
        assert_eq!(reopened.request, Document::open(&path)?.request);
        fs::write(&path, "concurrent edit")?;
        reopened.request.name = "Updated".into();
        assert!(reopened.save(&path).is_err());
        assert_eq!(fs::read_to_string(&path)?, "concurrent edit");
    }
    Ok(())
}

#[test]
fn preserves_unrelated_bru_blocks_and_multiline_messages() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("example.bru");
    let raw = "\u{feff}meta {
  name: Chat
  type: ws
  seq: 42
}

ws {
  url: ws://localhost
  auth: inherit
}

headers {
  ~X-Disabled: 1
  X-Chat: {{channel}}
}

body:ws {
  name: first
  content: '''
    one
    two
  '''
}
body:ws {
  name: second
  type: json
  selected: true
  content: '''
    {
      \"x\": 1
    }
  '''
}
vars:pre-request {
  channel: local
}
docs {
  keep me
}
"
    .replace('\n', "\r\n");
    fs::write(&path, &raw)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.messages[0].data, "one\ntwo");
    assert_eq!(doc.request.messages[0].kind, "text");
    assert_eq!(doc.request.selected, 1);
    assert_eq!(doc.request.vars[0].name, "channel");
    assert!(!doc.request.headers[0].enabled);
    doc.request.url.push_str("/new");
    doc.save(&path)?;
    assert_eq!(
        fs::read_to_string(&path)?,
        raw.replace("ws://localhost", "ws://localhost/new")
    );
    doc.request.messages[1].data = "{{other}}".into();
    doc.save(&path)?;
    assert!(fs::read_to_string(&path)?.ends_with("docs {\r\n  keep me\r\n}\r\n"));
    Ok(())
}

#[test]
fn edits_open_collection_variants_without_rewriting_settings() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("example.yml");
    fs::write(
        &path,
        "info:
  name: Echo
  type: websocket
  seq: 42
websocket:
  url: ws://localhost
  message:
    - title: one
      message:
        type: json
        data: |-
          {
            \"x\": 1
          }
    - title: two
      selected: true
      message:
        type: text
        data: hello
  auth: inherit
runtime:
  variables:
    - name: greeting
      value: world
settings:
  timeout: 0 # preserve
",
    )?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.messages[0].data, "{\n  \"x\": 1\n}");
    assert_eq!(doc.request.selected, 1);
    assert_eq!(doc.request.vars[0].value, "world");
    doc.request.messages[1].data.push_str(" {{greeting}}");
    doc.request.headers.push(field("X-Test", "1"));
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(text.contains("  timeout: 0 # preserve"));
    assert!(text.contains("  auth: inherit"));
    assert_eq!(doc.request, Document::open(&path)?.request);
    Ok(())
}

fn local_test<F: std::future::Future<Output = Result<()>>>(rt: &Runtime, test: F) -> Result<()> {
    rt.block_on(async { timeout(Duration::from_secs(6), test).await? })
}

async fn wait(session: &Session, condition: impl Fn(&History) -> bool) -> History {
    loop {
        let h = session.snapshot();
        if condition(&h) {
            return h;
        }
        assert_ne!(
            h.state,
            State::Closed,
            "Unexpected close: {:?}",
            h.events.iter().map(|e| &e.text).collect::<Vec<_>>()
        );
        sleep(Duration::from_millis(5)).await;
    }
}

#[test]
fn scoped_handshake_full_duplex_echo_and_disconnect() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let dir = tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("environments"))?;
        fs::write(
            root.join("environments/test.bru"),
            format!("vars {{\n  host: {address}\n  query: a&b\n}}\n"),
        )?;
        fs::write(root.join(".env.local"), "TOPIC=sports\n")?;
        fs::write(
            root.join("collection.bru"),
            "vars:pre-request {\n  origin: local\n}\nheaders {\n  X-Source: {{origin}}\n}\n",
        )?;
        let selection = Selection {
            modules: false,
            environment: Some("test.bru".into()),
            dotenv: Some(".env.local".into()),
            ..Default::default()
        };
        let req = Request {
            url: "ws://{{host}}/chat?q={{query}}".into(),
            headers: vec![
                field("X-Topic", "{{process.env.TOPIC}}"),
                field("Sec-WebSocket-Protocol", "one"),
                field("Sec-WebSocket-Protocol", "two"),
                Field {
                    enabled: false,
                    ..field("X-Off", "1")
                },
            ],
            vars: vec![field("msg", "{{origin}} {{process.env.TOPIC}}")],
            ..Default::default()
        };
        let mock = tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let mut socket =
                accept_hdr_async(stream, |request: &Upgrade, mut response: Response| {
                    assert_eq!(request.uri().to_string(), "/chat?q=a%26b");
                    assert_eq!(request.headers()["x-topic"], "sports");
                    assert_eq!(request.headers()["x-source"], "local");
                    assert_eq!(request.headers()["sec-websocket-protocol"], "one, two");
                    assert!(!request.headers().contains_key("x-off"));
                    response
                        .headers_mut()
                        .insert("sec-websocket-protocol", "two".parse().unwrap());
                    Ok(response)
                })
                .await?;
            socket.send(Message::Ping(vec![42].into())).await?;
            assert_eq!(
                socket.next().await.unwrap()?,
                Message::Pong(vec![42].into())
            );
            socket.send(Message::text("ready")).await?;
            for expected in [
                Message::text("local sports"),
                Message::binary(vec![0, 1, 255]),
            ] {
                let received = socket.next().await.unwrap()?;
                assert_eq!(received, expected);
                socket.send(received).await?;
            }
            assert!(socket.next().await.unwrap()?.is_close());
            Ok::<_, anyhow::Error>(())
        });
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            Some(root),
            None,
            &selection,
        );
        wait(&session, |h| h.events.iter().any(|e| e.text == "ready")).await;
        session.send(&Payload {
            data: "{{msg}}".into(),
            ..Default::default()
        })?;
        session.send(&Payload {
            kind: "binary".into(),
            data: "***".into(),
            ..Default::default()
        })?;
        session.send(&Payload {
            kind: "binary".into(),
            data: "AAH/".into(),
            ..Default::default()
        })?;
        let history = wait(&session, |h| {
            h.events
                .iter()
                .any(|e| e.direction == Direction::In && e.text == "AAH/")
        })
        .await;
        assert!(history
            .events
            .iter()
            .any(|e| e.direction == Direction::In && e.text == "local sports"));
        assert!(history
            .events
            .iter()
            .any(|e| e.direction == Direction::Error && e.text.contains("Base64")));
        assert_eq!(
            history
                .events
                .iter()
                .filter(|e| e.direction == Direction::Out)
                .count(),
            2
        );
        session.disconnect();
        wait(&session, |h| h.state == State::Closed).await;
        mock.await??;
        Ok(())
    })
}

#[test]
fn cancellation_interrupts_stalled_handshake() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let req = Request {
            url: format!("ws://{}", listener.local_addr()?),
            ..Default::default()
        };
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            None,
            None,
            &Selection::default(),
        );
        let (_stream, _) = listener.accept().await?;
        session.disconnect();
        let history = wait(&session, |h| h.state == State::Closed).await;
        assert!(history.events.iter().any(|e| e.text.contains("cancelled")));
        Ok(())
    })
}

#[test]
fn peer_close_and_history_limits() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let req = Request {
            url: format!("ws://{}", listener.local_addr()?),
            ..Default::default()
        };
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            None,
            None,
            &Selection::default(),
        );
        let (stream, _) = listener.accept().await?;
        let mut socket = accept_async(stream).await?;
        for i in 0..HISTORY_SIZE + 10 {
            socket.send(Message::text(i.to_string())).await?;
        }
        socket.send(Message::text("雪".repeat(5000))).await?;
        socket.close(None).await?;
        let history = wait(&session, |h| h.state == State::Closed).await;
        assert_eq!(history.events.len(), HISTORY_SIZE);
        assert!(history.removed >= 10);
        assert!(history.events.back().unwrap().text.contains("Peer closed"));
        assert!(history
            .events
            .iter()
            .any(|e| e.text.ends_with('…') && e.text.len() < 8200));
        session.clear();
        assert!(session.snapshot().events.is_empty());
        Ok(())
    })
}

#[test]
fn collection_proxy_connects_before_websocket_upgrade() -> Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let dir = tempdir()?;
        let config = serde_json::json!({"proxy": {"enabled":true,"hostname":"127.0.0.1","port":listener.local_addr()?.port()}});
        fs::write(dir.path().join("bruno.json"), config.to_string())?;
        let req = Request {
            url: "ws://chat.invalid:8765/connect".into(),
            ..Default::default()
        };
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &req,
            Some(dir.path()),
            None,
            &Selection::default(),
        );
        let mut socket = BufReader::new(listener.accept().await?.0);
        let mut line = String::new();
        socket.read_line(&mut line).await?;
        assert!(line.starts_with("CONNECT chat.invalid:8765 "));
        loop {
            line.clear();
            assert!(socket.read_line(&mut line).await? > 0);
            if line == "\r\n" {
                break;
            }
        }
        socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await?;
        let mut peer = accept_async(socket).await?;
        peer.send(Message::text("proxied")).await?;
        wait(&session, |h| h.events.iter().any(|e| e.text == "proxied")).await;
        session.disconnect();
        assert!(peer.next().await.unwrap()?.is_close());
        Ok(())
    })
}
