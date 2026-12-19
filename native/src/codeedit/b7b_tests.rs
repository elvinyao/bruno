//! B7b: editing keys, folding, JSON lint and the gutter.
use super::fold::{self, Folds};
use super::layout::{self, Marks, Mode};
use super::*;
use eframe::egui;

// ---------------------------------------------------------------------------
// Editing keys.

#[test]
fn tab_puts_in_two_spaces_or_indents_lines() {
    let mut t = "ab".to_owned();
    assert_eq!(edit::tab(&mut t, 1..1), 3..3);
    assert_eq!(t, "a  b");
    // A selection that is not char-aligned is clamped, never panics.
    let mut t = "界x".to_owned();
    assert_eq!(edit::tab(&mut t, 1..1), 2..2);
    assert_eq!(t, "  界x");
    // A selection inside one line is replaced, as `replaceSelection`.
    let mut t = "abcd".to_owned();
    assert_eq!(edit::tab(&mut t, 1..3), 3..3);
    assert_eq!(t, "a  d");
    // The whole line selected, or more than one line: indent.
    let mut t = "abc\ndef".to_owned();
    let s = edit::tab(&mut t, 0..3);
    assert_eq!(t, "  abc\ndef");
    // A selection from the line start keeps starting it, as CodeMirror's
    // `indentSelection`.
    assert_eq!(s, 0..5);
    let mut t = "a\nb\nc".to_owned();
    edit::tab(&mut t, 0..3);
    assert_eq!(t, "  a\n  b\nc");
}

#[test]
fn a_selection_ending_at_a_line_start_leaves_that_line() {
    let mut t = "a\nb\nc".to_owned();
    edit::indent_more(&mut t, 0..4);
    assert_eq!(t, "  a\n  b\nc");
    let mut t = "a\nb\nc".to_owned();
    edit::indent_more(&mut t, 0..2);
    assert_eq!(t, "  a\nb\nc");
}

#[test]
fn shift_tab_takes_one_unit_off() {
    let mut t = "    a\n\tb\n c\nd".to_owned();
    let n = t.len();
    let s = edit::indent_less(&mut t, 0..n);
    assert_eq!(t, "  a\nb\nc\nd");
    assert_eq!(s, 0..t.len());
    let mut t = "  x".to_owned();
    assert_eq!(edit::indent_less(&mut t, 3..3), 1..1);
    assert_eq!(t, "x");
}

#[test]
fn comment_toggles_by_mode() {
    let mut t = "{\n  \"a\": 1,\n    \"b\": 2\n}".to_owned();
    let start = t.find('"').unwrap();
    let end = t.rfind('2').unwrap();
    let s = edit::toggle_comment(&mut t, start..end, Mode::Json).unwrap();
    assert_eq!(t, "{\n//   \"a\": 1,\n//     \"b\": 2\n}");
    edit::toggle_comment(&mut t, s, Mode::Json).unwrap();
    assert_eq!(t, "{\n  \"a\": 1,\n    \"b\": 2\n}");
    let mut t = "query {\n  a\n}".to_owned();
    edit::toggle_comment(&mut t, 9..9, Mode::GraphQl).unwrap();
    assert_eq!(t, "query {\n#   a\n}");
    let mut t = "  <a>x</a>".to_owned();
    edit::toggle_comment(&mut t, 4..4, Mode::Xml).unwrap();
    assert_eq!(t, "<!--   <a>x</a> -->");
    edit::toggle_comment(&mut t, 4..4, Mode::Xml).unwrap();
    assert_eq!(t, "  <a>x</a>");
    let mut t = "plain".to_owned();
    assert!(edit::toggle_comment(&mut t, 0..0, Mode::Plain).is_none());
    assert_eq!(t, "plain");
}

#[test]
fn editing_keys_keep_char_boundaries_in_cjk_text() {
    let mut t = "名前\n値段\n界".to_owned();
    let n = t.len();
    let s = edit::tab(&mut t, 1..n);
    assert_eq!(t, "  名前\n  値段\n  界");
    assert!(t.is_char_boundary(s.start) && t.is_char_boundary(s.end));
    let s = edit::toggle_comment(&mut t, s, Mode::JavaScript).unwrap();
    assert_eq!(t, "//   名前\n//   値段\n//   界");
    assert!(t.is_char_boundary(s.start) && t.is_char_boundary(s.end));
    let n = t.len();
    edit::indent_less(&mut t, 0..n);
    assert_eq!(t, "//   名前\n//   値段\n//   界");
}

// ---------------------------------------------------------------------------
// Folding.

const JSON: &str = "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"s\": \"{[\",\n  // {\n  \"o\": {}\n}";

#[test]
fn blocks_skip_strings_comments_and_one_line_pairs() {
    let blocks = fold::blocks(JSON, Mode::Json);
    let lines: Vec<usize> = blocks.iter().map(|b| b.line).collect();
    assert_eq!(lines, [0, 1]);
    assert_eq!(
        &JSON[blocks[1].open..=blocks[1].close],
        "[\n    1,\n    2\n  ]"
    );
    assert_eq!(fold::blocks("<a>\n</a>", Mode::Xml).len(), 1);
    assert!(fold::blocks("{\n}", Mode::Plain).is_empty());
    let q = "query {\n  # {\n  a(x: \"}\") {\n    b\n  }\n}";
    let lines: Vec<usize> = fold::blocks(q, Mode::GraphQl)
        .iter()
        .map(|b| b.line)
        .collect();
    assert_eq!(lines, [0, 2]);
}

#[test]
fn hidden_ranges_keep_the_closing_line_indent() {
    let blocks = fold::blocks(JSON, Mode::Json);
    let hidden = fold::hidden(JSON, &blocks[1]);
    assert_eq!(hidden.len(), 1);
    let close_line = JSON[..blocks[1].close].rfind('\n').unwrap() + 1;
    assert_eq!(hidden[0], JSON.find("[\n").unwrap() + 1..close_line);
    let t = "{\n  \"a\": 1}";
    let b = fold::blocks(t, Mode::Json)[0];
    assert_eq!(fold::hidden(t, &b), vec![1..2, 4..t.len() - 1]);
}

#[test]
fn markers_count_json_entries() {
    let blocks = fold::blocks(JSON, Mode::Json);
    assert_eq!(
        fold::marker(JSON, &blocks[1], Mode::Json),
        "\u{21A4}2\u{21A6}"
    );
    // Not JSON (a comment inside), or another mode: the plain arrow.
    assert_eq!(fold::marker(JSON, &blocks[0], Mode::Json), "\u{2194}");
    let js = "if (a) {\n  b();\n}";
    let b = fold::blocks(js, Mode::JavaScript)[0];
    assert_eq!(fold::marker(js, &b, Mode::JavaScript), "\u{2194}");
}

#[test]
fn folds_follow_edits_around_them() {
    let text = "x\n{\n  1\n}\n[\n 2\n]";
    let blocks = fold::blocks(text, Mode::Json);
    let mut folds = Folds::default();
    folds.fold_all(&blocks, text);
    assert_eq!(folds.open, [2, 10]);
    // Typing before both moves them.
    let typed = format!("yy{text}");
    folds.follow(&typed);
    assert_eq!(folds.open, [4, 12]);
    let blocks = fold::blocks(&typed, Mode::Json);
    folds.keep(&blocks, &typed);
    assert_eq!(folds.open, [4, 12]);
    // An edit inside the first block keeps it; the second moves.
    let edited = typed.replacen("1", "100", 1);
    folds.follow(&edited);
    assert_eq!(folds.open, [4, 14]);
    // An edit over the first bracket drops that fold.
    let over = edited.replacen("{\n", "(\n", 1);
    folds.follow(&over);
    assert_eq!(folds.open, [14]);
    // Deleting the bracket drops the fold.
    let gone = edited.replacen('[', "", 1);
    folds.follow(&gone);
    folds.keep(&fold::blocks(&gone, Mode::Json), &gone);
    assert!(folds.open.is_empty());
}

#[test]
fn nested_folds_merge_into_one_hidden_range() {
    let blocks = fold::blocks(JSON, Mode::Json);
    let mut folds = Folds::default();
    folds.fold_all(&blocks, JSON);
    let hidden = folds.hidden(JSON, &blocks);
    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0].start, 1);
}

fn rows(text: &str, hidden: &[std::ops::Range<usize>]) -> Vec<f32> {
    let ctx = egui::Context::default();
    let mut heights = Vec::new();
    let _ = ctx.run(RawInput::default(), |ctx| {
        let job = layout::job(
            text,
            Mode::Json,
            &Marks {
                known: None,
                search: &[],
                current: None,
                hidden,
            },
            FontId::monospace(13.),
            f32::INFINITY,
        );
        let galley = ctx.fonts(|f| f.layout_job(job));
        heights = galley.rows.iter().map(|r| r.rect().height()).collect();
    });
    heights
}

#[test]
fn hidden_lines_take_no_height() {
    let blocks = fold::blocks(JSON, Mode::Json);
    let hidden = fold::hidden(JSON, &blocks[1]);
    let heights = rows(JSON, &hidden);
    assert_eq!(heights.len(), JSON.lines().count());
    let zero: Vec<usize> = (0..heights.len()).filter(|i| heights[*i] < 0.5).collect();
    assert_eq!(zero, [2, 3]);
    let cjk = "{\n  \"名\": \"界界\",\n  \"x\": 1\n}";
    let b = fold::blocks(cjk, Mode::Json)[0];
    let heights = rows(cjk, &fold::hidden(cjk, &b));
    assert_eq!(heights.iter().filter(|h| **h < 0.5).count(), 2);
}

// ---------------------------------------------------------------------------
// JSON lint.

#[test]
fn json_lint_allows_comments_and_variables() {
    assert!(lint::json("").is_none());
    assert!(lint::json("{\"a\": {{n}}, // n\n \"b\": \"{{s}}\" /* c */}").is_none());
    let e = lint::json("{\n  \"a\": 1\n  \"b\": 2\n}").unwrap();
    assert_eq!(e.line, 2);
    assert!(!e.message.is_empty());
    let e = lint::json("{\n \"名\": \"界\",\n}").unwrap();
    assert_eq!(e.line, 2);
    // A lone `{{` is not a placeholder.
    assert!(lint::json("{{").is_some());
}

// ---------------------------------------------------------------------------
// Headless frames.

struct H {
    ctx: egui::Context,
}

impl H {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        Self { ctx }
    }
    fn run(&self, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| draw(ui));
        })
    }
    fn id(&self) -> Id {
        let mut id = None;
        self.run(vec![], |ui| id = Some(ui.id().with("code")));
        id.unwrap()
    }
    fn code(&self, events: Vec<Event>, text: &mut String, mode: Mode) -> egui::FullOutput {
        self.run(events, |ui| {
            code(ui, text, "", mode);
        })
    }
    fn gutter(&self, id: Id) -> gutter::Gutter {
        self.ctx
            .data(|d| d.get_temp::<gutter::Gutter>(id.with("gutter")))
            .unwrap_or_default()
    }
    fn click(&self, pos: Pos2, text: &mut String, mode: Mode) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.code(vec![Event::PointerMoved(pos)], text, mode);
        self.code(vec![button(true)], text, mode);
        self.code(vec![button(false)], text, mode);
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

fn texts(out: &egui::FullOutput) -> Vec<(String, Rect, Color32)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect, Color32)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()),
                t.fallback_color,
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

fn numbers(out: &egui::FullOutput) -> Vec<String> {
    texts(out)
        .into_iter()
        .map(|t| t.0)
        .filter(|t| t.parse::<usize>().is_ok())
        .collect()
}

#[test]
fn tab_shift_tab_and_comment_keys_edit_the_focused_editor() {
    let h = H::new();
    let id = h.id();
    let mut text = "{\n\"a\": 1\n}".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text, Mode::Json);
    set_cursor(&h.ctx, id, &text, 2..2);
    h.code(vec![key(Key::Tab, Modifiers::NONE)], &mut text, Mode::Json);
    assert_eq!(text, "{\n  \"a\": 1\n}");
    h.code(
        vec![key(Key::Slash, Modifiers::COMMAND)],
        &mut text,
        Mode::Json,
    );
    assert_eq!(text, "{\n//   \"a\": 1\n}");
    h.code(
        vec![key(Key::Slash, Modifiers::COMMAND)],
        &mut text,
        Mode::Json,
    );
    h.code(vec![key(Key::Tab, Modifiers::SHIFT)], &mut text, Mode::Json);
    assert_eq!(text, "{\n\"a\": 1\n}");
    assert!(h.ctx.memory(|m| m.has_focus(id)), "Tab keeps focus");
}

#[test]
fn fold_all_hides_lines_and_unfold_all_shows_them() {
    let h = H::new();
    let id = h.id();
    let mut text = JSON.to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    let before = numbers(&h.code(vec![], &mut text, Mode::Json));
    assert_eq!(before.len(), 9);
    h.code(vec![key(Key::Y, Modifiers::COMMAND)], &mut text, Mode::Json);
    let out = h.code(vec![], &mut text, Mode::Json);
    assert_eq!(numbers(&out), ["1", "9"]);
    assert!(texts(&out).iter().any(|t| t.0 == "\u{2194}"));
    h.code(vec![key(Key::I, Modifiers::COMMAND)], &mut text, Mode::Json);
    let out = h.code(vec![], &mut text, Mode::Json);
    assert_eq!(numbers(&out).len(), 9);
    assert_eq!(text, JSON, "folding never edits");
}

#[test]
fn the_gutter_arrow_and_the_marker_toggle_a_fold() {
    let h = H::new();
    let id = h.id();
    let mut text = JSON.to_owned();
    let out = h.code(vec![], &mut text, Mode::Json);
    let line2 = texts(&out)
        .into_iter()
        .find(|t| t.0 == "2")
        .expect("line 2 drawn")
        .1;
    // The arrow sits right of the number.
    h.click(
        pos2(line2.right() + 9., line2.center().y),
        &mut text,
        Mode::Json,
    );
    assert_eq!(h.gutter(id).folds.open, [JSON.find('[').unwrap()]);
    let out = h.code(vec![], &mut text, Mode::Json);
    assert_eq!(numbers(&out), ["1", "2", "5", "6", "7", "8", "9"]);
    let marker = texts(&out)
        .into_iter()
        .find(|t| t.0 == "\u{21A4}2\u{21A6}")
        .expect("marker drawn")
        .1;
    h.click(marker.center(), &mut text, Mode::Json);
    assert!(h.gutter(id).folds.open.is_empty());
}

#[test]
fn the_cursor_landing_in_a_fold_opens_it() {
    let h = H::new();
    let id = h.id();
    let mut text = JSON.to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text, Mode::Json);
    h.code(vec![key(Key::Y, Modifiers::COMMAND)], &mut text, Mode::Json);
    assert!(!h.gutter(id).folds.open.is_empty());
    let inside = JSON.find("1,").unwrap();
    set_cursor(&h.ctx, id, &text, inside..inside);
    h.code(vec![], &mut text, Mode::Json);
    h.code(vec![], &mut text, Mode::Json);
    assert!(h.gutter(id).folds.open.is_empty());
}

#[test]
fn a_lint_error_reddens_its_line_number() {
    let h = H::new();
    let mut text = "{\n  \"a\": 1\n  \"b\": 2\n}".to_owned();
    let out = h.code(vec![], &mut text, Mode::Json);
    let three = texts(&out).into_iter().find(|t| t.0 == "3").unwrap();
    assert_eq!(three.2, red());
    let two = texts(&out).into_iter().find(|t| t.0 == "2").unwrap();
    assert_ne!(two.2, red());
    let mut text = "{\"a\": {{x}}}".to_owned();
    let out = h.code(vec![], &mut text, Mode::Json);
    assert!(texts(&out).iter().all(|t| t.2 != red()));
}

#[test]
fn folds_in_cjk_text_and_typing_after_them_do_not_panic() {
    let h = H::new();
    let id = h.id();
    let mut text = "{\n  \"名\": [\n    \"界\"\n  ],\n  \"x\": \"値\"\n}".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text, Mode::Json);
    h.code(vec![key(Key::Y, Modifiers::COMMAND)], &mut text, Mode::Json);
    let end = text.len();
    set_cursor(&h.ctx, id, &text, end..end);
    h.code(vec![Event::Text("界".into())], &mut text, Mode::Json);
    assert!(text.ends_with("}界"));
    // The fold before the edit survived it.
    assert!(!h.gutter(id).folds.open.is_empty());
    for _ in 0..3 {
        h.code(
            vec![key(Key::ArrowUp, Modifiers::NONE)],
            &mut text,
            Mode::Json,
        );
    }
}

#[test]
fn line_numbers_follow_wrapped_rows() {
    let h = H::new();
    let mut text = format!("{}\nb", "a ".repeat(400));
    let out = h.code(vec![], &mut text, Mode::Plain);
    let nums: Vec<(String, Rect, Color32)> = texts(&out)
        .into_iter()
        .filter(|t| t.0 == "1" || t.0 == "2")
        .collect();
    assert_eq!(nums.len(), 2);
    // Line 2 is drawn below the wrapped rows of line 1, not one row down.
    let gap = nums[1].1.top() - nums[0].1.top();
    assert!(gap > 2. * nums[0].1.height(), "{gap}");
}

// ---------------------------------------------------------------------------
// Script API hints.

use super::api;

#[test]
fn each_script_offers_its_own_globals() {
    assert_eq!(Script::PreRequest.roots(), ["req", "bru"]);
    assert_eq!(Script::Tests.roots(), ["req", "res", "bru"]);
    assert_eq!(Script::GrpcAfterCallEnd.roots(), ["bru"]);
    assert_eq!(
        Script::grpc("grpc:before-message-send"),
        Some(Script::GrpcBeforeMessageSend)
    );
    assert_eq!(
        Script::grpc("after-call-end"),
        Some(Script::GrpcAfterCallEnd)
    );
    assert_eq!(Script::grpc("other"), None);
    assert!(api::entries(Script::PreRequest).all(|e| !e.path.starts_with("res")));
    assert!(api::entries(Script::PostResponse).any(|e| e.path == "res.getStatus"));
    // gRPC-only members stay out of HTTP scripts.
    assert!(api::entries(Script::PreRequest).all(|e| !e.path.starts_with("bru.grpc")));
    assert!(api::entries(Script::GrpcBeforeCallStart).any(|e| e.path == "bru.grpc.request.url"));
    assert!(!api::is_api_word("res", Script::PreRequest));
    assert!(api::is_api_word("re", Script::PreRequest));
    assert!(api::is_api_word("Bru.set", Script::Tests));
    assert!(!api::is_api_word("foo", Script::Tests));
}

#[test]
fn hint_texts_list_required_and_all_parameters() {
    let has = api::entries(Script::Tests)
        .find(|e| e.path == "bru.cookies.has")
        .unwrap();
    assert_eq!(
        api::hint_texts(has),
        [
            "bru.cookies.has(nameOrItem)",
            "bru.cookies.has(nameOrItem, value)"
        ]
    );
    let status = api::entries(Script::Tests)
        .find(|e| e.path == "res.getStatus")
        .unwrap();
    assert_eq!(api::hint_texts(status), ["res.getStatus()"]);
    let hints = api::all_hints(Script::Tests);
    assert!(hints.iter().any(|h| h == "bru.cookies"));
    assert!(
        hints.windows(2).all(|w| w[0] < w[1]),
        "sorted, no duplicates"
    );
}

#[test]
fn suggestions_complete_one_segment_at_a_time() {
    assert_eq!(api::suggestions(Script::Tests, "bru.coo"), ["cookies"]);
    let after_dot = api::suggestions(Script::Tests, "bru.cookies.");
    assert!(after_dot.iter().any(|s| s == "get(name)"));
    assert!(after_dot.iter().any(|s| s == "jar()"));
    assert!(after_dot.iter().all(|s| !s.contains('.')));
    // Case-insensitive; hints that contain the word come after those that
    // start with it.
    let set = api::suggestions(Script::Tests, "bru.SETv");
    assert_eq!(set.first().map(String::as_str), Some("setVar(key, value)"));
    let inside = api::suggestions(Script::Tests, "getStatus");
    assert!(inside.iter().any(|s| s == "res.getStatus()"));
    assert!(api::suggestions(Script::Tests, "bru.").len() <= marks::HINT_LIMIT);
    assert!(api::suggestions(Script::Tests, "").is_empty());
    assert!(api::suggestions(Script::PreRequest, "res.").is_empty());
}

#[test]
fn the_word_at_the_cursor_keeps_empty_calls_and_char_boundaries() {
    let line = "const 名 = bru.cookies.jar().getC";
    let at = line.len();
    let word = api::word_at(line, at).unwrap();
    assert_eq!(&line[word], "bru.cookies.jar().getC");
    // Inside a CJK char: no word, no panic.
    let cjk = "名前 bru";
    assert_eq!(api::word_at(cjk, 1), None);
    let w = api::word_at(cjk, cjk.len()).unwrap();
    assert_eq!(&cjk[w], "bru");
    assert_eq!(api::word_at("名前", 3), None);
    assert_eq!(api::word_at("x", 5), None);
    // `foo()` not followed by a dot is not part of the word.
    let w = api::word_at("f() bru", 7).unwrap();
    assert_eq!(w, 4..7);
}

#[test]
fn a_pick_replaces_the_segment_being_typed() {
    assert_eq!(api::replaced("bru.coo", 10..17), 14..17);
    assert_eq!(api::replaced("bru.", 10..14), 14..14);
    assert_eq!(api::replaced("br", 3..5), 3..5);
    let entry = api::entry_for(Script::Tests, "bru.cookies.g", "get(name)").unwrap();
    assert_eq!(entry.path, "bru.cookies.get");
    let entry = api::entry_for(Script::Tests, "getSt", "res.getStatus()").unwrap();
    assert_eq!(entry.path, "res.getStatus");
}

#[test]
fn docs_link_to_the_owning_interface() {
    let find = |path: &str| {
        api::entries(Script::Tests)
            .find(|e| e.path == path)
            .unwrap()
    };
    let base = "https://api-reference.usebruno.com/";
    assert_eq!(
        api::reference_url(find("bru")),
        format!("{base}variables/bru.html")
    );
    assert_eq!(
        api::reference_url(find("res.getStatus")),
        format!("{base}interfaces/Response.html#getstatus")
    );
    assert_eq!(
        api::reference_url(find("bru.cookies.get")),
        format!("{base}interfaces/CookieList.html#get")
    );
    assert_eq!(
        api::reference_url(find("bru.cookies.jar().getCookie")),
        format!("{base}interfaces/CookieJar.html#getcookie")
    );
}

impl H {
    fn script(&self, events: Vec<Event>, text: &mut String, kind: Script) -> egui::FullOutput {
        self.run(events, |ui| {
            script(ui, text, "", kind);
        })
    }
    fn api_open(&self, id: Id) -> bool {
        self.ctx
            .data(|d| d.get_temp::<ApiAssist>(id.with("api")))
            .is_some_and(|a| a.open)
    }
}

#[test]
fn typing_a_member_lists_hints_and_enter_picks_one() {
    let h = H::new();
    let id = h.id();
    let mut text = "// 名前\n".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.script(vec![], &mut text, Script::Tests);
    let end = text.len();
    set_cursor(&h.ctx, id, &text, end..end);
    h.script(
        vec![Event::Text("bru.coo".into())],
        &mut text,
        Script::Tests,
    );
    assert_eq!(text, "// 名前\nbru.coo");
    assert!(h.api_open(id));
    // A new popup is sized unseen on its first frame.
    let out = h.script(vec![], &mut text, Script::Tests);
    let shown = texts(&out);
    assert!(shown.iter().any(|t| t.0 == "cookies"), "hint listed");
    assert!(
        shown
            .iter()
            .any(|t| t.0.starts_with("bru.cookies: CookieList")),
        "docs of the highlighted hint"
    );
    h.script(
        vec![key(Key::Enter, Modifiers::NONE)],
        &mut text,
        Script::Tests,
    );
    assert_eq!(text, "// 名前\nbru.cookies", "Enter picks, no newline");
    assert!(!h.api_open(id));
    // A dot lists the next segment; Escape closes the list, and the
    // next key goes to the text again.
    h.script(vec![Event::Text(".".into())], &mut text, Script::Tests);
    assert!(h.api_open(id));
    h.script(
        vec![key(Key::Escape, Modifiers::NONE)],
        &mut text,
        Script::Tests,
    );
    assert!(!h.api_open(id));
    h.script(
        vec![key(Key::Enter, Modifiers::NONE)],
        &mut text,
        Script::Tests,
    );
    assert!(text.ends_with("bru.cookies.\n"));
}

#[test]
fn arrow_keys_move_through_the_hints() {
    let h = H::new();
    let id = h.id();
    let mut text = String::new();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.script(vec![], &mut text, Script::Tests);
    set_cursor(&h.ctx, id, &text, 0..0);
    h.script(vec![Event::Text("re".into())], &mut text, Script::Tests);
    assert!(h.api_open(id));
    let first = api::suggestions(Script::Tests, "re");
    assert_eq!(first[..2], ["req", "res"]);
    h.script(
        vec![key(Key::ArrowDown, Modifiers::NONE)],
        &mut text,
        Script::Tests,
    );
    h.script(
        vec![key(Key::Enter, Modifiers::NONE)],
        &mut text,
        Script::Tests,
    );
    assert_eq!(text, "res");
}

#[test]
fn ctrl_space_lists_the_globals_of_the_script() {
    let h = H::new();
    let id = h.id();
    let mut text = String::new();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.script(vec![], &mut text, Script::PreRequest);
    set_cursor(&h.ctx, id, &text, 0..0);
    h.script(
        vec![key(Key::Space, Modifiers::CTRL)],
        &mut text,
        Script::PreRequest,
    );
    let out = h.script(vec![], &mut text, Script::PreRequest);
    assert!(h.api_open(id));
    let shown: Vec<String> = texts(&out).into_iter().map(|t| t.0).collect();
    assert!(shown.iter().any(|t| t == "bru"));
    assert!(shown.iter().any(|t| t == "req"));
    assert!(
        !shown.iter().any(|t| t == "res"),
        "no res before the request"
    );
    h.script(
        vec![key(Key::Enter, Modifiers::NONE)],
        &mut text,
        Script::PreRequest,
    );
    assert_eq!(text, "bru");
}

#[test]
fn a_plain_code_editor_offers_no_api_hints() {
    let h = H::new();
    let id = h.id();
    let mut text = String::new();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text, Mode::JavaScript);
    set_cursor(&h.ctx, id, &text, 0..0);
    h.code(
        vec![Event::Text("bru.".into())],
        &mut text,
        Mode::JavaScript,
    );
    assert!(!h.api_open(id));
    h.code(
        vec![key(Key::Enter, Modifiers::NONE)],
        &mut text,
        Mode::JavaScript,
    );
    assert_eq!(text, "bru.\n");
}

#[test]
fn xml_elements_fold_and_count_their_children() {
    let xml = "<?xml version=\"1.0\"?>\n<root a=\"x>y\">\n  <!-- <skip>\n  -->\n  <名>界</名>\n  <b/>\n  <c>\n    <d>1</d>\n  </c>\n</root>";
    let blocks = fold::blocks(xml, Mode::Xml);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    let root = blocks[0];
    assert_eq!(root.line, 1);
    assert_eq!(&xml[root.open..=root.open], ">");
    assert!(xml[root.close..].starts_with("</root>"));
    assert_eq!(fold::marker(xml, &root, Mode::Xml), "\u{21A4}3\u{21A6}");
    let c = blocks[1];
    assert_eq!(c.line, 6);
    assert_eq!(fold::marker(xml, &c, Mode::Xml), "\u{21A4}1\u{21A6}");
    let hidden = fold::hidden(xml, &root);
    assert!(xml[hidden[0].clone()].contains("<c>"));
    // One element per line; one-line elements and stray tags fold nothing.
    assert!(fold::blocks("<a><b>\n</b></a>", Mode::Xml).len() == 1);
    assert!(fold::blocks("<a>1</a>\n</x>\n<", Mode::Xml).is_empty());
    assert!(fold::folds(Mode::Xml));
    assert!(!fold::folds(Mode::Plain));
}

// ---------------------------------------------------------------------------
// Review fixes: folds and blocks found before a keystroke.

#[test]
fn typing_before_a_fold_in_cjk_text_does_not_panic() {
    let h = H::new();
    let id = h.id();
    let mut text = "[ // コメント\n  1,\n  2\n]".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text, Mode::JavaScript);
    h.code(
        vec![key(Key::Y, Modifiers::COMMAND)],
        &mut text,
        Mode::JavaScript,
    );
    assert!(!h.gutter(id).folds.open.is_empty());
    set_cursor(&h.ctx, id, &text, 0..0);
    let out = h.code(vec![Event::Text("a".into())], &mut text, Mode::JavaScript);
    assert!(text.starts_with("a["));
    // The fold moved with the edit and still hides the block, in the
    // keystroke's own frame too.
    assert_eq!(numbers(&out), ["1", "4"]);
    assert_eq!(h.gutter(id).folds.open, vec![1]);
    let out = h.code(vec![], &mut text, Mode::JavaScript);
    assert_eq!(numbers(&out), ["1", "4"]);
}

#[test]
fn replacing_folded_text_with_select_all_does_not_panic() {
    for text in [
        "{\n  \"a\": 1,\n  \"b\": 2\n}",
        "{\n  \"a\": {\n    \"b\": 1\n  },\n  \"c\": [\n    1\n  ]\n}",
    ] {
        let h = H::new();
        let id = h.id();
        let mut text = text.to_owned();
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.code(vec![], &mut text, Mode::Json);
        h.code(vec![key(Key::Y, Modifiers::COMMAND)], &mut text, Mode::Json);
        assert!(!h.gutter(id).folds.open.is_empty());
        let end = text.len();
        set_cursor(&h.ctx, id, &text, 0..end);
        h.code(vec![Event::Text("x".into())], &mut text, Mode::Json);
        assert_eq!(text, "x");
        assert!(h.gutter(id).folds.open.is_empty());
        h.code(vec![], &mut text, Mode::Json);
    }
}

#[test]
fn layout_leaves_out_hidden_ranges_that_do_not_fit() {
    let font = egui::FontId::monospace(12.);
    let text = "a界\nb";
    for hidden in [
        vec![Range { start: 2, end: 4 }],  // inside 界
        vec![Range { start: 1, end: 99 }], // past the end
        vec![3..5, 1..2],                  // unsorted
        vec![Range { start: 5, end: 5 }],  // empty
    ] {
        let marks = Marks {
            known: None,
            search: &[],
            current: None,
            hidden: &hidden,
        };
        let job = layout::job(text, Mode::Plain, &marks, font.clone(), 100.);
        for s in &job.sections {
            assert!(text.is_char_boundary(s.byte_range.start));
            assert!(text.is_char_boundary(s.byte_range.end));
        }
        let ctx = egui::Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            ctx.fonts(|f| f.layout_job(job.clone()));
        });
    }
}

#[test]
fn markers_never_slice_past_the_text() {
    let t = "{\n 1\n}";
    let b = fold::Block {
        line: 0,
        open: 0,
        close: t.len(),
    };
    assert_eq!(fold::marker(t, &b, Mode::Json), "\u{2194}");
    let t = "{\n界}";
    let b = fold::Block {
        line: 0,
        open: 0,
        close: 3,
    };
    assert_eq!(fold::marker(t, &b, Mode::Json), "\u{2194}");
    assert!(fold::hidden(t, &b).is_empty());
    let t = "<a>\n界</a>";
    let b = fold::Block {
        line: 0,
        open: 2,
        close: 5,
    };
    assert_eq!(fold::marker(t, &b, Mode::Xml), "\u{2194}");
}

#[test]
fn very_large_text_has_no_folds_or_lint() {
    let mut big = String::from("{\n");
    while big.len() <= layout::SYNTAX_LIMIT {
        big.push_str("  \"k\": [\n    1\n  ],\n");
    }
    big.push_str("  bad\n}");
    assert!(fold::blocks(&big, Mode::Json).is_empty());
    let mut g = gutter::Gutter::default();
    assert!(g.blocks(&big, Mode::Json).is_empty());
    assert!(g.lint(&big, Mode::Json).is_none());
    let small = "{\n  bad\n}";
    assert!(g.lint(small, Mode::Json).is_some());
    assert_eq!(g.blocks(small, Mode::Json).len(), 1);
}

// ---------------------------------------------------------------------------
// Review fixes: hint entries, field fonts and marks.

#[test]
fn hint_entries_are_looked_up_once_per_list() {
    let mut a = ApiAssist::default();
    let items = vec!["cookies".to_owned(), "getVar(key)".to_owned()];
    let first = a.entries(Script::Tests, "bru.", &items);
    assert!(first.iter().all(Option::is_some));
    // The same list: the cached entries, not a new lookup.
    if let Some(c) = a.entries.as_mut() {
        c.entries = vec![None, None];
    }
    assert!(a
        .entries(Script::Tests, "bru.", &items)
        .iter()
        .all(Option::is_none));
    // Another word or list: looked up again.
    let again = a.entries(Script::Tests, "bru.c", &items);
    assert!(again.iter().all(Option::is_some));
    let other = a.entries(Script::Tests, "bru.c", &items[..1]);
    assert_eq!(other.len(), 1);
}

/// Every laid-out section of the editor `text`: its text, font family and
/// colour.
fn sections(out: &egui::FullOutput, text: &str) -> Vec<(String, FontFamily, Color32)> {
    fn walk(shape: &egui::Shape, text: &str, out: &mut Vec<(String, FontFamily, Color32)>) {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                for s in &t.galley.job.sections {
                    out.push((
                        text[s.byte_range.clone()].to_owned(),
                        s.format.font_id.family.clone(),
                        s.format.color,
                    ));
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &out.shapes {
        walk(&clipped.shape, text, &mut found);
    }
    found
}

#[test]
fn var_fields_colour_variables_in_the_font_asked_for() {
    let h = H::new();
    let mut known = Known::default();
    known.add(Scope::Collection, [("host", "x")]);
    set_known(&h.ctx, Arc::new(known));
    let mut url = "wss://{{host}}/:id".to_owned();
    let mut meta = "{{missing}}".to_owned();
    let out = h.run(vec![], |ui| {
        var_field(
            ui,
            VarText::new(&mut url).id(Id::new("u")).monospace(),
            300.,
        );
        var_field(ui, VarText::new(&mut meta).id(Id::new("m")), 300.);
    });
    let url_sections = sections(&out, "wss://{{host}}/:id");
    assert!(!url_sections.is_empty());
    assert!(url_sections.iter().all(|s| s.1 == FontFamily::Monospace));
    assert!(url_sections
        .iter()
        .any(|s| s.0 == "{{host}}" && s.2 == layout::valid()));
    // Not a request URL: `/:id` is no path parameter.
    assert!(url_sections
        .iter()
        .all(|s| !s.0.contains(":id") || s.2 != layout::valid()));
    let meta_sections = sections(&out, "{{missing}}");
    assert!(meta_sections
        .iter()
        .any(|s| s.2 == layout::invalid() && s.1 == FontFamily::Proportional));
}
