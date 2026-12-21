//! Bruno's gRPC helpers that need no connection: sample messages
//! (`grpcMessageGenerator.js`), the grpcurl command
//! (`GrpcClient.generateGrpcurlCommand`) and status phrases.
use prost_reflect::{Kind, MessageDescriptor};
use serde_json::{Map, Value};

/// A small xorshift generator: Bruno fills samples with faker values, so
/// any plausible random value will do.
pub(super) struct Rng(u64);

impl Rng {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
        Self::seeded(seed)
    }

    pub fn seeded(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

const WORDS: [&str; 16] = [
    "alias", "beatae", "cum", "debitis", "error", "fugiat", "harum", "illo", "labore", "magnam",
    "nemo", "odio", "quia", "rerum", "sint", "velit",
];

/// Nested messages deeper than this are left empty, so a recursive
/// message type still gives a finite sample.
const MAX_DEPTH: usize = 6;

/// Values one sample may hold in all (fields, list items, map entries):
/// past it, fields are left out and nested messages stay empty, so a wide
/// self-referencing message can never freeze the UI or flood the editor.
pub(super) const MAX_NODES: usize = 2_000;

/// One sample being generated: the random source and what is left of
/// [`MAX_NODES`].
struct Gen<'a> {
    rng: &'a mut Rng,
    budget: usize,
}

impl Gen<'_> {
    /// Take one value from the budget; `false` once it is spent.
    fn take(&mut self) -> bool {
        if self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        true
    }

    fn word(&mut self) -> &'static str {
        WORDS[self.rng.below(WORDS.len() as u64) as usize]
    }

    fn scalar(&mut self, kind: &Kind, depth: usize) -> Value {
        let rng = &mut *self.rng;
        match kind {
            Kind::Double | Kind::Float => {
                let cents = rng.below(100_001) as f64 / 100.;
                serde_json::Number::from_f64(cents).map_or(Value::Null, Value::Number)
            }
            Kind::Int32
            | Kind::Int64
            | Kind::Sint32
            | Kind::Sint64
            | Kind::Uint32
            | Kind::Uint64
            | Kind::Fixed32
            | Kind::Fixed64
            | Kind::Sfixed32
            | Kind::Sfixed64 => rng.below(1001).into(),
            Kind::Bool => (rng.below(2) == 1).into(),
            Kind::String => self.word().into(),
            Kind::Bytes => {
                use base64::{engine::general_purpose::STANDARD, Engine as _};
                let len = 5 + rng.below(6) as usize;
                let letters: Vec<u8> = (0..len).map(|_| b'a' + rng.below(26) as u8).collect();
                STANDARD.encode(letters).into()
            }
            Kind::Enum(_) => 0.into(),
            Kind::Message(message) => self.message(message, depth + 1),
        }
    }

    /// A message value. Well-known types take their proto3 JSON form (an
    /// RFC 3339 string for a Timestamp, `"1.5s"` for a Duration, the bare
    /// value for a wrapper…), since the request is sent through the proto3
    /// JSON mapping; Bruno's protobufjs path takes their plain fields.
    fn message(&mut self, message: &MessageDescriptor, depth: usize) -> Value {
        if let Some(value) = self.well_known(message) {
            return value;
        }
        let mut result = Map::new();
        if depth > MAX_DEPTH {
            return Value::Object(result);
        }
        let mut oneofs = std::collections::HashSet::new();
        for field in message.fields() {
            // One member per oneof, so the sample still parses as the message.
            if let Some(oneof) = field.containing_oneof() {
                if !oneofs.insert(oneof.name().to_owned()) {
                    continue;
                }
            }
            if !self.take() {
                break;
            }
            let kind = field.kind();
            let value = if field.is_map() {
                let Kind::Message(entry) = &kind else {
                    continue;
                };
                let key = self.scalar(&entry.map_entry_key_field().kind(), depth);
                let key = match key {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                let value = self.scalar(&entry.map_entry_value_field().kind(), depth);
                Value::Object(Map::from_iter([(key, value)]))
            } else if field.is_list() {
                let count = 1 + self.rng.below(3);
                let item = self.scalar(&kind, depth);
                // Bruno repeats the one generated value.
                Value::Array(vec![item; count as usize])
            } else {
                self.scalar(&kind, depth)
            };
            result.insert(field.name().to_owned(), value);
        }
        Value::Object(result)
    }

    fn well_known(&mut self, message: &MessageDescriptor) -> Option<Value> {
        let name = message.full_name().strip_prefix("google.protobuf.")?;
        let rng = &mut *self.rng;
        Some(match name {
            "Timestamp" => {
                // 2000-01-01 .. about 2030, whole seconds.
                let secs = 946_684_800 + rng.below(946_080_000);
                let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
                crate::envio::iso8601(at).into()
            }
            "Duration" => {
                let secs = rng.below(1001);
                match rng.below(4) {
                    0 => format!("{secs}s"),
                    _ => format!("{secs}.{}s", 1 + rng.below(9)),
                }
                .into()
            }
            "DoubleValue" | "FloatValue" | "Int64Value" | "UInt64Value" | "Int32Value"
            | "UInt32Value" | "BoolValue" | "StringValue" | "BytesValue" => {
                let inner = message.get_field_by_name("value")?.kind();
                self.scalar(&inner, 0)
            }
            "Empty" => Value::Object(Map::new()),
            "FieldMask" => self.word().into(),
            "Struct" => Value::Object(Map::from_iter([(
                self.word().to_owned(),
                self.word().into(),
            )])),
            "Value" => self.word().into(),
            "ListValue" => Value::Array(vec![self.word().into()]),
            "Any" => {
                // An `@type` the request's pool resolves: Empty (a
                // well-known type, so its JSON goes under `value`) if it is
                // there, else a message of the request's own files.
                let pool = message.parent_pool();
                let url = |name: &str| format!("type.googleapis.com/{name}");
                if pool.get_message_by_name("google.protobuf.Empty").is_some() {
                    serde_json::json!({ "@type": url("google.protobuf.Empty"), "value": {} })
                } else {
                    let target = pool
                        .all_messages()
                        .find(|m| !m.full_name().starts_with("google.protobuf."))?;
                    serde_json::json!({ "@type": url(target.full_name()) })
                }
            }
            _ => return None,
        })
    }
}

/// A sample request message for a method's input type, two-space JSON.
pub(super) fn message(input: &MessageDescriptor, rng: &mut Rng) -> String {
    let mut gen = Gen {
        rng,
        budget: MAX_NODES,
    };
    serde_json::to_string_pretty(&gen.message(input, 0)).unwrap_or_else(|_| "{}".into())
}

/// Bruno's `grpcStatusCodePhraseMap`.
pub(super) fn status_phrase(code: i32) -> &'static str {
    match code {
        0 => "OK",
        1 => "Cancelled",
        2 => "Unknown",
        3 => "Invalid Argument",
        4 => "Deadline Exceeded",
        5 => "Not Found",
        6 => "Already Exists",
        7 => "Permission Denied",
        8 => "Resource Exhausted",
        9 => "Failed Precondition",
        10 => "Aborted",
        11 => "Out of Range",
        12 => "Unimplemented",
        13 => "Internal",
        14 => "Unavailable",
        15 => "Data Loss",
        16 => "Unauthenticated",
        _ => "",
    }
}

/// The parts of a resolved request grpcurl needs.
pub(super) struct Curl<'a> {
    pub url: &'a str,
    pub method: &'a str,
    pub client_streaming: bool,
    pub headers: &'a [(String, String)],
    pub messages: &'a [String],
    /// The proto file, absolute; `None` uses server reflection.
    pub proto: Option<&'a std::path::Path>,
}

/// Bruno's handler test `/^([-+\w]{1,25})(:?\/\/|:)/`: whether the URL
/// already starts with something it reads as a scheme (`host:` counts).
fn has_protocol(url: &str) -> bool {
    let run = url
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
        .count();
    let rest = &url[run..];
    (1..=25).contains(&run)
        && (rest.starts_with("://") || rest.starts_with("//") || rest.starts_with(':'))
}

/// Bruno's `isLoopbackHost`: localhost, `*.localhost`, 127.0.0.0/8, `::1`.
fn is_loopback(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host)
        .trim_end_matches('.');
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.octets()[0] == 127,
        Ok(std::net::IpAddr::V6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
        Err(_) => {
            let lower = host.to_ascii_lowercase();
            lower == "localhost" || lower.ends_with(".localhost")
        }
    }
}

/// Bruno's `getParsedGrpcUrlObject`, after its handler adds `http://` to a
/// URL with no scheme: host with port, path without trailing slash,
/// scheme. A `unix:` / `unix-abstract:` address is a socket; a scheme-less
/// `host:port` (no dot, so the handler took `host:` for a scheme) gets
/// `grpc://` for a loopback host and `grpcs://` for any other.
fn parse_url(url: &str) -> (String, String, String) {
    let url = url.trim();
    if url.is_empty() {
        return Default::default();
    }
    if url.starts_with("unix:") || url.starts_with("unix-abstract:") {
        return (url.to_owned(), String::new(), "unix".into());
    }
    let mut full = if has_protocol(url) {
        url.to_owned()
    } else {
        format!("http://{url}")
    };
    if !full.contains("://") {
        let loopback = url::Url::parse(&format!("grpcs://{full}"))
            .ok()
            .and_then(|u| u.host_str().map(is_loopback))
            .unwrap_or(false);
        let scheme = if loopback { "grpc" } else { "grpcs" };
        full = format!("{scheme}://{full}");
    }
    match url::Url::parse(&full) {
        Ok(parsed) => {
            let mut host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
            if let Some(port) = parsed.port() {
                host = format!("{host}:{port}");
            }
            let path = parsed.path().trim_end_matches('/').to_owned();
            (host, path, parsed.scheme().to_owned())
        }
        Err(_) => (url.to_owned(), String::new(), String::new()),
    }
}

/// Bruno's `replaceTabsWithSpaces`: tabs become two spaces, newlines go.
fn one_line(text: &str) -> String {
    text.replace('\t', "  ").replace('\n', "")
}

/// The grpcurl command Bruno generates. Certificates are not added.
pub(super) fn grpcurl(curl: &Curl<'_>) -> String {
    let (host, path, scheme) = parse_url(curl.url);
    let mut parts = vec!["grpcurl".to_owned()];
    match scheme.as_str() {
        "unix" => {
            parts.push("-plaintext".into());
            parts.push("-unix".into());
            parts.push("-authority localhost".into());
        }
        "grpcs" | "https" => {}
        _ => parts.push("-plaintext".into()),
    }
    for (name, value) in curl.headers {
        parts.push(format!("-H \"{name}: {value}\""));
    }
    if let Some(proto) = curl.proto {
        let dir = proto.parent().unwrap_or(std::path::Path::new(""));
        let file = proto.file_name().unwrap_or_default();
        parts.push(format!("-import-path {}", dir.display()));
        parts.push(format!("-proto {}", file.to_string_lossy()));
    }
    if !curl.messages.is_empty() {
        if curl.client_streaming {
            parts.push("-d @".into());
        } else {
            parts.push(format!("-d '{}'", one_line(&curl.messages[0])));
        }
    }
    if scheme == "unix" {
        // Bruno: `unix:///p` → `/p`, any other `unix:x` → `x`.
        let socket = if curl.url.starts_with("unix:///") {
            &curl.url[7..]
        } else {
            curl.url.strip_prefix("unix:").unwrap_or(curl.url)
        };
        parts.push(socket.to_owned());
    } else {
        parts.push(host);
    }
    let path = path.strip_prefix('/').unwrap_or(&path);
    let method = curl.method.strip_prefix('/').unwrap_or(curl.method);
    let slash = if path.is_empty() { "" } else { "/" };
    parts.push(format!("{path}{slash}{method}"));
    if curl.client_streaming {
        let data: Vec<String> = curl.messages.iter().map(|m| one_line(m)).collect();
        parts.push(format!("<< EOF\n{}\nEOF", data.join("\n")));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn pool() -> prost_reflect::DescriptorPool {
        let dir = tempfile::tempdir().unwrap();
        let proto = dir.path().join("s.proto");
        std::fs::write(
            &proto,
            r#"syntax = "proto3";
package demo;
enum Color { RED = 0; BLUE = 1; }
message Node { string name = 1; Node child = 2; repeated Node kids = 3; }
message Req {
  double d = 1; int64 i = 2; bool b = 3; string s = 4; bytes y = 5;
  Color c = 6; repeated string tags = 7; map<string, int32> counts = 8;
  Node tree = 9;
  oneof pick { string first = 10; int32 second = 11; }
}
service Svc { rpc Call(Req) returns (Req); }
"#,
        )
        .unwrap();
        protox::Compiler::new([dir.path()])
            .unwrap()
            .open_files(["s.proto"])
            .unwrap()
            .descriptor_pool()
    }

    #[test]
    fn samples_cover_every_kind_and_parse_back() {
        let pool = pool();
        let req = pool.get_message_by_name("demo.Req").unwrap();
        for seed in 1..50 {
            let text = message(&req, &mut Rng::seeded(seed));
            let value: Value = serde_json::from_str(&text).unwrap();
            for key in ["d", "i", "b", "s", "y", "c", "tags", "counts", "tree"] {
                assert!(value.get(key).is_some(), "{key} in {text}");
            }
            assert!(value.get("first").is_some() && value.get("second").is_none());
            assert!(value["i"].as_u64().unwrap() <= 1000);
            assert!((1..=3).contains(&value["tags"].as_array().unwrap().len()));
            // The sample is a valid message.
            prost_reflect::DynamicMessage::deserialize(req.clone(), &value).unwrap();
            // Recursion stops.
            let mut depth = 0;
            let mut node = &value["tree"];
            while node.get("child").is_some() {
                node = &node["child"];
                depth += 1;
            }
            assert!(depth <= MAX_DEPTH);
        }
    }

    /// Review B13: a wide self-referencing message stops at the node
    /// budget, however deep [`MAX_DEPTH`] would let it go.
    #[test]
    fn sample_stops_at_the_node_budget() {
        fn count(v: &Value) -> usize {
            match v {
                Value::Object(m) => m.values().map(|v| 1 + count(v)).sum(),
                Value::Array(a) => a.iter().map(count).sum(),
                _ => 0,
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let fields: String = (1..=12).map(|i| format!("W f{i} = {i}; ")).collect();
        std::fs::write(
            dir.path().join("w.proto"),
            format!("syntax = \"proto3\";\npackage w;\nmessage W {{ {fields}}}\n"),
        )
        .unwrap();
        let pool = protox::Compiler::new([dir.path()])
            .unwrap()
            .open_files(["w.proto"])
            .unwrap()
            .descriptor_pool();
        let w = pool.get_message_by_name("w.W").unwrap();
        let value: Value = serde_json::from_str(&message(&w, &mut Rng::seeded(3))).unwrap();
        let n = count(&value);
        assert!(n > 100 && n <= MAX_NODES, "{n}");
        prost_reflect::DynamicMessage::deserialize(w, &value).unwrap();
    }

    #[test]
    fn grpcurl_matches_bruno() {
        let headers = vec![("authorization".to_owned(), "Bearer t".to_owned())];
        let messages = vec!["{\n\t\"a\": 1\n}".to_owned(), "{\"a\": 2}".to_owned()];
        let unary = Curl {
            url: "grpc://LocalHost:50051/",
            method: "/demo.Svc/Call",
            client_streaming: false,
            headers: &headers,
            messages: &messages,
            proto: Some(Path::new("/c/protos/s.proto")),
        };
        assert_eq!(
            grpcurl(&unary),
            "grpcurl -plaintext -H \"authorization: Bearer t\" -import-path /c/protos -proto s.proto -d '{  \"a\": 1}' localhost:50051 demo.Svc/Call"
        );
        let streaming = Curl {
            url: "grpcs://api.example.com/base",
            client_streaming: true,
            headers: &[],
            proto: None,
            ..unary
        };
        assert_eq!(
            grpcurl(&streaming),
            "grpcurl -d @ api.example.com base/demo.Svc/Call << EOF\n{  \"a\": 1}\n{\"a\": 2}\nEOF"
        );
        let bare = Curl {
            url: "example.com:443",
            messages: &[],
            client_streaming: false,
            ..streaming
        };
        assert_eq!(
            grpcurl(&bare),
            "grpcurl -plaintext example.com:443 demo.Svc/Call"
        );
        let unix = Curl {
            url: "unix:///tmp/s.sock",
            ..bare
        };
        assert_eq!(
            grpcurl(&unix),
            "grpcurl -plaintext -unix -authority localhost /tmp/s.sock demo.Svc/Call"
        );
        assert_eq!(status_phrase(3), "Invalid Argument");
        assert_eq!(status_phrase(99), "");
    }
}
