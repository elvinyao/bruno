use super::*;
use crate::engine::Engine;
use bruno_files::{BinaryFile, Document, Field, MultipartField};
use std::fs;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

async fn receive(listener: &TcpListener, redirect: bool) -> Result<(String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        ensure!(
            reader.read_line(&mut headers).await? != 0,
            "incomplete headers"
        );
    }
    assert!(headers.starts_with("POST "));
    let header = |key: &str| {
        headers
            .lines()
            .filter_map(|s| s.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.trim())
    };
    let mut bytes = vec![0; header("content-length").context("no length")?.parse()?];
    reader.read_exact(&mut bytes).await?;
    let response = if redirect {
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: /second\r\n"
    } else {
        "HTTP/1.1 200 OK\r\n"
    };
    reader
        .get_mut()
        .write_all(format!("{response}Content-Length: 0\r\nConnection: close\r\n\r\n").as_bytes())
        .await?;
    Ok((header("content-type").context("no MIME")?.to_owned(), bytes))
}

fn binary(file_path: &str, selected: bool) -> BinaryFile {
    BinaryFile {
        file_path: file_path.into(),
        content_type: "application/x-fixture".into(),
        selected,
    }
}

#[tokio::test]
async fn roundtrip_to_loopback_and_replay_uploads() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let first = b"\x00{{title}}\xff";
    fs::write(root.join("first.bin"), first)?;
    fs::write(root.join("second.txt"), "hello!")?;
    for ext in ["bru", "yaml"] {
        for mode in ["multipartForm", "file"] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
            let mut request = Request {
                method: "POST".into(),
                url: format!("http://{}/upload", listener.local_addr()?),
                body_type: mode.into(),
                vars: vec![Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: "title".into(),
                    value: "冬".into(),
                    enabled: true,
                }],
                ..Default::default()
            };
            if mode == "file" {
                request.binary = vec![binary("ignored", false), binary("first.bin", true)];
            } else {
                request.headers.push(Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: "Content-Type".into(),
                    value: "multipart/form-data; boundary=stale".into(),
                    enabled: true,
                });
                request.multipart = vec![
                    MultipartField {
                        name: "my title".into(),
                        value: MultipartValue::Text("{{title}}".into()),
                        content_type: "text/plain".into(),
                        enabled: true,
                    },
                    MultipartField {
                        name: "photos".into(),
                        value: MultipartValue::Files(vec!["first.bin".into(), "second.txt".into()]),
                        content_type: String::new(),
                        enabled: true,
                    },
                    MultipartField {
                        name: "ignored".into(),
                        value: MultipartValue::Files(vec!["ignored".into()]),
                        content_type: String::new(),
                        enabled: false,
                    },
                ];
            }
            let path = root.join(format!("{mode}.{ext}"));
            Document::create(&path, request.clone())?;
            let parsed = Document::open(&path)?.request;
            assert_eq!(parsed, request);
            let mut engine = Engine::new()?;
            ensure!(
                engine.uploads.body(&parsed).is_err(),
                "import must require selection"
            );
            engine
                .uploads
                .selected(&root.join("first.bin"), Some(&root))?;
            if mode == "multipartForm" {
                assert!(engine.uploads.body(&parsed).is_err());
                engine
                    .uploads
                    .selected(&root.join("second.txt"), Some(&root))?;
            }
            let server = tokio::spawn(async move {
                let original = receive(&listener, true).await?;
                assert_eq!(receive(&listener, false).await?, original);
                Ok::<_, anyhow::Error>(original)
            });
            let reply = engine
                .send(parsed, Some(root.clone()), Some(path), Default::default())
                .await?;
            assert_eq!(reply.status, 200);
            let (mime, bytes) = server.await??;
            if mode == "file" {
                assert_eq!(mime, "application/x-fixture");
                assert_eq!(bytes, first);
            } else {
                let boundary = mime.strip_prefix("multipart/form-data; boundary=").unwrap();
                assert_ne!(boundary, "stale");
                let mut expected = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"my title\"\r\nContent-Type: text/plain\r\n\r\n冬\r\n").into_bytes();
                expected.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"photos\"; filename=\"first.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
                expected.extend_from_slice(first);
                expected.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"photos\"; filename=\"second.txt\"\r\nContent-Type: text/plain\r\n\r\nhello!\r\n--{boundary}--\r\n").as_bytes());
                assert_eq!(bytes, expected);
            }
        }
    }
    Ok(())
}

#[test]
fn authorization_is_per_tab_and_bound_to_the_picked_handle() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let path = root.join("sample.bin");
    fs::write(&path, b"chosen")?;
    let mut uploads = Uploads::default();
    let name = uploads.selected(&path, Some(&root))?;
    fs::rename(&path, root.join("old.bin"))?;
    fs::write(&path, b"replacement")?;
    let mut req = Request {
        body_type: "file".into(),
        binary: vec![binary(&name, true)],
        ..Default::default()
    };
    assert!(Uploads::default().body(&req).is_err());
    for _ in 0..2 {
        let BodyKind::Binary { bytes, .. } = uploads.body(&req)? else {
            panic!()
        };
        assert_eq!(bytes, b"chosen");
    }
    req.binary.push(binary(&name, true));
    assert!(uploads.body(&req).is_err());
    req.binary[0].selected = false;
    req.binary[1].file_path = path.to_string_lossy().into_owned();
    assert!(uploads.body(&req).is_err());
    req.binary[1].selected = false;
    assert!(uploads.body(&req).is_err());
    Ok(())
}
