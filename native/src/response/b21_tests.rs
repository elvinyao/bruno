//! B21: selecting text in the response body (for copying and "Set as
//! variable") without making long bodies slower to draw.
use super::*;

fn reply(raw: &[u8]) -> Reply {
    Reply {
        status: 200,
        elapsed: Duration::ZERO,
        headers: vec![("content-type".into(), "application/json".into())],
        view: Arc::new(Body::new(raw)),
        raw: Arc::from(raw),
        failed: false,
        reason: None,
        url: String::new(),
        results: Default::default(),
        logs: vec![],
        errors: vec![],
        script_errors: vec![],
    }
}

#[test]
fn words_and_selected_text_come_from_the_body() {
    let body = Body::text(
        "{\n  \"token\": \"ab_c1\",\n  \"n\": 2\n}".into(),
        Lang::Json,
    );
    let at = body.text.find("b_c").unwrap();
    let word = body.word_at(at);
    assert_eq!(body.selected(word), "ab_c1");
    assert_eq!(body.selected(0..1), "{");
    assert_eq!(body.selected(5..1000), "", "out of range selects nothing");
}

#[test]
fn a_selection_over_a_10_mib_body_costs_only_the_rows_in_view() {
    let item = r#"{"id":12345,"name":"東京 item","tags":["a","b"]},"#;
    let mut json = String::from("[");
    while json.len() < 10 * 1024 * 1024 {
        json.push_str(item);
    }
    json.push_str("{}]");
    let r = reply(json.as_bytes());
    let mut viewer = Viewer::default();
    viewer.on_reply(&r);
    viewer.preview = false;
    // Past Bruno's Large Response Warning.
    viewer.large_shown = true;
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let frame = |viewer: &mut Viewer, events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            ..Default::default()
        };
        let start = Instant::now();
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let host = Host {
                    path: None,
                    stacked: false,
                };
                let _ = viewer.show(ui, &r, host);
            });
        });
        start.elapsed()
    };
    frame(&mut viewer, vec![]);
    frame(&mut viewer, vec![]);
    assert_ne!(viewer.selection.body, 0, "the body is drawn");
    // Select from the start to the very end: every row is selected, only
    // those in view are painted.
    let len = r.view.text.len();
    viewer.selection.anchor = 0;
    viewer.selection.head = len;
    frame(&mut viewer, vec![]);
    let took = frame(&mut viewer, vec![]);
    assert!(
        took < crate::test_time::scaled(Duration::from_millis(500)),
        "{took:?}"
    );
    assert_eq!(viewer.selection.range(), 0..len, "the selection is kept");
    // A press-and-drag in the body starts a new selection.
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let from = pos2(120., 260.);
    let to = pos2(300., 340.);
    frame(&mut viewer, vec![Event::PointerMoved(from)]);
    frame(&mut viewer, vec![press(from, true)]);
    for i in 1..=6 {
        let t = i as f32 / 6.;
        frame(
            &mut viewer,
            vec![Event::PointerMoved(from + (to - from) * t)],
        );
    }
    frame(&mut viewer, vec![press(to, false)]);
    let range = viewer.selection.range();
    assert!(!range.is_empty() && range.end < 10_000, "{range:?}");
    assert!(!viewer.selection.dragging);
    // Copy puts the selected text on the clipboard.
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
        events: vec![Event::Copy],
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let host = Host {
                path: None,
                stacked: false,
            };
            let _ = viewer.show(ui, &r, host);
        });
    });
    let copied: Vec<_> = output
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(copied, [r.view.text[range].to_owned()]);
}

#[test]
fn a_new_body_drops_the_selection() {
    let a = reply(br#"{"a":1}"#);
    let b = reply(br#"{"b":2}"#);
    let mut viewer = Viewer::default();
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let show = |viewer: &mut Viewer, r: &Reply| {
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = viewer.show(
                    ui,
                    r,
                    Host {
                        path: None,
                        stacked: false,
                    },
                );
            });
        });
    };
    viewer.on_reply(&a);
    viewer.preview = false;
    show(&mut viewer, &a);
    viewer.selection.anchor = 0;
    viewer.selection.head = 3;
    show(&mut viewer, &a);
    assert_eq!(viewer.selection.range(), 0..3);
    viewer.on_reply(&b);
    viewer.preview = false;
    show(&mut viewer, &b);
    assert!(viewer.selection.range().is_empty());
}

#[test]
fn error_details_show_source_code_and_stack_toggle() {
    use super::timeline::{ErrorContext, PaneError};
    let mut error = PaneError::script("post-response", "boom");
    error.context = Some(Arc::new(ErrorContext {
        file: "a.bru".into(),
        line: 2,
        lines: vec![(1, "one();".into(), false), (2, "boom();".into(), true)],
        error_type: "ReferenceError".into(),
        stack: Some("    at <eval> (a.bru:2:1)".into()),
    }));
    let mut alerts = alerts::Alerts::default();
    alerts.set(vec![error], vec![]);
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let frame = |alerts: &mut alerts::Alerts, events: Vec<Event>| {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| alerts.show(ui, true));
            },
        );
        let mut texts = Vec::new();
        for shape in &output.shapes {
            if let epaint::Shape::Text(t) = &shape.shape {
                texts.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
            }
        }
        texts
    };
    let texts = frame(&mut alerts, vec![]);
    let shown: Vec<&str> = texts.iter().map(|(t, _)| t.as_str()).collect();
    for expected in [
        "Request",
        "a.bru:2",
        "> boom();",
        "  one();",
        "ReferenceError: boom",
        "Show stack trace",
    ] {
        assert!(shown.contains(&expected), "{expected}: {shown:?}");
    }
    let click = |rect: Rect| {
        let at = rect.center();
        vec![
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let toggle = texts
        .iter()
        .find(|(t, _)| t == "Show stack trace")
        .unwrap()
        .1;
    frame(&mut alerts, click(toggle));
    let texts = frame(&mut alerts, vec![]);
    assert!(texts.iter().any(|(t, _)| t == "Hide stack trace"));
    assert!(texts
        .iter()
        .any(|(t, _)| t.contains("at <eval> (a.bru:2:1)")));
    // The location opens the script.
    let link = texts.iter().find(|(t, _)| t == "a.bru:2").unwrap().1;
    frame(&mut alerts, click(link));
    assert_eq!(alerts.take_jump(), Some("post-response"));
}
