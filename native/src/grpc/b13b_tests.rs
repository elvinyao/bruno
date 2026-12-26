//! B13b: the gRPC Timeline tab and the response layout toggle.
use super::response::{Response, Tab};
use super::wire::Output;
use crate::response::events::Kind;
use std::time::Duration;

#[test]
fn calls_fill_the_timeline_and_clearing_keeps_it() {
    let mut r = Response::started(true);
    r.output(Output::Headers(vec![("x-a".into(), "1".into())]));
    r.output(Output::Message(1, "{\n  \"a\": 1\n}".into()));
    r.stream_ended();
    r.finish(Ok(()), Duration::from_millis(5));
    let kinds: Vec<Kind> = r.timeline.events.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Metadata, Kind::Response, Kind::End, Kind::Status]
    );
    assert_eq!(r.timeline.events[3].badge.as_deref(), Some("0 OK"));
    // A new call and a cleared response keep the events and the layout.
    r.vertical = true;
    r.tab = Tab::Timeline;
    let mut next = r.carry(Response::started(false));
    assert_eq!(next.timeline.events.len(), 4);
    assert!(next.vertical);
    assert_eq!(next.tab, Tab::Timeline);
    next.finish(
        Err(tonic::Status::cancelled("Cancelled").into()),
        Duration::from_millis(1),
    );
    next.finish(
        Err(tonic::Status::invalid_argument("bad").into()),
        Duration::from_millis(1),
    );
    let kinds: Vec<Kind> = next.timeline.events.iter().map(|e| e.kind).collect();
    assert_eq!(&kinds[4..], [Kind::Cancel, Kind::Error]);
    assert_eq!(
        next.timeline.events[5].badge.as_deref(),
        Some("3 Invalid Argument")
    );
    next.timeline.clear();
    assert!(next.timeline.is_empty());
}

#[test]
fn timeline_tab_draws_headless() {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut r = Response::started(false);
    for i in 0..600 {
        r.output(Output::Message(i, format!("{{\"ü\": {i}}}")));
    }
    assert_eq!(r.timeline.events.len(), crate::response::events::MAX_EVENTS);
    r.tab = Tab::Timeline;
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                r.show(ui);
            });
        });
    }
}

#[test]
fn methods_are_kept_per_url_and_proto() {
    use super::cache;
    use super::wire::Method;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("a.proto"),
        "syntax = \"proto3\";\npackage p;\nmessage M { string s = 1; }\nservice S { rpc Get(M) returns (M); rpc Stream(stream M) returns (M); }\n",
    )
    .unwrap();
    let pool = protox::Compiler::new([dir.path()])
        .unwrap()
        .open_files(["a.proto"])
        .unwrap()
        .descriptor_pool();
    let methods: Vec<Method> = pool
        .services()
        .flat_map(|s| s.methods().map(Method::new).collect::<Vec<_>>())
        .collect();
    let key = cache::key(true, " grpc://h:1 ", "", None).unwrap();
    assert_eq!(key, cache::key(true, "grpc://h:1", "", None).unwrap());
    assert_ne!(
        cache::key(false, "", "a.proto", Some(dir.path())),
        cache::key(false, "", "a.proto", None)
    );
    assert_eq!(cache::key(true, "  ", "", None), None);
    let store = dir.path().join("cache");
    cache::save(&store, &key, &methods).unwrap();
    let back = cache::load(&store, &key).unwrap();
    let paths: Vec<&str> = back.iter().map(|m| m.path.as_str()).collect();
    assert_eq!(paths, ["/p.S/Get", "/p.S/Stream"]);
    assert!(back[1].descriptor.is_client_streaming());
    assert!(cache::load(&store, "other").is_none());
    // A broken file is dropped.
    let broken = cache::key(true, "grpc://broken", "", None).unwrap();
    cache::save(&store, &broken, &methods).unwrap();
    assert!(cache::load(&store, &broken).is_some());
    // Only the broken key's file: which file `read_dir` lists first
    // differs between file systems.
    let broken_file = cache::file(&store, &broken);
    assert_ne!(broken_file, cache::file(&store, &key));
    std::fs::write(&broken_file, b"\xff\xff\xff").unwrap();
    assert!(cache::load(&store, &broken).is_none());
    assert!(!broken_file.exists());
    assert_eq!(cache::load(&store, &key).unwrap().len(), 2);

    // `restore`: the cached methods only while they hold the saved method.
    assert_eq!(cache::restore(&store, &key, "/p.S/Get").unwrap().len(), 2);
    assert_eq!(cache::restore(&store, &key, "").unwrap().len(), 2);
    assert!(cache::restore(&store, &key, "/p.S/Gone").is_none());

    // A reopened request reads the cache off the UI thread, keyed by the
    // interpolated URL: each environment has its own slot.
    let root = dir.path().join("coll");
    std::fs::create_dir_all(root.join("environments")).unwrap();
    std::fs::write(
        root.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"c\",\"type\":\"collection\"}",
    )
    .unwrap();
    for (env, host) in [("a", "grpc://h:1"), ("b", "grpc://127.0.0.1:1")] {
        std::fs::write(
            root.join(format!("environments/{env}.bru")),
            format!("vars {{\n  host: {host}\n}}\n"),
        )
        .unwrap();
    }
    cache::set_dir(Some(store.clone()));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    let open = |env: &str| {
        let mut ws = super::Workspace::default();
        ws.doc.request.url = "{{host}}".into();
        let collection = super::collection::Collection {
            root: Some(root.clone()),
            path: None,
            selection: crate::workspace::Selection {
                environment: Some(format!("{env}.bru")),
                ..Default::default()
            },
            tokens: None,
        };
        ws.reflect(&rt, collection, false);
        for _ in 0..400 {
            let _ = ctx.run(Default::default(), |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| ws.poll_for_test(ui));
            });
            if ws.job.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        ws
    };
    // Environment a: `{{host}}` is grpc://h:1, which the cache holds.
    let ws = open("a");
    assert_eq!(ws.methods.len(), 2);
    assert!(ws.reflection);
    // Environment b: another server, not cached; reflection fails there
    // (nothing listens) instead of showing a's methods.
    let ws = open("b");
    assert!(ws.methods.is_empty());
    assert!(!ws.error.is_empty());
    cache::set_dir(None);
}
