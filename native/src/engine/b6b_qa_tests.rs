//! QA B6b: what a traced send leaves for the response pane (timeline
//! entry, script errors card, unresolved variables notice), compared with
//! bruno-electron's interpolate-vars.js / network/index.js and the app's
//! utils/response-pane-errors.
use super::*;
use crate::response::timeline::Recorder;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// Answers `count` connections with 200 "ok", returning each request line.
async fn serve(count: usize) -> Result<(String, tokio::task::JoinHandle<Result<Vec<String>>>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let base = format!("http://{}", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let mut seen = Vec::new();
        for _ in 0..count {
            let (mut socket, _) = listener.accept().await?;
            let mut lines = BufReader::new(&mut socket).lines();
            let first = lines.next_line().await?.unwrap_or_default();
            let mut length = 0usize;
            while let Some(line) = lines.next_line().await? {
                if line.is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        length = v.trim().parse()?;
                    }
                }
            }
            if length > 0 {
                let mut body = vec![0; length];
                tokio::io::AsyncReadExt::read_exact(lines.get_mut(), &mut body).await?;
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await?;
            seen.push(first);
        }
        Ok(seen)
    });
    Ok((base, task))
}

async fn traced(req: Request) -> Result<(Result<Reply>, crate::response::Outcome)> {
    let recorder = Recorder::default();
    let mut engine = Engine::new()?;
    engine.trace = Some(recorder.clone());
    let result = engine.send(req, None, None, Selection::default()).await;
    let outcome = match &result {
        Ok(reply) => recorder.finish(Ok(reply), None),
        Err(error) => recorder.finish(
            Err(&format!("{error:#}")),
            pre_request_error(error).as_deref(),
        ),
    };
    Ok((result, outcome))
}

fn path_param(value: &str) -> Field {
    Field {
        name: "id".into(),
        value: value.into(),
        enabled: true,
        ..Default::default()
    }
}

/// interpolate-vars.js interpolates every path parameter value with the
/// collector attached, whatever the URL encoding setting.
#[tokio::test]
async fn path_parameters_without_url_encoding_are_reported() -> Result<()> {
    let (base, server) = serve(1).await?;
    let req = Request {
        url: format!("{base}/items/:id"),
        path_params: vec![path_param("{{missingId}}")],
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    assert_eq!(outcome.unresolved, ["missingId"]);
    Ok(())
}

#[tokio::test]
async fn path_parameters_with_url_encoding_are_reported() -> Result<()> {
    let (base, server) = serve(1).await?;
    let mut req = Request {
        url: format!("{base}/items/:id"),
        path_params: vec![path_param("{{missingId}}")],
        ..Default::default()
    };
    req.settings.encode_url = true;
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    assert_eq!(outcome.unresolved, ["missingId"]);
    Ok(())
}

/// The Set's insertion order is the interpolation order: URL, headers,
/// then the GraphQL query and variables.
#[tokio::test]
async fn graphql_names_follow_url_and_header_names() -> Result<()> {
    let (base, server) = serve(1).await?;
    let req = Request {
        method: "POST".into(),
        url: format!("{base}/{{{{u}}}}"),
        headers: vec![Field {
            name: "X-H".into(),
            value: "{{h}}".into(),
            enabled: true,
            ..Default::default()
        }],
        body_type: "graphql".into(),
        graphql: bruno_files::Graphql {
            query: "query { a(x: \"{{g}}\") }".into(),
            variables: "{\"v\": \"{{gv}}\"}".into(),
            operation_name: String::new(),
        },
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    assert_eq!(outcome.unresolved, ["u", "h", "g", "gv"]);
    Ok(())
}

/// Both orders aside, GraphQL query and variables are covered.
#[tokio::test]
async fn graphql_query_and_variables_are_scanned() -> Result<()> {
    let (base, server) = serve(1).await?;
    let req = Request {
        method: "POST".into(),
        url: base,
        body_type: "graphql".into(),
        graphql: bruno_files::Graphql {
            query: "query { a(x: \"{{g}}\") }".into(),
            variables: "{\"v\": \"{{gv}}\"}".into(),
            operation_name: String::new(),
        },
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    let mut names = outcome.unresolved.clone();
    names.sort();
    assert_eq!(names, ["g", "gv"]);
    Ok(())
}

/// Basic and API key auth values, the URL, params, headers and the JSON
/// body; variables set by the pre-request script count as resolved; a
/// name used twice is listed once.
#[tokio::test]
async fn the_send_lists_each_missing_name_once() -> Result<()> {
    let (base, server) = serve(1).await?;
    let field = |name: &str, value: &str| Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Default::default()
    };
    let req = Request {
        method: "POST".into(),
        // The URL carries the query; the params table mirrors it.
        url: format!("{base}/{{{{seg}}}}?q={{{{q}}}}&again={{{{seg}}}}"),
        headers: vec![field("X-A", "{{fromScript}}"), field("X-B", "{{hdr}}")],
        body_type: "json".into(),
        body: r#"{"a":"{{bodyVar}}","b":"{{q}}","e":"{{empty}}"}"#.into(),
        auth_type: "basic".into(),
        auth: vec![field("username", "{{user}}"), field("password", "{{pw}}")],
        vars: vec![field("empty", "")],
        pre_script: "bru.setVar('fromScript', 'x');".into(),
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    assert_eq!(
        outcome.unresolved,
        ["seg", "q", "hdr", "bodyVar", "user", "pw"]
    );
    Ok(())
}

/// bru.getVar / bru.getEnvVar / bru.getProcessEnv of a missing name feed
/// the same collector in Bruno (bru.js #readVariable, getProcessEnv).
#[tokio::test]
async fn script_reads_of_missing_names_are_reported() -> Result<()> {
    let (base, server) = serve(1).await?;
    let req = Request {
        url: base,
        pre_script: "bru.getVar('rv'); bru.getEnvVar('ev'); bru.getProcessEnv('PE');".into(),
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    assert_eq!(outcome.unresolved, ["rv", "ev", "process.env.PE"]);
    Ok(())
}

/// network/index.js sends `error.message`, so the card shows "before",
/// not the script engine's wrapping.
#[tokio::test]
async fn script_error_messages_and_order_match_the_card() -> Result<()> {
    let (base, server) = serve(1).await?;
    let req = Request {
        url: base.clone(),
        pre_script: "throw new Error('before');".into(),
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    assert!(result.is_err());
    assert!(outcome.exchanges.is_empty(), "nothing was sent");
    assert_eq!(outcome.errors.len(), 1);
    assert_eq!(outcome.errors[0].title, "Pre-Request Script Error");
    let pre = outcome.errors[0].message.clone();

    // Post-response and test errors both list, post-response first.
    let req = Request {
        url: base,
        post_script: "throw new Error('after');".into(),
        tests: "throw new Error('in tests');".into(),
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    result?;
    server.await??;
    let titles: Vec<_> = outcome.errors.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Post-Response Script Error", "Test Script Error"]);
    assert_eq!(outcome.exchanges.len(), 1);
    // Messages carry the thrown text; the wrapping may differ, so report
    // what the card would show.
    assert!(pre.contains("before"), "{pre}");
    assert!(outcome.errors[0].message.contains("after"));
    assert!(outcome.errors[1].message.contains("in tests"));
    Ok(())
}

/// network/index.js sends `error.message` ("before"); the stack only
/// shows behind ErrorDetails' "Show stack trace" when Bruno has an error
/// context, and the collapsed preview is the message's first line.
#[tokio::test]
async fn script_error_messages_are_the_thrown_text() -> Result<()> {
    let req = Request {
        url: "http://127.0.0.1:1/".into(),
        pre_script: "throw new Error('before');".into(),
        ..Default::default()
    };
    let (_, outcome) = traced(req).await?;
    let pre = outcome.errors[0].clone();
    let (base, server) = serve(1).await?;
    let req = Request {
        url: base,
        post_script: "throw new Error('after');".into(),
        ..Default::default()
    };
    let (_, outcome) = traced(req).await?;
    server.await??;
    let post = outcome.errors[0].clone();
    assert_eq!(
        [
            pre.message.as_str(),
            pre.preview(),
            post.message.as_str(),
            post.preview()
        ],
        ["before", "before", "after", "after"]
    );
    Ok(())
}

/// A send that fails on the network keeps its entry with the error, the
/// request as sent and no response; the error is the same text the pane
/// shows, and secrets in process.env values appear only where they were
/// sent (Bruno does not mask the timeline either).
#[tokio::test]
async fn a_refused_send_keeps_its_entry() -> Result<()> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    let req = Request {
        method: "PATCH".into(),
        url: format!("http://127.0.0.1:{port}/x"),
        headers: vec![Field {
            name: "X-Id".into(),
            value: "7".into(),
            enabled: true,
            ..Default::default()
        }],
        body_type: "text".into(),
        body: "hello".into(),
        ..Default::default()
    };
    let (result, outcome) = traced(req).await?;
    let Err(error) = result else {
        bail!("the send should fail");
    };
    assert_eq!(outcome.exchanges.len(), 1);
    let entry = &outcome.exchanges[0];
    assert_eq!(entry.method, "PATCH");
    assert!(entry.response.is_none());
    assert_eq!(entry.error.as_deref(), Some(format!("{error:#}").as_str()));
    assert_eq!(&*entry.body, b"hello");
    assert!(entry.headers.iter().any(|(k, v)| k == "x-id" && v == "7"));
    assert!(entry
        .network
        .iter()
        .any(|l| l.kind == bruno_http::LogKind::Error));
    assert!(
        outcome.errors.is_empty(),
        "the card lists script errors only"
    );
    Ok(())
}
