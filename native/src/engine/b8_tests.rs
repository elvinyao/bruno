//! B8: Digest, NTLM, WSSE, AWS Sig v4 and EdgeGrid through the engine,
//! including inherited collection and folder authentication.
use super::*;
use std::fs;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Field::default()
    }
}

#[test]
fn modes_map_to_wire_auth() {
    use bruno_http::Auth;
    let fields = [
        field("username", "u"),
        field("password", "p"),
        field("domain", "D"),
        field("accessKeyId", "AK"),
        field("region", "eu"),
        field("clientSecret", "cs"),
        field("maxBodySize", "10"),
    ];
    assert!(
        matches!(auth("digest", &fields), Ok(Auth::Digest { username, .. }) if username == "u")
    );
    assert!(matches!(auth("ntlm", &fields), Ok(Auth::Ntlm { domain, .. }) if domain == "D"));
    assert!(matches!(auth("wsse", &fields), Ok(Auth::Wsse { password, .. }) if password == "p"));
    assert!(
        matches!(auth("awsv4", &fields), Ok(Auth::AwsV4(c)) if c.access_key_id == "AK" && c.region == "eu")
    );
    assert!(
        matches!(auth("akamai-edgegrid", &fields), Ok(Auth::EdgeGrid(c)) if c.client_secret == "cs" && c.max_body_size == "10")
    );
    // A disabled row is not sent, as for every other mode.
    let mut off = field("username", "x");
    off.enabled = false;
    assert!(matches!(auth("wsse", &[off]), Ok(Auth::Wsse { username, .. }) if username.is_empty()));
}

/// One request through the engine; the server answers 200 and returns
/// the request head it saw.
async fn wire(
    root: &std::path::Path,
    path: Option<std::path::PathBuf>,
    request: Request,
) -> Result<Vec<String>> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let host = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        let mut lines = BufReader::new(&mut socket).lines();
        let mut head = Vec::new();
        while let Some(line) = lines.next_line().await? {
            if line.is_empty() {
                break;
            }
            head.push(line);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .await?;
        Ok::<_, anyhow::Error>(head)
    });
    let request = Request {
        url: format!("http://{host}/r"),
        ..request
    };
    let reply = Engine::new()?
        .send(request, Some(root.to_owned()), path, Selection::default())
        .await?;
    assert_eq!(reply.status, 200, "{:?}", reply.errors);
    server.await?
}

#[tokio::test]
async fn inherited_collection_and_folder_auth_reach_the_wire() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("collection.bru"),
        "vars:pre-request {\n  user: alice\n}\n\nauth {\n  mode: wsse\n}\n\nauth:wsse {\n  username: {{user}}\n  password: pw\n}\n",
    )?;
    let head = wire(
        root,
        None,
        Request {
            auth_type: "inherit".into(),
            ..Request::default()
        },
    )
    .await?;
    let wsse = head
        .iter()
        .find(|l| l.to_ascii_lowercase().starts_with("x-wsse:"))
        .expect("X-WSSE sent");
    assert!(wsse.contains("UsernameToken Username=\"alice\""), "{wsse}");

    let folder = root.join("f");
    fs::create_dir(&folder)?;
    fs::write(
        folder.join("folder.bru"),
        "meta {\n  name: F\n}\n\nauth {\n  mode: awsv4\n}\n\nauth:awsv4 {\n  accessKeyId: AKID\n  secretAccessKey: S\n  sessionToken: \n  service: execute-api\n  region: ap-northeast-1\n  profileName: \n}\n",
    )?;
    // The folder's mode wins over the collection's for a request inside it.
    let head = wire(
        root,
        Some(folder.join("req.bru")),
        Request {
            auth_type: "inherit".into(),
            ..Request::default()
        },
    )
    .await?;
    let authorization = head
        .iter()
        .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
        .expect("signed");
    assert!(
        authorization.contains("Credential=AKID/")
            && authorization.contains("/ap-northeast-1/execute-api/aws4_request"),
        "{authorization}"
    );
    Ok(())
}

#[tokio::test]
async fn request_level_edgegrid_signs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let head = wire(
        dir.path(),
        None,
        Request {
            auth_type: "akamai-edgegrid".into(),
            auth: vec![
                field("accessToken", "at"),
                field("clientToken", "ct"),
                field("clientSecret", "cs"),
                field("maxBodySize", ""),
            ],
            ..Request::default()
        },
    )
    .await?;
    assert!(head
        .iter()
        .any(|l| l.starts_with("authorization: EG1-HMAC-SHA256 client_token=ct;access_token=at;")));
    Ok(())
}
