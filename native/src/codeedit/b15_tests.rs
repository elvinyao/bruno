//! B15: regex search in the find bar.

use super::marks::{find_regex_matches, search, search_regex};
use super::*;

#[test]
fn regex_search_finds_patterns_per_line() {
    let text = "id: 1\nname: x\nid: 22";
    assert_eq!(find_regex_matches(text, r"\d+", true, 99), [4..5, 18..20]);
    // `^` and `$` work per line, like CodeMirror's line-by-line search.
    assert_eq!(find_regex_matches(text, "^id", true, 99), [0..2, 14..16]);
    assert_eq!(find_regex_matches(text, "x$", true, 99), vec![12..13]);
    // Case folding unless case sensitive.
    assert_eq!(find_regex_matches("ID id", "id", false, 99).len(), 2);
    assert_eq!(find_regex_matches("ID id", "id", true, 99), vec![3..5]);
    // An empty match grows by one character, as CodeMirror's search
    // cursor does; at the last line's end the search stops. The limit holds.
    assert_eq!(
        find_regex_matches("abc", "x*", true, 99),
        [0..1, 1..2, 2..3]
    );
    assert!(find_regex_matches("ab\ncd", "$", true, 99).is_empty());
    assert_eq!(find_regex_matches("a\n\nb", "^", true, 99), [0..1, 3..4]);
    assert_eq!(find_regex_matches("aaaa", "a", true, 3).len(), 3);
}

#[test]
fn only_patterns_that_may_span_lines_search_the_whole_text() {
    // CodeMirror's maybeMultiline: `\s`, `\n`, `\W`, `\D`, `[^` run on
    // the whole text, anything else line by line.
    let text = "ab\r\ncd";
    assert_eq!(find_regex_matches(text, "b$", true, 99), vec![1..2]);
    assert_eq!(find_regex_matches(text, "b\\W+c", true, 99), vec![1..5]);
    assert_eq!(find_regex_matches(text, "b[^x]+c", true, 99), vec![1..5]);
    // Line by line, `[\x00-\x7f]` never sees the line break.
    assert!(find_regex_matches(text, "b[\\x00-\\x7f]+c", true, 99).is_empty());
    // JS `\s` is not U+0085 but is U+FEFF.
    assert!(find_regex_matches("a\u{85}b", "a\\sb", true, 99).is_empty());
    assert_eq!(find_regex_matches("a\u{feff}b", "a\\sb", true, 99).len(), 1);
    // ASCII word boundaries, also inside a class.
    assert_eq!(
        find_regex_matches("日本x x", "\\bx\\b", true, 99),
        [6..7, 8..9]
    );
    assert_eq!(
        find_regex_matches("ab_9-日", "[\\w-]+", true, 99),
        vec![0..5]
    );
    assert!(search_regex("\\B", true).is_ok());
}

#[test]
fn the_bar_flags_an_invalid_regex() {
    let mut find = Find {
        open: true,
        regex: true,
        query: "(".into(),
        ..Default::default()
    };
    find.refresh("a(b");
    assert!(find.invalid && find.matches.is_empty());
    // Lookaround is JS-only (D17): flagged, not silently empty.
    find.query = "a(?=b)".into();
    find.refresh("ab");
    assert!(find.invalid);
    find.query = "a".into();
    find.refresh("ab");
    assert!(!find.invalid);
    // A long but valid pattern is no error with the default size limit.
    find.query = "[0-9a-f]{256}".into();
    find.refresh("ab");
    assert!(!find.invalid);
    find.regex = false;
    find.query = "(".into();
    find.refresh("a(b");
    assert!(!find.invalid);
    assert_eq!(find.matches.len(), 1);
}

#[test]
fn invalid_regex_finds_nothing() {
    assert!(find_regex_matches("a(b", "(", true, 99).is_empty());
    // A backreference is JS-only: this engine finds nothing either way.
    assert!(find_regex_matches("aa", r"(a)\1", true, 99).is_empty());
    assert!(find_regex_matches("abc", "", true, 99).is_empty());
}

#[test]
fn regex_matches_stay_on_char_boundaries() {
    let text = "café 日本 café";
    for range in find_regex_matches(text, "é|本", false, 99) {
        assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
    }
    assert_eq!(find_regex_matches(text, "caf.", true, 99), [0..5, 13..18]);
    // Unicode case folding works in regex mode.
    assert_eq!(find_regex_matches("ÉTÉ", "été", false, 99).len(), 1);
}

#[test]
fn regex_mode_ignores_whole_word_like_bruno() {
    // Bruno builds the RegExp from the text alone when regex is on.
    assert_eq!(search("foobar foo", "foo", true, true, true, 99).len(), 2);
    assert_eq!(
        search("foobar foo", "foo", false, true, true, 99),
        vec![7..10]
    );
    // A pattern is literal when regex is off.
    assert_eq!(search("a.c abc", "a.c", false, true, false, 99), vec![0..3]);
    assert_eq!(search("a.c abc", "a.c", true, true, false, 99).len(), 2);
}

#[test]
fn the_bar_searches_and_replaces_by_regex_with_literal_text() {
    let mut find = Find {
        open: true,
        regex: true,
        query: r"\d+".into(),
        replace: "$0".into(),
        ..Default::default()
    };
    let mut text = "a1 b22 c333".to_owned();
    find.refresh(&text);
    assert_eq!(find.matches.len(), 3);
    // Turning regex off searches for the literal `\d+`.
    find.regex = false;
    find.refresh(&text);
    assert!(find.matches.is_empty());
    find.regex = true;
    find.refresh(&text);
    assert_eq!(find.matches.len(), 3);
    // Replacement is literal, as in Bruno (no `$0` expansion).
    assert!(find.replace_one(&mut text));
    assert_eq!(text, "a$0 b22 c333");
    assert!(find.replace_all(&mut text));
    assert_eq!(text, "a$$0 b$0 c$0");
}

#[test]
fn a_huge_pattern_is_refused_not_built() {
    let pattern = "a{1000}{1000}";
    assert!(find_regex_matches("aaa", pattern, true, 9).is_empty());
}
