use crate::interpolate::{interpolate, interpolate_json, interpolate_url};
use crate::sign::{Challenge, Signer};
use crate::{upload, CancellationToken, Error, UploadPart};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Method, Url};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Default)]
pub enum BodyKind {
    #[default]
    Text,
    /// Interpolate quoted strings with JSON escaping and unquoted values verbatim.
    /// Raw editor contents are sent without parsing or reformatting.
    Json,
    /// Validated, already interpolated GraphQL envelope.
    Graphql(serde_json::Map<String, serde_json::Value>),
    /// Replaces the raw body with URL-encoded fields, preserving duplicate keys.
    Form(Vec<(String, String)>),
    Multipart(Vec<UploadPart>),
    Binary {
        bytes: Vec<u8>,
        content_type: String,
    },
}

/// What a request's auth does on the wire after it is built.
#[derive(Default)]
pub(crate) struct Hooks {
    pub signer: Option<Signer>,
    pub challenge: Option<Challenge>,
}

#[derive(Clone, Copy)]
pub enum ApiKeyLocation {
    Header,
    Query,
}

#[derive(Clone, Default)]
pub enum Auth {
    #[default]
    None,
    Basic {
        username: String,
        password: String,
    },
    Bearer(String),
    OAuth1(crate::OAuth1),
    ApiKey {
        name: String,
        value: String,
        location: ApiKeyLocation,
    },
    /// Answers a `WWW-Authenticate: Digest` challenge once.
    Digest {
        username: String,
        password: String,
    },
    /// NTLM handshake over one kept-alive HTTP/1.1 connection.
    Ntlm {
        username: String,
        password: String,
        domain: String,
    },
    /// An `X-WSSE` UsernameToken header.
    Wsse {
        username: String,
        password: String,
    },
    AwsV4(crate::AwsV4),
    EdgeGrid(crate::EdgeGrid),
}

/// A single execution. Clones share the cancellation token. Use a fresh token
/// when reusing a cancelled template.
#[derive(Clone)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// Additional query fields, appended to the URL's existing query.
    pub params: Vec<(String, String)>,
    pub vars: BTreeMap<String, String>,
    pub body: String,
    pub body_kind: BodyKind,
    pub auth: Auth,
    /// Total time including the final body. Zero disables the deadline.
    pub timeout: Duration,
    /// Apply Bruno's component encoding before appending authentication.
    pub encode_url: bool,
    /// Whether a cross-origin redirect still sends Authorization and
    /// Proxy-Authorization (Bruno's "Forward Authorization on Redirect").
    /// Same-origin redirects always keep them.
    pub forward_authorization: bool,
    /// Zero returns the first redirect response to the caller.
    pub max_redirects: usize,
    /// Maximum decoded bytes retained. Check Response::truncated.
    pub max_response_bytes: usize,
    /// Receives the status once with an empty slice, then each decoded SSE chunk.
    pub on_sse: Option<crate::StreamObserver>,
    pub cancel: CancellationToken,
    /// Records the network log and the exchange for Bruno's Timeline.
    pub trace: Option<crate::Trace>,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            method: "GET".into(),
            url: String::new(),
            headers: Vec::new(),
            params: Vec::new(),
            vars: BTreeMap::new(),
            body: String::new(),
            body_kind: BodyKind::Text,
            auth: Auth::None,
            encode_url: false,
            timeout: Duration::from_secs(30),
            forward_authorization: true,
            max_redirects: 10,
            max_response_bytes: 16 * 1024 * 1024,
            on_sse: None,
            cancel: CancellationToken::new(),
            trace: None,
        }
    }
}

fn header_name(name: &str) -> Result<HeaderName, Error> {
    HeaderName::from_bytes(name.as_bytes()).map_err(|_| Error::InvalidHeader)
}

fn header_value(value: &str) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(value).map_err(|_| Error::InvalidHeader)
}

pub(crate) fn validate_url(url: &Url) -> Result<(), Error> {
    if matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(())
    } else {
        Err(Error::InvalidUrl)
    }
}

impl Request {
    /// The per-hop signer and challenge answer of this request's auth.
    pub(crate) async fn hooks(self) -> Hooks {
        let vars = &self.vars;
        let r = |s: &String| interpolate(s, vars);
        match self.auth {
            Auth::OAuth1(config) => Hooks {
                signer: Some(Signer::OAuth1(config.resolve(vars))),
                challenge: None,
            },
            Auth::AwsV4(config) => {
                let mut config = config.resolve(vars);
                if !config.profile_name.trim().is_empty() {
                    // Reads the shared AWS files off the runtime's workers.
                    let fallback = config.clone();
                    config = tokio::task::spawn_blocking(move || config.with_profile())
                        .await
                        .unwrap_or(fallback);
                }
                Hooks {
                    signer: config.usable().then_some(Signer::AwsV4(config)),
                    challenge: None,
                }
            }
            Auth::EdgeGrid(config) => Hooks {
                signer: Some(Signer::EdgeGrid(config.resolve(vars))),
                challenge: None,
            },
            Auth::Digest { username, password } => Hooks {
                signer: None,
                challenge: Challenge::digest(r(&username), r(&password)),
            },
            Auth::Ntlm {
                username,
                password,
                domain,
            } => Hooks {
                signer: None,
                challenge: Some(Challenge::ntlm(r(&username), r(&password), r(&domain))),
            },
            _ => Hooks::default(),
        }
    }

    fn resolve(&self, text: &str) -> String {
        interpolate(text, &self.vars)
    }

    fn fields(&self, pairs: &[(String, String)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (self.resolve(k), self.resolve(v)))
            .collect()
    }

    /// The placeholders that no variable resolves in the parts of this
    /// request that are interpolated: URL, query fields, headers, body and
    /// auth values, in order of first use.
    pub fn unresolved_variables(&self) -> Vec<String> {
        self.unresolved_variables_with(&self.url, None)
    }

    /// [`Self::unresolved_variables`] with `url` scanned in place of the
    /// request's own (the URL before its path parameters were encoded) and
    /// `graphql`, the GraphQL query and variables, scanned after the headers.
    pub fn unresolved_variables_with(&self, url: &str, graphql: Option<&str>) -> Vec<String> {
        let mut names = Vec::new();
        let mut scan = |text: &str| crate::interpolate::unresolved(text, &self.vars, &mut names);
        scan(url);
        for (name, value) in self.params.iter().chain(&self.headers) {
            scan(name);
            scan(value);
        }
        if let Some(text) = graphql {
            scan(text);
        }
        match &self.body_kind {
            BodyKind::Text | BodyKind::Json => scan(&self.body),
            BodyKind::Form(fields) => {
                for (name, value) in fields {
                    scan(name);
                    scan(value);
                }
            }
            BodyKind::Multipart(parts) => {
                for part in parts {
                    if let UploadPart::Text { value, .. } = part {
                        scan(value);
                    }
                }
            }
            BodyKind::Binary { content_type, .. } => scan(content_type),
            BodyKind::Graphql(_) => {}
        }
        match &self.auth {
            Auth::Basic { username, password } => {
                scan(username);
                scan(password);
            }
            Auth::Bearer(token) => scan(token),
            Auth::ApiKey { name, value, .. } => {
                scan(name);
                scan(value);
            }
            Auth::OAuth1(config) => {
                for value in config.values() {
                    scan(value);
                }
            }
            Auth::Digest { username, password } | Auth::Wsse { username, password } => {
                scan(username);
                scan(password);
            }
            Auth::Ntlm {
                username,
                password,
                domain,
            } => {
                scan(username);
                scan(password);
                scan(domain);
            }
            Auth::AwsV4(config) => {
                for value in config.values() {
                    scan(value);
                }
            }
            Auth::EdgeGrid(config) => {
                for value in config.values() {
                    scan(value);
                }
            }
            Auth::None => {}
        }
        names
    }

    pub fn resolved_url(&self) -> Result<Url, Error> {
        let resolved = if self.encode_url {
            crate::encoding::encode_url(&self.url, &self.vars)
        } else {
            interpolate_url(&self.url, &self.vars)
        };
        let raw = resolved.trim();
        if raw.is_empty() || raw.starts_with(['/', '\\', '?', '#']) {
            return Err(Error::InvalidUrl);
        }
        let parsed = if crate::encoding::authority_start(raw).is_some() {
            Url::parse(raw)
        } else {
            Url::parse(&format!("http://{raw}"))
        };
        parsed.map_err(|_| Error::InvalidUrl)
    }

    /// Build the GET upgrade with the same header and query auth as HTTP.
    /// Sign the actual HTTP handshake rather than the GraphQL envelope.
    pub async fn upgrade(self, client: &crate::Client) -> Result<reqwest::Request, Error> {
        use reqwest::cookie::CookieStore;
        let mut url = self.resolved_url()?;
        let scheme = match url.scheme() {
            "ws" => "http",
            "wss" => "https",
            _ => return Err(Error::InvalidUrl),
        };
        url.set_scheme(scheme).map_err(|_| Error::InvalidUrl)?;
        let (mut request, hooks) = self.build_at(client.inner(), url).await?;
        if !request.headers().contains_key("cookie") {
            if let Some(cookie) = client.jar.cookies(request.url()) {
                request.headers_mut().insert("cookie", cookie);
            }
        }
        match hooks.signer {
            Some(signer) => signer.signed_copy(&mut request).await,
            None => Ok(request),
        }
    }

    pub(crate) async fn build(
        self,
        client: &reqwest::Client,
    ) -> Result<(reqwest::Request, Hooks), Error> {
        let url = self.resolved_url()?;
        self.build_at(client, url).await
    }

    async fn build_at(
        mut self,
        client: &reqwest::Client,
        mut url: Url,
    ) -> Result<(reqwest::Request, Hooks), Error> {
        let method = Method::from_bytes(self.method.trim().to_ascii_uppercase().as_bytes())
            .map_err(|_| Error::InvalidMethod)?;
        let is_get = method == Method::GET;
        validate_url(&url)?;
        if !self.params.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(self.fields(&self.params));
        }
        if let BodyKind::Graphql(payload) = &self.body_kind {
            if is_get {
                // Replace reserved parameters, including stale operation names.
                let reserved = |key: &str| {
                    matches!(key, "query" | "operationName" | "variables" | "extensions")
                };
                if url.query_pairs().any(|(key, _)| reserved(&key)) {
                    let original = url.clone();
                    url.query_pairs_mut()
                        .clear()
                        .extend_pairs(original.query_pairs().filter(|(key, _)| !reserved(key)));
                }
                let mut pairs = url.query_pairs_mut();
                for (key, value) in payload {
                    if let Some(text) = value.as_str() {
                        pairs.append_pair(key, text);
                    } else {
                        pairs.append_pair(key, &value.to_string());
                    }
                }
            }
        }
        if let Auth::ApiKey {
            name,
            value,
            location: ApiKeyLocation::Query,
        } = &self.auth
        {
            set_query_key(&mut url, &self.resolve(name), &self.resolve(value));
        }
        let mut builder = client.request(method, url);

        let mut headers = HeaderMap::new();
        for (name, value) in &self.headers {
            headers
                .try_append(
                    header_name(&self.resolve(name))?,
                    header_value(&self.resolve(value))?,
                )
                .map_err(|_| Error::InvalidHeader)?;
        }

        match &self.auth {
            Auth::None
            | Auth::OAuth1(_)
            | Auth::Digest { .. }
            | Auth::Ntlm { .. }
            | Auth::AwsV4(_)
            | Auth::EdgeGrid(_)
            | Auth::ApiKey {
                location: ApiKeyLocation::Query,
                ..
            } => {}
            Auth::Basic { username, password } => {
                headers.remove(AUTHORIZATION);
                builder = builder.basic_auth(self.resolve(username), Some(self.resolve(password)));
            }
            Auth::Bearer(token) => {
                headers.remove(AUTHORIZATION);
                builder = builder.bearer_auth(self.resolve(token));
            }
            Auth::ApiKey {
                name,
                value,
                location: ApiKeyLocation::Header,
            } => {
                let mut value = header_value(&self.resolve(value))?;
                value.set_sensitive(true);
                headers
                    .try_insert(header_name(&self.resolve(name))?, value)
                    .map_err(|_| Error::InvalidHeader)?;
            }
            Auth::Wsse { username, password } => {
                let value =
                    crate::sign::wsse_header(&self.resolve(username), &self.resolve(password));
                // Node writes a Latin-1 user name as its own bytes.
                let mut value = crate::sign::latin1_header(&value)?;
                value.set_sensitive(true);
                headers.insert("x-wsse", value);
            }
        }

        if matches!(
            self.body_kind,
            BodyKind::Multipart(_) | BodyKind::Binary { .. }
        ) {
            headers.remove(reqwest::header::CONTENT_LENGTH);
            headers.remove(reqwest::header::TRANSFER_ENCODING);
        }
        if matches!(self.body_kind, BodyKind::Multipart(_)) {
            headers.remove(CONTENT_TYPE);
        }
        let has_type = headers.contains_key(CONTENT_TYPE);
        builder = builder.headers(headers);
        match std::mem::take(&mut self.body_kind) {
            BodyKind::Form(fields) => builder = builder.form(&self.fields(&fields)),
            BodyKind::Multipart(parts) => {
                let (mime, bytes) = upload::multipart(parts, &self.vars).await?;
                builder = builder.header(CONTENT_TYPE, mime).body(bytes);
            }
            BodyKind::Binary {
                bytes,
                content_type,
            } => {
                if bytes.len() > upload::MAX_UPLOAD_BYTES {
                    return Err(Error::InvalidUpload("binary exceeds 64 MiB"));
                }
                if !has_type {
                    let mime = self.resolve(&content_type);
                    builder = builder.header(
                        CONTENT_TYPE,
                        if mime.is_empty() {
                            "application/octet-stream"
                        } else {
                            &mime
                        },
                    );
                }
                builder = builder.body(bytes);
            }
            BodyKind::Graphql(_) if is_get => {}
            BodyKind::Graphql(payload) => {
                if !has_type {
                    builder = builder.header(CONTENT_TYPE, "application/json");
                }
                builder = builder.body(serde_json::to_vec(&payload).expect("GraphQL JSON values"));
            }
            BodyKind::Json => {
                if !has_type {
                    builder = builder.header(CONTENT_TYPE, "application/json");
                }
                builder = builder.body(interpolate_json(&self.body, &self.vars));
            }
            BodyKind::Text if !self.body.is_empty() => {
                if !has_type {
                    builder = builder.header(CONTENT_TYPE, "text/plain; charset=utf-8");
                }
                builder = builder.body(self.resolve(&self.body));
            }
            BodyKind::Text => {}
        }
        let request = builder.build()?;
        Ok((request, self.hooks().await))
    }
}

// URLSearchParams.set semantics: replace the first matching field and remove
// further duplicates. Leave unrelated repeated fields in their original order.
fn set_query_key(url: &mut Url, name: &str, value: &str) {
    // URLSearchParams.set serializes the entire query even for a new key.
    let original = url.clone();
    let mut pairs = url.query_pairs_mut();
    pairs.clear();
    let mut replaced = false;
    for (key, old) in original.query_pairs() {
        if key != name {
            pairs.append_pair(&key, &old);
        } else if !replaced {
            pairs.append_pair(name, value);
            replaced = true;
        }
    }
    if !replaced {
        pairs.append_pair(name, value);
    }
}
