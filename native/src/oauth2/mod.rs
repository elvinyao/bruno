//! OAuth 2.0 for Bruno and OpenCollection HTTP requests.
//!
//! In Auth, select oauth2 or inherit, then Review OAuth 2.0 settings to
//! resolve collection, folder, environment, dotenv and request variables.
//! Review is local and skips pre-request scripts. Send uses the resolved
//! settings after scripts. Browser sign-in always requires an explicit click.
//!
//! - client_credentials sends scope and credentials as a form or Basic.
//! - password exchanges resource owner credentials using the token endpoint.
//! - authorization_code opens the system browser and waits up to 180s on
//!   an HTTP loopback callback. Register e.g. http://127.0.0.1:9876/callback
//!   or use port 0 for an ephemeral port. Blank state generates a nonce.
//!   PKCE defaults to S256 and is required for public clients.
//! - implicit opens the same browser flow with response_type=token. The
//!   loopback page relays the redirect's fragment into its query, and the
//!   access token is taken from it without a token endpoint.
//! - Refresh token uses refresh_token at refresh_token_url or access_token_url.
//!   Provider endpoints accept HTTPS or loopback HTTP and return JSON.
//! - Send uses access_token or id_token in Authorization (default Bearer,
//!   custom or empty prefix) or a URL query key (default access_token).
//!
//! Tokens are shared in memory by resolved credentials and scope until
//! cleared or the session changes. The runner reuses tokens for matching accounts.
//! On Send or GraphQL introspection, auto_refresh_token (default false)
//! prefers a refresh grant for expired tokens. Otherwise auto_fetch_token
//! (default true) fetches missing or expired tokens for non-browser grants.
//! Other grants, custom callback schemes and additional parameters are unsupported.
#[cfg(test)]
mod b20_qa_tests;
mod callback;
#[cfg(test)]
mod tests;
mod ui;
pub use ui::{defaults, protocol_settings, Controls, Panel};

use crate::workspace::Selection;
use anyhow::{bail, ensure, Context, Result};
use bruno_files::Field;
use bruno_http::{interpolate, ApiKeyLocation, Auth};
use reqwest::Url;
use ring::digest::{digest, SHA256};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Hash, PartialEq, Eq)]
struct Key {
    root: Option<PathBuf>,
    environment: Option<String>,
    dotenv: Option<String>,
    fingerprint: [u8; 32],
}

#[derive(Default)]
struct Slot {
    token: tokio::sync::Mutex<Option<Token>>,
    completed: AtomicUsize,
}

#[derive(Default, Clone)]
pub struct Tokens(Arc<Mutex<HashMap<Key, Arc<Slot>>>>);

pub struct Account {
    settings: Settings,
    slot: Arc<Slot>,
}

struct Settings {
    network: bruno_http::Network,
    auto_fetch: bool,
    auto_refresh: bool,
    authorization: Option<Url>,
    /// Implicit grant: the browser redirect carries the token itself.
    implicit: bool,
    resource_owner: Option<(String, String)>,
    token: Url,
    refresh: Url,
    callback: String,
    pkce: bool,
    state: String,
    client_id: String,
    secret: String,
    basic: bool,
    scope: String,
    source: String,
    placement: Placement,
    /// Token calls made for a traced send join its timeline.
    trace: Option<crate::response::timeline::Recorder>,
    /// Bruno's Additional Parameters, enabled and named, values
    /// interpolated: (request kind, send in, name, value).
    params: Vec<(String, String, String, String)>,
}

enum Placement {
    Header(String),
    Query(String),
}

struct Token {
    access: String,
    id: Option<String>,
    refresh: Option<String>,
    expires: Option<Instant>,
}

impl Token {
    fn expired(&self) -> bool {
        self.expires.is_some_and(|until| Instant::now() >= until)
    }

    fn parse(data: &[u8], previous_refresh: Option<&str>) -> Result<Self> {
        let data: Value = serde_json::from_slice(data)
            .ok()
            .context("Expected JSON token response")?;
        let string = |name: &str| -> Result<Option<String>> {
            if data[name].is_null() {
                return Ok(None);
            }
            let value = data[name].as_str().context("Invalid OAuth token field")?;
            ensure!(
                !value.contains("{{") && !value.chars().any(char::is_control),
                "Invalid token characters"
            );
            Ok((!value.trim().is_empty()).then(|| value.to_owned()))
        };
        let expires = match &data["expires_in"] {
            Value::Null => None,
            value => {
                let seconds = value
                    .as_u64()
                    .or_else(|| value.as_str()?.parse().ok())
                    .context("Invalid expires_in")?;
                Some(
                    Instant::now()
                        .checked_add(Duration::from_secs(seconds))
                        .context("Invalid expiry")?,
                )
            }
        };
        Ok(Self {
            access: string("access_token")?.context("Missing access_token in OAuth response")?,
            id: string("id_token")?,
            refresh: string("refresh_token")?.or_else(|| previous_refresh.map(str::to_owned)),
            expires,
        })
    }
}

fn endpoint(value: &str) -> Result<Url> {
    let url = Url::parse(value.trim())
        .ok()
        .context("Expected an OAuth endpoint URL")?;
    ensure!(
        url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "OAuth endpoints require a host and no embedded credentials or fragment"
    );
    ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && callback::loopback(&url).is_some()),
        "OAuth endpoints require HTTPS or loopback HTTP"
    );
    Ok(url)
}

/// The token placement Bruno gives a gRPC call or a WebSocket handshake
/// with OAuth 2.0 (`placeOAuth2Token`): fetched or refreshed as on Send,
/// then an Authorization header or a query parameter.
pub async fn protocol_auth(
    tokens: &Tokens,
    fields: &[Field],
    vars: &BTreeMap<String, String>,
    root: Option<&Path>,
    selection: &Selection,
    network: Option<bruno_http::Network>,
) -> Result<Auth> {
    let account = tokens.account(fields, vars, root, selection)?;
    let account = match network {
        Some(network) => account.with_network(network),
        None => account,
    };
    account.placement().await
}

impl Tokens {
    pub fn account(
        &self,
        fields: &[Field],
        vars: &BTreeMap<String, String>,
        root: Option<&Path>,
        selection: &Selection,
    ) -> Result<Account> {
        let mut values = BTreeMap::new();
        // The implicit grant's form has no Token URL: one left from another
        // grant type is not read, so its variables need no value.
        let implicit = fields
            .iter()
            .any(|f| f.enabled && f.name == "grant_type" && f.value == "implicit");
        for field in fields.iter().filter(|f| f.enabled) {
            if implicit && field.name == "access_token_url" {
                continue;
            }
            let value = interpolate(&field.value, vars);
            ensure!(
                !value.contains("{{"),
                "Unresolved OAuth variable in {}",
                field.name
            );
            ensure!(
                values.insert(field.name.as_str(), value).is_none(),
                "Duplicate OAuth setting"
            );
        }
        let get = |name: &str| values.get(name).map(String::as_str).unwrap_or("");
        let flag = |name: &str, default: bool| match get(name) {
            "" => Ok(default),
            "true" => Ok(true),
            "false" => Ok(false),
            _ => bail!("Expected true or false for OAuth {name}"),
        };
        let authorization = match get("grant_type") {
            "authorization_code" | "implicit" => {
                Some(endpoint(get("authorization_url")).context("Authorization URL")?)
            }
            "client_credentials" | "password" => None,
            _ => bail!("Unsupported OAuth grant"),
        };
        let resource_owner = if get("grant_type") == "password" {
            ensure!(
                !get("username").is_empty() && !get("password").is_empty(),
                "Resource owner username and password required"
            );
            Some((get("username").to_owned(), get("password").to_owned()))
        } else {
            None
        };
        ensure!(
            !get("client_id").trim().is_empty()
                || (resource_owner.is_some()
                    && get("client_secret").is_empty()
                    && get("credentials_placement") != "basic_auth_header"),
            "OAuth client ID required"
        );
        let basic = match get("credentials_placement") {
            "basic_auth_header" => true,
            "" | "body" => false,
            _ => bail!("Unsupported OAuth client authentication"),
        };
        let implicit = get("grant_type") == "implicit";
        // The implicit grant has no token endpoint: Bruno hides the field,
        // so a Token URL left from another grant type is ignored.
        let token = match (implicit, &authorization) {
            (true, Some(authorization)) => authorization.clone(),
            _ => endpoint(get("access_token_url")).context("Token URL")?,
        };
        let refresh = match get("refresh_token_url") {
            "" => token.clone(),
            url => endpoint(url).context("Refresh URL")?,
        };
        let placement = match get("token_placement") {
            "" | "header" => Placement::Header(
                values
                    .get("token_header_prefix")
                    .cloned()
                    .unwrap_or_else(|| "Bearer".into()),
            ),
            "url" => Placement::Query(
                match get("token_query_key") {
                    "" => "access_token",
                    key => key,
                }
                .into(),
            ),
            _ => bail!("Unsupported OAuth token placement"),
        };
        ensure!(
            matches!(get("token_source"), "" | "access_token" | "id_token"),
            "Unsupported OAuth token source"
        );
        let settings = Settings {
            network: Default::default(),
            trace: None,
            params: Vec::new(),
            auto_fetch: authorization.is_none() && flag("auto_fetch_token", true)?,
            auto_refresh: flag("auto_refresh_token", false)?,
            authorization,
            implicit,
            resource_owner,
            token,
            refresh,
            placement,
            basic,
            scope: get("scope").into(),
            client_id: get("client_id").into(),
            secret: get("client_secret").into(),
            source: get("token_source").into(),
            callback: get("callback_url").into(),
            state: get("state").trim().into(),
            pkce: match get("pkce") {
                "true" | "" => true,
                "false" => false,
                _ => bail!("Invalid OAuth PKCE setting"),
            },
        };
        // Share across inherited requests, including different resource placements.
        // A change of provider, account, scope or environment selects a new slot.
        let identity = [
            "grant_type",
            "authorization_url",
            "access_token_url",
            "refresh_token_url",
            "callback_url",
            "client_id",
            "client_secret",
            "username",
            "password",
            "credentials_placement",
            "scope",
            "credentials_id",
            "pkce",
        ]
        .map(|name| match name {
            "access_token_url" if implicit => "",
            name => get(name),
        });
        let fingerprint = digest(&SHA256, &serde_json::to_vec(&identity)?);
        let key = Key {
            root: root.map(Path::to_owned),
            environment: selection.environment.clone(),
            dotenv: selection.dotenv.clone(),
            fingerprint: fingerprint.as_ref().try_into().unwrap(),
        };
        let slot = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(key)
            .or_default()
            .clone();
        Ok(Account { settings, slot })
    }
}

impl Account {
    pub fn with_network(mut self, network: bruno_http::Network) -> Self {
        self.settings.network = network;
        self
    }

    /// The request's own Additional Parameters (RQ-113): enabled rows with
    /// a name, their values interpolated as the other OAuth settings are.
    pub fn with_params(
        mut self,
        params: &[bruno_files::OAuth2Param],
        vars: &BTreeMap<String, String>,
    ) -> Self {
        self.settings.params = params
            .iter()
            .filter(|p| p.enabled && !p.name.trim().is_empty())
            .map(|p| {
                (
                    p.kind.clone(),
                    p.send_in.clone(),
                    interpolate(&p.name, vars),
                    interpolate(&p.value, vars),
                )
            })
            .collect();
        self
    }

    /// Record this send's token calls, as Bruno's timeline shows them.
    pub fn with_trace(mut self, trace: crate::response::timeline::Recorder) -> Self {
        self.settings.trace = Some(trace);
        self
    }

    fn lock(&self) -> Result<tokio::sync::MutexGuard<'_, Option<Token>>> {
        self.slot
            .token
            .try_lock()
            .ok()
            .context("OAuth token operation in progress")
    }

    /// A send owns its exchange future. Aborting it releases the lock so a
    /// waiting send can take over. Concurrent sends reuse a completed attempt,
    /// including a failure, instead of each retrying the same failed exchange.
    pub async fn placement(&self) -> Result<Auth> {
        let completed = self.slot.completed.load(Ordering::Relaxed);
        let mut slot = self.slot.token.lock().await;
        if slot.as_ref().is_none_or(Token::expired)
            && self.slot.completed.load(Ordering::Relaxed) == completed
        {
            let refresh = slot
                .as_ref()
                .and_then(|token| token.refresh.as_deref())
                .filter(|_| self.settings.auto_refresh);
            if refresh.is_some() || self.settings.auto_fetch {
                let result = self.settings.automatic(refresh).await;
                self.slot.completed.fetch_add(1, Ordering::Relaxed);
                *slot = Some(result?);
            }
        }
        let token = slot
            .as_ref()
            .context("Open Auth and get an OAuth 2.0 token first")?;
        ensure!(
            !token.expired(),
            "OAuth token expired. Open Auth to refresh or get a new token"
        );
        let value = if self.settings.source == "id_token" {
            token
                .id
                .as_ref()
                .context("Provider did not return an ID token")?
        } else {
            &token.access
        };
        Ok(match &self.settings.placement {
            Placement::Query(name) => Auth::ApiKey {
                name: name.clone(),
                value: value.clone(),
                location: ApiKeyLocation::Query,
            },
            Placement::Header(prefix) => Auth::ApiKey {
                name: "Authorization".into(),
                value: format!("{prefix} {value}").trim().to_owned(),
                location: ApiKeyLocation::Header,
            },
        })
    }

    async fn fetch(&self, open: impl FnOnce(&Url) -> Result<()>) -> Result<()> {
        let mut slot = self.lock()?;
        let settings = &self.settings;
        let token = if let Some(authorization) = &settings.authorization {
            let code = callback::authorize(settings, authorization.clone(), open).await?;
            if settings.implicit {
                let fields: serde_json::Map<String, Value> = code
                    .params
                    .into_iter()
                    .filter(|(name, _)| {
                        matches!(name.as_str(), "access_token" | "id_token" | "expires_in")
                    })
                    .map(|(name, value)| (name, Value::String(value)))
                    .collect();
                *slot = Some(Token::parse(&serde_json::to_vec(&fields)?, None)?);
                return Ok(());
            }
            let mut form = vec![
                ("grant_type", "authorization_code".into()),
                ("code", code.value),
                ("redirect_uri", code.redirect),
            ];
            if let Some(verifier) = code.verifier {
                form.push(("code_verifier", verifier));
            }
            settings.exchange(&settings.token, form, None).await?
        } else {
            settings.non_interactive().await?
        };
        *slot = Some(token);
        Ok(())
    }

    async fn refresh(&self) -> Result<()> {
        let mut slot = self.lock()?;
        let previous = slot
            .as_ref()
            .and_then(|t| t.refresh.as_deref())
            .context("No refresh token available")?;
        *slot = Some(self.settings.refresh_token(previous).await?);
        Ok(())
    }
}

use crate::response::timeline::{Answer, Exchange};

impl Settings {
    async fn automatic(&self, refresh: Option<&str>) -> Result<Token> {
        if let Some(previous) = refresh {
            let result = self.refresh_token(previous).await;
            if result.is_ok() || !self.auto_fetch {
                return result;
            }
        }
        self.non_interactive().await
    }

    async fn non_interactive(&self) -> Result<Token> {
        ensure!(self.authorization.is_none(), "Sign in via browser first");
        let mut form = vec![];
        if let Some((username, password)) = &self.resource_owner {
            form.push(("grant_type", "password".into()));
            form.push(("username", username.clone()));
            form.push(("password", password.clone()));
        } else {
            form.push(("grant_type", "client_credentials".into()));
        }
        if !self.scope.is_empty() {
            form.push(("scope", self.scope.clone()));
        }
        self.exchange(&self.token, form, None).await
    }

    async fn refresh_token(&self, previous: &str) -> Result<Token> {
        let form = vec![
            ("grant_type", "refresh_token".into()),
            ("refresh_token", previous.to_owned()),
        ];
        self.exchange(&self.refresh, form, Some(previous)).await
    }

    async fn exchange(
        &self,
        endpoint: &Url,
        mut form: Vec<(&str, String)>,
        previous: Option<&str>,
    ) -> Result<Token> {
        // Token exchanges use the selected route with an isolated cookie jar.
        let client = bruno_http::Client::with_network(self.network.clone())?;
        // Bruno's Additional Parameters of the token (or refresh) request.
        let kind = if previous.is_some() {
            "refresh"
        } else {
            "token"
        };
        let params: Vec<_> = self.params.iter().filter(|p| p.0 == kind).collect();
        let mut endpoint = endpoint.clone();
        for (_, _, name, value) in params.iter().filter(|p| p.1 == "queryparams") {
            endpoint.query_pairs_mut().append_pair(name, value);
        }
        let mut request = client.inner().post(endpoint.clone());
        // Bruno sends token requests through the same Axios instance as
        // requests: its runtime defaults go with the explicit Accept.
        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
        crate::default_headers::apply(
            &mut headers,
            &[],
            &[],
            self.network.http_version == bruno_http::HttpVersion::Http2,
        );
        for (name, value) in headers {
            request = request.header(name, value);
        }
        for (_, _, name, value) in params.iter().filter(|p| p.1 == "headers") {
            request = request.header(name.as_str(), value.as_str());
        }
        for (_, _, name, value) in params.iter().filter(|p| p.1 == "body") {
            form.push((name.as_str(), value.clone()));
        }
        if self.basic {
            // OAuth 2.0 section 2.3.1 encodes each component before Basic.
            let encode =
                |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            request = request.basic_auth(encode(&self.client_id), Some(encode(&self.secret)));
        } else if !self.client_id.is_empty() {
            form.push(("client_id", self.client_id.clone()));
            if !self.secret.is_empty() {
                form.push(("client_secret", self.secret.clone()));
            }
        }
        let request = request.form(&form).build().map_err(|e| e.without_url())?;
        let sent = self.trace.as_ref().map(|_| {
            let headers = bruno_http::trace::header_list(request.headers());
            let body = request
                .body()
                .and_then(reqwest::Body::as_bytes)
                .unwrap_or_default()
                .to_vec();
            (
                request.method().to_string(),
                request.url().to_string(),
                headers,
                body,
            )
        });
        let started = std::time::Instant::now();
        let mut answer: Option<Answer> = None;
        // Cover route selection, the exchange and the entire response body
        // even when nested TLS uses a separate HTTP connection.
        let exchange = async {
            let mut response = client
                .dispatch(request)
                .await
                .context("OAuth token request failed")?;
            let status = response.status().as_u16();
            answer = Some(Answer::new(
                status,
                bruno_http::trace::header_list(response.headers()),
                &[],
            ));
            ensure!(
                response.status().is_success(),
                "OAuth provider returned HTTP {status}"
            );
            let mut data = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
                ensure!(
                    data.len() + chunk.len() <= 1024 * 1024,
                    "OAuth response exceeds 1 MiB"
                );
                data.extend_from_slice(&chunk);
            }
            if let Some(answer) = &mut answer {
                *answer = Answer::new(status, std::mem::take(&mut answer.headers), &data);
            }
            Token::parse(&data, previous)
        };
        let result = tokio::time::timeout(Duration::from_secs(30), exchange)
            .await
            .context("OAuth token request timed out")
            .and_then(|result| result);
        if let (Some(trace), Some((method, url, headers, body))) = (&self.trace, sent) {
            let answer = answer.map(|answer| Answer {
                elapsed: Some(started.elapsed()),
                ..answer
            });
            trace.oauth(Exchange::oauth(
                &method,
                &url,
                headers,
                &body,
                answer,
                result.as_ref().err().map(|error| format!("{error:#}")),
            ));
        }
        result
    }
}
