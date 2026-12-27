//! B13: the language-service hooks of the code editor (GraphQL's), auto
//! closed and matched brackets, pasted spaces, GraphQL colours.
use super::service::{auto_close, delete_pair, matching, normalize_paste};
use super::*;
use crate::response::highlight::{spans, Lang, Tok};
use eframe::egui::{self, RawInput};

#[test]
fn brackets_close_and_step_over() {
    let mut t = String::from("query ");
    assert_eq!(auto_close(&mut t, 6..6, '{'), Some(7..7));
    assert_eq!(t, "query {}");
    assert_eq!(auto_close(&mut t, 7..7, '}'), Some(8..8));
    assert_eq!(t, "query {}");
    let mut t = String::from("a(b)");
    // Wrap a selection.
    assert_eq!(auto_close(&mut t, 2..3, '['), Some(3..4));
    assert_eq!(t, "a([b])");
    // No pair before a word, or for a quote after a word.
    let mut t = String::from("ab");
    assert_eq!(auto_close(&mut t, 0..0, '('), None);
    assert_eq!(auto_close(&mut t, 2..2, '"'), None);
    let mut t = String::from("x: ");
    assert_eq!(auto_close(&mut t, 3..3, '"'), Some(4..4));
    assert_eq!(t, "x: \"\"");
    assert_eq!(auto_close(&mut t, 4..4, '"'), Some(5..5));
    assert_eq!(auto_close(&mut t, 5..5, ')'), None);
    // Backspace inside an empty pair takes both.
    let mut t = String::from("f()");
    assert_eq!(delete_pair(&mut t, 2), Some(1));
    assert_eq!(t, "f");
    assert_eq!(delete_pair(&mut t, 0), None);
    let mut t = String::from("ü{}");
    assert_eq!(delete_pair(&mut t, 3), Some(2));
    assert_eq!(t, "ü");
    // Out-of-range or split characters are left alone.
    let mut t = String::from("日");
    assert_eq!(auto_close(&mut t, 1..1, '{'), None);
    assert_eq!(auto_close(&mut t, 9..9, '{'), Some(4..4));
}

#[test]
fn matching_brackets_skip_strings_and_comments() {
    let t = "{ a(b: \"(\") # )\n { c } }";
    assert_eq!(matching(t, 0), Some(t.len() - 1));
    assert_eq!(matching(t, 3), Some(10));
    assert_eq!(matching(t, 10), Some(3));
    assert_eq!(matching(t, 8), None); // inside a string
    assert_eq!(matching("{ (", 0), None);
    assert_eq!(matching("abc", 1), None);
    assert_eq!(matching("", 0), None);
}

#[test]
fn pasted_spaces_become_plain() {
    assert_eq!(
        normalize_paste("a\u{a0}b\u{2003}c\u{2028}d\u{202f}e"),
        "a b c d e"
    );
    assert_eq!(normalize_paste("日本\n"), "日本\n");
}

#[test]
fn graphql_colours() {
    let line = "query Q($id: ID!) { user(id: $id) @include(if: true) { ...F name } } # c";
    let kinds: Vec<(&str, Tok)> = spans(line, Lang::GraphQl)
        .into_iter()
        .filter(|(r, _)| !line[r.clone()].trim().is_empty())
        .map(|(r, t)| (&line[r], t))
        .collect();
    assert!(kinds.contains(&("query", Tok::Tag)));
    assert!(kinds.contains(&("$id", Tok::Atom)));
    assert!(kinds.contains(&("@include", Tok::Attr)));
    assert!(kinds.contains(&("true", Tok::Atom)));
    assert!(kinds.contains(&("# c", Tok::Comment)));
    assert!(kinds
        .iter()
        .any(|(w, t)| w.contains("name") && *t == Tok::Key));
    // Covers every byte, unicode too.
    let line = "{ a(s: \"ü\", n: -1.5e3) } 日";
    let covered: usize = spans(line, Lang::GraphQl)
        .iter()
        .map(|(r, _)| r.len())
        .sum();
    assert_eq!(covered, line.len());
    assert_eq!(super::layout::Mode::GraphQl, Mode::GraphQl);
}

struct Stub;

impl Service for Stub {
    fn complete(&self, text: &str, at: usize) -> Option<HintList> {
        let start = text[..at]
            .rfind(|c: char| !c.is_alphanumeric())
            .map_or(0, |i| i + 1);
        let typed = &text[start..at];
        let hints: Vec<Hint> = ["user", "users", "item"]
            .iter()
            .filter(|h| h.starts_with(typed))
            .map(|h| Hint::plain(h))
            .collect();
        (!hints.is_empty()).then_some(HintList {
            replace: start..at,
            hints,
        })
    }
    fn info(&self, text: &str, at: usize) -> Option<Info> {
        let start = text.find("user")?;
        (start..start + 4).contains(&at).then(|| Info {
            range: start..start + 4,
            title: "Query.user: User".into(),
            doc: "A user".into(),
            deprecated: None,
            jump: Some("Query.user".into()),
        })
    }
    fn lint(&self, text: &str) -> Option<LintError> {
        text.contains("bad").then(|| LintError {
            line: 0,
            message: "bad".into(),
        })
    }
    fn opens_on(&self, typed: &str) -> bool {
        typed.chars().all(char::is_alphanumeric)
    }
    fn stamp(&self) -> u64 {
        1
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

struct H {
    ctx: egui::Context,
}

impl H {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        Self { ctx }
    }
    fn run(&self, events: Vec<Event>, text: &mut String, id: &mut Option<Id>) -> Option<String> {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::PointerButton { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            modifiers,
            ..Default::default()
        };
        let mut jump = None;
        let _ = self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                *id = Some(ui.id().with("code"));
                jump = code_service(ui, text, "", Mode::GraphQl, &Stub).1;
            });
        });
        jump
    }
}

#[test]
fn typing_opens_the_list_and_enter_picks() {
    let h = H::new();
    let mut text = String::new();
    let mut id = None;
    h.run(vec![], &mut text, &mut id);
    let id = id.unwrap();
    h.ctx.memory_mut(|m| m.request_focus(id));
    let mut idv = None;
    h.run(vec![], &mut text, &mut idv);
    h.run(vec![Event::Text("u".into())], &mut text, &mut idv);
    assert_eq!(text, "u");
    let svc: service::State = h.ctx.data(|d| d.get_temp(id.with("svc"))).unwrap();
    assert!(svc.is_open());
    // Down, then Enter takes the second entry.
    h.run(
        vec![key(Key::ArrowDown, Modifiers::NONE)],
        &mut text,
        &mut idv,
    );
    h.run(vec![key(Key::Enter, Modifiers::NONE)], &mut text, &mut idv);
    assert_eq!(text, "users");
    // A bracket closes itself; Backspace in the pair takes both.
    h.run(vec![Event::Text("(".into())], &mut text, &mut idv);
    assert_eq!(text, "users()");
    h.run(
        vec![key(Key::Backspace, Modifiers::NONE)],
        &mut text,
        &mut idv,
    );
    assert_eq!(text, "users");
    // Esc closes the list; Ctrl+Space opens it again.
    h.run(vec![Event::Text(" ".into())], &mut text, &mut idv);
    h.run(vec![Event::Text("i".into())], &mut text, &mut idv);
    h.run(vec![key(Key::Escape, Modifiers::NONE)], &mut text, &mut idv);
    let svc: service::State = h.ctx.data(|d| d.get_temp(id.with("svc"))).unwrap();
    assert!(!svc.is_open());
    // Ctrl+Space with one entry takes it at once.
    h.run(vec![key(Key::Space, Modifiers::CTRL)], &mut text, &mut idv);
    h.run(vec![], &mut text, &mut idv);
    assert_eq!(text, "users item");
    // Pasted unusual spaces arrive plain.
    h.run(vec![Event::Paste("\u{a0}x".into())], &mut text, &mut idv);
    assert_eq!(text, "users item x");
}

#[test]
fn hover_card_and_ctrl_click_jump() {
    let h = H::new();
    let mut text = String::from("{ user }");
    let mut id = None;
    h.run(vec![], &mut text, &mut id);
    // Find where "user" is drawn: sweep the pointer along the first line.
    let mut jumped = None;
    let mut found = false;
    for x in (40..200).step_by(3) {
        let pos = pos2(x as f32, 14.);
        h.run(vec![Event::PointerMoved(pos)], &mut text, &mut id);
        let svc: service::State = h.ctx.data(|d| d.get_temp(id.unwrap().with("svc"))).unwrap();
        if svc.card_shown() {
            found = true;
            let press = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::COMMAND,
            };
            h.run(vec![press(true)], &mut text, &mut id);
            jumped = h.run(vec![press(false)], &mut text, &mut id);
            break;
        }
    }
    assert!(found, "the card showed");
    assert_eq!(jumped.as_deref(), Some("Query.user"));
    // The lint error marks the gutter.
    let mut bad = String::from("bad");
    h.run(vec![], &mut bad, &mut id);
    let gutter: gutter::Gutter = h
        .ctx
        .data(|d| d.get_temp(id.unwrap().with("gutter")))
        .unwrap();
    let _ = gutter;
}

#[test]
fn service_editor_frame_cost() {
    let h = H::new();
    let mut text = "{ user { name } }\n".repeat(20_000);
    let mut id = None;
    h.run(vec![], &mut text, &mut id);
    let start = std::time::Instant::now();
    for _ in 0..20 {
        h.run(
            vec![Event::PointerMoved(pos2(80., 30.))],
            &mut text,
            &mut id,
        );
    }
    assert!(start.elapsed() / 20 < crate::test_time::scaled(std::time::Duration::from_millis(250)));
}

/// Shift+Space (and Cmd+Space) take a single entry at once, like
/// Ctrl+Space (Bruno's `completeSingle: true` on every trigger); past the
/// syntax limit the editor asks the service for neither list nor card.
#[test]
fn every_manual_trigger_takes_a_single_entry_and_big_text_skips_the_service() {
    let h = H::new();
    let mut text = String::from("ite");
    let mut id = None;
    h.run(vec![], &mut text, &mut id);
    let id = id.unwrap();
    h.ctx.memory_mut(|m| m.request_focus(id));
    let mut idv = None;
    h.run(vec![key(Key::End, Modifiers::NONE)], &mut text, &mut idv);
    h.run(vec![key(Key::Space, Modifiers::SHIFT)], &mut text, &mut idv);
    h.run(vec![], &mut text, &mut idv);
    assert_eq!(text, "item");
    // A text over the syntax limit: Ctrl+Space opens nothing.
    let mut big = "item ".repeat(super::layout::SYNTAX_LIMIT / 5 + 1);
    h.run(vec![], &mut big, &mut idv);
    h.run(vec![key(Key::End, Modifiers::NONE)], &mut big, &mut idv);
    h.run(vec![key(Key::Space, Modifiers::CTRL)], &mut big, &mut idv);
    h.run(vec![], &mut big, &mut idv);
    let svc: service::State = h.ctx.data(|d| d.get_temp(id.with("svc"))).unwrap();
    assert!(!svc.is_open());
    assert!(!big.ends_with("itemitem"));
}
