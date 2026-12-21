//! QA B13b: the on-disk schema cache: what it keeps, size cap, broken
//! files, and that nothing of the request (headers, tokens) goes in.
use super::cache;
use super::Schema;

const INTROSPECTION_SDL: &str = "type Query { me: String }";

#[test]
fn cache_holds_only_the_reply_body_under_a_hashed_name() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = "https://api.example.com/graphql?api_key=SECRET123";
    let schema = Schema::from_file(INTROSPECTION_SDL).unwrap();
    let raw = schema.raw.clone().unwrap();
    cache::save(dir.path(), endpoint, &raw).unwrap();
    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "no temp file left: {files:?}");
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        !name.contains("SECRET") && !name.contains("example"),
        "{name}"
    );
    let stored = std::fs::read_to_string(&files[0]).unwrap();
    assert_eq!(stored, INTROSPECTION_SDL);
    assert_eq!(
        cache::load(dir.path(), endpoint).as_deref(),
        Some(INTROSPECTION_SDL)
    );
}

#[test]
fn introspection_cache_is_the_body_alone() {
    // An introspection reply parsed the way the panel gets it.
    let body = br#"{"data":{"__schema":{"queryType":{"name":"Query"},"mutationType":null,"subscriptionType":null,"types":[{"kind":"OBJECT","name":"Query","fields":[{"name":"me","args":[],"type":{"kind":"SCALAR","name":"String","ofType":null},"isDeprecated":false}],"interfaces":[]},{"kind":"SCALAR","name":"String"}],"directives":[]}}}"#;
    let schema = Schema::parse(200, body).unwrap();
    let raw = schema.raw.unwrap();
    assert_eq!(raw.as_bytes(), body.as_slice());
    // Read back from the cache it is the same schema.
    let again = Schema::from_file(&raw).unwrap();
    assert!(again.get("Query").is_some());
}

#[test]
fn oversized_and_broken_files_are_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = "https://e.com/graphql";
    std::fs::create_dir_all(dir.path()).unwrap();
    // Over the cap (a sparse file, so the test stays cheap).
    let file = std::fs::File::create(cache::file(dir.path(), endpoint)).unwrap();
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    drop(file);
    assert_eq!(cache::load(dir.path(), endpoint), None);
    // Not UTF-8.
    std::fs::write(cache::file(dir.path(), endpoint), b"\xff\xfe{").unwrap();
    assert_eq!(cache::load(dir.path(), endpoint), None);
    // A directory where the file should be.
    let other = "https://e.com/other";
    std::fs::create_dir_all(cache::file(dir.path(), other)).unwrap();
    assert_eq!(cache::load(dir.path(), other), None);
    assert!(cache::save(dir.path(), other, "x").is_err());
    // Nothing cached for a blank URL, and saving there writes nothing.
    cache::save(dir.path(), "  ", "x").unwrap();
    assert_eq!(cache::load(dir.path(), "  "), None);
    // A schema text over the cap is not written.
    let big = "#".repeat(64 * 1024 * 1024 + 1);
    cache::save(dir.path(), "https://e.com/big", &big).unwrap();
    assert!(!cache::file(dir.path(), "https://e.com/big").exists());
    // Forgetting a missing file is fine.
    cache::forget(dir.path(), "https://nowhere");
}

/// Bruno removes a cached schema that no longer reads; a cache file that
/// is not UTF-8 is never parsed, so it is never removed.
#[test]
fn unreadable_cache_files_are_removed() {
    use super::Panel;
    use bruno_files::Request;
    let dir = tempfile::tempdir().unwrap();
    let url = "https://e.com/notutf8";
    std::fs::write(cache::file(dir.path(), url), b"\xff\xfe{").unwrap();
    cache::set_dir(Some(dir.path().to_owned()));
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut req = Request {
        url: url.into(),
        body_type: "graphql".into(),
        ..Default::default()
    };
    let mut panel = Panel::default();
    let mut gone = false;
    for _ in 0..100 {
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| panel.toolbar(ui, &mut req, false));
            });
        });
        if !cache::file(dir.path(), url).exists() {
            gone = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cache::set_dir(None);
    assert!(gone);
}

/// An introspection reply is cached under the URL it was fetched for,
/// and one that arrives after the URL changed is dropped.
#[test]
fn stale_introspection_is_dropped_and_cached_under_its_url() {
    use super::Panel;
    use bruno_files::Request;
    let dir = tempfile::tempdir().unwrap();
    cache::set_dir(Some(dir.path().to_owned()));
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut panel = Panel::default();
    let mut req = Request {
        url: "https://e.com/a".into(),
        body_type: "graphql".into(),
        ..Default::default()
    };
    let draw = |panel: &mut Panel, req: &mut Request| {
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| panel.toolbar(ui, req, false));
            });
        });
    };
    draw(&mut panel, &mut req);
    panel.request_fetch_for_test();
    assert!(panel.take_fetch());
    // The URL changes while the introspection runs: its reply is dropped.
    req.url = "https://e.com/b".into();
    draw(&mut panel, &mut req);
    panel.loaded(Ok(super::Schema::from_file(INTROSPECTION_SDL).unwrap()));
    assert!(!panel.has_schema_for_test());
    assert!(!panel.loading_for_test());
    // A reply for the current URL is kept and cached under it.
    panel.request_fetch_for_test();
    assert!(panel.take_fetch());
    panel.loaded(Ok(super::Schema::from_file(INTROSPECTION_SDL).unwrap()));
    assert!(panel.has_schema_for_test());
    let file = cache::file(dir.path(), "https://e.com/b");
    for _ in 0..200 {
        if file.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    cache::set_dir(None);
    assert!(file.exists());
    assert!(!cache::file(dir.path(), "https://e.com/a").exists());
}
