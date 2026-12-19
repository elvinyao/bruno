//! B8 review: challenge answers across redirects (decision D9), Latin-1
//! header values as Node writes them, and the NTLM workstation name.

use super::*;
use reqwest::Request;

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

const DIGEST: &str = r#"Digest realm="r", nonce="n""#;

#[test]
fn digest_is_off_after_a_cross_origin_redirect_without_forwarding() {
    let mut challenge = Challenge::digest("u".into(), "p".into()).unwrap();
    let mut next = get("http://other/");
    challenge.redirected(&mut next, false, false);
    assert!(challenge
        .answer(&response(401, &[DIGEST]), &next)
        .unwrap()
        .is_none());
    // A later same-origin hop on the new origin stays unanswered.
    challenge.redirected(&mut next, true, false);
    assert!(challenge
        .answer(&response(401, &[DIGEST]), &next)
        .unwrap()
        .is_none());

    // With forwarding the new origin's challenge is answered.
    let mut forwarded = Challenge::digest("u".into(), "p".into()).unwrap();
    let mut next = get("http://other/");
    forwarded.redirected(&mut next, false, true);
    assert!(forwarded
        .answer(&response(401, &[DIGEST]), &next)
        .unwrap()
        .is_some());
}

#[test]
fn digest_drops_its_stale_answer_on_a_same_origin_redirect() {
    let mut challenge = Challenge::digest("u".into(), "p".into()).unwrap();
    let mut req = get("http://h/old");
    let answer = challenge
        .answer(&response(401, &[DIGEST]), &req)
        .unwrap()
        .unwrap();
    req.headers_mut().insert(AUTHORIZATION, answer);
    *req.url_mut() = "http://h/new".parse().unwrap();
    challenge.redirected(&mut req, true, false);
    assert!(!req.headers().contains_key(AUTHORIZATION));
    let again = challenge
        .answer(&response(401, &[DIGEST]), &req)
        .unwrap()
        .unwrap();
    assert!(again.to_str().unwrap().contains(r#"uri="/new""#));

    // A user's own Authorization header is never dropped or answered over.
    let mut own = Challenge::digest("u".into(), "p".into()).unwrap();
    let mut req = reqwest::Client::new()
        .get("http://h/")
        .header("authorization", "Bearer t")
        .build()
        .unwrap();
    own.redirected(&mut req, true, false);
    assert_eq!(req.headers()["authorization"], "Bearer t");
    assert!(own
        .answer(&response(401, &[DIGEST]), &req)
        .unwrap()
        .is_none());
}

#[test]
fn digest_bare_question_mark_signs_the_path_alone() {
    let mut challenge = Challenge::digest("u".into(), "p".into()).unwrap();
    let answer = challenge
        .answer(&response(401, &[DIGEST]), &get("http://h/a?"))
        .unwrap()
        .unwrap();
    assert!(answer.to_str().unwrap().contains(r#"uri="/a""#));
}

#[test]
fn ntlm_is_off_after_any_cross_origin_redirect_without_forwarding() {
    for answered in [false, true] {
        let mut challenge = Challenge::ntlm("u".into(), "p".into(), "D".into());
        if answered {
            challenge
                .answer(&response(401, &["NTLM"]), &get("http://h/"))
                .unwrap();
        }
        let mut next = get("http://other/");
        challenge.redirected(&mut next, false, false);
        assert!(challenge
            .answer(&response(401, &["NTLM"]), &next)
            .unwrap()
            .is_none());
        // Still off after a later same-origin redirect on that origin.
        challenge.redirected(&mut next, true, false);
        assert!(challenge
            .answer(&response(401, &["NTLM"]), &next)
            .unwrap()
            .is_none());
    }
    // Forwarding Authorization lets the new origin negotiate.
    let mut challenge = Challenge::ntlm("u".into(), "p".into(), "D".into());
    let mut next = get("http://other/");
    challenge.redirected(&mut next, false, true);
    assert!(challenge
        .answer(&response(401, &["NTLM"]), &next)
        .unwrap()
        .is_some());
}

#[test]
fn ntlm_messages_are_redacted_and_others_are_not() {
    let ntlm = Challenge::ntlm("u".into(), "p".into(), "D".into());
    let digest = Challenge::digest("u".into(), "p".into()).unwrap();
    let message = HeaderValue::from_static("NTLM TlRMTVNTUAABAAAA");
    assert!(ntlm.redacts(&message));
    assert!(ntlm.redacts(&HeaderValue::from_static("ntlm")));
    assert!(!ntlm.redacts(&HeaderValue::from_static("NTLMish x")));
    assert!(!ntlm.redacts(&HeaderValue::from_static("Bearer t")));
    assert!(!digest.redacts(&message));
}

#[test]
fn header_values_are_latin1_like_node() {
    assert_eq!(latin1_header("José").unwrap().as_bytes(), b"Jos\xe9");
    // Node refuses a character above U+00FF in a header value.
    assert!(matches!(latin1_header("山"), Err(Error::InvalidHeader)));
    assert!(matches!(latin1_header("a\r\nb"), Err(Error::InvalidHeader)));
    let mut outside = Challenge::digest("山".into(), "p".into()).unwrap();
    assert!(matches!(
        outside.answer(&response(401, &[DIGEST]), &get("http://h/")),
        Err(Error::InvalidHeader)
    ));
    // The Digest response hashes the UTF-8 name, as Node's md5 does.
    let mut latin = Challenge::digest("José".into(), "p".into()).unwrap();
    let answer = latin
        .answer(&response(401, &[DIGEST]), &get("http://h/"))
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(answer.as_bytes()).into_owned();
    let expected =
        digest::authorization(&digest::parse(DIGEST).unwrap(), "José", "p", "GET", "/", "")
            .unwrap();
    let response_of = |h: &str| h.split("response=\"").nth(1).unwrap()[..32].to_owned();
    assert_eq!(response_of(&text), response_of(&expected));
}

#[test]
fn ntlm_type1_strings_are_oem_bytes() {
    let t1 = STANDARD.decode(&ntlm::type1("PC-é", "DÖM")[5..]).unwrap();
    assert_eq!(&t1[32..], b"D\xd6MPC-\xe9");
}

#[cfg(unix)]
#[test]
fn ntlm_workstation_is_the_host_name() {
    let name = ntlm::workstation();
    let mut buf = [0u8; 256];
    // SAFETY: as in `workstation`.
    assert_eq!(
        unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) },
        0
    );
    let end = buf.iter().position(|&b| b == 0).unwrap();
    assert_eq!(name, String::from_utf8_lossy(&buf[..end]).trim());
}
