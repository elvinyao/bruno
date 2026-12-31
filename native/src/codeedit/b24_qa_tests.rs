//! B24 QA: the find bar's Replace / Replace all as steps of the editor's
//! undo, and its enablement, against Bruno's CodeMirrorSearch.
use super::*;
use eframe::egui;

struct H {
    ctx: egui::Context,
}

impl H {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        Self { ctx }
    }
    fn run(&self, events: Vec<Event>, text: &mut String) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                code(ui, text, "", Mode::Plain);
            });
        })
    }
    fn code_id(&self) -> Id {
        let mut id = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| id = Some(ui.id().with("code")));
        });
        id.unwrap()
    }
    fn open_find(&self, id: Id, query: &str, replace: &str, regex: bool) {
        self.ctx.data_mut(|d| {
            d.insert_temp(
                id.with("find"),
                Find {
                    open: true,
                    show_replace: true,
                    query: query.into(),
                    replace: replace.into(),
                    regex,
                    ..Default::default()
                },
            )
        });
    }
    fn click_label(&self, label: &str, text: &mut String) {
        self.run(vec![], text);
        let out = self.run(vec![], text);
        let pos = texts(&out)
            .into_iter()
            .find(|(t, _)| t == label)
            .unwrap_or_else(|| panic!("{label} is drawn"))
            .1
            .center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.run(vec![Event::PointerMoved(pos)], text);
        self.run(vec![button(true)], text);
        self.run(vec![button(false)], text);
    }
    /// Ctrl/Cmd+Z in the editor (`id`), with the focus put back on it.
    fn undo(&self, id: Id, text: &mut String) {
        self.ctx.memory_mut(|m| m.request_focus(id));
        self.run(vec![], text);
        let z = |pressed| Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        self.run(vec![z(true), z(false)], text);
        self.run(vec![], text);
    }
}

fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &out.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

/// Two Replace presses are two steps of undo: the first Ctrl+Z takes back
/// only the second replace (CodeMirror's replaceRange each time).
#[test]
fn each_replace_is_its_own_undo_step() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "one x two x three".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, "x", "Y", false);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "one Y two x three");
    h.click_label("Replace", &mut text);
    assert_eq!(text, "one Y two Y three");
    h.undo(id, &mut text);
    assert_eq!(text, "one Y two x three");
    h.undo(id, &mut text);
    assert_eq!(text, "one x two x three");
}

/// Replace all over several lines is one step.
#[test]
fn replace_all_over_lines_is_one_undo_step() {
    let h = H::new();
    let id = h.code_id();
    let original = "a\nb a\nb\nab".to_owned();
    let mut text = original.clone();
    h.run(vec![], &mut text);
    // A regex across a line break (CodeMirror's multi-line regex search).
    h.open_find(id, "a\\nb", "X", true);
    h.click_label("Replace all", &mut text);
    assert_eq!(text, "X X\nab");
    h.undo(id, &mut text);
    assert_eq!(text, original);
}

/// isReplaceDisabled: `!searchText.trim()` disables both buttons, so a
/// query of spaces replaces nothing even though it matches.
#[test]
fn a_whitespace_query_cannot_replace() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a b c".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, " ", "_", false);
    h.click_label("Replace all", &mut text);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "a b c");
}

/// A regex that can match empty text does not hang: CodeMirror's search
/// cursor grows a null match by one character ("auto-growing behavior on
/// null-matches"), so `x*` matches each character.
#[test]
fn an_empty_regex_match_replaces_and_returns() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "ab".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, "x*", "-", true);
    h.click_label("Replace all", &mut text);
    assert_eq!(text, "--");
}

/// Replace all as Bruno's findSearchMatches: case folding by default,
/// "Aa" for case, "W" for whole words (`\b…\b`, ASCII word characters).
#[test]
fn replace_all_follows_case_and_whole_word() {
    let original = "Cat cat concat cat_x cat. é_cat écat";
    for (case, whole, expected) in [
        (false, false, "dog dog condog dog_x dog. é_dog édog"),
        (true, false, "Cat dog condog dog_x dog. é_dog édog"),
        // `\b` in a JS RegExp without `u`: "é" is not a word character.
        (false, true, "dog dog concat cat_x dog. é_cat édog"),
    ] {
        let h = H::new();
        let id = h.code_id();
        let mut text = original.to_owned();
        h.run(vec![], &mut text);
        h.ctx.data_mut(|d| {
            d.insert_temp(
                id.with("find"),
                Find {
                    open: true,
                    show_replace: true,
                    query: "cat".into(),
                    replace: "dog".into(),
                    case_sensitive: case,
                    whole_word: whole,
                    ..Default::default()
                },
            )
        });
        h.click_label("Replace all", &mut text);
        assert_eq!(text, expected, "case {case} whole {whole}");
    }
}

/// Replace text is literal in both modes (replaceRange / string slices),
/// so `$1` and `$&` go in as typed.
#[test]
fn regex_replace_text_is_literal() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a@x b@y".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, "(\\w)@", "$1-$&", true);
    h.click_label("Replace all", &mut text);
    assert_eq!(text, "$1-$&x $1-$&y");
}

/// Multi-byte text: matches and replacements keep UTF-8 intact.
#[test]
fn replace_in_utf8_text() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "日本ü 🙂ü ü".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, "ü", "ue", false);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "日本ue 🙂ü ü");
    h.click_label("Replace all", &mut text);
    assert_eq!(text, "日本ue 🙂ue ue");
    h.open_find(id, "🙂", "😀\n", false);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "日本ue 😀\nue ue");
}

/// A replacement that holds the query moves on past what went in
/// (findMatchIndexAtOrAfter from the end of the replacement), so repeated
/// Replace does not keep growing the first match.
#[test]
fn replace_moves_past_a_replacement_that_contains_the_query() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a a".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, "a", "aa", false);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "aa a");
    h.click_label("Replace", &mut text);
    assert_eq!(text, "aa aa");
}

/// An invalid regex shows "Invalid regex" and replaces nothing.
#[test]
fn an_invalid_regex_replaces_nothing() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a(b".to_owned();
    h.run(vec![], &mut text);
    h.open_find(id, "(", "X", true);
    h.run(vec![], &mut text);
    let out = h.run(vec![], &mut text);
    assert!(texts(&out).iter().any(|(t, _)| t == "Invalid regex"));
    h.click_label("Replace all", &mut text);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "a(b");
}

/// Typing and then replacing straight away: the first undo takes back
/// only the replace, keeping what was typed.
#[test]
fn undo_after_typing_then_replace_keeps_the_typing() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "x y".to_owned();
    h.run(vec![], &mut text);
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run(vec![], &mut text);
    h.run(vec![Event::Text("z".into())], &mut text);
    h.run(vec![], &mut text);
    let typed = text.clone();
    assert!(typed.contains('z'), "{typed}");
    h.open_find(id, "x", "Q", false);
    h.click_label("Replace all", &mut text);
    assert!(text.contains('Q') && !text.contains('x'), "{text}");
    h.undo(id, &mut text);
    assert_eq!(text, typed);
}
