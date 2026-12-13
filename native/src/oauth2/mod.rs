//! OAuth 2.0 for Bruno and OpenCollection HTTP requests.
//!
//! In Auth, select oauth2 or inherit, then Review OAuth 2.0 settings to
//! resolve collection, folder, environment, dotenv and request variables.
//! Review is local and skips pre-request scripts. Send uses the resolved
//! settings after scripts. Select Get token or Sign in via browser first.
//!
//! - client_credentials sends scope and credentials as a form or Basic.
//! - password exchanges resource owner credentials using the token endpoint.
//! - authorization_code opens the system browser and waits up to 180s on
//!   an HTTP loopback callback. Register e.g. http://127.0.0.1:9876/callback
//!   or use port 0 for an ephemeral port. Blank state generates a nonce.
//!   PKCE defaults to S256 and is required for public clients.
//! - Refresh token uses refresh_token at refresh_token_url or access_token_url.
//!   Provider endpoints accept HTTPS or loopback HTTP and return JSON.
//! - Send uses access_token or id_token in Authorization (default Bearer,
//!   custom or empty prefix) or a URL query key (default access_token).
//!
//! Tokens are shared in memory by resolved credentials and scope until
//! cleared or the session changes. The runner reuses tokens for matching accounts.
//! Auto-fetch/refresh flags are preserved but only Auth buttons contact
//! providers. Other grants, custom callback schemes and additional
//! parameter blocks are unsupported.
mod callback;
#[cfg(test)]
mod tests;
mod ui;
pub use ui::{defaults, Controls, Panel};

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
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Hash, PartialEq, Eq)]
struct Key {
    root: Option<PathBuf>,
    environment: Option<String>,
    dotenv: Option<String>,
    fingerprint: [u8; 32],
}

type Slot = Arc<tokio::sync::Mutex<Option<Token>>>;

#[derive(Default, Clone)]
pub struct Tokens(Arc<Mutex<HashMap<Key, Slot>>>);

pub struct Account {
    settings: Settings,
    slot: Slot,
}

struct Settings {
    network: bruno_http::Network,
    authorization: Option<Url>,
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

impl Tokens {
    pub fn account(
        &self,
        fields: &[Field],
        vars: &BTreeMap<String, String>,
        root: Option<&Path>,
        selection: &Selection,
    ) -> Result<Account> {
        let mut values = BTreeMap::new();
        for field in fields.iter().filter(|f| f.enabled) {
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
        let authorization = match get("grant_type") {
            "authorization_code" => {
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
        let token = endpoint(get("access_token_url")).context("Token URL")?;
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
            authorization,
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
        .map(get);
        let fingerprint = digest(&SHA256, &serde_json::to_vec(&identity)?);
        let key = Key {
            root: root.map(Path::to_owned),
            environment: selection.environment.clone(),
            dotenv: selection.dotenv.clone(),
            fingerprint: fingerprint.as_ref().try_into().unwrap(),
        };
        let slot = self.0.lock().unwrap().entry(key).or_default().clone();
        Ok(Account { settings, slot })
    }
}

impl Account {
    pub fn with_network(mut self, network: bruno_http::Network) -> Self {
        self.settings.network = network;
        self
    }

    fn lock(&self) -> Result<tokio::sync::MutexGuard<'_, Option<Token>>> {
        self.slot
            .try_lock()
            .ok()
            .context("OAuth token operation in progress")
    }

    pub fn placement(&self) -> Result<Auth> {
        let slot = self.lock()?;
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
        let mut form = vec![];
        if let Some(authorization) = &settings.authorization {
            let code = callback::authorize(settings, authorization.clone(), open).await?;
            form.push(("grant_type", "authorization_code".into()));
            form.push(("code", code.value));
            form.push(("redirect_uri", code.redirect));
            if let Some(verifier) = code.verifier {
                form.push(("code_verifier", verifier));
            }
        } else {
            if let Some((username, password)) = &settings.resource_owner {
                form.push(("grant_type", "password".into()));
                form.push(("username", username.clone()));
                form.push(("password", password.clone()));
            } else {
                form.push(("grant_type", "client_credentials".into()));
            }
            if !settings.scope.is_empty() {
                form.push(("scope", settings.scope.clone()));
            }
        }
        *slot = Some(settings.exchange(&settings.token, form, None).await?);
        Ok(())
    }

    async fn refresh(&self) -> Result<()> {
        let mut slot = self.lock()?;
        let previous = slot
            .as_ref()
            .and_then(|t| t.refresh.as_deref())
            .context("No refresh token available")?;
        let form = vec![
            ("grant_type", "refresh_token".into()),
            ("refresh_token", previous.to_owned()),
        ];
        *slot = Some(
            self.settings
                .exchange(&self.settings.refresh, form, Some(previous))
                .await?,
        );
        Ok(())
    }
}

impl Settings {
    async fn exchange(
        &self,
        endpoint: &Url,
        mut form: Vec<(&str, String)>,
        previous: Option<&str>,
    ) -> Result<Token> {
        // Token exchanges use the selected route with an isolated cookie jar.
        let client = bruno_http::Client::with_network(self.network.clone())?
            .for_url(endpoint)
            .await?;
        let mut request = client
            .post(endpoint.clone())
            .timeout(Duration::from_secs(30))
            .header("Accept", "application/json");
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
        let mut response = request
            .form(&form)
            .send()
            .await
            .map_err(|e| e.without_url())
            .context("OAuth token request failed")?;
        ensure!(
            response.status().is_success(),
            "OAuth provider returned HTTP {}",
            response.status().as_u16()
        );
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
            ensure!(
                data.len() + chunk.len() <= 1024 * 1024,
                "OAuth response exceeds 1 MiB"
            );
            data.extend_from_slice(&chunk);
        }
        Token::parse(&data, previous)
    }
}
