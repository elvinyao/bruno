//! QA tests for batch B4: the environment screens' window-free rules
//! compared with Bruno's JS (EnvironmentList, useEnvironmentListSelection,
//! ColorPicker, getInheritedEnvironments, validateName). A test marked
//! `#[ignore = "QA B4: …"]` asserts the JS behaviour the port does not have.
use super::*;

fn files(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// `interpolateColor(0..=100)` as Bruno's ColorPicker computes it with
/// polished's `toColorString` (generated with node from the JS source).
const JS_SLIDER: [&str; 101] = [
    "#d85d43", "#d96245", "#db6648", "#dc6b4a", "#de704d", "#df754f", "#e07952", "#e27e54",
    "#e38357", "#e58759", "#e68c5c", "#e7915e", "#e99560", "#ea9a63", "#ec9f65", "#eda468",
    "#eea86a", "#f0ad6d", "#f1b26f", "#f3b672", "#f4bb74", "#edbd77", "#e5be7a", "#dec07d",
    "#d7c280", "#cfc383", "#c8c586", "#c1c789", "#b9c88c", "#b2ca8f", "#abcc93", "#a3cd96",
    "#9ccf99", "#94d09c", "#8dd29f", "#86d4a2", "#7ed5a5", "#77d7a8", "#70d9ab", "#68daae",
    "#61dcb1", "#62dab4", "#64d9b8", "#65d7bb", "#67d6be", "#68d4c1", "#6ad3c5", "#6bd1c8",
    "#6dd0cb", "#6ecece", "#70cdd2", "#71cbd5", "#72c9d8", "#74c8db", "#75c6df", "#77c5e2",
    "#78c3e5", "#7ac2e8", "#7bc0ec", "#7dbfef", "#7ebdf2", "#82baf1", "#87b8f0", "#8bb5ef",
    "#8fb3ee", "#94b0ed", "#98aeec", "#9cabeb", "#a0a9ea", "#a5a6e9", "#a9a4e8", "#ada1e7",
    "#b29ee6", "#b69ce5", "#ba99e4", "#bf97e3", "#c394e2", "#c792e1", "#cb8fe0", "#d08ddf",
    "#d48ade", "#d28ade", "#d18bdf", "#cf8bdf", "#ce8bdf", "#cc8ce0", "#ca8ce0", "#c98ce0",
    "#c78de1", "#c68de1", "#c48ee2", "#c28ee2", "#c18ee2", "#bf8fe3", "#be8fe3", "#bc8fe3",
    "#ba90e4", "#b990e4", "#b790e4", "#b691e5", "#B491E5",
];

#[test]
fn every_slider_position_matches_js_interpolate_color() {
    for (position, expected) in JS_SLIDER.iter().enumerate() {
        assert_eq!(
            interpolate(position as u8),
            *expected,
            "position {position}"
        );
    }
    // Out of range positions clamp to the last stop, as the range input does.
    assert_eq!(interpolate(255), "#B491E5");
}

#[test]
fn closest_position_round_trips_every_slider_color() {
    for (position, color) in JS_SLIDER.iter().enumerate() {
        let found = closest_position(color);
        // Equal colors map back to the first position with that color.
        assert_eq!(interpolate(found), interpolate(position as u8), "{color}");
        assert!(found as usize <= position);
    }
    // polished's hex parse is case-insensitive; a 3-digit hex expands.
    assert_eq!(closest_position("#D85D43"), 0);
    assert_eq!(closest_position("#7EBDF2"), 60);
    // An unparseable color is black to the JS picker.
    assert_eq!(closest_position("nope"), closest_position("#000000"));
}

#[test]
fn to_hex_shortens_only_repeated_pairs_like_polished() {
    assert_eq!(to_hex([0, 0, 0]), "#000");
    assert_eq!(to_hex([0x11, 0x22, 0x33]), "#123");
    assert_eq!(to_hex([0x11, 0x22, 0x34]), "#112234");
    assert_eq!(to_hex([0xab, 0xab, 0xab]), "#ababab");
    assert_eq!(PRESET_COLORS.len(), 6);
    assert_eq!(PRESET_COLORS[0], "#CE4F3B");
    assert_eq!(PRESET_COLORS[5], "#8D44B2");
}

#[test]
fn custom_swatch_for_presets_none_and_custom_colors() {
    for preset in PRESET_COLORS {
        assert_eq!(custom_color(Some(preset)), ("#D85D43".into(), 0));
    }
    // A preset in another case is a custom color to JS (`includes` is exact).
    let (swatch, _) = custom_color(Some("#ce4f3b"));
    assert_eq!(swatch, "#ce4f3b");
    assert_eq!(custom_color(Some("#f4bb74")), ("#f4bb74".into(), 20));
}

#[test]
fn name_validation_matches_validate_environment_name() {
    let envs = files(&["Dev.bru", "QA.yml", "a.b.bru"]);
    // Required: empty or blank.
    assert_eq!(name_error("", &envs, None).unwrap(), "Name is required");
    assert_eq!(name_error("\t", &envs, None).unwrap(), "Name is required");
    // validateNameError's messages, in its order.
    let long = "x".repeat(256);
    assert_eq!(
        name_error(&long, &envs, None).unwrap(),
        "Name cannot exceed 255 characters."
    );
    assert_eq!(name_error(&"x".repeat(255), &envs, None), None);
    for reserved in ["con", "PRN", "Aux", "nul", "COM1", "lpt9"] {
        assert_eq!(
            name_error(reserved, &envs, None).unwrap(),
            "Name cannot be a reserved device name.",
            "{reserved}"
        );
    }
    // Reserved names only match whole names.
    assert_eq!(name_error("CON.x", &envs, None), None);
    assert_eq!(name_error("COM10", &envs, None), None);
    let bad = |c: &str| {
        format!("Special characters aren't allowed in the name. Invalid character '{c}'.")
    };
    assert_eq!(name_error("-dev", &envs, None).unwrap(), bad("-"));
    assert_eq!(name_error(" dev", &envs, None).unwrap(), bad(" "));
    assert_eq!(name_error("dev.", &envs, None).unwrap(), bad("."));
    assert_eq!(name_error("a:b", &envs, None).unwrap(), bad(":"));
    assert_eq!(name_error("..\\x", &envs, None).unwrap(), bad("\\"));
    assert_eq!(name_error("../x", &envs, None).unwrap(), bad("/"));
    assert_eq!(name_error("a\u{1}b", &envs, None).unwrap(), bad("\u{1}"));
    // Interior spaces, dots and dashes are fine.
    assert_eq!(name_error("my env-1.2", &envs, None), None);
    // Duplicates ignore case and the extension, and skip `current`.
    assert_eq!(
        name_error("qa", &envs, None).unwrap(),
        "Environment already exists"
    );
    assert_eq!(
        name_error("A.B", &envs, None).unwrap(),
        "Environment already exists"
    );
    assert_eq!(name_error("qa", &envs, Some("QA.yml")), None);
}

#[test]
fn a_leading_byte_order_mark_is_an_invalid_first_character() {
    let envs = files(&[]);
    assert_eq!(
        name_error("\u{feff}dev", &envs, None).unwrap(),
        "Special characters aren't allowed in the name. Invalid character '\u{feff}'."
    );
}

#[test]
fn rename_and_copy_lengths_count_utf16_units() {
    let envs = files(&[]);
    // 128 astral characters are 256 UTF-16 units.
    let astral = "😀".repeat(128);
    assert_eq!(
        rename_error(&astral, &envs, None).unwrap(),
        "Must be 255 characters or less"
    );
    assert_eq!(copy_name_error(&"😀".repeat(25)), None);
    assert_eq!(
        copy_name_error(&"😀".repeat(26)).unwrap(),
        "must be 50 characters or less"
    );
    // The Copy modal only checks presence and length.
    assert_eq!(copy_name_error(" "), None);
}

#[test]
fn list_search_matches_js_filter() {
    let envs = files(&["Local.bru", "Staging.yml", "PROD.bru", "ümlaut.bru"]);
    assert_eq!(filter(&envs, "  stag  "), [&envs[1]]);
    assert_eq!(filter(&envs, "prod"), [&envs[2]]);
    assert_eq!(filter(&envs, "ÜML"), [&envs[3]]);
    // The query is trimmed but the name is not, and inner spaces count.
    assert!(filter(&envs, "lo cal").is_empty());
    // The extension is not part of the name.
    assert!(filter(&envs, ".yml").is_empty());
}

#[test]
fn selection_shift_click_without_anchor_selects_the_row() {
    let envs = files(&["a", "b", "c"]);
    let shown: Vec<&String> = envs.iter().collect();
    let mut s = Selection::default();
    s.click("b", Click::Range, &shown, None);
    assert_eq!(s.visible(&shown), ["b"]);
    // An anchor hidden by the search falls back to the clicked row only.
    let mut s = Selection::default();
    s.click("a", Click::Toggle, &shown, None);
    let filtered = vec![&envs[1], &envs[2]];
    s.click("c", Click::Range, &filtered, None);
    assert_eq!(s.visible(&shown), ["a", "c"]);
    // A range adds to the selection; it never removes.
    let mut s = Selection::default();
    s.click("a", Click::Toggle, &shown, None);
    s.click("c", Click::Toggle, &shown, None);
    s.click("b", Click::Range, &shown, None);
    assert_eq!(s.visible(&shown), ["a", "c", "b"]);
}

#[test]
fn select_all_sets_the_anchor_to_the_last_shown_row() {
    let envs = files(&["a", "b", "c", "d"]);
    let shown: Vec<&String> = envs.iter().collect();
    let mut s = Selection::default();
    s.select_all(&shown);
    s.click("a", Click::Toggle, &shown, None);
    s.click("a", Click::Toggle, &shown, None);
    // Unselect all of the shown rows, then a shift-click has no anchor.
    s.select_all(&shown);
    assert!(s.visible(&shown).is_empty());
    s.click("b", Click::Range, &shown, Some("d"));
    assert_eq!(s.visible(&shown), ["b", "c", "d"]);
    // Select-all on an empty list selects nothing and is never "all".
    let mut s = Selection::default();
    s.select_all(&[]);
    assert!(!s.is_all_selected(&[]));
}

#[test]
fn plain_click_with_empty_selection_keeps_the_range_anchor() {
    let envs = files(&["a", "b", "c", "d"]);
    let shown: Vec<&String> = envs.iter().collect();
    let mut s = Selection::default();
    // Cmd-click a on and off: nothing selected, anchor = a.
    s.click("a", Click::Toggle, &shown, None);
    s.click("a", Click::Toggle, &shown, None);
    // A plain click on d opens d; JS does not clear because nothing was selected.
    assert!(s.click("d", Click::Plain, &shown, None));
    // Shift-click c: JS anchors on a (last clicked), giving a..c.
    s.click("c", Click::Range, &shown, Some("d"));
    assert_eq!(s.visible(&shown), ["a", "b", "c"]);
}

#[test]
fn targets_and_deletion_order_for_multi_delete() {
    let sel = files(&["a.bru", "b.bru", "c.bru"]);
    assert_eq!(targets(&sel, "c.bru"), sel);
    assert_eq!(targets(&sel, "z.bru"), ["z.bru"]);
    assert_eq!(targets(&[], "z.bru"), ["z.bru"]);
    // A cycle or a missing parent never loops, and unrelated order is kept.
    let parents = BTreeMap::from([
        ("a".to_string(), Some("b".to_string())),
        ("b".to_string(), Some("a".to_string())),
        ("c".to_string(), Some("ghost".to_string())),
        ("d".to_string(), None),
    ]);
    let order = deletion_order(&files(&["d.bru", "c.bru", "a.bru", "b.bru"]), &parents);
    assert_eq!(order.len(), 4);
    let pos = |n: &str| order.iter().position(|f| f == n).unwrap();
    assert!(pos("d.bru") < pos("c.bru"), "stable for depth 0: {order:?}");
    // A grandchild goes before child before parent, whatever the input order.
    let parents = BTreeMap::from([
        ("p".to_string(), None),
        ("c".to_string(), Some("p".to_string())),
        ("g".to_string(), Some("c".to_string())),
    ]);
    assert_eq!(
        deletion_order(&files(&["p.yml", "c.yml", "g.yml"]), &parents),
        ["g.yml", "c.yml", "p.yml"]
    );
    // A parent outside the deleted set does not count as depth.
    assert_eq!(
        deletion_order(&files(&["p.yml", "g.yml"]), &parents),
        ["p.yml", "g.yml"]
    );
}

#[test]
fn natural_sort_matches_locale_compare_numeric_base() {
    use std::cmp::Ordering::*;
    assert_eq!(natural("a", "B"), Less);
    assert_eq!(natural("A", "a"), Equal);
    assert_eq!(natural("x2", "x10"), Less);
    assert_eq!(natural("x010", "x10"), Equal);
    assert_eq!(natural("", "a"), Less);
    assert_eq!(natural("v1.10", "v1.9"), Greater);
    // Sorting is stable for names localeCompare calls equal.
    let names = ["b", "B", "a"];
    assert_eq!(Sort::Asc.order(&names), [2, 0, 1]);
    assert_eq!(Sort::Desc.order(&names), [0, 1, 2]);
    assert_eq!(Sort::Default.label(), "Default order");
    assert_eq!(Sort::Desc.label(), "Sorted Z-A");
}

#[test]
fn natural_sort_ignores_accents_like_locale_compare() {
    assert_eq!(natural("é", "e"), std::cmp::Ordering::Equal);
    assert_eq!(natural("éb", "ea"), std::cmp::Ordering::Greater);
}

#[test]
fn variable_name_rules_match_variable_name_regex() {
    // `^[\w-.]*$`: ASCII word characters, dash and dot only.
    for ok in ["a", "A_1", "a.b", "a-b", "_", "123"] {
        assert_eq!(variable_name_error(ok), None, "{ok}");
    }
    for bad in ["a b", "a$", "ä", "a/b", "{{x}}", "a\tb"] {
        assert_eq!(
            variable_name_error(bad),
            Some(INVALID_VARIABLE_NAME),
            "{bad}"
        );
    }
    assert_eq!(variable_name_error("   "), Some("Name cannot be empty"));
}

#[test]
fn variables_search_covers_name_value_and_description() {
    assert!(matches("ABC", "x", "zabcz", ""));
    // JS joins the fields with newlines too, so a query may span them.
    assert!(matches("a\nb", "a", "b", ""));
    assert!(matches(" host ", "HOST", "", ""));
}

#[test]
fn inheritance_warning_prefers_missing_then_cycle_like_js() {
    // JS walks the chain and reports whichever problem it meets first.
    let parents = BTreeMap::from([
        ("a".to_string(), Some("b".to_string())),
        ("b".to_string(), Some("c".to_string())),
        ("c".to_string(), Some("b".to_string())),
    ]);
    assert_eq!(
        inheritance_warning("a", Some("b"), &parents).unwrap(),
        "Circular inheritance: b → c → b"
    );
    // Self inheritance.
    let parents = BTreeMap::from([("a".to_string(), Some("a".to_string()))]);
    assert_eq!(
        inheritance_warning("a", Some("a"), &parents).unwrap(),
        "Circular inheritance: a → a"
    );
}

#[test]
fn dropdown_width_counts_characters_of_the_longest_name() {
    assert_eq!(dropdown_width(&[]), 192.);
    assert_eq!(
        dropdown_width(&files(&[&format!("{}.bru", "é".repeat(30))])),
        240.
    );
}

#[test]
fn dropdown_width_counts_utf16_units_like_js() {
    // 30 emoji are 60 UTF-16 units: 480 px in JS.
    assert_eq!(
        dropdown_width(&files(&[&format!("{}.bru", "😀".repeat(30))])),
        480.
    );
}
