//! B23 QA: the Markdown toolbar's edits (`mdtoolbar::apply`) and global
//! search (`globalsearch::search`) without the window.
use crate::globalsearch::{normalize, search, Kind, Matched, Source};
use crate::mdtoolbar::{apply, heading_at, in_table, link_fields, Op, TableOp};
use crate::workspace::Tree;
use std::{fs, path::PathBuf};

/// `marked` (see [`unmark`]) edited by `op`, with the new selection
/// marked the same way.
fn edit(marked: &str, op: Op) -> String {
    let (text, sel) = unmark(marked);
    let mut text = text;
    let out = apply(&mut text, sel, &op);
    mark(&text, out)
}

/// `{` and `}` mark a selection, `|` a cursor (none: the end).
fn unmark(marked: &str) -> (String, std::ops::Range<usize>) {
    let mut text = String::new();
    let (mut start, mut end) = (None, None);
    for c in marked.chars() {
        let at = text.chars().count();
        match c {
            '|' => {
                start = Some(at);
                end = Some(at);
            }
            '{' => start = Some(at),
            '}' => end = Some(at),
            _ => text.push(c),
        }
    }
    let n = text.chars().count();
    let s = start.unwrap_or(n);
    (text, s..end.unwrap_or(s))
}

fn mark(text: &str, sel: std::ops::Range<usize>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if i == sel.start {
            out.push(if sel.is_empty() { '|' } else { '{' });
        }
        if i == sel.end && !sel.is_empty() {
            out.push('}');
        }
        out.push(*c);
    }
    if sel.start == chars.len() {
        out.push(if sel.is_empty() { '|' } else { '{' });
    }
    if sel.end == chars.len() && !sel.is_empty() {
        out.push('}');
    }
    out
}

#[test]
fn inline_marks_on_an_empty_selection_and_back() {
    assert_eq!(edit("a |b", Op::Bold), "a **|**b");
    assert_eq!(edit("a **|**b", Op::Bold), "a |b");
    assert_eq!(edit("|", Op::Italic), "*|*");
    assert_eq!(edit("|", Op::Strike), "~~|~~");
    assert_eq!(edit("x |", Op::Code), "x `|`");
    assert_eq!(edit("x `|`", Op::Code), "x |");
    assert_eq!(edit("{word}", Op::Bold), "**{word}**");
    assert_eq!(edit("**{word}**", Op::Bold), "{word}");
    assert_eq!(edit("{**word**}", Op::Bold), "{word}");
    // Characters beyond ASCII: selections are character indices.
    assert_eq!(edit("日本{語}", Op::Strike), "日本~~{語}~~");
}

/// Italic on bold text: Tiptap adds the italic mark (`***word***`); the
/// toolbar takes one `*` off each side and the text turns italic only.
#[test]
fn italic_on_bold_text_adds_italic() {
    assert_eq!(edit("**{word}**", Op::Italic), "***{word}***");
}

/// A selection with a trailing space: Markdown does not close `**` after
/// whitespace, so `**word **` renders with its asterisks. Tiptap's
/// serializer keeps the space outside the marks.
#[test]
fn bold_keeps_surrounding_spaces_outside_the_marks() {
    assert_eq!(edit("{word }next", Op::Bold), "**{word}** next");
}

/// Bold over two paragraphs: `**a\n\nb**` renders literally; Tiptap
/// marks each paragraph (`**a**\n\n**b**`).
#[test]
fn bold_over_paragraphs_marks_each() {
    let (mut text, sel) = ("a\n\nb".to_owned(), 0..4);
    apply(&mut text, sel, &Op::Bold);
    assert_eq!(text, "**a**\n\n**b**");
}

/// `op` over the whole text.
fn all(t: &mut String, op: Op) {
    let n = t.chars().count();
    apply(t, 0..n, &op);
}

#[test]
fn line_ops_on_multi_line_selections() {
    let mut t = "one\ntwo\nthree".to_owned();
    apply(&mut t, 0..9, &Op::Bullet);
    assert_eq!(t, "- one\n- two\n- three");
    all(&mut t, Op::Bullet);
    assert_eq!(t, "one\ntwo\nthree");
    all(&mut t, Op::Numbered);
    assert_eq!(t, "1. one\n2. two\n3. three");
    // Another list kind replaces the markers.
    all(&mut t, Op::Task);
    assert_eq!(t, "- [ ] one\n- [ ] two\n- [ ] three");
    let mut q = "one\ntwo".to_owned();
    all(&mut q, Op::Quote);
    assert_eq!(q, "> one\n> two");
    all(&mut q, Op::Quote);
    assert_eq!(q, "one\ntwo");
    // A selection ending at the start of a line leaves that line out.
    let mut t = "a\nb\nc".to_owned();
    apply(&mut t, 0..4, &Op::Bullet);
    assert_eq!(t, "- a\n- b\nc");
    // Blank lines inside the selection stay blank.
    let mut t = "a\n\nb".to_owned();
    apply(&mut t, 0..4, &Op::Numbered);
    assert_eq!(t, "1. a\n\n2. b");
    // Headings, and back to Normal.
    let mut t = "title\nbody".to_owned();
    apply(&mut t, 0..0, &Op::Heading(3));
    assert_eq!(t, "### title\nbody");
    assert_eq!(heading_at(&t, 2), 3);
    assert_eq!(heading_at(&t, 12), 0);
    apply(&mut t, 0..0, &Op::Heading(1));
    assert_eq!(t, "# title\nbody");
    apply(&mut t, 0..0, &Op::Heading(0));
    assert_eq!(t, "title\nbody");
}

/// Quote over a list: Tiptap wraps the list in a blockquote
/// (`> - [ ] one`); the toolbar strips the list markers as it does when
/// switching list kinds, so the task boxes and bullets are lost.
#[test]
fn quote_keeps_list_markers() {
    let mut t = "- [ ] one\n- two\n1. three".to_owned();
    all(&mut t, Op::Quote);
    assert_eq!(t, "> - [ ] one\n> - two\n> 1. three");
}

/// Heading over a selection with a blank line: the blank line becomes an
/// empty `# ` heading (Tiptap turns only the selected paragraphs).
#[test]
fn heading_leaves_blank_lines_alone() {
    let mut t = "a\n\nb".to_owned();
    apply(&mut t, 0..4, &Op::Heading(1));
    assert_eq!(t, "# a\n\n# b");
}

#[test]
fn code_block_wraps_the_selected_lines() {
    let mut t = "let a = 1;".to_owned();
    let sel = apply(&mut t, 0..0, &Op::CodeBlock);
    assert_eq!(t, "```\nlet a = 1;\n```");
    assert_eq!(sel, 4..14);
    let mut t = "intro\na\nb\nend".to_owned();
    apply(&mut t, 6..9, &Op::CodeBlock);
    assert_eq!(t, "intro\n```\na\nb\n```\nend");
}

/// Inside a code block Bruno disables Code block, Inline code, Link,
/// Table and Quote (editorToolbarConfig `canRun`), and Bold, Italic and
/// Strikethrough do nothing (a code block takes no marks). Here every
/// button stays enabled and edits the code: Code block on the middle line
/// of a longer block nests new fences around that line, Bold writes `**`
/// into it, Table inserts a table into it.
#[test]
fn buttons_leave_a_code_block_alone() {
    let block = "```\none\ntwo = 1;\nthree\n```";
    let mut wrong = vec![];
    for op in [Op::CodeBlock, Op::Bold, Op::Code, Op::Quote, Op::Table] {
        let mut t = block.to_owned();
        // In "two".
        apply(&mut t, 9..12, &op);
        if t != block {
            wrong.push(format!("{op:?}: {t:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Bruno disables Table while the cursor is in a table; here it inserts a
/// new table after the current row, splitting the table in two.
#[test]
fn table_inside_a_table_does_nothing() {
    let table = "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |";
    let mut t = table.to_owned();
    let at = t.find('1').unwrap();
    apply(&mut t, at..at, &Op::Table);
    assert_eq!(t, table);
}

#[test]
fn table_insert_and_options() {
    let mut t = String::new();
    let sel = apply(&mut t, 0..0, &Op::Table);
    assert_eq!(
        t,
        "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n"
    );
    assert_eq!(sel, 2..2);
    assert!(in_table(&t, 2));
    // After a paragraph a blank line comes first; text after stays.
    let mut t = "intro\nafter".to_owned();
    apply(&mut t, 2..2, &Op::Table);
    assert!(t.starts_with("intro\n\n|  |"), "{t:?}");
    assert!(t.ends_with("|\n\nafter"), "{t:?}");
    // Table options: rows and columns.
    let mut t = "| a | b |\n| --- | --- |\n| 1 | 2 |".to_owned();
    // Cursor in "1".
    let at = t.find('1').unwrap();
    apply(&mut t, at + 1..at + 1, &Op::Table2(TableOp::AddRowBelow));
    assert_eq!(t, "| a | b |\n| --- | --- |\n| 1 | 2 |\n| | |");
    apply(&mut t, 2..2, &Op::Table2(TableOp::AddColumnRight));
    assert_eq!(t, "| a | | b |\n| --- | --- | --- |\n| 1 | | 2 |\n| | | |");
    apply(&mut t, 2..2, &Op::Table2(TableOp::DeleteColumn));
    assert_eq!(t, "| | b |\n| --- | --- |\n| | 2 |\n| | |");
    let at = t.rfind("| | |").unwrap();
    apply(&mut t, at + 1..at + 1, &Op::Table2(TableOp::DeleteRow));
    assert_eq!(t, "| | b |\n| --- | --- |\n| | 2 |");
    apply(&mut t, 0..0, &Op::Table2(TableOp::DeleteTable));
    assert_eq!(t, "");
    // Not in a table: nothing happens.
    let mut t = "plain".to_owned();
    apply(&mut t, 1..1, &Op::Table2(TableOp::AddRowBelow));
    assert_eq!(t, "plain");
    assert!(!in_table("| not a table", 1));
}

#[test]
fn link_popover_fields_and_insert() {
    assert_eq!(
        link_fields("see docs", 4..8),
        ("docs".into(), String::new(), false)
    );
    assert_eq!(
        link_fields("see [docs](https://d.test) now", 6..6),
        ("docs".into(), "https://d.test".into(), true)
    );
    let mut t = "see [docs](https://d.test) now".to_owned();
    apply(
        &mut t,
        6..6,
        &Op::Link {
            text: "Docs".into(),
            url: "https://e.test".into(),
        },
    );
    assert_eq!(t, "see [Docs](https://e.test) now");
    // An empty Text shows the URL.
    let mut t = "x ".to_owned();
    apply(
        &mut t,
        2..2,
        &Op::Link {
            text: String::new(),
            url: "https://u.test".into(),
        },
    );
    assert_eq!(t, "x [https://u.test](https://u.test)");
    // Characters beyond ASCII before the link.
    assert_eq!(
        link_fields("日本 [語](u)", 4..4),
        ("語".into(), "u".into(), true)
    );
}

/// A line with a bracket before the link, as a task item has: the link
/// the cursor is in is taken to start at the first `[` of the line, so
/// the popover shows " ] call [Bob" as its Text and Insert replaces the
/// task marker and the words before the link.
#[test]
fn link_in_a_task_item_edits_only_that_link() {
    let line = "- [ ] call [Bob](tel:1)";
    let at = line.find("Bob").unwrap() + 1;
    assert_eq!(
        link_fields(line, at..at),
        ("Bob".into(), "tel:1".into(), true)
    );
    let mut t = line.to_owned();
    apply(
        &mut t,
        at..at,
        &Op::Link {
            text: "Bob".into(),
            url: "tel:2".into(),
        },
    );
    assert_eq!(t, "- [ ] call [Bob](tel:2)");
}

/// A shop with folders and requests, as Bruno's search sees it.
fn shop() -> (tempfile::TempDir, PathBuf, Tree) {
    let dir = tempfile::tempdir().unwrap();
    let root = bruno_files::paths::canonical(dir.path()).unwrap();
    fs::write(root.join("bruno.json"), r#"{"name":"Shop","version":"1"}"#).unwrap();
    let req = |path: &str, name: &str, block: &str, url: &str, seq: u32| {
        let p = root.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            p,
            format!("meta {{\n  name: {name}\n  seq: {seq}\n}}\n\n{block} {{\n  url: {url}\n}}\n"),
        )
        .unwrap();
    };
    fs::create_dir_all(root.join("users/admin")).unwrap();
    fs::write(root.join("users/folder.bru"), "meta {\n  name: Users\n}\n").unwrap();
    fs::write(
        root.join("users/admin/folder.bru"),
        "meta {\n  name: Admin\n}\n",
    )
    .unwrap();
    req(
        "users/admin/purge.bru",
        "Purge cache",
        "delete",
        "https://api.test/cache",
        1,
    );
    req(
        "users/list.bru",
        "ユーザー一覧",
        "get",
        "https://api.test/users?a.b=(1)",
        1,
    );
    req("zeta.bru", "zeta users", "post", "https://api.test/z", 2);
    req(
        "alpha.bru",
        "Alpha",
        "put",
        "https://api.test/users/alpha",
        3,
    );
    req("b.bru", "[draft] beta", "patch", "https://api.test/b", 4);
    let tree = Tree::scan(&root).unwrap();
    (dir, root, tree)
}

#[test]
fn ranking_follows_sort_results() {
    let (_d, root, tree) = shop();
    let sources = [Source {
        name: "Shop",
        root: &root,
        tree: &tree,
    }];
    let hits = search("users", &sources);
    let got: Vec<_> = hits.iter().map(|h| (h.name.as_str(), h.matched)).collect();
    // Folder name, then request names (alphabetical), then URLs.
    assert_eq!(
        got,
        [
            ("Users", Matched::Folder),
            ("zeta users", Matched::Request),
            ("Alpha", Matched::Url),
            ("ユーザー一覧", Matched::Url),
        ]
    );
    // A path match needs a "/" in the query: the request under Admin.
    let hits = search("users/admin/purge", &sources);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "Purge cache");
    assert_eq!(hits[0].matched, Matched::Path);
    assert_eq!(hits[0].method, "DELETE");
    assert_eq!(hits[0].detail, "https://api.test/cache");
    // Every word must match; order does not matter.
    assert_eq!(search("cache purge", &sources).len(), 1);
    assert!(search("purge nothing", &sources).is_empty());
}

#[test]
fn cjk_regex_characters_and_short_queries() {
    let (_d, root, tree) = shop();
    let sources = [Source {
        name: "Shop",
        root: &root,
        tree: &tree,
    }];
    let hits = search("ユーザー", &sources);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].kind, Kind::Request);
    assert_eq!(hits[0].method, "GET");
    // One character that is not a Latin letter or digit is no query
    // (Bruno's isValidQuery), a CJK one included.
    assert!(search("ユ", &sources).is_empty());
    assert!(search(".", &sources).is_empty());
    assert!(!search("a", &sources).is_empty());
    // Regex characters match as text.
    assert_eq!(search("a.b=(1)", &sources).len(), 1);
    assert_eq!(search("[draft]", &sources)[0].name, "[draft] beta");
    assert!(search(".*", &sources).is_empty());
    // Slashes: runs become one, a lone one is no query.
    assert_eq!(normalize("users//admin"), "users/admin");
    assert!(search(" / ", &sources).is_empty());
    // Case does not matter.
    assert_eq!(search("PURGE", &sources).len(), 1);
}

#[test]
fn two_collections_list_both_matches() {
    let (_d, root, tree) = shop();
    let (_e, root2, tree2) = shop();
    let sources = [
        Source {
            name: "Shop",
            root: &root,
            tree: &tree,
        },
        Source {
            name: "Shop copy",
            root: &root2,
            tree: &tree2,
        },
    ];
    let hits = search("purge", &sources);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].collection, Some(0));
    assert_eq!(hits[1].collection, Some(1));
    // Collection names: both match "shop"; "copy" only the second.
    let hits = search("shop copy", &sources);
    assert_eq!(hits[0].kind, Kind::Collection);
    assert_eq!(hits[0].name, "Shop copy");
}

/// Bruno's search reads `item.request.type === 'grpc'`, which no request
/// item has, so a gRPC result's badge is its method path in upper case,
/// not its method type.
#[test]
fn grpc_badge_is_the_method_path_as_in_bruno() {
    let dir = tempfile::tempdir().unwrap();
    let root = bruno_files::paths::canonical(dir.path()).unwrap();
    fs::write(root.join("bruno.json"), r#"{"name":"G","version":"1"}"#).unwrap();
    fs::write(
        root.join("hello.bru"),
        "meta {\n  name: Hello\n  type: grpc\n  seq: 1\n}\n\ngrpc {\n  url: localhost:50051\n  method: /hello.Greeter/SayHello\n  methodType: server_streaming\n}\n",
    )
    .unwrap();
    let tree = Tree::scan(&root).unwrap();
    let sources = [Source {
        name: "G",
        root: &root,
        tree: &tree,
    }];
    assert_eq!(
        search("hello", &sources)[0].method,
        "/HELLO.GREETER/SAYHELLO"
    );
}

/// Through the toolbar's own frame: the buttons in Bruno's order, Undo
/// and Redo disabled until there is something to undo or redo, Bold then
/// Undo then Redo, and Table options only usable in a table.
#[test]
fn toolbar_order_undo_and_redo_in_the_frame() {
    use eframe::egui::{self, vec2, Event, Id, Modifiers, PointerButton, Pos2, Rect};
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut text = String::from("hello");
    let id = std::cell::Cell::new(Id::NULL);
    let run = |text: &mut String, events: Vec<Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400., 600.))),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.push_id("md-qa", |ui| {
                    id.set(ui.id().with("code"));
                    crate::editor::markdown(ui, text, "");
                });
            });
        });
        painted_texts(&output)
    };
    // Move there first: a press counts on what the pointer was over.
    let click = |at: Pos2| {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        [
            vec![Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
        ]
    };
    let painted = run(&mut text, vec![]);
    let x_of = |label: &str| {
        painted
            .iter()
            .find(|(t, _)| t == label)
            .map(|(_, r)| r.center().x)
            .unwrap_or_else(|| panic!("{label} painted"))
    };
    let labels: Vec<&str> = crate::mdtoolbar::BUTTONS.iter().map(|(_, l)| *l).collect();
    let xs: Vec<f32> = labels.iter().map(|l| x_of(l)).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "{labels:?} {xs:?}");
    let tooltips: Vec<&str> = crate::mdtoolbar::BUTTONS.iter().map(|(t, _)| *t).collect();
    assert_eq!(
        tooltips,
        [
            "Bold",
            "Italic",
            "Strikethrough",
            "Link",
            "Bullet list",
            "Numbered list",
            "Task list",
            "Table",
            "Inline code",
            "Code block",
            "Quote",
            "Undo",
            "Redo"
        ]
    );
    let at = |painted: &[(String, Rect)], label: &str| {
        painted
            .iter()
            .find(|(t, _)| t == label)
            .map(|(_, r)| r.center())
            .unwrap()
    };
    let (undo, redo, bold) = (
        at(&painted, "\u{21a9}"),
        at(&painted, "\u{21aa}"),
        at(&painted, "B"),
    );
    // Nothing to undo yet: Undo does nothing.
    for events in click(undo) {
        run(&mut text, events);
    }
    assert_eq!(text, "hello");
    let mut state = egui::text_edit::TextEditState::load(&ctx, id.get()).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(5),
        )));
    state.store(&ctx, id.get());
    for events in click(bold) {
        run(&mut text, events);
    }
    assert_eq!(text, "**hello**");
    for events in click(undo) {
        run(&mut text, events);
    }
    assert_eq!(text, "hello");
    for events in click(redo) {
        run(&mut text, events);
    }
    assert_eq!(text, "**hello**");
    // Redo again: nothing more.
    for events in click(redo) {
        run(&mut text, events);
    }
    assert_eq!(text, "**hello**");
}

/// Painted texts with where they were painted.
fn painted_texts(output: &eframe::egui::FullOutput) -> Vec<(String, eframe::egui::Rect)> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            eframe::egui::epaint::Shape::Text(t) => Some((
                t.galley.job.text.clone(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}
