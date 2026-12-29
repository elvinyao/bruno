//! QA B8: inherited Digest / EdgeGrid / AWS Sig v4 through the engine,
//! with secrets from the collection's `.env` (`{{process.env.*}}`) and
//! collection variables. Each signed header is compared with the one
//! bruno-http produces for the same literal values.
use super::*;
use std::fs;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// Answers 401 with a qop-less Digest challenge to an unauthenticated
/// `/digest…` request, 200 to everything else; logs the request line and
/// its Authorization.
async fn server() -> Result<(String, Seen)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let base = format!("http://{}", listener.local_addr()?);
    let seen: Seen = Arc::default();
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stream);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let (mut auth, mut length) = (None, 0usize);
                    loop {
                        let mut field = String::new();
                        if reader.read_line(&mut field).await.unwrap_or(0) == 0 {
                            return;
                        }
                        if field == "\r\n" {
                            break;
                        }
                        let (k, v) = field.split_once(':').unwrap_or((&field, ""));
                        if k.eq_ignore_ascii_case("authorization") {
                            auth = Some(v.trim().to_owned());
                        }
                        if k.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse().unwrap_or(0);
                        }
                    }
                    let mut body = vec![0; length];
                    if reader.read_exact(&mut body).await.is_err() {
                        return;
                    }
                    let path = line.split(' ').nth(1).unwrap_or("").to_owned();
                    let reply = if path.starts_with("/digest") && auth.is_none() {
                        "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"bruno\", nonce=\"fixed\", opaque=\"o\"\r\nContent-Length: 0\r\n\r\n"
                    } else {
                        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"
                    };
                    log.lock().unwrap().push((path, auth));
                    if reader.get_mut().write_all(reply.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    Ok((base, seen))
}

fn last_auth(seen: &Seen) -> Option<String> {
    seen.lock().unwrap().last().and_then(|(_, a)| a.clone())
}

async fn direct(url: String, auth: bruno_http::Auth, headers: Vec<(String, String)>) -> Result<()> {
    let request = bruno_http::Request {
        url,
        auth,
        headers,
        ..bruno_http::Request::default()
    };
    Client::new().execute(request).await?;
    Ok(())
}

fn row(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Field::default()
    }
}

#[tokio::test]
async fn inherited_auth_with_process_env_secrets() -> Result<()> {
    let (base, seen) = server().await?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join(".env"),
        "PW=s3cr3t\nCS=edge-secret\nAWS_SK=aws/secret+key\n",
    )?;
    fs::write(
        root.join("collection.bru"),
        "vars:pre-request {\n  user: alice\n}\n\nauth {\n  mode: digest\n}\n\nauth:digest {\n  username: {{user}}\n  password: {{process.env.PW}}\n}\n",
    )?;
    // A folder that inherits too: its requests use the collection's Digest.
    let inherit = root.join("inherit");
    fs::create_dir(&inherit)?;
    fs::write(
        inherit.join("folder.bru"),
        "meta {\n  name: inherit\n}\n\nauth {\n  mode: inherit\n}\n",
    )?;
    let engine = Engine::new()?;
    let reply = engine
        .send(
            Request {
                url: format!("{base}/digest/a?q=1"),
                auth_type: "inherit".into(),
                ..Request::default()
            },
            Some(root.to_owned()),
            Some(inherit.join("r.bru")),
            Selection::default(),
        )
        .await?;
    assert_eq!(reply.status, 200, "{:?}", reply.errors);
    let through_engine = last_auth(&seen).expect("digest answer");
    direct(
        format!("{base}/digest/a?q=1"),
        bruno_http::Auth::Digest {
            username: "alice".into(),
            password: "s3cr3t".into(),
        },
        vec![],
    )
    .await?;
    assert_eq!(Some(through_engine), last_auth(&seen));

    // A folder with its own EdgeGrid, secret and nonce fixed, wins.
    let edge = root.join("edge");
    fs::create_dir(&edge)?;
    fs::write(
        edge.join("folder.bru"),
        "meta {\n  name: edge\n}\n\nauth {\n  mode: akamai-edgegrid\n}\n\nauth:akamai-edgegrid {\n  accessToken: at\n  clientToken: ct\n  clientSecret: {{process.env.CS}}\n  nonce: fixed-nonce\n  timestamp: 20240101T00:00:00+0000\n  baseURL: \n  headersToSign: \n  maxBodySize: \n}\n",
    )?;
    let reply = engine
        .send(
            Request {
                url: format!("{base}/edge"),
                auth_type: "inherit".into(),
                ..Request::default()
            },
            Some(root.to_owned()),
            Some(edge.join("r.bru")),
            Selection::default(),
        )
        .await?;
    assert_eq!(reply.status, 200, "{:?}", reply.errors);
    let through_engine = last_auth(&seen).expect("signed");
    direct(
        format!("{base}/edge"),
        bruno_http::Auth::EdgeGrid(bruno_http::EdgeGrid {
            access_token: "at".into(),
            client_token: "ct".into(),
            client_secret: "edge-secret".into(),
            nonce: "fixed-nonce".into(),
            timestamp: "20240101T00:00:00+0000".into(),
            ..bruno_http::EdgeGrid::default()
        }),
        vec![],
    )
    .await?;
    assert_eq!(Some(through_engine), last_auth(&seen));

    // Request-level AWS with a fixed X-Amz-Date header.
    let date = ("X-Amz-Date".to_owned(), "20150830T123600Z".to_owned());
    let mut headers = vec![row(&date.0, &date.1)];
    headers[0].enabled = true;
    let reply = engine
        .send(
            Request {
                url: format!("{base}/aws?b=2&a=1"),
                headers,
                auth_type: "awsv4".into(),
                auth: vec![
                    row("accessKeyId", "{{user}}-key"),
                    row("secretAccessKey", "{{process.env.AWS_SK}}"),
                    row("sessionToken", ""),
                    row("service", "execute-api"),
                    row("region", "ap-northeast-1"),
                    row("profileName", ""),
                ],
                ..Request::default()
            },
            Some(root.to_owned()),
            Some(root.join("aws.bru")),
            Selection::default(),
        )
        .await?;
    assert_eq!(reply.status, 200, "{:?}", reply.errors);
    let through_engine = last_auth(&seen).expect("signed");
    assert!(through_engine.contains("Credential=alice-key/20150830/ap-northeast-1/execute-api/"));
    direct(
        format!("{base}/aws?b=2&a=1"),
        bruno_http::Auth::AwsV4(bruno_http::AwsV4 {
            access_key_id: "alice-key".into(),
            secret_access_key: "aws/secret+key".into(),
            service: "execute-api".into(),
            region: "ap-northeast-1".into(),
            ..bruno_http::AwsV4::default()
        }),
        {
            // Bruno signs the Axios defaults on the request when its
            // interceptor runs (Accept; User-Agent and Connection are not
            // signed); Accept-Encoding is added after signing, by the HTTP
            // adapter, so it is not signed either.
            let mut sent = vec![date];
            crate::default_headers::apply(&mut sent, &[], &[], false);
            sent.retain(|(n, _)| n != "Accept-Encoding");
            sent
        },
    )
    .await?;
    assert_eq!(Some(through_engine), last_auth(&seen));
    Ok(())
}

/// A folder with mode `none` stops the collection's auth for its requests.
#[tokio::test]
async fn folder_none_stops_inherited_digest() -> Result<()> {
    let (base, seen) = server().await?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("collection.bru"),
        "auth {\n  mode: digest\n}\n\nauth:digest {\n  username: u\n  password: p\n}\n",
    )?;
    let folder = root.join("open");
    fs::create_dir(&folder)?;
    fs::write(
        folder.join("folder.bru"),
        "meta {\n  name: open\n}\n\nauth {\n  mode: none\n}\n",
    )?;
    let reply = Engine::new()?
        .send(
            Request {
                url: format!("{base}/digest"),
                auth_type: "inherit".into(),
                ..Request::default()
            },
            Some(root.to_owned()),
            Some(folder.join("r.bru")),
            Selection::default(),
        )
        .await?;
    assert_eq!(reply.status, 401);
    assert_eq!(seen.lock().unwrap().len(), 1);
    Ok(())
}
