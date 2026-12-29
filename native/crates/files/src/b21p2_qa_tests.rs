//! B21 part 2 QA: `settings.omitHeaders` read and written as bru-lang
//! (`jsonToBru` / `bruToJson`) and filestore (`normalizeOmitHeaders`) do,
//! with every byte outside the list kept.
use crate::*;
use std::fs;

fn doc(name: &str, input: &str) -> (tempfile::TempDir, Document) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, input).unwrap();
    (dir, Document::open(&path).unwrap())
}

/// Save and check that the file reads back as the request saved.
fn save(doc: &mut Document) -> String {
    let expected = doc.request.clone();
    doc.save().unwrap();
    let text = fs::read_to_string(doc.path()).unwrap();
    assert_eq!(
        Document::open(doc.path()).unwrap().request,
        expected,
        "{text}"
    );
    text
}

const HEAD: &str = "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x.test\n  body: none\n  auth: none\n}\n\n";

/// A hand-written file with the list before the other settings: they all
/// still read, and a timeout edit leaves the list's bytes alone.
#[test]
fn qa_list_before_other_settings_reads_and_survives_an_edit() {
    let text = format!(
        "{HEAD}settings {{\n  omitHeaders: [\n    User-Agent\n    X-Custom_1\n  ]\n  encodeUrl: false\n  timeout: 7\n}}\n"
    );
    let (_dir, mut d) = doc("r.bru", &text);
    assert_eq!(
        d.request.settings.omit_headers,
        ["User-Agent", "X-Custom_1"]
    );
    assert!(!d.request.settings.encode_url, "encodeUrl after the list");
    assert_eq!(d.request.settings.timeout_ms, Some(7));
    d.request.settings.timeout_ms = Some(9);
    let out = save(&mut d);
    assert_eq!(out, text.replace("timeout: 7", "timeout: 9"));
    // Then the list itself: only its lines change.
    d.request.settings.omit_headers = vec!["Accept".into()];
    let out = save(&mut d);
    assert_eq!(
        out,
        text.replace("timeout: 7", "timeout: 9")
            .replace("    User-Agent\n    X-Custom_1\n", "    Accept\n")
    );
}

/// CRLF files keep CRLF in the list they gain, lose or change.
#[test]
fn qa_crlf_lists_keep_crlf() {
    let text =
        format!("{HEAD}settings {{\n  encodeUrl: true\n  timeout: 0\n}}\n").replace('\n', "\r\n");
    let (_dir, mut d) = doc("r.bru", &text);
    d.request.settings.omit_headers = vec!["User-Agent".into(), "Connection".into()];
    let out = save(&mut d);
    assert_eq!(
        out,
        text.replace(
            "  timeout: 0\r\n}",
            "  timeout: 0\r\n  omitHeaders: [\r\n    User-Agent\r\n    Connection\r\n  ]\r\n}"
        )
    );
    let (_dir2, mut d2) = doc("s.bru", &out);
    assert_eq!(
        d2.request.settings.omit_headers,
        ["User-Agent", "Connection"]
    );
    d2.request.settings.omit_headers = vec!["Connection".into()];
    let out2 = save(&mut d2);
    assert_eq!(out2, out.replace("    User-Agent\r\n", ""));
    d2.request.settings.omit_headers.clear();
    let out3 = save(&mut d2);
    assert_eq!(out3, text);
}

/// bru-lang trims list items; a messy hand-written list reads as names
/// and is rewritten in jsonToBru's form only when it changes.
#[test]
fn qa_messy_list_items_are_trimmed_and_kept_until_changed() {
    let text = format!(
        "{HEAD}settings {{\n  encodeUrl: true\n  omitHeaders: [\n      User-Agent   \n\n    Accept\n   ]\n}}\n"
    );
    let (_dir, mut d) = doc("r.bru", &text);
    assert_eq!(d.request.settings.omit_headers, ["User-Agent", "Accept"]);
    d.request.url = "https://y.test".into();
    let out = save(&mut d);
    assert_eq!(out, text.replace("x.test", "y.test"), "an unrelated edit");
    d.request.settings.omit_headers.push("Connection".into());
    let out = save(&mut d);
    assert_eq!(
        out,
        format!(
            "{HEAD}settings {{\n  encodeUrl: true\n  omitHeaders: [\n    User-Agent\n    Accept\n    Connection\n  ]\n}}\n"
        )
        .replace("x.test", "y.test")
    );
}

/// A new request written with omitted headers (Save As, import, clone)
/// lists them, and reads back the same in both formats.
fn created_files_carry_the_list(name: &str) {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut request = Request {
            name: "n".into(),
            url: "https://x.test".into(),
            ..Default::default()
        };
        request.settings.omit_headers = vec!["User-Agent".into(), "Accept-Encoding".into()];
        let path = dir.path().join(name);
        Document::create(&path, request.clone()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let read = Document::open(&path).unwrap().request;
        assert_eq!(
            read.settings.omit_headers,
            ["User-Agent", "Accept-Encoding"],
            "{name}: {text}"
        );
        if name.ends_with(".bru") {
            assert!(
                text.contains("  omitHeaders: [\n    User-Agent\n    Accept-Encoding\n  ]\n}"),
                "{text}"
            );
        }
    }
}

#[test]
fn qa_created_bru_carries_the_list() {
    created_files_carry_the_list("n.bru");
}

#[test]
fn qa_created_yml_carries_the_list() {
    created_files_carry_the_list("n.yml");
}

/// A name bru-lang cannot list (a space) is refused rather than written
/// into a file Bruno could no longer parse; the file is left as it was.
#[test]
fn qa_unlistable_name_is_refused_and_file_untouched() {
    let text = format!("{HEAD}settings {{\n  encodeUrl: true\n}}\n");
    let (_dir, mut d) = doc("r.bru", &text);
    d.request.settings.omit_headers = vec!["X Odd".into()];
    assert!(d.save().is_err());
    assert_eq!(fs::read_to_string(d.path()).unwrap(), text);
}

/// YAML: an unrelated edit leaves the sequence's bytes alone; an empty
/// sequence reads as none (normalizeOmitHeaders) and stays on disk; non
/// string items are dropped as filestore drops them.
#[test]
fn qa_yaml_sequences_round_trip() {
    let yml = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x.test\nsettings:\n  encodeUrl: true\n  omitHeaders:\n    - User-Agent\n    - 7\n    - Accept\n";
    let (_dir, mut d) = doc("r.yml", yml);
    assert_eq!(d.request.settings.omit_headers, ["User-Agent", "Accept"]);
    d.request.url = "https://y.test".into();
    let out = save(&mut d);
    assert!(
        out.contains("  omitHeaders:\n    - User-Agent\n    - 7\n    - Accept\n"),
        "{out}"
    );
    let empty = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x.test\nsettings:\n  encodeUrl: true\n  omitHeaders: []\n";
    let (_dir2, mut d2) = doc("e.yml", empty);
    assert!(d2.request.settings.omit_headers.is_empty());
    d2.request.url = "https://y.test".into();
    let out = save(&mut d2);
    assert!(out.contains("omitHeaders: []"), "{out}");
}

/// A request with no settings block (every request this app creates, and
/// older Bruno files) gains the whole block jsonToBru writes (encodeUrl and
/// timeout as read, then the list), and loses nothing else.
#[test]
fn qa_no_settings_block_gains_one() {
    let text = format!("{HEAD}docs {{\n  hello\n}}\n");
    let (_dir, mut d) = doc("r.bru", &text);
    d.request.settings.omit_headers = vec!["User-Agent".into()];
    let out = save(&mut d);
    assert!(out.starts_with(&text), "{out}");
    assert!(
        out.contains(
            "settings {\n  encodeUrl: false\n  timeout: inherit\n  omitHeaders: [\n    User-Agent\n  ]\n}"
        ),
        "{out}"
    );
}

/// bru-lang's list needs `[` and a newline: `omitHeaders: []` on one line is
/// a plain string, not a header named "[]" (bruToJson's Array.isArray check),
/// and adding a name replaces that line with a real list.
#[test]
fn one_line_brackets_are_no_list() {
    for value in ["[]", "[User-Agent]"] {
        let text = format!("{HEAD}settings {{\n  encodeUrl: true\n  omitHeaders: {value}\n}}\n");
        let (_dir, mut d) = doc("r.bru", &text);
        assert!(d.request.settings.omit_headers.is_empty(), "{value}");
        d.request.settings.omit_headers = vec!["Accept".into()];
        let out = save(&mut d);
        assert!(
            out.ends_with("settings {\n  encodeUrl: true\n  omitHeaders: [\n    Accept\n  ]\n}\n"),
            "{out}"
        );
    }
}

/// CRLF files without a settings block gain it with CRLF line ends.
#[test]
fn crlf_file_gains_settings_block() {
    let text = HEAD.replace('\n', "\r\n");
    let (_dir, mut d) = doc("r.bru", &text);
    d.request.settings.omit_headers = vec!["Connection".into()];
    let out = save(&mut d);
    assert!(out.starts_with(&text), "{out}");
    assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
    assert!(
        out.contains("timeout: inherit\r\n  omitHeaders: [\r\n    Connection\r\n  ]\r\n}"),
        "{out:?}"
    );
}

/// YAML writes the names as plain scalars, as filestore's
/// `defaultStringType: 'PLAIN'` does.
#[test]
fn yaml_names_are_plain() {
    let yml = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x.test\nsettings:\n  encodeUrl: true\n";
    let (_dir, mut d) = doc("r.yml", yml);
    d.request.settings.omit_headers = vec!["User-Agent".into(), "Accept-Encoding".into()];
    let out = save(&mut d);
    assert!(out.contains("- User-Agent\n"), "{out}");
    assert!(out.contains("- Accept-Encoding\n"), "{out}");
}

fn param(kind: &str, send_in: &str, name: &str, value: &str, enabled: bool) -> OAuth2Param {
    OAuth2Param {
        kind: kind.into(),
        send_in: send_in.into(),
        name: name.into(),
        value: value.into(),
        enabled,
    }
}

const OAUTH_HEAD: &str = "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x.test\n  body: none\n  auth: oauth2\n}\n\nauth:oauth2 {\n  grant_type: client_credentials\n  access_token_url: https://x.test/token\n}\n";

/// RQ-113: additional parameters read and written as bru-lang's
/// `auth:oauth2:additional_params:*` blocks (jsonToBru order, after the
/// auth block, disabled rows with `~`), and a later edit changes only its
/// own block.
#[test]
fn oauth2_additional_params_in_bru() {
    let text = format!("{OAUTH_HEAD}\ndocs {{\n  hi\n}}\n");
    let (_dir, mut d) = doc("r.bru", &text);
    assert!(d.request.oauth2_params.is_empty());
    d.request.oauth2_params = vec![
        param("refresh", "body", "r", "1", true),
        param("token", "headers", "X-Tenant", "{{tenant}}", true),
        param("token", "body", "audience", "api", false),
        param("token", "queryparams", "", "", true),
    ];
    // Nameless rows are left out and rows read back by kind and placement,
    // so the file reads back as the normalized list.
    d.save().unwrap();
    let out = fs::read_to_string(d.path()).unwrap();
    assert_eq!(
        out,
        format!(
            "{OAUTH_HEAD}\nauth:oauth2:additional_params:access_token_req:headers {{\n  X-Tenant: {{{{tenant}}}}\n}}\n\nauth:oauth2:additional_params:access_token_req:body {{\n  ~audience: api\n}}\n\nauth:oauth2:additional_params:refresh_token_req:body {{\n  r: 1\n}}\n\ndocs {{\n  hi\n}}\n"
        )
    );
    let read = Document::open(d.path()).unwrap().request;
    assert_eq!(
        read.oauth2_params,
        [
            param("token", "headers", "X-Tenant", "{{tenant}}", true),
            param("token", "body", "audience", "api", false),
            param("refresh", "body", "r", "1", true),
        ]
    );
    // Removing the refresh row removes its block only.
    let mut d = Document::open(d.path()).unwrap();
    d.request.oauth2_params.pop();
    let after = save(&mut d);
    assert!(!after.contains("refresh_token_req"), "{after}");
    assert!(
        after.contains("access_token_req:body {\n  ~audience: api\n}\n\ndocs"),
        "{after}"
    );
}

/// The same in OpenCollection YAML: `additionalParameters` groups with
/// name, value and placement, as filestore writes them (no enabled flag).
#[test]
fn oauth2_additional_params_in_yaml() {
    let yml = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x.test\n  auth:\n    type: oauth2\n    flow: client_credentials\n    accessTokenUrl: https://x.test/token\n";
    let (_dir, mut d) = doc("r.yml", yml);
    d.request.oauth2_params = vec![
        param("token", "queryparams", "tenant", "a", true),
        param("refresh", "headers", "X-R", "", true),
    ];
    let out = save(&mut d);
    assert!(
        out.contains("    additionalParameters:\n      accessTokenRequest:\n      - name: tenant\n        value: a\n        placement: query\n      refreshTokenRequest:\n      - name: X-R\n        placement: header\n"),
        "{out}"
    );
    // Read back, then an unrelated edit keeps the group's bytes.
    let mut d = Document::open(d.path()).unwrap();
    assert_eq!(d.request.oauth2_params.len(), 2);
    d.request.url = "https://y.test".into();
    let again = save(&mut d);
    let params = |t: &str| t[t.find("    additionalParameters").unwrap()..].to_owned();
    assert_eq!(params(&again), params(&out));
}
