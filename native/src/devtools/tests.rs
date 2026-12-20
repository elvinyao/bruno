use super::*;
use crate::response::timeline::Answer;
use std::time::Duration;

fn exchange(method: &str, url: &str, status: u16, size: usize, ms: u64) -> Arc<Exchange> {
    let mut answer = Answer::new(status, vec![("a".into(), "b".into())], &vec![b'x'; size]);
    answer.elapsed = Some(Duration::from_millis(ms));
    Arc::new(Exchange::oauth(
        method,
        url,
        vec![("Accept".into(), "*/*".into())],
        b"body",
        Some(answer),
        None,
    ))
}

#[test]
fn the_store_keeps_the_last_thousand_lines() {
    let mut store = Store::default();
    for i in 0..1005 {
        store.log(Level::Log, format!("line {i}"), SystemTime::now());
    }
    assert_eq!(store.logs.len(), MAX_LOGS);
    assert_eq!(store.logs[0].text, "line 5");
    store.log(Level::Error, "bad".into(), SystemTime::now());
    store.log(Level::Warn, "hmm".into(), SystemTime::now());
    assert_eq!(store.errors(), 1);
    // Bruno's filter order: info, warn, error, debug, log.
    assert_eq!(store.counts(), [0, 1, 1, 0, 998]);
    let generation = store.generation;
    store.clear_logs();
    assert!(store.logs.is_empty());
    assert!(store.generation > generation);
}

#[test]
fn script_console_methods_keep_their_level_and_time() {
    let mut state = bruno_script::State::default();
    let report = bruno_script::run(
        &mut state,
        "console.log('a', {b: 1}); console.info('i'); console.warn('w'); console.error('e'); console.debug('d');",
    )
    .unwrap();
    let levels: Vec<&str> = report.levels.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(levels, ["log", "info", "warn", "error", "debug"]);
    assert_eq!(report.logs.len(), 5);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(report
        .levels
        .iter()
        .all(|(_, at)| now.abs_diff(*at) < 60_000));
    // Lines reach the app-wide console with their levels.
    let marker = format!("marker-{now}");
    script_logs(
        &[marker.clone(), format!("{marker}-2")],
        &[("warn".into(), now)],
    );
    let store = store();
    let found: Vec<_> = store
        .logs
        .iter()
        .filter(|e| e.text.starts_with(&marker))
        .collect();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].level, Level::Warn);
    assert_eq!(found[1].level, Level::Log);
    assert_eq!(Level::parse("nope"), Level::Log);
}

#[test]
fn requests_are_capped_and_keep_newest_bodies() {
    let mut store = Store::default();
    for i in 0..(MAX_REQUESTS + 3) {
        store.request(exchange("GET", &format!("https://x.test/{i}"), 200, 1, 1));
    }
    assert_eq!(store.requests.len(), MAX_REQUESTS);
    assert_eq!(store.requests[0].url, "https://x.test/3");
    store.clear_requests();
    assert!(store.requests.is_empty());
}

#[test]
fn network_columns_sort_and_format_like_bruno() {
    let mut list = vec![
        exchange("post", "https://b.test/z?q=1", 500, 2048, 1500),
        exchange("GET", "https://a.test/a", 200, 10, 20),
        exchange("PUT", "not a url", 404, 0, 0),
    ];
    sort(&mut list, Column::Domain, true);
    assert_eq!(domain(&list[0].url), "a.test");
    assert_eq!(domain(&list[2].url), "not a url");
    sort(&mut list, Column::Status, false);
    assert_eq!(list[0].response.as_ref().unwrap().status, 500);
    sort(&mut list, Column::Method, true);
    assert_eq!(list[0].method, "GET");
    assert_eq!(path("https://b.test/z?q=1"), "/z?q=1");
    assert_eq!(size_text(0), "-");
    assert_eq!(size_text(100), "100B");
    assert_eq!(size_text(2048), "2.0KB");
    assert_eq!(size_text(3 * 1024 * 1024), "3.0MB");
    assert_eq!(duration_text(12.4), "12ms");
    assert_eq!(duration_text(1499.6), "1.50s");
    assert_eq!(next_sort(None, Column::Time), Some((Column::Time, true)));
    assert_eq!(
        next_sort(Some((Column::Time, true)), Column::Time),
        Some((Column::Time, false))
    );
    assert_eq!(next_sort(Some((Column::Time, false)), Column::Time), None);
    assert_eq!(
        next_sort(Some((Column::Time, false)), Column::Size),
        Some((Column::Size, true))
    );
    assert_eq!(filter_summary(&[true, true]), "All");
    assert_eq!(filter_summary(&[true, false, false]), "1/3");
}

#[test]
fn performance_figures_read_like_bruno() {
    assert_eq!(perf::bytes(0), "0 Bytes");
    assert_eq!(perf::bytes(1536), "1.5 KB");
    assert_eq!(perf::bytes(1024 * 1024), "1 MB");
    assert_eq!(perf::uptime(59.9), "59s");
    assert_eq!(perf::uptime(61.), "1m 1s");
    assert_eq!(perf::uptime(3725.), "1h 2m 5s");
    let mut monitor = perf::Monitor::default();
    let sample = monitor.sample();
    assert_eq!(sample.pid, std::process::id());
    #[cfg(target_os = "linux")]
    assert!(sample.memory > 0);
}

#[test]
fn the_panel_draws_every_tab() {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    {
        let mut store = store();
        store.log(
            Level::Error,
            "多字节 line\nsecond".repeat(50),
            SystemTime::now(),
        );
        store.request(exchange("GET", "https://a.test/日本", 200, 10, 5));
    }
    let id = store().requests.back().unwrap().id;
    let mut panel = Panel::default();
    panel.open = true;
    for tab in [Tab::Console, Tab::Network, Tab::Performance] {
        panel.tab = tab;
        if tab == Tab::Network {
            panel.selected = Some(id);
        }
        for _ in 0..2 {
            let _ = ctx.run(Default::default(), |ctx| panel.show(ctx));
        }
    }
    panel.filters = [false; 5];
    panel.methods = [false; 7];
    for tab in [Tab::Console, Tab::Network] {
        panel.tab = tab;
        let _ = ctx.run(Default::default(), |ctx| panel.show(ctx));
    }
    panel.toggle();
    assert!(!panel.open);
}

#[test]
fn a_full_console_still_scrolls_for_new_lines() {
    let mut store = Store::default();
    for i in 0..MAX_LOGS {
        store.log(Level::Log, format!("line {i}"), SystemTime::now());
    }
    let mut last = None;
    assert!(arrived(&mut last, store.logs.back().map(|e| e.id)));
    assert!(!arrived(&mut last, store.logs.back().map(|e| e.id)));
    // The count stays at the cap, but the newest id moves on.
    store.log(Level::Log, "more".into(), SystemTime::now());
    assert_eq!(store.logs.len(), MAX_LOGS);
    assert!(arrived(&mut last, store.logs.back().map(|e| e.id)));
    // A filter that hides the newest lines does not scroll.
    assert!(!arrived(&mut last, store.logs.front().map(|e| e.id)));
    assert!(!arrived(&mut last, None));
}

#[test]
fn to_fixed_rounds_ties_up_like_javascript() {
    assert_eq!(to_fixed(1.25, 1), "1.3");
    assert_eq!(to_fixed(1.125, 2), "1.13");
    assert_eq!(to_fixed(0.5, 0), "1");
    assert_eq!(to_fixed(9.95, 1), "9.9"); // 9.95 is 9.9499… as a double
    assert_eq!(to_fixed(9.75, 1), "9.8");
    assert_eq!(to_fixed(99.95, 1), "100.0"); // 99.9500000000000028…
    assert_eq!(to_fixed(999.5, 0), "1000");
    assert_eq!(to_fixed(1.005, 2), "1.00");
    assert_eq!(to_fixed(2.0, 1), "2.0");
    assert_eq!(to_fixed(1023.9990234375, 1), "1024.0");
}
