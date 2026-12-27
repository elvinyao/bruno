//! QA B11: Devtools console store, Network list helpers and frame cost.

use super::*;
use crate::response::timeline::Answer;
use std::time::{Duration, Instant};

fn exchange(method: &str, url: &str, status: u16, size: usize, ms: Option<u64>) -> Exchange {
    let mut answer = Answer::new(status, Vec::new(), &vec![b'x'; size]);
    answer.elapsed = ms.map(Duration::from_millis);
    Exchange::oauth(method, url, Vec::new(), b"", Some(answer), None)
}

#[test]
fn qa_ten_thousand_lines_keep_the_newest_thousand_quickly() {
    let mut store = Store::default();
    let started = Instant::now();
    for i in 0..10_000 {
        let level = Level::ALL[i % 5];
        store.log(level, format!("line {i}"), SystemTime::now());
    }
    assert!(
        started.elapsed() < crate::test_time::scaled(Duration::from_secs(2)),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(store.logs.len(), MAX_LOGS);
    assert_eq!(store.logs.front().unwrap().text, "line 9000");
    assert_eq!(store.logs.back().unwrap().text, "line 9999");
    assert_eq!(store.counts(), [200; 5]);
    assert_eq!(store.errors(), 200);
    // Ids keep growing across the cap, so the console's keys stay unique.
    let ids: Vec<u64> = store.logs.iter().map(|e| e.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn qa_huge_and_unicode_lines_are_kept_whole() {
    let mut store = Store::default();
    let huge = "é😀\u{0}\r\n\t".repeat(200_000);
    store.log(Level::Info, huge.clone(), SystemTime::now());
    store.log(Level::Log, String::new(), SystemTime::UNIX_EPOCH);
    assert_eq!(store.logs[0].text, huge);
    assert_eq!(store.logs[1].text, "");
}

#[test]
fn qa_unknown_levels_count_as_log() {
    // runtime.js only reports the five console methods; anything else
    // lands under "log" rather than vanishing.
    assert_eq!(Level::parse("LOG"), Level::Log);
    assert_eq!(Level::parse("trace"), Level::Log);
    for level in Level::ALL {
        assert_eq!(Level::parse(level.key()), level);
    }
}

#[test]
fn qa_script_console_objects_unicode_and_limit() {
    let mut state = bruno_script::State::default();
    let report = bruno_script::run(
        &mut state,
        "console.log({a: 1, b: [1, 'x']}, null, undefined, 1.5, '日本😀');\
         console.error(new Error('boom'));\
         console.warn('x'.repeat(10000));",
    )
    .unwrap();
    assert_eq!(report.logs.len(), 3);
    assert_eq!(report.levels.len(), 3);
    assert!(report.logs[0].contains("日本😀"), "{}", report.logs[0]);
    assert!(report.logs[0].contains("\"a\"") || report.logs[0].contains("a:"));
    assert!(report.logs[1].contains("boom"), "{}", report.logs[1]);
    assert_eq!(report.levels[1].0, "error");
    // Each line is clipped at 4096 characters.
    assert!(report.logs[2].chars().count() <= 4096);
    let flood = bruno_script::run(
        &mut state,
        "for (let i = 0; i < 1001; i++) console.info(i);",
    );
    // The 1001st line is refused; what was logged keeps its levels.
    if let Ok(report) = flood {
        assert_eq!(report.logs.len(), report.levels.len());
    }
}

#[test]
fn qa_failed_and_cancelled_requests_are_listed_without_a_reply() {
    let mut store = Store::default();
    let failed = Exchange::oauth(
        "POST",
        "http://127.0.0.1:1/x",
        Vec::new(),
        b"payload",
        None,
        Some("connect ECONNREFUSED 127.0.0.1:1".into()),
    );
    store.request(Arc::new(failed));
    let entry = &store.requests[0];
    assert!(entry.response.is_none());
    assert_eq!(&*entry.body, b"payload");
    let mut list = vec![
        store.requests[0].clone(),
        Arc::new(exchange("GET", "https://a.test/", 200, 3, Some(5))),
    ];
    // A request with no reply sorts as status 0, size 0, duration 0.
    sort(&mut list, Column::Status, true);
    assert!(list[0].response.is_none());
    sort(&mut list, Column::Size, false);
    assert!(list[1].response.is_none());
    sort(&mut list, Column::Duration, false);
    assert!(list[1].response.is_none());
}

#[test]
fn qa_body_budget_drops_oldest_bodies_first() {
    let mut store = Store::default();
    // Main requests keep the whole reply body, so the budget matters.
    let big: Arc<[u8]> = Arc::from(vec![b'x'; 30 * 1024 * 1024]);
    for i in 0..3 {
        let mut answer = Answer::new(200, Vec::new(), b"reply");
        answer.body = big.clone();
        answer.size = big.len();
        store.request(Arc::new(Exchange {
            id: 10_000 + i,
            at: SystemTime::now(),
            kind: crate::response::timeline::Kind::Main,
            method: "POST".into(),
            url: format!("https://a.test/{i}"),
            headers: Vec::new(),
            body: Arc::from(&b"req"[..]),
            response: Some(answer),
            error: None,
            network: Vec::new(),
        }));
    }
    let kept: Vec<usize> = store
        .requests
        .iter()
        .map(|r| r.response.as_ref().unwrap().body.len())
        .collect();
    assert_eq!(kept, [0, big.len(), big.len()]);
    // The older entry keeps its metadata and reply size.
    assert_eq!(store.requests[0].response.as_ref().unwrap().size, big.len());
    assert_eq!(store.requests[0].url, "https://a.test/0");
}

#[test]
fn qa_sort_is_stable_and_case_insensitive_on_method() {
    let mut list: Vec<Arc<Exchange>> = ["get", "POST", "Get", "delete"]
        .iter()
        .enumerate()
        .map(|(i, m)| Arc::new(exchange(m, &format!("https://a.test/{i}"), 200, 1, Some(1))))
        .collect();
    sort(&mut list, Column::Method, true);
    let urls: Vec<&str> = list.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://a.test/3",
            "https://a.test/0",
            "https://a.test/2",
            "https://a.test/1"
        ]
    );
    sort(&mut list, Column::Method, false);
    let urls: Vec<&str> = list.iter().map(|r| r.url.as_str()).collect();
    // Descending keeps equal keys in their current order, as JS sort does.
    assert_eq!(
        urls,
        [
            "https://a.test/1",
            "https://a.test/0",
            "https://a.test/2",
            "https://a.test/3"
        ]
    );
}

#[test]
fn qa_domain_and_path_like_new_url() {
    assert_eq!(domain("https://[::1]:8080/x"), "[::1]");
    assert_eq!(domain("https://例え.テスト/x"), "xn--r8jz45g.xn--zckzah");
    assert_eq!(domain("HTTPS://A.Test/x"), "a.test");
    assert_eq!(path("https://a.test"), "/");
    assert_eq!(path("https://a.test/a b?x=1#frag"), "/a%20b?x=1");
}

#[test]
fn qa_path_drops_an_empty_query_like_new_url() {
    assert_eq!(path("https://a.test/x?"), "/x");
}

#[test]
fn qa_size_ties_round_up_like_to_fixed() {
    assert_eq!(size_text(1280), "1.3KB");
    assert_eq!(size_text(3328), "3.3KB");
}

#[test]
fn qa_duration_ties_round_up_like_to_fixed() {
    assert_eq!(duration_text(1125.), "1.13s");
}

#[test]
fn qa_size_and_duration_non_ties() {
    assert_eq!(size_text(1023), "1023B");
    assert_eq!(size_text(1024), "1.0KB");
    assert_eq!(size_text(1024 * 1024 - 1), "1024.0KB");
    assert_eq!(size_text(1024 * 1024), "1.0MB");
    assert_eq!(duration_text(999.4), "999ms");
    assert_eq!(duration_text(999.5), "1.00s");
    assert_eq!(duration_text(0.4), "0ms");
    assert_eq!(duration_text(61_234.), "61.23s");
}

#[test]
fn qa_console_frame_cost_with_ten_thousand_lines() {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    {
        // One lock for the whole burst, as a flood of script lines would be.
        let mut store = store();
        for i in 0..10_000 {
            store.log(
                Level::ALL[i % 5],
                format!("qa-frame line {i} {}", "多字节 ".repeat(i % 50)),
                SystemTime::now(),
            );
        }
        for i in 0..MAX_REQUESTS {
            store.request(Arc::new(exchange(
                METHODS[i % 7],
                &format!("https://a.test/{i}?q={i}"),
                200,
                64,
                Some(i as u64),
            )));
        }
    }
    let mut panel = Panel::default();
    panel.open = true;
    for tab in [ui::Tab::Console, ui::Tab::Network] {
        panel.tab = tab;
        if tab == ui::Tab::Network {
            panel.sort = Some((Column::Path, true));
        }
        // Warm up, then time steady frames.
        let _ = ctx.run(Default::default(), |ctx| panel.show(ctx));
        let started = Instant::now();
        for _ in 0..20 {
            let _ = ctx.run(Default::default(), |ctx| panel.show(ctx));
        }
        let per_frame = started.elapsed() / 20;
        assert!(
            per_frame < crate::test_time::scaled(Duration::from_millis(40)),
            "{tab:?}: {per_frame:?} per frame"
        );
    }
}
