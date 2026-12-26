//! B15c: the Install packages step. No test runs npm: the runs below use
//! a small shell script in place of npm's CLI.
use super::npminstall::*;
use serde_json::json;
use std::fs;
// Only the Unix runs (a shell script stands in for npm) use these.
#[cfg(unix)]
use std::{path::Path, time::Duration};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn package_names_follow_is_valid_npm_package_name() {
    for good in ["lodash", "@scope/pkg", "uuid.v4", "a_b-c", "Moment"] {
        assert!(valid_name(good), "{good}");
    }
    for bad in [
        "",
        "-x",
        "lodash; rm -rf /",
        "a b",
        "../x",
        "@/x",
        "$(id)",
        "東京",
    ] {
        assert!(!valid_name(bad), "{bad}");
    }
}

#[test]
fn the_report_and_its_command() {
    let report = Report::from_value(&json!({
        "needsInstall": ["lodash", "bad name", "@scope/pkg"],
        "unsupported": ["postman-collection"],
        "devMode": ["fs"],
        "safeMode": ["moment"],
        "hasAny": true
    }));
    assert_eq!(report.needs_install, names(&["lodash", "@scope/pkg"]));
    assert_eq!(report.command(), "npm install --save lodash @scope/pkg");
    assert!(report.actionable());
    assert!(!report.needs_dev_mode_only());
    let dev = Report::from_value(&json!({"needsInstall": [], "devMode": ["fs", "path"]}));
    assert!(dev.needs_dev_mode_only() && dev.actionable());
    assert_eq!(dev.command(), "");
    let nothing = Report::from_value(&json!({"safeMode": ["moment"], "hasAny": false}));
    assert!(!nothing.actionable());
    assert_eq!(packages(1), "1 package");
    assert_eq!(packages(3), "3 packages");
    assert_eq!(examples(&names(&["a"])), "`a`");
    assert_eq!(examples(&names(&["a", "b"])), "`a` and `b`");
    assert_eq!(examples(&names(&["a", "b", "c"])), "`a`, `b` and `c`");
    assert_eq!(
        examples(&names(&["a", "b", "c", "d", "e"])),
        "`a`, `b`, `c` and 2 more"
    );
}

#[test]
fn failures_read_like_bruno_s() {
    let outcome = |code: Option<&'static str>, exit: i32| Outcome {
        exit_code: exit,
        error_code: code,
        ..Default::default()
    };
    assert_eq!(
        outcome(Some("NPM_NOT_FOUND"), -1).failure_message(),
        "npm was not found on your PATH. Install Node.js/npm, then retry or run the command manually."
    );
    assert_eq!(
        outcome(Some("TIMEOUT"), -1).failure_message(),
        "npm install timed out. Try running the command manually in a terminal."
    );
    assert_eq!(
        outcome(Some("SPAWN_ERROR"), -1).failure_message(),
        "Could not start npm install. Try running the command manually."
    );
    assert_eq!(
        outcome(None, 1).failure_message(),
        "npm install failed (exit code 1). Try the manual command above."
    );
    let long = Outcome {
        stderr: "é".repeat(2000),
        ..Default::default()
    };
    assert_eq!(long.log_tail().chars().count(), 1200);
    let out_only = Outcome {
        stdout: "only out".into(),
        ..Default::default()
    };
    assert_eq!(out_only.log_tail(), "only out");
}

#[test]
fn node_and_npm_cli_are_found_like_bruno() {
    let dir = tempfile::tempdir().unwrap();
    let node_name = if cfg!(windows) { "node.exe" } else { "node" };
    let shim = dir.path().join("a/b/shim");
    let on_path = dir.path().join("bin");
    fs::create_dir_all(&shim).unwrap();
    // Windows takes `bin/..` without `bin`, so make it first.
    fs::create_dir_all(&on_path).unwrap();
    fs::create_dir_all(on_path.join("../lib/node_modules/npm/bin")).unwrap();
    fs::write(on_path.join(node_name), "").unwrap();
    fs::write(on_path.join("../lib/node_modules/npm/bin/npm-cli.js"), "").unwrap();
    let path = std::env::join_paths([dir.path().join("empty"), on_path.clone()]).unwrap();
    let path = path.to_string_lossy().into_owned();
    let shims = [Some(shim.to_string_lossy().into_owned()), None];
    // Nothing in the shim folder: PATH is used.
    assert_eq!(
        resolve_node(Some(&path), &shims),
        Some(on_path.join(node_name))
    );
    fs::write(shim.join(node_name), "").unwrap();
    assert_eq!(
        resolve_node(Some(&path), &shims),
        Some(shim.join(node_name))
    );
    assert_eq!(resolve_node(None, &[]), None);
    assert_eq!(
        resolve_cli(&on_path.join(node_name)),
        Some(on_path.join("../lib/node_modules/npm/bin/npm-cli.js"))
    );
    assert_eq!(resolve_cli(&shim.join(node_name)), None);
}

#[test]
fn nothing_runs_without_npm_or_with_a_bad_name() {
    let dir = tempfile::tempdir().unwrap();
    let outcome = run(None, dir.path(), &names(&["lodash"]), TIMEOUT, MAX_OUTPUT);
    assert_eq!(outcome.error_code, Some("NPM_NOT_FOUND"));
    assert_eq!(outcome.stderr, NPM_NOT_FOUND);
    let fake = Invocation {
        node: "/nonexistent/node".into(),
        cli: "/nonexistent/npm-cli.js".into(),
    };
    let bad = run(
        Some(&fake),
        dir.path(),
        &names(&["a; b"]),
        TIMEOUT,
        MAX_OUTPUT,
    );
    assert_eq!(bad.error_code, Some("SPAWN_FAILED"));
    let missing = run(
        Some(&fake),
        &dir.path().join("gone"),
        &names(&["a"]),
        TIMEOUT,
        MAX_OUTPUT,
    );
    assert_eq!(missing.error_code, Some("SPAWN_FAILED"));
    let unstartable = run(Some(&fake), dir.path(), &names(&["a"]), TIMEOUT, MAX_OUTPUT);
    assert_eq!(unstartable.error_code, Some("NPM_NOT_FOUND"));
}

/// A stand-in for npm's CLI: prints its arguments and folder.
#[cfg(unix)]
fn fake_cli(dir: &Path, body: &str) -> Invocation {
    let cli = dir.join("fake-npm-cli.sh");
    fs::write(&cli, body).unwrap();
    Invocation {
        node: "/bin/sh".into(),
        cli,
    }
}

#[cfg(unix)]
#[test]
fn install_runs_npm_s_cli_in_the_collection_folder() {
    let scripts = tempfile::tempdir().unwrap();
    let collection = tempfile::tempdir().unwrap();
    let fake = fake_cli(scripts.path(), "echo \"args:$*\"; pwd; echo warn >&2\n");
    let outcome = run(
        Some(&fake),
        collection.path(),
        &names(&["lodash", "@scope/pkg", "lodash"]),
        TIMEOUT,
        MAX_OUTPUT,
    );
    assert!(outcome.success, "{outcome:?}");
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.installed, names(&["lodash", "@scope/pkg"]));
    assert!(
        outcome
            .stdout
            .contains("args:install --save lodash @scope/pkg"),
        "{}",
        outcome.stdout
    );
    let folder = collection.path().canonicalize().unwrap();
    assert!(
        outcome.stdout.contains(&folder.display().to_string()),
        "{}",
        outcome.stdout
    );
    assert_eq!(outcome.stderr.trim(), "warn");
    let failing = fake_cli(scripts.path(), "echo boom >&2; exit 3\n");
    let outcome = run(
        Some(&failing),
        collection.path(),
        &names(&["x"]),
        TIMEOUT,
        MAX_OUTPUT,
    );
    assert!(!outcome.success);
    assert_eq!(outcome.exit_code, 3);
    assert_eq!(outcome.error_code, None);
    assert_eq!(
        outcome.failure_message(),
        "npm install failed (exit code 3). Try the manual command above."
    );
}

#[cfg(unix)]
#[test]
fn install_stops_at_its_timeout_and_keeps_the_end_of_the_output() {
    let scripts = tempfile::tempdir().unwrap();
    let collection = tempfile::tempdir().unwrap();
    let slow = fake_cli(scripts.path(), "echo started; sleep 5\n");
    let outcome = run(
        Some(&slow),
        collection.path(),
        &names(&["x"]),
        Duration::from_millis(200),
        MAX_OUTPUT,
    );
    assert_eq!(outcome.error_code, Some("TIMEOUT"));
    assert!(
        outcome.stderr.ends_with("npm install timed out after 0s."),
        "{}",
        outcome.stderr
    );
    let chatty = fake_cli(
        scripts.path(),
        "i=0; while [ $i -lt 200 ]; do echo line$i; i=$((i+1)); done\n",
    );
    let outcome = run(
        Some(&chatty),
        collection.path(),
        &names(&["x"]),
        TIMEOUT,
        64,
    );
    assert!(outcome.stdout.len() <= 64);
    assert!(outcome.stdout.ends_with("line199\n"), "{}", outcome.stdout);
}

#[test]
fn a_postman_import_keeps_its_package_report() {
    let dir = tempfile::tempdir().unwrap();
    let collection = json!({
        "info": {
            "name": "Scripted",
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
        },
        "item": [{
            "name": "Ping",
            "request": {"method": "GET", "url": "https://example.com"},
            "event": [{
                "listen": "test",
                "script": {"exec": ["const pad = require('left-pad');", "const c = require('postman-collection');"]}
            }]
        }]
    });
    let source = crate::transfer::detect::read_text(&collection.to_string()).unwrap();
    let written = crate::transfer::write::import(&source, &Default::default(), dir.path()).unwrap();
    let report = Report::from_value(written.packages.as_ref().expect("a package report"));
    assert_eq!(report.needs_install, names(&["left-pad"]));
    assert_eq!(report.unsupported, names(&["postman-collection"]));
}
