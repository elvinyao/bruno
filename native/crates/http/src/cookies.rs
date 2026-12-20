//! The session's cookie store, readable and editable for Bruno's Cookies
//! manager. It behaves as reqwest's own `Jar`, which keeps its store private.

use reqwest::header::HeaderValue;
use reqwest::Url;
use std::sync::RwLock;
use std::time::{Duration, SystemTime};

/// A stored cookie as the Cookies manager lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredCookie {
    /// The domain without a leading dot.
    pub domain: String,
    /// Sent only to `domain` itself, not its subdomains.
    pub host_only: bool,
    pub path: String,
    pub name: String,
    pub value: String,
    /// `None` for a session cookie.
    pub expires: Option<SystemTime>,
    pub secure: bool,
    pub http_only: bool,
    /// `Strict`, `Lax`, `None`, or empty when not set.
    pub same_site: String,
}

/// A cookie to add, or the new state of one to change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CookieInput {
    pub domain: String,
    pub path: String,
    pub name: String,
    pub value: String,
    /// `None` for a session cookie.
    pub expires: Option<SystemTime>,
    pub secure: bool,
    pub http_only: bool,
    /// Keep the cookie to `domain` itself (an existing host-only cookie).
    pub host_only: bool,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CookieError {
    #[error("Domain is required")]
    NoDomain,
    #[error("Key is required")]
    NoName,
    #[error("Invalid cookie: {0}")]
    Invalid(String),
}

#[derive(Default)]
pub(crate) struct Jar {
    store: RwLock<cookie_store::CookieStore>,
    /// Domains typed with non-ASCII letters, by the punycode the store keys
    /// them under: listed as typed, as tough-cookie keeps them.
    typed: RwLock<std::collections::HashMap<String, String>>,
}

fn parse_header(value: &HeaderValue) -> Option<cookie::Cookie<'static>> {
    let text = std::str::from_utf8(value.as_bytes()).ok()?;
    cookie::Cookie::parse(text)
        .ok()
        .map(cookie::Cookie::into_owned)
}

impl reqwest::cookie::CookieStore for Jar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let cookies: Vec<_> = headers.filter_map(parse_header).collect();
        self.write()
            .store_response_cookies(cookies.into_iter(), url);
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        // A pair that cannot go in a header is left out, not the whole header.
        let text = self
            .read()
            .get_request_values(url)
            .filter(|(name, value)| sendable(name) && sendable(value))
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        if text.is_empty() {
            return None;
        }
        HeaderValue::from_str(&text).ok()
    }
}

/// No control character or `;`, which would end or break the Cookie header.
fn sendable(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || c == ';')
}

fn unix(at: SystemTime) -> i64 {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

impl Jar {
    fn read(&self) -> std::sync::RwLockReadGuard<'_, cookie_store::CookieStore> {
        self.store
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, cookie_store::CookieStore> {
        self.store
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn typed(&self) -> std::sync::RwLockWriteGuard<'_, std::collections::HashMap<String, String>> {
        self.typed
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The store's key for a domain as listed.
    fn key(&self, domain: &str) -> String {
        self.typed()
            .iter()
            .find(|(_, typed)| typed.as_str() == domain)
            .map_or_else(|| domain.to_owned(), |(key, _)| key.clone())
    }

    /// Unexpired cookies, by domain, then path, then name.
    pub(crate) fn list(&self) -> Vec<StoredCookie> {
        let typed = self.typed().clone();
        let store = self.read();
        let mut out: Vec<StoredCookie> = store
            .iter_unexpired()
            .map(|cookie| {
                let expires = match &cookie.expires {
                    cookie_store::CookieExpiration::AtUtc(at) => {
                        let secs = at.unix_timestamp();
                        Some(if secs >= 0 {
                            SystemTime::UNIX_EPOCH + Duration::from_secs(secs as u64)
                        } else {
                            SystemTime::UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
                        })
                    }
                    cookie_store::CookieExpiration::SessionEnd => None,
                };
                let domain = String::from(&cookie.domain);
                StoredCookie {
                    domain: typed.get(&domain).cloned().unwrap_or(domain),
                    host_only: matches!(cookie.domain, cookie_store::CookieDomain::HostOnly(_)),
                    path: String::from(&*cookie.path),
                    name: cookie.name().to_owned(),
                    value: cookie.value().to_owned(),
                    expires,
                    secure: cookie.secure().unwrap_or(false),
                    http_only: cookie.http_only().unwrap_or(false),
                    same_site: cookie
                        .same_site()
                        .map(|s| s.to_string())
                        .unwrap_or_default(),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            (a.domain.as_str(), a.path.as_str(), a.name.as_str()).cmp(&(
                b.domain.as_str(),
                b.path.as_str(),
                b.name.as_str(),
            ))
        });
        out
    }

    /// Store `input`, replacing a cookie with the same domain, path and name.
    pub(crate) fn put(&self, input: &CookieInput) -> Result<(), CookieError> {
        let domain = input
            .domain
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if domain.is_empty() {
            return Err(CookieError::NoDomain);
        }
        if input.name.trim().is_empty() {
            return Err(CookieError::NoName);
        }
        if !sendable(&input.name) {
            return Err(CookieError::Invalid(
                "Key may not contain control characters or ';'".into(),
            ));
        }
        if !sendable(&input.value) {
            return Err(CookieError::Invalid(
                "Value may not contain control characters or ';'".into(),
            ));
        }
        let path = if input.path.trim().is_empty() {
            "/".to_owned()
        } else {
            input.path.trim().to_owned()
        };
        let scheme = if input.secure { "https" } else { "http" };
        let url = Url::parse(&format!(
            "{scheme}://{domain}{}",
            if path.starts_with('/') {
                path.clone()
            } else {
                format!("/{path}")
            }
        ))
        .map_err(|e| CookieError::Invalid(e.to_string()))?;
        let mut raw = cookie::Cookie::new(input.name.clone(), input.value.clone());
        raw.set_path(path.clone());
        let ip = domain.parse::<std::net::IpAddr>().is_ok() || domain.starts_with('[');
        if !input.host_only && !ip {
            raw.set_domain(domain.clone());
        }
        if let Some(at) = input.expires {
            let left = unix(at) - unix(SystemTime::now());
            raw.set_max_age(cookie::time::Duration::seconds(left.max(0)));
        }
        if input.secure {
            raw.set_secure(true);
        }
        if input.http_only {
            raw.set_http_only(true);
        }
        let key = url.host_str().unwrap_or_default().to_owned();
        let mut store = self.write();
        // An edit keeps what the form has no field for, as Bruno's
        // modifyCookieForDomain spreads the old cookie into the new one.
        if let Some(same_site) = store
            .get(&key, &path, &input.name)
            .and_then(|old| old.same_site())
        {
            raw.set_same_site(same_site);
        }
        store
            .insert_raw(&raw, &url)
            .map_err(|e| CookieError::Invalid(e.to_string()))?;
        drop(store);
        if key != domain {
            self.typed().insert(key, domain);
        }
        Ok(())
    }

    pub(crate) fn remove(&self, domain: &str, path: &str, name: &str) -> bool {
        let key = self.key(domain);
        self.write().remove(&key, path, name).is_some()
    }

    /// Remove every cookie of `domain`; returns how many there were.
    pub(crate) fn clear_domain(&self, domain: &str) -> usize {
        let keys: Vec<(String, String)> = self
            .list()
            .into_iter()
            .filter(|c| c.domain == domain)
            .map(|c| (c.path, c.name))
            .collect();
        let key = self.key(domain);
        let mut store = self.write();
        keys.iter()
            .filter(|(path, name)| store.remove(&key, path, name).is_some())
            .count()
    }

    pub(crate) fn clear(&self) {
        self.write().clear();
        self.typed().clear();
    }
}

/// What a `Set-Cookie` string sets; absent attributes are `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedCookie {
    pub name: String,
    pub value: String,
    pub domain: Option<String>,
    pub path: Option<String>,
    pub expires: Option<SystemTime>,
    pub secure: bool,
    pub http_only: bool,
}

/// Parse a `Set-Cookie` string as the Cookies manager's "Edit Raw" box
/// reads it; `None` when it is no cookie.
pub fn parse_set_cookie(text: &str) -> Option<ParsedCookie> {
    let cookie = cookie::Cookie::parse(text.trim()).ok()?;
    let expires = match (cookie.max_age(), cookie.expires_datetime()) {
        // Past year 9999 an expiry is held there, as the store holds it.
        (Some(age), _) => {
            let secs = age.whole_seconds();
            Some(if secs >= 0 {
                crate::clock::after(SystemTime::now(), secs.unsigned_abs())
            } else {
                SystemTime::UNIX_EPOCH
            })
        }
        (None, Some(at)) => {
            let secs = at.unix_timestamp();
            Some(if secs >= 0 {
                crate::clock::after(SystemTime::UNIX_EPOCH, secs.unsigned_abs())
            } else {
                SystemTime::UNIX_EPOCH
            })
        }
        (None, None) => None,
    };
    Some(ParsedCookie {
        name: cookie.name().to_owned(),
        value: cookie.value().to_owned(),
        domain: cookie.domain().map(str::to_owned),
        path: cookie.path().map(str::to_owned),
        expires,
        secure: cookie.secure().unwrap_or(false),
        http_only: cookie.http_only().unwrap_or(false),
    })
}

/// A cookie as a `Set-Cookie` string, in tough-cookie's attribute order
/// with the Domain always written (Bruno's `createCookieString`).
pub fn set_cookie_string(input: &CookieInput) -> String {
    let mut text = format!("{}={}", input.name, input.value);
    if let Some(at) = input.expires {
        text.push_str(&format!("; Expires={}", crate::clock::utc_string(at)));
    }
    if !input.domain.is_empty() {
        text.push_str(&format!("; Domain={}", input.domain));
    }
    if !input.path.is_empty() {
        text.push_str(&format!("; Path={}", input.path));
    }
    if input.secure {
        text.push_str("; Secure");
    }
    if input.http_only {
        text.push_str("; HttpOnly");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::cookie::CookieStore;

    fn input(domain: &str, name: &str, value: &str) -> CookieInput {
        CookieInput {
            domain: domain.into(),
            path: "/".into(),
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }

    #[test]
    fn added_cookies_list_by_domain_and_go_out_with_requests() {
        let jar = Jar::default();
        jar.put(&input("example.com", "b", "2")).unwrap();
        jar.put(&input("example.com", "a", "1")).unwrap();
        jar.put(&input("api.test", "sid", "x")).unwrap();
        let names: Vec<_> = jar
            .list()
            .into_iter()
            .map(|c| format!("{}:{}={}", c.domain, c.name, c.value))
            .collect();
        assert_eq!(
            names,
            ["api.test:sid=x", "example.com:a=1", "example.com:b=2"]
        );
        let url = Url::parse("https://www.example.com/x").unwrap();
        let header = jar.cookies(&url).unwrap();
        let mut sent: Vec<&str> = header.to_str().unwrap().split("; ").collect();
        sent.sort_unstable();
        assert_eq!(sent, ["a=1", "b=2"]);
    }

    #[test]
    fn edit_replaces_and_remove_and_clear_domain_delete() {
        let jar = Jar::default();
        jar.put(&input("example.com", "a", "1")).unwrap();
        jar.put(&input("example.com", "a", "changed")).unwrap();
        jar.put(&input("example.com", "b", "2")).unwrap();
        jar.put(&input("other.org", "c", "3")).unwrap();
        assert_eq!(jar.list().len(), 3);
        assert_eq!(jar.list()[0].value, "changed");
        assert!(jar.remove("example.com", "/", "b"));
        assert!(!jar.remove("example.com", "/", "b"));
        assert_eq!(jar.clear_domain("example.com"), 1);
        assert_eq!(jar.list().len(), 1);
        jar.clear();
        assert!(jar.list().is_empty());
    }

    #[test]
    fn attributes_survive_and_expired_cookies_are_hidden() {
        let jar = Jar::default();
        let later = SystemTime::now() + Duration::from_secs(3600);
        jar.put(&CookieInput {
            secure: true,
            http_only: true,
            expires: Some(later),
            path: "/api".into(),
            ..input("example.com", "sid", "v")
        })
        .unwrap();
        let cookie = &jar.list()[0];
        assert!(cookie.secure && cookie.http_only && !cookie.host_only);
        assert_eq!(cookie.path, "/api");
        let expires = cookie.expires.unwrap();
        let diff = expires
            .duration_since(later)
            .unwrap_or_else(|e| e.duration())
            .as_secs();
        assert!(diff <= 2, "{diff}");
        // Secure cookies go only over https.
        assert!(jar
            .cookies(&Url::parse("http://example.com/api").unwrap())
            .is_none());
        jar.put(&CookieInput {
            expires: Some(SystemTime::UNIX_EPOCH),
            ..input("example.com", "old", "v")
        })
        .ok();
        assert_eq!(jar.list().len(), 1);
        // A response cookie is host-only and listed as such.
        let header = HeaderValue::from_static("hid=1; Path=/");
        jar.set_cookies(
            &mut std::iter::once(&header),
            &Url::parse("http://local.test/").unwrap(),
        );
        assert!(jar.list().iter().any(|c| c.name == "hid" && c.host_only));
    }

    #[test]
    fn required_fields_are_checked() {
        let jar = Jar::default();
        assert_eq!(jar.put(&input("", "a", "1")), Err(CookieError::NoDomain));
        assert_eq!(jar.put(&input("x.com", " ", "1")), Err(CookieError::NoName));
        assert!(jar.put(&input("127.0.0.1", "ip", "1")).is_ok());
        assert!(jar.list()[0].host_only);
    }

    #[test]
    fn set_cookie_strings_round_trip() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_792_655_280);
        let text = set_cookie_string(&CookieInput {
            expires: Some(at),
            secure: true,
            http_only: true,
            ..input("example.com", "sid", "abc")
        });
        assert_eq!(
            text,
            "sid=abc; Expires=Thu, 22 Oct 2026 07:48:00 GMT; Domain=example.com; Path=/; Secure; HttpOnly"
        );
        let parsed = parse_set_cookie(&text).unwrap();
        assert_eq!(parsed.name, "sid");
        assert_eq!(parsed.domain.as_deref(), Some("example.com"));
        assert_eq!(parsed.path.as_deref(), Some("/"));
        assert_eq!(parsed.expires, Some(at));
        assert!(parsed.secure && parsed.http_only);
        assert!(parse_set_cookie("no pair here").is_none());
        assert!(parse_set_cookie("").is_none());
        let bare = parse_set_cookie("k=v").unwrap();
        assert_eq!((bare.domain, bare.path, bare.expires), (None, None, None));
    }

    #[test]
    fn a_huge_max_age_is_held_at_year_9999_not_a_panic() {
        let last = SystemTime::UNIX_EPOCH + Duration::from_secs(crate::clock::LAST_SECOND);
        for text in [
            "a=b; Max-Age=9223372036854775807",
            "a=b; Max-Age=99999999999999999999",
            "a=b; Max-Age=253402300799",
        ] {
            let parsed = parse_set_cookie(text).unwrap();
            if let Some(at) = parsed.expires {
                assert!(at <= last, "{text}");
            }
        }
        let parsed = parse_set_cookie("a=b; Max-Age=9223372036854775807").unwrap();
        assert_eq!(parsed.expires, Some(last));
    }

    #[test]
    fn control_characters_and_semicolons_are_refused() {
        let jar = Jar::default();
        for (name, value) in [
            ("a;b", "1"),
            ("a", "1;2"),
            ("a\nb", "1"),
            ("a", "x\u{7f}"),
            ("a", "\t"),
        ] {
            assert!(
                matches!(
                    jar.put(&input("example.com", name, value)),
                    Err(CookieError::Invalid(_))
                ),
                "{name:?}={value:?}"
            );
        }
        assert!(jar.list().is_empty());
        // A stored pair that cannot be sent leaves the others in the header.
        jar.put(&input("example.com", "ok", "1")).unwrap();
        let mut raw = cookie::Cookie::new("bad", "x\u{1}y");
        raw.set_path("/");
        let url = Url::parse("http://example.com/").unwrap();
        jar.write().insert_raw(&raw, &url).unwrap();
        let header = jar.cookies(&url).unwrap();
        assert_eq!(header.to_str().unwrap(), "ok=1");
    }

    #[test]
    fn idn_domains_list_as_typed_and_delete_by_that_name() {
        let jar = Jar::default();
        jar.put(&input("例え.テスト", "a", "1")).unwrap();
        jar.put(&input("例え.テスト", "b", "2")).unwrap();
        assert_eq!(jar.list()[0].domain, "例え.テスト");
        assert!(jar.remove("例え.テスト", "/", "a"));
        assert_eq!(jar.clear_domain("例え.テスト"), 1);
        assert!(jar.list().is_empty());
    }
}
