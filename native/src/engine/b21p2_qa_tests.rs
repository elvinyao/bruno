//! B21 part 2 QA: runtime default headers on the wire against Bruno's
//! axios-instance / `applyOmitHeaders`, and script error locations
//! against bruno-js's `formatErrorWithContextV2`.
use super::*;
use crate::response::timeline::{ErrorContext, Recorder};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// A 127.0.0.1 server answering one request with `{}`; hands back its
/// header lines (names lower-cased).
async fn one_request() -> Result<(String, tokio::task::JoinHandle<Vec<(String, String)>>)> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let url = format!("http://{}/h", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut lines = BufReader::new(&mut socket).lines();
        let _ = lines.next_line().await;
        let mut headers = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
            }
        }
        let _ = socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            )
            .await;
        headers
    });
    Ok((url, task))
}

fn get<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
        .collect()
}

fn header(name: &str, value: &str, enabled: bool) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled,
        ..Default::default()
    }
}

/// A disabled request header does not claim a default (Bruno sends only
/// enabled headers, so axios adds its own); a header inherited from the
/// collection does, in any case; a lower-case, padded omit name omits.
#[tokio::test]
async fn qa_disabled_inherited_and_padded_names() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("api");
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    std::fs::write(
        root.join("collection.bru"),
        "headers {\n  accept: text/csv\n}\n",
    )?;
    let path = root.join("r.bru");
    let engine = Engine::new()?;
    let (url, task) = one_request().await?;
    let mut request = Request {
        url,
        headers: vec![header("User-Agent", "disabled-one", false)],
        ..Default::default()
    };
    request.settings.omit_headers = vec!["  connection ".into()];
    engine
        .send(request, Some(root), Some(path), Selection::default())
        .await?;
    let headers = task.await?;
    assert_eq!(get(&headers, "user-agent"), ["bruno-runtime/2.0.0"]);
    assert_eq!(
        get(&headers, "accept"),
        ["text/csv"],
        "inherited wins, once"
    );
    assert!(get(&headers, "connection").is_empty(), "{headers:?}");
    assert_eq!(get(&headers, "accept-encoding"), ["gzip, deflate, br"]);
    Ok(())
}

/// A GraphQL request goes through Bruno's axios instance too, so it gets
/// the defaults and honours omitHeaders.
#[tokio::test]
async fn qa_graphql_requests_get_the_defaults() -> Result<()> {
    let engine = Engine::new()?;
    let (url, task) = one_request().await?;
    let mut request = Request {
        url,
        method: "POST".into(),
        body_type: "graphql".into(),
        ..Default::default()
    };
    request.graphql.query = "{ a }".into();
    request.settings.omit_headers = vec!["User-Agent".into()];
    engine
        .send(request, None, None, Selection::default())
        .await?;
    let headers = task.await?;
    assert!(get(&headers, "user-agent").is_empty(), "{headers:?}");
    assert_eq!(
        get(&headers, "accept"),
        ["application/json, text/plain, */*"]
    );
    Ok(())
}

/// The context recorded for the `kind` script error of a send of `req`
/// from `users/get.bru` in a temp collection.
async fn context_of(req: Request, kind: &str) -> Result<Option<ErrorContext>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().to_owned();
    std::fs::create_dir(root.join("users"))?;
    let path = root.join("users").join("get.bru");
    let mut engine = Engine::new()?;
    let recorder = Recorder::default();
    engine.trace = Some(recorder.clone());
    let result = engine
        .send(req, Some(root), Some(path), Selection::default())
        .await;
    let outcome = match &result {
        Ok(reply) => recorder.finish(Ok(reply), None),
        Err(error) => recorder.finish(Err("x"), pre_request_error(error).as_deref()),
    };
    Ok(outcome
        .errors
        .iter()
        .find(|e| e.id == kind)
        .and_then(|e| e.context.as_deref().cloned()))
}

fn filler(lines: usize) -> String {
    (1..=lines)
        .map(|i| format!("const v{i} = {i};\n"))
        .collect()
}

/// An error thrown by a `bru` helper (an invalid variable name) points at
/// the user's line, as Bruno's parseStackTrace takes the first frame in
/// the script's file; the helper's own frames are not the script's.
#[tokio::test]
async fn qa_errors_thrown_inside_bru_helpers_point_at_the_users_line() -> Result<()> {
    let script = format!("{}bru.setVar('bad name', 1);\n", filler(100));
    let req = Request {
        url: "http://127.0.0.1:1/never".into(),
        pre_script: script,
        ..Default::default()
    };
    let context = context_of(req, "pre-request").await?.expect("a context");
    assert_eq!(context.line, 101, "{context:?}");
    assert!(
        context
            .lines
            .iter()
            .any(|(n, text, e)| *n == 101 && *e && text.contains("setVar")),
        "{context:?}"
    );
    assert!(
        context.stack.as_deref().is_some_and(|s| s
            .lines()
            .next()
            .unwrap_or_default()
            .contains("get.bru:101")),
        "{context:?}"
    );
    Ok(())
}

/// The same with a short script: Bruno still shows where it threw.
#[tokio::test]
async fn qa_short_script_helper_error_has_a_location() -> Result<()> {
    let req = Request {
        url: "http://127.0.0.1:1/never".into(),
        pre_script: "const a = 1;\nbru.setVar('bad name', a);\n".into(),
        ..Default::default()
    };
    let context = context_of(req, "pre-request").await?;
    assert_eq!(context.map(|c| c.line), Some(2));
    Ok(())
}

/// After an `await`, an error still points at its own line; CRLF scripts
/// count LF lines and show no `\r` (Bruno's normalizeLineEndings).
#[tokio::test]
async fn qa_async_and_crlf_locations() -> Result<()> {
    let req = Request {
        url: "http://127.0.0.1:1/never".into(),
        pre_script: "const a = 1;\r\nawait Promise.resolve();\r\n\r\nnull.x;\r\nconst b = 2;\r\n"
            .into(),
        ..Default::default()
    };
    let context = context_of(req, "pre-request").await?.expect("a context");
    assert_eq!(context.line, 4);
    assert_eq!(context.location(), "users/get.bru:4");
    assert!(context.lines.iter().all(|(_, t, _)| !t.contains('\r')));
    let error_line = context.lines.iter().find(|(_, _, e)| *e).unwrap();
    assert_eq!(error_line.1, "null.x;");
    assert_eq!(context.error_type, "TypeError");
    Ok(())
}

/// A post-response script and a tests script that throw get their own
/// contexts, by kind, on a reply that arrived.
#[tokio::test]
async fn qa_post_response_and_test_errors_have_contexts() -> Result<()> {
    let (url, task) = one_request().await?;
    let req = Request {
        url,
        post_script: "const r = res.getStatus();\nundefinedThing();\n".into(),
        tests: "\n\nthrow new RangeError('bad');\n".into(),
        ..Default::default()
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path().to_owned();
    let path = root.join("a.bru");
    let mut engine = Engine::new()?;
    let recorder = Recorder::default();
    engine.trace = Some(recorder.clone());
    let reply = engine
        .send(req, Some(root), Some(path), Selection::default())
        .await?;
    let _ = task.await?;
    let outcome = recorder.finish(Ok(&reply), None);
    let post = outcome
        .errors
        .iter()
        .find(|e| e.id == "post-response")
        .and_then(|e| e.context.clone())
        .expect("post-response context");
    assert_eq!(
        (post.location(), post.error_type.as_str()),
        ("a.bru:2".into(), "ReferenceError")
    );
    let test = outcome
        .errors
        .iter()
        .find(|e| e.id == "test")
        .and_then(|e| e.context.clone())
        .expect("test context");
    assert_eq!((test.line, test.error_type.as_str()), (3, "RangeError"));
    // Lines 1-3 around line 3 (none past the end: the script ends there).
    let numbers: Vec<u32> = test.lines.iter().map(|(n, _, _)| *n).collect();
    assert_eq!(numbers.first(), Some(&1));
    Ok(())
}

/// A thrown non-Error value has no stack, so Bruno shows only the message.
#[tokio::test]
async fn qa_thrown_strings_have_no_context() -> Result<()> {
    let req = Request {
        url: "http://127.0.0.1:1/never".into(),
        pre_script: "throw 'plain';\n".into(),
        ..Default::default()
    };
    assert!(context_of(req, "pre-request").await?.is_none());
    Ok(())
}

/// An error in a collection-level script gets no request location (D40③),
/// and does not borrow the request's file.
#[tokio::test]
async fn qa_collection_script_errors_borrow_no_location() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("api");
    std::fs::create_dir_all(&root)?;
    std::fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    std::fs::write(
        root.join("collection.bru"),
        "script:pre-request {\n  null.x;\n}\n",
    )?;
    let path = root.join("r.bru");
    let mut engine = Engine::new()?;
    let recorder = Recorder::default();
    engine.trace = Some(recorder.clone());
    let req = Request {
        url: "http://127.0.0.1:1/never".into(),
        pre_script: "const ok = 1;\n".into(),
        ..Default::default()
    };
    let Err(error) = engine
        .send(req, Some(root), Some(path), Selection::default())
        .await
    else {
        panic!("the collection script throws");
    };
    let outcome = recorder.finish(Err("x"), pre_request_error(&error).as_deref());
    assert!(
        outcome.errors.iter().all(|e| e.context.is_none()),
        "{:?}",
        outcome.errors
    );
    Ok(())
}
