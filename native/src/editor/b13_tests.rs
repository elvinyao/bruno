//! B13: a cURL command pasted into the URL box.
use super::paste_curl;
use bruno_files::Request;
use eframe::egui::{self, CentralPanel, Event, RawInput};

fn paste(req: &mut Request, text: &str, focused: bool) -> bool {
    let ctx = egui::Context::default();
    let mut id = None;
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let url = ui.id().with("url");
            if focused {
                ui.memory_mut(|m| m.request_focus(url));
            }
            id = Some(url);
        });
    });
    let mut done = false;
    let mut left = 0;
    let input = RawInput {
        events: vec![Event::Paste(text.into())],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            done = paste_curl(ui, id.unwrap(), req);
            left = ui.input(|i| i.events.len());
        });
    });
    // The handled paste does not reach the URL box.
    assert_eq!(left == 0, done || (focused && crate::curl::is_curl(text)));
    done
}

#[test]
fn curl_paste_fills_the_request() {
    let mut req = Request::default();
    assert!(paste(&mut req, "curl -X PUT https://e.com/a?b=1 -H 'X: 1' -d '{\"a\":1}' -H 'content-type: application/json'", true));
    assert_eq!(req.method, "PUT");
    assert_eq!(req.url, "https://e.com/a?b=1");
    assert_eq!(req.params.len(), 1);
    assert_eq!(req.body_type, "json");
    assert_eq!(req.headers.len(), 2);
    // Not a cURL command, or the URL box not focused: left alone.
    let mut req = Request::default();
    assert!(!paste(&mut req, "https://e.com", true));
    assert!(!paste(&mut req, "curl https://e.com", false));
    assert!(req.url.is_empty());
    // An invalid command is refused, the paste is still taken.
    assert!(!paste(&mut req, "curl -H 'a: b'", true));
    assert!(req.url.is_empty());
}
