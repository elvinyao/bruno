use super::Settings;
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    digest::{digest, SHA256},
    rand::{SecureRandom, SystemRandom},
};
use std::{
    net::{IpAddr, Ipv4Addr},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::{Host, Url};

pub(super) const DEFAULT_CALLBACK: &str = "http://127.0.0.1:0/callback";

pub(super) fn loopback(url: &Url) -> Option<IpAddr> {
    match url.host()? {
        Host::Domain("localhost") => Some(Ipv4Addr::LOCALHOST.into()),
        Host::Ipv4(ip) if ip.is_loopback() => Some(ip.into()),
        Host::Ipv6(ip) if ip.is_loopback() => Some(ip.into()),
        _ => None,
    }
}

fn nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .ok()
        .context("Could not generate OAuth randomness")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(super) struct Code {
    pub value: String,
    pub redirect: String,
    pub verifier: Option<String>,
}

pub(super) async fn authorize(
    settings: &Settings,
    mut url: Url,
    open: impl FnOnce(&Url) -> Result<()>,
) -> Result<Code> {
    let mut redirect = Url::parse(if settings.callback.is_empty() {
        DEFAULT_CALLBACK
    } else {
        &settings.callback
    })
    .ok()
    .context("Expected a loopback callback URL")?;
    let ip = loopback(&redirect)
        .context("Set the callback to an HTTP loopback URL, e.g. http://127.0.0.1:9876/callback")?;
    ensure!(
        redirect.scheme() == "http"
            && redirect.query().is_none()
            && redirect.fragment().is_none()
            && redirect.username().is_empty()
            && redirect.password().is_none(),
        "Use a loopback HTTP callback without credentials, query or fragment"
    );
    let listener = TcpListener::bind((ip, redirect.port().unwrap_or(80)))
        .await
        .context("Could not bind OAuth callback")?;
    let port = listener.local_addr()?.port();
    redirect
        .set_port(Some(port))
        .ok()
        .context("Invalid callback port")?;
    let state = if settings.state.is_empty() {
        nonce()?
    } else {
        settings.state.clone()
    };
    ensure!(
        settings.pkce || !settings.secret.is_empty(),
        "Enable PKCE for public OAuth clients"
    );
    let verifier = settings.pkce.then(nonce).transpose()?;
    ensure!(
        !url.query_pairs().any(|(name, _)| matches!(
            name.as_ref(),
            "response_type"
                | "client_id"
                | "scope"
                | "redirect_uri"
                | "state"
                | "code_challenge"
                | "code_challenge_method"
        )),
        "Remove duplicate OAuth parameters from the authorization URL"
    );
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &settings.client_id)
            .append_pair("redirect_uri", redirect.as_str())
            .append_pair("state", &state);
        if !settings.scope.is_empty() {
            query.append_pair("scope", &settings.scope);
        }
        if let Some(verifier) = &verifier {
            let challenge = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()));
            query
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &challenge);
        }
    }
    open(&url)?;
    let value = timeout(Duration::from_secs(180), wait(&listener, &redirect, &state))
        .await
        .context("OAuth callback timed out")??;
    Ok(Code {
        value,
        redirect: redirect.to_string(),
        verifier,
    })
}

async fn wait(listener: &TcpListener, redirect: &Url, state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        // Browsers may preconnect or ask for a favicon. Ignore unrelated
        // connections, malformed input and callbacks from other flows.
        if let Ok(Ok(result)) = timeout(
            Duration::from_secs(2),
            receive(&mut stream, redirect, state),
        )
        .await
        {
            match result {
                Callback::Accepted(code) => return Ok(code),
                Callback::Declined => bail!("OAuth authorization declined or missing code"),
                Callback::Unrelated => continue,
            }
        }
    }
}

enum Callback {
    Accepted(String),
    Declined,
    Unrelated,
}

async fn receive(stream: &mut TcpStream, redirect: &Url, state: &str) -> std::io::Result<Callback> {
    let mut line = String::new();
    let mut reader = BufReader::new((&mut *stream).take(16384));
    reader.read_line(&mut line).await?;
    let target = line.split_whitespace().nth(1).unwrap_or("");
    let result = if line.starts_with("GET ") {
        callback(target, redirect, state).unwrap_or(Callback::Unrelated)
    } else {
        Callback::Unrelated
    };
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            return Ok(Callback::Unrelated);
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
    }
    let (status, text) = match &result {
        Callback::Accepted(_) => ("200 OK", "Authorization received. Return to Bruno."),
        Callback::Declined => (
            "400 Bad Request",
            "Authorization declined. Return to Bruno.",
        ),
        Callback::Unrelated => ("400 Bad Request", "Invalid callback."),
    };
    let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{text}");
    let _ = stream.write_all(response.as_bytes()).await;
    Ok(result)
}

fn callback(target: &str, redirect: &Url, state: &str) -> Option<Callback> {
    if target.split_once('?')?.0 != redirect.path() {
        return None;
    }
    let url = redirect.join(target).ok()?;
    if url.origin() != redirect.origin() || url.fragment().is_some() {
        return None;
    }
    let mut returned_state = None;
    let mut code = None;
    let mut denied = false;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "state" if returned_state.is_none() => returned_state = Some(value),
            "code" if code.is_none() => code = Some(value.into_owned()),
            "code" | "state" => return None,
            "error" => denied = true,
            _ => {}
        }
    }
    if returned_state.as_deref() != Some(state) {
        return None;
    }
    Some(match code {
        Some(code) if !denied && !code.is_empty() => Callback::Accepted(code),
        _ => Callback::Declined,
    })
}
