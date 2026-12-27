use super::layout::{self, invalid, valid, Marks, Mode};
use super::marks::*;
use super::*;
use eframe::egui;

fn known() -> Known {
    let mut known = Known::default();
    known.add(Scope::Global, [("host", "global"), ("g", "1")]);
    known.add(
        Scope::Environment,
        [("host", "https://env.test"), ("token", "t")],
    );
    known.add(Scope::Request, [("id", "7")]);
    known.add(Scope::Runtime, [("session", "s")]);
    known.process_env.insert("SECRET".into(), "p".into());
    known
}

fn inner(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut base = 0;
    for line in text.split_inclusive('\n') {
        let mut found = Vec::new();
        line_placeholders(line.trim_end_matches('\n'), base, &mut found);
        out.extend(found.into_iter().map(|p| &text[p.inner]));
        base += line.len();
    }
    out
}

#[test]
fn placeholders_follow_interpolation() {
    assert_eq!(inner("{{a}} x {{ b }}{{c.d}}"), ["a", " b ", "c.d"]);
    assert!(inner("{{}} {{a}b}} {{open").is_empty());
    // A placeholder does not span lines.
    assert!(inner("{{a\n}}").is_empty());
    assert_eq!(inner("x\n{{y}}"), ["y"]);
    let p = placeholder_at("ab {{name}} c", 5).unwrap();
    assert_eq!(p.whole, 3..11);
    assert_eq!(p.inner, 5..9);
    assert!(placeholder_at("ab {{name}} c", 1).is_none());
    assert!(placeholder_at("{{a}}\n{{b}}", 7).is_some());
}

#[test]
fn path_params_end_at_url_separators() {
    let url = "https://h/users/:id/posts/:post?x=/:no=1";
    let found: Vec<&str> = path_params(url).into_iter().map(|r| &url[r]).collect();
    assert_eq!(found, [":id", ":post", ":no"]);
    assert!(path_params("https://h/:").is_empty());
}

#[test]
fn known_resolves_like_the_request() {
    let k = known();
    assert!(
        matches!(k.find("host"), Found::Var(v) if v.value == "https://env.test" && v.scope == Scope::Environment)
    );
    assert!(matches!(k.find(" id "), Found::Var(v) if v.scope == Scope::Request));
    assert_eq!(k.find("process.env.SECRET"), Found::ProcessEnv("p"));
    assert_eq!(k.find("process.env.NOPE"), Found::NoProcessEnv);
    assert!(!Found::NoProcessEnv.valid(), "an unset name is red");
    assert_eq!(k.find("$timestamp"), Found::Dynamic(true));
    assert_eq!(k.find("$randomInt"), Found::Dynamic(false));
    assert_eq!(k.find("$nope"), Found::UnknownDynamic);
    // Spaces keep a dynamic name from matching, as in Bruno.
    assert_eq!(k.find(" $guid "), Found::UnknownDynamic);
    assert_eq!(k.find("missing"), Found::Missing);
    assert!(!Found::Missing.valid() && Found::Dynamic(false).valid());
    assert!(known::valid_name("a.b-c_1") && !known::valid_name("a b"));
}

#[test]
fn hints_are_grouped_by_scope_with_dynamic_last() {
    let hints = known().hints();
    let names: Vec<&str> = hints.iter().take(6).map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["g", "host", "token", "id", "session", "process.env.SECRET"]
    );
    assert_eq!(hints[6], ("$guid".into(), Scope::Dynamic));
    assert_eq!(hints.len(), 6 + bruno_http::dynamic::NAMES.len());
}

#[test]
fn filtering_matches_substrings_and_dynamic_prefixes() {
    let hints = known().hints();
    let names = |word: &str| -> Vec<String> {
        filter_hints(&hints, word)
            .into_iter()
            .map(|(n, _)| n)
            .collect()
    };
    assert_eq!(names("OS"), ["host"]);
    assert_eq!(
        names("$randomI"),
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
    assert_eq!(names("$guid"), ["$guid"], "an exact name is still offered");
}

#[test]
fn completion_context_and_insertion() {
    let at = |text: &str| {
        let cursor = text.find('|').unwrap();
        let text = text.replace('|', "");
        completion_at(&text, cursor, false).map(|c| (c.word, c.to))
    };
    assert_eq!(at("x {{ho|"), Some(("ho".into(), 6)));
    assert_eq!(at("{{|"), Some((String::new(), 2)));
    assert_eq!(at("{{{|"), None);
    assert_eq!(at("{ho|"), None);
    assert_eq!(at("{{a b|"), None);
    assert_eq!(at("a\n{{x|"), Some(("x".into(), 5)));

    let fill = |text: &str, name: &str| {
        let cursor = text.find('|').unwrap();
        let mut text = text.replace('|', "");
        let at = completion_at(&text, cursor, false).unwrap();
        let end = apply_completion(&mut text, &at, name);
        text.insert(end, '|');
        text
    };
    assert_eq!(fill("u={{ho|", "host"), "u={{host}}|");
    assert_eq!(fill("u={{ho|}}", "host"), "u={{host|}}");
    assert_eq!(fill("u={{ho|st}} z", "token"), "u={{token|}} z");
    // The rest of a name is kept when no braces close it.
    assert_eq!(fill("{{ho|st", "host"), "{{host}}|st");
    assert_eq!(fill("{{h|} ", "host"), "{{host}|} ");

    let mut text = "a b".to_owned();
    let manual = Completion {
        from: 2,
        to: 2,
        word: String::new(),
        insert: Insert::Whole,
    };
    assert_eq!(apply_completion(&mut text, &manual, "id"), 8);
    assert_eq!(text, "a {{id}}b");

    // One-line fields also open the list right after a lone `{`.
    assert_eq!(completion_at("a{", 2, false), None);
    let single = completion_at("a{", 2, true).unwrap();
    assert_eq!(single.insert, Insert::SingleBrace);
    assert_eq!(completion_at("a{h", 3, true), None);
    let mut text = "a{".to_owned();
    assert_eq!(apply_completion(&mut text, &single, "id"), 7);
    assert_eq!(text, "a{{id}}");
    let mut text = "a{}".to_owned();
    let at = completion_at(&text, 2, true).unwrap();
    apply_completion(&mut text, &at, "id");
    assert_eq!(text, "a{{id}}");
}

#[test]
fn search_options_and_replace() {
    let text = "Foo foo food fOO_x";
    let found = |case, whole| -> Vec<&str> {
        find_matches(text, "foo", case, whole, 100)
            .into_iter()
            .map(|r| &text[r])
            .collect()
    };
    assert_eq!(found(false, false), ["Foo", "foo", "foo", "fOO"]);
    assert_eq!(found(true, false), ["foo", "foo"]);
    assert_eq!(found(false, true), ["Foo", "foo"]);
    assert_eq!(find_matches(text, "o", true, false, 2).len(), 2);
    assert!(find_matches(text, "", false, false, 9).is_empty());
    // Non-ASCII text keeps its byte offsets.
    let text = "Ärger ärger";
    assert_eq!(find_matches(text, "rger", false, false, 9), [2..6, 9..13]);
    let mut text = "a-b-c".to_owned();
    let ranges = find_matches(&text, "-", true, false, 9);
    replace_ranges(&mut text, &ranges, "::");
    assert_eq!(text, "a::b::c");
}

#[test]
fn offsets_convert_between_chars_and_bytes() {
    let text = "é{{a}}";
    assert_eq!(byte_of_char(text, 1), 2);
    assert_eq!(char_of_byte(text, 2), 1);
    assert_eq!(byte_of_char(text, 99), text.len());
    assert_ne!(fingerprint(b"abcdefgh1"), fingerprint(b"abcdefgh2"));
    assert_ne!(fingerprint(b""), fingerprint(b"\0"));
}

type Painted = Vec<(String, Color32, Color32)>;

fn colors(
    text: &str,
    mode: Mode,
    search: &[std::ops::Range<usize>],
    current: Option<usize>,
) -> Painted {
    let k = known();
    let job = layout::job(
        text,
        mode,
        &Marks {
            known: Some(&k),
            search,
            current,
            hidden: &[],
        },
        FontId::monospace(13.),
        f32::INFINITY,
    );
    assert_eq!(job.text, text);
    let mut at = 0;
    for section in &job.sections {
        assert_eq!(section.byte_range.start, at, "sections cover the text");
        at = section.byte_range.end;
    }
    assert_eq!(at, text.len());
    job.sections
        .iter()
        .map(|s| {
            (
                text[s.byte_range.clone()].to_owned(),
                s.format.color,
                s.format.background,
            )
        })
        .collect()
}

#[test]
fn layout_colours_variables_by_whether_they_resolve() {
    let spans = colors("{{host}}/x/{{nope}}/{{$guid}}", Mode::Plain, &[], None);
    let color_of = |part: &str| spans.iter().find(|(t, _, _)| t == part).unwrap().1;
    assert_eq!(color_of("{{host}}"), valid());
    assert_eq!(color_of("{{nope}}"), invalid());
    assert_eq!(color_of("{{$guid}}"), valid());
    // JSON tokens around a variable keep their colours.
    let spans = colors("{\"a\": \"{{id}}\", \"n\": 1}", Mode::Json, &[], None);
    assert!(spans.iter().any(|(t, c, _)| t == "{{id}}" && *c == valid()));
    assert!(spans
        .iter()
        .any(|(t, c, _)| t == "\"a\"" && *c != valid() && *c != ink()));
    // URL path parameters.
    let spans = colors("https://h/:id?q={{x}}", Mode::Url, &[], None);
    assert!(spans.iter().any(|(t, c, _)| t == ":id" && *c == valid()));
    assert!(spans
        .iter()
        .any(|(t, c, _)| t == "{{x}}" && *c == invalid()));
}

#[test]
fn layout_marks_search_matches_and_the_current_one() {
    let text = "ab\nab ab";
    let spans = colors(text, Mode::Plain, &[0..2, 3..5, 6..8], Some(1));
    let backgrounds: Vec<Color32> = spans
        .iter()
        .filter(|(t, _, _)| t == "ab")
        .map(|(_, _, b)| *b)
        .collect();
    assert_eq!(backgrounds.len(), 3);
    assert_ne!(backgrounds[1], backgrounds[0]);
    assert_eq!(backgrounds[0], backgrounds[2]);
    assert!(backgrounds.iter().all(|b| *b != Color32::TRANSPARENT));
}

#[test]
fn large_text_skips_language_colours_but_keeps_variables() {
    let mut text = "{\"k\": 1}\n".repeat(layout::SYNTAX_LIMIT / 9 + 1);
    text.push_str("{{nope}}");
    let job = layout::job(
        &text,
        Mode::Json,
        &Marks {
            known: Some(&known()),
            search: &[],
            current: None,
            hidden: &[],
        },
        FontId::monospace(13.),
        f32::INFINITY,
    );
    // Plain lines merge into one section; the variable gets its own.
    assert_eq!(job.sections.len(), 2);
    assert_eq!(job.sections[1].format.color, invalid());
}

// Headless frames.

struct Harness {
    ctx: egui::Context,
    known: Option<Arc<Known>>,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        Self {
            ctx,
            known: Some(Arc::new(known())),
        }
    }
    fn run(&self, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            events,
            ..Default::default()
        };
        let known = self.known.clone();
        let _ = self.ctx.run(input, |ctx| {
            if let Some(known) = known.clone() {
                set_known(ctx, known);
            }
            CentralPanel::default().show(ctx, |ui| draw(ui));
        });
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

fn text_event(text: &str) -> Event {
    Event::Text(text.into())
}

/// The id `code` gives its editor in the harness's panel.
fn code_id(h: &Harness) -> Id {
    let mut id = None;
    h.run(vec![], |ui| id = Some(ui.id().with("code")));
    id.unwrap()
}

#[test]
fn known_variables_last_one_pass() {
    let h = Harness::new();
    h.run(vec![], |ui| assert!(super::known(ui.ctx()).is_some()));
    let _ = h.ctx.run(RawInput::default(), |ctx| {
        assert!(super::known(ctx).is_none())
    });
}

fn assist_open(h: &Harness, id: Id) -> bool {
    h.ctx
        .data(|d| d.get_temp::<Assist>(id.with("assist")))
        .is_some_and(|a| a.open)
}

#[test]
fn typing_double_braces_offers_variables_and_enter_inserts() {
    let h = Harness::new();
    let id = code_id(&h);
    let mut text = String::new();
    let frame = |events: Vec<Event>, text: &mut String| {
        let mut changed = false;
        h.run(events, |ui| changed |= code(ui, text, "", Mode::Plain));
        changed
    };
    h.ctx.memory_mut(|m| m.request_focus(id));
    frame(vec![], &mut text);
    frame(vec![text_event("{{to")], &mut text);
    assert_eq!(text, "{{to");
    assert!(assist_open(&h, id), "the list opens after {{");
    assert!(frame(vec![key(Key::Enter, Modifiers::NONE)], &mut text));
    assert_eq!(
        text, "{{token}}",
        "Enter takes the first hint, not a newline"
    );
    assert!(!assist_open(&h, id));
    // Esc closes the list and it stays closed until the text changes.
    frame(vec![text_event(" {{")], &mut text);
    assert!(assist_open(&h, id));
    frame(vec![key(Key::Escape, Modifiers::NONE)], &mut text);
    assert!(!assist_open(&h, id));
    frame(vec![], &mut text);
    assert!(!assist_open(&h, id));
    // Arrow keys move through the list; Tab accepts too.
    frame(vec![text_event("ho")], &mut text);
    assert!(assist_open(&h, id));
    frame(
        vec![
            key(Key::ArrowDown, Modifiers::NONE),
            key(Key::Tab, Modifiers::NONE),
        ],
        &mut text,
    );
    assert!(text.starts_with("{{token}} {{"), "{text}");
    assert!(
        text.ends_with("}}") && text != "{{token}} {{host}}",
        "{text}"
    );
}

#[test]
fn ctrl_space_offers_variables_outside_braces() {
    let h = Harness::new();
    let id = Id::new("field");
    let mut text = "a ".to_owned();
    let frame = |events: Vec<Event>, text: &mut String| {
        let mut changed = false;
        h.run(events, |ui| {
            changed |= ui.add(VarText::new(text).id(id)).changed();
        });
        changed
    };
    frame(vec![], &mut text);
    h.ctx.memory_mut(|m| m.request_focus(id));
    frame(vec![key(Key::End, Modifiers::NONE)], &mut text);
    frame(vec![key(Key::Space, Modifiers::CTRL)], &mut text);
    assert!(assist_open(&h, id));
    assert!(frame(vec![key(Key::Enter, Modifiers::NONE)], &mut text));
    assert_eq!(text, "a {{g}}");
}

#[test]
fn hovering_a_variable_shows_its_card() {
    let h = Harness::new();
    let mut text = "{{host}} and more".to_owned();
    let id = Id::new("hover");
    let mut rect = Rect::NOTHING;
    h.run(vec![], |ui| {
        rect = ui.add(VarText::new(&mut text).id(id)).rect;
    });
    let at = rect.left_center() + vec2(12., 0.);
    for _ in 0..2 {
        h.run(vec![Event::PointerMoved(at)], |ui| {
            ui.add(VarText::new(&mut text).id(id));
        });
    }
    let assist = h
        .ctx
        .data(|d| d.get_temp::<Assist>(id.with("assist")))
        .unwrap();
    let (inner, _) = assist.hover.expect("pointer is on the variable");
    assert_eq!(&text[inner], "host");
    assert!(assist.card.is_some(), "the card was drawn");
    // Moving away closes it.
    h.run(
        vec![Event::PointerMoved(rect.right_bottom() + vec2(50., 200.))],
        |ui| {
            ui.add(VarText::new(&mut text).id(id));
        },
    );
    let assist = h
        .ctx
        .data(|d| d.get_temp::<Assist>(id.with("assist")))
        .unwrap();
    assert!(assist.hover.is_none());
}

#[test]
fn hover_cards_draw_for_every_kind_of_name() {
    let k = known();
    let ctx = egui::Context::default();
    for name in [
        "host",
        "session",
        "process.env.SECRET",
        "$guid",
        "$timestamp",
        "$nope",
        "nope",
        "a b",
    ] {
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| card(ui, Id::new(name), name, k.find(name), &k));
        });
    }
}

#[test]
fn find_bar_counts_moves_and_replaces() {
    let h = Harness::new();
    let id = code_id(&h);
    let mut text = "one two one three one".to_owned();
    let frame = |events: Vec<Event>, text: &mut String| {
        h.run(events, |ui| {
            code(ui, text, "", Mode::Plain);
        });
    };
    let find = |h: &Harness| h.ctx.data(|d| d.get_temp::<Find>(id.with("find"))).unwrap();
    h.ctx.memory_mut(|m| m.request_focus(id));
    frame(vec![], &mut text);
    frame(vec![key(Key::F, Modifiers::COMMAND)], &mut text);
    assert!(find(&h).open);
    frame(vec![], &mut text);
    frame(vec![text_event("one")], &mut text);
    let f = find(&h);
    assert_eq!(f.query, "one");
    assert_eq!(f.matches.len(), 3);
    frame(vec![key(Key::Enter, Modifiers::NONE)], &mut text);
    assert_eq!(find(&h).current, 1);
    frame(vec![key(Key::Enter, Modifiers::SHIFT)], &mut text);
    assert_eq!(find(&h).current, 0);
    // The current match is selected in the editor.
    frame(vec![], &mut text);
    let selected = TextEdit::load_state(&h.ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.as_sorted_char_range());
    assert_eq!(selected, Some(0..3));
    // Replacing updates the matches.
    replace_ranges(&mut text, &find(&h).matches, "1");
    assert_eq!(text, "1 two 1 three 1");
    frame(vec![], &mut text);
    assert_eq!(find(&h).matches.len(), 0);
    // Esc in the bar closes it.
    h.ctx
        .memory_mut(|m| m.request_focus(id.with("find").with("query")));
    frame(vec![key(Key::Escape, Modifiers::NONE)], &mut text);
    assert!(!find(&h).open);
}

#[test]
fn ctrl_h_opens_the_bar_with_replace_and_the_selection() {
    let h = Harness::new();
    let id = code_id(&h);
    let mut text = "alpha beta".to_owned();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run(vec![], |ui| {
        code(ui, &mut text, "", Mode::Plain);
    });
    set_cursor(&h.ctx, id, &text, 6..10);
    h.run(vec![key(Key::H, Modifiers::CTRL)], |ui| {
        code(ui, &mut text, "", Mode::Plain);
    });
    let f = h.ctx.data(|d| d.get_temp::<Find>(id.with("find"))).unwrap();
    assert!(f.open && f.show_replace);
    assert_eq!(f.query, "beta");
}

#[test]
fn a_large_body_is_laid_out_once() {
    let h = Harness::new();
    let line = "{\"name\": \"{{host}}\", \"n\": 12345, \"ok\": true},\n";
    let mut text = line.repeat((1 << 20) / line.len() + 1);
    assert!(text.len() > 1 << 20);
    let id = code_id(&h);
    let galley = |h: &Harness| {
        h.ctx
            .data(|d| d.get_temp::<layout::Cached>(id.with("galley")))
            .map(|c| c.1)
    };
    h.run(vec![], |ui| {
        code(ui, &mut text, "", Mode::Json);
    });
    let first = galley(&h).unwrap();
    let start = std::time::Instant::now();
    for _ in 0..3 {
        h.run(vec![], |ui| {
            code(ui, &mut text, "", Mode::Json);
        });
    }
    let per_frame = start.elapsed() / 3;
    assert!(Arc::ptr_eq(&first, &galley(&h).unwrap()), "no new layout");
    // Generous, for unoptimised test builds on slow machines.
    assert!(
        per_frame < crate::test_time::scaled(std::time::Duration::from_millis(500)),
        "{per_frame:?}"
    );
}

#[test]
fn editors_draw_without_variables() {
    let h = Harness {
        known: None,
        ..Harness::new()
    };
    let mut text = "{{x}}".to_owned();
    h.run(vec![], |ui| {
        ui.add(VarText::new(&mut text).url().hint("URL"));
        code(ui, &mut text, "hint", Mode::JavaScript);
    });
}
