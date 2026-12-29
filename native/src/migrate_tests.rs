use super::*;

/// A bru collection like Bruno's e2e `migrate-to-yml` fixture, plus a
/// gRPC and a WebSocket request, an ignored folder and a stray file.
pub(crate) fn bru_collection(dir: &Path) -> PathBuf {
    let root = dir.join("api");
    let w = |rel: &str, text: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    w(
        "bruno.json",
        r#"{
  "version": "1",
  "name": "api",
  "type": "collection",
  "collectionVersion": "2.1",
  "ignore": ["node_modules", ".git", "skipme"],
  "presets": {"requestType": "http", "requestUrl": "http://localhost"}
}"#,
    );
    w(
        "collection.bru",
        "headers {\n  X-All: 1\n}\n\nscript:pre-request {\n  await bru.runRequest(\"api/get-users.bru\");\n}\n\ndocs {\n  Collection docs\n}\n",
    );
    w(
        "ping.bru",
        "meta {\n  name: Ping\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{base}}/ping\n  body: none\n  auth: none\n}\n",
    );
    w(
        "post-json.bru",
        "meta {\n  name: Post JSON\n  type: http\n  seq: 2\n}\n\npost {\n  url: {{base}}/echo\n  body: json\n  auth: inherit\n}\n\nheaders {\n  Content-Type: application/json\n}\n\nbody:json {\n  {\"a\": 1}\n}\n\ntests {\n  test(\"ok\", () => {});\n}\n",
    );
    w(
        "api/folder.bru",
        "meta {\n  name: Api\n  seq: 3\n}\n\nheaders {\n  X-Folder: yes\n}\n",
    );
    w(
        "api/get-users.bru",
        "meta {\n  name: Get users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{base}}/users\n  body: none\n  auth: none\n}\n\nparams:query {\n  page: 1\n}\n",
    );
    w(
        "live.bru",
        "meta {\n  name: Live\n  type: ws\n  seq: 5\n}\n\nws {\n  url: ws://localhost:1/live\n  body: ws\n  auth: inherit\n}\n\nbody:ws {\n  name: message 1\n  type: json\n  content: '''\n    {}\n  '''\n}\n",
    );
    w(
        "hello.bru",
        "meta {\n  name: Hello\n  type: grpc\n  seq: 6\n}\n\ngrpc {\n  url: localhost:50051\n  method: /hello.Greeter/SayHello\n  body: grpc\n  auth: inherit\n}\n\nbody:grpc {\n  name: message 1\n  content: '''\n    {}\n  '''\n}\n",
    );
    w(
        "environments/Local.bru",
        "vars {\n  base: http://localhost:3000\n}\nvars:secret [\n  token\n]\n",
    );
    w(
        "environments/Production.bru",
        "vars {\n  base: https://api\n}\n",
    );
    w("skipme/old.bru", "not a request");
    w("notes.txt", "keep me");
    root
}

fn run(root: &Path) -> (Result<Migrated>, Vec<String>) {
    let backups = tempfile::tempdir().unwrap();
    let reports = Reports::default();
    let result = migrate(root, backups.path(), &Control::default(), &reports);
    // The backup copy is gone once the run ends.
    assert_eq!(
        fs::read_dir(backups.path())
            .map(|d| d.count())
            .unwrap_or_default(),
        0
    );
    let reports = reports.lock().unwrap().clone();
    (result, reports)
}

/// Every file under `root`, relative, with its bytes.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[test]
fn every_file_converts_and_reads_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    let before = snapshot(&root);
    let (result, reports) = run(&root);
    let migrated = result.unwrap();
    assert!(reports.is_empty());
    let after = snapshot(&root);
    let names: Vec<&str> = after.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "api/folder.yml",
            "api/get-users.yml",
            "environments/Local.yml",
            "environments/Production.yml",
            "hello.yml",
            "live.yml",
            "notes.txt",
            "opencollection.yml",
            "ping.yml",
            "post-json.yml",
            "skipme/old.bru",
        ]
    );
    // Files the migration does not own keep their bytes.
    assert_eq!(after["notes.txt"], before["notes.txt"]);
    assert_eq!(after["skipme/old.bru"], before["skipme/old.bru"]);
    assert_eq!(migrated.len(), 8);
    assert_eq!(
        migrated[&root.join("api/folder.bru")],
        root.join("api/folder.yml")
    );
    // Each request reads back as the .bru one did.
    for (bru, yml) in [
        ("ping.bru", "ping.yml"),
        ("post-json.bru", "post-json.yml"),
        ("api/get-users.bru", "api/get-users.yml"),
    ] {
        let a = bruno_files::parse_request(
            Path::new("a.bru"),
            std::str::from_utf8(&before[bru]).unwrap(),
        )
        .unwrap();
        let b = bruno_files::parse_request(
            Path::new("a.yml"),
            std::str::from_utf8(&after[yml]).unwrap(),
        )
        .unwrap();
        assert_eq!(a.name, b.name);
        assert_eq!(a.url, b.url);
        assert_eq!(a.method, b.method);
        assert_eq!(a.headers, b.headers);
        assert_eq!(a.params, b.params);
        assert_eq!(a.body, b.body);
        assert_eq!(a.tests, b.tests);
        // An unchanged save writes the same bytes.
        let mut doc = bruno_files::Document::open(&root.join(yml)).unwrap();
        doc.save().unwrap();
        assert_eq!(fs::read(root.join(yml)).unwrap(), after[yml]);
    }
    let ws = String::from_utf8(after["live.yml"].clone()).unwrap();
    assert!(
        ws.contains("type: websocket") && ws.contains("seq: 5"),
        "{ws}"
    );
    let grpc = String::from_utf8(after["hello.yml"].clone()).unwrap();
    assert!(
        grpc.contains("type: grpc") && grpc.contains("seq: 6"),
        "{grpc}"
    );
    assert!(grpc.contains("/hello.Greeter/SayHello"), "{grpc}");
    // The collection: settings from bruno.json, the collection.bru layer.
    let oc = String::from_utf8(after["opencollection.yml"].clone()).unwrap();
    assert!(oc.starts_with("opencollection: 1.0.0\n"), "{oc}");
    let config = crate::collconfig::read(&root).unwrap();
    assert_eq!(config.version, "2.1");
    assert_eq!(config.ignore, ["node_modules", ".git", "skipme"]);
    assert_eq!(config.presets.request_url, "http://localhost");
    let scope = bruno_files::read_collection(&root).unwrap();
    assert_eq!(scope.headers[0].name, "X-All");
    assert_eq!(scope.docs, "Collection docs");
    assert_eq!(scope.pre_script, "await bru.runRequest(\"api/get-users\");");
    let folder = bruno_files::read_scope(&root.join("api/folder.yml")).unwrap();
    assert_eq!(folder.headers[0].value, "yes");
    let local =
        bruno_files::read_environment_with_secrets(&root.join("environments/Local.yml")).unwrap();
    assert_eq!(local.0[0].value, "http://localhost:3000");
    assert_eq!(local.1, ["token"]);
    // The tree reads the same names and order.
    let tree = crate::workspace::Tree::scan(&root).unwrap();
    let titles: Vec<&str> = tree.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Api", "Get users", "Ping", "Post JSON", "Live", "Hello"]
    );
    // Migrating again is refused.
    let (again, _) = run(&root);
    assert!(again
        .unwrap_err()
        .to_string()
        .contains("already in YML format"));
}

#[test]
fn a_file_that_fails_to_convert_aborts_with_nothing_changed() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    fs::write(
        root.join("broken.bru"),
        "meta {\n  name: X\n  type: http\n}\n\nmystery {\n}\n",
    )
    .unwrap();
    let before = snapshot(&root);
    let (result, _) = run(&root);
    let error = result.unwrap_err().to_string();
    assert!(
        error.starts_with("Migration aborted — 1 file(s) failed to parse:\n"),
        "{error}"
    );
    assert!(error.contains("broken.bru"), "{error}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn an_existing_yml_file_aborts_before_anything_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    fs::write(root.join("ping.yml"), "mine").unwrap();
    let before = snapshot(&root);
    let (result, _) = run(&root);
    let error = result.unwrap_err().to_string();
    assert!(
        error.starts_with("Migration aborted — target yml file(s) already exist:\n"),
        "{error}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_cancel_at_any_point_restores_the_collection() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    let before = snapshot(&root);
    let control = Control {
        file_delay: Some(std::time::Duration::from_millis(1)),
        ..Default::default()
    };
    control.cancel.store(true, Ordering::SeqCst);
    let backups = tempfile::tempdir().unwrap();
    let error = migrate(&root, backups.path(), &control, &Reports::default()).unwrap_err();
    assert!(was_cancelled(&error));
    assert_eq!(snapshot(&root), before);
    // A cancel while writing the yml files, and while removing the bru
    // files: everything is put back.
    for at in [
        (Phase::Parsing, 3),
        (Phase::Writing, 4),
        (Phase::Finalizing, 1),
        (Phase::Finalizing, 6),
    ] {
        let control = Control {
            cancel_after: Some(at),
            ..Default::default()
        };
        let error = migrate(&root, backups.path(), &control, &Reports::default()).unwrap_err();
        assert!(was_cancelled(&error), "{at:?}: {error}");
        assert_eq!(snapshot(&root), before, "{at:?}");
        assert_eq!(fs::read_dir(backups.path()).unwrap().count(), 0, "{at:?}");
    }
}

#[test]
fn a_collection_without_bruno_json_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (result, _) = run(dir.path());
    assert!(result.is_err());
}

/// Copy a folder of test data into `to`.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn bruno_s_own_migration_fixture_converts_with_its_e2e_expectations() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("collection");
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/migrate_testdata/js-fixture"),
        &root,
    );
    let (result, _) = run(&root);
    result.unwrap();
    let read = |rel: &str| fs::read_to_string(root.join(rel)).unwrap();
    // migrate-to-yml.spec.ts's checks.
    let oc = read("opencollection.yml");
    assert!(
        oc.contains("opencollection") && oc.contains("migration-test"),
        "{oc}"
    );
    assert!(oc.contains("version: v9.9.9"), "{oc}");
    assert!(oc.contains("X-Collection-Header"), "{oc}");
    let ping = read("ping.yml");
    assert!(
        ping.contains("ping") && ping.contains("/ping") && ping.contains("GET"),
        "{ping}"
    );
    let post = read("post-json.yml");
    assert!(
        post.contains("post-json") && post.contains("POST"),
        "{post}"
    );
    assert!(post.contains("hello from migration test"), "{post}");
    let folder = read("api/folder.yml");
    assert!(
        folder.contains("api") && folder.contains("X-Folder-Header"),
        "{folder}"
    );
    let local = read("environments/Local.yml");
    assert!(
        local.contains("host") && local.contains("http://localhost:8081"),
        "{local}"
    );
    let prod = read("environments/Production.yml");
    assert!(
        prod.contains("host") && prod.contains("https://api.example.com"),
        "{prod}"
    );
    for rel in ["bruno.json", "collection.bru", "ping.bru", "api/folder.bru"] {
        assert!(!root.join(rel).exists(), "{rel}");
    }
    if std::env::var_os("B22_PRINT").is_some() {
        for rel in [
            "opencollection.yml",
            "ping.yml",
            "post-json.yml",
            "api/folder.yml",
            "environments/Local.yml",
        ] {
            eprintln!("== {rel}\n{}", read(rel));
        }
    }
}

// ---------------------------------------------------------------------
// B22 rework: permissions, unrestorable files, panics, the recovery
// marker, the cancel's error type and nested collections.
// ---------------------------------------------------------------------

fn files_of(root: &Path) -> BTreeMap<String, Vec<u8>> {
    snapshot(root)
}

fn backups_left(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

#[test]
fn rework_a_panic_midway_is_rolled_back_like_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    let before = files_of(&root);
    let backups = tempfile::tempdir().unwrap();
    for at in [
        (Phase::Parsing, 2),
        (Phase::Writing, 3),
        (Phase::Finalizing, 4),
    ] {
        let control = Control {
            panic_after: Some(at),
            ..Default::default()
        };
        let reports = Reports::default();
        let error = migrate(&root, backups.path(), &control, &reports).unwrap_err();
        assert!(
            format!("{error:#}").contains("internal error"),
            "{at:?}: {error:#}"
        );
        assert!(!was_cancelled(&error));
        assert_eq!(files_of(&root), before, "{at:?}");
        assert!(backups_left(backups.path()).is_empty(), "{at:?}");
        assert!(!is_running(&root));
    }
}

#[test]
fn rework_an_original_that_cannot_be_restored_keeps_its_yml_and_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    let ping = root.join("ping.bru");
    let before = fs::read(&ping).unwrap();
    let backups = tempfile::tempdir().unwrap();
    // The last removal but one (the last one's report ends the run).
    let control = Control {
        cancel_after: Some((Phase::Finalizing, 9)),
        fail_restore: Some(ping.clone()),
        ..Default::default()
    };
    let reports = Reports::default();
    let error = migrate(&root, backups.path(), &control, &reports).unwrap_err();
    assert!(was_cancelled(&error), "{error:#}");
    let reports = reports.lock().unwrap().clone();
    assert!(
        reports
            .iter()
            .any(|r| r.contains("ping.bru") && r.contains("could not be restored")),
        "{reports:?}"
    );
    assert!(
        reports
            .iter()
            .any(|r| r.contains("ping.yml") && r.contains("is kept")),
        "{reports:?}"
    );
    // Its converted file stays, the others are gone; every other original
    // is back.
    assert!(root.join("ping.yml").is_file());
    assert!(!root.join("post-json.yml").exists());
    assert!(root.join("post-json.bru").is_file());
    assert!(root.join("bruno.json").is_file());
    // The backup (with the copy) and the marker stay.
    let left = backups_left(backups.path());
    let copy = left
        .iter()
        .find(|p| p.is_dir())
        .expect("the backup folder is kept")
        .join("ping.bru");
    assert_eq!(fs::read(copy).unwrap(), before);
    assert!(left
        .iter()
        .any(|p| p.extension().is_some_and(|e| e == "json")));
    // A new migration waits for the recovery, which then restores it.
    let again = migrate(
        &root,
        backups.path(),
        &Control::default(),
        &Reports::default(),
    );
    assert!(format!("{:#}", again.unwrap_err()).contains("did not finish"));
    let messages = recover(&root, backups.path());
    assert!(messages[0].contains("interrupted"), "{messages:?}");
    assert_eq!(fs::read(&ping).unwrap(), before);
    assert!(!root.join("ping.yml").exists());
    assert!(backups_left(backups.path()).is_empty());
}

#[test]
fn rework_an_interrupted_migration_is_restored_from_its_backup() {
    for at in [
        (Phase::Writing, 1),
        (Phase::Writing, 9),
        (Phase::Finalizing, 1),
        (Phase::Finalizing, 7),
        // The last removal's report ends the run, so the last halt is
        // one before it.
        (Phase::Finalizing, 9),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = bru_collection(dir.path());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root.join("ping.bru"), fs::Permissions::from_mode(0o640)).unwrap();
        }
        let before = files_of(&root);
        let backups = tempfile::tempdir().unwrap();
        // A crash or power loss: the run stops with nothing rolled back.
        let control = Control {
            halt_after: Some(at),
            ..Default::default()
        };
        assert!(migrate(&root, backups.path(), &control, &Reports::default()).is_err());
        assert_ne!(files_of(&root), before, "{at:?}: the halt left changes");
        assert!(
            !backups_left(backups.path()).is_empty(),
            "{at:?}: no marker"
        );
        // The next open finds the marker and restores the collection.
        let messages = recover(&root, backups.path());
        assert_eq!(messages.len(), 1, "{at:?}: {messages:?}");
        assert!(messages[0].contains("restored from its backup"));
        assert_eq!(files_of(&root), before, "{at:?}");
        assert!(backups_left(backups.path()).is_empty(), "{at:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(root.join("ping.bru"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o640, "{at:?}");
        }
        // Nothing more to do the next time, and it migrates again.
        assert!(recover(&root, backups.path()).is_empty());
        let (result, reports) = run(&root);
        result.unwrap();
        assert!(reports.is_empty());
    }
}

#[test]
fn rework_recovery_keeps_a_yml_file_changed_since_the_crash() {
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    let backups = tempfile::tempdir().unwrap();
    let control = Control {
        halt_after: Some((Phase::Writing, 9)),
        ..Default::default()
    };
    assert!(migrate(&root, backups.path(), &control, &Reports::default()).is_err());
    fs::write(root.join("ping.yml"), "edited after the crash").unwrap();
    let messages = recover(&root, backups.path());
    assert!(
        messages
            .iter()
            .any(|m| m.contains("ping.yml") && m.contains("kept")),
        "{messages:?}"
    );
    assert_eq!(
        fs::read_to_string(root.join("ping.yml")).unwrap(),
        "edited after the crash"
    );
    assert!(!root.join("post-json.yml").exists());
    assert!(root.join("ping.bru").is_file());
}

#[test]
fn rework_the_cancel_is_told_by_its_error_type_not_its_text() {
    assert!(was_cancelled(&anyhow::Error::from(Cancelled)));
    assert!(was_cancelled(
        &anyhow::Error::from(Cancelled).context("while writing")
    ));
    assert!(!was_cancelled(&anyhow::anyhow!("Migration cancelled")));
    assert!(!was_cancelled(&anyhow::anyhow!(
        "x.bru: a block named migration cancelled"
    )));
}

#[test]
fn rework_a_nested_collection_is_walked_into_as_bruno_does() {
    // collectBruFilesForMigration does not stop at a sub-folder holding a
    // bruno.json of its own: its requests convert too, its bruno.json and
    // other files stay.
    let dir = tempfile::tempdir().unwrap();
    let root = bru_collection(dir.path());
    let nested = root.join("inner");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        nested.join("bruno.json"),
        r#"{"version":"1","name":"inner","type":"collection"}"#,
    )
    .unwrap();
    fs::write(
        nested.join("req.bru"),
        "meta {\n  name: Inner\n  type: http\n  seq: 1\n}\n\nget {\n  url: http://h/inner\n  body: none\n  auth: none\n}\n",
    )
    .unwrap();
    let (result, _) = run(&root);
    let migrated = result.unwrap();
    assert_eq!(
        migrated.get(&nested.join("req.bru")),
        Some(&nested.join("req.yml"))
    );
    assert!(nested.join("req.yml").is_file());
    assert!(!nested.join("req.bru").exists());
    assert!(nested.join("bruno.json").is_file());
}
