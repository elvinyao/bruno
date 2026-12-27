//! B13: gRPC response tabs, method loading toasts, grpcurl, message list.
use super::*;

fn methods() -> Vec<Method> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("m.proto"),
        r#"syntax = "proto3";
package demo;
message M { string text = 1; }
service Echo { rpc Say(M) returns (M); rpc Chat(stream M) returns (stream M); }
"#,
    )
    .unwrap();
    let pool = protox::Compiler::new([dir.path()])
        .unwrap()
        .open_files(["m.proto"])
        .unwrap()
        .descriptor_pool();
    pool.services()
        .flat_map(|s| s.methods().collect::<Vec<_>>())
        .map(Method::new)
        .collect()
}

#[test]
fn response_collects_outputs_and_errors() {
    let mut response = Response::started(true);
    assert_eq!(
        response::status_label(response.status.as_ref().unwrap()),
        "STREAMING"
    );
    response.output(wire::Output::Headers(vec![("x-a".into(), "1".into())]));
    response.output(wire::Output::Message(1, "{}".into()));
    response.output(wire::Output::Message(2, "{\"a\": 1}".into()));
    assert_eq!(response.messages.len(), 2);
    assert_eq!(response.expanded, Some(0));
    let mut status = tonic::Status::not_found("missing");
    status.metadata_mut().insert("x-tail", "t".parse().unwrap());
    response.finish(Err(status.into()), Duration::from_millis(12));
    assert_eq!(
        response::status_label(response.status.as_ref().unwrap()),
        "5 Not Found"
    );
    assert_eq!(response.error.as_deref(), Some("missing"));
    assert!(response
        .trailers
        .iter()
        .any(|(k, v)| k == "x-tail" && v == "t"));
    let mut plain = Response::started(false);
    assert_eq!(
        response::status_label(plain.status.as_ref().unwrap()),
        "PENDING"
    );
    plain.finish(Err(anyhow::anyhow!("connection refused")), Duration::ZERO);
    assert_eq!(
        response::status_label(plain.status.as_ref().unwrap()),
        "Call failed"
    );
    plain.finish(Ok(()), Duration::ZERO);
    assert_eq!(
        response::status_label(plain.status.as_ref().unwrap()),
        "0 OK"
    );
}

#[test]
fn loading_methods_posts_bruno_toasts() {
    let ctx = egui::Context::default();
    let mut workspace = Workspace::default();
    workspace.methods_loaded(&ctx, Ok(methods()), Source::Proto, None);
    assert!(!workspace.reflection);
    workspace.methods_loaded(&ctx, Ok(methods()), Source::Reflection, None);
    assert!(workspace.reflection);
    workspace.methods_loaded(&ctx, Err(anyhow::anyhow!("down")), Source::Reflection, None);
    workspace.methods_loaded(&ctx, Err(anyhow::anyhow!("bad proto")), Source::Proto, None);
    let texts: Vec<String> = toast::posted(&ctx).into_iter().map(|(_, t)| t).collect();
    assert_eq!(
        texts,
        [
            "Loaded 2 gRPC methods from proto file",
            "Loaded 2 gRPC methods from reflection",
            "Failed to load gRPC methods: down",
            "Failed to load gRPC methods",
        ]
    );
    assert!(workspace.methods.is_empty());
}

#[test]
fn opening_picks_mode_from_proto_path() {
    let mut workspace = Workspace::default();
    let mut doc = Document::new();
    doc.request.proto = "a.proto".into();
    workspace.open(doc);
    assert!(!workspace.reflection && workspace.auto_load);
    let mut doc = Document::new();
    doc.request.url = String::new();
    workspace.doc = Document::new();
    workspace.open(doc);
    assert!(workspace.reflection && !workspace.auto_load);
}

#[test]
fn grpcurl_resolves_metadata_and_auth() -> Result<()> {
    let rt = Runtime::new()?;
    let mut workspace = Workspace::default();
    // Validation comes first, as Bruno's toasts.
    workspace.doc.request.url.clear();
    workspace.grpcurl(&rt, Collection::default());
    workspace.doc.request.url = "grpc://localhost:50051".into();
    workspace.grpcurl(&rt, Collection::default());
    let texts: Vec<String> = workspace.picker.toasts.drain(..).map(|(_, t)| t).collect();
    assert_eq!(
        texts,
        [
            "Please enter a valid gRPC server URL",
            "Please select a gRPC method"
        ]
    );
    workspace.doc.request.method = "/demo.Echo/Say".into();
    workspace.doc.request.vars.insert("who".into(), "界".into());
    workspace.doc.request.messages[0].value = "{\"text\": \"{{who}}\"}".into();
    workspace.doc.request.metadata.push(Row {
        name: "x-user".into(),
        value: "{{who}}".into(),
        ..Default::default()
    });
    workspace.doc.request.set_auth("bearer");
    workspace
        .doc
        .request
        .set_auth_field("token", "secret".into());
    workspace.grpcurl(&rt, Collection::default());
    let job = workspace.job.take().unwrap();
    let event = job.events.recv_timeout(Duration::from_secs(10))?;
    let Event::Grpcurl(command) = event else {
        panic!("expected a grpcurl command");
    };
    let command = command?;
    assert!(command.starts_with("grpcurl -plaintext"), "{command}");
    assert!(command.contains("-H \"x-user: 界\""), "{command}");
    assert!(
        command.contains("-H \"authorization: Bearer secret\""),
        "{command}"
    );
    assert!(command.contains("-d '{\"text\": \"界\"}'"), "{command}");
    assert!(
        command.ends_with("localhost:50051 demo.Echo/Say"),
        "{command}"
    );
    Ok(())
}

#[test]
fn message_list_follows_method_kind() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let rt = Runtime::new().unwrap();
    let mut workspace = Workspace {
        methods: methods(),
        ..Default::default()
    };
    workspace.doc.request.messages.push(Row::message(2));
    for (method, kind) in [
        ("/demo.Echo/Say", "unary"),
        ("/demo.Echo/Chat", "bidi-streaming"),
    ] {
        workspace.doc.request.method = method.into();
        assert_eq!(workspace.kind(), kind);
        assert_eq!(workspace.client_streaming(), kind != "unary");
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                workspace.show(ui, &rt, None, &Selection::default());
            });
        });
        assert!(!output.shapes.is_empty());
    }
    // Both messages stay in the document either way.
    assert_eq!(workspace.doc.request.messages.len(), 2);
    workspace.doc.request.messages.clear();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            workspace.show(ui, &rt, None, &Selection::default());
        });
    });
}

#[test]
fn prettify_message_reports_invalid_json() {
    let mut toasts = Vec::new();
    let mut row = Row {
        value: "{\"a\":[1,2]}".into(),
        ..Default::default()
    };
    pickers_prettify(&mut row, &mut toasts);
    assert_eq!(row.value, "{\n  \"a\": [\n    1,\n    2\n  ]\n}");
    row.value = "{oops".into();
    pickers_prettify(&mut row, &mut toasts);
    assert_eq!(toasts[0].1, "Unable to prettify. Invalid JSON format.");
}

fn pickers_prettify(row: &mut Row, toasts: &mut Vec<(Toast, String)>) {
    super::pickers::prettify_message(row, toasts);
}

/// Review B13: a grpcurl build is no call, so cancelling it (as a method
/// switch does) leaves the response alone; a call's cancel still reports.
#[test]
fn cancelling_a_grpcurl_job_is_not_a_cancelled_call() {
    let ctx = egui::Context::default();
    let rt = Runtime::new().unwrap();
    let mut workspace = Workspace::default();
    let (_tx, events) = mpsc::channel();
    let task = rt.spawn(std::future::pending::<()>());
    workspace.spawn_job(task, events, JobKind::Grpcurl);
    assert!(!workspace.job_is(JobKind::Call));
    workspace.cancel(&ctx);
    assert!(workspace.job.is_none());
    assert!(workspace.response.status.is_none());
    let (_tx, events) = mpsc::channel();
    let task = rt.spawn(std::future::pending::<()>());
    workspace.spawn_job(task, events, JobKind::Call);
    workspace.cancel(&ctx);
    assert_eq!(
        response::status_label(workspace.response.status.as_ref().unwrap()),
        "1 Cancelled"
    );
}

/// Bruno's `reconcileSelectedMethod`: a saved method missing from the
/// loaded list is cleared; an empty list leaves it.
#[test]
fn loaded_methods_clear_a_missing_saved_method() {
    let ctx = egui::Context::default();
    let mut workspace = Workspace::default();
    workspace.doc.request.method = "/demo.Gone/Call".into();
    workspace.doc.request.kind = "unary".into();
    workspace.methods_loaded(&ctx, Ok(vec![]), Source::Reflection, None);
    assert_eq!(workspace.doc.request.method, "/demo.Gone/Call");
    workspace.methods_loaded(&ctx, Ok(methods()), Source::Reflection, None);
    assert!(workspace.doc.request.method.is_empty());
    assert!(workspace.doc.request.kind.is_empty());
    workspace.doc.request.method = "/demo.Echo/Say".into();
    workspace.methods_loaded(&ctx, Ok(methods()), Source::Proto, None);
    assert_eq!(workspace.doc.request.method, "/demo.Echo/Say");
}

/// Review B13: a message past 256 KB is shown as plain rows that only lay
/// out what is on screen, so a frame stays cheap.
#[test]
fn large_message_draws_only_visible_rows() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let items: Vec<String> = (0..60_000)
        .map(|i| format!("  \"key{i}\": \"界{i}\""))
        .collect();
    let body = format!("{{\n{}\n}}", items.join(",\n"));
    assert!(body.len() > response::LARGE_MESSAGE);
    for count in [1, 2] {
        let mut response = Response::started(false);
        for _ in 0..count {
            response.output(wire::Output::Message(1, body.clone()));
        }
        response.finish(Ok(()), Duration::ZERO);
        let mut frame = || {
            let start = Instant::now();
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    response.show(ui);
                });
            });
            start.elapsed()
        };
        frame();
        let slowest = (0..3).map(|_| frame()).max().unwrap();
        assert!(
            slowest < crate::test_time::scaled(std::time::Duration::from_millis(150)),
            "{count}: {slowest:?} a frame"
        );
    }
    let rows = response::row_ranges(&"界".repeat(2000));
    assert!(rows.iter().all(|r| r.len() <= 1026), "{rows:?}");
    assert_eq!(rows.iter().map(|r| r.len()).sum::<usize>(), 6000);
}

/// PR-120: after Add Message the list scrolls to its end, as Bruno's does.
#[test]
fn add_message_scrolls_to_the_end() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let rt = Runtime::new().unwrap();
    let mut workspace = Workspace {
        methods: methods(),
        ..Default::default()
    };
    workspace.doc.request.method = "/demo.Echo/Chat".into();
    for n in 2..=8 {
        workspace.doc.request.messages.push(Row::message(n));
    }
    let mut time = 0.;
    let mut frame = |workspace: &mut Workspace| {
        time += 0.25;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                workspace.show(ui, &rt, None, &Selection::default());
            });
        });
    };
    frame(&mut workspace);
    assert_eq!(workspace.picker.messages_offset, 0.);
    // What the Add Message button does.
    workspace.doc.request.messages.push(Row::message(9));
    workspace.picker.scroll_to_end = true;
    frame(&mut workspace);
    assert!(!workspace.picker.scroll_to_end);
    // The scroll is animated over a few frames.
    for _ in 0..6 {
        frame(&mut workspace);
    }
    assert!(
        workspace.picker.messages_offset > 100.,
        "{}",
        workspace.picker.messages_offset
    );
}
