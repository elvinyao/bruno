//! B17: the rule matcher against `@usebruno/mock-server`'s own
//! mock-rule-matcher.js (testdata/rule_cases.json, made by
//! tools/mock-goldens/rule-cases.js), and response selection.
use super::file::{Condition, Rules};
use super::routes::Served;
use super::rules::*;
use serde_json::Value;

fn context_of(value: &Value) -> Context {
    let strings = |v: &Value| -> std::collections::BTreeMap<String, String> {
        v.as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    };
    Context {
        headers: strings(&value["headers"]),
        query: value["query"].as_object().cloned().unwrap_or_default(),
        body: Some(value["body"].clone()),
        path: strings(&value["path"]),
    }
}

#[test]
fn every_operator_matches_as_the_js_matcher_does() {
    let data: Value =
        serde_json::from_str(include_str!("testdata/rule_cases.json")).expect("valid fixture");
    let context = context_of(&data["ctx"]);
    let text_context = context_of(&data["textCtx"]);
    let cases = data["cases"].as_array().unwrap();
    assert!(cases.len() > 1000);
    let mut failures = Vec::new();
    for case in cases {
        let condition = Condition {
            target: case["target"].as_str().unwrap().into(),
            key: case["key"].as_str().unwrap().into(),
            operator: case["operator"].as_str().unwrap().into(),
            value: case["value"].as_str().unwrap().into(),
        };
        let ctx = if case["text"].as_bool() == Some(true) {
            &text_context
        } else {
            &context
        };
        let pass = evaluate(&condition, ctx);
        let rules = Rules {
            any: false,
            conditions: vec![condition.clone()],
        };
        let detail = &evaluate_detail(&rules, ctx).conditions[0];
        let want_actual = match &case["actual"] {
            Value::Null => None,
            v => Some(v.clone()),
        };
        let actual_ok = match (&detail.actual, &want_actual) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
            (a, b) => a == b,
        };
        if pass != case["pass"].as_bool().unwrap() || detail.pass != pass || !actual_ok {
            failures.push(format!(
                "{} {} {} {:?}: rust {pass} {:?}, js {} {:?}",
                condition.target,
                condition.key,
                condition.operator,
                condition.value,
                detail.actual,
                case["pass"],
                want_actual
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn rule(target: &str, key: &str, operator: &str, value: &str) -> Condition {
    Condition {
        target: target.into(),
        key: key.into(),
        operator: operator.into(),
        value: value.into(),
    }
}

fn candidate(name: &str, conditions: Vec<Condition>, any: bool) -> Candidate {
    Candidate {
        response_uid: format!("uid-{name}"),
        response_name: name.into(),
        rules: Rules { any, conditions },
        response: Served {
            status: 200,
            status_text: String::new(),
            headers: vec![],
            body_type: "json".into(),
            content: String::new(),
        },
    }
}

#[test]
fn a_response_with_matching_rules_wins_over_the_fallback() {
    let mut context = Context::default();
    context.headers.insert("x-mode".into(), "slow".into());
    let fallback = candidate("Default", vec![], false);
    let slow = candidate("Slow", vec![rule("header", "x-mode", "eq", "slow")], false);
    let fast = candidate("Fast", vec![rule("header", "x-mode", "eq", "fast")], false);
    let entries = vec![(&fallback, &context), (&fast, &context), (&slow, &context)];
    let (selected, trace) = evaluate_candidates(&entries);
    assert_eq!(selected.unwrap().response_name, "Slow");
    assert_eq!(trace.selection_reason, Some("specific_rules"));
    assert_eq!(trace.selected_response_name.as_deref(), Some("Slow"));
    let flags: Vec<(bool, bool, bool)> = trace
        .candidates
        .iter()
        .map(|c| (c.matched, c.selected, c.is_fallback))
        .collect();
    assert_eq!(
        flags,
        [
            (true, false, true),
            (false, false, false),
            (true, true, false)
        ]
    );
    // Without a matching rule the fallback answers.
    context.headers.insert("x-mode".into(), "other".into());
    let entries = vec![(&fast, &context), (&fallback, &context)];
    let (selected, trace) = evaluate_candidates(&entries);
    assert_eq!(selected.unwrap().response_name, "Default");
    assert_eq!(trace.selection_reason, Some("fallback"));
    // Nothing matches and no fallback: no_rule_match.
    let entries = vec![(&fast, &context), (&slow, &context)];
    let (selected, trace) = evaluate_candidates(&entries);
    assert!(selected.is_none());
    assert_eq!(trace.failure_reason, Some("no_rule_match"));
    assert_eq!(evaluate_candidates(&[]).1.failure_reason, Some("no_route"));
}

#[test]
fn any_takes_one_rule_and_all_takes_every_rule() {
    let mut context = Context::default();
    context.headers.insert("a".into(), "1".into());
    let conditions = vec![
        rule("header", "a", "eq", "1"),
        rule("header", "b", "eq", "2"),
    ];
    let all = Rules {
        any: false,
        conditions: conditions.clone(),
    };
    let any = Rules {
        any: true,
        conditions,
    };
    assert!(!matches(&all, &context));
    assert!(matches(&any, &context));
    // Rows without a target are not rules.
    let blank = Rules {
        any: false,
        conditions: vec![rule("", "a", "eq", "x")],
    };
    assert!(matches(&blank, &context));
    assert!(evaluate_detail(&blank, &context).is_fallback);
}

#[test]
fn secret_values_are_redacted_in_the_trace() {
    let mut context = Context::default();
    context
        .headers
        .insert("authorization".into(), "Bearer x".into());
    context.headers.insert("x-api-key".into(), "k".into());
    context.headers.insert("x-mode".into(), "m".into());
    let rules = Rules {
        any: false,
        conditions: vec![
            rule("header", "Authorization", "eq", "no"),
            rule("header", "X-Api-Key", "eq", "no"),
            rule("header", "x-mode", "eq", "no"),
            rule("header", "missing", "eq", "no"),
        ],
    };
    let detail = evaluate_detail(&rules, &context);
    let actual: Vec<Js> = detail.conditions.iter().map(|c| c.actual.clone()).collect();
    assert_eq!(
        actual,
        [
            Some(Value::String(REDACTED.into())),
            Some(Value::String(REDACTED.into())),
            Some(Value::String("m".into())),
            None
        ]
    );
    for name in ["my_password", "client-secret", "refresh-token", "apikey"] {
        assert!(is_sensitive_name(name), "{name}");
    }
    assert!(!is_sensitive_name("x-mode"));
}

#[test]
fn javascript_patterns_read_as_v8_reads_them() {
    // Each case checked with Node 22's `new RegExp(p).test(s)`.
    let cases: &[(&str, &str, Option<bool>)] = &[
        ("^\\d$", "\u{663}", Some(false)),
        ("^\\d$", "7", Some(true)),
        ("^\\w$", "é", Some(false)),
        ("\\p{L}", "é", Some(false)),
        ("\\p{L}", "p{L}", Some(true)),
        ("(?i)abc", "ABC", None),
        ("(?i:a)", "A", None),
        ("^a{,3}$", "a{,3}", Some(true)),
        ("^a{2}$", "aa", Some(true)),
        ("a{2,", "a{2,", Some(true)),
        ("x}", "x}", Some(true)),
        ("^.$", "\u{2028}", Some(false)),
        ("^.$", "é", Some(true)),
        ("^\\s$", "\u{feff}", Some(true)),
        ("^\\s$", "\u{85}", Some(false)),
        ("\\bé", "é", Some(false)),
        ("^[\\b]$", "\u{8}", Some(true)),
        ("^\\y$", "y", Some(true)),
        ("^\\0$", "\0", Some(true)),
        ("^\\cA$", "\u{1}", Some(true)),
        ("^[\\d-z]$", "-", Some(true)),
        ("^\\e$", "e", Some(true)),
        ("]", "]", Some(true)),
        ("^[]$", "x", Some(false)),
        ("^[^]$", "x", Some(true)),
        ("^\\k$", "k", Some(true)),
        ("^[\\s\\S]+$", "a b", Some(true)),
        ("^[^\\d]+$", "ab", Some(true)),
        ("^[a&&b]$", "&", Some(true)),
        ("^[~]$", "~", Some(true)),
        ("^\\x41\\u0042$", "AB", Some(true)),
        ("(\\d+)-\\1", "1-1", None),
        ("a(?=b)", "ab", None),
    ];
    for (pattern, text, want) in cases {
        let got = super::rules::regex(pattern).map(|re| re.is_match(text));
        assert_eq!(
            got,
            *want,
            "{pattern:?} on {text:?} ({:?})",
            super::rules::js_pattern(pattern)
        );
    }
}
