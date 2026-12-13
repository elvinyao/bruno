use super::*;
use bruno_http::OAuth1;

fn signed(url: String, placement: &str) -> Request {
    let auth = OAuth1::new(
        vec![
            ("consumerKey".into(), "client".into()),
            ("consumerSecret".into(), "a!".into()),
            ("signatureMethod".into(), "PLAINTEXT".into()),
            ("placement".into(), placement.into()),
        ],
        None,
    );
    Request {
        auth: Auth::OAuth1(auth),
        ..get(&url)
    }
}

#[tokio::test]
async fn oauth1_query_on_wire() {
    let (base, capture) = server(vec![ok()]).await;
    Client::new()
        .execute(signed(
            format!("{base}/a?id=one&oauth_signature=stale&id=two"),
            "query",
        ))
        .await
        .unwrap();
    let requests = capture.await.unwrap();
    let r = &requests[0];
    assert!(r.line.starts_with("GET /a?id=one&id=two&"));
    assert!(!r.line.contains("stale"));
    assert!(r.line.contains("oauth_signature=a%2521%26"));
    assert!(r.values("authorization").is_empty());
}

#[tokio::test]
async fn oauth1_same_origin_redirect_signs_new_path_with_empty_body_hash() {
    let (base, capture) = server(vec![reply("302 Found", "Location: /next\r\n", b""), ok()]).await;
    let fields = vec![
        ("consumerKey".into(), "client".into()),
        ("consumerSecret".into(), "test-only".into()),
        ("includeBodyHash".into(), "true".into()),
        ("timestamp".into(), "1234567890".into()),
        ("nonce".into(), "fixed-for-test".into()),
    ];
    let req = Request {
        auth: Auth::OAuth1(OAuth1::new(fields, None)),
        ..get(&format!("{base}/start"))
    };
    Client::new().execute(req).await.unwrap();
    let requests = capture.await.unwrap();
    let first = requests[0].values("authorization")[0];
    let second = requests[1].values("authorization")[0];
    for header in [first, second] {
        assert!(header.contains("oauth_body_hash=\"2jmj7l5rSw0yVb%2FvlWAYkK%2FYBwk%3D\""));
        assert!(header.contains("oauth_nonce=\"fixed-for-test\""));
        assert!(header.contains("oauth_signature=\""));
    }
    assert_ne!(first, second);
}

#[tokio::test]
async fn oauth1_form_credentials_stay_on_origin() {
    let (other, second) = server(vec![ok()]).await;
    let (base, first) = server(vec![reply(
        "307 Temporary Redirect",
        &format!("Location: {other}/end\r\n"),
        b"",
    )])
    .await;
    let req = Request {
        method: "POST".into(),
        body_kind: BodyKind::Form(vec![("k".into(), "1".into()), ("k".into(), "2".into())]),
        ..signed(format!("{base}/form"), "body")
    };
    Client::new().execute(req).await.unwrap();
    let sent = first.await.unwrap();
    assert!(sent[0]
        .body
        .starts_with("k=1&k=2&oauth_consumer_key=client"));
    assert!(sent[0].body.contains("oauth_signature=a%2521%26"));
    assert_eq!(second.await.unwrap()[0].body, "k=1&k=2");
}
