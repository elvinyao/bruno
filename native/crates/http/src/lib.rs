//! Native HTTP client for Bruno. Run on a Tokio runtime with I/O and time enabled.
//!
//! A Client is a session. Its clones share pooled connections and in-memory cookies.
//! Create a new client for a separate session. HTTP error statuses are responses.
//!
//! # Transport integration
//!
//! Build a [Network] with [Proxy::manual], [Proxy::Direct] or [Proxy::System]
//! and ordered [ClientCertificate] rules. Supply resolved credentials in memory
//! and absolute paths, then call [Client::with_network] on a blocking worker.
//! [Client::inner] exposes the pooled reqwest 0.12 client with proxy, CA roots
//! and cookies. Use [Client::dispatch] for each HTTP hop with PAC failover
//! and mTLS, or [Client::socket] for upgraded connections. [Client::execute]
//! handles redirects, cancellation and the overall timeout automatically.
//!
//! ```no_run
//! # async fn send() -> Result<(), bruno_http::Error> {
//! use bruno_http::{Client, Request};
//! let client = Client::try_new()?;
//! let request = Request {
//!     url: "{{base}}/items".into(),
//!     vars: [("base".into(), "https://example.org".into())].into(),
//!     ..Request::default()
//! };
//! let cancel = request.cancel.clone(); // hand to the UI for cancel.cancel()
//! let response = client.execute(request).await?;
//! assert!(!response.truncated);
//! # Ok(())
//! # }
//! ```

pub mod clock;
mod cookies;
pub mod dynamic;
mod interpolate;
mod network;
pub use network::{Protocol, Socket};
mod encoding;
mod oauth1;
mod pac;
pub use encoding::encode_component;
mod request;
mod sign;
pub mod trace;
mod upload;

pub use cookies::{
    parse_set_cookie, set_cookie_string, CookieError, CookieInput, ParsedCookie, StoredCookie,
};
pub use interpolate::{find_outside_prompts, interpolate, interpolate_json, unresolved};
pub use network::{
    ClientCertificate, CookiePolicy, HttpVersion, IdentityFiles, Network, Proxy, TlsPolicy,
};
pub use oauth1::OAuth1;
pub use request::{ApiKeyLocation, Auth, BodyKind, Request};
pub use sign::{wsse_header, AwsV4, EdgeGrid};
pub use tokio_util::sync::CancellationToken;
pub use trace::{LogKind, LogLine, Trace};
pub use upload::{UploadPart, MAX_UPLOAD_BYTES, MAX_UPLOAD_PARTS};

use reqwest::header::{
    ACCEPT, ACCEPT_ENCODING, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_ENCODING, CONTENT_LENGTH,
    CONTENT_TYPE, LOCATION, PROXY_AUTHORIZATION, TRANSFER_ENCODING, USER_AGENT,
};
use reqwest::{Method, StatusCode, Url};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type StreamObserver = std::sync::Arc<dyn Fn(u16, &[u8]) + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Network(&'static str),
    #[error("Cannot connect to proxy or host")]
    Connect,
    #[error("request cancelled")]
    Cancelled,
    #[error("request timed out")]
    Timeout,
    #[error("expected an absolute HTTP(S) URL without embedded credentials")]
    InvalidUrl,
    #[error("invalid HTTP method")]
    InvalidMethod,
    #[error("invalid request header")]
    InvalidHeader,
    #[error("OAuth 1.0: {0}")]
    OAuth1(&'static str),
    /// A signing scheme refused the request, such as EdgeGrid without its
    /// tokens.
    #[error("{0}")]
    Auth(&'static str),
    #[error("invalid redirect location")]
    InvalidRedirect,
    #[error("redirect limit exceeded")]
    TooManyRedirects,
    #[error("HTTP request could not be replayed")]
    CannotReplay,
    #[error("invalid upload: {0}")]
    InvalidUpload(&'static str),
    #[error(transparent)]
    Http(reqwest::Error),
}

impl From<reqwest::Error> for Error {
    fn from(err: reqwest::Error) -> Self {
        if err.is_timeout() {
            Self::Timeout
        } else {
            // A URL can contain query credentials. Keep it out of error messages.
            Self::Http(err.without_url())
        }
    }
}

#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    /// Repeated values are preserved. Non-UTF-8 bytes use lossy conversion.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Time from execution start through reading the retained body.
    pub elapsed: Duration,
    /// The actual final URL, potentially including query credentials.
    pub final_url: String,
    /// The HTTP/1 reason phrase when the server sent one other than the
    /// usual phrase for the status.
    pub reason: Option<String>,
    pub redirects: usize,
    /// True only when at least one decoded byte exceeded the requested cap.
    pub truncated: bool,
}

#[derive(Clone)]
pub struct Client {
    inner: reqwest::Client,
    network: Arc<Network>,
    jar: Arc<network::Cookies>,
    pac: Arc<pac::Cache>,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    /// Creates an isolated session. Panics if TLS initialization fails.
    /// Use try_new to handle initialization failures explicitly.
    pub fn new() -> Self {
        Self::try_new().expect("HTTP client initialization failed")
    }

    pub fn try_new() -> Result<Self, Error> {
        Self::with_network(Network::default())
    }

    /// The session's unexpired cookies, by domain, path and name.
    pub fn cookies(&self) -> Vec<StoredCookie> {
        self.jar.jar.list()
    }

    /// Add a cookie, or replace the one with its domain, path and name.
    pub fn put_cookie(&self, cookie: &CookieInput) -> Result<(), CookieError> {
        self.jar.jar.put(cookie)
    }

    /// Delete one cookie; false when there was no such cookie.
    pub fn remove_cookie(&self, domain: &str, path: &str, name: &str) -> bool {
        self.jar.jar.remove(domain, path, name)
    }

    /// Delete every cookie of `domain`, returning how many there were.
    pub fn clear_domain_cookies(&self, domain: &str) -> usize {
        self.jar.jar.clear_domain(domain)
    }

    /// Delete every cookie of the session.
    pub fn clear_cookies(&self) {
        self.jar.jar.clear()
    }

    /// Cancel using a clone of request.cancel, or drop the returned future.
    pub async fn execute(&self, request: Request) -> Result<Response, Error> {
        let started = Instant::now();
        let cancel = request.cancel.clone();
        let timeout = request.timeout;
        let trace = request.trace.clone();
        if let Some(trace) = &trace {
            trace.update(|data| data.started = Some(std::time::SystemTime::now()));
        }
        let send = self.send(request, started);
        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(Error::Cancelled),
            _ = tokio::time::sleep(timeout), if !timeout.is_zero() => Err(Error::Timeout),
            result = send => result,
        };
        if let (Some(trace), Err(error)) = (&trace, &result) {
            trace.push(LogKind::Error, error.to_string());
        }
        result
    }

    async fn send(&self, request: Request, started: Instant) -> Result<Response, Error> {
        let max_redirects = request.max_redirects;
        let forward_authorization = request.forward_authorization;
        let limit = request.max_response_bytes;
        let observer = request.on_sse.clone();
        let trace = request.trace.clone();
        let (mut outgoing, hooks) = request.build(&self.inner).await?;
        let (mut signer, mut challenge) = (hooks.signer, hooks.challenge);
        // NTLM authenticates one connection: run its handshake on a fresh
        // HTTP/1.1-only pool, so each retry reuses the connection that the
        // server just answered on.
        let pinned = match &challenge {
            Some(c) if c.pins_connection() => Some(self.http1_session().await?),
            _ => None,
        };
        let mut route: Option<(reqwest::Url, network::Pinned)> = None;
        let mut redirects = 0;
        let (mut incoming, hop_started) = loop {
            // All body modes use replayable in-memory bytes. Keep the template
            // separate so reqwest can select fresh cookies for every destination.
            let next = match &signer {
                Some(signer) => signer.signed_copy(&mut outgoing).await?,
                None => outgoing.try_clone().ok_or(Error::CannotReplay)?,
            };
            if let Some(trace) = &trace {
                self.trace_request(trace, &next, challenge.as_ref());
            }
            let hop_started = Instant::now();
            let response = match &pinned {
                Some(session) => {
                    let url = next.url().clone();
                    if route
                        .as_ref()
                        .is_none_or(|(at, _)| at.origin() != url.origin())
                    {
                        route = Some((url.clone(), session.pin(&url).await?));
                    }
                    let pinned = &mut route.as_mut().expect("route chosen above").1;
                    session.send_pinned(pinned, next).await?
                }
                None => self.dispatch(next).await?,
            };
            if let Some(trace) = &trace {
                trace_response(trace, &response, hop_started);
            }
            if let Some(answer) = challenge
                .as_mut()
                .map(|c| c.answer(&response, &outgoing))
                .transpose()?
                .flatten()
            {
                drain(response).await;
                outgoing.headers_mut().insert(AUTHORIZATION, answer);
                continue;
            }
            if max_redirects == 0 {
                break (response, hop_started);
            }
            let Some(target) = redirect_target(&response)? else {
                break (response, hop_started);
            };
            if redirects >= max_redirects {
                return Err(Error::TooManyRedirects);
            }
            if let Some(trace) = &trace {
                trace.push(
                    LogKind::Timing,
                    format!(
                        "Request completed in {} ms",
                        hop_started.elapsed().as_millis()
                    ),
                );
                if let Some(location) = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .filter(|location| !is_absolute_http(location))
                {
                    trace.push(
                        LogKind::Info,
                        format!("Resolving relative redirect URL: {location} \u{2192} {target}"),
                    );
                }
            }
            let same_origin = outgoing.url().origin() == target.origin();
            if !same_origin {
                // A signature is bound to the signed URL, as Bruno skips
                // re-signing AWS SigV4 requests across origins.
                signer = None;
            }
            let before = trace.as_ref().map(|_| outgoing.headers().clone());
            let method = outgoing.method().clone();
            follow(
                &mut outgoing,
                response.status(),
                target,
                forward_authorization,
            );
            if let Some(challenge) = &mut challenge {
                challenge.redirected(&mut outgoing, same_origin, forward_authorization);
            }
            if let (Some(trace), Some(before)) = (&trace, before) {
                trace_follow(trace, &before, &outgoing, &method, response.status());
            }
            redirects += 1;
        };

        let status = incoming.status().as_u16();
        let stream = observer.filter(|_| {
            incoming
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
        });
        if let Some(receive) = &stream {
            receive(status, &[]);
        }
        let final_url = incoming.url().to_string();
        let version = trace::version_text(incoming.version());
        let reason = incoming
            .extensions()
            .get::<hyper::ext::ReasonPhrase>()
            .map(|reason| String::from_utf8_lossy(reason.as_bytes()).into_owned());
        let headers = trace::header_list(incoming.headers());

        // Bound even the initial reservation independently of untrusted Content-Length.
        let initial = incoming.content_length().unwrap_or(0).min(1024 * 1024) as usize;
        let mut body = Vec::with_capacity(initial.min(limit));
        let mut truncated = false;
        while let Some(chunk) = incoming.chunk().await? {
            if let Some(receive) = &stream {
                receive(status, &chunk);
            }
            let count = chunk.len().min(limit - body.len());
            body.extend_from_slice(&chunk[..count]);
            if count < chunk.len() {
                truncated = true;
                // Continue live delivery after the retained body fills up.
                if stream.is_none() {
                    break;
                }
            }
        }
        let elapsed = started.elapsed();
        if let Some(trace) = &trace {
            trace.push(
                LogKind::Timing,
                format!(
                    "Request completed in {} ms",
                    hop_started.elapsed().as_millis()
                ),
            );
            trace.update(|data| {
                data.received = Some(trace::Received {
                    status,
                    version: version.into(),
                    headers: headers.clone(),
                    elapsed,
                });
            });
        }
        Ok(Response {
            status,
            headers,
            body,
            elapsed,
            final_url,
            reason,
            redirects,
            truncated,
        })
    }

    /// Bruno's request interceptor log for one hop: the request line, its
    /// data, the proxy mode and the headers sent.
    fn trace_request(
        &self,
        trace: &Trace,
        request: &reqwest::Request,
        challenge: Option<&sign::Challenge>,
    ) {
        use reqwest::cookie::CookieStore;
        let url = request.url().as_str();
        let now = std::time::SystemTime::now();
        trace.push(LogKind::Separator, "");
        trace.push(LogKind::Info, format!("Preparing request to {url}"));
        trace.push(
            LogKind::Info,
            format!("Current time is {}", trace::iso8601(now)),
        );
        trace.push(
            LogKind::Request,
            format!("{} {url}", request.method().as_str()),
        );
        let body = request
            .body()
            .and_then(reqwest::Body::as_bytes)
            .unwrap_or_default();
        let kept = &body[..body.len().min(trace::BODY_BYTES)];
        if !body.is_empty() {
            // The log line shows a shorter prefix than the Body block keeps.
            let shown = &body[..body.len().min(trace::LOG_BYTES)];
            let mut data = String::from_utf8_lossy(shown).into_owned();
            if shown.len() < body.len() {
                data.push_str(&format!("\n\u{2026} ({} bytes)", body.len()));
            }
            trace.push(LogKind::RequestData, data);
        }
        trace.push(
            LogKind::Info,
            self.network.proxy.describe(self.network.proxy_off_reason),
        );
        // The client adds Accept and the session's cookies when the request
        // has none; Host and Content-Length come from the connection.
        let mut headers = trace::header_list(request.headers());
        // An NTLM message is a credential: log its scheme only.
        if let Some(challenge) = challenge {
            for ((_, shown), (name, value)) in headers.iter_mut().zip(request.headers()) {
                if name == AUTHORIZATION && challenge.redacts(value) {
                    *shown = "NTLM <redacted>".into();
                }
            }
        }
        if !request.headers().contains_key(ACCEPT) {
            headers.push(("accept".into(), "*/*".into()));
        }
        if !request.headers().contains_key(reqwest::header::COOKIE) {
            if let Some(cookie) = self.jar.cookies(request.url()) {
                headers.push((
                    "cookie".into(),
                    String::from_utf8_lossy(cookie.as_bytes()).into_owned(),
                ));
            }
        }
        for (name, value) in &headers {
            trace.push(LogKind::RequestHeader, format!("{name}: {value}"));
        }
        trace.update(|data| {
            // A redirect that resends the same body shares the last copy.
            let body = match &data.sent {
                Some(last) if *last.body == *kept => last.body.clone(),
                _ => Arc::from(kept),
            };
            data.sent = Some(trace::Sent {
                method: request.method().as_str().to_owned(),
                url: url.to_owned(),
                headers,
                body,
            });
        });
    }
}

/// Read a challenge response to its end (up to 1 MiB) so its connection
/// goes back to the pool for the retry.
async fn drain(mut response: reqwest::Response) {
    let mut read = 0;
    while let Ok(Some(chunk)) = response.chunk().await {
        read += chunk.len();
        if read > 1024 * 1024 {
            break;
        }
    }
}

/// Bruno's response interceptor log: a non-2xx status first logs its
/// generic error line, as Bruno's HTTP client rejects it.
fn trace_response(trace: &Trace, response: &reqwest::Response, hop_started: Instant) {
    let status = response.status();
    if status.is_success() {
        if response.version() == reqwest::Version::HTTP_2 {
            trace.push(LogKind::Info, "Using HTTP/2, server supports multiplexing");
        }
    } else {
        trace.push(LogKind::Error, "there was an error executing the request!");
    }
    trace.push(
        LogKind::Timing,
        format!(
            "Response headers received in {} ms",
            hop_started.elapsed().as_millis()
        ),
    );
    let reason = response
        .extensions()
        .get::<hyper::ext::ReasonPhrase>()
        .map(|reason| String::from_utf8_lossy(reason.as_bytes()).into_owned())
        .or_else(|| status.canonical_reason().map(str::to_owned))
        .unwrap_or_default();
    trace.push(
        LogKind::Response,
        format!(
            "HTTP/{} {} {reason}",
            trace::version_text(response.version()),
            status.as_u16()
        ),
    );
    for (name, value) in trace::header_list(response.headers()) {
        trace.push(LogKind::ResponseHeader, format!("{name}: {value}"));
    }
}

/// What following a redirect changed, in Bruno's words; header names only.
fn trace_follow(
    trace: &Trace,
    before: &reqwest::header::HeaderMap,
    after: &reqwest::Request,
    method: &Method,
    status: StatusCode,
) {
    let mut removed: Vec<&str> = Vec::new();
    for name in before.keys() {
        if !after.headers().contains_key(name) && !removed.contains(&name.as_str()) {
            removed.push(name.as_str());
        }
    }
    if *method != Method::HEAD && matches!(status.as_u16(), 301..=303) {
        removed.retain(|name| {
            !matches!(
                *name,
                "content-type" | "content-length" | "content-encoding" | "transfer-encoding"
            )
        });
        trace.push(
            LogKind::Info,
            format!(
                "Changed method from {} to GET for {} redirect and removed request body",
                method.as_str(),
                status.as_u16()
            ),
        );
    }
    if !removed.is_empty() {
        // Bruno Native forwards only presentation headers across origins
        // (decision D9); say which ones stayed behind.
        trace.push(
            LogKind::Info,
            format!(
                "Cross-origin redirect: stripping {} (only Accept, Accept-Encoding, Accept-Language, User-Agent, Content-Type, Content-Encoding{} are forwarded)",
                removed.join(", "),
                if after.headers().contains_key(AUTHORIZATION)
                    || after.headers().contains_key(PROXY_AUTHORIZATION)
                {
                    ", Authorization and Proxy-Authorization"
                } else {
                    ""
                }
            ),
        );
    }
}

fn is_absolute_http(location: &str) -> bool {
    let lower = location.get(..8).unwrap_or(location).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn redirect_target(response: &reqwest::Response) -> Result<Option<Url>, Error> {
    if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        return Ok(None);
    }
    let Some(location) = response.headers().get(LOCATION) else {
        return Ok(None);
    };
    let location = location.to_str().map_err(|_| Error::InvalidRedirect)?;
    let url = response
        .url()
        .join(location)
        .map_err(|_| Error::InvalidRedirect)?;
    request::validate_url(&url).map_err(|_| Error::InvalidRedirect)?;
    Ok(Some(url))
}

/// Bruno's "Forward Authorization on Redirect": same-origin redirects keep
/// every header; a cross-origin redirect carries Authorization and
/// Proxy-Authorization only when `forward_authorization` is set.
fn follow(
    request: &mut reqwest::Request,
    status: StatusCode,
    target: Url,
    forward_authorization: bool,
) {
    // Bruno's redirect handler: 301, 302 and 303 turn every method but HEAD
    // into a GET without a body.
    let to_get = matches!(status.as_u16(), 301..=303) && request.method() != Method::HEAD;
    if to_get {
        *request.method_mut() = Method::GET;
        *request.body_mut() = None;
        for name in [
            CONTENT_TYPE,
            CONTENT_LENGTH,
            CONTENT_ENCODING,
            TRANSFER_ENCODING,
        ] {
            request.headers_mut().remove(name);
        }
    }
    if request.url().origin() != target.origin() {
        // Only carry presentation/body metadata across origins. Custom header
        // names can hold credentials, even when supplied directly by the editor.
        let mut safe = reqwest::header::HeaderMap::new();
        for name in [
            ACCEPT,
            ACCEPT_ENCODING,
            ACCEPT_LANGUAGE,
            USER_AGENT,
            CONTENT_TYPE,
            CONTENT_ENCODING,
        ] {
            for value in request.headers().get_all(&name) {
                if !value.is_sensitive() {
                    safe.append(name.clone(), value.clone());
                }
            }
        }
        if forward_authorization {
            for name in [AUTHORIZATION, PROXY_AUTHORIZATION] {
                for value in request.headers().get_all(&name) {
                    safe.append(name.clone(), value.clone());
                }
            }
        }
        *request.headers_mut() = safe;
    }
    *request.url_mut() = target;
}
