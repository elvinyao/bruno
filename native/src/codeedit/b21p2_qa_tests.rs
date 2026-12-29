//! B21 part 2 QA: "Set as variable" in a script editor against Bruno's
//! `replaceSelectionWithVariable` (utils/codemirror/selection.js), whose
//! string detection is CodeMirror's javascript-mode token at the end of
//! the selection.
use super::layout::Mode;
use super::set_var::{replacement, resolve_value};
use crate::varpanel::AddScope;

/// The script after replacing the first occurrence of `selected` (the
/// `nth` one when given) with a request variable `tok`.
fn replaced(text: &str, selected: &str) -> Option<String> {
    replaced_nth(text, selected, 0)
}

fn replaced_nth(text: &str, selected: &str, nth: usize) -> Option<String> {
    let start = text.match_indices(selected).nth(nth).unwrap().0;
    let (range, with) = replacement(
        text,
        start..start + selected.len(),
        "tok",
        AddScope::Request,
        Mode::JavaScript,
    )?;
    let mut out = text.to_owned();
    out.replace_range(range, &with);
    Some(out)
}

const REF: &str = "bru.getRequestVar('tok')";

#[test]
fn qa_strings_after_other_strings_and_comments_in_strings() {
    // `//` inside an earlier string is not a comment.
    assert_eq!(
        replaced("a = 'http://x'; b = 'abc';", "abc").unwrap(),
        format!("a = 'http://x'; b = {REF};")
    );
    // A closed block comment before the string on the same line.
    assert_eq!(
        replaced("/* 'x' */ b = 'abc';", "abc").unwrap(),
        format!("/* 'x' */ b = {REF};")
    );
    // A string inside a closed block comment is comment text.
    assert_eq!(
        replaced("/* 'abc' */ b = 1;", "abc").unwrap(),
        format!("/* '{REF}' */ b = 1;")
    );
    // Division is not a comment.
    assert_eq!(
        replaced("x = a / b + 'abc';", "abc").unwrap(),
        format!("x = a / b + {REF};")
    );
}

#[test]
fn qa_selections_touching_the_quotes() {
    // The closing quote with the text: the whole literal.
    assert_eq!(
        replaced("t = 'abc';", "abc'").unwrap(),
        format!("t = {REF};")
    );
    // The opening quote with part of the text: a template keeps the rest.
    assert_eq!(
        replaced("t = 'abcd';", "'ab").unwrap(),
        format!("t = `${{{REF}}}cd`;")
    );
    // A selection ending right at a string's start is outside it.
    assert_eq!(
        replaced("t = x + 'abc';", "x + ").unwrap(),
        format!("t = {REF}'abc';")
    );
    // Starting before the string and ending inside it: no splice.
    assert_eq!(
        replaced("t = x + 'abc';", "x + 'ab").unwrap(),
        format!("t = {REF}c';")
    );
}

#[test]
fn qa_multibyte_text_and_braces_in_scripts() {
    assert_eq!(
        replaced("s = '東京 abc 大阪';", "abc").unwrap(),
        format!("s = `東京 ${{{REF}}} 大阪`;")
    );
    // Scripts keep `{{ }}` around a selection: Bruno expands braces only
    // outside javascript mode.
    assert_eq!(
        replaced("s = '{{abc}}';", "abc").unwrap(),
        format!("s = `{{{{${{{REF}}}}}}}`;")
    );
    let text = "s = '{{abc}}';";
    let at = text.find("abc").unwrap();
    assert_eq!(resolve_value(text, at..at + 3, Mode::JavaScript), "abc");
    assert_eq!(resolve_value(text, at..at + 3, Mode::Json), "{{abc}}");
    // Only one brace pair is taken, and only when both sides have it.
    let text = "{{{abc}}";
    let at = text.find("abc").unwrap();
    assert_eq!(resolve_value(text, at..at + 3, Mode::Json), "{{abc}}");
    let text = "{{abc}";
    let at = text.find("abc").unwrap();
    assert_eq!(resolve_value(text, at..at + 3, Mode::Json), "abc");
}

#[test]
fn qa_second_occurrence_and_escapes() {
    // The second of two literals on a line.
    assert_eq!(
        replaced_nth("f('abc', 'abc');", "abc", 1).unwrap(),
        format!("f('abc', {REF});")
    );
    // An escaped backslash before the closing quote closes the string.
    assert_eq!(
        replaced("a = 'x\\\\'; b = 'abc';", "abc").unwrap(),
        format!("a = 'x\\\\'; b = {REF};")
    );
    // A template literal with an escape: changed in place (Bruno does not
    // look for escapes in templates).
    assert_eq!(
        replaced("t = `a\\n abc`;", "abc").unwrap(),
        format!("t = `a\\n ${{{REF}}}`;")
    );
}

/// In `\`x ${'abc'} y\``, CodeMirror's token at the selection is the
/// quoted string inside the substitution, so Bruno replaces that literal.
#[test]
fn qa_string_inside_a_template_substitution() {
    assert_eq!(
        replaced("t = `x ${'abc'} y`;", "abc").unwrap(),
        format!("t = `x ${{{REF}}} y`;")
    );
}

/// A line inside a block comment that started on an earlier line is
/// comment text in CodeMirror (its state carries over), so a quoted word
/// there gets the bare accessor, quotes kept.
#[test]
fn qa_quotes_inside_a_multi_line_block_comment() {
    assert_eq!(
        replaced("/*\n note 'abc'\n*/", "abc").unwrap(),
        format!("/*\n note '{REF}'\n*/")
    );
}

/// Outside scripts the reference is `{{name}}` over any braces; other
/// modes never splice strings.
#[test]
fn qa_other_modes_take_braces() {
    let text = "{\"a\": \"x {{abc}} y\"}";
    let at = text.find("abc").unwrap();
    let (range, with) =
        replacement(text, at..at + 3, "tok", AddScope::Environment, Mode::Json).unwrap();
    let mut out = text.to_owned();
    out.replace_range(range, &with);
    assert_eq!(out, "{\"a\": \"x {{tok}} y\"}");
}

/// CodeMirror carries its state over lines: a template literal's later
/// line is template text, and code after a multi-line comment is code;
/// quotes inside a regex literal are no string.
#[test]
fn multi_line_templates_comments_and_regexes() {
    // The second line of a template: the selection is swapped in place.
    assert_eq!(
        replaced("t = `first\nabc line`;", "abc").unwrap(),
        format!("t = `first\n${{{REF}}} line`;")
    );
    // After a comment that closes on a later line, a string is a string.
    assert_eq!(
        replaced("/* a\n b */ s = 'abc';", "abc").unwrap(),
        format!("/* a\n b */ s = {REF};")
    );
    // A quote inside a regex does not open a string.
    assert_eq!(
        replaced("r = /'/; s = 'abc';", "abc").unwrap(),
        format!("r = /'/; s = {REF};")
    );
    // Text after a substitution, in the same template.
    assert_eq!(
        replaced("t = `${x} abc`;", "abc").unwrap(),
        format!("t = `${{x}} ${{{REF}}}`;")
    );
    // Braces inside a substitution do not end it.
    assert_eq!(
        replaced("t = `${f({a: 1})} abc`;", "abc").unwrap(),
        format!("t = `${{f({{a: 1}})}} ${{{REF}}}`;")
    );
}
