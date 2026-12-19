//! QA for B7b: fold ranges by mode, edits while folded (a deterministic
//! fuzz), comment toggling and indenting as CodeMirror does them, JSON
//! lint positions, and the script API hints around CJK text.
use super::fold::{self, Block, Folds};
use super::layout::{self, Marks, Mode};
use super::*;
use eframe::egui;

// ---------------------------------------------------------------------------
// Helpers.

/// A small deterministic generator (xorshift64*), so the fuzz needs no
/// crate and fails the same way every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
    /// A random char boundary of `text`.
    fn boundary(&mut self, text: &str) -> usize {
        let count = text.chars().count();
        let n = self.below(count + 1);
        text.char_indices().nth(n).map_or(text.len(), |(i, _)| i)
    }
}

/// The text each block folds, as `open..=close`.
fn spans<'a>(text: &'a str, blocks: &[Block]) -> Vec<&'a str> {
    blocks.iter().map(|b| &text[b.open..=b.close]).collect()
}

fn lines(blocks: &[Block]) -> Vec<usize> {
    blocks.iter().map(|b| b.line).collect()
}

/// Every block is well formed: brackets on char boundaries, in order, on
/// the line it says, and its hidden ranges fit the text.
fn check_blocks(text: &str, blocks: &[Block]) {
    for b in blocks {
        assert!(
            b.open < b.close && b.close < text.len(),
            "{b:?} in {text:?}"
        );
        assert!(text.is_char_boundary(b.open) && text.is_char_boundary(b.close));
        assert_eq!(text[..b.open].matches('\n').count(), b.line);
        for r in fold::hidden(text, b) {
            assert!(r.start < r.end && r.end <= text.len());
            assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
        }
    }
    assert!(blocks.windows(2).all(|w| w[0].line < w[1].line));
}

// ---------------------------------------------------------------------------
// Fold ranges.

#[test]
fn json_blocks_skip_braces_in_strings_and_comments() {
    let t = "{\n  \"a\": \"{[}\",\n  \"b\\\"{\": [\n    1\n  ],\n  /* {\n  [ */\n  // ]\n  \"c\": {\n  }\n}";
    let blocks = fold::blocks(t, Mode::Json);
    check_blocks(t, &blocks);
    assert_eq!(lines(&blocks), [0, 2, 8]);
    assert_eq!(spans(t, &blocks)[1], "[\n    1\n  ]");
    assert_eq!(spans(t, &blocks)[2], "{\n  }");
}

#[test]
fn json_blocks_in_cjk_text_land_on_their_brackets() {
    let t = "{\n  \"名前\": \"値{\",\n  \"一覧\": [\n    \"界\"\n  ]\n}";
    let blocks = fold::blocks(t, Mode::Json);
    check_blocks(t, &blocks);
    assert_eq!(lines(&blocks), [0, 2]);
    assert_eq!(spans(t, &blocks)[1], "[\n    \"界\"\n  ]");
    assert_eq!(fold::marker(t, &blocks[1], Mode::Json), "\u{21A4}1\u{21A6}");
    assert_eq!(fold::marker(t, &blocks[0], Mode::Json), "\u{21A4}2\u{21A6}");
}

#[test]
fn unbalanced_brackets_fold_what_closes_and_never_panic() {
    for t in [
        "}\n{\n  1\n}",
        "{\n  [\n}\n",
        "{\n  \"a\": [\n    1\n",
        "]]]\n[[[\n",
        "{\n  \"open string\n}",
        "/* never closed {\n}",
        "\"",
        "{",
    ] {
        let blocks = fold::blocks(t, Mode::Json);
        check_blocks(t, &blocks);
        for b in &blocks {
            let _ = fold::marker(t, b, Mode::Json);
        }
    }
    // A `[` left open inside a block does not stop the block closing.
    let t = "{\n  [\n}";
    assert_eq!(lines(&fold::blocks(t, Mode::Json)), [0]);
    // An unclosed string ends at its line, as CodeMirror's tokens do.
    let t = "{\n  \"open {\n}";
    assert_eq!(lines(&fold::blocks(t, Mode::Json)), [0]);
}

#[test]
fn javascript_blocks_skip_templates_and_regex_literals() {
    let t = "if (a) {\n  const s = `x {\n  y`;\n  const r = /[}]\\/}/g;\n  if (n / 2) {\n    b();\n  }\n}";
    let blocks = fold::blocks(t, Mode::JavaScript);
    check_blocks(t, &blocks);
    assert_eq!(lines(&blocks), [0, 4]);
    assert!(spans(t, &blocks)[0].ends_with("  }\n}"));
    // After `return`, `/` starts a regex; after a name, it divides.
    let t = "function f() {\n  return /}/;\n}";
    assert_eq!(spans(t, &fold::blocks(t, Mode::JavaScript))[0], &t[13..]);
    let t = "x = {\n  a: b / c,\n  d: e / f\n}";
    assert_eq!(lines(&fold::blocks(t, Mode::JavaScript)), [0]);
}

#[test]
fn graphql_blocks_skip_block_strings_and_hash_comments() {
    let t = "query {\n  a(x: \"\"\"\n  } \\\"\"\" {\n  \"\"\") {\n    b # }\n  }\n}";
    let blocks = fold::blocks(t, Mode::GraphQl);
    check_blocks(t, &blocks);
    assert_eq!(lines(&blocks), [0, 3]);
    assert_eq!(spans(t, &blocks)[1], "{\n    b # }\n  }");
    // A block string never closed hides nothing past it and never panics.
    let t = "query {\n  a(x: \"\"\"\n}";
    check_blocks(t, &fold::blocks(t, Mode::GraphQl));
}

#[test]
fn xml_blocks_skip_comments_cdata_and_quoted_attributes() {
    let t = "<root a=\"x>y\">\n  <!-- <hidden>\n  </hidden> -->\n  <![CDATA[<c>\n]]>\n  <item/>\n  <名前>\n    値\n  </名前>\n</root>";
    let blocks = fold::blocks(t, Mode::Xml);
    check_blocks(t, &blocks);
    assert_eq!(lines(&blocks), [0, 6]);
    assert_eq!(fold::marker(t, &blocks[0], Mode::Xml), "\u{21A4}2\u{21A6}");
    // A closing tag of an unopened element is ignored; an unclosed child
    // does not stop its parent folding.
    let t = "<a>\n  </b>\n  <c>\n</a>";
    let blocks = fold::blocks(t, Mode::Xml);
    check_blocks(t, &blocks);
    assert_eq!(lines(&blocks), [0]);
    for t in [
        "<",
        "<a",
        "<a>\n<",
        "<!--\n",
        "<![CDATA[\n",
        "<a b=\"\n>\n</a>",
    ] {
        let blocks = fold::blocks(t, Mode::Xml);
        check_blocks(t, &blocks);
    }
}

// ---------------------------------------------------------------------------
// Edits while folded.

const SEEDS: [(&str, Mode); 4] = [
    (
        "{\n  \"名前\": {\n    \"a\": [\n      1,\n      2\n    ]\n  },\n  \"b\": \"{\"\n}",
        Mode::Json,
    ),
    (
        "function 名() {\n  if (a) {\n    // }\n    b(`{\n`);\n  }\n}\n",
        Mode::JavaScript,
    ),
    ("query {\n  a {\n    界 # {\n  }\n}", Mode::GraphQl),
    ("<a>\n  <b>\n    値\n  </b>\n</a>", Mode::Xml),
];

const PIECES: &[&str] = &[
    "x", "{", "}", "[", "]", "\n", "界", "名前", "\"", "//", "<b>", "</b>", "  ", "\u{3000}", "é",
    "\r\n",
];

#[test]
fn random_edits_with_folds_never_panic_without_frames() {
    let ctx = egui::Context::default();
    let font = egui::FontId::monospace(13.);
    for (seed, (start, mode)) in SEEDS.iter().enumerate() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (seed as u64 + 1));
        let mut text = start.to_string();
        let mut folds = Folds::default();
        for _ in 0..400 {
            let blocks = fold::blocks(&text, *mode);
            folds.follow(&text);
            folds.keep(&blocks, &text);
            if rng.below(3) == 0 {
                folds.fold_all(&blocks, &text);
            }
            let stale = folds.hidden(&text, &blocks);
            // One edit: delete a range, insert a piece, or both.
            let a = rng.boundary(&text);
            let b = rng.boundary(&text);
            let (a, b) = (a.min(b), a.max(b));
            let b = if rng.below(2) == 0 { a } else { b };
            let piece = if rng.below(4) == 0 {
                ""
            } else {
                rng.pick(PIECES)
            };
            text.replace_range(a..b, piece);
            // The layouter of the keystroke's frame: stale ranges, and
            // the ranges carried over.
            let carried = folds.hidden_after(&text, *mode);
            for hidden in [&stale, &carried] {
                let marks = Marks {
                    known: None,
                    search: &[],
                    current: None,
                    hidden,
                };
                let job = layout::job(&text, *mode, &marks, font.clone(), 400.);
                let _ = ctx.run(RawInput::default(), |ctx| {
                    ctx.fonts(|f| f.layout_job(job.clone()));
                });
            }
            let blocks = fold::blocks(&text, *mode);
            check_blocks(&text, &blocks);
            for r in &carried {
                assert!(r.end <= text.len() && text.is_char_boundary(r.start));
                assert!(text.is_char_boundary(r.end));
            }
            for b in &blocks {
                let _ = fold::marker(&text, b, *mode);
            }
            let mut open = folds.clone();
            open.follow(&text);
            open.keep(&blocks, &text);
            let at = rng.boundary(&text);
            open.open_at(&text, &blocks, at);
        }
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
    fn run(&self, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 500.))),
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
    fn code(&self, events: Vec<Event>, text: &mut String, mode: Mode) {
        self.run(events, |ui| {
            code(ui, text, "", mode);
        });
    }
    fn script(&self, events: Vec<Event>, text: &mut String, kind: Script) {
        self.run(events, |ui| {
            script(ui, text, "", kind);
        });
    }
    fn gutter_folds(&self, id: Id) -> Vec<usize> {
        self.ctx
            .data(|d| d.get_temp::<gutter::Gutter>(id.with("gutter")))
            .map(|g| g.folds.open)
            .unwrap_or_default()
    }
    fn api_open(&self, id: Id) -> bool {
        self.ctx
            .data(|d| d.get_temp::<ApiAssist>(id.with("api")))
            .is_some_and(|a| a.open)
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

#[test]
fn random_keystrokes_in_folded_editors_never_panic() {
    for (seed, (start, mode)) in SEEDS.iter().enumerate() {
        let h = H::new();
        let id = h.id();
        let mut rng = Rng(0x2545_f491 ^ (seed as u64 + 7));
        let mut text = start.to_string();
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.code(vec![], &mut text, *mode);
        let mut edited_folded = 0;
        for _ in 0..160 {
            if fold::blocks(&text, *mode).is_empty() {
                // Start over from text that folds, to keep folds in play.
                text = start.to_string();
                h.code(vec![], &mut text, *mode);
            }
            // Edits before the first fold most of the time: those keep
            // the folds and move them.
            let a = if rng.below(2) == 0 {
                let head: String = text.chars().take(4).collect();
                rng.boundary(&head)
            } else {
                rng.boundary(&text)
            };
            let b = if rng.below(3) == 0 {
                rng.boundary(&text)
            } else {
                a
            };
            set_cursor(&h.ctx, id, &text, a.min(b)..a.max(b));
            let event = match rng.below(9) {
                0 => key(Key::Backspace, Modifiers::NONE),
                1 => key(Key::Delete, Modifiers::NONE),
                2 => key(Key::Enter, Modifiers::NONE),
                3 => key(Key::Tab, Modifiers::NONE),
                4 => key(Key::Tab, Modifiers::SHIFT),
                5 => key(Key::Slash, Modifiers::COMMAND),
                6 => Event::Paste(rng.pick(PIECES).repeat(1 + rng.below(3))),
                7 => key(Key::ArrowDown, Modifiers::NONE),
                _ => Event::Text(rng.pick(PIECES).to_owned()),
            };
            // Fold everything in the keystroke's own frame most times, so
            // the edit lands while folds are active.
            let mut events = Vec::new();
            let fold_all = rng.below(3) > 0;
            if fold_all {
                events.push(key(Key::Y, Modifiers::COMMAND));
            }
            events.push(event);
            let before = text.clone();
            let folded = fold_all || !h.gutter_folds(id).is_empty();
            h.code(events, &mut text, *mode);
            if text != before && folded {
                edited_folded += 1;
            }
            h.code(vec![], &mut text, *mode);
        }
        assert!(
            edited_folded > 20,
            "{mode:?}: {edited_folded} edits while folded"
        );
    }
}

// ---------------------------------------------------------------------------
// Ctrl/Cmd+/ as CodeMirror's toggleComment with Bruno's options.

fn toggle(text: &str, select: std::ops::Range<usize>, mode: Mode) -> String {
    let mut t = text.to_owned();
    edit::toggle_comment(&mut t, select, mode);
    t
}

#[test]
fn a_mixed_selection_is_commented_at_the_line_start() {
    let t = "  // a\n  b";
    assert_eq!(toggle(t, 0..t.len(), Mode::JavaScript), "//   // a\n//   b");
    // All commented, whatever the indentation, blank lines aside.
    let t = "//a\n  // b\n\n    //c";
    assert_eq!(toggle(t, 0..t.len(), Mode::Json), "a\n  b\n\n    c");
    // A mark after code does not make the line commented.
    let t = "a // x\n// y";
    assert_eq!(
        toggle(t, 0..t.len(), Mode::JavaScript),
        "// a // x\n// // y"
    );
}

#[test]
fn blank_lines_are_commented_only_alone() {
    let t = "a\n\n  \nb";
    assert_eq!(toggle(t, 0..t.len(), Mode::JavaScript), "// a\n\n  \n// b");
    assert_eq!(toggle("", 0..0, Mode::JavaScript), "// ");
    assert_eq!(toggle("x\n  \ny", 3..3, Mode::Json), "x\n//   \ny");
    // Only blank lines in a selection: nothing to do.
    assert_eq!(toggle("\n\n", 0..2, Mode::JavaScript), "\n\n");
}

#[test]
fn a_selection_ending_at_a_line_start_leaves_that_line_uncommented() {
    let t = "a\nb\nc";
    assert_eq!(toggle(t, 0..4, Mode::JavaScript), "// a\n// b\nc");
    assert_eq!(toggle(t, 2..2, Mode::GraphQl), "a\n# b\nc");
}

#[test]
fn comments_keep_crlf_and_cjk() {
    let t = "名前\r\n  値段\r\n";
    let n = t.len();
    let mut s = t.to_owned();
    let sel = edit::toggle_comment(&mut s, 0..n, Mode::JavaScript).unwrap();
    assert_eq!(s, "// 名前\r\n//   値段\r\n");
    assert!(s.is_char_boundary(sel.start) && s.is_char_boundary(sel.end));
    edit::toggle_comment(&mut s, sel, Mode::JavaScript).unwrap();
    assert_eq!(s, t);
}

#[test]
fn xml_comments_wrap_whole_lines() {
    let t = "<a>\n  <b/>\n</a>";
    let c = toggle(t, 0..t.len(), Mode::Xml);
    assert_eq!(c, "<!-- <a>\n  <b/>\n</a> -->");
    assert_eq!(toggle(&c, 0..c.len(), Mode::Xml), t);
    let t = "x\r\n  <b/>\r\ny";
    assert_eq!(toggle(t, 5..5, Mode::Xml), "x\r\n<!--   <b/> -->\r\ny");
    assert_eq!(toggle("", 0..0, Mode::Xml), "<!--  -->");
}

// ---------------------------------------------------------------------------
// Tab and Shift+Tab as CodeMirror's indentMore / indentLess.

fn more(text: &str, select: std::ops::Range<usize>) -> (String, std::ops::Range<usize>) {
    let mut t = text.to_owned();
    let s = edit::indent_more(&mut t, select);
    (t, s)
}

fn less(text: &str, select: std::ops::Range<usize>) -> (String, std::ops::Range<usize>) {
    let mut t = text.to_owned();
    let s = edit::indent_less(&mut t, select);
    (t, s)
}

#[test]
fn indenting_rebuilds_the_indentation_in_spaces() {
    // Tabs stop every two columns and come back as spaces.
    assert_eq!(more("\tb", 0..2).0, "    b");
    assert_eq!(less(" \tb", 0..3).0, "b");
    assert_eq!(less("\t\tb", 0..3).0, "  b");
    assert_eq!(less("   c", 0..4).0, " c");
    // An ideographic space counts one column, as `\s` in CodeMirror.
    assert_eq!(more("\u{3000}a", 0..4).0, "   a");
}

#[test]
fn blank_lines_in_a_selection_lose_their_whitespace() {
    assert_eq!(more("a\n   \nb", 0..7).0, "  a\n\n  b");
    assert_eq!(less("  a\n   \n  b", 0..11).0, "a\n\nb");
    // A bare cursor on a blank line indents it.
    let (t, s) = more("x\n   \ny", 3..3);
    assert_eq!(t, "x\n     \ny");
    assert_eq!(s, 7..7);
    let (t, s) = less("x\n   \ny", 3..3);
    assert_eq!(t, "x\n \ny");
    assert_eq!(s, 3..3);
}

#[test]
fn indenting_keeps_selections_on_char_boundaries() {
    let t = "名前\r\n\t値段\r\n界";
    let (s, sel) = more(t, 3..t.len());
    assert_eq!(s, "  名前\r\n    値段\r\n  界");
    assert!(s.is_char_boundary(sel.start) && s.is_char_boundary(sel.end));
    assert_eq!(&s[sel.clone()], "前\r\n    値段\r\n  界");
    let (s, sel) = less(&s, sel);
    assert_eq!(s, "名前\r\n  値段\r\n界");
    assert!(s.is_char_boundary(sel.start) && s.is_char_boundary(sel.end));
    // A selection from a line start keeps starting there.
    let (_, sel) = more("ab\ncd", 0..5);
    assert_eq!(sel.start, 0);
    // A cursor in whitespace that does not change moves past it.
    let (t, sel) = less("ab", 0..0);
    assert_eq!((t.as_str(), sel), ("ab", 0..0));
}

#[test]
fn tab_with_a_partial_selection_puts_in_two_spaces() {
    let mut t = "名前値".to_owned();
    let s = edit::tab(&mut t, 3..6);
    assert_eq!(t, "名  値");
    assert_eq!(s, 5..5);
    // The whole line, even CJK, is indented instead.
    let mut t = "名前\nx".to_owned();
    edit::tab(&mut t, 0..6);
    assert_eq!(t, "  名前\nx");
}

// ---------------------------------------------------------------------------
// JSON lint positions.

#[test]
fn lint_lines_count_crlf_and_cjk_text() {
    let e = lint::json("{\r\n  \"名前\": 1,\r\n  \"界\": ,\r\n}").unwrap();
    assert_eq!(e.line, 2);
    let e = lint::json("{\n  \"説明\": \"長い\\\"文字列\",\n  \"x\": 1\n  \"y\": 2\n}").unwrap();
    assert_eq!(e.line, 3);
    let e = lint::json("{\n  /* コメント\n  {\n  */\n  \"a\": tru\n}").unwrap();
    assert_eq!(e.line, 4);
}

#[test]
fn lint_accepts_urls_variables_and_comments_beside_cjk() {
    for ok in [
        "{\"u\": \"http://例え.jp/パス\"}",
        "{\n  \"名\": {{値}},\n  \"s\": \"{{x}}\"\n}",
        "{\"a\": \"\\\"//\", \"b\": 1}",
        "// 先頭\r\n{\"a\": [1, 2]} // 末尾",
        "  \r\n  ",
    ] {
        assert_eq!(lint::json(ok), None, "{ok:?}");
    }
    // A variable left open is an error on its own line.
    assert_eq!(lint::json("{\n  \"a\": {{x\n}").unwrap().line, 1);
}

// ---------------------------------------------------------------------------
// Script API hints after bru. / req. / res. and around CJK text.

#[test]
fn the_api_word_skips_cjk_and_never_splits_a_char() {
    let line = "// 名前 bru.coo";
    let w = api::word_at(line, line.len()).unwrap();
    assert_eq!(&line[w], "bru.coo");
    let line = "名bru.";
    let w = api::word_at(line, line.len()).unwrap();
    assert_eq!(&line[w], "bru.");
    assert_eq!(api::word_at("名前", 3), None);
    assert_eq!(api::word_at("名前", 1), None);
    assert_eq!(api::word_at("名前", 99), None);
}

#[test]
fn members_are_listed_for_the_globals_each_script_has() {
    let tests = api::suggestions(Script::Tests, "bru.");
    assert!(tests.iter().any(|h| h == "cookies"), "{tests:?}");
    let req = api::suggestions(Script::PreRequest, "req.");
    assert!(req.iter().any(|h| h.starts_with("getUrl")), "{req:?}");
    let res = api::suggestions(Script::PostResponse, "res.");
    assert!(res.iter().any(|h| h.starts_with("getStatus")), "{res:?}");
    assert!(!api::is_api_word("res.", Script::PreRequest));
    assert!(api::is_api_word("res.", Script::Tests));
    assert!(!api::is_api_word("req.", Script::GrpcAfterCallEnd));
}

#[test]
fn typing_after_cjk_lists_hints_and_a_pick_lands_after_it() {
    let h = H::new();
    let id = h.id();
    let mut text = "名前 ".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.script(vec![], &mut text, Script::Tests);
    let end = text.len();
    set_cursor(&h.ctx, id, &text, end..end);
    h.script(vec![Event::Text("res.".into())], &mut text, Script::Tests);
    assert_eq!(text, "名前 res.");
    assert!(h.api_open(id));
    h.script(vec![], &mut text, Script::Tests);
    h.script(vec![Event::Text("getSt".into())], &mut text, Script::Tests);
    h.script(vec![], &mut text, Script::Tests);
    h.script(
        vec![key(Key::Enter, Modifiers::NONE)],
        &mut text,
        Script::Tests,
    );
    assert!(text.starts_with("名前 res.getStatus("), "{text:?}");
    // A pre-request script has no `res`.
    let h = H::new();
    let id = h.id();
    let mut text = "値 ".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.script(vec![], &mut text, Script::PreRequest);
    let end = text.len();
    set_cursor(&h.ctx, id, &text, end..end);
    h.script(
        vec![Event::Text("res.".into())],
        &mut text,
        Script::PreRequest,
    );
    assert!(!h.api_open(id));
}
