//! Authentication that is computed per request hop or answers a server
//! challenge: AWS Sig v4, Akamai EdgeGrid and OAuth 1.0 sign each hop;
//! Digest and NTLM retry a hop after its 401.

mod awsv4;
mod digest;
mod edgegrid;
mod md4;
mod ntlm;
mod wsse;

#[cfg(test)]
mod b8_qa_tests;
#[cfg(test)]
mod b8_review_tests;

pub use awsv4::AwsV4;
pub use edgegrid::EdgeGrid;
pub use wsse::wsse_header;

use crate::Error;
use base64::{engine::general_purpose::STANDARD, Engine};
use hmac::{Mac, SimpleHmac};
use reqwest::header::{HeaderValue, AUTHORIZATION, WWW_AUTHENTICATE};
use sha2::Sha256;

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    hex(&buf)
}

pub(crate) fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = SimpleHmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// Base64 of HMAC-SHA256 over `data` with `key`.
pub(crate) fn base64_hmac_sha256(data: &[u8], key: &[u8]) -> String {
    STANDARD.encode(hmac_sha256(key, data))
}

/// Bruno's `isStrPresent`: not blank and not the text `undefined`.
pub(crate) fn present(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && t != "undefined"
}

/// Signs every hop of a request, after its last change.
#[derive(Clone)]
pub(crate) enum Signer {
    OAuth1(crate::OAuth1),
    AwsV4(AwsV4),
    EdgeGrid(EdgeGrid),
}

impl Signer {
    pub(crate) async fn signed_copy(
        &self,
        template: &mut reqwest::Request,
    ) -> Result<reqwest::Request, Error> {
        match self {
            Signer::OAuth1(config) => config.signed_copy(template).await,
            Signer::AwsV4(config) => {
                let mut req = template.try_clone().ok_or(Error::CannotReplay)?;
                config.sign(&mut req, &awsv4::amz_date())?;
                Ok(req)
            }
            Signer::EdgeGrid(config) => {
                let mut req = template.try_clone().ok_or(Error::CannotReplay)?;
                config.sign(&mut req)?;
                Ok(req)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// No message sent on this connection yet.
    Start,
    /// Type 1 sent; waiting for the server's Type 2.
    Negotiated,
    /// Type 3 sent; a same-origin redirect may negotiate again.
    Done,
    /// A cross-origin redirect that does not forward Authorization: no
    /// negotiation for the rest of this request (decision D9).
    Off,
}

/// Answers an authentication challenge by retrying the hop.
pub(crate) enum Challenge {
    Digest {
        username: String,
        password: String,
        /// The request carries this challenge's answer.
        answered: bool,
        /// A cross-origin redirect that does not forward Authorization:
        /// no answer for the rest of this request (decision D9).
        off: bool,
    },
    Ntlm {
        username: String,
        password: String,
        domain: String,
        workstation: String,
        step: Step,
    },
}

fn challenges(response: &reqwest::Response) -> impl Iterator<Item = String> + '_ {
    response
        .headers()
        .get_all(WWW_AUTHENTICATE)
        .iter()
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
}

fn sensitive(text: &str) -> Result<HeaderValue, Error> {
    let mut value = latin1_header(text)?;
    value.set_sensitive(true);
    Ok(value)
}

/// A header value written as Node writes a string: one byte per
/// character up to U+00FF. Node refuses any other character ("Invalid
/// character in header content"), and so does this.
pub(crate) fn latin1_header(text: &str) -> Result<HeaderValue, Error> {
    let bytes = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).map_err(|_| Error::InvalidHeader))
        .collect::<Result<Vec<u8>, Error>>()?;
    HeaderValue::from_bytes(&bytes).map_err(|_| Error::InvalidHeader)
}

/// Bruno's `isNtlmAuthHeader`: the `NTLM` scheme, alone or before
/// whitespace, in any case.
pub(crate) fn is_ntlm_header(value: &HeaderValue) -> bool {
    let v = String::from_utf8_lossy(value.as_bytes());
    let v = v.trim();
    v.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("ntlm"))
        && v[4..].chars().next().is_none_or(char::is_whitespace)
}

/// The path and query a Digest answer signs: WHATWG `pathname` and
/// `search`, where a bare `?` has no search.
pub(crate) fn path_and_query(url: &reqwest::Url) -> String {
    match url.query().filter(|q| !q.is_empty()) {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    }
}

impl Challenge {
    pub(crate) fn digest(username: String, password: String) -> Option<Self> {
        (present(&username) && present(&password)).then_some(Self::Digest {
            username,
            password,
            answered: false,
            off: false,
        })
    }

    pub(crate) fn ntlm(username: String, password: String, domain: String) -> Self {
        Self::Ntlm {
            username,
            password,
            domain,
            workstation: ntlm::workstation(),
            step: Step::Start,
        }
    }

    /// NTLM authenticates a connection, so it needs one HTTP/1.1
    /// connection kept alive through the handshake.
    pub(crate) fn pins_connection(&self) -> bool {
        matches!(self, Self::Ntlm { .. })
    }

    /// The `Authorization` value to resend `request` with after `response`,
    /// or `None` to keep the response.
    pub(crate) fn answer(
        &mut self,
        response: &reqwest::Response,
        request: &reqwest::Request,
    ) -> Result<Option<HeaderValue>, Error> {
        if response.status() != reqwest::StatusCode::UNAUTHORIZED {
            return Ok(None);
        }
        match self {
            Self::Digest {
                username,
                password,
                answered,
                off,
            } => {
                // Like Bruno: once, and never over an Authorization header
                // the request already carries.
                if *answered || *off || request.headers().contains_key(AUTHORIZATION) {
                    return Ok(None);
                }
                let Some(challenge) = challenges(response).find_map(|v| digest::parse(&v)) else {
                    return Ok(None);
                };
                let uri = path_and_query(request.url());
                let Some(header) = digest::authorization(
                    &challenge,
                    username,
                    password,
                    request.method().as_str(),
                    &uri,
                    &digest::cnonce(),
                ) else {
                    return Ok(None);
                };
                *answered = true;
                sensitive(&header).map(Some)
            }
            Self::Ntlm {
                username,
                password,
                domain,
                workstation,
                step,
            } => match step {
                Step::Start => {
                    if !challenges(response).any(|v| v.contains("NTLM")) {
                        return Ok(None);
                    }
                    *step = Step::Negotiated;
                    sensitive(&ntlm::type1(workstation, domain)).map(Some)
                }
                Step::Negotiated => {
                    *step = Step::Done;
                    let Some(type2) = challenges(response).find_map(|value| {
                        value
                            .split(',')
                            .find_map(|part| ntlm::decode_type2(part.trim()))
                    }) else {
                        return Ok(None);
                    };
                    let creds = ntlm::Credentials {
                        username,
                        password,
                        domain,
                        workstation,
                    };
                    sensitive(&ntlm::type3(&type2, &creds)).map(Some)
                }
                Step::Done | Step::Off => Ok(None),
            },
        }
    }

    /// After a redirect to the new `request`. A finished NTLM message says
    /// nothing on the new connection, so drop it; negotiate again only on
    /// the same origin or where Authorization is forwarded. A Digest
    /// answer was for the old URI, so on the same origin drop it and
    /// answer the new URL's challenge. Across origins without forwarding
    /// neither answers again for this request (decision D9).
    pub(crate) fn redirected(
        &mut self,
        request: &mut reqwest::Request,
        same_origin: bool,
        forward_authorization: bool,
    ) {
        let again = same_origin || forward_authorization;
        match self {
            Self::Ntlm { step, .. } => {
                if request
                    .headers()
                    .get(AUTHORIZATION)
                    .is_some_and(is_ntlm_header)
                {
                    request.headers_mut().remove(AUTHORIZATION);
                }
                if !again {
                    *step = Step::Off;
                } else if *step != Step::Off {
                    *step = Step::Start;
                }
            }
            Self::Digest { answered, off, .. } => {
                if !again {
                    *off = true;
                } else if same_origin && *answered {
                    request.headers_mut().remove(AUTHORIZATION);
                    *answered = false;
                }
                // Forwarded across origins, the answer goes along as JS
                // sends it, and is not made again.
            }
        }
    }

    /// Whether `value`, sent for this challenge, is an NTLM message that
    /// the network log shows as `NTLM <redacted>`.
    pub(crate) fn redacts(&self, value: &HeaderValue) -> bool {
        matches!(self, Self::Ntlm { .. }) && is_ntlm_header(value)
    }
}
