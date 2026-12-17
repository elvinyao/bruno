//! QA for parity batch B2: the Docs preview Markdown reader. Ignored tests
//! assert CommonMark/GFM behaviour where the reader differs.
use super::*;

fn links(blocks: &[Block]) -> Vec<String> {
    fn spans(out: &mut Vec<String>, spans: &[Span]) {
        out.extend(spans.iter().filter_map(|s| s.link.clone()));
    }
    fn walk(out: &mut Vec<String>, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Heading(_, s) | Block::Paragraph(s) => spans(out, s),
                Block::List { items, .. } => {
                    for item in items {
                        walk(out, &item.blocks);
                    }
                }
                Block::Quote(inner) => walk(out, inner),
                Block::Table { header, rows, .. } => {
                    for cell in header.iter().chain(rows.iter().flatten()) {
                        spans(out, cell);
                    }
                }
                Block::Code(_) | Block::Rule => {}
            }
        }
    }
    let mut out = vec![];
    walk(&mut out, blocks);
    out
}

fn text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn script_and_local_links_are_never_openable() {
    let doc = "[a](javascript:alert(1)) [b](JavaScript:alert(1)) [c]( javascript:x ) \
               [d](data:text/html,<script>) [e](vbscript:msgbox) [f](file:///etc/passwd) \
               <javascript:alert(1)> [g](\tjavascript:x) [h](//evil.example) ![i](javascript:x)";
    let blocks = parse(doc);
    for url in links(&blocks) {
        assert!(!web_url(&url), "{url:?} would open");
    }
    // The bare text javascript:... is not turned into a link.
    let blocks = parse("see javascript:alert(1) now");
    assert!(links(&blocks).is_empty());
    for url in [
        "javascript:alert(1)",
        " https://x.io",
        "data:,x",
        "file:///x",
        "ftp://x",
        "httpx://x",
        "http:x",
        "",
    ] {
        assert!(!web_url(url), "{url:?}");
    }
    for url in [
        "https://x.io",
        "HTTP://X.IO",
        "mailto:a@b.c",
        "https://x.io/a?b=c#d",
    ] {
        assert!(web_url(url), "{url:?}");
    }
}

#[test]
fn fences_keep_markdown_syntax_literally() {
    let blocks = parse(
        "````md\n```\n# not heading\n* not list\n**not bold**\n````\n~~~\n| a | b |\n|---|---|\n~~~\n  ```\n  indented fence\n   two\n  ```",
    );
    assert_eq!(
        blocks,
        vec![
            Block::Code("```\n# not heading\n* not list\n**not bold**".into()),
            Block::Code("| a | b |\n|---|---|".into()),
            Block::Code("indented fence\n two".into()),
        ]
    );
    // An unclosed fence runs to the end of the document.
    assert_eq!(parse("```\na\n# b"), vec![Block::Code("a\n# b".into())]);
    // A shorter closing fence does not close a longer one.
    assert_eq!(
        parse("````\n```\nx\n````"),
        vec![Block::Code("```\nx".into())]
    );
}

#[test]
fn inline_code_shields_emphasis_and_links() {
    let spans = inline("`*a* [b](https://x.io) # c`");
    assert_eq!(spans.len(), 1);
    assert!(spans[0].code && spans[0].link.is_none());
    assert_eq!(spans[0].text, "*a* [b](https://x.io) # c");
    let spans = inline("``a ` b``");
    assert_eq!(text(&spans), "a ` b");
}

#[test]
fn nested_and_mixed_lists() {
    let blocks = parse("- a\n  - b\n    - c\n      1. d\n      2. e\n- f");
    let Block::List { start: None, items } = &blocks[0] else {
        panic!("{blocks:?}")
    };
    assert_eq!(items.len(), 2);
    let Block::List { items: level2, .. } = &items[0].blocks[1] else {
        panic!("{items:?}")
    };
    let Block::List { items: level3, .. } = &level2[0].blocks[1] else {
        panic!("{level2:?}")
    };
    assert!(matches!(
        &level3[0].blocks[1],
        Block::List { start: Some(1), items } if items.len() == 2
    ));
    // `1)` delimiters, task items with uppercase X and a loose list.
    let blocks = parse("1) one\n2) two\n\n- [X] done\n\n- [ ] todo");
    assert!(matches!(&blocks[0], Block::List { start: Some(1), items } if items.len() == 2));
    let Block::List { items, .. } = &blocks[1] else {
        panic!("{blocks:?}")
    };
    assert_eq!(
        items.iter().map(|i| i.task).collect::<Vec<_>>(),
        [Some(true), Some(false)]
    );
}

#[test]
fn rules_versus_list_items_and_emphasis_at_line_start() {
    assert_eq!(parse("* * *"), vec![Block::Rule]);
    assert_eq!(parse("___"), vec![Block::Rule]);
    assert!(matches!(&parse("**bold** start")[0], Block::Paragraph(_)));
    assert!(matches!(&parse("-1 degrees")[0], Block::Paragraph(_)));
    assert!(matches!(&parse("#hashtag")[0], Block::Paragraph(_)));
}

#[test]
fn tables_with_alignment_escapes_and_short_rows() {
    let blocks =
        parse("| L | C | R |\n|:--|:-:|--:|\n| 1 | `a|b` |\n| \\| | **x** | [y](https://y.io) |");
    let Block::Table {
        align,
        header,
        rows,
    } = &blocks[0]
    else {
        panic!("{blocks:?}")
    };
    assert_eq!(
        align,
        &[ColumnAlign::Left, ColumnAlign::Center, ColumnAlign::Right]
    );
    assert_eq!(header.len(), 3);
    assert_eq!(rows.len(), 2);
    assert_eq!(text(&rows[1][0]), "|");
    assert!(rows[1][1][0].bold);
    assert_eq!(rows[1][2][0].link.as_deref(), Some("https://y.io"));
}

#[test]

fn table_delimiter_must_match_header_cells() {
    assert_eq!(
        parse("a | b\n---"),
        vec![Block::Heading(
            2,
            vec![Span {
                text: "a | b".into(),
                ..Span::default()
            }]
        )]
    );
}

#[test]

fn link_destinations_with_balanced_parentheses() {
    let spans = inline("[w](https://en.wikipedia.org/wiki/Rust_(language))");
    assert_eq!(
        spans[0].link.as_deref(),
        Some("https://en.wikipedia.org/wiki/Rust_(language)")
    );
    assert_eq!(text(&spans), "w");
}

#[test]
fn never_panics_on_odd_input() {
    let samples = [
        "",
        "\n\n\n",
        "#",
        "######",
        "- ",
        "-",
        "1.",
        "1)",
        ">",
        "> > >",
        "|",
        "||\n|-|",
        "```",
        "~~~~",
        "[",
        "[]",
        "[](",
        "[a](",
        "![",
        "<",
        "<>",
        "`",
        "``",
        "***",
        "**",
        "*a",
        "_",
        "~~",
        "\\",
        "\t- a\n\t\t- b",
        "é*ü*",
        "日本**語**",
        "😀 [😀](https://😀.io)",
        "a\r\nb\rc",
        "    \n    ",
        "-\n  -\n    -",
        "1. a\n   ```\n   code\n   ```",
        "> ```\n> x",
        "| a |\n|:-:|\n|",
        "  #  ",
        "[a]: https://x.io",
        "<https://x.io",
        "\u{0}\u{1b}[31m",
    ];
    for sample in samples {
        let _ = parse(sample);
        let _ = inline(sample);
    }
    // Deep nesting stays bounded.
    let deep = (0..64)
        .map(|i| format!("{}- x", "  ".repeat(i)))
        .collect::<Vec<_>>()
        .join("\n");
    let _ = parse(&deep);
    let quotes = ">".repeat(200);
    let _ = parse(&quotes);
}
