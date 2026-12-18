//! OAuth 1.0 signing over the final URL, method and serialized request bytes.
use crate::{interpolate, Error};
use base64::{engine::general_purpose::STANDARD, Engine};
use hmac::{Mac, SimpleHmac};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use rand::{distributions::Alphanumeric, rngs::OsRng, Rng};
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE};
use reqwest::{Method, Request};
use rsa::{pkcs1::DecodeRsaPrivateKey, pkcs8::DecodePrivateKey, Pkcs1v15Sign, RsaPrivateKey};
use sha1::Sha1;
use sha2::{digest::crypto_common::BlockSizeUser, Digest, Sha256, Sha512};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(test)]
mod tests;

const FORM: &str = "application/x-www-form-urlencoded";
const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

fn encode(value: &str) -> String {
    utf8_percent_encode(value, ESCAPE).to_string()
}

fn hmac<D: Digest + BlockSizeUser>(key: &str, base: &str) -> String {
    let mut mac =
        SimpleHmac::<D>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
    mac.update(base.as_bytes());
    STANDARD.encode(mac.finalize().into_bytes())
}

fn digest(method: &str, body: &[u8]) -> Vec<u8> {
    match method {
        "HMAC-SHA256" | "RSA-SHA256" => Sha256::digest(body).to_vec(),
        "HMAC-SHA512" | "RSA-SHA512" => Sha512::digest(body).to_vec(),
        _ => Sha1::digest(body).to_vec(),
    }
}

type Params = BTreeMap<&'static str, String>;

fn is_form(req: &Request) -> bool {
    req.headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case(FORM))
}

// Replace previous OAuth fields without re-encoding the rest of the URL/form.
fn without_oauth(input: &str) -> Option<String> {
    let mut removed = false;
    let parts: Vec<_> = input
        .split('&')
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            let generated = matches!(
                percent_encoding::percent_decode_str(name)
                    .decode_utf8_lossy()
                    .as_ref(),
                "oauth_consumer_key"
                    | "oauth_token"
                    | "oauth_nonce"
                    | "oauth_timestamp"
                    | "oauth_version"
                    | "oauth_signature_method"
                    | "oauth_signature"
                    | "oauth_callback"
                    | "oauth_verifier"
                    | "oauth_body_hash"
            );
            removed |= generated;
            !generated
        })
        .collect();
    removed.then(|| parts.join("&"))
}

fn base_string(req: &Request, oauth: &Params, form: &[u8]) -> String {
    let mut url = req.url().clone();
    // Bruno preserves literal '+' in the URL but uses form decoding in the body.
    let query = url.query().unwrap_or_default().replace('+', "%2B");
    url.set_query(None);
    url.set_fragment(None);
    let mut pairs: Vec<_> = oauth.iter().map(|(k, v)| (encode(k), encode(v))).collect();
    for (key, value) in form_urlencoded::parse(query.as_bytes()).chain(form_urlencoded::parse(form))
    {
        if key != "oauth_signature" {
            pairs.push((encode(&key), encode(&value)));
        }
    }
    pairs.sort_unstable();
    let normalized = pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    format!(
        "{}&{}&{}",
        req.method(),
        encode(url.as_str()),
        encode(&normalized)
    )
}

/// OpenCollection field names, with @file(path) for a collection-relative PEM file.
#[derive(Clone)]
pub struct OAuth1 {
    fields: BTreeMap<String, String>,
    file_root: Option<PathBuf>,
}

impl OAuth1 {
    pub const METHODS: &[&'static str] = &[
        "HMAC-SHA1",
        "HMAC-SHA256",
        "HMAC-SHA512",
        "RSA-SHA1",
        "RSA-SHA256",
        "RSA-SHA512",
        "PLAINTEXT",
    ];

    pub fn new(fields: Vec<(String, String)>, root: Option<&Path>) -> Self {
        let mut fields: BTreeMap<_, _> = fields.into_iter().collect();
        // Decide whether to open a file before interpolating any variables.
        let file_root = fields.get_mut("privateKey").and_then(|key| {
            let path = key.strip_prefix("@file(")?.strip_suffix(')')?;
            *key = path.to_owned();
            Some(root.unwrap_or(Path::new("")).to_owned())
        });
        Self { fields, file_root }
    }

    pub(crate) fn resolve(mut self, vars: &BTreeMap<String, String>) -> Self {
        for value in self.fields.values_mut() {
            *value = interpolate(value, vars);
        }
        self
    }

    /// The configured values, which are interpolated before signing.
    pub(crate) fn values(&self) -> impl Iterator<Item = &str> {
        self.fields.values().map(String::as_str)
    }

    fn value(&self, name: &str) -> &str {
        self.fields.get(name).map_or("", String::as_str)
    }

    fn method(&self) -> &str {
        match self.value("signatureMethod") {
            "" => "HMAC-SHA1",
            other => other,
        }
    }

    // Strip replaced values from the replay template as well, so redirects
    // cannot replay a stale signature or a body that was never sent.
    fn prepare(&self, req: &mut Request) -> Result<(), Error> {
        match self.value("placement") {
            "query" => {
                if let Some(query) = req.url().query().and_then(without_oauth) {
                    req.url_mut().set_query(Some(&query));
                }
            }
            "body" => {
                if !is_form(req) {
                    *req.body_mut() = None;
                    req.headers_mut()
                        .insert(CONTENT_TYPE, HeaderValue::from_static(FORM));
                } else if let Some(body) = req.body() {
                    let form = body
                        .as_bytes()
                        .and_then(|v| std::str::from_utf8(v).ok())
                        .ok_or(Error::OAuth1("expected a UTF-8 form"))?;
                    if let Some(clean) = without_oauth(form) {
                        *req.body_mut() = Some(clean.into());
                    }
                }
                req.headers_mut().remove(CONTENT_LENGTH);
            }
            "header" | "" => {
                req.headers_mut().remove(AUTHORIZATION);
            }
            _ => return Err(Error::OAuth1("unsupported placement")),
        }
        Ok(())
    }

    pub(crate) async fn signed_copy(&self, template: &mut Request) -> Result<Request, Error> {
        self.prepare(template)?;
        let mut req = template.try_clone().ok_or(Error::CannotReplay)?;
        if self.method().starts_with("RSA-") {
            // File access, PEM parsing and RSA operations can block a runtime worker.
            let config = self.clone();
            return tokio::task::spawn_blocking(move || {
                config.apply(&mut req)?;
                Ok(req)
            })
            .await
            .map_err(|_| Error::OAuth1("RSA signing failed"))?;
        }
        self.apply(&mut req)?;
        Ok(req)
    }

    fn signature(&self, base: &str) -> Result<String, Error> {
        let token_secret = if self.value("accessToken").is_empty() {
            ""
        } else {
            self.value("accessTokenSecret")
        };
        let key = format!(
            "{}&{}",
            encode(self.value("consumerSecret")),
            encode(token_secret)
        );
        let padding = match self.method() {
            "PLAINTEXT" => return Ok(key),
            "HMAC-SHA1" => return Ok(hmac::<Sha1>(&key, base)),
            "HMAC-SHA256" => return Ok(hmac::<Sha256>(&key, base)),
            "HMAC-SHA512" => return Ok(hmac::<Sha512>(&key, base)),
            "RSA-SHA1" => Pkcs1v15Sign::new::<Sha1>(),
            "RSA-SHA256" => Pkcs1v15Sign::new::<Sha256>(),
            "RSA-SHA512" => Pkcs1v15Sign::new::<Sha512>(),
            _ => return Err(Error::OAuth1("unsupported signature method")),
        };
        let private_key = self.value("privateKey");
        let pem = if let Some(root) = &self.file_root {
            let invalid = || Error::OAuth1("Choose an RSA key file inside the collection");
            let root = root.canonicalize().map_err(|_| invalid())?;
            let path = root
                .join(private_key)
                .canonicalize()
                .map_err(|_| invalid())?;
            if !path.starts_with(&root) || !path.is_file() {
                return Err(invalid());
            }
            let pem = std::fs::read_to_string(path).map_err(|_| invalid())?;
            zeroize::Zeroizing::new(pem)
        } else {
            zeroize::Zeroizing::new(private_key.replace("\\n", "\n"))
        };
        let rsa = RsaPrivateKey::from_pkcs8_pem(pem.trim())
            .or_else(|_| RsaPrivateKey::from_pkcs1_pem(pem.trim()))
            .map_err(|_| Error::OAuth1("expected a PKCS#8 or PKCS#1 PEM private key"))?;
        let signature = rsa
            .sign_with_rng(&mut OsRng, padding, &digest(self.method(), base.as_bytes()))
            .map_err(|_| Error::OAuth1("RSA signing failed"))?;
        Ok(STANDARD.encode(signature))
    }

    fn parameters(&self) -> Result<Params, Error> {
        let nonce = match self.value("nonce") {
            "" => OsRng
                .sample_iter(Alphanumeric)
                .take(32)
                .map(char::from)
                .collect(),
            n => n.to_owned(),
        };
        let timestamp = match self.value("timestamp") {
            "" => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Error::OAuth1("invalid system clock"))?
                .as_secs()
                .to_string(),
            t => t.to_owned(),
        };
        let version = match self.value("version") {
            "" => "1.0",
            v => v,
        };
        let mut params = Params::from([
            ("oauth_consumer_key", self.value("consumerKey").to_owned()),
            ("oauth_nonce", nonce),
            ("oauth_signature_method", self.method().to_owned()),
            ("oauth_timestamp", timestamp),
            ("oauth_version", version.to_owned()),
        ]);
        for (name, field) in [
            ("oauth_token", "accessToken"),
            ("oauth_callback", "callbackUrl"),
            ("oauth_verifier", "verifier"),
        ] {
            let value = self.value(field);
            if !value.is_empty() {
                params.insert(name, value.to_owned());
            }
        }
        Ok(params)
    }

    fn apply(&self, req: &mut Request) -> Result<(), Error> {
        let mut oauth = self.parameters()?;
        let placement = self.value("placement");
        let is_form = is_form(req);
        let body = match req.body() {
            None => &[][..],
            Some(body) => body
                .as_bytes()
                .ok_or(Error::OAuth1("expected a buffered body"))?,
        };
        let form = if is_form
            && (placement == "body" || !matches!(*req.method(), Method::GET | Method::HEAD))
        {
            body
        } else {
            &[]
        };
        if !is_form && placement != "body" && self.value("includeBodyHash") == "true" {
            oauth.insert(
                "oauth_body_hash",
                STANDARD.encode(digest(self.method(), body)),
            );
        }
        let base = base_string(req, &oauth, form);
        oauth.insert("oauth_signature", self.signature(&base)?);
        match placement {
            "header" | "" => {
                let mut parts = Vec::new();
                let realm = self.value("realm");
                if !realm.is_empty() {
                    let escaped = realm.replace('\\', "\\\\").replace('"', "\\\"");
                    parts.push(format!("realm=\"{escaped}\""));
                }
                for (key, value) in oauth {
                    parts.push(format!("{key}=\"{}\"", encode(&value)));
                }
                let mut header = HeaderValue::from_str(&format!("OAuth {}", parts.join(", ")))
                    .map_err(|_| Error::InvalidHeader)?;
                header.set_sensitive(true);
                req.headers_mut().insert(AUTHORIZATION, header);
            }
            "query" => {
                req.url_mut().query_pairs_mut().extend_pairs(oauth);
            }
            "body" => {
                let encoded = form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(form_urlencoded::parse(form))
                    .extend_pairs(oauth)
                    .finish();
                *req.body_mut() = Some(encoded.into());
            }
            _ => return Err(Error::OAuth1("unsupported placement")),
        }
        Ok(())
    }
}
