//! QA B6b: the Timeline model against Bruno's Timeline/index.js,
//! buildEntries.js, TimelineItem (code column) and Common/Time.
use super::*;

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

fn entry(kind: Kind, secs: u64) -> Exchange {
    Exchange {
        id: next_id(),
        at: at(secs),
        kind,
        method: "GET".into(),
        url: format!("http://example.org/{secs}"),
        headers: vec![],
        body: Arc::from(&b""[..]),
        response: Some(Answer::new(200, vec![], b"ok")),
        error: None,
        network: vec![],
    }
}

fn reply(status: u16, raw: Vec<u8>) -> Reply {
    Reply {
        status,
        elapsed: Duration::from_millis(5),
        headers: vec![("content-type".into(), "text/plain".into())],
        view: Arc::new(Body::new(&raw)),
        raw: Arc::from(raw),
        reason: None,
        failed: false,
        url: String::new(),
        results: Default::default(),
        logs: Vec::new(),
        errors: Vec::new(),
        script_errors: Vec::new(),
    }
}

/// A send that pushes past the cap drops the oldest entries and what was
/// remembered about them (expanded, tab, format, rendered bodies).
#[test]
fn the_cap_drops_the_oldest_entries_and_their_state() {
    let mut timeline = Timeline::default();
    let first: Vec<Exchange> = (0..ENTRIES as u64)
        .map(|i| entry(Kind::Main, 10 + i))
        .collect();
    let oldest = first[0].id;
    let second = first[1].id;
    timeline.push(&first);
    timeline.expanded.insert(oldest);
    timeline.details.insert(oldest, Detail::Network);
    timeline.formats.insert(oldest, Format::Raw);
    timeline.closed.insert((oldest, Block::RequestBody));
    timeline.expanded.insert(second);
    // One send: an OAuth call and its main request.
    timeline.push(&[entry(Kind::OAuth, 500), entry(Kind::Main, 501)]);
    assert_eq!(timeline.entries.len(), ENTRIES);
    assert!(!timeline
        .entries
        .iter()
        .any(|e| e.id == oldest || e.id == second));
    assert!(!timeline.expanded.contains(&oldest) && !timeline.expanded.contains(&second));
    assert!(!timeline.details.contains_key(&oldest));
    assert!(!timeline.formats.contains_key(&oldest));
    assert!(!timeline.closed.iter().any(|(id, _)| *id == oldest));
    assert_eq!(timeline.counts(), [ENTRIES, ENTRIES - 1, 0, 0, 1]);
}

/// buildTimelineEntries sorts newest first; Bruno places a send's OAuth
/// calls just before its main request, so the main entry shows above them.
#[test]
fn a_send_shows_its_main_request_above_its_token_calls() {
    let mut timeline = Timeline::default();
    let recorder = Recorder::default();
    recorder.oauth(Exchange::oauth(
        "POST",
        "https://auth/token",
        vec![],
        b"",
        Some(Answer::new(200, vec![], b"{}")),
        None,
    ));
    let outcome = recorder.finish(Err("x"), None);
    // No main request was sent, so only the token call is listed.
    assert_eq!(outcome.exchanges.len(), 1);
    // Same timestamps: the later id (the main request) comes first.
    let oauth = entry(Kind::OAuth, 7);
    let mut main = entry(Kind::Main, 7);
    main.id = oauth.id + 1;
    timeline.push(&[oauth.clone(), main.clone()]);
    let order: Vec<u64> = timeline.sorted().iter().map(|e| e.id).collect();
    assert_eq!(order, [main.id, oauth.id]);
}

/// RunnerTimeline reads one run item: opening the same result again keeps
/// what was expanded; another result starts over but keeps the filter.
#[test]
fn the_runner_view_replaces_entries_per_result() {
    let mut timeline = Timeline::default();
    let a = [entry(Kind::Main, 1)];
    let b = [entry(Kind::Main, 2), entry(Kind::OAuth, 1)];
    timeline.replace(&a);
    timeline.expanded.insert(a[0].id);
    timeline.filter = Filter::OAuth;
    timeline.replace(&a);
    assert!(timeline.expanded.contains(&a[0].id));
    timeline.replace(&b);
    assert!(timeline.expanded.is_empty());
    assert_eq!(timeline.filter, Filter::OAuth);
    assert_eq!(timeline.entries.len(), 2);
    timeline.replace::<Exchange>(&[]);
    assert!(timeline.is_empty());
}

/// The status column: the numeric status, else "Error" for a failure.
#[test]
fn the_code_column_reads_like_timeline_item() {
    let mut e = entry(Kind::Main, 1);
    assert_eq!(e.code().as_deref(), Some("200"));
    e.response = None;
    assert_eq!(e.code(), None);
    e.error = Some("Cannot connect to proxy or host".into());
    assert_eq!(e.code().as_deref(), Some("Error"));
    // A head that arrived before the failure still shows its status.
    e.response = Some(Answer::new(503, vec![], b""));
    assert_eq!(e.code().as_deref(), Some("503"));
}

/// network/index.js returns `{ statusText: 'REQUEST_CANCELLED' }` for a
/// cancelled send and `error.code` (ECONNREFUSED, ENOTFOUND, …) for a
/// network error; TimelineItem shows that statusText in the code column.
#[test]
fn failures_show_bruno_status_text() {
    let mut e = entry(Kind::Main, 1);
    e.response = None;
    e.error = Some("request cancelled".into());
    assert_eq!(e.code().as_deref(), Some("REQUEST_CANCELLED"));
}

/// The recorder keeps at most 2 MiB of a response body and its full
/// size; the request body comes from the trace as sent.
#[test]
fn the_recorder_keeps_a_bounded_body_and_the_real_size() {
    let recorder = Recorder::default();
    let big = vec![b'x'; BODY_BYTES + 10];
    // Nothing reached the network: no main entry.
    let outcome = recorder.finish(Ok(&reply(200, big.clone())), None);
    assert!(outcome.exchanges.is_empty());
    let answer = Answer::new(200, vec![], &big);
    assert_eq!(
        (answer.body.len(), answer.size),
        (BODY_BYTES, BODY_BYTES + 10)
    );
}

/// Bodies cut inside a UTF-8 character, binary request bodies, a 64 KiB
/// header and a long unicode URL all draw in every tab.
#[test]
fn awkward_entries_draw_in_every_tab() {
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut text = "日本語".repeat(BODY_BYTES / 9 + 5).into_bytes();
    text.truncate(BODY_BYTES + 1);
    let mut e = entry(Kind::Main, 3);
    e.url = format!("http://例え.jp/{}", "パス".repeat(200));
    e.body = Arc::from(&[0u8, 159, 146, 150, 255, 0][..]);
    e.headers = vec![("x-big".into(), "v".repeat(64 * 1024))];
    e.response = Some(Answer {
        headers: vec![("content-type".into(), "application/json".into())],
        ..Answer::new(200, vec![], &text)
    });
    e.network = vec![
        LogLine {
            kind: LogKind::Separator,
            message: String::new(),
        },
        LogLine {
            kind: LogKind::RequestData,
            message: "\u{fffd}".repeat(5000),
        },
    ];
    let id = e.id;
    let mut timeline = Timeline::default();
    timeline.push(&[e]);
    timeline.expanded.insert(id);
    for detail in [Detail::Request, Detail::Response, Detail::Network] {
        timeline.details.insert(id, detail);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| timeline.show(ui, false));
        });
    }
    assert!(timeline.bodies.contains_key(&(id, true)));
    assert!(timeline.bodies.contains_key(&(id, false)));
}

/// Intl.RelativeTimeFormat('en', { numeric: 'auto' }) for future times and
/// the rounding edges (Math.round rounds halves up).
#[test]
fn relative_times_in_the_future_and_at_the_edges() {
    let now = at(10_000_000);
    let ahead = |secs: u64| relative_time(now + Duration::from_secs(secs), now);
    let ago_ms = |ms: u64| relative_time(now - Duration::from_millis(ms), now);
    assert_eq!(ahead(5), "in 5 seconds");
    assert_eq!(ahead(1), "in 1 second");
    assert_eq!(ahead(3_600), "in 1 hour");
    assert_eq!(ahead(86_400), "tomorrow");
    assert_eq!(ahead(604_800), "next week");
    assert_eq!(ahead(31_536_000), "next year");
    assert_eq!(ago_ms(400), "now");
    assert_eq!(ago_ms(500), "now", "Math.round(-0.5) is -0");
    assert_eq!(ago_ms(1_500), "1 second ago", "Math.round(-1.5) is -1");
    assert_eq!(ago_ms(59_600), "60 seconds ago");
    assert_eq!(ago_ms(2 * 86_400_000 + 43_200_000), "2 days ago");
}

/// Filter chips show only with other kinds; a chip whose kind disappears
/// falls back to All.
#[test]
fn the_filter_falls_back_to_all_when_its_kind_is_gone() {
    let ctx = Context::default();
    crate::theme::install(&ctx);
    let mut timeline = Timeline::default();
    timeline.push(&[entry(Kind::OAuth, 1), entry(Kind::Main, 2)]);
    timeline.filter = Filter::OAuth;
    let draw = |timeline: &mut Timeline| {
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| timeline.show(ui, false));
        });
    };
    draw(&mut timeline);
    assert_eq!(timeline.filter, Filter::OAuth);
    timeline.replace(&[entry(Kind::Main, 3)]);
    timeline.filter = Filter::OAuth;
    draw(&mut timeline);
    assert_eq!(timeline.filter, Filter::All);
}
