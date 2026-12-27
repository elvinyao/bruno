//! QA B6b: each runner result keeps its own timeline, script errors and
//! unresolved variables (RunnerResults/ResponsePane reads the run item).
use super::Runner;
use crate::{engine::Engine, workspace::Tree};
use anyhow::Result;
use bruno_files::{Document, Field, Request};
use std::time::{Duration, Instant};

#[test]
fn each_result_keeps_its_own_alerts() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    Document::create(
        &root.join("a.bru"),
        Request {
            name: "a".into(),
            url: "http://127.0.0.1:1/a".into(),
            pre_script: "throw new Error('stop');".into(),
            ..Default::default()
        },
    )?;
    Document::create(
        &root.join("b.bru"),
        Request {
            name: "b".into(),
            url: "http://127.0.0.1:1/{{segment}}".into(),
            headers: vec![Field {
                name: "X-T".into(),
                value: "{{token}}".into(),
                enabled: true,
                ..Default::default()
            }],
            ..Default::default()
        },
    )?;
    let mut runner = Runner::new(root, &Tree::scan(root)?);
    let engine = Engine::new()?;
    runner.run_all(&runtime, &engine);
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(10));
    while runner.running() {
        anyhow::ensure!(Instant::now() < deadline, "run did not end");
        std::thread::sleep(Duration::from_millis(10));
        runner.poll();
    }
    let run = runner.run.as_ref().unwrap();
    let by_name = |name: &str| {
        run.entries
            .iter()
            .find(|e| e.item.name == name)
            .and_then(|e| e.trace.as_deref())
            .cloned()
            .expect("a traced result")
    };
    let a = by_name("a");
    assert!(a.exchanges.is_empty(), "nothing was sent");
    assert_eq!(a.errors.len(), 1);
    assert_eq!(a.errors[0].title, "Pre-Request Script Error");
    assert!(a.unresolved.is_empty());
    let b = by_name("b");
    assert_eq!(b.unresolved, ["segment", "token"]);
    assert_eq!(b.exchanges.len(), 1);
    assert!(b.exchanges[0].error.is_some());
    assert!(b.errors.is_empty());
    // The session engine itself records nothing.
    assert!(engine.trace.is_none());
    Ok(())
}
