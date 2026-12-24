//! B15d: dragging table rows (RQ-068) and the plain variable warning on
//! Vars rows (RQ-121).
use super::*;
use eframe::egui::{self, pos2, CentralPanel, Event, PointerButton, RawInput, Rect};

fn field(name: &str) -> Field {
    Field {
        name: name.into(),
        value: "v".into(),
        enabled: true,
        ..Default::default()
    }
}

fn names(rows: &[Field]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn moving_a_row_splices_it_into_place() {
    let mut rows = vec![field("a"), field("b"), field("c")];
    assert!(move_row(&mut rows, 0, 2));
    assert_eq!(names(&rows), ["b", "c", "a"]);
    assert!(move_row(&mut rows, 2, 0));
    assert_eq!(names(&rows), ["a", "b", "c"]);
    assert!(!move_row(&mut rows, 1, 1));
    assert!(!move_row(&mut rows, 0, 3));
}

#[test]
fn the_drop_target_is_the_row_under_the_pointer() {
    let row = |i: usize, top: f32| (i, Rect::from_min_size(pos2(0., top), egui::vec2(100., 34.)));
    let rows = [row(0, 30.), row(1, 64.), row(2, 98.)];
    assert_eq!(drop_target(&rows, 70.), Some(1));
    assert_eq!(drop_target(&rows, 5.), Some(0));
    assert_eq!(drop_target(&rows, 500.), Some(2));
    assert_eq!(drop_target(&[], 5.), None);
}

/// Drag the first row's grip down onto the third row of a real table.
#[test]
fn dragging_the_grip_reorders_the_table() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut rows = vec![field("a"), field("b"), field("c")];
    let mut frame = |events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), egui::vec2(800., 600.))),
            events,
            ..Default::default()
        };
        let mut changed = false;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                changed |= table_with(ui, &mut rows, Columns::plain(true)).changed();
            });
        });
        changed
    };
    frame(vec![]);
    // The panel has an 8 px margin; the header is 30 px, rows 34 px.
    let grip = pos2(8. + 9., 8. + 30. + 17.);
    let third = pos2(8. + 9., 8. + 30. + 2. * 34. + 17.);
    frame(vec![Event::PointerMoved(grip)]);
    frame(vec![Event::PointerButton {
        pos: grip,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    for step in 1..=6 {
        let y = grip.y + (third.y - grip.y) * step as f32 / 6.;
        frame(vec![Event::PointerMoved(pos2(grip.x, y))]);
    }
    let changed = frame(vec![Event::PointerButton {
        pos: third,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);
    assert!(changed);
    assert_eq!(names(&rows), ["b", "c", "a"]);
}

#[test]
fn a_sorted_table_keeps_its_rows_in_place() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut rows = vec![field("b"), field("a")];
    let mut sort = Sort::default();
    sort.cycle(&rows);
    assert_ne!(sort.mode, SortMode::Default);
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let columns = Columns {
                sort: Some(&mut sort),
                ..Columns::plain(true)
            };
            table_with(ui, &mut rows, columns);
        });
    });
    assert_eq!(names(&rows), ["b", "a"]);
}

#[test]
fn vars_rows_used_by_sensitive_fields_are_warned() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut rows = vec![field("token"), field("other")];
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let columns = Columns {
                warned: vec!["token".into()],
                ..Columns::plain(true)
            };
            assert!(!table_with(ui, &mut rows, columns).changed());
        });
    });
}
