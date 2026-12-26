//! Cases from bruno-electron tests/ipc/openapi-sync-merge.spec.js and
//! openapi-sync-preserve-values.spec.js, with the same inputs and the
//! results the JS asserts.
use super::engine::declared_body;
use super::merge::*;
use serde_json::{json, Value};

fn declared_spec(media: &str, schema: Value, components: Value) -> Value {
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Pets", "version": "1"},
        "paths": {"/pets": {"post": {"requestBody": {"content": {media: {"schema": schema}}}}}},
        "components": components
    })
}

fn merge_with(user: Value, spec: Value, schema: Option<Value>, components: Value) -> Value {
    let doc = schema.map(|s| declared_spec("application/json", s, components));
    let declared = doc.as_ref().and_then(|d| declared_body(d, "POST", "/pets"));
    merge_json_values(&user, &spec, true, declared.as_ref(), false, false)
}

fn merge(user: Value, spec: Value) -> Value {
    merge_with(user, spec, None, json!({}))
}

fn object(properties: Value) -> Value {
    json!({"type": "object", "properties": properties})
}

fn string() -> Value {
    json!({"type": "string"})
}

fn parse(text: &str) -> Value {
    js_parse(text).expect("valid JSON")
}

// mask / unmask

#[test]
fn masks_bare_and_in_string_variables_and_round_trips() {
    let (masked, vars) = mask(
        "{\"id\": {{userId}}, \"auth\": \"Bearer {{token}}\"}",
        "BRUNO_VAR",
    );
    assert_eq!(vars, vec!["{{userId}}", "{{token}}"]);
    let parsed = parse(&masked);
    assert!(parsed["auth"].as_str().unwrap().starts_with("Bearer "));
    let out = unmask(&js_json(&parsed, 2), &vars, "BRUNO_VAR");
    assert!(out.contains("\"id\": {{userId}}"), "{out}");
    assert!(out.contains("\"Bearer {{token}}\""), "{out}");
}

#[test]
fn mask_handles_a_string_ending_in_a_backslash() {
    let (masked, vars) = mask(r#"{"path": "C:\\", "id": {{userId}}}"#, "BRUNO_VAR");
    assert!(js_parse(&masked).is_some());
    assert_eq!(vars, vec!["{{userId}}"]);
}

#[test]
fn mask_keeps_keys_whole_strings_and_sentinel_lookalikes() {
    for (src, want) in [
        ("{\"tok\": \"{{token}}\"}", "\"{{token}}\""),
        ("{\"{{dynKey}}\": \"v\"}", "\"{{dynKey}}\""),
        (
            "{\"msg\": \"__BRUNO_VAR_0__ and __BRUNO_VAR_S_0__ literal\", \"id\": {{userId}}}",
            "__BRUNO_VAR_0__ and __BRUNO_VAR_S_0__ literal",
        ),
    ] {
        let (masked, vars) = mask(src, "BRUNO_VAR");
        let out = unmask(&js_json(&parse(&masked), 2), &vars, "BRUNO_VAR");
        assert!(out.contains(want), "{out}");
    }
}

// mergeJsonValues

#[test]
fn json_values_keep_user_values_add_and_drop_keys() {
    assert_eq!(
        merge(json!({"id": 10}), json!({"id": 0})),
        json!({"id": 10})
    );
    assert_eq!(
        merge(json!({"id": 10}), json!({"id": 0, "name": ""})),
        json!({"id": 10, "name": ""})
    );
    assert_eq!(
        merge(json!({"id": 10, "old": "x"}), json!({"id": 0})),
        json!({"id": 10})
    );
    assert_eq!(
        merge(
            json!({"addr": {"city": "NYC", "zip": "1"}}),
            json!({"addr": {"city": "", "country": ""}})
        ),
        json!({"addr": {"city": "NYC", "country": ""}})
    );
    assert_eq!(
        merge(
            json!({"items": [{"id": 1, "gone": true}, {"id": 2, "gone": true}]}),
            json!({"items": [{"id": 0, "qty": 0}]})
        ),
        json!({"items": [{"id": 1, "qty": 0}, {"id": 2, "qty": 0}]})
    );
    assert_eq!(
        merge(json!({"items": []}), json!({"items": [{"id": 0}]})),
        json!({"items": [{"id": 0}]})
    );
    assert_eq!(
        merge(json!({"tags": [1, 2, 3]}), json!({"tags": [0]})),
        json!({"tags": [1, 2, 3]})
    );
    assert_eq!(
        merge_json_values(
            &json!({"id": 10}),
            &json!({"id": 0, "name": ""}),
            false,
            None,
            false,
            false
        ),
        json!({"id": 0, "name": ""})
    );
}

#[test]
fn json_values_keep_fields_another_one_of_alternative_declares() {
    let schema = json!({"oneOf": [
        object(json!({"type": string(), "repoId": {"type": "integer"}})),
        object(json!({"type": string(), "projectId": {"type": "integer"}}))
    ]});
    assert_eq!(
        merge_with(
            json!({"type": "gitlab", "projectId": 987654, "debug": true}),
            json!({"type": ""}),
            Some(schema),
            json!({})
        ),
        json!({"type": "gitlab", "projectId": 987654})
    );
}

#[test]
fn json_values_keep_declared_fields_of_objects_the_example_leaves_out() {
    let schema =
        object(json!({"id": {"type": "integer"}, "owner": object(json!({"name": string()}))}));
    assert_eq!(
        merge_with(
            json!({"id": 7, "owner": {"name": "Ann", "debug": true}}),
            json!({"id": 0}),
            Some(schema),
            json!({})
        ),
        json!({"id": 7, "owner": {"name": "Ann"}})
    );
    let schema = object(json!({"payment": {"oneOf": [object(json!({"iban": string()}))]}}));
    assert_eq!(
        merge_with(
            json!({"payment": {"iban": "DE", "note": "mine"}}),
            json!({"payment": ""}),
            Some(schema),
            json!({})
        ),
        json!({"payment": {"iban": "DE", "note": "mine"}})
    );
    let schema = object(
        json!({"list": {"type": "array", "items": object(json!({"a": {"type": "integer"}}))}}),
    );
    assert_eq!(
        merge_with(
            json!({"list": [{"a": 1, "note": "mine"}]}),
            json!({"list": []}),
            Some(schema),
            json!({})
        ),
        json!({"list": [{"a": 1, "note": "mine"}]})
    );
}

fn payment_components() -> Value {
    json!({"schemas": {
        "Card": object(json!({"kind": string(), "holder": string(), "cardNumber": string()})),
        "Iban": object(json!({"kind": string(), "holder": string(), "iban": string()}))
    }})
}

fn r(name: &str) -> Value {
    json!({"$ref": format!("#/components/schemas/{name}")})
}

fn card_merge(user: Value, schema: Value, example: Option<Value>) -> Value {
    let example = example.unwrap_or_else(|| json!({"kind": "", "holder": "", "cardNumber": ""}));
    merge_with(user, example, Some(schema), payment_components())
}

#[test]
fn json_values_follow_the_alternative_the_user_writes_for() {
    let one_of = json!({"oneOf": [r("Card"), r("Iban")]});
    assert_eq!(
        card_merge(
            json!({"holder": "Ann", "iban": "DE89"}),
            one_of.clone(),
            None
        ),
        json!({"kind": "", "holder": "Ann", "iban": "DE89"})
    );
    let mapped = json!({"oneOf": [r("Card"), r("Iban")], "discriminator": {"propertyName": "kind", "mapping": {"c": "#/components/schemas/Card", "i": "#/components/schemas/Iban"}}});
    assert_eq!(
        card_merge(json!({"kind": "i"}), mapped, None),
        json!({"kind": "i", "holder": ""})
    );
    let named = json!({"oneOf": [r("Card"), r("Iban")], "discriminator": {"propertyName": "kind"}});
    assert_eq!(
        card_merge(json!({"kind": "Iban"}), named, None),
        json!({"kind": "Iban", "holder": ""})
    );
    let allowed = json!({"oneOf": [
        object(json!({"kind": {"enum": ["card"]}, "cardNumber": string()})),
        object(json!({"kind": {"const": "iban"}, "iban": string()}))
    ], "discriminator": {"propertyName": "kind"}});
    assert_eq!(
        card_merge(
            json!({"kind": "iban"}),
            allowed,
            Some(json!({"kind": "", "cardNumber": ""}))
        ),
        json!({"kind": "iban"})
    );
    assert_eq!(
        card_merge(
            json!({"holder": "Ann"}),
            one_of,
            Some(json!({"kind": "", "holder": "", "iban": ""}))
        ),
        json!({"kind": "", "holder": "Ann", "iban": ""})
    );
    let shared = json!({"allOf": [object(json!({"currency": string()})), {"oneOf": [r("Card"), r("Iban")]}]});
    assert_eq!(
        card_merge(
            json!({"iban": "DE89"}),
            shared,
            Some(json!({"currency": "", "cardNumber": ""}))
        ),
        json!({"currency": "", "iban": "DE89"})
    );
    let items = object(
        json!({"payments": {"type": "array", "items": {"type": "object", "oneOf": [r("Card"), r("Iban")]}}}),
    );
    assert_eq!(
        card_merge(
            json!({"payments": [{"iban": "DE89"}, {"cardNumber": "4111"}]}),
            items,
            Some(json!({"payments": [{"cardNumber": ""}]}))
        ),
        json!({"payments": [{"iban": "DE89"}, {"cardNumber": "4111"}]})
    );
    let open =
        object(json!({"payments": {"type": "array", "items": {"oneOf": [r("Card"), r("Iban")]}}}));
    assert_eq!(
        card_merge(
            json!({"payments": []}),
            open,
            Some(json!({"payments": [{"cardNumber": ""}]}))
        ),
        json!({"payments": []})
    );
}

#[test]
fn json_values_with_an_empty_spec_object() {
    assert_eq!(
        merge(
            json!({"name": "Rex", "meta": {"campaign": "spring", "tags": {"a": 1}}}),
            json!({"name": "", "meta": {}})
        ),
        json!({"name": "Rex", "meta": {"campaign": "spring", "tags": {"a": 1}}})
    );
    let schema = object(
        json!({"id": {"type": "integer"}, "owner": {"allOf": [object(json!({"name": string()})), object(json!({"age": {"type": "integer"}}))]}}),
    );
    assert_eq!(
        merge_with(
            json!({"id": 7, "owner": {"name": "Ann", "age": 3, "debug": true}}),
            json!({"id": 0, "owner": {}}),
            Some(schema),
            json!({})
        ),
        json!({"id": 7, "owner": {"name": "Ann", "age": 3}})
    );
    let map = object(json!({"metadata": {"type": "object", "additionalProperties": string()}}));
    assert_eq!(
        merge_with(
            json!({"metadata": {"env": "prod", "team": {"name": "core"}}}),
            json!({"metadata": {}}),
            Some(map),
            json!({})
        ),
        json!({"metadata": {"env": "prod", "team": {"name": "core"}}})
    );
    assert_eq!(
        merge(json!({"name": "Rex", "age": 3}), json!({})),
        json!({"name": "Rex", "age": 3})
    );
    assert_eq!(
        merge(
            json!({"meta": null, "list": [1]}),
            json!({"meta": {}, "list": {}})
        ),
        json!({"meta": null, "list": [1]})
    );
    assert_eq!(
        merge_json_values(
            &json!({"meta": {"campaign": "spring"}}),
            &json!({"meta": {}}),
            false,
            None,
            false,
            false
        ),
        json!({"meta": {}})
    );
}

// mergeJsonBody

#[test]
fn json_body_merges_keeps_variables_and_falls_back() {
    let out = merge_json_body(
        Some(&json!({"mode": "json", "json": "{\"id\":10,\"old\":\"x\"}"})),
        Some(&json!({"mode": "json", "json": "{\"id\":0,\"name\":\"\"}"})),
        true,
        None,
        false,
    )
    .unwrap();
    assert_eq!(
        parse(out["json"].as_str().unwrap()),
        json!({"id": 10, "name": ""})
    );
    let out = merge_json_body(
        Some(&json!({"mode": "json", "json": "{\"id\": {{userId}}, \"tok\": \"Bearer {{t}}\"}"})),
        Some(&json!({"mode": "json", "json": "{\"id\": 0, \"tok\": \"\", \"extra\": 1}"})),
        true,
        None,
        false,
    )
    .unwrap();
    let text = out["json"].as_str().unwrap();
    assert_eq!(
        text,
        "{\n  \"id\": {{userId}},\n  \"tok\": \"Bearer {{t}}\",\n  \"extra\": 1\n}"
    );
    let out = merge_json_body(
        Some(&json!({"mode": "json", "json": "{ not valid json"})),
        Some(&json!({"mode": "json", "json": "{\"id\":0}"})),
        true,
        None,
        false,
    )
    .unwrap();
    assert_eq!(out["json"], "{ not valid json");
    let spec = json!({"mode": "json", "json": "{\"id\":0,\"name\":\"\"}"});
    assert_eq!(
        merge_json_body(
            Some(&json!({"mode": "json", "json": "{\"id\":10}"})),
            Some(&spec),
            false,
            None,
            false
        ),
        Some(spec.clone())
    );
    for empty in [Value::Null, json!("")] {
        assert_eq!(
            merge_json_body(
                Some(&json!({"mode": "json", "json": "{\"amount\": 5}"})),
                Some(&json!({"mode": "json", "json": empty})),
                true,
                None,
                false
            )
            .unwrap()["json"],
            "{\"amount\": 5}"
        );
        assert_eq!(
            merge_json_body(
                Some(&json!({"mode": "json", "json": empty})),
                Some(&spec),
                true,
                None,
                false
            ),
            Some(spec.clone())
        );
    }
}

#[test]
fn json_body_writes_numbers_as_javascript() {
    let out = merge_json_body(
        Some(&json!({"mode": "json", "json": "{\"a\": 1.0, \"b\": 2.5, \"c\": 1e2}"})),
        Some(&json!({"mode": "json", "json": "{\"a\":0,\"b\":0,\"c\":0}"})),
        true,
        None,
        false,
    )
    .unwrap();
    assert_eq!(
        out["json"],
        "{\n  \"a\": 1,\n  \"b\": 2.5,\n  \"c\": 100\n}"
    );
}

// mergeFieldListPreserving

fn fl(spec: Value, user: Value, preserve: bool, previous: Option<Value>) -> Vec<Value> {
    let prev: Option<Vec<&Value>> = previous
        .as_ref()
        .map(|p| p.as_array().unwrap().iter().collect());
    merge_field_list(
        Some(&spec),
        Some(&user),
        preserve,
        prev.as_deref(),
        KeyOf::Name,
        None,
        false,
    )
}

fn values(out: &[Value]) -> Vec<Value> {
    out.iter().map(|e| e["value"].clone()).collect()
}

fn enabled_values(out: &[Value]) -> Vec<Value> {
    out.iter()
        .filter(|e| e["enabled"] == true)
        .map(|e| e["value"].clone())
        .collect()
}

fn status(values: &[&str], enabled: Option<&str>) -> Value {
    Value::Array(
        values
            .iter()
            .map(|v| json!({"name": "status", "value": v, "type": "query", "enabled": Some(*v) == enabled}))
            .collect(),
    )
}

#[test]
fn field_lists_pair_by_name_and_keep_user_values() {
    assert_eq!(
        fl(
            json!([{"name": "q", "value": "", "enabled": true}]),
            json!([{"name": "q", "value": "hello", "enabled": false}]),
            true,
            None
        ),
        vec![json!({"name": "q", "value": "hello", "enabled": false})]
    );
    let out = fl(
        json!([{"name": "q", "value": ""}, {"name": "page", "value": "1"}]),
        json!([{"name": "q", "value": "hi"}]),
        true,
        None,
    );
    assert_eq!(
        out,
        vec![
            json!({"name": "q", "value": "hi"}),
            json!({"name": "page", "value": "1"})
        ]
    );
    let out = fl(
        json!([{"name": "q", "value": ""}]),
        json!([{"name": "q", "value": "hi"}, {"name": "gone", "value": "x"}]),
        true,
        None,
    );
    assert_eq!(out, vec![json!({"name": "q", "value": "hi"})]);
    let out = fl(
        json!([{"name": "X", "value": ""}, {"name": "X", "value": ""}]),
        json!([{"name": "X", "value": "a"}, {"name": "X", "value": "b"}]),
        true,
        None,
    );
    assert_eq!(values(&out), vec![json!("a"), json!("b")]);
    let spec = json!([{"name": "q", "value": ""}]);
    assert_eq!(
        fl(
            spec.clone(),
            json!([{"name": "q", "value": "hi"}]),
            false,
            None
        ),
        vec![spec[0].clone()]
    );
    let out = fl(
        json!([{"name": "q", "value": "", "enabled": true}]),
        json!([{"name": "q", "value": "hi"}]),
        true,
        None,
    );
    assert_eq!(out[0]["enabled"], true);
    let out = fl(
        json!([{"name": "id", "value": ""}]),
        json!([{"name": "id", "value": "1"}, {"name": "id", "value": "2"}]),
        true,
        None,
    );
    assert_eq!(values(&out), vec![json!("1")]);
    let limit =
        |v: &str, e: bool| json!({"name": "limit", "value": v, "type": "query", "enabled": e});
    let out = fl(
        json!([limit("", false)]),
        json!([limit("", false), limit("10", true)]),
        true,
        None,
    );
    assert_eq!(out, vec![limit("10", true)]);
    let out = fl(
        json!([{"name": "q", "value": ""}]),
        json!([null, {"name": "q", "value": "hi"}]),
        true,
        Some(json!([null, {"name": "q", "value": ""}])),
    );
    assert_eq!(out, vec![json!({"name": "q", "value": "hi"})]);
}

#[test]
fn field_lists_handle_enum_params_like_javascript() {
    let out = fl(
        status(&["archived", "available", "sold"], Some("archived")),
        status(&["available", "sold"], Some("sold")),
        true,
        None,
    );
    assert_eq!(enabled_values(&out), vec![json!("sold")]);
    let out = fl(
        status(&["desc", "asc"], None),
        status(&["asc", "desc"], Some("asc")),
        true,
        Some(status(&["asc", "desc"], None)),
    );
    assert_eq!(values(&out), vec![json!("desc"), json!("asc")]);
    assert_eq!(enabled_values(&out), vec![json!("asc")]);
    let out = fl(
        status(&["available", "pending"], None),
        status(&["available", "pending", "sold"], Some("sold")),
        true,
        Some(status(&["available", "pending", "sold"], None)),
    );
    assert_eq!(values(&out), vec![json!("available"), json!("pending")]);
    assert!(enabled_values(&out).is_empty());
    let out = fl(
        status(&["c", "d"], Some("d")),
        status(&["a", "b"], Some("a")),
        true,
        Some(status(&["a", "b"], None)),
    );
    assert_eq!(values(&out), vec![json!("c"), json!("d")]);
    assert_eq!(enabled_values(&out), vec![json!("d")]);
    let out = fl(
        status(&["archived", "available"], Some("archived")),
        status(&["available"], None),
        true,
        Some(status(&["available"], None)),
    );
    assert!(enabled_values(&out).is_empty());
    let out = fl(
        status(&["a", "b"], Some("b")),
        json!([{"name": "status", "value": "mine", "type": "query", "enabled": true}]),
        true,
        Some(json!([{"name": "status", "value": "", "type": "query"}])),
    );
    assert_eq!(values(&out), vec![json!("mine"), json!("b")]);
    assert_eq!(enabled_values(&out), vec![json!("mine")]);
    let out = fl(
        status(&["a", "b"], None),
        status(&["a", "b", "z"], Some("z")),
        true,
        Some(status(&["a", "b"], None)),
    );
    assert_eq!(values(&out), vec![json!("a"), json!("b")]);
    for (chosen, example) in [
        ("active", ""),
        ("inactive", ""),
        ("active", "inactive"),
        ("inactive", "active"),
        ("active", "active"),
    ] {
        let out = fl(
            status(&[example], None),
            status(&["active", "inactive"], Some(chosen)),
            true,
            Some(status(&["active", "inactive"], None)),
        );
        assert_eq!(
            out,
            vec![json!({"name": "status", "value": chosen, "type": "query", "enabled": true})],
            "{chosen} {example}"
        );
    }
    let out = fl(
        status(&["inactive"], None),
        status(&["active", "inactive"], None),
        true,
        Some(status(&["active", "inactive"], None)),
    );
    assert_eq!(
        out,
        vec![json!({"name": "status", "value": "inactive", "type": "query", "enabled": false})]
    );
}

#[test]
fn field_lists_keep_multipart_types_content_types_and_notes() {
    let out = fl(
        json!([{"name": "avatar", "type": "text", "value": ""}]),
        json!([{"name": "avatar", "type": "file", "value": ["/a/me.png"]}]),
        true,
        None,
    );
    assert_eq!(
        out,
        vec![json!({"name": "avatar", "type": "file", "value": ["/a/me.png"]})]
    );
    let out = fl(
        json!([{"name": "avatar", "type": "file", "value": []}]),
        json!([{"name": "avatar", "type": "text", "value": "abc"}]),
        true,
        Some(json!([{"name": "avatar", "type": "text", "value": ""}])),
    );
    assert_eq!(
        out,
        vec![json!({"name": "avatar", "type": "file", "value": []})]
    );
    let out = fl(
        json!([{"name": "doc", "type": "file", "value": []}]),
        json!([{"name": "doc", "type": "file", "value": ["/a.json"], "contentType": "application/json"}]),
        true,
        Some(json!([{"name": "doc", "type": "file", "value": []}])),
    );
    assert_eq!(
        out,
        vec![
            json!({"name": "doc", "type": "file", "value": ["/a.json"], "contentType": "application/json"})
        ]
    );
    let spec = json!([{"name": "q", "value": "", "description": ""}, {"name": "limit", "value": "", "description": "Page size"}]);
    let out = fl(
        spec.clone(),
        json!([{"name": "q", "value": "hi", "description": "my search"}, {"name": "limit", "value": "5", "description": "my note"}]),
        true,
        Some(spec),
    );
    let notes: Vec<(Value, Value)> = out
        .iter()
        .map(|e| (e["name"].clone(), e["description"].clone()))
        .collect();
    assert_eq!(
        notes,
        vec![
            (json!("q"), json!("my search")),
            (json!("limit"), json!("Page size"))
        ]
    );
    let annotations = json!([{"name": "deprecated"}]);
    let out = fl(
        json!([{"name": "avatar", "type": "file", "value": [], "description": ""}]),
        json!([{"name": "avatar", "type": "text", "value": "abc", "description": "mine", "annotations": annotations}]),
        true,
        Some(json!([{"name": "avatar", "type": "text", "value": ""}])),
    );
    assert_eq!(
        out,
        vec![
            json!({"name": "avatar", "type": "file", "value": [], "description": "mine", "annotations": annotations})
        ]
    );
}

// mergeAuth / mergeBody

#[test]
fn auth_merges_fields_of_the_same_mode_only() {
    let user = json!({"mode": "oauth2", "oauth2": {"scope": "read:pet", "callbackUrl": "{{cb}}", "clientSecret": "{{secret}}"}});
    let spec = json!({"mode": "oauth2", "oauth2": {"scope": "read:pets", "authorizationUrl": "https://x/v1"}});
    let out = merge_auth(Some(&user), Some(&spec), true).unwrap();
    assert_eq!(
        out["oauth2"],
        json!({"scope": "read:pet", "authorizationUrl": "https://x/v1", "callbackUrl": "{{cb}}", "clientSecret": "{{secret}}"})
    );
    assert_eq!(merge_auth(Some(&user), Some(&spec), false).unwrap(), spec);
    let other = json!({"mode": "apikey", "apikey": {"key": "X"}});
    assert_eq!(merge_auth(Some(&other), Some(&spec), true).unwrap(), spec);
    assert_eq!(
        merge_auth(
            Some(&json!({"mode": "inherit"})),
            Some(&json!({"mode": "inherit"})),
            true
        )
        .unwrap(),
        json!({"mode": "inherit"})
    );
    let null_sub = json!({"mode": "oauth2", "oauth2": null});
    assert_eq!(
        merge_auth(Some(&null_sub), Some(&spec), true).unwrap(),
        spec
    );
}

fn body(user: Value, spec: Value, previous: Option<Value>) -> Value {
    merge_body(
        Some(&user),
        Some(&spec),
        true,
        previous.as_ref(),
        None,
        false,
    )
    .unwrap()
}

#[test]
fn bodies_merge_per_mode() {
    let out = body(
        json!({"mode": "formUrlEncoded", "formUrlEncoded": [{"name": "a", "value": "mine"}, {"name": "custom", "value": "1"}]}),
        json!({"mode": "formUrlEncoded", "formUrlEncoded": [{"name": "a", "value": ""}, {"name": "b", "value": ""}]}),
        None,
    );
    assert_eq!(
        out["formUrlEncoded"],
        json!([{"name": "a", "value": "mine"}, {"name": "b", "value": ""}])
    );
    let xml = json!({"mode": "xml", "xml": "<a>{{v}}</a>"});
    assert_eq!(
        body(xml.clone(), json!({"mode": "xml", "xml": "<a></a>"}), None),
        xml
    );
    let spec = json!({"mode": "formUrlEncoded", "formUrlEncoded": []});
    assert_eq!(
        body(
            json!({"mode": "json", "json": "{\"id\":10}"}),
            spec.clone(),
            None
        ),
        spec
    );
    let gql = json!({"mode": "graphql", "graphql": {"query": "{ me {{id}} }", "variables": "{}"}});
    assert_eq!(
        body(
            gql.clone(),
            json!({"mode": "graphql", "graphql": {"query": "{ me }", "variables": ""}}),
            None
        )["graphql"],
        gql["graphql"]
    );
    assert_eq!(
        body(
            json!({"mode": "graphql"}),
            json!({"mode": "graphql", "graphql": {"query": "{ me }", "variables": ""}}),
            None
        )["graphql"],
        json!({"query": "{ me }", "variables": ""})
    );
}

#[test]
fn raw_bodies_follow_the_spec_only_where_the_user_did_not_edit() {
    let text = |user: Value, prev: Value| {
        body(
            json!({"mode": "text", "text": user}),
            json!({"mode": "text", "text": "new example"}),
            Some(prev),
        )["text"]
            .clone()
    };
    assert_eq!(
        text(
            json!("old example"),
            json!({"mode": "text", "text": "old example"})
        ),
        "new example"
    );
    assert_eq!(
        text(
            json!("my text"),
            json!({"mode": "text", "text": "old example"})
        ),
        "my text"
    );
    assert_eq!(text(json!(""), json!({})), "new example");
    assert_eq!(
        text(
            json!("line one\r\nline two"),
            json!({"mode": "text", "text": "line one\nline two"})
        ),
        "new example"
    );
    for value in [
        json!(123),
        json!(true),
        json!({"data": "<a/>"}),
        json!(["<a/>"]),
    ] {
        for mode in ["xml", "text", "sparql"] {
            let out = body(
                json!({"mode": mode, mode: value}),
                json!({"mode": mode, mode: "spec"}),
                Some(json!({"mode": mode, mode: "old"})),
            );
            assert_eq!(out[mode], value);
        }
    }
    let prev = "<Pet>\n  <name></name>\n</Pet>";
    let spec = "<Pet>\n  <age></age>\n</Pet>";
    let xml = |user: Value| {
        body(
            json!({"mode": "xml", "xml": user}),
            json!({"mode": "xml", "xml": spec}),
            Some(json!({"mode": "xml", "xml": prev})),
        )["xml"]
            .clone()
    };
    assert_eq!(xml(json!(prev)), spec);
    assert_eq!(
        xml(json!(format!("\n{}\r\n", prev.replace('\n', "\r\n")))),
        spec
    );
    assert_eq!(xml(json!(" \n\t ")), spec);
    assert_eq!(xml(Value::Null), spec);
    assert_eq!(
        xml(json!("<Pet><name>{{petName}}</name></Pet>")),
        "<Pet><name>{{petName}}</name></Pet>"
    );
}

#[test]
fn form_fields_the_schema_declares_survive_the_example() {
    for (mode, media) in [
        ("formUrlEncoded", "application/x-www-form-urlencoded"),
        ("multipartForm", "multipart/form-data"),
    ] {
        let b = |pairs: &[(&str, &str)]| json!({"mode": mode, mode: pairs.iter().map(|(n, v)| json!({"name": n, "value": v, "type": "text"})).collect::<Vec<_>>()});
        let names = |out: &Value| -> Vec<(String, String)> {
            out[mode]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| {
                    (
                        e["name"].as_str().unwrap().to_owned(),
                        e["value"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        };
        let doc = declared_spec(
            media,
            json!({"type": "object", "properties": {"name": string(), "tag": string()}, "example": {"name": "Rex"}}),
            json!({}),
        );
        let declared = declared_body(&doc, "POST", "/pets");
        let out = merge_body(
            Some(&b(&[("name", "Max"), ("tag", "good")])),
            Some(&b(&[("name", "Rex")])),
            true,
            Some(&b(&[("name", ""), ("tag", "")])),
            declared.as_ref(),
            false,
        )
        .unwrap();
        assert_eq!(
            names(&out),
            vec![("name".into(), "Max".into()), ("tag".into(), "good".into())]
        );
        let doc = declared_spec(
            media,
            json!({"type": "object", "properties": {"name": string()}}),
            json!({}),
        );
        let declared = declared_body(&doc, "POST", "/pets");
        let out = merge_body(
            Some(&b(&[("name", "Max"), ("tag", "good")])),
            Some(&b(&[("name", "")])),
            true,
            Some(&b(&[("name", ""), ("tag", "")])),
            declared.as_ref(),
            false,
        )
        .unwrap();
        assert_eq!(names(&out), vec![("name".into(), "Max".into())]);
    }
}

// mergeSpecIntoRequest

fn existing() -> Value {
    json!({"name": "r", "type": "http-request", "request": {
        "method": "post", "url": "{{old}}/x",
        "params": [{"name": "q", "value": "mine", "enabled": true}],
        "headers": [{"name": "H", "value": "mine", "enabled": true}],
        "body": {"mode": "json", "json": "{\"id\":10}"},
        "auth": {"mode": "oauth2", "oauth2": {"scope": "read"}},
        "script": {"req": "console.log(1)"}, "tests": "expect(1)", "assertions": [{"k": "a"}]
    }})
}

fn spec_item() -> Value {
    json!({"name": "r", "type": "http-request", "request": {
        "method": "post", "url": "{{spec}}/x",
        "params": [{"name": "q", "value": "", "enabled": true}, {"name": "p", "value": "", "enabled": true}],
        "headers": [{"name": "H", "value": "", "enabled": true}],
        "body": {"mode": "json", "json": "{\"id\":0,\"name\":\"\"}"},
        "auth": {"mode": "oauth2", "oauth2": {"scope": ""}}
    }})
}

fn sync(user: &Value, spec: &Value, previous: Option<&Value>, preserve: bool) -> Value {
    merge_spec_into_request(
        user,
        spec,
        MergeOptions {
            full_reset: false,
            preserve,
            previous,
            declared: None,
            restore: false,
        },
    )
}

fn query(name: &str, value: &str, enabled: bool) -> Value {
    json!({"name": name, "value": value, "type": "query", "enabled": enabled})
}

fn with(item: &Value, url: &str, params: Value) -> Value {
    let mut v = item.clone();
    v["request"]["url"] = url.into();
    v["request"]["params"] = params;
    v
}

#[test]
fn sync_rebuilds_the_query_string_from_the_enabled_params() {
    let status_and_limit = json!([query("status", "", false), query("limit", "", false), {"name": "id", "value": "", "type": "path", "enabled": true}]);
    let user_params = json!([query("status", "sold", true), query("limit", "20", false), query("debug", "1", true), {"name": "id", "value": "7", "type": "path", "enabled": true}]);
    let prev = json!({"request": {"params": status_and_limit}});
    let url = |user: Value, spec: Value, prev: Option<&Value>, preserve: bool| {
        sync(&user, &spec, prev, preserve)["request"]["url"].clone()
    };
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets/7?status=sold&debug=1",
                user_params.clone()
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets/:id",
                status_and_limit.clone()
            ),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets/:id?status=sold"
    );
    let mut added = status_and_limit.as_array().unwrap().clone();
    added.push(query("page", "", true));
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets/7?status=sold&debug=1",
                user_params
            ),
            with(&spec_item(), "{{baseUrl}}/pets/:id", Value::Array(added)),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets/:id?status=sold&page="
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets?flag&status=sold",
                json!([query("flag", "", true), query("status", "sold", true)])
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets",
                json!([query("status", "", false), query("flag", "", false)])
            ),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets?status=sold&flag"
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets?flag",
                json!([query("flag", "on", true)])
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets",
                json!([query("flag", "", false)])
            ),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets?flag=on"
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets?limit=10",
                json!([query("limit", "10", true), query("limit", "", false)])
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets",
                json!([query("limit", "", false)])
            ),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets?limit=10"
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets?status=sold",
                json!([query("status", "sold", false)])
            ),
            with(&spec_item(), "{{baseUrl}}/pets", status_and_limit.clone()),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets"
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets",
                json!([query("status", "sold", true)])
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets?status=available",
                status_and_limit.clone()
            ),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets?status=sold"
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets",
                json!([query("token", "{{token}}", true), query("q", "a b&c", true)])
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets",
                json!([query("token", "", true), query("q", "", true)])
            ),
            Some(&prev),
            true
        ),
        "{{baseUrl}}/pets?token={{token}}&q=a b&c"
    );
    assert_eq!(
        url(
            with(
                &existing(),
                "{{old}}/pets?status=sold",
                json!([query("status", "sold", true)])
            ),
            with(
                &spec_item(),
                "{{baseUrl}}/pets",
                json!([query("status", "available", true)])
            ),
            None,
            false
        ),
        "{{baseUrl}}/pets"
    );
}

#[test]
fn sync_keeps_scripts_and_merges_the_body() {
    let out = sync(&existing(), &spec_item(), None, true);
    assert_eq!(out["request"]["url"], "{{spec}}/x");
    assert_eq!(
        parse(out["request"]["body"]["json"].as_str().unwrap()),
        json!({"id": 10, "name": ""})
    );
    assert_eq!(out["request"]["script"], json!({"req": "console.log(1)"}));
    assert_eq!(out["request"]["tests"], "expect(1)");
    assert_eq!(
        out["request"]["auth"],
        json!({"mode": "oauth2", "oauth2": {"scope": "read"}})
    );
    assert_eq!(
        out["request"]["headers"],
        json!([{"name": "H", "value": "mine", "enabled": true}])
    );
}

#[test]
fn reset_takes_the_spec_and_keeps_scripts() {
    let out = merge_spec_into_request(
        &existing(),
        &spec_item(),
        MergeOptions {
            full_reset: true,
            ..Default::default()
        },
    );
    assert_eq!(out["request"]["body"], spec_item()["request"]["body"]);
    assert_eq!(out["request"]["auth"], spec_item()["request"]["auth"]);
    assert_eq!(out["request"]["method"], "post");
    assert_eq!(out["request"]["script"], json!({"req": "console.log(1)"}));
    assert_eq!(out["request"]["assertions"], json!([{"k": "a"}]));
    let user = json!({"name": "Mine", "request": {"method": "get", "url": "{{old}}/x", "params": [], "headers": [], "docs": "My notes"}});
    let spec = json!({"name": "From spec", "request": {"method": "get", "url": "{{spec}}/x", "params": [], "headers": [], "docs": "Spec docs"}});
    let out = merge_spec_into_request(
        &user,
        &spec,
        MergeOptions {
            full_reset: true,
            ..Default::default()
        },
    );
    assert_eq!(
        (out["name"].clone(), out["request"]["docs"].clone()),
        (json!("From spec"), json!("Spec docs"))
    );
}

#[test]
fn name_and_docs_helpers() {
    let item = |n: &str, d: Value| json!({"name": n, "request": {"docs": d}});
    assert_eq!(
        changed_name_and_docs(
            Some(&item("A", json!("x"))),
            Some(&item("B", json!("x\r\n")))
        ),
        vec!["name"]
    );
    assert_eq!(
        changed_name_and_docs(Some(&item("A", json!("x"))), Some(&item("A", json!("y")))),
        vec!["docs"]
    );
    assert_eq!(
        changed_name_and_docs(
            Some(&item("A", json!("x"))),
            Some(&item("A", json!({"content": "x"})))
        ),
        vec!["docs"]
    );
    assert_eq!(
        name_and_docs_from_spec(
            Some(&item("A", json!("x"))),
            Some(&item("B", json!("y"))),
            Some(&item("A", json!("x")))
        ),
        vec!["name", "docs"]
    );
    assert!(name_and_docs_from_spec(
        Some(&item("A", json!("x"))),
        Some(&item("A", json!("x"))),
        Some(&item("Mine", json!("notes")))
    )
    .is_empty());
    assert!(name_and_docs_from_spec(
        Some(&item("A", json!("x"))),
        Some(&item("B", json!("y"))),
        Some(&item("B", json!("y")))
    )
    .is_empty());
    assert!(name_and_docs_from_spec(
        None,
        Some(&item("B", json!("y"))),
        Some(&item("A", json!("x")))
    )
    .is_empty());
    assert!(name_and_docs_from_spec(
        Some(&json!({"request": {"body": {}}})),
        Some(&item("B", json!("y"))),
        Some(&item("A", json!("x")))
    )
    .is_empty());
}

// compareRequestFields

#[test]
fn compare_counts_params_headers_modes_and_json_keys() {
    let base = json!({"params": [], "headers": [], "body": {"mode": "none"}});
    let with_auth = |auth: Value| {
        let mut v = base.clone();
        v["auth"] = auth;
        v
    };
    let a = compare_request_fields(
        &with_auth(json!({"mode": "oauth2", "oauth2": {"accessTokenUrl": "https://x"}})),
        &with_auth(json!({"mode": "oauth2", "oauth2": {"accessTokenUrl": "{{url}}"}})),
        false,
        None,
    );
    assert!(!a.has_diff);
    let a = compare_request_fields(
        &with_auth(json!({"mode": "oauth2", "oauth2": {}})),
        &with_auth(json!({"mode": "apikey", "apikey": {}})),
        false,
        None,
    );
    assert!(a.has_diff);
    assert_eq!(a.changes, vec!["auth: apikey"]);
    let spec = json!({"params": [{"name": "q"}, {"name": "id", "type": "path"}], "headers": [{"name": "A"}], "body": {"mode": "json", "json": "{\"a\":1,\"b\":{\"c\":1}}"}});
    let actual = json!({"params": [{"name": "q", "type": "query"}, {"name": "x"}], "headers": [{"name": "A"}, {"name": "B"}], "body": {"mode": "json", "json": "{\"a\":2}"}});
    let a = compare_request_fields(&spec, &actual, false, None);
    assert_eq!(
        a.changes,
        vec!["+1 params", "-1 params", "+1 headers", "body schema"]
    );
    let form = |names: &[(&str, &str)]| json!({"body": {"mode": "multipartForm", "multipartForm": names.iter().map(|(n, t)| json!({"name": n, "type": t})).collect::<Vec<_>>()}});
    let a = compare_request_fields(
        &form(&[("f", "file")]),
        &form(&[("f", "text"), ("g", "text")]),
        false,
        None,
    );
    assert_eq!(a.changes, vec!["+2 form fields", "-1 form fields"]);
}

#[test]
fn compare_for_a_kept_request_ignores_what_sync_keeps() {
    let spec = json!({"body": {"mode": "json", "json": "{\"name\":\"\",\"meta\":{}}"}});
    let actual = json!({"body": {"mode": "json", "json": "{\"name\":\"Rex\",\"meta\":{\"a\":1}}"}});
    assert!(compare_request_fields(&spec, &actual, false, None).has_diff);
    assert!(!compare_request_fields(&spec, &actual, true, None).has_diff);
    let spec = json!({"body": {"mode": "json"}});
    let actual = json!({"body": {"mode": "json", "json": "{\"a\":1}"}});
    assert!(compare_request_fields(&spec, &actual, false, None).has_diff);
    assert!(!compare_request_fields(&spec, &actual, true, None).has_diff);
}
