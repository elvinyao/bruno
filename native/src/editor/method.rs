//! Bruno's `+ Add Custom` method entry (HttpMethodSelector): the method
//! label turns into a text box that upper-cases what is typed.

use super::{graphql_choice, method_color, METHODS};
use crate::theme::*;
use bruno_files::Request;
use eframe::egui::*;

/// The custom method box while it is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Custom {
    /// The method chosen before the box opened.
    pub previous: String,
    /// The box has taken the keyboard focus (from its second frame on).
    pub focused: bool,
    /// What the box holds. The request keeps its method until the box
    /// closes, so opening it does not make the tab unsaved.
    pub text: String,
}

/// Open the box: the method is cleared for typing.
pub fn start(method: &mut String) -> Custom {
    let previous = std::mem::take(method);
    Custom {
        previous,
        ..Default::default()
    }
}

/// What was typed, as the method: upper case.
pub fn typed(method: &mut String) {
    let upper = method.to_uppercase();
    if *method != upper {
        *method = upper;
    }
}

/// How the box closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    /// Enter: an empty box means GET.
    Enter,
    /// Escape or a click elsewhere: an empty box keeps the method chosen
    /// before.
    Leave,
}

/// Close the box and settle the method. Only an empty box falls back:
/// Bruno keeps any text, spaces too (`value ? value.toUpperCase() : …`).
pub fn finish(method: &mut String, custom: Custom, how: Close) {
    typed(method);
    if method.is_empty() {
        *method = match how {
            Close::Enter => "GET".into(),
            Close::Leave => custom.previous,
        };
    }
}

/// Close the box over the request's method: whether the method changed.
pub fn commit(method: &mut String, mut custom: Custom, how: Close) -> bool {
    let mut text = std::mem::take(&mut custom.text);
    finish(&mut text, custom, how);
    if *method == text {
        return false;
    }
    *method = text;
    true
}

/// The method label and its dropdown: the standard methods, GraphQL and
/// Bruno's `+ Add Custom`.
pub(super) fn menu(ui: &mut Ui, custom_id: Id, req: &mut Request) -> bool {
    let mut edited = false;
    let method = ui
        .add(
            Label::new(
                RichText::new(&req.method)
                    .size(12.)
                    .color(method_color(&req.method)),
            )
            .sense(Sense::click())
            .selectable(false),
        )
        .on_hover_text(&req.method);
    Popup::menu(&method).show(|ui| {
        for method in METHODS {
            if req.body_type == "graphql" && !matches!(method, "GET" | "POST") {
                continue;
            }
            edited |= ui
                .selectable_value(
                    &mut req.method,
                    method.into(),
                    RichText::new(method).color(method_color(method)),
                )
                .changed();
        }
        if req.body_type != "graphql" {
            if ui
                .button(RichText::new("+ Add Custom").color(blue()))
                .clicked()
            {
                // The request keeps its method until the box closes.
                let mut text = req.method.clone();
                let custom = start(&mut text);
                ui.data_mut(|d| d.insert_temp(custom_id, custom));
            }
            ui.separator();
            edited |= graphql_choice(ui, req);
        }
    });
    edited
}

/// The custom method box: typed text upper-cased; Enter, Escape or a
/// click elsewhere closes it and puts the method in the request.
pub(super) fn custom_box(
    ui: &mut Ui,
    custom_id: Id,
    mut custom: Custom,
    req: &mut Request,
) -> bool {
    let input_id = custom_id.with("input");
    let chars = custom.text.chars().count().clamp(4, 16) as f32;
    let color = method_color(&custom.text);
    let response = ui.add(
        TextEdit::singleline(&mut custom.text)
            .id(input_id)
            .font(FontId::proportional(12.))
            .text_color(color)
            .desired_width(chars * 8. + 8.),
    );
    if response.changed() {
        typed(&mut custom.text);
    }
    if !custom.focused {
        // The first frame: take the focus; closing is checked from now on.
        response.request_focus();
        custom.focused = true;
        ui.data_mut(|d| d.insert_temp(custom_id, custom));
        return false;
    }
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let close = if response.lost_focus() && enter {
        Some(Close::Enter)
    } else if !response.has_focus() {
        // Escape, Tab or a click elsewhere.
        Some(Close::Leave)
    } else {
        None
    };
    match close {
        Some(how) => {
            ui.data_mut(|d| d.remove::<Custom>(custom_id));
            commit(&mut req.method, custom, how)
        }
        None => {
            ui.data_mut(|d| d.insert_temp(custom_id, custom));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_methods_follow_http_method_selector() {
        let mut method = "POST".to_owned();
        let custom = start(&mut method);
        assert_eq!(method, "");
        method.push_str("purge");
        typed(&mut method);
        assert_eq!(method, "PURGE");
        finish(&mut method, custom, Close::Enter);
        assert_eq!(method, "PURGE");
        // Enter on an empty box: GET.
        let custom = start(&mut method);
        finish(&mut method, custom, Close::Enter);
        assert_eq!(method, "GET");
        // Escape or blur on an empty box: the method before.
        let mut method = "DELETE".to_owned();
        let custom = start(&mut method);
        finish(&mut method, custom, Close::Leave);
        assert_eq!(method, "DELETE");
        // Escape after typing keeps what was typed, as Bruno's blur does.
        let custom = start(&mut method);
        method.push_str("lock");
        finish(&mut method, custom, Close::Leave);
        assert_eq!(method, "LOCK");
        // Non-ASCII text upper-cases by character.
        let mut method = "ß".to_owned();
        typed(&mut method);
        assert_eq!(method, "SS");
    }

    /// Opening `+ Add Custom` leaves the request's method (so the tab is
    /// not unsaved) until a value is committed.
    #[test]
    fn the_request_keeps_its_method_until_the_box_closes() {
        let mut method = "POST".to_owned();
        let mut text = method.clone();
        let mut custom = start(&mut text);
        assert_eq!((method.as_str(), custom.text.as_str()), ("POST", ""));
        // Leaving an empty box changes nothing.
        assert!(!commit(&mut method, custom.clone(), Close::Leave));
        assert_eq!(method, "POST");
        custom.text = "purge".into();
        typed(&mut custom.text);
        assert_eq!(method, "POST");
        assert!(commit(&mut method, custom, Close::Enter));
        assert_eq!(method, "PURGE");
    }

    #[test]
    fn opening_the_box_in_the_bar_does_not_edit_the_request() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let mut req = Request {
            method: "POST".into(),
            ..Default::default()
        };
        let id = Id::new("custom-method-test");
        let mut text = req.method.clone();
        ctx.data_mut(|d| d.insert_temp(id, start(&mut text)));
        for _ in 0..3 {
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    if let Some(custom) = ui.data(|d| d.get_temp::<Custom>(id)) {
                        assert!(!custom_box(ui, id, custom, &mut req));
                    }
                });
            });
        }
        assert_eq!(req.method, "POST");
    }
}
