//! QA B21: the gRPC response's script errors card against Bruno's
//! utils/response-pane-errors (SCRIPT_ERROR_LABELS), which lists each gRPC
//! hook as its own error.
use super::response::Response;
use eframe::egui::{self, Pos2, RawInput, Rect, Shape};

fn texts(ctx: &egui::Context, response: &mut Response) -> Vec<String> {
    let output = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 600.))),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                response.show(ui);
            });
        },
    );
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Bruno: "Before Call Start", "Before Message Send", "After Message
/// Receive" and "After Call End" are separate entries, one per hook.
#[test]
fn each_grpc_hook_error_keeps_its_own_label() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut response = Response::started(false);
    response.script_error("grpc:before-call-start", "first");
    response.script_error("grpc:before-message-send", "second");
    response.script_error("grpc:after-message-receive", "third");
    response.script_error("grpc:after-call-end", "fourth");
    let shown = texts(&ctx, &mut response);
    for want in [
        "4 errors",
        "Before Call Start",
        "Before Message Send",
        "After Message Receive",
        "After Call End",
        "second",
        "third",
    ] {
        assert!(shown.iter().any(|t| t == want), "{want} missing: {shown:?}");
    }
}

/// A failing test alone is Bruno's "Test Script Error" card.
#[test]
fn a_test_error_is_labelled_test() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut response = Response::started(false);
    response.script_error("tests", "expected 1 to equal 2");
    let shown = texts(&ctx, &mut response);
    assert!(shown.iter().any(|t| t == "Test Script Error"), "{shown:?}");
    assert!(
        shown.iter().any(|t| t.contains("expected 1 to equal 2")),
        "{shown:?}"
    );
}
