//! B24: mock responses from an API spec, after
//! `@usebruno/mock-server`'s mock-spec-routes tests.
use super::spec::{build, convert_path, parse_and_validate, schema_to_example};
use serde_json::{json, Value};

fn body(v: &super::file::HttpRoute) -> Value {
    serde_json::from_str(&v.response.content).unwrap()
}

#[test]
fn converts_openapi_path_params_to_route_params() {
    assert_eq!(
        convert_path("/users/{userId}/pets/{petId}"),
        "/users/:userId/pets/:petId"
    );
    assert_eq!(convert_path("pets/"), "/pets");
    assert_eq!(convert_path("//a//b"), "/a/b");
    assert_eq!(convert_path(""), "/");
}

#[test]
fn builds_records_from_paths_with_a_suffix_per_status() {
    let spec = json!({"openapi":"3.1.0","paths":{"/auth/login":{"post":{
        "summary":"Login and get access token",
        "responses":{"401":{"description":"Unauthorized"},"200":{"description":"Authenticated successfully"}}}}}});
    let routes = build(&spec, false);
    assert_eq!(routes.len(), 2);
    assert_eq!(
        routes[0].name,
        "Login and get access token (200 Authenticated successfully)"
    );
    assert_eq!(routes[0].response.status, 200);
    assert_eq!(
        routes[1].name,
        "Login and get access token (401 Unauthorized)"
    );
    assert_eq!(routes[1].request.url, "/auth/login");
    assert_eq!(routes[1].request.method, "POST");
    let one = build(
        &json!({"openapi":"3.0.0","paths":{"/pets":{"get":{"summary":"List pets","responses":{"200":{"description":"OK","content":{"application/json":{"schema":{"type":"object"}}}}}}}}}),
        true,
    );
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].name, "List pets");
    assert!(one[0].rules.conditions.is_empty());
    assert_eq!(one[0].response.status_text, "OK");
    // No summary or operationId: method and route.
    let plain = build(
        &json!({"openapi":"3.0.0","paths":{"/x/{id}":{"delete":{"responses":{"204":{}}}}}}),
        false,
    );
    assert_eq!(plain[0].name, "DELETE /x/:id");
    assert_eq!(plain[0].response.status_text, "OK");
}

#[test]
fn schema_bodies_only_when_generating() {
    let spec = json!({"openapi":"3.1.0",
        "components":{"schemas":{"Product":{"type":"object","properties":{
            "id":{"type":"string","format":"uuid","example":"eda5"},
            "name":{"type":"string","example":"Worry Management"},
            "stock":{"type":"integer"},"price":{"type":"number","minimum":2.5},
            "ok":{"type":"boolean"},"tag":{"type":"string"},"uid":{"type":"string","format":"uuid"}}}}},
        "paths":{"/products":{"get":{"summary":"List products","responses":{"200":{"content":{"application/json":{
            "schema":{"type":"array","items":{"$ref":"#/components/schemas/Product"}}}}}}}}}});
    assert_eq!(build(&spec, false)[0].response.content, "{}");
    let generated = body(&build(&spec, true)[0]);
    let items = generated.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["name"], "Worry Management");
    assert_eq!(items[0]["stock"], 1);
    assert_eq!(items[0]["price"], 2.5);
    assert_eq!(items[0]["ok"], true);
    assert_eq!(items[0]["tag"], "string");
    assert_eq!(items[0]["uid"], "00000000-0000-4000-8000-000000000000");
    // Keys keep the spec's order, as JSON.stringify does.
    let keys: Vec<&String> = items[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "name", "stock", "price", "ok", "tag", "uid"]);
}

#[test]
fn swagger_examples_media_types_and_definitions() {
    let swagger = |response: Value| {
        let mut ok = json!({"description":"OK"});
        for (k, v) in response.as_object().unwrap() {
            ok[k] = v.clone();
        }
        json!({"swagger":"2.0","info":{"title":"Pets","version":"1"},
            "definitions":{"Pet":{"type":"object","properties":{"name":{"type":"string","example":"Rex"}}}},
            "paths":{"/pets":{"get":{"responses":{"200": ok}}}}})
    };
    let r = build(
        &swagger(json!({"examples":{"application/json":{"name":"Fido"}}})),
        false,
    );
    assert_eq!(body(&r[0]), json!({"name":"Fido"}));
    let r = build(
        &swagger(json!({"examples":{"application/xml":"<pet><name>Fido</name></pet>"}})),
        false,
    );
    assert_eq!(r[0].response.content, "<pet><name>Fido</name></pet>");
    assert_eq!(r[0].response.body_type, "text");
    assert_eq!(r[0].response.headers[0].value, "application/xml");
    let r = build(&swagger(json!({})), false);
    assert_eq!(r[0].response.content, "{}");
    assert_eq!(r[0].response.headers[0].value, "application/json");
    let r = build(
        &swagger(json!({"schema":{"type":"array","items":{"$ref":"#/definitions/Pet"}}})),
        true,
    );
    assert_eq!(body(&r[0]), json!([{"name":"Rex"},{"name":"Rex"}]));
}

#[test]
fn json_media_types() {
    let response = |content: Value| {
        build(&json!({"openapi":"3.0.0","paths":{"/status":{"get":{"responses":{"200":{"content":content}}}}}}), true)
            .remove(0)
            .response
    };
    let r = response(json!({"application/problem+json":{"example":{"title":"Not found"}}}));
    assert_eq!(r.headers[0].value, "application/problem+json");
    assert_eq!(
        serde_json::from_str::<Value>(&r.content).unwrap(),
        json!({"title":"Not found"})
    );
    let r = response(json!({"application/json":{"example":"ready"}}));
    assert_eq!(
        serde_json::from_str::<Value>(&r.content).unwrap(),
        json!("ready")
    );
    let r = response(json!({"application/json":{"example":"{\"id\": 1}"}}));
    assert_eq!(r.content, "{\"id\": 1}");
    let r = response(json!({"application/json":{"schema":{"type":"string","example":"ok"}}}));
    assert_eq!(
        serde_json::from_str::<Value>(&r.content).unwrap(),
        json!("ok")
    );
    // The first of `examples` is used.
    let r = response(
        json!({"application/json":{"examples":{"a":{"value":{"n":1}},"b":{"value":{"n":2}}}}}),
    );
    assert_eq!(
        serde_json::from_str::<Value>(&r.content).unwrap(),
        json!({"n":1})
    );
}

#[test]
fn swagger_produces_for_schema_only_responses() {
    let routes = build(
        &json!({"swagger":"2.0","info":{"title":"Pets","version":"1"},"produces":["application/xml"],
            "paths":{"/pets":{
                "get":{"produces":["application/vnd.api+json"],"responses":{"200":{"description":"OK","schema":{"type":"object","properties":{"id":{"type":"integer","example":1}}}}}},
                "post":{"responses":{"201":{"description":"Created","schema":{"type":"object","properties":{"id":{"type":"integer","example":2}}}}}}}}}),
        true,
    );
    let by = |m: &str| routes.iter().find(|r| r.request.method == m).unwrap();
    assert_eq!(
        by("GET").response.headers[0].value,
        "application/vnd.api+json"
    );
    assert_eq!(body(by("GET")), json!({"id":1}));
    assert_eq!(by("POST").response.headers[0].value, "application/json");
    assert_eq!(body(by("POST")), json!({"id":2}));
}

#[test]
fn refs_cycles_all_of_and_one_of() {
    let spec = json!({"components":{"schemas":{
        "Node":{"type":"object","properties":{"next":{"$ref":"#/components/schemas/Node"},"v":{"type":"integer","minimum":3.2}}},
        "A":{"properties":{"a":{"type":"string","example":"x"}}},
        "B":{"properties":{"b":{"type":"boolean"}}}}}});
    let node = schema_to_example(&json!({"$ref":"#/components/schemas/Node"}), &spec).unwrap();
    assert_eq!(node, json!({"next": null, "v": 4}));
    let all = schema_to_example(
        &json!({"allOf":[{"$ref":"#/components/schemas/A"},{"$ref":"#/components/schemas/B"}]}),
        &spec,
    )
    .unwrap();
    assert_eq!(all, json!({"a":"x","b":true}));
    let one = schema_to_example(
        &json!({"oneOf":[{"type":"string","enum":["first","second"]},{"type":"integer"}]}),
        &spec,
    )
    .unwrap();
    assert_eq!(one, json!("first"));
}

#[test]
fn parse_and_validate_follows_bruno() {
    assert!(parse_and_validate("openapi: 3.0.0\ninfo: {title: t}\npaths:\n  /a: {}\n").is_ok());
    let msg = |t: &str| parse_and_validate(t).unwrap_err().to_string();
    assert_eq!(
        msg("openapi: 3.0.0\npaths: {/a: {}}\n"),
        "API spec must have an openapi or swagger version and an info object."
    );
    assert_eq!(
        msg("openapi: 3.0.0\ninfo: {}\npaths: {}\n"),
        "API spec does not define any paths."
    );
    assert!(msg("a: [").starts_with("API spec is not valid YAML or JSON: "));
}

/// Run `body` on a 2 MiB thread (the spec reader's), failing after `secs`.
fn on_reader_stack<T: Send + 'static>(secs: u64, body: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let _ = tx.send(body());
        })
        .unwrap();
    rx.recv_timeout(crate::test_time::scaled(std::time::Duration::from_secs(
        secs,
    )))
    .expect("finished in time")
}

fn one_schema(schemas: serde_json::Map<String, Value>) -> Value {
    json!({"openapi":"3.0.0","info":{"title":"t","version":"1"},
        "components":{"schemas": schemas},
        "paths":{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/S0"}}}}}}}}})
}

/// A 200k `$ref` chain fails as Bruno's generator does (its RangeError),
/// without overflowing the stack.
#[test]
fn a_200k_ref_chain_fails_with_bruno_error() {
    let mut schemas = serde_json::Map::new();
    for i in 0..200_000 {
        schemas.insert(
            format!("S{i}"),
            json!({"$ref": format!("#/components/schemas/S{}", i + 1)}),
        );
    }
    schemas.insert("S200000".into(), json!({"type": "integer"}));
    let spec = one_schema(schemas);
    let error = on_reader_stack(120, move || {
        super::spec::generate(&spec, true).map(|r| r.len())
    });
    assert_eq!(error.unwrap_err().to_string(), super::spec::TOO_DEEP);
}

/// `allOf` nested without end fails the same way.
#[test]
fn deeply_nested_all_of_fails_without_overflowing() {
    let mut schemas = serde_json::Map::new();
    for i in 0..5_000 {
        schemas.insert(
            format!("S{i}"),
            json!({"allOf": [{"$ref": format!("#/components/schemas/S{}", i + 1)}]}),
        );
    }
    schemas.insert("S5000".into(), json!({"type": "integer"}));
    let spec = one_schema(schemas);
    let error = on_reader_stack(120, move || {
        super::spec::generate(&spec, true).map(|r| r.len())
    });
    assert_eq!(error.unwrap_err().to_string(), super::spec::TOO_DEEP);
}

/// Schemas that fan out (ten properties, each the next schema, eight
/// levels: 10^8 values) stop at the budget with an error, quickly.
#[test]
fn wide_fan_out_stops_at_the_budget() {
    let mut schemas = serde_json::Map::new();
    for i in 0..10 {
        let props: serde_json::Map<String, Value> = (0..10)
            .map(|p| {
                (
                    format!("p{p}"),
                    json!({"$ref": format!("#/components/schemas/S{}", i + 1)}),
                )
            })
            .collect();
        schemas.insert(
            format!("S{i}"),
            json!({"type": "object", "properties": props}),
        );
    }
    schemas.insert("S10".into(), json!({"type": "integer"}));
    let spec = one_schema(schemas);
    let error = on_reader_stack(120, move || {
        super::spec::generate(&spec, true).map(|r| r.len())
    });
    assert_eq!(error.unwrap_err().to_string(), super::spec::TOO_LARGE);
}

/// Many responses that each copy one big example stop at the output cap.
#[test]
fn big_examples_copied_by_many_schemas_stop_at_the_budget() {
    let big: Vec<Value> = (0..20_000)
        .map(|i| json!({"n": i, "s": "x".repeat(20)}))
        .collect();
    let mut schemas = serde_json::Map::new();
    schemas.insert("Big".into(), json!({"type": "array", "example": big}));
    let mut paths = serde_json::Map::new();
    for i in 0..400 {
        paths.insert(
            format!("/p{i}"),
            json!({"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Big"}}}}}}}),
        );
    }
    let spec = json!({"openapi":"3.0.0","info":{"title":"t"},"components":{"schemas":schemas},"paths":paths});
    let error = on_reader_stack(120, move || {
        super::spec::generate(&spec, true).map(|r| r.len())
    });
    assert_eq!(error.unwrap_err().to_string(), super::spec::TOO_LARGE);
}

/// A YAML spec whose schemas are aliases of one another (each level ten
/// of the one below) generates; with more levels the YAML reader refuses
/// it, and under the reader's limit the generator's budget holds.
#[test]
fn yaml_aliased_schemas_generate_within_the_budget() {
    let aliased = |levels: usize| {
        let mut yaml =
            String::from("openapi: 3.0.0\ninfo: {title: t}\nx:\n  l0: &l0 {type: integer}\n");
        for i in 1..=levels {
            let p = i - 1;
            let props: Vec<String> = (0..10).map(|k| format!("p{k}: *l{p}")).collect();
            yaml.push_str(&format!(
                "  l{i}: &l{i} {{type: object, properties: {{{}}}}}\n",
                props.join(", ")
            ));
        }
        yaml.push_str(&format!("paths:\n  /a:\n    get:\n      responses:\n        '200':\n          description: ok\n          content:\n            application/json:\n              schema: {{type: array, minItems: 5, items: *l{levels}}}\n"));
        yaml
    };
    let yaml = aliased(3);
    let routes = on_reader_stack(120, move || {
        parse_and_validate(&yaml).and_then(|spec| super::spec::generate(&spec, true))
    })
    .unwrap();
    let body: Value = serde_json::from_str(&routes[0].response.content).unwrap();
    assert_eq!(body[4]["p9"]["p0"]["p3"], json!(1));
    for levels in 4..7 {
        let yaml = aliased(levels);
        let result = on_reader_stack(120, move || {
            parse_and_validate(&yaml).and_then(|spec| super::spec::generate(&spec, true))
        });
        let error = result.unwrap_err().to_string();
        assert!(
            error == super::spec::TOO_LARGE || error.contains("repetition limit exceeded"),
            "{error}"
        );
    }
}

/// JavaScript's `Number` for status keys and `minItems`.
#[test]
fn js_number_reads_like_javascript() {
    use super::spec::js_number;
    assert_eq!(js_number("0x1F4"), 500.);
    assert_eq!(js_number("0X1f4"), 500.);
    assert_eq!(js_number("0b11"), 3.);
    assert_eq!(js_number("0o17"), 15.);
    assert_eq!(js_number(" 1e2 "), 100.);
    assert_eq!(js_number(""), 0.);
    assert_eq!(js_number(".5"), 0.5);
    assert_eq!(js_number("Infinity"), f64::INFINITY);
    for nan in [
        "inf", "nan", "-0x10", "0x", "1e", "2XX", "1_0", "infinity", "0x1G",
    ] {
        assert!(js_number(nan).is_nan(), "{nan}");
    }
    let spec = json!({"openapi":"3.0.0","info":{},"paths":{"/c":{"get":{"responses":{
        "0x1F4":{"description":"hex"},"404":{"description":"nf"}}}}}});
    let routes = build(&spec, true);
    let statuses: Vec<i64> = routes.iter().map(|r| r.response.status).collect();
    assert_eq!(statuses, [404, 500]);
}

/// `minItems` as a string or other value, and `properties` as a string or
/// an array, follow JavaScript (Math.max, Object.entries).
#[test]
fn odd_min_items_and_properties_follow_javascript() {
    let spec = json!({});
    let ex = |s: Value| schema_to_example(&s, &spec).unwrap();
    let items = json!({"type": "integer"});
    assert_eq!(
        ex(json!({"type":"array","minItems":"3","items":items})),
        json!([1, 1, 1])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":"0","items":items})),
        json!([1])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":"abc","items":items})),
        json!([])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":true,"items":items})),
        json!([1])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":["4"],"items":items})),
        json!([1, 1, 1, 1])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":{},"items":items})),
        json!([])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":-3,"items":items})),
        json!([1])
    );
    assert_eq!(
        ex(json!({"type":"array","minItems":"0x10","items":items})),
        json!([1, 1, 1, 1, 1])
    );
    assert_eq!(
        ex(json!({"properties":"ab"})),
        json!({"0": null, "1": null})
    );
    assert_eq!(
        ex(json!({"type":"object","properties":[{"type":"boolean"},{"type":"string"}]})),
        json!({"0": true, "1": "string"})
    );
    assert_eq!(ex(json!({"type":"object","properties":5})), json!({}));
    // allOf spreads a string's or an array's properties too.
    assert_eq!(
        ex(json!({"allOf":[{"properties":"x"},{"properties":{"k":{"type":"boolean"}}}]})),
        json!({"0": null, "k": true})
    );
}
