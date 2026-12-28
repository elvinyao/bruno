//! QA B21: prompt variables (`{{?Prompt text}}`) through a real send,
//! compared with the app's `extractPromptVariablesForRequest`
//! (providers/ReduxStore/slices/collections/actions.js) and
//! bruno-common's prompt-variables.ts.
use super::*;
use crate::prompts::{NeedPrompts, Prompts};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// One request as the server saw it.
#[derive(Debug, Default, Clone)]
struct Seen {
    target: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Answers every connection with 200 "ok" and records what it was sent.
async fn serve() -> Result<(String, std::sync::Arc<std::sync::Mutex<Vec<Seen>>>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let base = format!("http://{}", listener.local_addr()?);
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut socket);
                let mut first = String::new();
                if reader.read_line(&mut first).await.is_err() {
                    return;
                }
                let mut request = Seen {
                    target: first.split(' ').nth(1).unwrap_or_default().to_owned(),
                    ..Default::default()
                };
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        break;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse().unwrap_or(0);
                        }
                        request.headers.push((k.trim().into(), v.trim().into()));
                    }
                }
                let mut body = vec![0; length];
                if length > 0 && reader.read_exact(&mut body).await.is_err() {
                    return;
                }
                request.body = String::from_utf8_lossy(&body).into_owned();
                log.lock().unwrap().push(request);
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await;
            });
        }
    });
    Ok((base, seen))
}

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Default::default()
    }
}

fn answers(pairs: &[(&str, &str)]) -> Prompts {
    Prompts::Answered(
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    )
}

async fn send_with(
    req: Request,
    prompts: Prompts,
    root: Option<PathBuf>,
    path: Option<PathBuf>,
) -> Result<Reply> {
    let mut engine = Engine::new()?;
    engine.prompts = prompts;
    engine.send(req, root, path, Selection::default()).await
}

/// The prompts an Ask send stopped for, or panics.
async fn asked(req: Request, root: Option<PathBuf>, path: Option<PathBuf>) -> Vec<String> {
    match send_with(req, Prompts::Ask, root, path).await {
        Err(error) => match error.downcast_ref::<NeedPrompts>() {
            Some(need) => need.0.clone(),
            None => panic!("not a prompt stop: {error:#}"),
        },
        Ok(_) => Vec::new(),
    }
}

async fn wait_seen(seen: &std::sync::Arc<std::sync::Mutex<Vec<Seen>>>, count: usize) -> Vec<Seen> {
    let start = std::time::Instant::now();
    loop {
        let now = seen.lock().unwrap().clone();
        if now.len() >= count {
            return now;
        }
        assert!(
            start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(20)),
            "the server saw {now:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

/// The typed values reach the URL path and query, a header, the JSON body
/// and the bearer token; a request with a real query keeps it.
#[tokio::test]
async fn answered_prompts_reach_every_part_of_the_request() -> Result<()> {
    let (base, seen) = serve().await?;
    let req = Request {
        method: "POST".into(),
        url: format!("{base}/items/{{{{?Item Id}}}}?q={{{{?Search}}}}&page=1"),
        headers: vec![field("X-Who", "{{?Who}}")],
        body_type: "json".into(),
        body: "{\"id\": \"{{?Item Id}}\"}".into(),
        auth_type: "bearer".into(),
        auth: vec![field("token", "{{?Token}}")],
        ..Default::default()
    };
    send_with(
        req,
        answers(&[
            ("Item Id", "42"),
            ("Search", "x&y"),
            ("Who", "Ann"),
            ("Token", "tok"),
        ]),
        None,
        None,
    )
    .await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.target, "/items/42?q=x%26y&page=1");
    assert_eq!(got.header("X-Who"), Some("Ann"));
    assert_eq!(got.header("Authorization"), Some("Bearer tok"));
    assert_eq!(got.body, "{\"id\": \"42\"}");
    Ok(())
}

/// Bruno asks before any script runs, each prompt once, in its order:
/// variables, body, headers, params, auth, URL.
#[tokio::test]
async fn ask_stops_before_scripts_with_each_prompt_once() -> Result<()> {
    let (base, seen) = serve().await?;
    let req = Request {
        method: "POST".into(),
        url: format!("{base}/{{{{?Url}}}}/{{{{?Body}}}}"),
        headers: vec![field("X", "{{?Header}} {{?Body}}")],
        params: vec![field("p", "{{?Param}}")],
        vars: vec![field("v", "{{?Var}}")],
        body_type: "text".into(),
        body: "{{?Body}} and {{?Body}}".into(),
        auth_type: "basic".into(),
        auth: vec![
            field("username", "{{?User}}"),
            field("password", "{{?Url}}"),
        ],
        // A script that would fail: it never runs before the values.
        pre_script: "throw new Error('ran too early')".into(),
        ..Default::default()
    };
    assert_eq!(
        asked(req, None, None).await,
        ["Var", "Body", "Header", "Param", "User", "Url"]
    );
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(seen.lock().unwrap().is_empty());
    Ok(())
}

/// A variable whose value is a prompt resolves through the typed value.
#[tokio::test]
async fn a_variable_holding_a_prompt_resolves_through_it() -> Result<()> {
    let (base, seen) = serve().await?;
    let req = Request {
        url: format!("{base}/me"),
        headers: vec![field("Authorization", "Bearer {{token}}")],
        vars: vec![field("token", "{{?Token}}")],
        ..Default::default()
    };
    assert_eq!(asked(req.clone(), None, None).await, ["Token"]);
    send_with(req, answers(&[("Token", "s3cret")]), None, None).await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.header("Authorization"), Some("Bearer s3cret"));
    Ok(())
}

/// A request without prompts goes straight out from an Ask send, and the
/// text Bruno does not count as a prompt is never asked.
#[tokio::test]
async fn nothing_to_ask_sends_at_once() -> Result<()> {
    let (base, seen) = serve().await?;
    let req = Request {
        url: format!("{base}/plain?a=1"),
        headers: vec![
            field("X-Space", "{{? Name}}"),
            field("X-Trail", "{{?Name }}"),
            field("X-Brace", "{{?{x}}}"),
        ],
        ..Default::default()
    };
    send_with(req, Prompts::Ask, None, None).await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.target, "/plain?a=1");
    Ok(())
}

/// Bruno's prompt text may hold a question mark ("{{?Which id?}}" matches
/// PROMPT_VARIABLE_TEMPLATE_PATTERN). Bruno interpolates the whole URL, so
/// the typed value lands in the path.
#[tokio::test]
async fn a_question_mark_inside_the_prompt_text_stays_in_the_path() -> Result<()> {
    let (base, seen) = serve().await?;
    let req = Request {
        url: format!("{base}/users/{{{{?Which id?}}}}"),
        ..Default::default()
    };
    assert_eq!(asked(req.clone(), None, None).await, ["Which id?"]);
    send_with(req, answers(&[("Which id?", "7")]), None, None).await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.target, "/users/7");
    Ok(())
}

/// Bruno's `request.params` holds the path parameters too, so a prompt in
/// a path parameter's value is asked for and interpolated.
#[tokio::test]
async fn a_prompt_in_a_path_parameter_is_asked() -> Result<()> {
    let (base, seen) = serve().await?;
    let mut req = Request {
        url: format!("{base}/items/:id"),
        path_params: vec![field("id", "{{?Item}}")],
        ..Default::default()
    };
    req.settings.encode_url = true;
    assert_eq!(asked(req.clone(), None, None).await, ["Item"]);
    send_with(req, answers(&[("Item", "7")]), None, None).await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.target, "/items/7");
    Ok(())
}

/// A prompt in the path before a path parameter: the parameter is still
/// filled in (Bruno substitutes path parameters on the parsed pathname).
#[tokio::test]
async fn a_prompt_before_a_path_parameter_keeps_the_parameter() -> Result<()> {
    let (base, seen) = serve().await?;
    let mut req = Request {
        url: format!("{base}/{{{{?Org}}}}/items/:id"),
        path_params: vec![field("id", "7")],
        ..Default::default()
    };
    req.settings.encode_url = true;
    send_with(req, answers(&[("Org", "acme")]), None, None).await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.target, "/acme/items/7");
    Ok(())
}

/// A collection with `collection.bru` and `ping.bru`.
fn collection(dir: &Path, collection_bru: &str) -> Result<(PathBuf, PathBuf)> {
    let root = dir.join("api");
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    std::fs::write(root.join("collection.bru"), collection_bru)?;
    let request = root.join("ping.bru");
    std::fs::write(
        &request,
        "meta {\n  name: Ping\n  type: http\n  seq: 1\n}\n\nget {\n  url: http://h\n  body: none\n  auth: none\n}\n",
    )?;
    Ok((root, request))
}

/// Inherited headers and auth are scanned: a collection header and the
/// collection's bearer token are asked for.
#[tokio::test]
async fn inherited_header_and_auth_prompts_are_asked_and_filled() -> Result<()> {
    let (base, seen) = serve().await?;
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(
        dir.path(),
        "headers {\n  X-Tenant: {{?Tenant}}\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{?Collection token}}\n}\n",
    )?;
    let req = Request {
        url: format!("{base}/x"),
        auth_type: "inherit".into(),
        ..Default::default()
    };
    assert_eq!(
        asked(req.clone(), Some(root.clone()), Some(path.clone())).await,
        ["Tenant", "Collection token"]
    );
    send_with(
        req,
        answers(&[("Tenant", "t1"), ("Collection token", "ct")]),
        Some(root),
        Some(path),
    )
    .await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.header("X-Tenant"), Some("t1"));
    assert_eq!(got.header("Authorization"), Some("Bearer ct"));
    Ok(())
}

/// Bruno's mergeHeaders keys headers by name: a request header replaces the
/// collection's header of that name, so the replaced value's prompt is
/// never asked.
#[tokio::test]
async fn an_overridden_inherited_header_is_not_asked() -> Result<()> {
    let (base, _seen) = serve().await?;
    let dir = tempfile::tempdir()?;
    let (root, path) = collection(dir.path(), "headers {\n  X-Env: {{?Replaced}}\n}\n")?;
    let req = Request {
        url: format!("{base}/x"),
        headers: vec![field("X-Env", "fixed")],
        ..Default::default()
    };
    assert_eq!(
        asked(req, Some(root), Some(path)).await,
        Vec::<String>::new()
    );
    Ok(())
}

/// The values are for one send: the request and the next engine keep the
/// placeholder.
#[tokio::test]
async fn answered_values_are_not_kept() -> Result<()> {
    let (base, _seen) = serve().await?;
    let req = Request {
        url: format!("{base}/{{{{?Id}}}}"),
        ..Default::default()
    };
    let mut engine = Engine::new()?;
    engine.prompts = answers(&[("Id", "1")]);
    engine
        .send(req.clone(), None, None, Selection::default())
        .await?;
    assert_eq!(req.url, format!("{base}/{{{{?Id}}}}"));
    // The same engine asked again (as the app does for every send) still
    // stops for it: nothing of the answer stayed in the session.
    engine.prompts = Prompts::Ask;
    let Err(error) = engine.send(req, None, None, Selection::default()).await else {
        panic!("the second send did not ask");
    };
    assert_eq!(
        error.downcast_ref::<NeedPrompts>().map(|n| n.0.clone()),
        Some(vec!["Id".to_owned()])
    );
    Ok(())
}

/// With URL encoding on (Bruno's default for new requests), a prompt in
/// the path and one in the query are filled and encoded once.
#[tokio::test]
async fn answered_prompts_with_url_encoding_on() -> Result<()> {
    let (base, seen) = serve().await?;
    let mut req = Request {
        url: format!("{base}/items/{{{{?Item Id}}}}?q={{{{?Search}}}}"),
        ..Default::default()
    };
    req.settings.encode_url = true;
    send_with(
        req,
        answers(&[("Item Id", "a b"), ("Search", "x y")]),
        None,
        None,
    )
    .await?;
    let got = wait_seen(&seen, 1).await.remove(0);
    assert_eq!(got.target, "/items/a%20b?q=x%20y");
    Ok(())
}

/// Two prompts in the URL path are asked in the order they are written.
#[tokio::test]
async fn url_prompts_keep_their_written_order() -> Result<()> {
    let req = Request {
        url: "http://127.0.0.1:9/a/{{?First}}/{{?Second}}".into(),
        ..Default::default()
    };
    assert_eq!(asked(req, None, None).await, ["First", "Second"]);
    Ok(())
}
