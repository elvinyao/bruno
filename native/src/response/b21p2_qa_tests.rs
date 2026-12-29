//! B21 part 2 QA: selecting response text (RS-062) the way CodeMirror's
//! read-only editor does: drag, double-click word, triple-click line,
//! shift-click extend, over LF and CRLF bodies.
use super::*;

fn reply(raw: &[u8], content_type: &str) -> Reply {
    Reply {
        status: 200,
        elapsed: Duration::ZERO,
        headers: vec![("content-type".into(), content_type.into())],
        view: Arc::new(Body::new(raw)),
        raw: Arc::from(raw),
        failed: false,
        reason: None,
        url: String::new(),
        results: Default::default(),
        logs: vec![],
        errors: vec![],
        script_errors: vec![],
    }
}

struct View {
    ctx: eframe::egui::Context,
    viewer: Viewer,
    reply: Reply,
    painted: Vec<(String, Rect)>,
    copied: Vec<String>,
}

impl View {
    fn new(raw: &[u8], content_type: &str) -> Self {
        let reply = reply(raw, content_type);
        let mut viewer = Viewer::default();
        viewer.on_reply(&reply);
        viewer.preview = false;
        let ctx = eframe::egui::Context::default();
        crate::theme::install(&ctx);
        let mut ui = Self {
            ctx,
            viewer,
            reply,
            painted: vec![],
            copied: vec![],
        };
        ui.frame(vec![]);
        ui.frame(vec![]);
        ui
    }

    fn frame(&mut self, events: Vec<Event>) {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::PointerButton { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            modifiers,
            events,
            ..Default::default()
        };
        let (viewer, reply) = (&mut self.viewer, &self.reply);
        let output = self.ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let host = Host {
                    path: None,
                    stacked: false,
                };
                let _ = viewer.show(ui, reply, host);
            });
        });
        self.painted.clear();
        for shape in &output.shapes {
            if let epaint::Shape::Text(t) = &shape.shape {
                self.painted
                    .push((t.galley.text().to_owned(), t.visual_bounding_rect()));
            }
        }
        for command in &output.platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                self.copied.push(text.clone());
            }
        }
    }

    fn row(&self, text: &str) -> Rect {
        self.painted
            .iter()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("{text:?} not painted: {:?}", self.painted))
            .1
    }

    /// `n` quick clicks at `at`, after a pause long enough (egui counts
    /// clicks within 0.3 s, at 1/60 s a frame) not to join earlier ones.
    fn clicks(&mut self, at: Pos2, n: usize, modifiers: Modifiers) {
        for _ in 0..30 {
            self.frame(vec![]);
        }
        self.frame(vec![Event::PointerMoved(at)]);
        for _ in 0..n {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            };
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
        }
        self.frame(vec![]);
    }
}

fn text_of(ui: &View) -> &str {
    let range = ui.viewer.selection.range();
    ui.reply.view.text.get(range).unwrap_or_default()
}

/// A triple click selects the line without its line break, as CodeMirror
/// does; on a CRLF body the `\r` is part of the break, not the line.
#[test]
fn qa_triple_click_on_crlf_selects_the_line_only() {
    let mut ui = View::new(b"line one\r\nline two\r\nline three", "text/plain");
    let at = ui.row("line two").center();
    ui.clicks(at, 3, Modifiers::NONE);
    assert_eq!(text_of(&ui), "line two");
}

#[test]
fn qa_triple_click_on_lf_selects_the_line() {
    let mut ui = View::new(b"line one\nline two\nline three", "text/plain");
    let at = ui.row("line two").center();
    ui.clicks(at, 3, Modifiers::NONE);
    assert_eq!(text_of(&ui), "line two");
}

/// A double click takes the word; a shift-click then extends from the
/// word's start, as CodeMirror extends a selection.
#[test]
fn qa_double_click_word_then_shift_click_extends() {
    let mut ui = View::new(b"alpha beta_gamma delta\nsecond line", "text/plain");
    let row = ui.row("alpha beta_gamma delta");
    // About the middle of "beta_gamma".
    let at = pos2(row.left() + row.width() * 0.45, row.center().y);
    ui.clicks(at, 2, Modifiers::NONE);
    assert_eq!(text_of(&ui), "beta_gamma");
    let end = ui.row("second line");
    ui.clicks(pos2(end.right() + 20., end.center().y), 1, Modifiers::SHIFT);
    assert_eq!(text_of(&ui), "beta_gamma delta\nsecond line");
}

/// A plain click collapses the selection; Copy then copies nothing.
#[test]
fn qa_click_collapses_and_copy_sends_nothing() {
    let mut ui = View::new(b"one two three", "text/plain");
    let row = ui.row("one two three");
    ui.clicks(pos2(row.left() + 4., row.center().y), 2, Modifiers::NONE);
    assert_eq!(text_of(&ui), "one");
    ui.clicks(pos2(row.right() - 4., row.center().y), 1, Modifiers::NONE);
    assert!(ui.viewer.selection.range().is_empty());
    ui.copied.clear();
    ui.frame(vec![Event::Copy]);
    assert!(ui.copied.is_empty(), "{:?}", ui.copied);
}

/// A single 3 MiB line (no breaks: drawn as 1 KiB rows) can be selected
/// whole with a triple click, and a frame stays cheap.
#[test]
fn qa_triple_click_on_a_huge_single_line() {
    let line = "x".repeat(3 * 1024 * 1024);
    let mut ui = View::new(line.as_bytes(), "text/plain");
    ui.viewer.large_shown = true;
    // A body this large is laid out off the UI thread.
    let deadline = Instant::now() + crate::test_time::scaled(Duration::from_secs(10));
    let first = loop {
        ui.frame(vec![]);
        if let Some(rect) = ui
            .painted
            .iter()
            .find(|(t, _)| t.starts_with("xxxx") && t.len() > 500)
            .map(|(_, r)| *r)
        {
            break rect;
        }
        assert!(
            Instant::now() < deadline,
            "no row of the line: {:?}",
            ui.painted
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    // The row is wider than the window: click near its start.
    ui.clicks(
        pos2(first.left() + 30., first.center().y),
        3,
        Modifiers::NONE,
    );
    assert_eq!(ui.viewer.selection.range(), 0..line.len());
    let start = Instant::now();
    ui.frame(vec![]);
    let took = start.elapsed();
    assert!(
        took < crate::test_time::scaled(Duration::from_millis(500)),
        "{took:?}"
    );
}

/// A selection whose ends fall inside a multibyte character (left from an
/// older body) is drawn and copied without slicing the character, and a
/// new reply starts with no selection even if its body reused memory.
#[test]
fn stale_selection_on_japanese_text_is_clamped() {
    let mut ui = View::new("日本語のテキスト\n二行目".as_bytes(), "text/plain");
    // Inside 日 and inside 語: not character boundaries.
    ui.viewer.selection.anchor = 1;
    ui.viewer.selection.head = 7;
    ui.frame(vec![]);
    let range = ui.viewer.selection.range();
    let text = "日本語のテキスト\n二行目";
    assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
    assert_eq!(text_of(&ui), "日本");
    ui.viewer.selection.head = 10_000;
    ui.frame(vec![]);
    assert_eq!(ui.viewer.selection.range().end, text.len());
    let next = reply("別の応答".as_bytes(), "text/plain");
    ui.viewer.on_reply(&next);
    ui.reply = next;
    ui.frame(vec![]);
    assert!(ui.viewer.selection.range().is_empty());
}
