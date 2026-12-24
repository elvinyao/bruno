//! B15d: the code editor's status bar and long-line mode (RQ-151).
use super::layout::Mode;
use super::statusbar::{has_long_line, mode_label, status_text, toggle_label, LONG_LINE_LIMIT};

#[test]
fn long_lines_are_counted_like_javascript() {
    assert!(!has_long_line(&"x".repeat(LONG_LINE_LIMIT)));
    assert!(has_long_line(&format!(
        "short\n{}",
        "x".repeat(LONG_LINE_LIMIT + 1)
    )));
    assert!(!has_long_line(&format!(
        "{}\r{}",
        "x".repeat(15_000),
        "y".repeat(15_000)
    )));
    // An emoji is two UTF-16 code units.
    assert!(has_long_line(&"😀".repeat(LONG_LINE_LIMIT / 2 + 1)));
    assert!(!has_long_line(&"é".repeat(LONG_LINE_LIMIT)));
}

#[test]
fn status_text_names_size_and_mode() {
    let text = format!("{{\"a\":\"{}\"}}", "x".repeat(LONG_LINE_LIMIT + 1));
    assert_eq!(status_text(&text, Mode::Json, false), "19.5KB · json mode");
    assert_eq!(
        status_text(&text, Mode::Json, true),
        "19.5KB · plain text mode · editor features turned off for performance"
    );
    assert_eq!(
        status_text("ab", Mode::Plain, false),
        "2B · plain text mode"
    );
    assert_eq!(mode_label(Mode::JavaScript), "javascript");
    assert_eq!(mode_label(Mode::Xml), "xml");
    assert_eq!(toggle_label(true), "enable full editor");
    assert_eq!(toggle_label(false), "disable full editor");
}

#[test]
fn the_toggle_sticks_until_the_long_line_goes() {
    let ctx = eframe::egui::Context::default();
    let long = "x".repeat(LONG_LINE_LIMIT + 1);
    let _ = ctx.run(Default::default(), |ctx| {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            let id = ui.id().with("code");
            assert_eq!(
                super::statusbar::long_line_mode(ui, id, &long),
                (true, true)
            );
            ui.data_mut(|d| d.insert_temp(id.with("full-editor"), true));
            assert_eq!(
                super::statusbar::long_line_mode(ui, id, &long),
                (true, false)
            );
            assert_eq!(
                super::statusbar::long_line_mode(ui, id, "short"),
                (false, false)
            );
            assert_eq!(
                super::statusbar::long_line_mode(ui, id, &long),
                (true, true)
            );
        });
    });
}

#[test]
fn ctrl_click_finds_the_link_under_the_pointer() {
    use super::link_at;
    let text = "{{base}}/x see https://docs.test/a?b=1 and http://é.test";
    let start = text.find("https").unwrap();
    let chars = |byte: usize| text[..byte].chars().count();
    assert_eq!(
        link_at(text, chars(start)).as_deref(),
        Some("https://docs.test/a?b=1")
    );
    assert_eq!(
        link_at(text, chars(start) + 5).as_deref(),
        Some("https://docs.test/a?b=1")
    );
    assert_eq!(link_at(text, 0), None);
    assert_eq!(link_at(text, chars(text.find("and").unwrap())), None);
    assert_eq!(link_at("", 0), None);
    assert!(link_at(text, chars(text.find("http://").unwrap()) + 8).is_some());
}

#[test]
fn url_newlines_show_as_arrows_one_for_one() {
    use super::newline_arrows;
    let text = "https://a.test/x\n?q=1\n";
    let shown = newline_arrows(text);
    assert_eq!(shown, "https://a.test/x↲?q=1↲");
    assert_eq!(shown.chars().count(), text.chars().count());
    assert_eq!(newline_arrows("plain"), "plain");
}

/// The long-line check is remembered per text, and an edit that keeps the
/// length (a line break typed over a character) is still noticed.
#[test]
fn long_line_check_follows_same_length_edits() {
    let ctx = eframe::egui::Context::default();
    let long = "x".repeat(LONG_LINE_LIMIT + 2);
    let mut split = long.clone();
    split.replace_range(LONG_LINE_LIMIT / 2..LONG_LINE_LIMIT / 2 + 1, "\n");
    assert_eq!(split.len(), long.len());
    let _ = ctx.run(Default::default(), |ctx| {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            let id = ui.id().with("cached");
            let mode = |text: &str| super::statusbar::long_line_mode(ui, id, text).0;
            assert!(mode(&long));
            assert!(mode(&long));
            assert!(!mode(&split));
            assert!(mode(&long));
        });
    });
}

/// The read-only view shows the status bar for a long line, as Bruno's
/// read-only CodeEditor does, and none for ordinary text.
#[test]
fn read_only_view_shows_the_status_bar_for_long_lines() {
    let ctx = eframe::egui::Context::default();
    crate::theme::set_fonts(&ctx, None);
    let texts = |text: &str| -> Vec<String> {
        let output = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                super::view(ui, text, super::Mode::Json);
            });
        });
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                eframe::egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    };
    let long = format!("{{\"a\":\"{}\"}}", "x".repeat(LONG_LINE_LIMIT));
    let shown = texts(&long);
    assert!(
        shown.iter().any(|t| t == "enable full editor"),
        "{:?}",
        shown.iter().map(|t| t.len()).collect::<Vec<_>>()
    );
    assert!(shown
        .iter()
        .any(|t| t.ends_with("plain text mode · editor features turned off for performance")));
    let short = texts("{\"a\":1}");
    assert!(!short.iter().any(|t| t.contains("full editor")));
}
