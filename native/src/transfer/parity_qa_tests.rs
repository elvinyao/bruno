//! B12 QA: extra JS-vs-Rust converter comparisons beyond Bruno's own Jest
//! fixtures. `fixtures/qa_parity.json` holds QA-written inputs (Postman with
//! nested folders and every auth type, Insomnia v4/v5 with environments,
//! OpenAPI 3 / Swagger 2 with servers, security schemes, every parameter
//! location and body type) and what Bruno's JS converters returned for them
//! (uids removed; the JS AST script translator was unavailable, so scripts
//! went through its regex fallback). Each case is its own test.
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

/// The first place where `a` (Rust) and `b` (JS) differ, numbers by value.
pub(super) fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    let short = |v: &Value| {
        let s = v.to_string();
        s.chars().take(160).collect::<String>()
    };
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => None,
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let p = format!("{path}.{k}");
                match (x.get(k), y.get(k)) {
                    (Some(v), Some(w)) => {
                        if let Some(d) = first_diff(v, w, &p) {
                            return Some(d);
                        }
                    }
                    (Some(v), None) => return Some(format!("{p}: Rust={} JS=<missing>", short(v))),
                    (None, Some(w)) => return Some(format!("{p}: Rust=<missing> JS={}", short(w))),
                    (None, None) => {}
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}.len: Rust={} JS={}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (v, w))| first_diff(v, w, &format!("{path}[{i}]")))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: Rust={} JS={}", short(a), short(b))),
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

fn run(fun: &str, args: &[Value]) -> Result<Value, String> {
    let a0 = args.first().cloned().unwrap_or(Value::Null);
    let a1 = args.get(1).cloned().unwrap_or(Value::Null);
    match fun {
        "postmanToBruno" => postman::to_bruno(
            &a0,
            postman::Options {
                preserve_scripts: js::truthy(js::at(&a1, "preserveScripts")),
            },
        )
        .map(|r| {
            json!({
                "collection": r.collection,
                "issues": r.issues.iter().map(|i| i.to_json()).collect::<Vec<_>>()
            })
        })
        .map_err(|e| e.to_string()),
        "insomniaToBruno" => insomnia::to_bruno(&spec_arg(a0)).map_err(|e| e.to_string()),
        "openApiToBruno" | "swagger2ToBruno" => {
            openapi::to_bruno(&spec_arg(a0), &openapi::Options::from_json(&a1))
                .map_err(|e| e.to_string())
        }
        "postmanToBrunoEnvironment" => Ok(postman::environment_to_bruno(&a0)),
        "brunoToPostman" => {
            postman_export::to_postman(&a0, js::truthy(js::at(&a1, "preserveScripts")))
                .map_err(|e| e.to_string())
        }
        "postmanTranslation" => Ok(Value::String(translate::postman_to_bruno(&js::string_of(
            &a0,
        )))),
        other => Err(format!("no Rust equivalent for {other}")),
    }
}

fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!("fixtures/qa_parity.json")).expect("qa_parity.json")
}

/// Compare every case whose name starts with `prefix`; panic listing each
/// differing case and its first difference.
fn check(prefix: &str) {
    let mut seen = 0;
    let mut failures = vec![];
    for case in cases() {
        let name = case["name"].as_str().unwrap_or("");
        if !name.starts_with(prefix) {
            continue;
        }
        seen += 1;
        let fun = case["fn"].as_str().unwrap_or("");
        let args = case["args"].as_array().cloned().unwrap_or_default();
        let outcome = std::panic::catch_unwind(|| run(fun, &args));
        let diff = match (outcome, case.get("result"), case.get("error")) {
            (Err(_), _, _) => Some("Rust panicked".to_owned()),
            (Ok(Ok(v)), Some(expected), _) => first_diff(&strip(&v), expected, "$"),
            (Ok(Err(_)), None, Some(_)) => None,
            (Ok(Err(e)), Some(_), _) => Some(format!("Rust error {e}, JS succeeded")),
            (Ok(Ok(_)), None, Some(e)) => Some(format!("Rust succeeded, JS error {e}")),
            _ => Some("bad fixture".to_owned()),
        };
        if let Some(d) = diff {
            failures.push(format!("[{name}] {d}"));
        }
    }
    assert!(seen > 0, "no cases named {prefix}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn probe_all() {
    // QA_PARITY_PROBE=1 prints the first difference of every case.
    if std::env::var("QA_PARITY_PROBE").is_err() {
        return;
    }
    for case in cases() {
        let name = case["name"].as_str().unwrap_or("").to_owned();
        let r = std::panic::catch_unwind(|| check(&name));
        eprintln!("{} {name}", if r.is_ok() { "OK  " } else { "DIFF" });
    }
}

#[test]
fn postman_nested_folders_auth_scripts_bodies_match_js() {
    check("pm nested");
}

#[test]
fn postman_edge_items_match_js() {
    // 25-deep folders, url objects, header strings, disabled events,
    // redirect settings, examples, unicode and nameless items.
    check("pm edge");
}

#[test]
fn postman_script_lines_translate_like_js() {
    check("tr ");
}

#[test]
fn postman_environments_match_js() {
    check("pm env");
}

#[test]
fn insomnia_v4_and_v5_with_environments_match_js() {
    check("ins ");
}

#[test]
fn openapi3_servers_security_params_bodies_match_js() {
    check("oa3 ");
    check("oa31");
}

#[test]
fn openapi_edge_specs_match_js() {
    for name in [
        "oa edge {}",
        "oa edge {\"requestNameSource\": \"operationId\"}",
        "oa edge {\"groupBy\": \"path\"}",
        "oa edge {\"authPlacement\": \"collection\"}",
        "oa edge empty",
    ] {
        check(name);
    }
    // JS throws on a `null` path item; Rust imports the rest. Not a bug,
    // only make sure it does not panic.
    let case = cases()
        .into_iter()
        .find(|c| c["name"] == "oa edge null path")
        .unwrap();
    let args = case["args"].as_array().cloned().unwrap();
    assert!(run("openApiToBruno", &args).is_ok());
}

#[test]
fn swagger2_matches_js() {
    check("sw2");
}

#[test]
fn postman_export_matches_js() {
    for name in [
        "exp pm nested 2.1",
        "exp pm edge",
        "exp ins v4",
        "exp ins v5",
        "exp ins edge v4",
        "exp oa edge {}",
    ] {
        check(name);
    }
}

/// The same OpenAPI / Swagger collections with their uids removed before
/// export: then Rust matches JS (see the ignored test below).
#[test]
fn postman_export_without_uids_matches_js() {
    for name in [
        "exp oa3 {} false",
        "exp oa3 {} true",
        "exp sw2 false",
        "exp sw2 true",
    ] {
        let case = cases()
            .into_iter()
            .find(|c| c["name"].as_str().unwrap().eq_ignore_ascii_case(name))
            .unwrap();
        let mut args = case["args"].as_array().cloned().unwrap();
        args[0] = strip(&args[0]);
        let rust = run("brunoToPostman", &args).unwrap();
        assert_eq!(
            first_diff(&strip(&rust), &case["result"], "$"),
            None,
            "{name}"
        );
    }
}

#[test]
fn postman_export_variable_order_with_uids_matches_js() {
    check("exp oa3");
    check("exp sw2");
}
