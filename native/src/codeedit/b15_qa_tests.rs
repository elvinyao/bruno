//! QA B15: regex search in the find bar against Bruno's CodeMirrorSearch
//! (`findSearchMatches`: `new RegExp(text, caseSensitive ? 'g' : 'gi')`
//! through CodeMirror 5's search cursor; replacement text is literal).

use super::marks::{find_regex_matches, search};
use super::*;

fn texts<'a>(text: &'a str, ranges: &[std::ops::Range<usize>]) -> Vec<&'a str> {
    ranges.iter().map(|r| &text[r.clone()]).collect()
}

#[test]
fn flags_and_alternation() {
    let text = "GET get Get\nPOST";
    assert_eq!(find_regex_matches(text, "get|post", false, 99).len(), 4);
    assert_eq!(
        texts(text, &find_regex_matches(text, "get|post", true, 99)),
        ["get"]
    );
    // Groups, classes and quantifiers.
    assert_eq!(
        texts(
            "a1b22c333",
            &find_regex_matches("a1b22c333", "[a-c](\\d{2,})", true, 99)
        ),
        ["b22", "c333"]
    );
}

#[test]
fn invalid_patterns_find_nothing_and_do_not_panic() {
    for bad in ["(", "[", "a{2,1}", "*", "+a", "\\", "(?<", "[z-a]"] {
        assert!(
            find_regex_matches("a(b[c*", bad, true, 99).is_empty(),
            "{bad}"
        );
        assert!(search("a(b[c*", bad, true, false, true, 99).is_empty());
    }
}

#[test]
fn zero_length_patterns_do_not_loop() {
    let text = "ab\n\ncd日本\n".repeat(2_000);
    let start = std::time::Instant::now();
    for pattern in ["", "^", "$", "\\b", "x*", "(?:)", "^$", "a??", "(|)"] {
        let found = find_regex_matches(&text, pattern, false, usize::MAX);
        assert!(found.iter().all(|r| !r.is_empty()), "{pattern}");
    }
    assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(5)));
    // `a*` keeps its non-empty matches; CodeMirror grows each empty one
    // by a character.
    assert_eq!(
        texts("baab", &find_regex_matches("baab", "a*", true, 99)),
        ["b", "aa", "b"]
    );
}

#[test]
fn multiline_patterns() {
    let text = "first\nsecond\nthird";
    // `^`/`$` per line (CodeMirror adds the `m` flag).
    assert_eq!(
        texts(text, &find_regex_matches(text, "^\\w+$", true, 99)),
        ["first", "second", "third"]
    );
    // A pattern that spans lines (`\n` or `\s`) still matches across them.
    assert_eq!(
        texts(text, &find_regex_matches(text, "t\\nsec", true, 99)),
        ["t\nsec"]
    );
    assert_eq!(
        texts(text, &find_regex_matches(text, "d\\s+t", true, 99)),
        ["d\nt"]
    );
    // `.` does not cross a line.
    assert_eq!(find_regex_matches(text, "t.s", true, 99).len(), 0);
}

#[test]
fn cjk_text_and_patterns() {
    let text = "名前: 山田\n名前: 田中";
    let found = find_regex_matches(text, "名前: (\\S+)", true, 99);
    assert_eq!(texts(text, &found), ["名前: 山田", "名前: 田中"]);
    for r in &found {
        assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
    }
    assert_eq!(
        texts(text, &find_regex_matches(text, "田.", true, 99)),
        ["田中"]
    );
    // A literal CJK class.
    assert_eq!(find_regex_matches(text, "[山田]", true, 99).len(), 3);
}

#[test]
fn replace_all_inserts_dollar_groups_literally() {
    // Bruno's replaceAll pastes replaceText as is: no `$1` expansion.
    let mut find = Find {
        open: true,
        regex: true,
        query: "(\\w+)@(\\w+)".into(),
        replace: "$2 at $1".into(),
        ..Default::default()
    };
    // JS `\w` is ASCII: the CJK pair is no match.
    let mut text = "me@home you@work 日本@東京".to_owned();
    assert!(find.replace_all(&mut text));
    assert_eq!(text, "$2 at $1 $2 at $1 日本@東京");
    // An invalid pattern replaces nothing.
    let mut find = Find {
        open: true,
        regex: true,
        query: "(".into(),
        replace: "x".into(),
        ..Default::default()
    };
    let mut text = "a(b".to_owned();
    assert!(!find.replace_all(&mut text));
    assert_eq!(text, "a(b");
}

#[test]
fn refresh_is_cached_per_frame() {
    // The search runs only when the text or the options change.
    let text = "abc ".repeat(20_000);
    let mut find = Find {
        open: true,
        regex: true,
        query: "b.".into(),
        ..Default::default()
    };
    find.refresh(&text);
    let first = std::sync::Arc::as_ptr(&find.matches);
    let start = std::time::Instant::now();
    for _ in 0..200 {
        find.refresh(&text);
    }
    assert_eq!(std::sync::Arc::as_ptr(&find.matches), first);
    assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(2)));
    // Toggling regex changes the matches.
    find.regex = false;
    find.refresh(&text);
    assert!(find.matches.is_empty());
}

#[test]
fn moderately_large_valid_patterns_still_search() {
    // A JS RegExp has no size cap; common real patterns must not hit ours.
    let text = "id-0123456789abcdef0123456789abcdef";
    assert_eq!(find_regex_matches(text, "[0-9a-f]{32}", true, 9).len(), 1);
    assert_eq!(find_regex_matches(text, "[\\w-]{20,}", true, 9).len(), 1);
}

#[test]
fn word_and_digit_classes_are_ascii_like_js() {
    let text = "日本 abc １２３ 456";
    assert_eq!(
        texts(text, &find_regex_matches(text, "\\w+", true, 99)),
        ["abc", "456"]
    );
    assert_eq!(
        texts(text, &find_regex_matches(text, "\\d+", true, 99)),
        ["456"]
    );
}

#[test]
fn dollar_matches_before_crlf() {
    assert_eq!(find_regex_matches("a\r\nb", "a$", true, 99), vec![0..1]);
}

#[test]
#[ignore = "D17: lookahead/lookbehind/backreferences are valid JS RegExp but the Rust regex crate lacks them, so the search shows Invalid regex (kept)"]
fn js_only_syntax_still_finds_matches() {
    assert_eq!(
        find_regex_matches("foobar foobaz", "foo(?=baz)", true, 99),
        vec![7..10]
    );
    assert_eq!(find_regex_matches("aa ab", "(a)\\1", true, 99), vec![0..2]);
}

#[test]
fn empty_matches_grow_like_codemirror() {
    assert_eq!(find_regex_matches("ab\ncd", "^", true, 99), [0..1, 3..4]);
}
