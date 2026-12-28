//! QA B21: "Set as variable" through the real code editor: a selection made
//! with the pointer, then a right-click on it (SetAsVariableMenu).
use super::*;
use crate::varpanel::{AddScope, AddTarget};

fn painted_of(output: &FullOutput) -> Vec<(String, Rect)> {
    output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        })
        .collect()
}

struct Editor {
    ctx: Context,
    text: String,
    changed: bool,
    painted: Vec<(String, Rect)>,
}

impl Editor {
    fn new(text: &str) -> Self {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let mut editor = Self {
            ctx,
            text: text.into(),
            changed: false,
            painted: vec![],
        };
        editor.step(vec![]);
        editor.step(vec![]);
        editor
    }

    fn step(&mut self, events: Vec<Event>) {
        let Self { ctx, text, .. } = self;
        let mut changed = false;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                set_card_context(
                    ctx,
                    Arc::new(CardContext {
                        targets: vec![AddTarget {
                            scope: AddScope::Request,
                            label: "Request Variable".into(),
                            enabled: true,
                        }],
                        initial: Some(AddScope::Request),
                        set_as_variable: true,
                    }),
                );
                CentralPanel::default().show(ctx, |ui| {
                    changed = code(ui, text, "", Mode::Plain);
                });
            },
        );
        self.changed |= changed;
        self.painted = painted_of(&output);
    }

    fn find(&self, text: &str) -> Option<Rect> {
        self.painted
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, r)| *r)
    }

    fn press(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        self.step(vec![Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn click(&mut self, pos: Pos2, button: PointerButton) {
        self.step(vec![Event::PointerMoved(pos)]);
        self.press(pos, button, true);
        self.press(pos, button, false);
        self.step(vec![]);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.step(vec![Event::PointerMoved(from)]);
        self.press(from, PointerButton::Primary, true);
        for i in 1..=8 {
            let t = i as f32 / 8.;
            self.step(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        self.press(to, PointerButton::Primary, false);
        self.step(vec![]);
    }
}

/// Bruno's SetAsVariableMenu opens on a right-click over a selection.
#[test]
fn right_click_on_a_pointer_selection_opens_the_menu() {
    let mut editor = Editor::new("token-value");
    let at = editor.find("token-value").expect("the editor text");
    editor.drag(
        at.left_center() - vec2(1., 0.),
        at.right_center() + vec2(4., 0.),
    );
    let range = TextEdit::load_state(&editor.ctx, editor_id(&editor.ctx))
        .and_then(|s| s.cursor.char_range());
    assert!(
        range.is_some_and(|r| !r.as_sorted_char_range().is_empty()),
        "the drag selects text: {range:?}"
    );
    let id = editor_id(&editor.ctx);
    editor.step(vec![Event::PointerMoved(at.center())]);
    editor.press(at.center(), PointerButton::Secondary, true);
    let after_press = TextEdit::load_state(&editor.ctx, id).and_then(|s| s.cursor.char_range());
    editor.press(at.center(), PointerButton::Secondary, false);
    editor.step(vec![]);
    assert!(
        after_press.is_some_and(|r| !r.as_sorted_char_range().is_empty()),
        "the right press keeps the selection: {after_press:?}"
    );
    assert!(
        editor.find("Set as variable").is_some(),
        "{:?}",
        editor.painted
    );
    // Through the popover to the end: the selection becomes {{name}}.
    let item = editor.find("Set as variable").unwrap();
    editor.click(item.center(), PointerButton::Primary);
    editor.step(vec![]);
    editor.step(vec![Event::Text("tok".into())]);
    let save = editor.find("Set Variable").expect("Set Variable");
    editor.click(save.center(), PointerButton::Primary);
    // The app writes the variable; the selection is replaced once it
    // answers that the write succeeded (Bruno's `.then`).
    let Some(CardAction::SetFromSelection { id, name, .. }) = take_card_action(&editor.ctx) else {
        panic!("no Set as variable action");
    };
    assert_eq!(name, "tok");
    assert_eq!(editor.text, "token-value");
    answer_set_as_variable(
        &editor.ctx,
        id,
        SetAsVariableSaved::Done {
            save_request: false,
        },
    );
    editor.step(vec![]);
    assert_eq!(editor.text, "{{tok}}");
    assert!(editor.changed);
}

/// The id of the one text edit with a stored state: the editor's.
fn editor_id(ctx: &Context) -> Id {
    ctx.memory(|m| m.focused())
        .expect("the editor has the focus after the drag")
}
