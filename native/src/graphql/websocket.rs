use anyhow::{bail, ensure, Context, Result};
use bruno_http::{BodyKind, Client, Protocol, Request, Response};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tokio::time::timeout;
use tokio_tungstenite::{
    client_async_with_config,
    tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig, Message},
    WebSocketStream,
};

type Connection = WebSocketStream<bruno_http::Socket>;

async fn send(socket: &mut Connection, value: Value) -> Result<()> {
    socket.send(Message::text(value.to_string())).await?;
    Ok(())
}

async fn receive(socket: &mut Connection, legacy: bool) -> Result<Value> {
    loop {
        let message = socket
            .next()
            .await
            .context("GraphQL WebSocket closed before completion")??;
        let text = match message {
            Message::Text(text) => text,
            Message::Ping(_) => {
                socket.flush().await?;
                continue;
            }
            Message::Pong(_) => continue,
            Message::Close(_) => bail!("GraphQL WebSocket closed before completion"),
            _ => bail!("Expected a GraphQL text message"),
        };
        let frame: Value = serde_json::from_str(&text).context("Invalid GraphQL WebSocket JSON")?;
        match frame["type"].as_str() {
            Some("ping") if !legacy => {
                let mut pong = json!({"type":"pong"});
                if let Some(payload) = frame.get("payload") {
                    pong["payload"] = payload.clone();
                }
                send(socket, pong).await?;
            }
            Some("pong") if !legacy => {}
            Some("ka") if legacy => {}
            Some("connection_error") => bail!("GraphQL WebSocket initialization rejected"),
            _ => return Ok(frame),
        }
    }
}

pub async fn subscribe(client: Client, mut wire: Request) -> Result<Response> {
    let started = Instant::now();
    let observer = wire.on_sse.take();
    let limit = wire.max_response_bytes;
    let BodyKind::Graphql(payload) = std::mem::take(&mut wire.body_kind) else {
        bail!("Missing GraphQL subscription");
    };
    wire.body.clear();
    wire.method = "GET".into();
    let mut request = wire.upgrade(&client).await?;
    let mut url = request.url().clone();
    url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
        .map_err(|_| bruno_http::Error::InvalidUrl)?;
    ensure!(
        url.fragment().is_none(),
        "Remove the GraphQL WebSocket URL fragment"
    );
    let mut handshake = url.as_str().into_client_request()?;
    let protocol = request
        .headers_mut()
        .remove("sec-websocket-protocol")
        .unwrap_or_else(|| http::HeaderValue::from_static("graphql-transport-ws"));
    let legacy = protocol == "graphql-ws";
    ensure!(
        legacy || protocol == "graphql-transport-ws",
        "Use graphql-transport-ws or graphql-ws"
    );
    handshake
        .headers_mut()
        .insert("sec-websocket-protocol", protocol);
    for (name, value) in request.headers() {
        ensure!(
            !matches!(
                name.as_str(),
                "host"
                    | "connection"
                    | "upgrade"
                    | "transfer-encoding"
                    | "content-length"
                    | "proxy-authorization"
            ) && !name.as_str().starts_with("sec-websocket-"),
            "WebSocket manages header {name}"
        );
        handshake.headers_mut().append(name, value.clone());
    }
    let initialize = async {
        let stream = client.socket(&url, Protocol::WebSocket).await?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(4 << 20))
            .max_frame_size(Some(4 << 20));
        let (mut socket, response) =
            client_async_with_config(handshake, stream, Some(config)).await?;
        send(&mut socket, json!({"type":"connection_init"})).await?;
        let ack = receive(&mut socket, legacy).await?;
        ensure!(
            ack["type"] == "connection_ack",
            "Expected GraphQL connection_ack"
        );
        let start = if legacy { "start" } else { "subscribe" };
        send(
            &mut socket,
            json!({"id":"1","type":start,"payload":payload}),
        )
        .await?;
        Ok::<_, anyhow::Error>((socket, response))
    };
    let (mut socket, response) = timeout(Duration::from_secs(20), initialize)
        .await
        .context("GraphQL initialization timed out")??;
    if let Some(publish) = &observer {
        publish(101, &[]);
    }
    let mut body = vec![b'['];
    let mut truncated = false;
    let next = if legacy { "data" } else { "next" };
    loop {
        let frame = receive(&mut socket, legacy).await?;
        ensure!(frame["id"] == "1", "Unexpected GraphQL operation ID");
        let kind = frame["type"]
            .as_str()
            .context("Missing GraphQL message type")?;
        if kind == "complete" {
            break;
        }
        ensure!(
            kind == next || kind == "error",
            "Unexpected GraphQL subscription message"
        );
        let data = frame
            .get("payload")
            .context("Missing GraphQL payload")?
            .to_string();
        if let Some(publish) = &observer {
            publish(101, format!("event: {kind}\ndata: {data}\n\n").as_bytes());
        }
        // Keep the retained prefix valid JSON, even when a long-lived
        // subscription has outgrown the response buffer.
        if body.len() + data.len() + 2 > limit {
            truncated = true;
        }
        if !truncated {
            if body.len() > 1 {
                body.push(b',');
            }
            body.extend_from_slice(data.as_bytes());
        }
        if kind == "error" {
            // The view replaces the live preview with the final result.
            let detail: String = data.chars().take(2048).collect();
            bail!("GraphQL subscription failed: {detail}");
        }
    }
    body.push(b']');
    let _ = timeout(Duration::from_millis(500), socket.close(None)).await;
    Ok(Response {
        status: 101,
        headers: response
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    String::from_utf8_lossy(v.as_bytes()).into_owned(),
                )
            })
            .collect(),
        body,
        elapsed: started.elapsed(),
        final_url: url.to_string(),
        reason: None,
        redirects: 0,
        truncated,
    })
}
