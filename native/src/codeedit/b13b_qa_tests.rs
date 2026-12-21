//! QA B13b: bracket helpers of the code editor (CodeMirror 5's
//! autoCloseBrackets / matchBrackets, codemirror-graphql's paste
//! normalisation) on text with multi-byte characters.
use super::service::{auto_close, delete_pair, matching, normalize_paste};

#[test]
fn helpers_are_safe_at_every_position() {
    let texts = [
        "{ 名前(id: \"東京\") { a } }",
        "\"😀\"(é)[ü]{",
        "# コメント (\n{ x }",
        "",
        "\\\"",
    ];
    for text in texts {
        for at in 0..=text.len() + 2 {
            for typed in ['(', ')', '"', '\'', '[', ']', '{', '}', 'a', '東'] {
                for end in [at, at + 1, at + 3] {
                    let mut t = text.to_owned();
                    let result =
                        std::panic::catch_unwind(move || auto_close(&mut t, at..end, typed));
                    assert!(result.is_ok(), "auto_close {text:?} {at}..{end} {typed:?}");
                }
            }
            let mut t = text.to_owned();
            assert!(std::panic::catch_unwind(move || delete_pair(&mut t, at)).is_ok());
            assert!(std::panic::catch_unwind(|| matching(text, at)).is_ok());
        }
    }
}

#[test]
fn closing_pairs_next_to_multibyte_text() {
    let mut text = String::from("{ 東京 }");
    let at = "{ 東京".len();
    // A word character (any script) right after: no closing bracket.
    let mut before = String::from("東");
    assert_eq!(auto_close(&mut before, 0..0, '('), None);
    // After CJK, at a space: the pair goes in, caret between.
    let caret = auto_close(&mut text, at..at, '(').unwrap();
    assert_eq!(text, "{ 東京() }");
    assert_eq!(caret, at + 1..at + 1);
    // Wrapping a CJK selection.
    let mut text = String::from("名前");
    let len = text.len();
    let caret = auto_close(&mut text, 0..len, '"').unwrap();
    assert_eq!(text, "\"名前\"");
    assert_eq!(&text[caret], "名前");
    // Backspace in the empty pair removes both.
    let mut text = String::from("é()");
    assert_eq!(delete_pair(&mut text, "é(".len()), Some("é".len()));
    assert_eq!(text, "é");
    // Matching skips brackets in strings and comments.
    let text = "{ a(b: \"(東}\") # )}\n}";
    assert_eq!(matching(text, 0), Some(text.len() - 1));
    assert_eq!(matching(text, text.len() - 1), Some(0));
    let open = text.find('(').unwrap();
    assert_eq!(matching(text, open), Some(text.find(") #").unwrap()));
}

#[test]
fn pasted_special_spaces_become_spaces() {
    assert_eq!(
        normalize_paste("a\u{a0}b\u{2003}c\u{2028}d\u{202f}e\u{3000}"),
        "a b c d e\u{3000}"
    );
}

/// CodeMirror 5 closes a bracket only before whitespace, the end of the
/// line or one of `)]}'":;>`; the port also closes it before `,` `.` `$`.
#[test]
fn brackets_close_only_before_close_before_chars() {
    for next in [",", ".", "$", "-"] {
        let mut text = format!("x{next}");
        assert_eq!(auto_close(&mut text, 1..1, '('), None, "before {next}");
    }
}
