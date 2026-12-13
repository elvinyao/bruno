use super::*;
use crate::grpc::{collection::Collection, document::Row};
use prost_reflect::bytes::Bytes;
use std::{cell::RefCell, fs};
use tokio::net::TcpListener;

fn schema() -> Result<Vec<Method>> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("demo.proto"),
        r#"
        syntax = "proto3";
        package demo;
        message Input { string text = 1; }
        message Reply { string echo = 2; }
        service Echo {
            rpc One(Input) returns (Reply);
            rpc Watch(Input) returns (stream Reply);
            rpc Upload(stream Input) returns (Reply);
            rpc Chat(stream Input) returns (stream Reply);
        }
    "#,
    )?;
    Collection {
        root: Some(dir.path().into()),
        ..Default::default()
    }
    .compile("demo.proto", "")
}

#[test]
fn validates_json_and_binary_metadata() -> Result<()> {
    let method = schema()?.remove(0);
    assert!(method
        .message(r#"{"unknown": 1}"#, &BTreeMap::new())
        .is_err());
    assert!(method.message("{} true", &BTreeMap::new()).is_err());
    let mut req = Request::default();
    req.metadata.push(Row {
        name: "id-bin".into(),
        value: "%".into(),
        ..Default::default()
    });
    assert!(metadata(&req).is_err());
    assert_eq!(
        endpoint("grpcs://localhost:9090")?.scheme_str(),
        Some("https")
    );
    Ok(())
}

// Independent HTTP/2 peer with hand-authored frames. The response uses a
// different protobuf tag to check both sides of the dynamic codec.
async fn mock(listener: TcpListener, method: Method, fail: bool) -> Result<()> {
    let (socket, _) = listener.accept().await?;
    let mut connection = h2::server::handshake(socket).await?;
    let (req, mut response) = connection.accept().await.unwrap()?;
    let driver = tokio::spawn(async move { while connection.accept().await.is_some() {} });
    assert_eq!(req.uri().path(), format!("/api{}", method.path));
    assert_eq!(req.headers()["content-type"], "application/grpc");
    assert_eq!(req.headers()["id-bin"], "AQI=");
    assert_eq!(req.headers().get_all("x-meta").iter().count(), 2);
    assert!(!req.headers().contains_key("skip"));
    let mut body = req.into_body();
    let mut replies = response.send_response(
        http::Response::builder()
            .header("content-type", "application/grpc")
            .header("x-initial", "ready")
            .body(())?,
        false,
    )?;
    let mut data = Vec::new();
    let mut count = 0;
    while let Some(chunk) = body.data().await {
        data.extend_from_slice(&chunk?);
        while data.len() >= 8 {
            let expected = b'a' + count;
            assert_eq!(&data[..8], &[0, 0, 0, 0, 3, 10, 1, expected]);
            data.drain(..8);
            count += 1;
            if method.kind() == "bidi-streaming" {
                replies.send_data(Bytes::from(vec![0, 0, 0, 0, 3, 18, 1, expected]), false)?;
            }
        }
    }
    assert!(data.is_empty());
    assert_eq!(
        count,
        if method.descriptor.is_client_streaming() {
            2
        } else {
            1
        }
    );
    if !fail {
        if !method.descriptor.is_server_streaming() {
            replies.send_data(Bytes::from_static(b"\0\0\0\0\x03\x12\x01a"), false)?;
        } else if !method.descriptor.is_client_streaming() {
            replies.send_data(
                Bytes::from_static(b"\0\0\0\0\x03\x12\x01a\0\0\0\0\x03\x12\x01b"),
                false,
            )?;
        }
    }
    let mut trailers = HeaderMap::new();
    trailers.insert("grpc-status", if fail { "3" } else { "0" }.parse()?);
    trailers.insert("x-tail", "done".parse()?);
    if fail {
        trailers.insert("grpc-message", "bad%20input".parse()?);
    }
    replies.send_trailers(trailers)?;
    driver.await?;
    Ok(())
}

async fn exchange(method: Method, fail: bool) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut req = Request {
        url: format!("grpc://{}/api/", listener.local_addr()?),
        ..Default::default()
    };
    req.vars.insert("item".into(), "a".into());
    for (key, value) in [
        ("x-meta", "1"),
        ("x-meta", "2"),
        ("id-bin", "AQI="),
        ("skip", "no"),
    ] {
        req.metadata.push(Row {
            name: key.into(),
            value: value.into(),
            disabled: key == "skip",
            ..Default::default()
        });
    }
    let server = tokio::spawn(mock(listener, method.clone(), fail));
    let (tx, rx) = mpsc::channel(4);
    tx.send(r#"{"text":"{{item}}"}"#.into()).await?;
    if method.kind() == "client-streaming" {
        tx.send(r#"{"text":"b"}"#.into()).await?;
    }
    // Keep the bidi upload open until its first reply arrives.
    let pending = RefCell::new((method.kind() == "bidi-streaming").then_some(tx));
    let output = RefCell::new(String::new());
    let result = execute(method.clone(), req, rx, |text| {
        if text.starts_with("Message 1") {
            if let Some(tx) = pending.borrow_mut().take() {
                tx.try_send(r#"{"text":"b"}"#.into()).unwrap();
            }
        }
        output.borrow_mut().push_str(&text);
    })
    .await;
    server.await??;
    let output = output.into_inner();
    assert!(output.contains("x-initial: ready"));
    if fail {
        let err = result.unwrap_err().downcast::<Status>()?;
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
        assert_eq!(err.message(), "bad input");
        assert_eq!(err.metadata().get("x-tail").unwrap(), "done");
    } else {
        result?;
        assert!(output.contains("x-tail: done"));
        assert!(output.contains(r#""echo": "a""#));
        assert_eq!(
            output.contains(r#""echo": "b""#),
            method.descriptor.is_server_streaming()
        );
    }
    Ok(())
}

#[tokio::test]
async fn unary_and_all_stream_types_over_http2() -> Result<()> {
    for method in schema()? {
        tokio::time::timeout(Duration::from_secs(5), exchange(method, false)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn preserves_error_status_and_trailers() -> Result<()> {
    let method = schema()?.into_iter().find(|m| m.kind() == "unary").unwrap();
    tokio::time::timeout(Duration::from_secs(5), exchange(method, true)).await?
}

#[tokio::test]
async fn reflects_service_through_v1alpha_with_metadata() -> Result<()> {
    use tonic_reflection::pb::v1::{
        server_reflection_response::MessageResponse, FileDescriptorResponse, ListServiceResponse,
        ServerReflectionResponse, ServiceResponse,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let req = Request {
        url: format!("grpc://{}/api", listener.local_addr()?),
        metadata: vec![Row {
            name: "x-meta".into(),
            value: "demo".into(),
            ..Row::default()
        }],
        ..Default::default()
    };
    let descriptor = schema()?[0]
        .descriptor
        .parent_file()
        .file_descriptor_proto()
        .encode_to_vec();
    let peer = tokio::spawn(async move {
        let (socket, _) = listener.accept().await?;
        let mut conn = h2::server::handshake(socket).await?;
        let (v1, mut response) = conn.accept().await.unwrap()?;
        assert!(v1.uri().path().starts_with("/api/grpc.reflection.v1."));
        response.send_response(
            http::Response::builder()
                .header("content-type", "application/grpc")
                .header("grpc-status", "12")
                .body(())?,
            true,
        )?;
        let (v1alpha, mut response) = conn.accept().await.unwrap()?;
        assert!(v1alpha
            .uri()
            .path()
            .starts_with("/api/grpc.reflection.v1alpha."));
        assert_eq!(v1alpha.headers()["x-meta"], "demo");
        let driver = tokio::spawn(async move { while conn.accept().await.is_some() {} });
        let mut input = v1alpha.into_body();
        let mut output = response.send_response(
            http::Response::builder()
                .header("content-type", "application/grpc")
                .body(())?,
            false,
        )?;
        for reply in [
            MessageResponse::ListServicesResponse(ListServiceResponse {
                service: vec![ServiceResponse {
                    name: "demo.Echo".into(),
                }],
            }),
            MessageResponse::FileDescriptorResponse(FileDescriptorResponse {
                file_descriptor_proto: vec![descriptor],
            }),
        ] {
            input.data().await.context("Missing query")??;
            let bytes = ServerReflectionResponse {
                message_response: Some(reply),
                ..Default::default()
            }
            .encode_to_vec();
            let mut frame = vec![0];
            frame.extend((bytes.len() as u32).to_be_bytes());
            frame.extend(bytes);
            output.send_data(Bytes::from(frame), false)?;
        }
        let mut trailers = HeaderMap::new();
        trailers.insert("grpc-status", "0".parse()?);
        output.send_trailers(trailers)?;
        driver.await?;
        Ok::<_, anyhow::Error>(())
    });
    let methods =
        tokio::time::timeout(Duration::from_secs(5), reflection::discover(&req)).await??;
    assert_eq!(methods.len(), 4);
    assert_eq!(methods[0].path, "/demo.Echo/One");
    tokio::time::timeout(Duration::from_secs(5), peer).await???;
    Ok(())
}
