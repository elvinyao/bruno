//! QA for parity batch B2: sub-tab indicators (HttpRequestPane), the Name
//! sort cycle (useSortCycle / sortRowsByName / useSortableEditableTableRows)
//! and tag checks (TagList). Ignored tests assert Bruno's behaviour where
//! native differs.
use super::*;

fn row(name: &str) -> Field {
    Field {
        name: name.into(),
        ..Field::default()
    }
}

fn rows(names: &[&str]) -> Vec<Field> {
    names.iter().map(|n| row(n)).collect()
}

fn sorted<'a>(names: &[&'a str], mode: SortMode) -> Vec<&'a str> {
    sort_order(&rows(names), mode)
        .into_iter()
        .map(|i| names[i])
        .collect()
}

#[test]
fn sort_cycle_and_labels() {
    let mut mode = SortMode::default();
    let mut seen = vec![];
    for _ in 0..4 {
        seen.push(mode.label());
        mode = mode.next();
    }
    assert_eq!(
        seen,
        ["Default order", "Sorted A-Z", "Sorted Z-A", "Default order"]
    );
}

#[test]
fn numeric_case_insensitive_and_stable_like_locale_compare() {
    assert_eq!(
        sorted(&["v10", "v2", "V1", "v1", "", "a01", "a1"], SortMode::Asc),
        ["", "a01", "a1", "V1", "v1", "v2", "v10"]
    );
    // Desc reverses the comparator; ties keep file order (stable sort).
    assert_eq!(
        sorted(&["b", "B", "a", "A"], SortMode::Desc),
        ["b", "B", "a", "A"]
    );
    // Digit runs longer than u64 still compare by value.
    assert_eq!(
        sorted(
            &["x100000000000000000000000", "x99999999999999999999999"],
            SortMode::Asc
        ),
        ["x99999999999999999999999", "x100000000000000000000000"]
    );
    assert_eq!(sorted(&["b", "a"], SortMode::Default), ["b", "a"]);
}

#[test]
fn punctuation_orders_like_icu_locale_compare() {
    // variableNameRegex allows \w, - and . in variable names.
    assert_eq!(
        sorted(&["a.b", "a-b", "a_b"], SortMode::Asc),
        ["a_b", "a-b", "a.b"]
    );
    assert_eq!(sorted(&["1", "_x"], SortMode::Asc), ["_x", "1"]);
}

#[test]
fn sorted_order_is_kept_while_editing_and_new_rows_follow() {
    let mut list = rows(&["c", "a", "b"]);
    let mut sort = Sort::default();
    sort.cycle(&list);
    assert_eq!(sort.display(&list), [1, 2, 0]);
    // Renaming does not re-sort (useSortableEditableTableRows keeps `order`).
    list[1].name = "z".into();
    assert_eq!(sort.display(&list), [1, 2, 0]);
    list.push(row("0"));
    assert_eq!(sort.display(&list), [1, 2, 0, 3]);
    // Removing the row shown first keeps the rest in place.
    sort.removed(1);
    list.remove(1);
    assert_eq!(sort.display(&list), [1, 0, 2]);
    // Going back to default shows file order and reorder is possible again.
    sort.cycle(&list);
    sort.cycle(&list);
    assert_eq!(sort.mode, SortMode::Default);
    assert_eq!(sort.display(&list), [0, 1, 2]);
}

fn request() -> Request {
    Request {
        body_type: "none".into(),
        auth_type: "none".into(),
        ..Request::default()
    }
}

fn enabled(name: &str, on: bool) -> Field {
    Field {
        enabled: on,
        ..row(name)
    }
}

#[test]
fn indicators_count_only_enabled_rows() {
    let mut req = request();
    req.headers = vec![enabled("a", true), enabled("b", false), enabled("c", true)];
    req.assertions = vec![enabled("x", false)];
    req.vars = vec![enabled("v", false)];
    req.post_vars = vec![enabled("w", true), enabled("u", true)];
    assert_eq!(mark(&req, Section::Headers, false), Mark::Count(2));
    assert_eq!(mark(&req, Section::Assertions, false), Mark::None);
    assert_eq!(mark(&req, Section::Vars, false), Mark::Count(2));
    req.assertions[0].enabled = true;
    assert_eq!(mark(&req, Section::Assertions, false), Mark::Count(1));
}

#[test]
fn indicators_for_script_tests_docs_settings_and_auth() {
    let mut req = request();
    // `script.req || script.res` drives the single Script tab.
    req.pre_script = "x".into();
    assert_eq!(mark(&req, Section::Pre, false), Mark::Dot);
    assert_eq!(mark(&req, Section::Post, false), Mark::Dot);
    // `docs?.length > 0`: whitespace-only docs still show the dot.
    req.docs = "  ".into();
    assert_eq!(mark(&req, Section::Docs, false), Mark::Dot);
    req.tests = "\n".into();
    assert_eq!(mark(&req, Section::Tests, false), Mark::Dot);
    // Settings shows a dot for tags only, not for changed toggles.
    req.settings.follow_redirects = false;
    req.settings.timeout_ms = Some(1);
    assert_eq!(mark(&req, Section::Settings, false), Mark::None);
    req.tags = vec!["t".into()];
    assert_eq!(mark(&req, Section::Settings, false), Mark::Dot);
    for (mode, expected) in [
        ("none", Mark::None),
        ("bearer", Mark::Dot),
        ("awsv4", Mark::Dot),
        ("oauth2", Mark::Dot),
    ] {
        req.auth_type = mode.into();
        assert_eq!(mark(&req, Section::Auth, false), expected, "{mode}");
    }
    req.body_type = "formUrlEncoded".into();
    assert_eq!(mark(&req, Section::Body, false), Mark::Dot);
}

#[test]
fn inherited_auth_follows_get_effective_auth_source() {
    use bruno_files::Scope;
    let scope = |mode: &str| Scope {
        auth_type: mode.into(),
        ..Scope::default()
    };
    // Folders without a mode or with `inherit` are skipped; `none` decides.
    assert!(!inherited_auth(&[scope(""), scope("inherit")]));
    assert!(inherited_auth(&[
        scope("apikey"),
        scope(""),
        scope("inherit")
    ]));
    assert!(!inherited_auth(&[
        scope("apikey"),
        scope("none"),
        scope("inherit")
    ]));
    assert!(inherited_auth(&[scope("none"), scope("digest")]));
}

const BRU_ERROR: &str = "Tags in BRU format must only contain letters, numbers, \"-\", \"_\".";
const YML_ERROR: &str = "Tags must only contain letters, numbers, spaces, \"-\", \"_\"";

#[test]
fn tag_regexes_like_tag_list() {
    // bru: /^[\p{L}\p{N}_-]+$/u, narrowed (PM decision, B2 rework) to what
    // bru-lang's `listitem` can read back: \p{N} beyond ASCII digits (½, ²,
    // ٣) would write a .bru file Bruno cannot open.
    for ok in ["a", "A-1_b", "日本語", "ü"] {
        assert_eq!(validate_tag(ok, &[], &[], true), Ok(()), "{ok:?}");
    }
    for bad in ["a b", "a.b", "🚀", "a\tb", " a", "a/b", "½", "x²", "٣"] {
        assert_eq!(
            validate_tag(bad, &[], &[], true).unwrap_err(),
            BRU_ERROR,
            "{bad:?}"
        );
    }
    // yml: /^[\p{L}\p{N}_-](?:[\p{L}\p{N}_\s-]*[\p{L}\p{N}_-])?$/u
    for ok in ["a", "a b", "Production ready", "a  b", "x\u{a0}y", "a\nb"] {
        assert_eq!(validate_tag(ok, &[], &[], false), Ok(()), "{ok:?}");
    }
    for bad in [" a", "a ", "a.b", "-", "🚀 x"] {
        let expected = if bad == "-" {
            Ok(())
        } else {
            Err(YML_ERROR.to_owned())
        };
        assert_eq!(validate_tag(bad, &[], &[], false), expected, "{bad:?}");
    }
}

#[test]
fn combining_marks_are_not_letters_in_tag_list() {
    assert!(validate_tag("हिंदी", &[], &[], true).is_err());
    assert!(validate_tag("e\u{301}", &[], &[], true).is_err());
}

#[test]
fn tag_duplicates_and_inheritance_messages() {
    let tags = vec!["smoke".to_owned()];
    let inherited = vec![("auth".to_owned(), "Users".to_owned())];
    // `tags.includes(text)` is case-sensitive.
    assert_eq!(validate_tag("Smoke", &tags, &inherited, true), Ok(()));
    assert_eq!(
        validate_tag("smoke", &tags, &inherited, false).unwrap_err(),
        "Tag \"smoke\" already exists"
    );
    // The regex runs before the duplicate check.
    assert_eq!(
        validate_tag("au th", &tags, &[("au th".into(), "F".into())], true).unwrap_err(),
        BRU_ERROR
    );
    assert_eq!(
        validate_tag("auth", &tags, &inherited, true).unwrap_err(),
        "Tag \"auth\" is already inherited from folder \"Users\""
    );
}

fn whole_reference(value: &str) -> bool {
    crate::vartype::reference_name(value).is_some()
}

#[test]
fn whole_reference_detection() {
    for yes in ["{{a}}", " {{ a.b }} ", "{{process.env.X}}"] {
        assert!(whole_reference(yes), "{yes:?}");
    }
    for no in ["{{}}", "{{a}}x", "x{{a}}", "{{a}}{{b}}", "{a}", "{{{a}}}"] {
        assert!(!whole_reference(no), "{no:?}");
    }
}
