use super::*;
use std::fs;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[tokio::test]
async fn inherited_oauth1_signs_after_script_interpolation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let folder = root.join("folder");
    fs::create_dir(&folder)?;
    fs::write(root.join("collection.bru"), "auth {\n  mode: none\n}\n")?;
    fs::write(
        folder.join("folder.yml"),
        r#"
request:
  auth:
    type: oauth1
    consumerKey: "{{client}}"
    consumerSecret: test-only
    signatureMethod: HMAC-SHA256
    includeBodyHash: true
"#,
    )?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let file = folder.join("post.bru");
    Document::create(
        &file,
        Request {
            auth_type: "inherit".into(),
            url: format!("http://{}/path", listener.local_addr()?),
            method: "POST".into(),
            body_type: "json".into(),
            body: r#"{"n":{{number}}}"#.into(),
            pre_script: r#"bru.setVar("client", "abc"); bru.setVar("number", "9");"#.into(),
            ..Default::default()
        },
    )?;
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        let mut reader = BufReader::new(&mut socket);
        let mut headers = String::new();
        while reader.read_line(&mut headers).await? > 0 && !headers.ends_with("\r\n\r\n") {}
        let mut body = [0; 7];
        reader.read_exact(&mut body).await?;
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .await?;
        Ok::<_, anyhow::Error>((headers, body))
    });
    let reply = Engine::new()?
        .send(
            Document::open(&file)?.request,
            Some(root.into()),
            Some(file),
            Selection::default(),
        )
        .await?;
    assert_eq!(reply.status, 204);
    let (headers, body) = server.await??;
    assert_eq!(&body, br#"{"n":9}"#);
    assert!(headers
        .contains("OAuth oauth_body_hash=\"bK%2BJnWfPbWBoDYZFzAmDf41IxNhboPik8RJCj9A8NY0%3D\""));
    assert!(headers.contains("oauth_consumer_key=\"abc\""));
    assert!(headers.contains("oauth_signature_method=\"HMAC-SHA256\""));
    assert!(headers.contains("oauth_signature=\""));
    assert!(!headers.contains("test-only"));
    Ok(())
}
