use super::*;
use crate::engine::Engine;
use bruno_files::{Document, Field, Request};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

async fn mock(response: Value) -> Result<(String, JoinHandle<Result<(String, String)>>)> {
    mock_body("application/json", response.to_string()).await
}

async fn mock_body(
    mime: &'static str,
    data: String,
) -> Result<(String, JoinHandle<Result<(String, String)>>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let url = format!("http://{}/graphql", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        let mut read = BufReader::new(&mut socket);
        let mut headers = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            ensure!(read.read_line(&mut line).await? > 0, "Missing headers");
            if line == "\r\n" {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse()?;
            }
            headers.push_str(&line);
        }
        let mut body = vec![0; length];
        read.read_exact(&mut body).await?;
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}", data.len()
        );
        socket.write_all(reply.as_bytes()).await?;
        Ok((headers, String::from_utf8(body)?))
    });
    Ok((url, task))
}

fn request(url: String) -> Request {
    Request {
        url,
        name: "Lookup".into(),
        method: "POST".into(),
        body_type: "graphql".into(),
        graphql: Graphql {
            query: "query One { a } query Two($id: ID!) { person(id: $id) { name } }".into(),
            variables: r#"{"id":"{{id}}"}"#.into(),
            operation_name: "Two".into(),
        },
        ..Default::default()
    }
}

#[tokio::test]
async fn graphql_post_runs_scripts_and_assertions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (url, wire) = mock(json!({"data":{"person":{"name":"Ann"}}})).await?;
    let mut req = request(url);
    req.pre_script = r#"
        bru.setVar("id", 'a"b');
        const body = req.getBody();
        req.setHeader("X-Op", body.operationName);
        body.variables.count = 7;
        req.setBody(body);
    "#
    .into();
    req.post_script = "bru.setVar('person', res.getBody().data.person.name);".into();
    req.tests = r#"test('value', () => {
        expect(bru.getVar('person')).to.equal("Ann");
        expect(req.getBody().variables.id).to.equal('a"b');
    });"#
        .into();
    req.assertions.push(Field {
        data_type: String::new(),
        description: String::new(),
        name: "res.body.data.person.name".into(),
        value: "eq Ann".into(),
        enabled: true,
    });
    let path = dir.path().join("lookup.bru");
    Document::create(&path, req)?;
    let saved = Document::open(&path)?.request;
    let reply = Engine::new()?
        .send(saved, None, None, Default::default())
        .await?;
    let (headers, body) = wire.await??;
    assert!(headers.starts_with("POST /graphql HTTP/1.1"));
    assert!(headers
        .to_ascii_lowercase()
        .contains("content-type: application/json"));
    assert!(headers.to_ascii_lowercase().contains("x-op: two"));
    let payload: Value = serde_json::from_str(&body)?;
    assert_eq!(payload["operationName"], "Two");
    assert_eq!(payload["variables"], json!({"id":"a\"b", "count":7}));
    assert!(payload["query"].as_str().unwrap().contains("query One"));
    assert_eq!(reply.status, 200);
    assert!(!reply.failed, "{:?}", reply.errors);
    let r = &reply.results;
    let rows: Vec<_> = [&r.pre, &r.post, &r.tests, &r.assertions]
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| row.passed), "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn graphql_get_encodes_arguments_and_preserves_other_url_params() -> Result<()> {
    let (url, wire) = mock(json!({"data":{"node":1}})).await?;
    let mut req = request(format!(
        "{url}?tag=a&tag=b&operationName=Stale&query=bad&variables=old"
    ));
    req.method = "GET".into();
    req.graphql.query = "query Two { {{field}} }".into();
    req.graphql.variables = r#"{"n":{{number}},"tag":"a&b+#"}"#.into();
    req.pre_script = "bru.setVar('number', 4); bru.setVar('field','node');".into();
    Engine::new()?
        .send(req, None, None, Default::default())
        .await?;
    let (headers, body) = wire.await??;
    let line = headers.lines().next().unwrap();
    assert!(line.starts_with("GET /graphql?tag=a&tag=b&"), "{line}");
    assert!(line.contains("operationName=Two"));
    assert!(line.contains("query=query+Two+%7B+node+%7D"));
    assert!(line.contains("%22n%22%3A4"));
    assert!(line.contains("a%26b%2B%23"));
    assert!(!line.contains("Stale") && !line.contains("bad") && !line.contains("old"));
    assert!(body.is_empty());
    Ok(())
}

#[test]
fn graphql_operation_validation() -> Result<()> {
    let document = r#"# query Fake { ignored }
      fragment Fields on Item { name }
      query Read { item(text:"query Fake {a}") { ...Fields } }
      mutation Write { save }
    "#;
    assert_eq!(operations(document)?.len(), 2);
    for (method, query, op, vars, expected) in [
        ("POST", document, "", "{}", "Select"),
        ("GET", document, "Write", "{}", "POST"),
        ("POST", document, "Fake", "", "missing"),
        ("POST", document, "Read", "[]", "object"),
        ("POST", document, "Read", "{broken", "JSON"),
        ("POST", "query A { a } query A { b }", "A", "", "Duplicate"),
    ] {
        let mut wire = bruno_http::Request {
            method: method.into(),
            body: script_body(&Graphql {
                query: query.into(),
                operation_name: op.into(),
                variables: vars.into(),
            }),
            ..Default::default()
        };
        let error = prepare(&mut wire)
            .err()
            .context("expected validation error")?;
        assert!(error.to_string().contains(expected), "{error}");
    }
    let mut wire = bruno_http::Request {
        body: r#"{"query":"{ __typename }"}"#.into(),
        ..Default::default()
    };
    prepare(&mut wire)?;
    assert_eq!(wire.body, r#"{"query":"{ __typename }"}"#);
    Ok(())
}

#[tokio::test]
async fn graphql_introspection_shares_auth_but_skips_scripts() -> Result<()> {
    let (url, wire) = mock(json!({"data":{"__schema":{
        "queryType":{"name":"Root"},
        "types":[
            {"kind":"SCALAR","name":"ID"},
            {"kind":"OBJECT","name":"Root","fields":[{
                "name":"people","args":[{"name":"id","type":{"name":"ID"}}],
                "type":{"kind":"NON_NULL","ofType":{"kind":"LIST","ofType":{"name":"Person"}}}
            }]},
            {"kind":"OBJECT","name":"__Type"}
        ]
    }}}))
    .await?;
    let mut req = request(url);
    req.pre_script = "throw new Error('should not run')".into();
    req.auth_type = "bearer".into();
    req.auth.push(Field {
        data_type: String::new(),
        description: String::new(),
        name: "token".into(),
        value: "synthetic".into(),
        enabled: true,
    });
    let schema = Engine::new()?
        .introspect(req, None, None, Default::default())
        .await?;
    let (headers, body) = wire.await??;
    assert!(headers
        .to_ascii_lowercase()
        .contains("authorization: bearer synthetic"));
    let payload: Value = serde_json::from_str(&body)?;
    assert_eq!(
        operations(payload["query"].as_str().unwrap())?[0].name,
        "IntrospectionQuery"
    );
    // Like graphql-js's type map, introspection types are kept.
    assert_eq!(schema.types.len(), 3);
    assert_eq!(schema.query.as_deref(), Some("Root"));
    let field = &schema.get("Root").unwrap().fields[0];
    assert_eq!(field.name, "people");
    assert_eq!(field.args[0].ty.as_ref().unwrap().text, "ID");
    let ty = field.ty.as_ref().unwrap();
    assert_eq!(
        (ty.text.as_str(), ty.named.as_str()),
        ("[Person]!", "Person")
    );
    assert!(Schema::parse(200, br#"{"errors":[{"message":"disabled"}]}"#).is_err());
    Ok(())
}

#[tokio::test]
async fn subscription_negotiates_sse_and_streams_the_selected_operation() -> Result<()> {
    use std::sync::{Arc, Mutex};
    let events = "event: next\ndata: {\"data\":{\"a\":1}}\n\nevent: complete\ndata:\n\n";
    let (url, wire) = mock_body("text/event-stream", events.into()).await?;
    let mut req = request(url);
    req.graphql.query = "query One { a } subscription Two { a }".into();
    req.graphql.variables.clear();
    req.headers.push(Field {
        data_type: String::new(),
        description: String::new(),
        name: "accept".into(),
        value: "application/json".into(),
        enabled: true,
    });
    let mut engine = Engine::new()?;
    let received = Arc::new(Mutex::new(Vec::new()));
    let capture = received.clone();
    engine.on_sse = Some(Arc::new(move |_, bytes| {
        capture.lock().unwrap().extend_from_slice(bytes)
    }));
    let reply = engine.send(req, None, None, Default::default()).await?;
    let (headers, body) = wire.await??;
    assert_eq!(headers.to_lowercase().matches("accept: ").count(), 1);
    assert!(headers.to_lowercase().contains("accept: text/event-stream"));
    assert_eq!(
        serde_json::from_str::<Value>(&body)?["operationName"],
        "Two"
    );
    assert_eq!(*received.lock().unwrap(), events.as_bytes());
    assert_eq!(&*reply.raw, events.as_bytes());
    Ok(())
}

#[tokio::test]
async fn subscription_websocket_negotiates_both_protocols_and_streams_before_completion(
) -> Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use std::sync::{Arc, Mutex};
    use tokio_tungstenite::{
        accept_hdr_async,
        tungstenite::{
            handshake::server::{Request as Upgrade, Response},
            Message,
        },
    };
    for (protocol, start, item) in [
        ("graphql-transport-ws", "subscribe", "next"),
        ("graphql-ws", "start", "data"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let mut req = request(format!(
            "ws://{}/graphql?x={{{{id}}}}",
            listener.local_addr()?
        ));
        req.pre_script =
            "bru.setVar('id', 'a&b'); req.setHeader('Authorization','Bearer demo');".into();
        req.graphql.query = "subscription Two($id: ID!) { record(id:$id) }".into();
        req.tests = "test('data',()=>expect(res.getBody()[0].data.record).to.equal(7))".into();
        if protocol == "graphql-ws" {
            req.headers.push(Field {
                data_type: String::new(),
                description: String::new(),
                name: "Sec-WebSocket-Protocol".into(),
                value: protocol.into(),
                enabled: true,
            });
        }
        let mut engine = Engine::new()?;
        let received = Arc::new(Mutex::new(Vec::new()));
        let capture = received.clone();
        let notify = Arc::new(tokio::sync::Notify::new());
        let live = notify.clone();
        engine.on_sse = Some(Arc::new(move |status, bytes| {
            assert_eq!(status, 101);
            capture.lock().unwrap().extend_from_slice(bytes);
            if !bytes.is_empty() {
                live.notify_one();
            }
        }));
        let server = tokio::spawn(async move {
            let mut ws = accept_hdr_async(
                listener.accept().await?.0,
                move |upgrade: &Upgrade, mut res: Response| {
                    assert_eq!(upgrade.headers()["authorization"], "Bearer demo");
                    assert_eq!(upgrade.headers()["sec-websocket-protocol"], protocol);
                    assert_eq!(upgrade.uri().to_string(), "/graphql?x=a%26b");
                    res.headers_mut()
                        .insert("sec-websocket-protocol", protocol.parse().unwrap());
                    Ok(res)
                },
            )
            .await?;
            let read = |msg: Message| serde_json::from_slice::<Value>(&msg.into_data());
            assert_eq!(read(ws.next().await.unwrap()?)?["type"], "connection_init");
            ws.send(Message::text(r#"{"type":"connection_ack"}"#))
                .await?;
            let operation = read(ws.next().await.unwrap()?)?;
            assert_eq!(operation["type"], start);
            assert_eq!(operation["payload"]["operationName"], "Two");
            assert_eq!(operation["payload"]["variables"]["id"], "a&b");
            if protocol == "graphql-transport-ws" {
                ws.send(Message::text(r#"{"type":"ping","payload":{"counter":1}}"#))
                    .await?;
                assert_eq!(
                    read(ws.next().await.unwrap()?)?,
                    json!({"type":"pong","payload":{"counter":1}})
                );
            }
            ws.send(Message::text(
                json!({"type":item,"id":"1","payload":{"data":{"record":7}}}).to_string(),
            ))
            .await?;
            notify.notified().await;
            ws.send(Message::text(r#"{"type":"complete","id":"1"}"#))
                .await?;
            Ok::<_, anyhow::Error>(())
        });
        let reply = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            engine.send(req, None, None, Default::default()),
        )
        .await??;
        server.await??;
        assert_eq!(reply.status, 101);
        assert!(!reply.failed, "{:?}", reply.errors);
        assert_eq!(&*reply.raw, br#"[{"data":{"record":7}}]"#);
        assert!(String::from_utf8(received.lock().unwrap().clone())?
            .contains(&format!("event: {item}")));
    }
    Ok(())
}

#[tokio::test]
async fn cancel_stalled_subscription_handshake() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let wire = bruno_http::Request {
        url: format!("ws://{}/graphql", listener.local_addr()?),
        body_kind: BodyKind::Graphql(Map::new()),
        ..Default::default()
    };
    let cancel = wire.cancel.clone();
    let task = tokio::spawn(crate::engine::execute(
        bruno_http::Client::new(),
        wire,
        None,
    ));
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let (mut peer, _) = listener.accept().await?;
        cancel.cancel();
        let error = task.await?.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<bruno_http::Error>(),
            Some(bruno_http::Error::Cancelled)
        ));
        let mut bytes = Vec::new();
        peer.read_to_end(&mut bytes).await?;
        Ok::<_, anyhow::Error>(())
    })
    .await?
}
