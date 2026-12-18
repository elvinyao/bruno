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

mod interpolate;
mod network;
pub use network::{Protocol, Socket};
mod encoding;
mod oauth1;
mod pac;
pub use encoding::encode_component;
mod request;
mod upload;

pub use interpolate::{interpolate, interpolate_json};
pub use network::{ClientCertificate, HttpVersion, IdentityFiles, Network, Proxy};
pub use oauth1::OAuth1;
pub use request::{ApiKeyLocation, Auth, BodyKind, Request};
pub use tokio_util::sync::CancellationToken;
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
    jar: Arc<reqwest::cookie::Jar>,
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

    /// Cancel using a clone of request.cancel, or drop the returned future.
    pub async fn execute(&self, request: Request) -> Result<Response, Error> {
        let started = Instant::now();
        let cancel = request.cancel.clone();
        let timeout = request.timeout;
        let send = self.send(request, started);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(Error::Cancelled),
            _ = tokio::time::sleep(timeout), if !timeout.is_zero() => Err(Error::Timeout),
            result = send => result,
        }
    }

    async fn send(&self, request: Request, started: Instant) -> Result<Response, Error> {
        let max_redirects = request.max_redirects;
        let forward_authorization = request.forward_authorization;
        let limit = request.max_response_bytes;
        let observer = request.on_sse.clone();
        let (mut outgoing, mut oauth1) = request.build(&self.inner).await?;
        let mut redirects = 0;
        let mut incoming = loop {
            // All body modes use replayable in-memory bytes. Keep the template
            // separate so reqwest can select fresh cookies for every destination.
            let next = match &oauth1 {
                Some(config) => config.signed_copy(&mut outgoing).await?,
                None => outgoing.try_clone().ok_or(Error::CannotReplay)?,
            };
            let response = self.dispatch(next).await?;
            if max_redirects == 0 {
                break response;
            }
            let Some(target) = redirect_target(&response)? else {
                break response;
            };
            if redirects >= max_redirects {
                return Err(Error::TooManyRedirects);
            }
            if outgoing.url().origin() != target.origin() {
                // A signature is bound to the signed URL, as Bruno skips
                // re-signing AWS SigV4 requests across origins.
                oauth1 = None;
            }
            follow(
                &mut outgoing,
                response.status(),
                target,
                forward_authorization,
            );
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
        let reason = incoming
            .extensions()
            .get::<hyper::ext::ReasonPhrase>()
            .map(|reason| String::from_utf8_lossy(reason.as_bytes()).into_owned());
        let headers = incoming
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.to_string(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();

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
        Ok(Response {
            status,
            headers,
            body,
            elapsed: started.elapsed(),
            final_url,
            reason,
            redirects,
            truncated,
        })
    }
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
