//! B21: `bru.runner.skipRequest()` and `bru.runner.stopExecution()`.

use super::tests::{configured, finish, runtime, serve, statuses};
use super::*;
use bruno_files::Request;
use std::fs;

fn scripted(
    root: &Path,
    name: &str,
    url: String,
    pre: &str,
    post: &str,
    tests: &str,
) -> Result<()> {
    let request = Request {
        name: name.into(),
        url,
        pre_script: pre.into(),
        post_script: post.into(),
        tests: tests.into(),
        ..Default::default()
    };
    Document::create(&root.join(format!("{name}.bru")), request)?;
    Ok(())
}

fn run(root: &Path, runtime: &Runtime) -> Result<Runner> {
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    runner.start(
        &Context::default(),
        runtime,
        &Engine::new()?,
        &Selection::default(),
        configured(0),
    );
    finish(&mut runner)?;
    Ok(runner)
}

fn lines(seen: &super::tests::Seen) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|(l, _)| l.clone())
        .collect()
}

#[test]
fn skip_request_marks_it_skipped_and_the_run_goes_on() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    scripted(
        root,
        "a",
        format!("{base}/200/a"),
        "test('before', () => {}); bru.setVar('from_a', 'yes'); bru.runner.skipRequest();",
        "",
        "test('never', () => {});",
    )?;
    scripted(
        root,
        "b",
        format!("{base}/200/b"),
        "",
        "",
        "test('saw a', () => expect(bru.getVar('from_a')).to.equal('yes'));",
    )?;
    let runner = run(root, &runtime)?;
    let result = statuses(&runner);
    assert_eq!(
        result,
        [
            ("a".into(), Status::Skipped(SKIPPED_BY_SCRIPT.into())),
            ("b".into(), Status::Completed),
        ]
    );
    let run = runner.run.as_ref().unwrap();
    // Bruno lists the pre-request rows under the skipped item; nothing was
    // sent for it, so it has no reply or timeline.
    let names: Vec<_> = run.entries[0]
        .skipped_tests
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names, ["before"]);
    assert!(run.entries[0].reply.is_none() && run.entries[0].trace.is_none());
    assert!(!run.entries[0].verdict.passed() && !run.entries[0].verdict.failed());
    assert!(
        run.entries[1].verdict.passed(),
        "variables set before the skip stay"
    );
    assert!(run.status_text.is_none());
    assert_eq!(lines(&seen), ["GET /200/b HTTP/1.1"]);
    Ok(())
}

#[test]
fn stop_execution_ends_the_run_after_this_request() -> Result<()> {
    for (pre, post, tests) in [
        ("bru.runner.stopExecution();", "", ""),
        ("", "bru.runner.stopExecution();", ""),
        ("", "", "bru.runner.stopExecution();"),
        // A post-response script that throws after asking still stops, as
        // Bruno keeps its partial results.
        ("", "bru.runner.stopExecution(); throw new Error('x');", ""),
    ] {
        let runtime = runtime()?;
        let (base, seen) = serve(&runtime)?;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        scripted(root, "a", format!("{base}/200/a"), pre, post, tests)?;
        scripted(root, "b", format!("{base}/200/b"), "", "", "")?;
        let runner = run(root, &runtime)?;
        let result = statuses(&runner);
        assert_eq!(
            result,
            [("a".into(), Status::Completed)],
            "{pre}{post}{tests}"
        );
        let run = runner.run.as_ref().unwrap();
        assert_eq!(run.status_text.as_deref(), Some(RUN_TERMINATED));
        assert_eq!(lines(&seen), ["GET /200/a HTTP/1.1"]);
    }
    Ok(())
}

#[test]
fn a_stop_asked_before_a_failed_send_still_ends_the_run() -> Result<()> {
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    scripted(
        root,
        "a",
        "http://127.0.0.1:1/refused".into(),
        "bru.runner.stopExecution();",
        "",
        "",
    )?;
    scripted(root, "b", format!("{base}/200/b"), "", "", "")?;
    let runner = run(root, &runtime)?;
    let result = statuses(&runner);
    assert_eq!(result.len(), 1);
    assert!(matches!(result[0].1, Status::Error(_)));
    assert_eq!(
        runner.run.as_ref().unwrap().status_text.as_deref(),
        Some(RUN_TERMINATED)
    );
    Ok(())
}

#[test]
fn skip_wins_over_stop_and_a_throwing_pre_request_never_stops() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    // Bruno's runner `continue`s on a skip before it looks at the stop.
    scripted(
        root,
        "a",
        format!("{base}/200/a"),
        "bru.runner.stopExecution(); bru.runner.skipRequest();",
        "",
        "",
    )?;
    // A pre-request error ends the request before the stop is read.
    scripted(
        root,
        "b",
        format!("{base}/200/b"),
        "bru.runner.stopExecution(); throw new Error('boom');",
        "",
        "",
    )?;
    scripted(root, "c", format!("{base}/200/c"), "", "", "")?;
    let runner = run(root, &runtime)?;
    let result = statuses(&runner);
    assert_eq!(
        result[0],
        ("a".into(), Status::Skipped(SKIPPED_BY_SCRIPT.into()))
    );
    assert!(matches!(&result[1], (name, Status::Error(e)) if name == "b" && e.contains("boom")));
    assert_eq!(result[2], ("c".into(), Status::Completed));
    assert!(runner.run.as_ref().unwrap().status_text.is_none());
    assert_eq!(lines(&seen), ["GET /200/c HTTP/1.1"]);
    Ok(())
}

#[test]
fn outside_a_run_the_runner_calls_change_nothing() -> Result<()> {
    let runtime = runtime()?;
    let (base, seen) = serve(&runtime)?;
    let request = Request {
        url: format!("{base}/200/single"),
        pre_script: "bru.runner.skipRequest(); bru.runner.stopExecution();".into(),
        ..Default::default()
    };
    let engine = Engine::new()?;
    let reply = runtime.block_on(engine.send(request, None, None, Selection::default()))?;
    assert_eq!(reply.status, 200);
    assert_eq!(lines(&seen), ["GET /200/single HTTP/1.1"]);
    fs::metadata(".")?;
    Ok(())
}

#[test]
fn skipped_and_terminated_runs_draw() -> Result<()> {
    let runtime = runtime()?;
    let (base, _) = serve(&runtime)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    scripted(
        root,
        "a",
        format!("{base}/200/a"),
        "test('pre row', () => {}); bru.runner.skipRequest();",
        "",
        "",
    )?;
    scripted(
        root,
        "b",
        format!("{base}/200/b"),
        "bru.runner.stopExecution();",
        "",
        "",
    )?;
    let mut runner = run(root, &runtime)?;
    runner.detail = Some(0);
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let engine = Engine::new()?;
    let selection = Selection::default();
    let mut texts = Vec::new();
    let mut output = None;
    for _ in 0..2 {
        output = Some(ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                runner.show(ui, &runtime, &engine, &selection, false);
            });
        }));
    }
    let output = output.unwrap();
    for shape in output.shapes {
        collect(&shape.shape, &mut texts);
    }
    let all = texts.join("\n");
    for expected in [
        RUN_TERMINATED,
        "skipped - request skipped via pre-request script",
        "pre row",
        "Request skipped",
    ] {
        assert!(all.contains(expected), "{expected} missing in {all}");
    }
    Ok(())
}

fn collect(shape: &eframe::egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        eframe::egui::epaint::Shape::Text(text) => out.push(text.galley.text().to_owned()),
        eframe::egui::epaint::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}
