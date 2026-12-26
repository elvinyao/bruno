//! B17: route paths, route maps and demo requests against the JS
//! functions (testdata/route_cases.json from tools/mock-goldens) and
//! mock-server-path-params.test.js.
use super::file::{Condition, HttpRoute, MockRequest, Route, Rules};
use super::routes::*;
use super::rules::{evaluate_candidates, Candidate, Context};
use serde_json::Value;

fn cases() -> Value {
    serde_json::from_str(include_str!("testdata/route_cases.json")).expect("valid fixture")
}

#[test]
fn route_paths_match_extract_mock_route_path() {
    let data = cases();
    for case in data["routes"].as_array().unwrap() {
        let input = case[0].as_str().unwrap();
        assert_eq!(route_path(input), case[1].as_str().unwrap(), "{input:?}");
    }
}

fn rules_of(value: &Value) -> Rules {
    Rules {
        any: false,
        conditions: value["conditions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| Condition {
                target: c["target"].as_str().unwrap().into(),
                key: c["key"].as_str().unwrap().into(),
                operator: c["operator"].as_str().unwrap().into(),
                value: c["value"].as_str().unwrap().into(),
            })
            .collect(),
    }
}

#[test]
fn demo_requests_match_build_demo_request_from_rules() {
    let data = cases();
    let rules: Vec<Rules> = data["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(rules_of)
        .collect();
    let urls = [
        "https://api.x.com/users/{{id}}/posts/{{slug}}",
        "/users/{{id}}/posts/:slug",
    ];
    let demos = data["demos"].as_array().unwrap();
    let tries = data["tries"].as_array().unwrap();
    let mut i = 0;
    for url in urls {
        for set in &rules {
            let request = MockRequest {
                url: url.into(),
                method: "post".into(),
                ..Default::default()
            };
            let demo = demo_request(&request, set);
            let want = &demos[i];
            let pairs = |v: &Value| -> Vec<(String, String)> {
                v.as_array()
                    .unwrap()
                    .iter()
                    .map(|p| {
                        (
                            p["name"].as_str().unwrap().into(),
                            p["value"].as_str().unwrap().into(),
                        )
                    })
                    .collect()
            };
            assert_eq!(demo.url, want["url"].as_str().unwrap(), "case {i}");
            assert_eq!(demo.method, want["method"].as_str().unwrap());
            assert_eq!(demo.headers, pairs(&want["headers"]), "case {i}");
            assert_eq!(demo.params, pairs(&want["params"]), "case {i}");
            assert_eq!(demo.path_params, pairs(&want["pathParams"]), "case {i}");
            assert_eq!(
                demo.body.as_deref(),
                want["body"]["content"].as_str(),
                "case {i}"
            );
            let sent = try_request(4010, &demo);
            let want_try = &tries[i];
            assert_eq!(sent.url, want_try["url"].as_str().unwrap(), "case {i}");
            let headers: Vec<(String, String)> = want_try["headers"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().into()))
                .collect();
            assert_eq!(sent.headers, headers, "case {i}");
            let body = match &want_try["body"] {
                Value::Null => None,
                v => Some(v.to_string()),
            };
            assert_eq!(sent.body, body, "case {i}");
            i += 1;
        }
    }
    assert_eq!(i, demos.len());
}

fn candidate(uid: &str) -> Candidate {
    Candidate {
        response_uid: uid.into(),
        response_name: uid.into(),
        rules: Rules::default(),
        response: Served {
            status: 200,
            status_text: String::new(),
            headers: vec![],
            body_type: "json".into(),
            content: String::new(),
        },
    }
}

fn map(entries: &[(&str, &str)]) -> RouteMap {
    entries
        .iter()
        .map(|(k, uid)| ((*k).to_owned(), vec![candidate(uid)]))
        .collect()
}

fn uids(found: &[RouteMatch<'_>]) -> Vec<String> {
    found
        .iter()
        .map(|m| m.candidates[0].response_uid.clone())
        .collect()
}

#[test]
fn routes_are_found_as_find_route_matches_finds_them() {
    let routes = map(&[
        ("GET /todos/:id", "todo"),
        ("GET /todos/:id/items/:itemId", "item"),
        ("POST /todos/:id", "post"),
    ]);
    let found = find_matches(&routes, "GET", "/todos/1");
    assert_eq!(uids(&found), ["todo"]);
    assert_eq!(found[0].params.get("id").map(String::as_str), Some("1"));
    let found = find_matches(&routes, "GET", "/todos/1/items/2");
    assert_eq!(found[0].params.get("itemId").map(String::as_str), Some("2"));
    // Decoded values; malformed ones stay raw.
    let found = find_matches(&routes, "GET", "/todos/a%20b");
    assert_eq!(found[0].params["id"], "a b");
    let found = find_matches(&routes, "GET", "/todos/%E0%A4%A");
    assert_eq!(found[0].params["id"], "%E0%A4%A");
    assert!(find_matches(&routes, "DELETE", "/todos/1").is_empty());
    assert!(find_matches(&routes, "GET", "/users/1").is_empty());
    // Exact beats parameterized.
    let routes = map(&[("GET /users/:id", "user"), ("GET /users/me", "me")]);
    let found = find_matches(&routes, "GET", "/users/me");
    assert_eq!(uids(&found), ["me"]);
    assert!(found[0].params.is_empty());
    // The earliest static segment wins, whatever the order.
    let routes = map(&[
        ("GET /:resource/:id", "generic"),
        ("GET /users/:id", "user"),
        ("GET /:resource/42", "answer"),
    ]);
    assert_eq!(uids(&find_matches(&routes, "GET", "/users/42")), ["user"]);
    // Same shape: every route, with its own param names.
    let routes = map(&[
        ("GET /users/:id", "by-id"),
        ("GET /users/:userId", "by-user-id"),
    ]);
    let found = find_matches(&routes, "GET", "/users/5");
    assert_eq!(uids(&found), ["by-id", "by-user-id"]);
    assert_eq!(found[1].params["userId"], "5");
}

#[test]
fn path_rules_see_their_own_route_param_names() {
    let mut vip = candidate("vip");
    vip.rules = Rules {
        any: false,
        conditions: vec![Condition {
            target: "path".into(),
            key: "userId".into(),
            operator: "eq".into(),
            value: "5".into(),
        }],
    };
    let routes: RouteMap = vec![
        ("GET /users/:id".into(), vec![candidate("fallback")]),
        ("GET /users/:userId".into(), vec![vip]),
    ];
    let pick = |path: &str| {
        let found = find_matches(&routes, "GET", path);
        let contexts: Vec<Context> = found
            .iter()
            .map(|m| Context {
                path: m.params.clone(),
                ..Default::default()
            })
            .collect();
        let entries: Vec<(&Candidate, &Context)> = found
            .iter()
            .zip(&contexts)
            .flat_map(|(m, c)| m.candidates.iter().map(move |x| (x, c)))
            .collect();
        let (selected, trace) = evaluate_candidates(&entries);
        (selected.map(|s| s.response_uid.clone()), trace)
    };
    let (selected, trace) = pick("/users/5");
    assert_eq!(selected.as_deref(), Some("vip"));
    assert_eq!(trace.selection_reason, Some("specific_rules"));
    let (selected, trace) = pick("/users/7");
    assert_eq!(selected.as_deref(), Some("fallback"));
    let condition = &trace.candidates[1].conditions[0];
    assert_eq!(condition.key, "userId");
    assert_eq!(condition.actual, Some(Value::String("7".into())));
    assert!(!condition.pass);
}

fn route(name: &str, method: &str, url: &str, status: i64) -> HttpRoute {
    let mut r = HttpRoute {
        uid: format!("u-{name}"),
        name: name.into(),
        ..Default::default()
    };
    r.request.method = method.into();
    r.request.url = url.into();
    r.response.status = status;
    r
}

#[test]
fn the_route_table_groups_sorts_and_finds_the_default() {
    let mut ruled = route("Ruled", "get", "/b", 200);
    ruled.rules.conditions.push(Condition {
        target: "header".into(),
        key: "x".into(),
        operator: "eq".into(),
        value: "1".into(),
    });
    let routes = vec![
        Route::Http(ruled),
        Route::Http(route("Plain", "GET", "https://h/b/", 404)),
        Route::Http(route("Other", "POST", "/a", 200)),
        Route::Unsupported {
            uid: "x".into(),
            name: "Socket".into(),
            raw: serde_yaml_ng::Value::Null,
        },
    ];
    let table = route_table(&routes);
    let keys: Vec<String> = table
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(keys, ["GET /b", "POST /a"]);
    assert_eq!(table[0].response_count, 2);
    assert_eq!(table[0].default_response.as_deref(), Some("Plain"));
    let served = route_map(&routes);
    assert_eq!(count_responses(&served), 3);
    assert_eq!(served[0].0, "GET /b");
    assert_eq!(route_key(routes[0].http().unwrap()), "GET /b::200");
    assert_eq!(path_param_names("/users/:id/x/:id/:slug"), ["id", "slug"]);
}

#[test]
fn syncing_examples_overwrites_matches_and_keeps_the_rest() {
    let mut origin = serde_yaml_ng::Mapping::new();
    origin.insert("type".into(), "opencollection".into());
    origin.insert("request".into(), "/c/get.bru".into());
    origin.insert("example".into(), "Found".into());
    let mut copied = route("Found (mock)", "GET", "/users/:id", 200);
    copied.origin = Some(origin.clone());
    copied.rules.conditions.push(Condition {
        target: "header".into(),
        key: "x".into(),
        operator: "eq".into(),
        value: "1".into(),
    });
    copied.docs = Some("kept".into());
    let custom = route("Custom", "GET", "/custom", 200);
    let existing = vec![Route::Http(copied.clone()), Route::Http(custom.clone())];
    let mut fresh = route("Found (mock)", "GET", "/users/:id", 201);
    fresh.uid.clear();
    fresh.origin = Some(origin);
    fresh.response.content = "new".into();
    let added = {
        let mut r = route("New (mock)", "POST", "/users", 201);
        r.uid.clear();
        r
    };
    let merged = merge(&existing, vec![fresh, added], false);
    assert_eq!(merged.len(), 3);
    let first = merged[0].http().unwrap();
    assert_eq!(first.uid, copied.uid);
    assert_eq!(first.rules, copied.rules);
    assert_eq!(first.response.content, "new");
    assert_eq!(first.docs.as_deref(), Some("kept"));
    assert_eq!(merged[1].http().unwrap(), &custom);
    assert_eq!(merged[2].name(), "New (mock)");
    // A spec sync keeps the existing names.
    let mut renamed = route("Spec name", "GET", "/custom", 200);
    renamed.uid.clear();
    let merged = merge(&existing, vec![renamed], true);
    assert_eq!(merged[1].name(), "Custom");
}

#[test]
fn an_example_becomes_a_mock_response() {
    let mut request = bruno_files::Request {
        url: "{{host}}/users/{{id}}?x=1".into(),
        method: "get".into(),
        ..Default::default()
    };
    request.headers.push(bruno_files::Field {
        name: "Accept".into(),
        value: "application/json".into(),
        ..Default::default()
    });
    let example = bruno_files::Example {
        name: "Found".into(),
        description: "A user".into(),
        request: request.clone(),
        response: Some(bruno_files::ExampleResponse {
            status: Some("200".into()),
            status_text: Some("OK".into()),
            headers: vec![],
            body: Some(bruno_files::ExampleBody {
                kind: "json".into(),
                content: Some("{\"id\":1}".into()),
            }),
        }),
        error: None,
        source: None,
    };
    let path = std::path::Path::new("/c/get.bru");
    let route = from_example(&example, Some(path), Some(&request));
    assert_eq!(route.name, "Found (mock)");
    assert_eq!(route.request.url, "/users/:id");
    assert_eq!(route.request.method, "GET");
    assert_eq!(route.request.headers[0].name, "Accept");
    assert_eq!(route.response.status, 200);
    assert_eq!(route.response.status_text, "OK");
    assert_eq!(route.response.content, "{\"id\":1}");
    let origin = route.origin.unwrap();
    assert_eq!(
        origin.get("request").and_then(|v| v.as_str()),
        Some("/c/get.bru")
    );
    assert_eq!(
        origin.get("example").and_then(|v| v.as_str()),
        Some("Found")
    );
}
