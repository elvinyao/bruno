//! HTTP Digest authentication (RFC 2617 / RFC 7616), as Bruno's digest
//! interceptor answers a 401 challenge once.

use super::{hex, random_hex};
use md5::Md5;
use sha2::{Digest, Sha256};

/// One `WWW-Authenticate: Digest …` challenge.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Challenge {
    pub realm: String,
    pub nonce: String,
    pub qop: Option<String>,
    pub opaque: Option<String>,
    pub algorithm: Option<String>,
}

/// Read the parameters of a Digest challenge; `None` when the header is
/// not a Digest challenge or lacks the realm or nonce.
pub(crate) fn parse(header: &str) -> Option<Challenge> {
    let trimmed = header.trim_start();
    let scheme = trimmed.get(..6)?;
    if !scheme.eq_ignore_ascii_case("digest") {
        return None;
    }
    let mut rest = &trimmed[6..];
    let mut challenge = Challenge::default();
    let (mut realm, mut nonce) = (None, None);
    loop {
        rest = rest.trim_start_matches([' ', '\t', ',']);
        if rest.is_empty() {
            break;
        }
        let Some(eq) = rest.find('=') else { break };
        let key = rest[..eq].trim().to_ascii_lowercase();
        rest = rest[eq + 1..].trim_start();
        let value;
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut out = String::new();
            let mut chars = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => {
                        if let Some((_, next)) = chars.next() {
                            out.push(next);
                        }
                    }
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    other => out.push(other),
                }
            }
            value = out;
            rest = &quoted[end.min(quoted.len())..];
        } else {
            let end = rest.find(',').unwrap_or(rest.len());
            value = rest[..end].trim().to_owned();
            rest = &rest[end..];
        }
        match key.as_str() {
            "realm" => realm = Some(value),
            "nonce" => nonce = Some(value),
            "qop" => challenge.qop = Some(value),
            "opaque" => challenge.opaque = Some(value),
            "algorithm" => challenge.algorithm = Some(value),
            _ => {}
        }
    }
    challenge.realm = realm.filter(|r| !r.is_empty())?;
    challenge.nonce = nonce.filter(|n| !n.is_empty())?;
    Some(challenge)
}

fn hash(algorithm: &str, input: &str) -> String {
    if algorithm.starts_with("SHA-256") {
        hex(&Sha256::digest(input.as_bytes()))
    } else {
        hex(&Md5::digest(input.as_bytes()))
    }
}

fn quote(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The `Authorization` value answering `challenge` for `method` and `uri`
/// (path and query), with the client nonce `cnonce`. `None` for an
/// algorithm other than MD5, MD5-sess, SHA-256 or SHA-256-sess.
pub(crate) fn authorization(
    challenge: &Challenge,
    username: &str,
    password: &str,
    method: &str,
    uri: &str,
    cnonce: &str,
) -> Option<String> {
    let algorithm = match challenge.algorithm.as_deref().map(str::to_ascii_uppercase) {
        None => "MD5".to_owned(),
        Some(a) if matches!(a.as_str(), "MD5" | "MD5-SESS" | "SHA-256" | "SHA-256-SESS") => {
            a.replace("SESS", "sess")
        }
        Some(_) => return None,
    };
    let nc = "00000001";
    let mut ha1 = hash(
        &algorithm,
        &format!("{username}:{}:{password}", challenge.realm),
    );
    if algorithm.ends_with("-sess") {
        ha1 = hash(&algorithm, &format!("{ha1}:{}:{cnonce}", challenge.nonce));
    }
    let ha2 = hash(&algorithm, &format!("{method}:{uri}"));
    let qop_auth = challenge.qop.as_deref().is_some_and(|qop| {
        qop.split(',')
            .any(|q| q.trim().eq_ignore_ascii_case("auth"))
    });
    let response = if qop_auth {
        hash(
            &algorithm,
            &format!("{ha1}:{}:{nc}:{cnonce}:auth:{ha2}", challenge.nonce),
        )
    } else {
        hash(&algorithm, &format!("{ha1}:{}:{ha2}", challenge.nonce))
    };
    let mut fields = vec![
        format!("username=\"{}\"", quote(username)),
        format!("realm=\"{}\"", quote(&challenge.realm)),
        format!("nonce=\"{}\"", quote(&challenge.nonce)),
        format!("uri=\"{}\"", quote(uri)),
        format!("response=\"{response}\""),
    ];
    if qop_auth {
        // RFC 7616 §3.4: algorithm, qop and nc are unquoted tokens.
        fields.push("qop=auth".into());
        fields.push(format!("algorithm={algorithm}"));
        fields.push(format!("nc={nc}"));
        fields.push(format!("cnonce=\"{}\"", quote(cnonce)));
    } else if algorithm != "MD5" {
        fields.push(format!("algorithm={algorithm}"));
    }
    // JS adds opaque only when it is truthy.
    if let Some(opaque) = challenge.opaque.as_deref().filter(|o| !o.is_empty()) {
        fields.push(format!("opaque=\"{}\"", quote(opaque)));
    }
    Some(format!("Digest {}", fields.join(", ")))
}

/// A fresh client nonce: 24 random bytes in hex, as Bruno makes it.
pub(crate) fn cnonce() -> String {
    random_hex(24)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field<'a>(header: &'a str, name: &str) -> &'a str {
        let start = header.find(&format!("{name}=")).unwrap() + name.len() + 1;
        let rest = &header[start..];
        let rest = rest.strip_prefix('"').unwrap_or(rest);
        let end = rest.find(['"', ',']).unwrap_or(rest.len());
        &rest[..end]
    }

    #[test]
    fn rfc2617_example() {
        let challenge = parse(
            r#"Digest realm="testrealm@host.com", qop="auth,auth-int", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#,
        )
        .unwrap();
        assert_eq!(challenge.qop.as_deref(), Some("auth,auth-int"));
        let header = authorization(
            &challenge,
            "Mufasa",
            "Circle Of Life",
            "GET",
            "/dir/index.html",
            "0a4f113b",
        )
        .unwrap();
        assert_eq!(
            field(&header, "response"),
            "6629fae49393a05397450978507c4ef1"
        );
        assert!(header.starts_with("Digest username=\"Mufasa\", realm=\"testrealm@host.com\""));
        assert!(header.contains("qop=auth, algorithm=MD5, nc=00000001, cnonce=\"0a4f113b\""));
        assert!(header.ends_with("opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""));
    }

    #[test]
    fn rfc7616_examples() {
        let header = |algorithm: &str| {
            format!(
                r#"Digest realm="http-auth@example.org", qop="auth, auth-int", algorithm={algorithm}, nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v", opaque="FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS""#
            )
        };
        let cnonce = "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ";
        let sha = authorization(
            &parse(&header("SHA-256")).unwrap(),
            "Mufasa",
            "Circle of Life",
            "GET",
            "/dir/index.html",
            cnonce,
        )
        .unwrap();
        assert_eq!(
            field(&sha, "response"),
            "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1"
        );
        assert!(sha.contains("algorithm=SHA-256"));
        let md5 = authorization(
            &parse(&header("MD5")).unwrap(),
            "Mufasa",
            "Circle of Life",
            "GET",
            "/dir/index.html",
            cnonce,
        )
        .unwrap();
        assert_eq!(field(&md5, "response"), "8ca523f5e9506fed4657c9700eebdbec");
    }

    #[test]
    fn without_qop_and_unknown_algorithms() {
        let challenge = parse(r#"digest realm="r", nonce="n""#).unwrap();
        let header = authorization(&challenge, "u", "p", "POST", "/a?b=1", "c").unwrap();
        // RFC 2069 response: MD5(HA1:nonce:HA2), no qop fields.
        let ha1 = hash("MD5", "u:r:p");
        let ha2 = hash("MD5", "POST:/a?b=1");
        assert_eq!(
            field(&header, "response"),
            hash("MD5", &format!("{ha1}:n:{ha2}"))
        );
        assert!(!header.contains("qop") && !header.contains("algorithm"));
        let other = parse(r#"Digest realm="r", nonce="n", algorithm=SHA-512-256"#).unwrap();
        assert!(authorization(&other, "u", "p", "GET", "/", "c").is_none());
        assert!(parse(r#"Digest nonce="n""#).is_none());
        assert!(parse("Basic realm=\"r\"").is_none());
        assert_eq!(cnonce().len(), 48);
    }
}
