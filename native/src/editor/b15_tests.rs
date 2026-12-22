//! B15: the custom method box and the assertion table.
use super::{method, table_with, Columns};
use bruno_files::{Field, Request};
use eframe::egui::{self, CentralPanel, Event, Id, Key, Modifiers, RawInput};

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// Run frames of the custom method box, one per event list.
fn run(req: &mut Request, frames: Vec<Vec<Event>>) -> bool {
    let ctx = egui::Context::default();
    let id = Id::new("custom-method-test");
    let mut text = req.method.clone();
    ctx.data_mut(|d| d.insert_temp(id, method::start(&mut text)));
    for events in frames {
        let input = RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                if let Some(custom) = ui.data(|d| d.get_temp::<method::Custom>(id)) {
                    method::custom_box(ui, id, custom, req);
                }
            });
        });
    }
    ctx.data(|d| d.get_temp::<method::Custom>(id)).is_some()
}

#[test]
fn typing_a_custom_method_and_enter() {
    let mut req = Request {
        method: "POST".into(),
        ..Default::default()
    };
    let open = run(
        &mut req,
        vec![
            vec![],
            vec![Event::Text("purge".into())],
            vec![key(Key::Enter)],
            vec![],
        ],
    );
    assert_eq!(req.method, "PURGE");
    assert!(!open, "Enter closes the box");
}

#[test]
fn escape_on_an_empty_box_keeps_the_method_before() {
    let mut req = Request {
        method: "DELETE".into(),
        ..Default::default()
    };
    let open = run(&mut req, vec![vec![], vec![key(Key::Escape)], vec![]]);
    assert_eq!(req.method, "DELETE");
    assert!(!open);
    // Enter on an empty box picks GET, as Bruno's DEFAULT_METHOD.
    let mut req = Request {
        method: "DELETE".into(),
        ..Default::default()
    };
    run(&mut req, vec![vec![], vec![key(Key::Enter)], vec![]]);
    assert_eq!(req.method, "GET");
}

#[test]
fn the_box_stays_open_while_typing() {
    let mut req = Request::default();
    let open = run(
        &mut req,
        vec![
            vec![],
            vec![Event::Text("lo".into())],
            vec![Event::Text("ck".into())],
        ],
    );
    assert!(open);
    // The request keeps its method (the tab stays saved) while typing.
    assert_eq!(req.method, Request::default().method);
    let mut req = Request {
        method: "PUT".into(),
        ..Default::default()
    };
    assert!(run(
        &mut req,
        vec![vec![], vec![Event::Text("lock".into())]]
    ));
    assert_eq!(req.method, "PUT");
}

#[test]
fn the_assertion_table_draws_every_operator_kind() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut rows = vec![
        Field {
            name: "res.status".into(),
            value: "eq 200".into(),
            enabled: true,
            ..Default::default()
        },
        Field {
            name: "res.body".into(),
            value: "isJson".into(),
            enabled: true,
            ..Default::default()
        },
        Field {
            name: "res.body.名".into(),
            value: "contains 日本".into(),
            enabled: false,
            description: "note".into(),
            ..Default::default()
        },
    ];
    let before = rows.clone();
    for _ in 0..2 {
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let columns = Columns {
                    assert: true,
                    ..Columns::plain(true)
                };
                let edits = table_with(ui, &mut rows, columns);
                assert!(!edits.changed());
            });
        });
    }
    assert_eq!(rows, before, "drawing changes nothing");
}

/// Draw an assertion table, click the first `equals` operator label and
/// say whether a menu opened.
fn click_first_operator(rows: &mut Vec<Field>) -> bool {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let frame = |ctx: &egui::Context, rows: &mut Vec<Field>, events: Vec<Event>| {
        let input = RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let columns = Columns {
                    assert: true,
                    ..Columns::plain(true)
                };
                table_with(ui, rows, columns);
            });
        })
    };
    let out = frame(&ctx, rows, vec![]);
    let at = out
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == "equals" => {
                Some(text.pos + egui::vec2(8., text.galley.size().y / 2.))
            }
            _ => None,
        })
        .expect("an operator label");
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(&ctx, rows, vec![Event::PointerMoved(at)]);
    frame(&ctx, rows, vec![press(true)]);
    frame(&ctx, rows, vec![press(false)]);
    frame(&ctx, rows, vec![]);
    egui::Popup::is_any_open(&ctx)
}

#[test]
fn the_blank_assertion_row_has_no_operator_menu_until_named() {
    // Picking an operator on the blank row would add a row with no
    // expression, which cannot be saved: its label is no menu.
    let mut rows: Vec<Field> = Vec::new();
    assert!(!click_first_operator(&mut rows));
    assert!(rows.is_empty());
    // A named row's label opens the menu.
    let mut rows = vec![Field {
        name: "res.status".into(),
        value: "eq 200".into(),
        enabled: true,
        ..Default::default()
    }];
    assert!(click_first_operator(&mut rows));
    assert_eq!(rows.len(), 1);
}
