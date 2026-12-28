//! B20 QA: the OAuth 2.0 implicit grant, driven through the loopback
//! callback as a browser would.
use super::*;
use std::sync::Arc;
use tokio::time::timeout;

fn fields(pairs: &[(&str, &str)]) -> Vec<Field> {
    pairs
        .iter()
        .map(|(name, value)| Field {
            data_type: String::new(),
            description: String::new(),
            name: (*name).into(),
            value: (*value).into(),
            enabled: true,
        })
        .collect()
}

fn implicit(extra: &[(&str, &str)]) -> Vec<Field> {
    let mut all = vec![
        ("grant_type", "implicit"),
        ("client_id", "spa"),
        ("authorization_url", "http://127.0.0.1:1234/auth"),
        ("callback_url", "http://127.0.0.1:0/cb"),
        ("state", "s1"),
    ];
    for (name, value) in extra {
        all.retain(|(n, _)| n != name);
        all.push((name, value));
    }
    fields(&all)
}

fn account(fields: &[Field]) -> Result<Arc<Account>> {
    Ok(Arc::new(Tokens::default().account(
        fields,
        &BTreeMap::new(),
        None,
        &Selection::default(),
    )?))
}

/// Start a fetch; returns the authorization URL's query and the task.
async fn start(
    account: &Arc<Account>,
) -> Result<(
    BTreeMap<String, String>,
    tokio::task::JoinHandle<Result<()>>,
)> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let current = account.clone();
    let task = tokio::spawn(async move {
        current
            .fetch(move |url| {
                let args: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
                let _ = tx.send(args);
                Ok(())
            })
            .await
    });
    let args = timeout(Duration::from_secs(5), rx).await??;
    Ok((args, task))
}

#[tokio::test]
async fn implicit_access_denied_ends_the_flow_with_an_error() -> Result<()> {
    let account = account(&implicit(&[]))?;
    let (args, task) = start(&account).await?;
    let redirect = &args["redirect_uri"];
    // An error without the state is not this flow's and is ignored.
    let stray = format!("{redirect}?error=access_denied");
    assert_eq!(reqwest::get(stray).await?.status(), 400);
    assert!(!task.is_finished());
    let denied = format!("{redirect}?error=access_denied&error_description=no&state=s1");
    assert_eq!(reqwest::get(denied).await?.status(), 400);
    let result = timeout(Duration::from_secs(2), task).await??;
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("declined"), "{error}");
    Ok(())
}

#[tokio::test]
async fn implicit_token_with_a_wrong_state_or_twice_given_is_ignored() -> Result<()> {
    let account = account(&implicit(&[]))?;
    let (args, task) = start(&account).await?;
    let redirect = &args["redirect_uri"];
    for bad in [
        format!("{redirect}?access_token=x&state=s2"),
        format!("{redirect}?access_token=x"),
        format!("{redirect}?access_token=x&access_token=y&state=s1"),
        format!("{redirect}?access_token=x&state=s1&state=s1"),
        format!("{redirect}x?access_token=x&state=s1"),
    ] {
        assert_eq!(reqwest::get(&bad).await?.status(), 400, "{bad}");
    }
    assert!(!task.is_finished());
    // An empty token is a decline, not a success.
    let empty = format!("{redirect}?access_token=&state=s1");
    assert_eq!(reqwest::get(empty).await?.status(), 400);
    assert!(timeout(Duration::from_secs(2), task).await??.is_err());
    Ok(())
}

#[tokio::test]
async fn implicit_refuses_a_callback_that_is_not_loopback_http() -> Result<()> {
    for callback in [
        "https://app.example/cb",
        "http://app.example/cb",
        "https://127.0.0.1:0/cb",
        "http://127.0.0.1:0/cb?x=1",
        "http://user@127.0.0.1:0/cb",
        "bruno://cb",
    ] {
        let account = account(&implicit(&[("callback_url", callback)]))?;
        let opened = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = opened.clone();
        let result = account
            .fetch(move |_| {
                seen.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            })
            .await;
        assert!(result.is_err(), "{callback} accepted");
        assert!(
            !opened.load(std::sync::atomic::Ordering::SeqCst),
            "{callback}: the browser was opened"
        );
    }
    Ok(())
}

#[tokio::test]
async fn implicit_after_switching_from_authorization_code_sends_no_secret_or_pkce() -> Result<()> {
    // Fields an Authorization Code form left behind (D38⑧ keeps them).
    let account = account(&implicit(&[
        ("client_secret", "left-behind"),
        ("pkce", "true"),
        ("access_token_url", "https://idp.example/token"),
        ("credentials_placement", "basic_auth_header"),
        ("scope", "a b"),
    ]))?;
    let (args, task) = start(&account).await?;
    assert_eq!(args["response_type"], "token");
    assert_eq!(args["scope"], "a b");
    for key in ["code_challenge", "code_challenge_method", "client_secret"] {
        assert!(!args.contains_key(key), "{key} sent: {args:?}");
    }
    let redirect = &args["redirect_uri"];
    let relayed = format!("{redirect}?access_token=tok&token_type=bearer&expires_in=3600&state=s1");
    assert_eq!(reqwest::get(relayed).await?.status(), 200);
    timeout(Duration::from_secs(2), task).await???;
    match account.placement().await? {
        Auth::ApiKey { value, .. } => assert_eq!(value, "Bearer tok"),
        _ => panic!("expected a header token"),
    }
    Ok(())
}

#[test]
fn implicit_ignores_a_hidden_token_url() {
    let result = Tokens::default().account(
        &implicit(&[("access_token_url", "http://idp.example/token")]),
        &BTreeMap::new(),
        None,
        &Selection::default(),
    );
    assert!(result.is_ok(), "{:#}", result.err().unwrap());
    let result = Tokens::default().account(
        &implicit(&[("access_token_url", "{{tokenUrl}}")]),
        &BTreeMap::new(),
        None,
        &Selection::default(),
    );
    assert!(result.is_ok(), "{:#}", result.err().unwrap());
}

#[tokio::test]
async fn switching_back_to_authorization_code_needs_the_token_url_again() -> Result<()> {
    let mut all = implicit(&[]);
    for field in &mut all {
        if field.name == "grant_type" {
            field.value = "authorization_code".into();
        }
    }
    all.extend(fields(&[("pkce", "true")]));
    let result = Tokens::default().account(&all, &BTreeMap::new(), None, &Selection::default());
    assert!(
        result.is_err(),
        "an authorization code grant without a Token URL"
    );
    Ok(())
}
