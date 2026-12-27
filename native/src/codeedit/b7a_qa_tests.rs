//! QA for batch B7a: the shared editors checked against Bruno's
//! CodeEditor / SingleLineEditor, utils/codemirror (autocomplete.js,
//! brunoVarInfo.js), utils/common/codemirror.js (variable overlay) and
//! components/CodeMirrorSearch.
use super::layout::{self, invalid, valid, Marks, Mode};
use super::marks::*;
use super::*;
use eframe::egui;
use std::time::{Duration, Instant};

fn known() -> Known {
    let mut known = Known::default();
    known.add(
        Scope::Global,
        [("host", "global"), ("g", "1"), ("ghost", "boo")],
    );
    known.add(Scope::Collection, [("base", "https://x")]);
    known.add(
        Scope::Environment,
        [("host", "https://env.test"), ("url", "{{base}}/v1")],
    );
    known.add(Scope::Request, [("hostname", "h")]);
    known.process_env.insert("SECRET".into(), "p".into());
    known
}

struct H {
    ctx: egui::Context,
    known: Option<Arc<Known>>,
}

impl H {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        Self {
            ctx,
            known: Some(Arc::new(known())),
        }
    }
    fn run(&self, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            ..Default::default()
        };
        let known = self.known.clone();
        self.ctx.run(input, |ctx| {
            if let Some(known) = known.clone() {
                set_known(ctx, known);
            }
            CentralPanel::default().show(ctx, |ui| draw(ui));
        })
    }
    fn code_id(&self) -> Id {
        let mut id = None;
        self.run(vec![], |ui| id = Some(ui.id().with("code")));
        id.unwrap()
    }
    fn code(&self, events: Vec<Event>, text: &mut String) -> egui::FullOutput {
        self.run(events, |ui| {
            code(ui, text, "", Mode::Plain);
        })
    }
    fn find(&self, id: Id) -> Find {
        self.ctx
            .data(|d| d.get_temp::<Find>(id.with("find")))
            .unwrap_or_default()
    }
    fn set_find(&self, id: Id, find: Find) {
        self.ctx.data_mut(|d| d.insert_temp(id.with("find"), find));
    }
    /// Click the text `label` drawn last frame, over three frames.
    fn click_label(&self, label: &str, text: &mut String) {
        self.code(vec![], text);
        let out = self.code(vec![], text);
        let rect = texts(&out)
            .into_iter()
            .find(|(t, _)| t == label)
            .unwrap_or_else(|| panic!("{label} is drawn"))
            .1;
        let pos = rect.center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.code(vec![Event::PointerMoved(pos)], text);
        self.code(vec![button(true)], text);
        self.code(vec![button(false)], text);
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

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn selection(h: &H, id: Id) -> Option<std::ops::Range<usize>> {
    TextEdit::load_state(&h.ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.as_sorted_char_range())
}

// ---------------------------------------------------------------------------
// Variable resolution and precedence.

#[test]
fn the_most_specific_scope_wins_like_get_all_variables() {
    let mut k = Known::default();
    let order = [
        Scope::Global,
        Scope::Collection,
        Scope::Environment,
        Scope::Folder,
        Scope::Request,
        Scope::Runtime,
    ];
    for (i, scope) in order.iter().enumerate() {
        let value = i.to_string();
        k.add(*scope, [("x", value.as_str())]);
        assert!(matches!(k.find("x"), Found::Var(v) if v.scope == *scope && v.value == value));
    }
    // process.env lives apart; a variable literally named `process.env.X`
    // is an own key and wins, as lodash `get` takes own keys first.
    k.process_env.insert("X".into(), "env".into());
    assert_eq!(k.find("process.env.X"), Found::ProcessEnv("env"));
    k.add(Scope::Request, [("process.env.X", "own")]);
    assert!(matches!(k.find("process.env.X"), Found::Var(v) if v.value == "own"));
    // Disabled and nameless fields are skipped.
    let fields = [
        bruno_files::Field {
            name: "off".into(),
            value: "1".into(),
            enabled: false,
            ..Default::default()
        },
        bruno_files::Field {
            name: "  ".into(),
            value: "1".into(),
            ..Default::default()
        },
    ];
    k.add_fields(Scope::Folder, &fields);
    assert_eq!(k.find("off"), Found::Missing);
    assert!(!k.vars.contains_key("  "));
}

#[test]
fn every_dynamic_name_is_valid_and_offered() {
    let k = Known::default();
    for name in bruno_http::dynamic::NAMES {
        let raw = format!("${name}");
        assert!(k.find(&raw).valid(), "{raw}");
        assert!(k
            .hints()
            .iter()
            .any(|(n, s)| *n == raw && *s == Scope::Dynamic));
    }
    assert_eq!(k.find("$timestamp"), Found::Dynamic(true));
    assert_eq!(k.find("$isoTimestamp"), Found::Dynamic(true));
    assert_eq!(k.find("$randomUUID"), Found::Dynamic(false));
    assert_eq!(k.find("$Guid"), Found::UnknownDynamic);
}

// ---------------------------------------------------------------------------
// Colouring.

fn spans(text: &str, mode: Mode) -> Vec<(std::ops::Range<usize>, Color32)> {
    let k = known();
    let job = layout::job(
        text,
        mode,
        &Marks {
            known: Some(&k),
            search: &[],
            current: None,
            hidden: &[],
        },
        FontId::monospace(13.),
        f32::INFINITY,
    );
    let mut at = 0;
    for s in &job.sections {
        assert_eq!(s.byte_range.start, at);
        assert!(text.is_char_boundary(s.byte_range.start));
        assert!(text.is_char_boundary(s.byte_range.end));
        at = s.byte_range.end;
    }
    assert_eq!(at, text.len());
    job.sections
        .iter()
        .map(|s| (s.byte_range.clone(), s.format.color))
        .collect()
}

fn color_of(text: &str, mode: Mode, part: &str) -> Option<Color32> {
    let start = text.find(part)?;
    spans(text, mode)
        .into_iter()
        .find(|(r, _)| r.start == start && r.end == start + part.len())
        .map(|(_, c)| c)
}

#[test]
fn variable_marks_land_on_the_right_bytes_after_multibyte_text() {
    let text = "日本 {{host}} é {{nope}}\nü{{$guid}}🙂{{process.env.SECRET}}";
    assert_eq!(color_of(text, Mode::Plain, "{{host}}"), Some(valid()));
    assert_eq!(color_of(text, Mode::Plain, "{{nope}}"), Some(invalid()));
    assert_eq!(color_of(text, Mode::Plain, "{{$guid}}"), Some(valid()));
    assert_eq!(
        color_of(text, Mode::Plain, "{{process.env.SECRET}}"),
        Some(valid())
    );
    // Same in JSON and JavaScript modes, where tokens cut the line too.
    let json = "{\"名前\": \"{{host}}\", \"é\": {{nope}}}";
    assert_eq!(color_of(json, Mode::Json, "{{host}}"), Some(valid()));
    assert_eq!(color_of(json, Mode::Json, "{{nope}}"), Some(invalid()));
    let js = "// ü\nconst a = \"{{nope}}\"; // {{host}}";
    assert_eq!(color_of(js, Mode::JavaScript, "{{nope}}"), Some(invalid()));
    let url = "https://例え.jp/:id/{{host}}?q=é";
    assert_eq!(color_of(url, Mode::Url, "{{host}}"), Some(valid()));
    assert_eq!(color_of(url, Mode::Url, ":id"), Some(valid()));
}

#[test]
fn nested_unclosed_and_spaced_braces() {
    // JS overlay reads `{{{{a}}}}` as the name `{{a`: red, like here.
    assert_eq!(
        color_of("{{{{a}}}}", Mode::Plain, "{{{{a}}"),
        Some(invalid())
    );
    // Unclosed: nothing marked in either.
    assert!(spans("{{open", Mode::Plain)
        .iter()
        .all(|(_, c)| *c != invalid() && *c != valid()));
    // `{{ host }}`: Rust trims like its interpolation (checklist RQ-046).
    assert_eq!(
        color_of("{{ host }}", Mode::Plain, "{{ host }}"),
        Some(valid())
    );
    // A dynamic name with spaces is not generated, so it stays red.
    assert_eq!(
        color_of("{{ $guid }}", Mode::Plain, "{{ $guid }}"),
        Some(invalid())
    );
}

/// JS's overlay marks everything from `{{` to the next `}}` as a variable:
/// `{{}}` and `{{a}b}}` are red there (name "" and "a}b").
#[test]
fn empty_and_braced_names_are_red_like_the_js_overlay() {
    assert_eq!(color_of("x {{}} y", Mode::Plain, "{{}}"), Some(invalid()));
    assert_eq!(color_of("{{a}b}}", Mode::Plain, "{{a}b}}"), Some(invalid()));
}

// ---------------------------------------------------------------------------
// Completion.

fn names(hints: &[(String, Scope)]) -> Vec<&str> {
    hints.iter().map(|(n, _)| n.as_str()).collect()
}

#[test]
fn completion_context_follows_the_js_patterns() {
    let at = |text: &str, single: bool| {
        let cursor = text.find('|').unwrap();
        let text = text.replace('|', "");
        completion_at(&text, cursor, single).map(|c| (c.word, c.from, c.to))
    };
    // VARIABLE_PATTERN /\{\{([\w$.-]*)$/ on the text before the cursor.
    assert_eq!(at("日{{ho|", false), Some(("ho".into(), 5, 7)));
    assert_eq!(at("{{a}} {{$ra|", false), Some(("$ra".into(), 8, 11)));
    assert_eq!(at("{{a.b-c|", false), Some(("a.b-c".into(), 2, 7)));
    assert_eq!(at("{{ ho|", false), None);
    assert_eq!(at("{{hé|", false), None, "é is no \\w");
    assert_eq!(at("x\r\n{{|", false), Some((String::new(), 5, 5)));
    // NAME_TAIL_PATTERN: the rest of a name is replaced only before `}}`.
    assert_eq!(at("{{h|ost}}", false), Some(("h".into(), 2, 6)));
    assert_eq!(at("{{h|ost} x", false), Some(("h".into(), 2, 3)));
    // Single `{` only in one-line fields (SINGLE_BRACE), never `{{{`.
    assert_eq!(at("x{|", true).map(|c| c.0), Some(String::new()));
    assert_eq!(at("x{|", false), None);
    assert_eq!(at("{{{|", true), None);
}

#[test]
fn insertion_adds_only_missing_closing_braces() {
    let fill = |text: &str, name: &str, single: bool| {
        let cursor = text.find('|').unwrap();
        let mut text = text.replace('|', "");
        let at = completion_at(&text, cursor, single).unwrap();
        let end = apply_completion(&mut text, &at, name);
        assert!(text.is_char_boundary(end));
        text.insert(end, '|');
        text
    };
    assert_eq!(fill("日{{ho|", "host", false), "日{{host}}|");
    assert_eq!(fill("{{ho|}", "host", false), "{{host}|}");
    assert_eq!(fill("{{ho|}}é", "host", false), "{{host|}}é");
    assert_eq!(fill("{{ho| more", "host", false), "{{host}}| more");
    assert_eq!(fill("ü{|", "$guid", true), "ü{{$guid}}|");
    assert_eq!(fill("ü{|}}", "$guid", true), "ü{{$guid|}}");
}

#[test]
fn hints_list_vars_by_scope_then_process_env_then_dynamic() {
    let hints = known().hints();
    let n = names(&hints);
    assert_eq!(
        &n[..6],
        ["g", "ghost", "base", "host", "url", "hostname"],
        "Global, Collection, Environment, Request"
    );
    assert_eq!(n[6], "process.env.SECRET");
    assert!(hints[7..].iter().all(|(_, s)| *s == Scope::Dynamic));
}

/// autocomplete.js filters every hint with `hint.toLowerCase().includes(word)`,
/// `$` words included, so case does not matter.
#[test]
fn dynamic_hints_match_ignoring_case() {
    let hints = known().hints();
    assert_eq!(names(&filter_hints(&hints, "$randomint")), ["$randomInt"]);
}

/// extractNextSegmentSuggestions keeps an exact name (`prefixMatches.add`),
/// so `{{host` still offers `host` and Enter closes it with `}}`.
#[test]
fn an_exact_name_is_still_offered() {
    let hints = known().hints();
    assert!(names(&filter_hints(&hints, "host")).contains(&"host"));
}

/// JS lists names that start with the word before names that only contain
/// it, each group by scope then name.
#[test]
fn prefix_matches_come_before_substring_matches() {
    let hints = known().hints();
    assert_eq!(
        names(&filter_hints(&hints, "hos")),
        ["host", "hostname", "ghost"]
    );
}

/// compareHintsByScope sorts with localeCompare inside a scope, dynamic
/// names included, and filterHintsByContext keeps at most 50.
#[test]
fn dynamic_hints_sort_alphabetically_and_cap_at_fifty() {
    let hints = known().hints();
    assert_eq!(
        names(&filter_hints(&hints, "$randomI")),
        [
            "$randomImageDataUri",
            "$randomImageUrl",
            "$randomIngverb",
            "$randomInt",
            "$randomIP",
            "$randomIPV4",
            "$randomIPV6"
        ]
    );
    assert!(filter_hints(&hints, "random").len() <= 50);
}

/// The Trigger Autocomplete shortcut forces SINGLE_BRACE mode, so after a
/// lone `{` in a code editor the pick completes that brace: `{{g}}`.
#[test]
fn manual_trigger_after_a_lone_brace_completes_it() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "{".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text);
    h.code(vec![key(Key::End, Modifiers::NONE)], &mut text);
    h.code(vec![key(Key::Space, Modifiers::CTRL)], &mut text);
    h.code(vec![key(Key::Enter, Modifiers::NONE)], &mut text);
    assert_eq!(text, "{{g}}");
}

#[test]
fn completion_keys_wrap_and_escape_keeps_the_text() {
    let h = H::new();
    let id = h.code_id();
    let mut text = String::new();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text);
    h.code(vec![Event::Text("{{$randomIPV".into())], &mut text);
    let open = |h: &H| {
        h.ctx
            .data(|d| d.get_temp::<Assist>(id.with("assist")))
            .unwrap_or_default()
    };
    assert!(open(&h).open);
    // Two hints ($randomIPV4, $randomIPV6): Up from the first wraps to the last.
    h.code(vec![key(Key::ArrowUp, Modifiers::NONE)], &mut text);
    assert_eq!(open(&h).selected, 1);
    h.code(vec![key(Key::ArrowDown, Modifiers::NONE)], &mut text);
    assert_eq!(open(&h).selected, 0);
    h.code(vec![key(Key::Escape, Modifiers::NONE)], &mut text);
    assert!(!open(&h).open);
    assert_eq!(text, "{{$randomIPV", "Esc inserts nothing");
    // Typing reopens it (an exact name is still offered, as in JS); Tab picks.
    h.code(vec![Event::Text("6".into())], &mut text);
    assert!(open(&h).open, "the exact name typed is still offered");
    h.code(vec![key(Key::Backspace, Modifiers::NONE)], &mut text);
    assert!(open(&h).open);
    h.code(vec![key(Key::Tab, Modifiers::NONE)], &mut text);
    assert_eq!(text, "{{$randomIPV4}}");
}

/// show-hint picks the row that is clicked.
#[test]
fn clicking_a_completion_row_picks_it() {
    let h = H::new();
    let id = h.code_id();
    let mut text = String::new();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text);
    h.code(vec![Event::Text("{{$randomIPV".into())], &mut text);
    let out = h.code(vec![], &mut text);
    let pos = texts(&out)
        .into_iter()
        .find(|(t, _)| t == "$randomIPV6")
        .expect("the second hint is drawn")
        .1
        .center();
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.code(vec![Event::PointerMoved(pos)], &mut text);
    h.code(vec![button(true)], &mut text);
    h.code(vec![button(false)], &mut text);
    assert_eq!(text, "{{$randomIPV6}}");
    assert!(
        h.ctx.memory(|m| m.has_focus(id)),
        "focus goes back to the text"
    );
}

/// Option+Space on macOS also types a no-break space; Ctrl+Space a space.
#[test]
fn the_completion_shortcut_types_no_space() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text);
    h.code(vec![key(Key::End, Modifiers::NONE)], &mut text);
    h.code(
        vec![
            key(Key::Space, Modifiers::ALT),
            Event::Text("\u{a0}".into()),
        ],
        &mut text,
    );
    assert_eq!(text, "a");
    let open = h
        .ctx
        .data(|d| d.get_temp::<Assist>(id.with("assist")))
        .is_some_and(|a| a.open);
    assert!(open);
    // Shift+Enter is no Enter for the list.
    h.code(vec![key(Key::Enter, Modifiers::SHIFT)], &mut text);
    assert!(!text.contains("{{"), "{text:?}");
}

/// CodeMirrorSearch: Esc closes the bar, Ctrl/Cmd+Enter in the replace
/// field replaces every match.
#[test]
fn find_bar_escape_closes_and_command_enter_replaces_all() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a b a".to_owned();
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            show_replace: true,
            query: "a".into(),
            replace: "c".into(),
            focus_replace: true,
            ..Default::default()
        },
    );
    h.code(vec![], &mut text);
    h.code(vec![], &mut text);
    h.code(vec![key(Key::Enter, Modifiers::COMMAND)], &mut text);
    assert_eq!(text, "c b c");
    h.code(vec![key(Key::Escape, Modifiers::NONE)], &mut text);
    assert!(!h.find(id).open);
}

#[test]
fn hover_after_the_text_shrinks_does_not_panic() {
    let h = H::new();
    let id = Id::new("hover-shrink");
    let mut text = "{{host}} {{nope}}".to_owned();
    let mut rect = Rect::NOTHING;
    h.run(vec![], |ui| {
        rect = ui.add(VarText::new(&mut text).id(id)).rect;
    });
    let end = rect.left_center() + vec2(100., 0.);
    for _ in 0..2 {
        h.run(vec![Event::PointerMoved(end)], |ui| {
            ui.add(VarText::new(&mut text).id(id));
        });
    }
    let mut short = "é".to_owned();
    for _ in 0..2 {
        h.run(vec![], |ui| {
            ui.add(VarText::new(&mut short).id(id));
        });
    }
}

#[test]
fn completing_after_multibyte_text_in_a_one_line_field() {
    let h = H::new();
    let id = Id::new("field");
    let mut text = "日本".to_owned();
    let frame = |events: Vec<Event>, text: &mut String| {
        h.run(events, |ui| {
            ui.add(VarText::new(text).id(id));
        });
    };
    frame(vec![], &mut text);
    h.ctx.memory_mut(|m| m.request_focus(id));
    frame(vec![key(Key::End, Modifiers::NONE)], &mut text);
    frame(vec![Event::Text("{".into())], &mut text);
    frame(vec![key(Key::Enter, Modifiers::NONE)], &mut text);
    assert_eq!(text, "日本{{g}}");
    assert_eq!(selection(&h, id), Some(7..7), "cursor after the braces");
}

// ---------------------------------------------------------------------------
// Hover.

/// `placeholder_at` is called with the byte before the pointer's character,
/// which is inside a multibyte character when one precedes it.
#[test]
fn placeholder_lookup_next_to_multibyte_text_does_not_panic() {
    assert!(placeholder_at("日本", 2).is_none());
}

#[test]
fn hovering_non_ascii_text_does_not_panic() {
    let h = H::new();
    let mut text = "éééééééééé {{host}}".to_owned();
    let id = Id::new("hover-utf8");
    let mut rect = Rect::NOTHING;
    h.run(vec![], |ui| {
        rect = ui.add(VarText::new(&mut text).id(id)).rect;
    });
    for dx in [9., 15., 21., 27.] {
        let at = rect.left_center() + vec2(dx, 0.);
        for _ in 0..2 {
            h.run(vec![Event::PointerMoved(at)], |ui| {
                ui.add(VarText::new(&mut text).id(id));
            });
        }
    }
}

fn card_texts(name: &str) -> Vec<String> {
    let k = known();
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let out = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| card(ui, Id::new(name), name, k.find(name), &k));
    });
    texts(&out).into_iter().map(|(t, _)| t).collect()
}

#[test]
fn hover_cards_show_bruno_labels_and_notes() {
    let host = card_texts("host");
    assert!(host.contains(&"Environment".to_owned()), "{host:?}");
    assert!(host.contains(&"https://env.test".to_owned()), "{host:?}");
    let dynamic = card_texts("$guid");
    assert!(dynamic.contains(&"Dynamic".to_owned()));
    assert!(dynamic.contains(&"Generates random value on each request".to_owned()));
    let time = card_texts("$timestamp");
    assert!(time.contains(&"Generates current timestamp on each request".to_owned()));
    let unknown = card_texts("$nope");
    assert!(unknown
        .iter()
        .any(|t| t == "Unknown dynamic variable \"$nope\". Check the variable name."));
    let env = card_texts("process.env.SECRET");
    assert!(env.contains(&"Process Env".to_owned()) && env.contains(&"read-only".to_owned()));
    let bad = card_texts("a b");
    assert!(bad.iter().any(|t| t.starts_with("Invalid variable name!")));
}

/// brunoVarInfo shows (and copies) `interpolate(get(variables, name),
/// variables)`: a variable whose value refers to others shows the result.
#[test]
fn hover_card_shows_the_interpolated_value() {
    let url = card_texts("url");
    assert!(url.contains(&"https://x/v1".to_owned()), "{url:?}");
}

/// brunoVarInfo types any `process.env.*` name as Process Env, set or not.
#[test]
fn unset_process_env_names_are_still_process_env() {
    let missing = card_texts("process.env.NOPE");
    assert!(missing.contains(&"Process Env".to_owned()), "{missing:?}");
}

// ---------------------------------------------------------------------------
// Find and replace.

#[test]
fn find_matches_cover_case_whole_word_and_unicode() {
    let text = "One one ONE oner";
    assert_eq!(find_matches(text, "one", false, false, 99).len(), 4);
    assert_eq!(find_matches(text, "one", true, false, 99).len(), 2);
    assert_eq!(find_matches(text, "one", false, true, 99).len(), 3);
    // JS `\b` treats non-ASCII letters as non-word characters too.
    assert_eq!(find_matches("éone", "one", false, true, 99), vec![2..5]);
    assert_eq!(
        find_matches("日本 日本", "日本", false, false, 99),
        [0..6, 7..13]
    );
    assert!(find_matches("abc", "", false, false, 99).is_empty());
    assert!(find_matches("abc", "abcd", false, false, 99).is_empty());
    // Non-overlapping, like CodeMirror's search cursor.
    assert_eq!(find_matches("aaaa", "aa", true, false, 99), [0..2, 2..4]);
}

#[test]
fn next_and_previous_wrap() {
    let mut f = Find {
        open: true,
        query: "a".into(),
        ..Default::default()
    };
    f.refresh("a a a");
    assert_eq!(f.matches.len(), 3);
    f.step(false);
    assert_eq!(f.current, 2);
    f.step(true);
    assert_eq!(f.current, 0);
    // No matches: stepping does nothing.
    f.query = "z".into();
    f.refresh("a a a");
    f.step(true);
    assert_eq!((f.current, f.matches.len()), (0, 0));
    // A closed bar keeps no matches.
    f.open = false;
    f.query = "a".into();
    f.refresh("a a a");
    assert!(f.matches.is_empty());
}

#[test]
fn a_unicode_match_is_selected_by_characters() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "café, café!".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            query: "é".into(),
            current: 1,
            jump: true,
            ..Default::default()
        },
    );
    h.code(vec![], &mut text);
    assert_eq!(h.find(id).matches.as_slice(), [3..5, 10..12]);
    // The second é is the 10th character.
    assert_eq!(selection(&h, id), Some(9..10));
    let out = h.code(vec![], &mut text);
    assert!(texts(&out).iter().any(|(t, _)| t == "2 / 2"));
}

#[test]
fn replace_all_handles_a_replacement_that_contains_the_query() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a b a b a".to_owned();
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            show_replace: true,
            query: "a".into(),
            replace: "aa".into(),
            ..Default::default()
        },
    );
    h.click_label("Replace all", &mut text);
    assert_eq!(text, "aa b aa b aa");
}

/// CodeMirrorSearch: "Use an uncapped scan so all matches are replaced, not
/// just the first MAX_MATCHES."
#[test]
fn replace_all_replaces_past_the_match_cap() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a\n".repeat(120_000);
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            show_replace: true,
            query: "a".into(),
            replace: "b".into(),
            ..Default::default()
        },
    );
    h.click_label("Replace all", &mut text);
    assert!(!text.contains('a'), "{} left", text.matches('a').count());
}

/// handleReplace moves to the first match at or after the end of the text
/// it just put in, so a replacement holding the query is not matched again.
#[test]
fn replace_moves_past_the_replacement() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "a b a".to_owned();
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            show_replace: true,
            query: "a".into(),
            replace: "aa".into(),
            ..Default::default()
        },
    );
    h.click_label("Replace", &mut text);
    assert_eq!(text, "aa b a");
    h.code(vec![], &mut text);
    let f = h.find(id);
    assert_eq!(f.matches[f.current], 5..6, "the next original match");
}

#[test]
fn replace_one_and_counts_update() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "x é x é".to_owned();
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            show_replace: true,
            query: "é".into(),
            replace: "日本".into(),
            ..Default::default()
        },
    );
    h.click_label("Replace", &mut text);
    assert_eq!(text, "x 日本 x é");
    h.code(vec![], &mut text);
    assert_eq!(h.find(id).matches.len(), 1);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "x 日本 x 日本");
    let out = h.code(vec![], &mut text);
    assert!(texts(&out).iter().any(|(t, _)| t == "0 results"));
}

#[test]
fn an_empty_query_finds_nothing_and_cannot_replace() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "abc".to_owned();
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            show_replace: true,
            replace: "x".into(),
            ..Default::default()
        },
    );
    h.code(vec![], &mut text);
    let out = h.code(vec![], &mut text);
    assert!(texts(&out).iter().any(|(t, _)| t == "0 results"));
    h.click_label("Replace all", &mut text);
    h.click_label("Replace", &mut text);
    assert_eq!(text, "abc");
}

/// Typing while the bar is open: the frame's matches were found for the
/// text before the keystroke, and the layouter cuts the new text at them.
#[test]
fn typing_while_a_multibyte_match_is_marked_does_not_panic() {
    let h = H::new();
    let id = h.code_id();
    let mut text = "日本".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.code(vec![], &mut text);
    h.set_find(
        id,
        Find {
            open: true,
            query: "日".into(),
            ..Default::default()
        },
    );
    h.code(vec![], &mut text);
    assert_eq!(h.find(id).matches.len(), 1);
    h.ctx.memory_mut(|m| m.request_focus(id));
    set_cursor(&h.ctx, id, &text, 0..0);
    h.code(vec![Event::Text("a".into())], &mut text);
    assert_eq!(text, "a日本");
}

// ---------------------------------------------------------------------------
// Layout cache and cost.

#[test]
fn the_galley_is_laid_out_again_only_when_its_inputs_change() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let id = Id::new("cache");
    let font = FontId::monospace(13.);
    let mut out: Vec<Arc<Galley>> = Vec::new();
    let mut lay = |text: &str, known: &Known, search: &[std::ops::Range<usize>], dark: bool| {
        // B9: the theme's palette, not egui's visuals, colours the text.
        let theme = &crate::palettes::THEMES[if dark { 7 } else { 0 }];
        crate::theme::apply(&ctx, theme, 13.);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let marks = Marks {
                    known: Some(known),
                    search,
                    current: None,
                    hidden: &[],
                };
                out.push(layout::galley(
                    ui,
                    id,
                    text,
                    Mode::Json,
                    &marks,
                    font.clone(),
                    400.,
                ));
            });
        });
    };
    let k = known();
    let mut same_names = known();
    same_names.add(Scope::Request, [("hostname", "changed value")]);
    let mut more = known();
    more.add(Scope::Runtime, [("nope", "now set")]);
    let text = "{\"a\": \"{{nope}}\"}";
    lay(text, &k, &[], false); // 0
    lay(text, &k, &[], false); // 1: cached
    lay(text, &same_names, &[], false); // 2: only a value changed
    lay("{\"a\": \"{{nope}}\"} ", &k, &[], false); // 3: edited
    lay(text, &more, &[], false); // 4: `nope` now resolves
    lay(text, &more, &[0..1, 1..1], false); // 5: a search match
    lay(text, &more, &[0..1, 1..1], true); // 6: theme
    let same = |a: usize, b: usize| Arc::ptr_eq(&out[a], &out[b]);
    assert!(same(0, 1));
    assert!(same(1, 2), "colours depend on names, not values");
    assert!(!same(2, 3));
    assert!(!same(3, 4));
    assert!(!same(4, 5));
    assert!(!same(5, 6));
    // The variable turned green once it resolved (light theme colours).
    crate::theme::set_palette(crate::palettes::THEMES[0].palette);
    let colour_of_var = |g: &Galley| {
        g.job
            .sections
            .iter()
            .find(|s| &g.job.text[s.byte_range.clone()] == "{{nope}}")
            .map(|s| s.format.color)
    };
    assert_eq!(colour_of_var(&out[0]), Some(invalid()));
    assert_eq!(colour_of_var(&out[4]), Some(valid()));
}

#[test]
fn a_one_mib_body_costs_little_per_frame_once_laid_out() {
    let h = H::new();
    let line = "{\"name\": \"{{host}}\", \"é\": \"日本\", \"n\": 12345},\n";
    let mut text = line.repeat((1 << 20) / line.len() + 1);
    let id = h.code_id();
    let galley = |h: &H| {
        h.ctx
            .data(|d| d.get_temp::<layout::Cached>(id.with("galley")))
            .map(|c| c.1)
            .unwrap()
    };
    h.code(vec![], &mut text);
    let first = galley(&h);
    // Find bar open: matches found once, then only fingerprints per frame.
    h.set_find(
        id,
        Find {
            open: true,
            query: "host".into(),
            ..Default::default()
        },
    );
    h.code(vec![], &mut text);
    let with_marks = galley(&h);
    assert!(!Arc::ptr_eq(&first, &with_marks));
    let start = Instant::now();
    for _ in 0..3 {
        h.code(vec![], &mut text);
    }
    let per_frame = start.elapsed() / 3;
    assert!(Arc::ptr_eq(&with_marks, &galley(&h)), "no new layout");
    assert!(
        per_frame < crate::test_time::scaled(Duration::from_millis(500)),
        "{per_frame:?}"
    );
}

/// A minified (one-line) body with many search matches or variables: each
/// cut looks its match up again from the start of the line.
#[test]
fn one_long_line_with_many_matches_lays_out_in_linear_time() {
    let k = known();
    let time = |text: &str, search: &[std::ops::Range<usize>]| {
        let start = Instant::now();
        let job = layout::job(
            text,
            Mode::Json,
            &Marks {
                known: Some(&k),
                search,
                current: Some(0),
                hidden: &[],
            },
            FontId::monospace(13.),
            f32::INFINITY,
        );
        assert!(!job.sections.is_empty());
        start.elapsed()
    };
    let one_line = "{\"a\":1},".repeat(12_000);
    let many_lines = "{\"a\":1},\n".repeat(12_000);
    let hits = |text: &str| find_matches(text, "a", true, false, MATCH_LIMIT);
    let slow = time(&one_line, &hits(&one_line));
    let fast = time(&many_lines, &hits(&many_lines));
    assert!(
        slow < fast * 20 + crate::test_time::scaled(Duration::from_millis(200)),
        "one line {slow:?} vs many lines {fast:?}"
    );
    let vars = "{{host}}".repeat(12_000);
    let vars_lines = "{{host}}\n".repeat(12_000);
    let slow = time(&vars, &[]);
    let fast = time(&vars_lines, &[]);
    assert!(
        slow < fast * 20 + crate::test_time::scaled(Duration::from_millis(200)),
        "one line {slow:?} vs many lines {fast:?}"
    );
}
