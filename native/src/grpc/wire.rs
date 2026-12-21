use super::document::Request;
use super::hooks::Hooks;
use anyhow::{bail, ensure, Context, Result};
use bruno_http::interpolate;
use http::{HeaderMap, HeaderName, HeaderValue, Uri};
use prost_reflect::{prost::Message, DynamicMessage, MessageDescriptor, MethodDescriptor};
use std::{collections::BTreeMap, time::Duration};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{
    client::Grpc,
    codec::{Codec, CompressionEncoding, DecodeBuf, Decoder, EncodeBuf, Encoder},
    metadata::{KeyAndValueRef, MetadataMap},
    transport::Endpoint,
    Status,
};

#[derive(Clone)]
pub(super) struct Method {
    pub path: String,
    pub descriptor: MethodDescriptor,
}

impl Method {
    pub fn new(descriptor: MethodDescriptor) -> Self {
        let path = format!(
            "/{}/{}",
            descriptor.parent_service().full_name(),
            descriptor.name()
        );
        Self { path, descriptor }
    }

    pub fn kind(&self) -> &'static str {
        match (
            self.descriptor.is_client_streaming(),
            self.descriptor.is_server_streaming(),
        ) {
            (false, false) => "unary",
            (true, false) => "client-streaming",
            (false, true) => "server-streaming",
            (true, true) => "bidi-streaming",
        }
    }

    fn message(
        &self,
        text: &str,
        vars: &BTreeMap<String, String>,
    ) -> Result<(DynamicMessage, serde_json::Value)> {
        let text = if text.trim().is_empty() { "{}" } else { text };
        let mut value: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            // An unquoted placeholder can represent a number or a JSON fragment.
            Err(_) => {
                serde_json::from_str(&interpolate(text, vars)).context("Invalid request JSON")?
            }
        };
        expand_strings(&mut value, vars);
        let message = DynamicMessage::deserialize(self.descriptor.input(), &value)
            .with_context(|| format!("Invalid {} message", self.descriptor.input().full_name()))?;
        Ok((message, value))
    }
}

fn expand_strings(value: &mut serde_json::Value, vars: &BTreeMap<String, String>) {
    use serde_json::Value;
    match value {
        Value::String(s) => *s = interpolate(s, vars),
        Value::Array(items) => items.iter_mut().for_each(|v| expand_strings(v, vars)),
        Value::Object(map) => map.values_mut().for_each(|v| expand_strings(v, vars)),
        _ => {}
    }
}

#[derive(Clone)]
struct DynamicCodec(MessageDescriptor);
impl Codec for DynamicCodec {
    type Encode = DynamicMessage;
    type Decode = DynamicMessage;
    type Encoder = Self;
    type Decoder = Self;
    fn encoder(&mut self) -> Self {
        self.clone()
    }
    fn decoder(&mut self) -> Self {
        self.clone()
    }
}
impl Encoder for DynamicCodec {
    type Item = DynamicMessage;
    type Error = Status;
    fn encode(&mut self, item: Self::Item, dst: &mut EncodeBuf<'_>) -> Result<(), Status> {
        item.encode(dst)
            .map_err(|e| Status::invalid_argument(e.to_string()))
    }
}
impl Decoder for DynamicCodec {
    type Item = DynamicMessage;
    type Error = Status;
    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Self::Item>, Status> {
        DynamicMessage::decode(self.0.clone(), src)
            .map(Some)
            .map_err(|e| Status::data_loss(e.to_string()))
    }
}

fn endpoint(url: &str) -> Result<Uri> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").unwrap_or(("grpc", url));
    let transport = match scheme {
        "grpc" | "http" => "http",
        "grpcs" | "https" => "https",
        _ => bail!("Use a grpc:// or grpcs:// endpoint"),
    };
    ensure!(
        !rest.contains(['@', '?', '#', '{', '}']),
        "Expected a resolved endpoint without credentials, query or fragment"
    );
    let uri: Uri = format!("{transport}://{rest}").parse()?;
    ensure!(
        uri.host().is_some_and(|s| !s.is_empty()),
        "Missing gRPC host"
    );
    Ok(uri)
}

fn metadata(req: &Request) -> Result<MetadataMap> {
    let mut headers = HeaderMap::new();
    for row in req.metadata.iter().filter(|r| !r.disabled) {
        let name =
            HeaderName::from_bytes(row.name.trim().as_bytes()).context("Invalid metadata name")?;
        let key = name.as_str();
        ensure!(
            !key.starts_with("grpc-")
                && !matches!(
                    key,
                    "content-type"
                        | "te"
                        | "host"
                        | "connection"
                        | "content-length"
                        | "transfer-encoding"
                ),
            "Reserved metadata key: {key}"
        );
        ensure!(
            key.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
            "Invalid metadata key: {key}"
        );
        let value = HeaderValue::from_str(&row.value).context("Invalid metadata value")?;
        value
            .to_str()
            .context("Metadata must be ASCII. Use base64 for -bin keys.")?;
        headers.append(name, value);
    }
    let metadata = MetadataMap::from_headers(headers);
    for entry in metadata.iter() {
        if let KeyAndValueRef::Binary(key, value) = entry {
            value
                .to_bytes()
                .with_context(|| format!("Expected base64 for {key}"))?;
        }
    }
    Ok(metadata)
}

/// What a call delivers to the response pane.
pub(super) enum Output {
    Headers(Vec<(String, String)>),
    /// The message number from 1, and the message as two-space JSON.
    Message(#[cfg_attr(not(test), allow(dead_code))] usize, String),
    Trailers(Vec<(String, String)>),
}

impl Output {
    /// The plain-text form (tests).
    #[cfg(test)]
    pub fn text(&self) -> String {
        let rows = |label: &str, rows: &[(String, String)]| {
            let mut output = String::new();
            if !rows.is_empty() {
                output.push_str(label);
                output.push('\n');
                for (key, value) in rows {
                    output.push_str(key);
                    output.push_str(": ");
                    output.push_str(value);
                    output.push('\n');
                }
            }
            output
        };
        match self {
            Self::Headers(list) => rows("Headers", list),
            Self::Message(n, json) => format!("Message {n}\n{json}\n"),
            Self::Trailers(list) => rows("Trailers", list),
        }
    }
}

/// Metadata as name and value rows; a value that is not text reads
/// `<binary>`.
pub(super) fn metadata_rows(meta: &MetadataMap) -> Vec<(String, String)> {
    meta.clone()
        .into_headers()
        .iter()
        .map(|(key, value)| {
            (
                key.as_str().to_owned(),
                value.to_str().unwrap_or("<binary>").to_owned(),
            )
        })
        .collect()
}

async fn connect(uri: Uri, client: bruno_http::Client) -> Result<tonic::transport::Channel> {
    let url = url::Url::parse(&uri.to_string())?;
    // TLS and ALPN are already handled by the shared stream connector.
    // Keep the real origin in HTTP/2 pseudo-headers without wrapping TLS twice.
    let mut parts = uri.clone().into_parts();
    parts.scheme = Some(http::uri::Scheme::HTTP);
    let connector = tower::service_fn(move |_: Uri| {
        let url = url.clone();
        let client = client.clone();
        async move {
            let stream = client.socket(&url, bruno_http::Protocol::Grpc).await?;
            Ok::<_, bruno_http::Error>(hyper_util::rt::TokioIo::new(stream))
        }
    });
    Ok(Endpoint::from(Uri::from_parts(parts)?)
        .origin(uri)
        .connect_timeout(Duration::from_secs(10))
        .connect_with_connector(connector)
        .await?)
}

// Drive the upload and response futures together. A client-streaming
// server can wait for half-close before sending even its initial headers.
pub(super) async fn execute(
    method: Method,
    mut request: Request,
    mut input: mpsc::Receiver<String>,
    mut hooks: Hooks,
    network: bruno_http::Client,
    report: impl Fn(Output),
) -> Result<()> {
    request.kind = method.kind().into();
    request.method.clone_from(&method.path);
    hooks.begin(&mut request).await?;
    let uri = endpoint(&request.url)?;
    let route = format!("{}{}", uri.path().trim_end_matches('/'), method.path).parse()?;
    let headers = metadata(&request)?;
    let (tx, rx) = mpsc::channel(4);
    let mut outgoing = tonic::Request::new(ReceiverStream::new(rx));
    *outgoing.metadata_mut() = headers;
    let mut tx = Some(tx);
    if !method.descriptor.is_client_streaming() {
        let text = input.recv().await.context("Missing request message")?;
        let (message, value) = method.message(&text, &hooks.vars())?;
        hooks.sending(&request, value).await?;
        tx.take().unwrap().send(message).await?;
    }
    let hooks = tokio::sync::Mutex::new(hooks);
    let upload = async {
        if let Some(sender) = tx {
            while let Some(text) = input.recv().await {
                let Ok(permit) = sender.reserve().await else {
                    break;
                };
                let mut state = hooks.lock().await;
                let (message, value) = method.message(&text, &state.vars())?;
                // A rejected message can be retried on an open client stream.
                // The hook has already emitted its error with the message number.
                if state.sending(&request, value).await.is_ok() {
                    permit.send(message);
                }
            }
        }
        Ok::<_, anyhow::Error>(())
    };
    let receive = async {
        let channel = connect(uri, network).await?;
        let mut client = Grpc::new(channel).accept_compressed(CompressionEncoding::Gzip);
        client.ready().await?;
        let codec = DynamicCodec(method.descriptor.output());
        let response = client.streaming(outgoing, route, codec).await?;
        hooks.lock().await.headers(response.metadata());
        report(Output::Headers(metadata_rows(response.metadata())));
        let mut stream = response.into_inner();
        let mut count = 0;
        let mut bytes = 0;
        while let Some(message) = stream.message().await? {
            count += 1;
            ensure!(
                count == 1 || method.descriptor.is_server_streaming(),
                "Multiple responses for a non-streaming method"
            );
            let json = serde_json::to_string_pretty(&message)?;
            bytes += json.len();
            ensure!(
                bytes <= 8 * 1024 * 1024 && count <= 2000,
                "Response display limit reached (8 MiB or 2000 messages)"
            );
            report(Output::Message(count, json));
            if !request.scripts.is_empty() {
                hooks
                    .lock()
                    .await
                    .received(&request, serde_json::to_value(&message)?)
                    .await;
            }
        }
        if let Some(trailers) = stream.trailers().await? {
            hooks.lock().await.trailers(&trailers);
            report(Output::Trailers(metadata_rows(&trailers)));
        }
        ensure!(
            count == 1 || method.descriptor.is_server_streaming(),
            "Missing response message"
        );
        Ok(())
    };
    tokio::pin!(receive);
    let result = tokio::select! {
        result = &mut receive => result,
        uploaded = upload => match uploaded {
            Ok(()) => receive.await,
            Err(error) => Err(error),
        },
    };
    hooks.lock().await.end(&request, &result).await;
    result
}

pub(super) mod reflection;
#[cfg(test)]
mod tests;
