//! AWS Signature Version 4 as Bruno signs requests with the aws4 library:
//! the Authorization header over every request header but a few, with
//! X-Amz-Date (and X-Amz-Security-Token) added first.

use super::{hex, hmac_sha256};
use crate::{interpolate, Error};
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, HOST};
use reqwest::Request;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Bruno's AWS Sig v4 fields. Values may hold `{{variables}}`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AwsV4 {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: String,
    pub service: String,
    pub region: String,
    pub profile_name: String,
}

const IGNORED: &[&str] = &[
    "authorization",
    "connection",
    "x-amzn-trace-id",
    "user-agent",
    "expect",
    "presigned-expires",
    "range",
];

impl AwsV4 {
    pub(crate) fn values(&self) -> [&str; 6] {
        [
            &self.access_key_id,
            &self.secret_access_key,
            &self.session_token,
            &self.service,
            &self.region,
            &self.profile_name,
        ]
    }

    pub(crate) fn resolve(&self, vars: &BTreeMap<String, String>) -> Self {
        Self {
            access_key_id: interpolate(&self.access_key_id, vars),
            secret_access_key: interpolate(&self.secret_access_key, vars),
            session_token: interpolate(&self.session_token, vars),
            service: interpolate(&self.service, vars),
            region: interpolate(&self.region, vars),
            profile_name: interpolate(&self.profile_name, vars),
        }
    }

    /// With a profile name, take the keys from the shared AWS credentials
    /// and config files, as Bruno's `fromIni` does; keep the typed keys
    /// when the profile cannot be read.
    pub(crate) fn with_profile(mut self) -> Self {
        let profile = self.profile_name.trim();
        if profile.is_empty() || profile == "undefined" {
            return self;
        }
        if let Some(found) = profile_credentials(profile) {
            self.access_key_id = found.0;
            self.secret_access_key = found.1;
            self.session_token = found.2;
        }
        self
    }

    /// Whether Bruno signs at all: both keys present.
    pub(crate) fn usable(&self) -> bool {
        let present = |s: &str| !s.is_empty() && s != "undefined";
        present(&self.access_key_id) && present(&self.secret_access_key)
    }

    /// Sign `req` at `datetime` (`YYYYMMDDTHHMMSSZ`) unless it already
    /// carries an X-Amz-Date.
    pub(crate) fn sign(&self, req: &mut Request, now: &str) -> Result<(), Error> {
        let body = req
            .body()
            .map(|b| b.as_bytes().ok_or(Error::CannotReplay))
            .transpose()?
            .unwrap_or_default()
            .to_vec();
        let (service, region) = self.scope_for(req.url().host_str().unwrap_or_default());
        let headers = req.headers_mut();
        let value = |text: &str| HeaderValue::from_str(text).map_err(|_| Error::InvalidHeader);
        if !body.is_empty() {
            if !headers.contains_key(CONTENT_TYPE) {
                headers.insert(
                    CONTENT_TYPE,
                    HeaderValue::from_static("application/x-www-form-urlencoded; charset=utf-8"),
                );
            }
            if !headers.contains_key(CONTENT_LENGTH) {
                headers.insert(CONTENT_LENGTH, body.len().into());
            }
        }
        if !self.session_token.is_empty() && !headers.contains_key("x-amz-security-token") {
            let mut token = value(&self.session_token)?;
            token.set_sensitive(true);
            headers.insert("x-amz-security-token", token);
        }
        if service == "s3" && !headers.contains_key("x-amz-content-sha256") {
            headers.insert("x-amz-content-sha256", value(&hex(&Sha256::digest(&body)))?);
        }
        let datetime = match headers.get("x-amz-date").and_then(|v| v.to_str().ok()) {
            Some(existing) => existing.to_owned(),
            None => {
                headers.insert("x-amz-date", value(now)?);
                now.to_owned()
            }
        };
        headers.remove(AUTHORIZATION);
        let host = match req.headers().get(HOST).and_then(|v| v.to_str().ok()) {
            Some(host) => host.to_owned(),
            None => {
                let url = req.url();
                match url.port() {
                    Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
                    None => url.host_str().unwrap_or_default().to_owned(),
                }
            }
        };
        let mut canonical_headers: BTreeMap<String, Vec<String>> = BTreeMap::new();
        canonical_headers.insert("host".into(), vec![trim_all(&host)]);
        for (name, value) in req.headers() {
            let name = name.as_str();
            if IGNORED.contains(&name) || name == "host" {
                continue;
            }
            canonical_headers
                .entry(name.to_owned())
                .or_default()
                .push(trim_all(&String::from_utf8_lossy(value.as_bytes())));
        }
        let signed = canonical_headers
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(";");
        let header_lines: String = canonical_headers
            .iter()
            .map(|(name, values)| format!("{name}:{}\n", values.join(",")))
            .collect();
        let payload = match req
            .headers()
            .get("x-amz-content-sha256")
            .and_then(|v| v.to_str().ok())
        {
            Some(hash) => hash.to_owned(),
            None => hex(&Sha256::digest(&body)),
        };
        let canonical = [
            req.method().as_str().to_owned(),
            canonical_path(req.url().path(), service == "s3"),
            canonical_query(req.url().query().unwrap_or_default(), service == "s3"),
            header_lines,
            signed.clone(),
            payload,
        ]
        .join("\n");
        let date = datetime.get(..8).unwrap_or(&datetime);
        let scope = format!("{date}/{region}/{service}/aws4_request");
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{datetime}\n{scope}\n{}",
            hex(&Sha256::digest(canonical.as_bytes()))
        );
        let mut key = hmac_sha256(
            format!("AWS4{}", self.secret_access_key).as_bytes(),
            date.as_bytes(),
        );
        for part in [region.as_str(), service.as_str(), "aws4_request"] {
            key = hmac_sha256(&key, part.as_bytes());
        }
        let signature = hex(&hmac_sha256(&key, string_to_sign.as_bytes()));
        let mut header = value(&format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}",
            self.access_key_id
        ))?;
        header.set_sensitive(true);
        req.headers_mut().insert(AUTHORIZATION, header);
        Ok(())
    }

    /// The service and region, from the fields or else from an AWS host
    /// name, as aws4 does.
    fn scope_for(&self, host: &str) -> (String, String) {
        let parts = if !self.service.is_empty() && !self.region.is_empty() {
            [self.service.clone(), self.region.clone()]
        } else {
            match_host(host)
        };
        let mut service = if self.service.is_empty() {
            parts[0].clone()
        } else {
            self.service.clone()
        };
        if service == "email" {
            service = "ses".into();
        }
        let region = if !self.region.is_empty() {
            self.region.clone()
        } else if !parts[1].is_empty() {
            parts[1].clone()
        } else {
            "us-east-1".into()
        };
        (service, region)
    }
}

/// aws4's matchHost: `[service, region]` from `*.amazonaws.com` names.
fn match_host(host: &str) -> [String; 2] {
    let host = host.strip_suffix(".cn").unwrap_or(host);
    let Some(prefix) = host.strip_suffix(".amazonaws.com") else {
        return [String::new(), String::new()];
    };
    let labels: Vec<&str> = prefix.split('.').collect();
    let mut parts = match labels.as_slice() {
        [.., service, region] if labels.len() >= 2 => [service.to_string(), region.to_string()],
        [service] => [service.to_string(), String::new()],
        _ => [String::new(), String::new()],
    };
    if parts[1] == "es" || parts[1] == "aoss" {
        parts.swap(0, 1);
    }
    if parts[1] == "s3" {
        parts = ["s3".into(), "us-east-1".into()];
    } else {
        for i in 0..2 {
            if let Some(region) = parts[i].strip_prefix("s3-") {
                parts = ["s3".into(), region.to_owned()];
                break;
            }
        }
    }
    parts
}

fn trim_all(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// encodeURIComponent, then `!'()*` too.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `decodeURIComponent` after turning `+` into a space; text that does not
/// decode stays as written.
fn decode(text: &str, plus: bool) -> String {
    let text = if plus {
        text.replace('+', " ")
    } else {
        text.to_owned()
    };
    percent_encoding::percent_decode_str(&text)
        .decode_utf8()
        .map(|s| s.into_owned())
        .unwrap_or(text)
}

fn canonical_path(path: &str, s3: bool) -> String {
    if path == "/" {
        return path.into();
    }
    let path = if s3 {
        path.to_owned()
    } else {
        let mut collapsed = String::with_capacity(path.len());
        for c in path.chars() {
            if !(c == '/' && collapsed.ends_with('/')) {
                collapsed.push(c);
            }
        }
        collapsed
    };
    let mut pieces: Vec<String> = Vec::new();
    for piece in path.split('/') {
        if !s3 && piece == ".." {
            pieces.pop();
        } else if s3 || piece != "." {
            let piece = if s3 {
                decode(piece, true)
            } else {
                piece.to_owned()
            };
            pieces.push(encode(&piece));
        }
    }
    let mut out = pieces.join("/");
    if !out.starts_with('/') {
        out.insert(0, '/');
    }
    if s3 {
        out = out.replace("%2F", "/");
    }
    out
}

/// Node's `querystring.unescape`: `+` as a space, then percent escapes
/// as bytes, read as UTF-8 with U+FFFD for what does not decode.
fn decode_query(text: &str) -> String {
    let text = text.replace('+', " ");
    String::from_utf8_lossy(&percent_encoding::percent_decode_str(&text).collect::<Vec<u8>>())
        .into_owned()
}

fn canonical_query(query: &str, s3: bool) -> String {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode_query(key);
        if key.is_empty() {
            continue;
        }
        map.entry(encode(&key))
            .or_default()
            .push(encode(&decode_query(value)));
    }
    let mut pieces = Vec::new();
    for (key, mut values) in map {
        if s3 {
            values.truncate(1);
        }
        values.sort();
        for value in values {
            pieces.push(format!("{key}={value}"));
        }
    }
    pieces.join("&")
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// The keys of `profile` in the shared credentials file, then the config
/// file. Only static keys are read.
fn profile_credentials(profile: &str) -> Option<(String, String, String)> {
    let credentials = std::env::var_os("AWS_SHARED_CREDENTIALS_FILE")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".aws").join("credentials")));
    let config = std::env::var_os("AWS_CONFIG_FILE")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".aws").join("config")));
    let config_section = if profile == "default" {
        "default".to_owned()
    } else {
        format!("profile {profile}")
    };
    for (path, section) in [(credentials, profile.to_owned()), (config, config_section)] {
        let Some(text) = path.and_then(|p| std::fs::read_to_string(p).ok()) else {
            continue;
        };
        let keys = ini_section(&text, &section);
        let get = |k: &str| keys.get(k).cloned().unwrap_or_default();
        let id = get("aws_access_key_id");
        let secret = get("aws_secret_access_key");
        if !id.is_empty() && !secret.is_empty() {
            return Some((id, secret, get("aws_session_token")));
        }
    }
    None
}

pub(crate) fn ini_section(text: &str, wanted: &str) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.split_whitespace().collect::<Vec<_>>().join(" ") == wanted;
            continue;
        }
        if inside {
            if let Some((key, value)) = line.split_once('=') {
                keys.insert(key.trim().to_ascii_lowercase(), value.trim().to_owned());
            }
        }
    }
    keys
}

/// `YYYYMMDDTHHMMSSZ` for now.
pub(crate) fn amz_date() -> String {
    let iso = crate::trace::iso8601(std::time::SystemTime::now());
    format!(
        "{}{}{}T{}{}{}Z",
        &iso[0..4],
        &iso[5..7],
        &iso[8..10],
        &iso[11..13],
        &iso[14..16],
        &iso[17..19]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suite() -> AwsV4 {
        AwsV4 {
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
            service: "service".into(),
            region: "us-east-1".into(),
            ..AwsV4::default()
        }
    }

    fn get(url: &str) -> Request {
        reqwest::Client::new().get(url).build().unwrap()
    }

    fn authorization(req: &Request) -> &str {
        req.headers()[AUTHORIZATION].to_str().unwrap()
    }

    /// aws-sig-v4-test-suite `get-vanilla`.
    #[test]
    fn get_vanilla() {
        let mut req = get("https://example.amazonaws.com/");
        suite().sign(&mut req, "20150830T123600Z").unwrap();
        assert_eq!(
            authorization(&req),
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, SignedHeaders=host;x-amz-date, Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
        );
        assert_eq!(req.headers()["x-amz-date"], "20150830T123600Z");
    }

    /// aws-sig-v4-test-suite `get-vanilla-query-order-key-case`.
    #[test]
    fn get_query_order() {
        let mut req = get("https://example.amazonaws.com/?Param2=value2&Param1=value1");
        suite().sign(&mut req, "20150830T123600Z").unwrap();
        assert!(authorization(&req).ends_with(
            "Signature=b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500"
        ));
    }

    /// The IAM ListUsers example of the AWS signing documentation.
    #[test]
    fn iam_list_users() {
        let mut req = reqwest::Client::new()
            .get("https://iam.amazonaws.com/?Action=ListUsers&Version=2010-05-08")
            .header(
                CONTENT_TYPE,
                "application/x-www-form-urlencoded; charset=utf-8",
            )
            .build()
            .unwrap();
        let config = AwsV4 {
            service: "iam".into(),
            ..suite()
        };
        config.sign(&mut req, "20150830T123600Z").unwrap();
        assert_eq!(
            authorization(&req),
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/iam/aws4_request, SignedHeaders=content-type;host;x-amz-date, Signature=5d672d79c15b13162d9279b0855cfba6789a8edb4c82c400e06b5924a6f2b5d7"
        );
    }

    #[test]
    fn session_token_body_and_host_scope() {
        let mut req = reqwest::Client::new()
            .post("https://sqs.eu-west-2.amazonaws.com:8443/a//b/./c/../d%20e?x=1&x=0&y")
            .header("user-agent", "bruno")
            .body("hello")
            .build()
            .unwrap();
        let config = AwsV4 {
            session_token: "TOKEN".into(),
            service: String::new(),
            region: String::new(),
            ..suite()
        };
        config.sign(&mut req, "20150830T123600Z").unwrap();
        let auth = authorization(&req);
        assert!(
            auth.contains("/20150830/eu-west-2/sqs/aws4_request"),
            "{auth}"
        );
        assert!(auth.contains(
            "SignedHeaders=content-length;content-type;host;x-amz-date;x-amz-security-token"
        ));
        assert_eq!(req.headers()["x-amz-security-token"], "TOKEN");
        assert_eq!(req.headers()[CONTENT_LENGTH], "5");
        assert_eq!(canonical_path("/a//b/./c/../d%20e", false), "/a/b/d%2520e");
        assert_eq!(canonical_path("/a%2Fb/c+d", true), "/a/b/c%20d");
        assert_eq!(canonical_query("x=1&x=0&y&=z", false), "x=0&x=1&y=");
        assert_eq!(canonical_query("b=2&a=%41+c!", true), "a=A%20c%21&b=2");
        assert_eq!(
            match_host("s3-eu-west-1.amazonaws.com"),
            ["s3", "eu-west-1"]
        );
        assert_eq!(match_host("bucket.s3.amazonaws.com"), ["s3", "us-east-1"]);
        assert_eq!(
            match_host("search-x.us-east-1.es.amazonaws.com"),
            ["es", "us-east-1"]
        );
        assert_eq!(match_host("example.org"), ["", ""]);
    }

    #[test]
    fn s3_hashes_the_payload_header() {
        let mut req = get("https://bucket.s3.amazonaws.com/key");
        let config = AwsV4 {
            service: "s3".into(),
            ..suite()
        };
        config.sign(&mut req, "20150830T123600Z").unwrap();
        assert_eq!(
            req.headers()["x-amz-content-sha256"],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert!(authorization(&req).contains("host;x-amz-content-sha256;x-amz-date"));
    }

    #[test]
    fn profiles_from_shared_files() {
        let text = "[default]\naws_access_key_id = A\n\n[ work ]\naws_access_key_id=B\naws_secret_access_key = S\n# c\naws_session_token=T\n";
        assert_eq!(ini_section(text, "work")["aws_secret_access_key"], "S");
        assert_eq!(ini_section(text, "default")["aws_access_key_id"], "A");
        assert!(ini_section(text, "none").is_empty());
        assert_eq!(amz_date().len(), 16);
    }
}
