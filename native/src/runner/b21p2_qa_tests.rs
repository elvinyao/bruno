//! B21 part 2 QA: `bru.runner.skipRequest()` / `stopExecution()` against
//! Bruno's run-folder loop (bruno-electron ipc/network/index.js) and the
//! results' counts (RunnerResults/index.jsx).
use super::tests::{finish, runtime, serve, statuses, Seen};
use super::*;
use std::fs;
use std::time::Instant;

fn bru(name: &str, seq: usize, url: &str, blocks: &str) -> String {
    format!(
        "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: {url}\n  body: none\n  auth: none\n}}\n{blocks}"
    )
}

fn script(kind: &str, body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    format!("\n{kind} {{\n  {body}\n}}\n")
}

fn whole(delay: u64) -> Plan {
    Plan {
        scope: Scope {
            folder: None,
            recursive: true,
        },
        delay,
        configured: false,
    }
}

fn run_with(root: &Path, runtime: &Runtime, delay: u64) -> Result<Runner> {
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.start(
        &Context::default(),
        runtime,
        &Engine::new()?,
        &Selection::default(),
        whole(delay),
    );
    finish(&mut runner)?;
    Ok(runner)
}

fn lines(seen: &Seen) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

fn status_text(runner: &Runner) -> Option<String> {
    runner.run.as_ref().and_then(|r| r.status_text.clone())
}

/// Bruno joins the collection's and folders' pre-request scripts with the
/// request's into one script, so a skip in any of them skips the request.
#[test]
fn qa_skip_from_collection_and_folder_pre_request_scripts() -> Result<()> {
    for (collection, folder) in [
        ("bru.runner.skipRequest();", ""),
        ("", "bru.runner.skipRequest();"),
    ] {
        let runtime = runtime()?;
        let (base, seen) = serve(&runtime)?;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("collection.bru"),
            script("script:pre-request", collection),
        )?;
        fs::create_dir(root.join("f"))?;
        fs::write(
            root.join("f").join("folder.bru"),
            format!(
                "meta {{\n  name: f\n  seq: 1\n}}\n{}",
                script("script:pre-request", folder)
            ),
        )?;
        fs::write(
            root.join("f").join("a.bru"),
            bru("a", 1, &format!("{base}/200/a"), ""),
        )?;
        let runner = run_with(root, &runtime, 0)?;
        assert_eq!(
            statuses(&runner),
            [("a".into(), Status::Skipped(SKIPPED_BY_SCRIPT.into()))],
            "{collection}{folder}"
        );
        assert!(lines(&seen).is_empty());
    }
    Ok(())
}

/// Bruno reads skipRequest only after the pre-request script: asked in a
/// post-response or tests script it changes nothing (the request was
/// sent and completes; the run goes on).
#[test]
fn qa_skip_after_the_send_is_ignored() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.bru"),
        bru(
            "a",
            1,
            &format!("{base}/200/a"),
            &script("script:post-response", "bru.runner.skipRequest();"),
        ),
    )?;
    fs::write(
        root.join("b.bru"),
        bru(
            "b",
            2,
            &format!("{base}/200/b"),
            &script("tests", "bru.runner.skipRequest();"),
        ),
    )?;
    fs::write(
        root.join("c.bru"),
        bru("c", 3, &format!("{base}/200/c"), ""),
    )?;
    let runner = run_with(root, &runtime, 0)?;
    assert_eq!(
        statuses(&runner),
        [
            ("a".into(), Status::Completed),
            ("b".into(), Status::Completed),
            ("c".into(), Status::Completed),
        ]
    );
    assert_eq!(lines(&seen).len(), 3);
    Ok(())
}

/// A stop asked by the collection's post-response script ends the run,
/// even in a nested folder of a recursive run; later folders never run.
#[test]
fn qa_stop_from_a_collection_script_in_a_nested_folder() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("collection.bru"),
        script(
            "script:post-response",
            "if (req.getUrl().endsWith('/b')) bru.runner.stopExecution();",
        ),
    )?;
    let deep = root.join("f1").join("sub");
    fs::create_dir_all(&deep)?;
    fs::write(
        root.join("f1").join("folder.bru"),
        "meta {\n  name: f1\n  seq: 1\n}\n",
    )?;
    fs::write(
        deep.join("folder.bru"),
        "meta {\n  name: sub\n  seq: 2\n}\n",
    )?;
    fs::create_dir(root.join("f2"))?;
    fs::write(
        root.join("f2").join("folder.bru"),
        "meta {\n  name: f2\n  seq: 2\n}\n",
    )?;
    fs::write(
        root.join("f1").join("a.bru"),
        bru("a", 1, &format!("{base}/200/a"), ""),
    )?;
    fs::write(
        deep.join("b.bru"),
        bru("b", 1, &format!("{base}/200/b"), ""),
    )?;
    fs::write(
        root.join("f2").join("c.bru"),
        bru("c", 1, &format!("{base}/200/c"), ""),
    )?;
    let runner = run_with(root, &runtime, 0)?;
    let names: Vec<String> = statuses(&runner).into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().all(|n| n != "c"), "{names:?}");
    assert!(names.iter().any(|n| n == "b"), "{names:?}");
    assert_eq!(status_text(&runner).as_deref(), Some(RUN_TERMINATED));
    assert!(!lines(&seen).iter().any(|l| l.contains("/c ")));
    Ok(())
}

/// A tests script that asks to stop and then throws still stops the run
/// (Bruno keeps the partial results' stopExecution).
#[test]
fn qa_stop_then_throw_in_tests_stops() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.bru"),
        bru(
            "a",
            1,
            &format!("{base}/200/a"),
            &script(
                "tests",
                "bru.runner.stopExecution(); throw new Error('late');",
            ),
        ),
    )?;
    fs::write(
        root.join("b.bru"),
        bru("b", 2, &format!("{base}/200/b"), ""),
    )?;
    let runner = run_with(root, &runtime, 0)?;
    assert_eq!(statuses(&runner).len(), 1, "{:?}", statuses(&runner));
    assert_eq!(status_text(&runner).as_deref(), Some(RUN_TERMINATED));
    assert_eq!(lines(&seen), ["GET /200/a HTTP/1.1"]);
    Ok(())
}

/// Skip asked inside a test() callback or after an await still counts:
/// both run within the pre-request script.
#[test]
fn qa_skip_inside_test_callbacks_and_after_await() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.bru"),
        bru(
            "a",
            1,
            &format!("{base}/200/a"),
            &script(
                "script:pre-request",
                "test('t', () => bru.runner.skipRequest());",
            ),
        ),
    )?;
    fs::write(
        root.join("b.bru"),
        bru(
            "b",
            2,
            &format!("{base}/200/b"),
            &script(
                "script:pre-request",
                "await Promise.resolve(); bru.runner.skipRequest();",
            ),
        ),
    )?;
    let runner = run_with(root, &runtime, 0)?;
    assert_eq!(
        statuses(&runner),
        [
            ("a".into(), Status::Skipped(SKIPPED_BY_SCRIPT.into())),
            ("b".into(), Status::Skipped(SKIPPED_BY_SCRIPT.into())),
        ]
    );
    assert!(lines(&seen).is_empty());
    Ok(())
}

/// Bruno's delay comes before each request but the first, and the first
/// counts as started once its pre-request script ran, skipped or not.
#[test]
fn qa_delay_follows_a_skipped_first_request() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.bru"),
        bru(
            "a",
            1,
            &format!("{base}/200/a"),
            &script("script:pre-request", "bru.runner.skipRequest();"),
        ),
    )?;
    fs::write(
        root.join("b.bru"),
        bru("b", 2, &format!("{base}/200/b"), ""),
    )?;
    let start = Instant::now();
    let runner = run_with(root, &runtime, 400)?;
    assert_eq!(statuses(&runner).len(), 2);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].1.duration_since(start) >= Duration::from_millis(380),
        "b waited for the delay: {:?}",
        seen[0].1.duration_since(start)
    );
    Ok(())
}

/// A skipped item with a failing pre-request test is neither passed nor
/// failed in Bruno (its test statuses are never computed); it counts as
/// skipped only, and its rows stay listed.
#[test]
fn qa_skipped_item_with_failed_pre_request_test_counts_as_skipped_only() -> Result<()> {
    let runtime = runtime()?;
    let (base, _seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.bru"),
        bru(
            "a",
            1,
            &format!("{base}/200/a"),
            &script(
                "script:pre-request",
                "test('pre fails', () => expect(1).to.equal(2)); bru.runner.skipRequest();",
            ),
        ),
    )?;
    let runner = run_with(root, &runtime, 0)?;
    let run = runner.run.as_ref().unwrap();
    let verdicts: Vec<&Verdict> = run.entries.iter().map(|e| &e.verdict).collect();
    assert_eq!(Filter::Failed.count(verdicts.iter().copied()), 0);
    assert_eq!(Filter::Passed.count(verdicts.iter().copied()), 0);
    assert_eq!(Filter::Skipped.count(verdicts.iter().copied()), 1);
    assert_eq!(run.entries[0].skipped_tests.len(), 1);
    assert!(!run.entries[0].skipped_tests[0].passed);
    Ok(())
}

/// A new run after a terminated one starts with no status text and runs
/// everything again.
#[test]
fn qa_rerun_after_termination_clears_the_status_text() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("a.bru"),
        bru(
            "a",
            1,
            &format!("{base}/200/a"),
            &script("script:pre-request", "if (!bru.getVar('again')) { bru.setVar('again', '1'); bru.runner.stopExecution(); }"),
        ),
    )?;
    fs::write(
        root.join("b.bru"),
        bru("b", 2, &format!("{base}/200/b"), ""),
    )?;
    let engine = Engine::new()?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    for _ in 0..2 {
        runner.start(
            &Context::default(),
            &runtime,
            &engine,
            &Selection::default(),
            whole(0),
        );
        finish(&mut runner)?;
    }
    assert_eq!(status_text(&runner), None, "{:?}", statuses(&runner));
    assert_eq!(statuses(&runner).len(), 2);
    assert_eq!(lines(&seen).len(), 3);
    Ok(())
}
