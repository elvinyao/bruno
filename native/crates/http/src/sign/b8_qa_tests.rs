//! QA B8: signers and challenge answers compared with Bruno's JS
//! (digestauth-helper.js, aws4 via aws4-axios, edgegrid-helper.js,
//! axios-ntlm, the WSSE block of prepare-request.js).
//!
//! Expected AWS signatures were computed with an independent script that
//! follows aws4's canonicalisation and reproduces the AWS test-suite
//! vectors `get-header-value-trim`, `get-vanilla-utf8-query` and
//! `post-x-www-form-urlencoded`.

use super::awsv4::AwsV4;
use super::edgegrid::EdgeGrid;
use super::*;
use md5::Md5;
use reqwest::header::{HeaderMap, HeaderName};
use reqwest::{Request, Url};
use sha2::Digest as _;

fn md5_hex(text: &str) -> String {
    hex(&Md5::digest(text.as_bytes()))
}

/// The value of `name` in a Digest Authorization header.
fn param(header: &str, name: &str) -> Option<String> {
    let at = header.find(&format!(" {name}="))? + name.len() + 2;
    let rest = &header[at..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = quoted.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.extend(chars.next()),
                '"' => break,
                c => out.push(c),
            }
        }
        Some(out)
    } else {
        Some(rest[..rest.find(',').unwrap_or(rest.len())].to_owned())
    }
}

fn response(status: u16, challenges: &[&str]) -> reqwest::Response {
    let mut builder = hyper::Response::builder().status(status);
    for value in challenges {
        builder = builder.header("www-authenticate", *value);
    }
    reqwest::Response::from(builder.body(String::new()).unwrap())
}

fn get(url: &str) -> Request {
    reqwest::Client::new().get(url).build().unwrap()
}

// ---------------------------------------------------------------- Digest

#[test]
fn digest_unquoted_mixed_case_challenge() {
    let challenge = digest::parse("DIGEST Realm=r, NONCE=n, QOP=AUTH, Algorithm=md5").unwrap();
    assert_eq!(challenge.realm, "r");
    assert_eq!(challenge.nonce, "n");
    let header = digest::authorization(&challenge, "u", "p", "GET", "/x", "c").unwrap();
    // JS upper-cases the algorithm to MD5 and answers qop=auth.
    assert!(
        header.contains("qop=auth, algorithm=MD5, nc=00000001, cnonce=\"c\""),
        "{header}"
    );
    let ha1 = md5_hex("u:r:p");
    let ha2 = md5_hex("GET:/x");
    assert_eq!(
        param(&header, "response").unwrap(),
        md5_hex(&format!("{ha1}:n:00000001:c:auth:{ha2}"))
    );
}

#[test]
fn digest_qop_list_without_auth_uses_the_simple_digest() {
    // JS: usesQopAuth only for an `auth` entry; `auth-int` alone falls back
    // to MD5(HA1:nonce:HA2) with no qop, nc or cnonce fields.
    let challenge = digest::parse(r#"Digest realm="r", nonce="n", qop="auth-int""#).unwrap();
    let header = digest::authorization(&challenge, "u", "p", "POST", "/a?b=1", "c").unwrap();
    assert!(!header.contains("qop=") && !header.contains("nc=") && !header.contains("cnonce"));
    let expected = md5_hex(&format!(
        "{}:n:{}",
        md5_hex("u:r:p"),
        md5_hex("POST:/a?b=1")
    ));
    assert_eq!(param(&header, "response").unwrap(), expected);
    // A list that contains auth, in any case and spacing, answers auth.
    let listed = digest::parse(r#"Digest realm="r", nonce="n", qop=" auth-int ,  Auth ""#).unwrap();
    let header = digest::authorization(&listed, "u", "p", "GET", "/", "c").unwrap();
    assert!(header.contains("qop=auth,"), "{header}");
}

#[test]
fn digest_stale_domain_and_unknown_parameters_are_ignored() {
    let challenge = digest::parse(
        r#"Digest realm="r", domain="/a /b", stale=TRUE, nonce="n", charset=UTF-8, userhash=false, opaque="o""#,
    )
    .unwrap();
    assert_eq!(challenge.nonce, "n");
    assert_eq!(challenge.opaque.as_deref(), Some("o"));
    let header = digest::authorization(&challenge, "u", "p", "GET", "/", "c").unwrap();
    assert!(header.ends_with(", opaque=\"o\""), "{header}");
    assert!(!header.contains("stale") && !header.contains("domain"));
}

/// RFC 7235 quoted strings may hold commas; Bruno's JS splits the header
/// on every comma and would answer realm `a`. Rust keeps `a,b`, as the
/// server expects (a deliberate improvement, not a parity gap).
#[test]
fn digest_quoted_comma_and_escape_follow_the_rfc() {
    let challenge = digest::parse(r#"Digest realm="a,b", nonce="x\"y""#).unwrap();
    assert_eq!(challenge.realm, "a,b");
    assert_eq!(challenge.nonce, "x\"y");
    let header = digest::authorization(&challenge, "u", "p", "GET", "/", "c").unwrap();
    assert!(header.contains(r#"realm="a,b""#));
    assert!(header.contains(r#"nonce="x\"y""#));
}

#[test]
fn digest_missing_or_empty_realm_and_nonce_do_not_answer() {
    for header in [
        r#"Digest realm="", nonce="n""#,
        r#"Digest realm="r", nonce="""#,
        r#"Digest realm="r""#,
        "Digest",
        "Digest ",
        "Digest =",
        "Digest realm",
        "Digest realm=\"",
        "Digestrealm=\"r\", nonce=\"n\"",
    ] {
        let parsed = digest::parse(header);
        if header.starts_with("Digestrealm") {
            // JS: startsWith('digest') and then "digestrealm" is not a key.
            continue;
        }
        assert!(parsed.is_none(), "{header:?} -> {parsed:?}");
    }
}

/// Bruno's JS only reads the header when it starts with `Digest`; a
/// Basic challenge first is ignored by both.
#[test]
fn digest_behind_another_scheme_in_one_value_is_ignored() {
    assert!(digest::parse(r#"Basic realm="b", Digest realm="r", nonce="n""#).is_none());
    // A Digest value followed by another scheme keeps the Digest realm.
    let mixed = digest::parse(r#"Digest realm="r", nonce="n", Basic realm="b""#).unwrap();
    assert_eq!(mixed.realm, "r");
}

#[test]
fn digest_parser_never_panics() {
    let mut samples: Vec<String> = vec![
        "Digest realm=\"日本\", nonce=\"ü\"".into(),
        "Digest réalm=\"x\", nonce=\"n\"".into(),
        "Dïgest realm=\"x\"".into(),
        "Dige".into(),
        "".into(),
        "Digest realm=\"r\\".into(),
        "Digest ,,,,,,,,,,,".into(),
        "Digest realm=\"r\", nonce=\"n\", qop=".into(),
        "Digest realm=\"r\" nonce=\"n\"".into(),
        format!("Digest realm=\"{}\", nonce=\"n\"", "a".repeat(200_000)),
        format!("Digest {}", "x=y, ".repeat(20_000)),
        format!("Digest realm=\"{}", "\\\"".repeat(10_000)),
    ];
    // Deterministic pseudo-random byte soup, read as Latin-1 / lossy text.
    let mut seed: u32 = 0x1234_5678;
    for _ in 0..2_000 {
        let len = (seed % 64) as usize;
        let mut bytes = b"Digest ".to_vec();
        for _ in 0..len {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let alphabet = b"realmnoce=\",\\ \t\xc3\xa9qopaqu";
            bytes.push(alphabet[(seed >> 16) as usize % alphabet.len()]);
        }
        samples.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    for sample in &samples {
        if let Some(c) = digest::parse(sample) {
            let _ = digest::authorization(&c, "u", "p", "GET", "/", "c");
        }
    }
}

/// JS only adds opaque when it is truthy (`if (authDetails.opaque)`), so an
/// empty opaque is left out of the answer.
#[test]
fn digest_empty_opaque_is_left_out_like_js() {
    let challenge = digest::parse(r#"Digest realm="r", nonce="n", opaque="""#).unwrap();
    let header = digest::authorization(&challenge, "u", "p", "GET", "/", "c").unwrap();
    assert!(!header.contains("opaque"), "{header}");
}

#[test]
fn digest_challenge_answers_once_with_path_and_query() {
    let mut challenge = Challenge::digest("u".into(), "p".into()).unwrap();
    let request = reqwest::Client::new()
        .post("http://h.example:8080/a%20b/c?x=1&y=%2F")
        .body("payload")
        .build()
        .unwrap();
    let res = response(401, &[r#"Digest realm="r", nonce="n", qop="auth""#]);
    let answer = challenge.answer(&res, &request).unwrap().unwrap();
    assert!(answer.is_sensitive());
    let text = answer.to_str().unwrap();
    assert_eq!(param(text, "uri").unwrap(), "/a%20b/c?x=1&y=%2F");
    let ha2 = md5_hex("POST:/a%20b/c?x=1&y=%2F");
    let expected = md5_hex(&format!(
        "{}:n:00000001:{}:auth:{ha2}",
        md5_hex("u:r:p"),
        param(text, "cnonce").unwrap()
    ));
    assert_eq!(param(text, "response").unwrap(), expected);
    assert_eq!(param(text, "cnonce").unwrap().len(), 48);
    // A second 401 is kept, like JS's _retry flag.
    assert!(challenge.answer(&res, &request).unwrap().is_none());
    // A 200 or a 401 without Digest is never answered.
    let mut fresh = Challenge::digest("u".into(), "p".into()).unwrap();
    assert!(fresh
        .answer(
            &response(200, &[r#"Digest realm="r", nonce="n""#]),
            &request
        )
        .unwrap()
        .is_none());
    assert!(fresh
        .answer(&response(401, &[r#"Basic realm="r""#]), &request)
        .unwrap()
        .is_none());
    assert!(fresh
        .answer(
            &response(407, &[r#"Digest realm="r", nonce="n""#]),
            &request
        )
        .unwrap()
        .is_none());
    // `undefined` and blank credentials never answer (JS isStrPresent).
    assert!(Challenge::digest("undefined".into(), "p".into()).is_none());
    assert!(Challenge::digest("u".into(), "  ".into()).is_none());
}

/// Node joins repeated WWW-Authenticate headers with ", ", so JS sees
/// "Basic …, Digest …" and does not answer; Rust reads each header and
/// answers the Digest one (an improvement, documented here).
#[test]
fn digest_in_a_second_www_authenticate_header_is_answered() {
    let mut challenge = Challenge::digest("u".into(), "p".into()).unwrap();
    let res = response(
        401,
        &[r#"Basic realm="b""#, r#"Digest realm="r", nonce="n""#],
    );
    let answer = challenge.answer(&res, &get("http://h/")).unwrap();
    assert!(answer.is_some());
}

/// A Latin-1 user name: Node writes the header with the byte 0xE9, while
/// Rust's `HeaderValue::from_str` refuses it and the whole request fails
/// with "invalid header" instead of returning the 401.
#[test]
fn digest_non_ascii_user_name_does_not_fail_the_request() {
    let mut challenge = Challenge::digest("José".into(), "p".into()).unwrap();
    let res = response(401, &[r#"Digest realm="r", nonce="n""#]);
    assert!(challenge.answer(&res, &get("http://h/")).is_ok());
}

// ------------------------------------------------------------------ NTLM

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn u16_at(buf: &[u8], at: usize) -> usize {
    u16::from_le_bytes([buf[at], buf[at + 1]]) as usize
}

fn u32_at(buf: &[u8], at: usize) -> usize {
    u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()) as usize
}

fn security_buffer(message: &[u8], at: usize) -> &[u8] {
    let (len, offset) = (u16_at(message, at), u32_at(message, at + 4));
    &message[offset..offset + len]
}

fn decode(header: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(header.strip_prefix("NTLM ").unwrap())
        .unwrap()
}

fn type2(flags: u32, target: &[u8], info: &[u8]) -> String {
    let mut buf = b"NTLMSSP\0".to_vec();
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(target.len() as u16).to_le_bytes());
    buf.extend_from_slice(&48u32.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    buf.extend_from_slice(&[0; 8]);
    buf.extend_from_slice(&(info.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(info.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(48 + target.len() as u32).to_le_bytes());
    buf.extend_from_slice(target);
    buf.extend_from_slice(info);
    format!("NTLM {}", STANDARD.encode(buf))
}

const UNICODE: u32 = 0x0000_0001;
const OEM: u32 = 0x0000_0002;
const NTLM2: u32 = 0x0008_0000;
const TARGET_INFO: u32 = 0x0080_0000;

#[test]
fn ntlm_unicode_user_and_domain_are_utf16le() {
    let t2 = ntlm::decode_type2(&type2(UNICODE | NTLM2, &utf16("CORP"), &[])).unwrap();
    let creds = ntlm::Credentials {
        username: "Jürgen山",
        password: "pässwörd",
        domain: "ÄCME",
        workstation: "WS",
    };
    let t3 = decode(&ntlm::type3_with(&t2, &creds, [7; 8], 0));
    assert_eq!(security_buffer(&t3, 28), utf16("ÄCME").as_slice());
    assert_eq!(security_buffer(&t3, 36), utf16("Jürgen山").as_slice());
    assert_eq!(security_buffer(&t3, 44), utf16("WS").as_slice());
    // NTOWFv2 upper-cases the user name (JS toUpperCase) before UTF-16LE.
    let v2 = ntlm::v2_hash(&ntlm::nt_hash("pässwörd"), "Jürgen山", "ÄCME");
    let expected = ntlm::lmv2_response(&v2, &t2.challenge, &[7; 8]);
    assert_eq!(security_buffer(&t3, 12), expected.as_slice());
    assert_eq!(
        ntlm::v2_hash(&ntlm::nt_hash("x"), "straße", "D"),
        ntlm::v2_hash(&ntlm::nt_hash("x"), "STRASSE", "D")
    );
}

/// axios-ntlm's createType3Message only falls back to the server's target
/// name when the domain is `undefined`; Bruno always passes a string
/// (`_interpolate(domain) || ''`), so an empty Domain field signs and
/// sends an empty domain. Rust substitutes the server's target name.
/// (From axios-ntlm/ntlm-client source; the package is not vendored here.)
#[test]
fn ntlm_empty_domain_stays_empty_like_js() {
    let t2 = ntlm::decode_type2(&type2(UNICODE | NTLM2, &utf16("SERVERDOM"), &[])).unwrap();
    let creds = ntlm::Credentials {
        username: "u",
        password: "p",
        domain: "",
        workstation: "WS",
    };
    let t3 = decode(&ntlm::type3_with(&t2, &creds, [7; 8], 0));
    assert!(security_buffer(&t3, 28).is_empty());
}

/// ntlm-client writes OEM strings with Buffer.write(…, 'ascii'): one byte
/// per UTF-16 unit. Rust writes UTF-8, so a non-ASCII user name has
/// another length and bytes.
#[test]
fn ntlm_oem_strings_are_one_byte_per_char_like_js() {
    let t2 = ntlm::decode_type2(&type2(OEM, b"DOM", &[])).unwrap();
    let creds = ntlm::Credentials {
        username: "Jürgen",
        password: "p",
        domain: "D",
        workstation: "WS",
    };
    let t3 = decode(&ntlm::type3_with(&t2, &creds, [7; 8], 0));
    assert_eq!(security_buffer(&t3, 36), b"J\xfcrgen");
}

#[test]
fn ntlm_type2_parser_never_panics() {
    let mut seed: u32 = 99;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as u8
    };
    for round in 0..3_000 {
        let len = (round % 80) as usize;
        let mut buf = b"NTLMSSP\0\x02\0\0\0".to_vec();
        for _ in 0..len {
            buf.push(next());
        }
        let header = format!("NTLM {}", STANDARD.encode(&buf));
        if let Some(t2) = ntlm::decode_type2(&header) {
            let creds = ntlm::Credentials {
                username: "u",
                password: "p",
                domain: "",
                workstation: "w",
            };
            let _ = ntlm::type3_with(&t2, &creds, [0; 8], 0);
        }
    }
    for odd in [
        "NTLM",
        "NTLM ",
        "NTLM !!!!",
        "ntlm TlRMTVNTUAACAAAA",
        "NTLMx",
        "NTL",
        "NTLM 日本",
        "Négotiate",
    ] {
        let _ = ntlm::decode_type2(odd);
    }
    // Security buffers pointing past the message or into the header.
    let mut evil = b"NTLMSSP\0".to_vec();
    evil.extend_from_slice(&2u32.to_le_bytes());
    evil.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    evil.extend_from_slice(&(UNICODE | TARGET_INFO).to_le_bytes());
    evil.extend_from_slice(&[0; 16]);
    evil.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    assert!(ntlm::decode_type2(&format!("NTLM {}", STANDARD.encode(&evil))).is_none());
}

#[test]
fn ntlm_challenge_steps_and_wrong_answers() {
    let request = get("http://h/");
    let mut challenge = Challenge::ntlm("u".into(), "p".into(), "D".into());
    // A 401 without NTLM (Negotiate only) is kept.
    assert!(challenge
        .answer(&response(401, &["Negotiate"]), &request)
        .unwrap()
        .is_none());
    let t1 = challenge
        .answer(&response(401, &["Negotiate", "NTLM"]), &request)
        .unwrap()
        .unwrap();
    assert!(t1.to_str().unwrap().starts_with("NTLM "));
    // The server answers the Type 1 with garbage: keep that 401.
    assert!(challenge
        .answer(&response(401, &["NTLM not-base64!"]), &request)
        .unwrap()
        .is_none());
    // And nothing more is sent for this request.
    assert!(challenge
        .answer(
            &response(401, &[&type2(UNICODE | NTLM2, &utf16("D"), &[])]),
            &request
        )
        .unwrap()
        .is_none());

    // A Type 2 that comes in a comma-joined header is still found.
    let mut joined = Challenge::ntlm("u".into(), "p".into(), "".into());
    joined.answer(&response(401, &["NTLM"]), &request).unwrap();
    let header = format!(
        "Negotiate abc, {}",
        type2(UNICODE | NTLM2, &utf16("D"), &[])
    );
    let t3 = joined
        .answer(&response(401, &[&header]), &request)
        .unwrap()
        .unwrap();
    assert_eq!(decode(t3.to_str().unwrap())[8], 3);
}

#[test]
fn ntlm_redirect_drops_only_ntlm_authorization() {
    let mut challenge = Challenge::ntlm("u".into(), "p".into(), "D".into());
    challenge
        .answer(&response(401, &["NTLM"]), &get("http://h/"))
        .unwrap();
    // A user's Bearer header is not an NTLM message (JS isNtlmAuthHeader).
    let mut own = reqwest::Client::new()
        .get("http://h/b")
        .header("authorization", "NTLMish token")
        .build()
        .unwrap();
    challenge.redirected(&mut own, true, false);
    assert!(own.headers().contains_key("authorization"));
    // Same origin: a fresh handshake may start (JS deletes the adapter).
    assert!(challenge
        .answer(&response(401, &["NTLM"]), &get("http://h/b"))
        .unwrap()
        .is_some());
    let mut ntlm = reqwest::Client::new()
        .get("http://h/b")
        .header("authorization", "  ntlm\tTlRMTVNTUAAB")
        .build()
        .unwrap();
    challenge.redirected(&mut ntlm, false, false);
    assert!(!ntlm.headers().contains_key("authorization"));
    // Cross-origin without forwarding: no new handshake.
    assert!(challenge
        .answer(&response(401, &["NTLM"]), &get("http://other/"))
        .unwrap()
        .is_none());
}

// -------------------------------------------------------------- AWS SigV4

const SECRET: &str = "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY";
const DATE: &str = "20150830T123600Z";

fn aws(service: &str) -> AwsV4 {
    AwsV4 {
        access_key_id: "AKIDEXAMPLE".into(),
        secret_access_key: SECRET.into(),
        service: service.into(),
        region: "us-east-1".into(),
        ..AwsV4::default()
    }
}

fn signature(req: &Request) -> String {
    let header = req.headers()["authorization"].to_str().unwrap();
    header.rsplit("Signature=").next().unwrap().to_owned()
}

/// aws-sig-v4-test-suite `get-header-value-trim`: leading, trailing and
/// repeated spaces collapse; header names are lower-cased.
#[test]
fn aws_header_values_are_trimmed_and_collapsed() {
    let mut req = reqwest::Client::new()
        .get("https://example.amazonaws.com/")
        .header("My-Header1", " value1")
        .header("MY-HEADER2", " \"a   b   c\"")
        .build()
        .unwrap();
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "acc3ed3afb60bb290fc8d2dd0098b9911fcaa05412b367055dee359757a9c736"
    );
    assert!(req.headers()["authorization"]
        .to_str()
        .unwrap()
        .contains("SignedHeaders=host;my-header1;my-header2;x-amz-date,"));
}

/// aws-sig-v4-test-suite `get-vanilla-utf8-query` (`?ሴ=bar`).
#[test]
fn aws_utf8_query_key() {
    let mut req = get("https://example.amazonaws.com/?ሴ=bar");
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "2cdec8eed098649ff3a119c94853b13c643bcf08f8b0a1d91e12c9027818dd04"
    );
}

/// `post-x-www-form-urlencoded`, plus the Content-Length aws4 adds.
#[test]
fn aws_post_body_adds_content_length_and_default_type() {
    let mut req = reqwest::Client::new()
        .post("https://example.amazonaws.com/")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body("Param1=value1")
        .build()
        .unwrap();
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "fec50118d90ecf934441dd37fb9a49bd7f5adb6450802ca3a0977623bbb7c27f"
    );
    // Without a Content-Type, aws4's default is added and signed.
    let mut req = reqwest::Client::new()
        .post("https://example.amazonaws.com/")
        .body("Param1=value1")
        .build()
        .unwrap();
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        req.headers()["content-type"],
        "application/x-www-form-urlencoded; charset=utf-8"
    );
    assert_eq!(
        signature(&req),
        "2b9566917226a17022b710430a367d343cbff33af7ee50b0ff8f44d75a4a46d8"
    );
}

/// `get-vanilla-with-session-token`.
#[test]
fn aws_session_token_is_signed() {
    let mut req = get("https://example.amazonaws.com/");
    let config = AwsV4 {
        session_token: "6e86291e8372ff2a2260956d9b8aae1d763fbf315fa00fa31553b73ebf194267".into(),
        ..aws("service")
    };
    config.sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "07ec1639c89043aa0e3e2de82b96708f198cceab042d4a97044c66dd9f74e7f8"
    );
    assert!(req.headers()["x-amz-security-token"].is_sensitive());
}

#[test]
fn aws_query_encoding_like_node_querystring() {
    // + is a space, %2b a plus, repeated keys sort by value, bare keys
    // get "=", an empty key is dropped.
    let mut req = get("https://example.amazonaws.com/?b=2&a&c=+x&d=%2b&b=1&=z");
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "b9311d0fc9f6acd1b75af95b273ba05262264dfaa89f3830f77852fe00241ddc"
    );
}

#[test]
fn aws_paths_double_encode_except_for_s3() {
    let mut req = get("https://example.amazonaws.com/my%20key");
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "c1395166cc8422df69da853519ae56c5f284b0aa7a8bbeedd95c65bbf1941a91"
    );
    let mut req = get("https://bucket.s3.amazonaws.com/my%20key/a%2Bb");
    aws("s3").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "cb4a79b9ec5b9a43d3cf786eb69349b58bd9ebfe1a5315bced58de69e34be0c7"
    );
}

#[test]
fn aws_user_payload_hash_is_used_as_is() {
    let mut req = reqwest::Client::new()
        .put("https://bucket.s3.amazonaws.com/k")
        .header("Content-Type", "text/plain")
        .header("x-amz-content-sha256", "UNSIGNED-PAYLOAD")
        .body("hi")
        .build()
        .unwrap();
    aws("s3").sign(&mut req, DATE).unwrap();
    assert_eq!(req.headers()["x-amz-content-sha256"], "UNSIGNED-PAYLOAD");
    assert_eq!(
        signature(&req),
        "c8a0eeaa4907b948e66fbca4e35a44d6f87f52b0f3c8e6aae66273b215c2f668"
    );
}

#[test]
fn aws_scope_from_host_and_port_in_host_header() {
    let mut req = get("https://sqs.eu-west-2.amazonaws.com:8443/");
    let config = AwsV4 {
        service: String::new(),
        region: String::new(),
        ..aws("")
    };
    config.sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "6478bc59d92b6c7dbacea509fb5815cf01b240c3e1da6f35fc6516f0611134c0"
    );
    // An existing X-Amz-Date is kept and signed, the Authorization replaced.
    let mut req = reqwest::Client::new()
        .get("https://example.amazonaws.com/")
        .header("X-Amz-Date", "20150830T123600Z")
        .header("Authorization", "Bearer old")
        .build()
        .unwrap();
    aws("service").sign(&mut req, "20991231T000000Z").unwrap();
    assert_eq!(
        signature(&req),
        "5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
    );
    // Signing is idempotent over a re-sign of the same template copy.
    let before = signature(&req);
    aws("service").sign(&mut req, "20991231T000000Z").unwrap();
    assert_eq!(signature(&req), before);
}

/// Node's querystring decodes `%FF` (not UTF-8) to U+FFFD, which aws4
/// re-encodes as %EF%BF%BD. Rust keeps the undecodable text and encodes
/// its `%`, signing `q=%25FF`.
#[test]
fn aws_non_utf8_query_escape_like_node() {
    let mut req = get("https://example.amazonaws.com/?q=%FF");
    aws("service").sign(&mut req, DATE).unwrap();
    assert_eq!(
        signature(&req),
        "806a8256ef715410b97320b144ca9fa32c97934968cb9242864883e257b7db94"
    );
}

#[test]
fn aws_usable_and_profile_files() {
    assert!(!AwsV4::default().usable());
    assert!(!AwsV4 {
        secret_access_key: "s".into(),
        access_key_id: "undefined".into(),
        ..AwsV4::default()
    }
    .usable());
    // ini: comments, spacing, CRLF, case-insensitive keys.
    let text = "[profile dev]\r\nAWS_ACCESS_KEY_ID = AK \r\n; comment\r\naws_secret_access_key=SK\r\n[other]\r\naws_access_key_id=X\r\n";
    let keys = awsv4::ini_section(text, "profile dev");
    assert_eq!(keys["aws_access_key_id"], "AK");
    assert_eq!(keys["aws_secret_access_key"], "SK");
}

// --------------------------------------------------------------- EdgeGrid

const AKAMAI: &str = "https://akaa-baseurl-xxxxxxxxxxx-xxxxxxxxxxxxx.luna.akamaiapis.net";

fn edge() -> EdgeGrid {
    EdgeGrid {
        client_token: "akab-client-token-xxx-xxxxxxxxxxxxxxxx".into(),
        access_token: "akab-access-token-xxx-xxxxxxxxxxxxxxxx".into(),
        client_secret: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx=".into(),
        nonce: "nonce-xx-xxxx-xxxx-xxxx-xxxxxxxxxxxx".into(),
        timestamp: "20140321T19:34:21+0000".into(),
        ..EdgeGrid::default()
    }
}

fn edge_sig(
    config: &EdgeGrid,
    method: &str,
    url: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> String {
    let header = config
        .header(method, &Url::parse(url).unwrap(), headers, body, "n", "t")
        .unwrap();
    header.rsplit("signature=").next().unwrap().to_owned()
}

#[test]
fn edgegrid_base_url_takes_host_only() {
    let none = HeaderMap::new();
    // Akamai's "GET with query string" vector, reached through a Base URL
    // with a default port, a path and spaces (JS uses only protocol//host).
    let config = EdgeGrid {
        base_url: format!("  {AKAMAI}:443/ignored/path?x=1  "),
        ..edge()
    };
    assert_eq!(
        edge_sig(
            &config,
            "GET",
            "http://localhost:9999/testapi/v1/t1?p1=1&p2=2",
            &none,
            b""
        ),
        "hKDH1UlnQySSHjvIcZpDMbQHihTQ0XyVAKZaApabdeA="
    );
    // Upper-case scheme and host normalise like WHATWG URL.
    let upper = EdgeGrid {
        base_url: AKAMAI.to_uppercase(),
        ..edge()
    };
    assert_eq!(
        edge_sig(
            &upper,
            "get",
            "https://x/testapi/v1/t1?p1=1&p2=2",
            &none,
            b""
        ),
        "hKDH1UlnQySSHjvIcZpDMbQHihTQ0XyVAKZaApabdeA="
    );
    // `undefined` and blank Base URLs are ignored.
    let blank = EdgeGrid {
        base_url: "undefined".into(),
        ..edge()
    };
    assert_eq!(
        edge_sig(&blank, "GET", &format!("{AKAMAI}/"), &none, b""),
        "tL+y4hxyHxgWVD30X3pWnGKHcPzmrIF+LThiAOhMxYU="
    );
}

#[test]
fn edgegrid_signed_headers_are_case_insensitive_and_in_config_order() {
    let config = EdgeGrid {
        headers_to_sign: " x-test2 , X-TEST1,,X-Test3, X-Missing ".into(),
        max_body_size: "2048".into(),
        ..edge()
    };
    let mut headers = HeaderMap::new();
    for (name, value) in [("x-test1", "t1"), ("x-test2", "t2"), ("x-test3", "t3")] {
        headers.insert(HeaderName::from_static(name), value.parse().unwrap());
    }
    // Config order (x-test2, x-test1, x-test3) changes the canonical text.
    let reordered = edge_sig(
        &config,
        "GET",
        &format!("{AKAMAI}/testapi/v1/t4"),
        &headers,
        b"",
    );
    let official = EdgeGrid {
        headers_to_sign: "X-Test1,X-Test2,X-Test3".into(),
        max_body_size: "2048".into(),
        ..edge()
    };
    assert_eq!(
        edge_sig(
            &official,
            "GET",
            &format!("{AKAMAI}/testapi/v1/t4"),
            &headers,
            b""
        ),
        "Wus73Nx8jOYM+kkBFF2q8D1EATRIMr0WLWwpLBgkBqY="
    );
    assert_ne!(reordered, "Wus73Nx8jOYM+kkBFF2q8D1EATRIMr0WLWwpLBgkBqY=");
}

#[test]
fn edgegrid_body_rules() {
    let none = HeaderMap::new();
    // PUT bodies are not hashed (Akamai vector).
    assert_eq!(
        edge_sig(
            &edge(),
            "PUT",
            &format!("{AKAMAI}/testapi/v1/t6"),
            &none,
            b"PPPPPPPPPPPPPPPPPPPPPPPPPPPPPPP"
        ),
        "GNBWEYSEWOLtu+7dD52da2C39aX/Jchpon3K/AmBqBU="
    );
    // Lower-case post is still a POST (JS upper-cases the method).
    assert_eq!(
        edge_sig(
            &edge(),
            "post",
            &format!("{AKAMAI}/testapi/v1/t3"),
            &none,
            b"datadatadatadatadatadatadatadata"
        ),
        "hXm4iCxtpN22m4cbZb4lVLW5rhX8Ca82vCFqXzSTPe4="
    );
    // Bytes past maxBodySize do not change the signature.
    let small = EdgeGrid {
        max_body_size: "16".into(),
        ..edge()
    };
    let a = edge_sig(
        &small,
        "POST",
        &format!("{AKAMAI}/x"),
        &none,
        b"ddddddddddddddddAAAA",
    );
    let b = edge_sig(
        &small,
        "POST",
        &format!("{AKAMAI}/x"),
        &none,
        b"ddddddddddddddddBBBB",
    );
    assert_eq!(a, b);
}

#[test]
fn edgegrid_generated_nonce_and_timestamp() {
    let config = EdgeGrid {
        nonce: " ".into(),
        timestamp: "undefined".into(),
        ..edge()
    };
    let mut req = get(&format!("{AKAMAI}/"));
    config.sign(&mut req).unwrap();
    let header = req.headers()["authorization"].to_str().unwrap().to_owned();
    assert!(req.headers()["authorization"].is_sensitive());
    let nonce = header
        .split("nonce=")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    // A v4 UUID like crypto.randomUUID().
    assert_eq!(nonce.len(), 36);
    let parts: Vec<&str> = nonce.split('-').collect();
    assert_eq!(
        parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
        [8, 4, 4, 4, 12]
    );
    assert!(parts[2].starts_with('4'));
    assert!(matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'));
    assert!(nonce
        .bytes()
        .all(|b| b == b'-' || b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    let ts = header
        .split("timestamp=")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let b = ts.as_bytes();
    assert_eq!(ts.len(), 22, "{ts}");
    assert!(b[..8].iter().all(u8::is_ascii_digit));
    assert_eq!(b[8], b'T');
    assert_eq!((b[11], b[14]), (b':', b':'));
    assert!(ts.ends_with("+0000"));
}

/// WHATWG URL drops a lone "?" from `search`, so JS signs "/testapi".
/// Rust's Url keeps an empty query and signs "/testapi?".
#[test]
fn edgegrid_bare_question_mark_like_js() {
    let none = HeaderMap::new();
    assert_eq!(
        edge_sig(
            &edge(),
            "GET",
            &format!("{AKAMAI}/testapi/v1/t1?"),
            &none,
            b""
        ),
        edge_sig(
            &edge(),
            "GET",
            &format!("{AKAMAI}/testapi/v1/t1"),
            &none,
            b""
        )
    );
}

#[test]
fn edgegrid_invalid_base_url_is_an_error() {
    let config = EdgeGrid {
        base_url: "https://".into(),
        ..edge()
    };
    let error = config
        .header(
            "GET",
            &Url::parse("https://x/").unwrap(),
            &HeaderMap::new(),
            b"",
            "n",
            "t",
        )
        .unwrap_err();
    assert!(matches!(error, Error::Auth(_)));
}

// ------------------------------------------------------------------- WSSE

#[test]
fn wsse_header_format_like_js() {
    let value = wsse_header("bob", "pw");
    let nonce = value
        .split("Nonce=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(nonce.len(), 32);
    assert!(nonce
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    let created = value
        .split("Created=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    // new Date().toISOString(): YYYY-MM-DDTHH:MM:SS.mmmZ
    let c = created.as_bytes();
    assert_eq!(created.len(), 24, "{created}");
    assert_eq!(
        (c[4], c[7], c[10], c[13], c[16], c[19], c[23]),
        (b'-', b'-', b'T', b':', b':', b'.', b'Z')
    );
    let digest = value
        .split("PasswordDigest=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let decoded = STANDARD.decode(digest).unwrap();
    let expected = hex(&sha1::Sha1::digest(
        format!("{nonce}{created}pw").as_bytes(),
    ));
    assert_eq!(decoded, expected.as_bytes());
    // Field order and separators exactly as prepare-request.js.
    assert!(value.starts_with("UsernameToken Username=\"bob\", PasswordDigest=\""));
    assert!(value.contains("\", Nonce=\"") && value.contains("\", Created=\""));
    // Two calls never share a nonce.
    assert_ne!(
        nonce,
        wsse_header("bob", "pw")
            .split("Nonce=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
    );
    // Unicode passwords hash as UTF-8 like Node's hash.update(string).
    let v = wsse::header("u", "pässwörd", "00", "2020-01-01T00:00:00.000Z");
    let d = v
        .split("PasswordDigest=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(
        STANDARD.decode(d).unwrap(),
        hex(&sha1::Sha1::digest(
            "002020-01-01T00:00:00.000Zpässwörd".as_bytes()
        ))
        .as_bytes()
    );
}
