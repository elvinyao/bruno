//! Fix round 1: where a sync may read a spec from, what it may follow, and
//! what it must keep in files it rewrites.
use super::engine::*;
use super::store::{Consent, Specs};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

fn spec() -> Value {
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Pets", "version": "1.0.0"},
        "paths": {"/pets": {"get": {"tags": ["pets"], "summary": "List pets"}}}
    })
}

struct Fixture {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    root: PathBuf,
    specs: Specs,
    rt: tokio::runtime::Runtime,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let base = bruno_files::paths::canonical(tmp.path()).unwrap();
    let root = base.join("api");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\"\n}",
    )
    .unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    Fixture {
        specs: Specs::new(base.join("specs")),
        _tmp: tmp,
        base,
        root,
        rt,
    }
}

impl Fixture {
    fn fetch(&self, source: &str) -> Fetched {
        fetch_source(self.rt.handle(), &self.specs, &self.root, source)
    }
}

fn refused(f: &Fetched) -> bool {
    matches!(f, Err(e) if e.message == OUTSIDE_COLLECTION)
}

#[test]
fn a_collections_local_source_must_be_a_file_inside_it() {
    let f = fixture();
    let text = serde_json::to_string(&spec()).unwrap();
    let outside = f.base.join("secret.json");
    fs::write(&outside, &text).unwrap();
    fs::write(f.root.join("openapi.json"), &text).unwrap();
    // Inside: read.
    assert!(f.fetch("openapi.json").is_ok());
    assert!(f.fetch("./openapi.json").is_ok());
    // Outside, absolute, UNC and device paths: refused before any read.
    assert!(refused(&f.fetch("../secret.json")));
    assert!(refused(&f.fetch(&outside.to_string_lossy())));
    assert!(refused(&f.fetch(r"\\host\share\openapi.json")));
    assert!(refused(&f.fetch("//host/share/openapi.json")));
    assert!(refused(&f.fetch(r"\\.\NUL")));
    assert!(refused(&f.fetch("C:/Windows/win.ini")));
    assert!(refused(&f.fetch("/dev/zero")));
    // A folder is not a spec.
    fs::create_dir_all(f.root.join("dir")).unwrap();
    assert!(matches!(f.fetch("dir"), Err(e) if e.message.contains("not a regular file")));
    // A file the user chose in this app may be anywhere.
    f.specs
        .confirm(&f.root, &outside.to_string_lossy(), Consent::Chosen)
        .unwrap();
    assert!(f.fetch(&outside.to_string_lossy()).is_ok());
    // Allowing a source in the prompt does not widen where it may be.
    f.specs
        .confirm(&f.root, "../other.json", Consent::Allowed)
        .unwrap();
    fs::write(f.base.join("other.json"), &text).unwrap();
    assert!(refused(&f.fetch("../other.json")));
    // The choice is kept in the app's folder, not in the collection.
    assert!(!fs::read_to_string(f.root.join("bruno.json"))
        .unwrap()
        .contains("secret"));
    assert!(f.specs.dir.join("confirmed-sources.json").is_file());
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_collection_to_a_file_outside_is_refused() {
    let f = fixture();
    let outside = f.base.join("secret.json");
    fs::write(&outside, serde_json::to_string(&spec()).unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, f.root.join("link.json")).unwrap();
    assert!(refused(&f.fetch("link.json")));
    std::os::unix::fs::symlink("/dev/zero", f.root.join("zero.json")).unwrap();
    assert!(refused(&f.fetch("zero.json")));
}

#[test]
fn a_local_spec_is_read_only_up_to_the_cap() {
    let f = fixture();
    let big = fs::File::create(f.root.join("big.json")).unwrap();
    big.set_len(100 * 1024 * 1024 + 1).unwrap();
    drop(big);
    assert!(matches!(f.fetch("big.json"), Err(e) if e.message.contains("too large")));
    fs::remove_file(f.root.join("big.json")).unwrap();
}

#[test]
fn consent_is_per_collection_and_per_source() {
    let f = fixture();
    let url = "http://127.0.0.1:9/openapi.json";
    assert_eq!(f.specs.consent(&f.root, url), None);
    f.specs.confirm(&f.root, url, Consent::Allowed).unwrap();
    assert_eq!(f.specs.consent(&f.root, url), Some(Consent::Allowed));
    assert_eq!(f.specs.consent(&f.base.join("other"), url), None);
    assert_eq!(f.specs.consent(&f.root, "http://127.0.0.1:9/x.json"), None);
    // A later choice made in the app is the stronger one and stays.
    f.specs.confirm(&f.root, url, Consent::Chosen).unwrap();
    f.specs.confirm(&f.root, url, Consent::Allowed).unwrap();
    assert_eq!(f.specs.consent(&f.root, url), Some(Consent::Chosen));
    // A local file is matched by where it is, however it is spelled.
    f.specs
        .confirm(&f.root, "specs/../openapi.json", Consent::Allowed)
        .unwrap();
    assert_eq!(
        f.specs.consent(&f.root, "openapi.json"),
        Some(Consent::Allowed)
    );
}

/// A server that redirects `/r/N` to `/r/N-1` (to `target` at 0), and
/// serves the spec at `/spec`.
fn redirector(target: &'static str) -> (String, std::sync::Arc<std::sync::Mutex<usize>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = std::sync::Arc::new(std::sync::Mutex::new(0));
    let seen = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            *seen.lock().unwrap() += 1;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let line = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let path = path.split('?').next().unwrap_or("").to_owned();
            let reply = if let Some(n) = path.strip_prefix("/r/") {
                let n: usize = n.parse().unwrap_or(0);
                let next = if n == 0 {
                    target.to_owned()
                } else {
                    format!("/r/{}", n - 1)
                };
                format!("HTTP/1.1 302 Found\r\nLocation: {next}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            } else {
                let body = serde_json::to_string(&spec()).unwrap();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            };
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}"), hits)
}

#[test]
fn a_spec_url_follows_at_most_five_redirects() {
    let f = fixture();
    let (base, hits) = redirector("/spec");
    // Five redirects, then the spec.
    assert!(f.fetch(&format!("{base}/r/4")).is_ok());
    assert_eq!(*hits.lock().unwrap(), 6);
    let r = f.fetch(&format!("{base}/r/5"));
    assert!(r.is_err(), "{r:?}");
}

/// A request file with literal OAuth 2 secrets, as Bruno writes them (the
/// native app itself saves them only as variables).
fn literal_oauth2_file(path: &std::path::Path, password: &str, secret: &str) {
    fs::write(
        path,
        format!(
            "meta {{\n  name: List pets\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: https://pets.test/pets\n  body: none\n  auth: oauth2\n}}\n\nauth:oauth2 {{\n  grant_type: password\n  access_token_url: https://auth.test/token\n  refresh_token_url: \n  username: me\n  password: {password}\n  client_id: app\n  client_secret: {secret}\n  scope: \n  credentials_placement: body\n  credentials_id: credentials\n  token_placement: header\n  token_header_prefix: Bearer\n  auto_fetch_token: true\n  auto_refresh_token: false\n}}\n"
        ),
    )
    .unwrap();
}

fn auth_value(path: &std::path::Path, name: &str) -> String {
    bruno_files::Document::open(path)
        .unwrap()
        .request
        .auth
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.value.clone())
        .unwrap_or_default()
}

#[test]
fn a_sync_keeps_literal_oauth2_secrets_of_existing_files() {
    let f = fixture();
    {
        let ext = "bru";
        let path = f.root.join(format!("List pets.{ext}"));
        literal_oauth2_file(&path, "hunter2", "s3cret");
        let doc = bruno_files::Document::open(&path).unwrap();
        // The file's own auth merged back (the sync keeps the request's auth).
        let mut merged = super::engine::item_of(&doc.request);
        merged["request"]["docs"] = "Lists the pets.".into();
        let notes = write_merged(&path, &merged).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(auth_value(&path, "password"), "hunter2", "{ext}");
        assert_eq!(auth_value(&path, "client_secret"), "s3cret", "{ext}");
        assert_eq!(
            bruno_files::Document::open(&path).unwrap().request.docs,
            "Lists the pets."
        );
        // A merged auth of the same mode with the values left empty keeps
        // the file's values.
        let mut blank = merged.clone();
        blank["request"]["auth"]["oauth2"]["password"] = "".into();
        blank["request"]["auth"]["oauth2"]["clientSecret"] = "".into();
        write_merged(&path, &blank).unwrap();
        assert_eq!(auth_value(&path, "password"), "hunter2", "{ext}");
        assert_eq!(auth_value(&path, "client_secret"), "s3cret", "{ext}");
    }
    // An import still leaves a literal secret out (D5).
    let path = f.root.join("List pets.bru");
    let item = super::engine::item_of(&bruno_files::Document::open(&path).unwrap().request);
    let (r, notes) =
        crate::transfer::write::request_of(&item, crate::transfer::write::FileFormat::Bru);
    assert!(r
        .auth
        .iter()
        .any(|f| f.name == "password" && f.value.is_empty()));
    assert_eq!(notes.len(), 2, "{notes:?}");
}

#[test]
fn what_a_sync_write_could_not_carry_is_reported() {
    let f = fixture();
    let path = f.root.join("List pets.bru");
    literal_oauth2_file(&path, "p", "s");
    let mut merged = super::engine::item_of(&bruno_files::Document::open(&path).unwrap().request);
    merged["request"]["auth"] = json!({"mode": "kerberos"});
    let notes = write_merged(&path, &merged).unwrap();
    assert_eq!(
        notes,
        vec!["authentication mode kerberos is not supported and was set to none".to_owned()]
    );
}

#[cfg(unix)]
#[test]
fn a_tag_folder_that_is_a_link_is_never_written_into() {
    let f = fixture();
    let outside = f.base.join("outside");
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, f.root.join("pets")).unwrap();
    assert!(ensure_tag_folder(&f.root, "pets", false).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    // A folder file that is a link is not written through either.
    fs::create_dir_all(f.root.join("owners")).unwrap();
    let target = f.base.join("target.bru");
    std::os::unix::fs::symlink(&target, f.root.join("owners").join("folder.bru")).unwrap();
    // The folder exists, so no folder file is made; a new one would be
    // created without following the link.
    assert!(ensure_tag_folder(&f.root, "owners", false).is_ok());
    assert!(!target.exists());
    fs::remove_dir_all(f.root.join("owners")).unwrap();
    let made = ensure_tag_folder(&f.root, "owners", false).unwrap();
    assert!(made.join("folder.bru").is_file());
}

#[test]
fn long_names_are_cut_by_bytes_not_characters() {
    let f = fixture();
    // 200 characters, 600 bytes.
    let name: String = "猫".repeat(200);
    let item =
        json!({"type": "http", "name": name, "request": {"method": "GET", "url": "http://x/pets"}});
    let path = create_request(&f.root, &item, false).unwrap();
    let file = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(file.len() <= MAX_NAME_BYTES, "{}", file.len());
    assert!(file.ends_with(".bru"));
    let folder = ensure_tag_folder(&f.root, &name, false).unwrap();
    let dir = folder.file_name().unwrap().to_string_lossy().into_owned();
    assert!(dir.len() <= MAX_NAME_BYTES && dir.starts_with('猫'));
    assert_eq!(truncate_bytes("aé", 2), "a");
}
