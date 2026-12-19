//! WSSE UsernameToken, as Bruno builds the `X-WSSE` header.

use super::hex;
use base64::{engine::general_purpose::STANDARD, Engine};
use sha1::{Digest, Sha1};

/// The `X-WSSE` value for `nonce` (hex) and `created` (ISO 8601). Like
/// Bruno, the digest is the Base64 of the hex SHA-1 of nonce, time and
/// password.
pub(crate) fn header(username: &str, password: &str, nonce: &str, created: &str) -> String {
    let digest = hex(&Sha1::digest(
        format!("{nonce}{created}{password}").as_bytes(),
    ));
    format!(
        "UsernameToken Username=\"{username}\", PasswordDigest=\"{}\", Nonce=\"{nonce}\", Created=\"{created}\"",
        STANDARD.encode(digest)
    )
}

/// The header with a fresh 16-byte nonce and the current time.
pub fn wsse_header(username: &str, password: &str) -> String {
    let created = crate::trace::iso8601(std::time::SystemTime::now());
    header(username, password, &super::random_hex(16), &created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_value() {
        // Python: base64(hashlib.sha1(nonce + created + password).hexdigest())
        let value = header(
            "bob",
            "taadtaadpstcsm",
            "d36e316282959a9ed4c89851497a717f",
            "2003-12-15T14:43:07Z",
        );
        assert_eq!(
            value,
            "UsernameToken Username=\"bob\", PasswordDigest=\"YWFlNDdmMTE2MmMwNTc4YzRiN2ZkNjZhY2IwZTI5MGU2N2Q1ZjRlNg==\", Nonce=\"d36e316282959a9ed4c89851497a717f\", Created=\"2003-12-15T14:43:07Z\""
        );
        let fresh = wsse_header("u", "p");
        assert!(fresh.contains("Nonce=\""));
        let nonce = fresh.split("Nonce=\"").nth(1).unwrap();
        assert_eq!(nonce.find('"'), Some(32));
    }
}
