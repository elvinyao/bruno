//! B21: the gRPC response's script errors card and its icon.
use super::response::{error_kind, Response, Tab};
use eframe::egui::{self, Pos2, RawInput, Rect, Shape};

fn painted(
    ctx: &egui::Context,
    response: &mut Response,
    events: Vec<egui::Event>,
) -> Vec<(String, Rect)> {
    let output = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900., 600.))),
            events,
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
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        })
        .collect()
}

#[test]
fn hook_phases_map_to_bruno_error_kinds() {
    for hook in [
        "grpc:before-call-start",
        "grpc:before-message-send",
        "grpc:after-message-receive",
        "grpc:after-call-end",
    ] {
        assert_eq!(error_kind(hook), hook);
    }
    assert_eq!(error_kind("tests"), "test");
}

#[test]
fn script_errors_show_in_a_card_and_the_icon_reopens_it() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut response = Response::started(false);
    response.script_error("grpc:before-call-start", "boom");
    // One message per kind, as Bruno keeps.
    response.script_error("grpc:before-message-send", "second");
    response.script_error("grpc:after-call-end", "late");
    assert!(response.alerts.has_errors());
    let texts: Vec<String> = painted(&ctx, &mut response, vec![])
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    for want in [
        "3 errors",
        "Before Call Start",
        "boom",
        "Before Message Send",
        "second",
        "After Call End",
        "late",
    ] {
        assert!(texts.iter().any(|t| t == want), "{want} missing: {texts:?}");
    }
    // A hook that fails again (one per message) keeps its latest error.
    response.script_error("grpc:before-message-send", "third");
    let texts: Vec<String> = painted(&ctx, &mut response, vec![])
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(texts.iter().any(|t| t == "third"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "second"), "{texts:?}");
    // Away from the Response tab the card counts as closed: the icon shows
    // and brings the Response tab back.
    response.tab = Tab::Metadata;
    let shown = painted(&ctx, &mut response, vec![]);
    assert!(response.alerts.card_closed(false));
    let (_, at) = shown
        .iter()
        .find(|(t, _)| t == "3")
        .cloned()
        .unwrap_or_else(|| panic!("icon count missing: {shown:?}"));
    let press = |pressed| egui::Event::PointerButton {
        pos: at.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    painted(
        &ctx,
        &mut response,
        vec![egui::Event::PointerMoved(at.center())],
    );
    painted(&ctx, &mut response, vec![press(true)]);
    painted(&ctx, &mut response, vec![press(false)]);
    assert!(response.tab == Tab::Response);
    // A new call starts without them.
    let next = response.carry(Response::started(false));
    assert!(!next.alerts.has_errors());
}
