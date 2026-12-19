//! Akamai EdgeGrid (EG1-HMAC-SHA256), byte for byte as Akamai's reference
//! client and Bruno's signer build it.

use super::{base64_hmac_sha256, present};
use crate::{interpolate, Error};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::header::{HeaderValue, AUTHORIZATION};
use reqwest::{Request, Url};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const MAX_BODY_SIZE_DEFAULT: usize = 131_072;

/// Bruno's Akamai EdgeGrid fields. Values may hold `{{variables}}`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EdgeGrid {
    pub access_token: String,
    pub client_token: String,
    pub client_secret: String,
    pub base_url: String,
    pub nonce: String,
    pub timestamp: String,
    pub headers_to_sign: String,
    pub max_body_size: String,
}

impl EdgeGrid {
    pub(crate) fn values(&self) -> [&str; 8] {
        [
            &self.access_token,
            &self.client_token,
            &self.client_secret,
            &self.base_url,
            &self.nonce,
            &self.timestamp,
            &self.headers_to_sign,
            &self.max_body_size,
        ]
    }

    pub(crate) fn resolve(&self, vars: &BTreeMap<String, String>) -> Self {
        let r = |s: &String| interpolate(s, vars);
        Self {
            access_token: r(&self.access_token),
            client_token: r(&self.client_token),
            client_secret: r(&self.client_secret),
            base_url: r(&self.base_url),
            nonce: r(&self.nonce),
            timestamp: r(&self.timestamp),
            headers_to_sign: r(&self.headers_to_sign),
            max_body_size: r(&self.max_body_size),
        }
    }

    fn max_body(&self) -> usize {
        // parseInt: the leading digits, else the default.
        let digits: String = self
            .max_body_size
            .trim()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        match digits.parse::<usize>() {
            Ok(n) if n > 0 => n,
            _ => MAX_BODY_SIZE_DEFAULT,
        }
    }

    /// The `Authorization` value for a request.
    pub(crate) fn header(
        &self,
        method: &str,
        url: &Url,
        headers: &reqwest::header::HeaderMap,
        body: &[u8],
        nonce: &str,
        timestamp: &str,
    ) -> Result<String, Error> {
        for (value, name) in [
            (&self.access_token, "EdgeGrid: accessToken is required"),
            (&self.client_token, "EdgeGrid: clientToken is required"),
            (&self.client_secret, "EdgeGrid: clientSecret is required"),
        ] {
            if !present(value) {
                return Err(Error::Auth(name));
            }
        }
        let nonce = if present(&self.nonce) {
            &self.nonce
        } else {
            nonce
        };
        let timestamp = if present(&self.timestamp) {
            &self.timestamp
        } else {
            timestamp
        };
        let (scheme, host) = if present(&self.base_url) {
            let base = self.base_url.trim();
            let lower = base.to_ascii_lowercase();
            let has_scheme = lower.split_once("://").is_some_and(|(s, _)| {
                s.starts_with(|c: char| c.is_ascii_alphabetic())
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
            });
            let full = if has_scheme {
                base.to_owned()
            } else {
                format!("{}://{base}", url.scheme())
            };
            let parsed =
                Url::parse(&full).map_err(|_| Error::Auth("EdgeGrid: invalid Base URL"))?;
            (parsed.scheme().to_owned(), host_of(&parsed))
        } else {
            (url.scheme().to_owned(), host_of(url))
        };
        let mut path = url.path().to_owned();
        // WHATWG `search` is empty for a bare `?`.
        if let Some(query) = url.query().filter(|q| !q.is_empty()) {
            path.push('?');
            path.push_str(query);
        }
        let auth = format!(
            "EG1-HMAC-SHA256 client_token={};access_token={};timestamp={timestamp};nonce={nonce};",
            self.client_token, self.access_token
        );
        let data = [
            method.to_ascii_uppercase(),
            scheme,
            host,
            path,
            canonical_headers(&self.headers_to_sign, headers),
            content_hash(method, body, self.max_body()),
            auth.clone(),
        ]
        .join("\t");
        let key = base64_hmac_sha256(timestamp.as_bytes(), self.client_secret.as_bytes());
        let signature = base64_hmac_sha256(data.as_bytes(), key.as_bytes());
        Ok(format!("{auth}signature={signature}"))
    }

    /// Sign `req` in place.
    pub(crate) fn sign(&self, req: &mut Request) -> Result<(), Error> {
        let body = req
            .body()
            .map(|b| b.as_bytes().ok_or(Error::CannotReplay))
            .transpose()?
            .unwrap_or_default()
            .to_vec();
        let header = self.header(
            req.method().as_str(),
            req.url(),
            req.headers(),
            &body,
            &crate::dynamic::uuid(),
            &timestamp(),
        )?;
        let mut value = HeaderValue::from_str(&header).map_err(|_| Error::InvalidHeader)?;
        value.set_sensitive(true);
        req.headers_mut().insert(AUTHORIZATION, value);
        Ok(())
    }
}

fn host_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

/// `name:value` for each configured header the request has, in the
/// configured order, tab-joined.
fn canonical_headers(names: &str, headers: &reqwest::header::HeaderMap) -> String {
    if !present(names) {
        return String::new();
    }
    names
        .split(',')
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .filter_map(|name| {
            let value = headers.get(name.as_str())?;
            let value = String::from_utf8_lossy(value.as_bytes());
            Some(format!(
                "{name}:{}",
                value.split_whitespace().collect::<Vec<_>>().join(" ")
            ))
        })
        .collect::<Vec<_>>()
        .join("\t")
}

/// Akamai hashes the body of a POST only, cut to `max` bytes.
fn content_hash(method: &str, body: &[u8], max: usize) -> String {
    if !method.eq_ignore_ascii_case("POST") || body.is_empty() {
        return String::new();
    }
    STANDARD.encode(Sha256::digest(&body[..body.len().min(max)]))
}

/// `YYYYMMDDTHH:MM:SS+0000` for now.
pub(crate) fn timestamp() -> String {
    let iso = crate::trace::iso8601(std::time::SystemTime::now());
    format!(
        "{}{}{}T{}+0000",
        &iso[0..4],
        &iso[5..7],
        &iso[8..10],
        &iso[11..19]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderMap;

    const HOST: &str = "https://akaa-baseurl-xxxxxxxxxxx-xxxxxxxxxxxxx.luna.akamaiapis.net";

    fn creds() -> EdgeGrid {
        EdgeGrid {
            client_token: "akab-client-token-xxx-xxxxxxxxxxxxxxxx".into(),
            access_token: "akab-access-token-xxx-xxxxxxxxxxxxxxxx".into(),
            client_secret: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx=".into(),
            nonce: "nonce-xx-xxxx-xxxx-xxxx-xxxxxxxxxxxx".into(),
            timestamp: "20140321T19:34:21+0000".into(),
            ..EdgeGrid::default()
        }
    }

    fn signature(
        config: &EdgeGrid,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> String {
        let url = Url::parse(&format!("{HOST}{path}")).unwrap();
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.insert(
                reqwest::header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        let header = config
            .header(method, &url, &map, body.as_bytes(), "unused", "unused")
            .unwrap();
        header.split("signature=").nth(1).unwrap().to_owned()
    }

    /// Akamai's official vectors (AkamaiOPEN-edgegrid-node test_data.json),
    /// as Bruno's tests use them.
    #[test]
    fn akamai_official_vectors() {
        let c = creds();
        assert_eq!(
            signature(&c, "GET", "/", &[], ""),
            "tL+y4hxyHxgWVD30X3pWnGKHcPzmrIF+LThiAOhMxYU="
        );
        assert_eq!(
            signature(&c, "GET", "/testapi/v1/t1?p1=1&p2=2", &[], ""),
            "hKDH1UlnQySSHjvIcZpDMbQHihTQ0XyVAKZaApabdeA="
        );
        assert_eq!(
            signature(
                &c,
                "POST",
                "/testapi/v1/t3",
                &[],
                "datadatadatadatadatadatadatadata"
            ),
            "hXm4iCxtpN22m4cbZb4lVLW5rhX8Ca82vCFqXzSTPe4="
        );
        assert_eq!(
            signature(&c, "POST", "/testapi/v1/t6", &[], ""),
            "1gEDxeQGD5GovIkJJGcBaKnZ+VaPtrc4qBUHixjsPCQ="
        );
        let signed = EdgeGrid {
            headers_to_sign: "X-Test1,X-Test2,X-Test3".into(),
            max_body_size: "2048".into(),
            ..creds()
        };
        assert_eq!(
            signature(
                &signed,
                "GET",
                "/testapi/v1/t4",
                &[("X-Test1", "test-simple-header")],
                ""
            ),
            "8F9AybcRw+PLxnvT+H0JRkjROrrUgsxJTnRXMzqvcwY="
        );
        assert_eq!(
            signature(
                &signed,
                "GET",
                "/testapi/v1/t4",
                &[("X-Test1", "\"     test-header-with-spaces     \"")],
                ""
            ),
            "ucq2AbjCNtobHfCTuS38fdkl5UDdWHZhQX46fYR8CqI="
        );
        assert_eq!(
            signature(
                &signed,
                "GET",
                "/testapi/v1/t4",
                &[("X-Test1", "     first-thing      second-thing")],
                ""
            ),
            "WtnneL539UadAAOJwnsXvPqT4Kt6z7HMgBEwAFpt3+c="
        );
        assert_eq!(
            signature(
                &signed,
                "GET",
                "/testapi/v1/t4",
                &[("X-Test2", "t2"), ("X-Test1", "t1"), ("X-Test3", "t3")],
                ""
            ),
            "Wus73Nx8jOYM+kkBFF2q8D1EATRIMr0WLWwpLBgkBqY="
        );
    }

    #[test]
    fn header_shape_base_url_and_required_fields() {
        let c = creds();
        let url = Url::parse("http://localhost:6000/a?b=1").unwrap();
        let header = c
            .header("GET", &url, &HeaderMap::new(), b"", "n", "t")
            .unwrap();
        assert!(header.starts_with(
            "EG1-HMAC-SHA256 client_token=akab-client-token-xxx-xxxxxxxxxxxxxxxx;access_token=akab-access-token-xxx-xxxxxxxxxxxxxxxx;timestamp=20140321T19:34:21+0000;nonce=nonce-xx-xxxx-xxxx-xxxx-xxxxxxxxxxxx;signature="
        ));
        // A scheme-less Base URL borrows the request's scheme; a full one
        // signs the same as the request at that host.
        let rebased = EdgeGrid {
            base_url: "akaa-baseurl-xxxxxxxxxxx-xxxxxxxxxxxxx.luna.akamaiapis.net".into(),
            ..creds()
        };
        let other = Url::parse("https://proxy.example/testapi/v1/t1?p1=1&p2=2").unwrap();
        let signed = rebased
            .header("GET", &other, &HeaderMap::new(), b"", "", "")
            .unwrap();
        assert!(signed.ends_with("hKDH1UlnQySSHjvIcZpDMbQHihTQ0XyVAKZaApabdeA="));
        let missing = EdgeGrid {
            client_secret: " ".into(),
            ..creds()
        };
        assert!(matches!(
            missing.header("GET", &url, &HeaderMap::new(), b"", "", ""),
            Err(Error::Auth("EdgeGrid: clientSecret is required"))
        ));
        // The generated values: a v4 UUID nonce and Akamai's timestamp.
        let fresh = EdgeGrid {
            nonce: String::new(),
            timestamp: String::new(),
            ..creds()
        };
        let header = fresh
            .header(
                "GET",
                &url,
                &HeaderMap::new(),
                b"",
                "uuid",
                "20260101T00:00:00+0000",
            )
            .unwrap();
        assert!(header.contains("timestamp=20260101T00:00:00+0000;nonce=uuid;"));
        assert_eq!(timestamp().len(), 22);
        assert!(timestamp().ends_with("+0000"));
        assert_eq!(
            content_hash("POST", b"abcdef", 3),
            STANDARD.encode(Sha256::digest(b"abc"))
        );
        assert_eq!(content_hash("PUT", b"abcdef", 3), "");
        assert_eq!(
            EdgeGrid {
                max_body_size: "12x".into(),
                ..creds()
            }
            .max_body(),
            12
        );
        assert_eq!(EdgeGrid::default().max_body(), MAX_BODY_SIZE_DEFAULT);
    }
}
