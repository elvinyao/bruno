//! Bruno's own converter tests, replayed: `fixtures/js_golden.json` holds
//! the inputs that bruno-converters' Jest specs pass to each converter and
//! what the JS converter returned for them (uids removed). Each case runs
//! the Rust port and compares the whole result. Cases listed in
//! `fixtures/js_golden_known.txt` are accepted differences, with a reason.
use super::{insomnia, js, openapi, postman, postman_export, translate};
use serde_json::{json, Value};

fn strip(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| *k != "uid" && *k != "itemUid")
                .map(|(k, x)| (k.clone(), strip(x)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
        other => other.clone(),
    }
}

/// JSON equality with numbers compared by value (1 == 1.0).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

fn arg(args: &[Value], i: usize) -> Value {
    match args.get(i) {
        Some(v) if v.get("__undefined").is_some() => Value::Null,
        Some(v) => v.clone(),
        None => Value::Null,
    }
}

fn spec_arg(v: Value) -> Value {
    match &v {
        Value::String(s) => serde_json::from_str(s)
            .or_else(|_| serde_yaml_ng::from_str::<Value>(s))
            .unwrap_or(v),
        _ => v,
    }
}

/// Run one recorded call; None for a function the port has no equivalent of.
fn run(fun: &str, args: &[Value]) -> Option<Result<Value, String>> {
    let a0 = arg(args, 0);
    Some(match fun {
        "postmanToBruno" => {
            let preserve = js::truthy(js::at(&arg(args, 1), "preserveScripts"));
            postman::to_bruno(
                &a0,
                postman::Options {
                    preserve_scripts: preserve,
                },
            )
            .map(|r| {
                json!({
                    "collection": r.collection,
                    "issues": r.issues.iter().map(|i| i.to_json()).collect::<Vec<_>>()
                })
            })
            .map_err(|e| e.to_string())
        }
        "insomniaToBruno" => {
            let data = spec_arg(a0);
            insomnia::to_bruno(&data).map_err(|e| e.to_string())
        }
        "openApiToBruno" | "swagger2ToBruno" => {
            let data = spec_arg(a0);
            openapi::to_bruno(&data, &openapi::Options::from_json(&arg(args, 1)))
                .map_err(|e| e.to_string())
        }
        "postmanToBrunoEnvironment" => Ok(postman::environment_to_bruno(&a0)),
        "brunoToPostman" => {
            let preserve = js::truthy(js::at(&arg(args, 1), "preserveScripts"));
            postman_export::to_postman(&a0, preserve).map_err(|e| e.to_string())
        }
        "postmanTranslation" => Ok(Value::String(match &a0 {
            Value::Array(lines) => translate::postman_to_bruno(
                &lines
                    .iter()
                    .map(js::string_of)
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            other => translate::postman_to_bruno(&js::string_of(other)),
        })),
        "buildV5Environments" => Ok(Value::Array(insomnia::v5_environments(&a0))),
        "buildV4Environments" => Ok(Value::Array(insomnia::v4_environments(
            a0.as_array().map(Vec::as_slice).unwrap_or_default(),
            &arg(args, 1),
        ))),
        "flattenObject" => Ok(Value::Object(insomnia::flatten(&a0).into_iter().collect())),
        "transformDescription" => Ok(postman::description(&a0).into()),
        "sanitizeTag" => {
            let yml = js::at(&arg(args, 1), "collectionFormat").as_str() == Some("yml");
            Ok(super::common::sanitize_tag(&a0, yml).map_or(Value::Null, Value::from))
        }
        "sanitizeTags" => {
            let yml = js::at(&arg(args, 1), "collectionFormat").as_str() == Some("yml");
            Ok(json!(super::common::sanitize_tags(&a0, yml)))
        }
        _ => return None,
    })
}

#[test]
fn js_converter_fixtures() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/js_golden.json")).expect("fixtures");
    let known: Vec<(u64, String)> = include_str!("fixtures/js_golden_known.txt")
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (id, reason) = l.split_once(' ').unwrap_or((l, ""));
            Some((id.parse().ok()?, reason.to_owned()))
        })
        .collect();
    let mut failures = vec![];
    let mut passed = 0;
    let mut stats: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    for case in &cases {
        let id = case["id"].as_u64().expect("id");
        let fun = case["fn"].as_str().expect("fn");
        let args = case["args"].as_array().cloned().unwrap_or_default();
        let outcome = std::panic::catch_unwind(|| run(fun, &args));
        let ok = match outcome {
            Err(_) => false,
            Ok(None) => continue,
            Ok(Some(result)) => {
                let ok = match (&result, case.get("result"), case.get("error")) {
                    (Ok(v), Some(expected), _) => same(&strip(v), expected),
                    (Err(_), None, Some(_)) => true,
                    _ => false,
                };
                if let (false, Ok(dir)) = (ok, std::env::var("B12_GOLDEN_DUMP")) {
                    let rust = match &result {
                        Ok(v) => strip(v),
                        Err(e) => json!({"error": e}),
                    };
                    let _ = std::fs::write(format!("{dir}/rust_{id}.json"), rust.to_string());
                }
                ok
            }
        };
        let entry = stats.entry(fun.to_owned()).or_default();
        entry.0 += 1;
        if ok {
            passed += 1;
            entry.1 += 1;
        } else {
            failures.push(id);
        }
    }
    eprintln!(
        "JS converter fixtures: {passed} passed, {} differ",
        failures.len()
    );
    for (f, (total, ok)) in &stats {
        eprintln!("  {f}: {ok}/{total}");
    }
    if let Ok(dir) = std::env::var("B12_GOLDEN_DUMP") {
        let _ = std::fs::write(
            format!("{dir}/failing.txt"),
            failures
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    let unexpected: Vec<u64> = failures
        .iter()
        .copied()
        .filter(|id| !known.iter().any(|(k, _)| k == id))
        .collect();
    assert!(
        unexpected.is_empty(),
        "cases differ from Bruno's JS converters: {unexpected:?}"
    );
    let stale: Vec<u64> = known
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| !failures.contains(k))
        .collect();
    assert!(
        stale.is_empty(),
        "known differences now match Bruno; drop them from js_golden_known.txt: {stale:?}"
    );
    assert!(
        known.iter().all(|(_, reason)| !reason.trim().is_empty()),
        "every known difference needs a reason"
    );
}

#[test]
fn dump_case() {
    // B12_GOLDEN_CASE=<id> prints the Rust result next to the JS one.
    let Ok(id) = std::env::var("B12_GOLDEN_CASE") else {
        return;
    };
    let id: u64 = id.parse().expect("id");
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/js_golden.json")).expect("fixtures");
    let case = cases.iter().find(|c| c["id"] == id).expect("case");
    let args = case["args"].as_array().cloned().unwrap_or_default();
    let result = run(case["fn"].as_str().unwrap_or(""), &args);
    let dir = std::env::var("B12_GOLDEN_DUMP").unwrap_or_else(|_| "/tmp".into());
    let rust = match result {
        Some(Ok(v)) => strip(&v),
        Some(Err(e)) => json!({"error": e}),
        None => json!(null),
    };
    let _ = std::fs::write(
        format!("{dir}/rust.json"),
        serde_json::to_string_pretty(&rust).unwrap_or_default(),
    );
    let _ = std::fs::write(
        format!("{dir}/js.json"),
        serde_json::to_string_pretty(case).unwrap_or_default(),
    );
}
