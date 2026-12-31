//! B24 QA: mock responses from an API spec compared with Bruno's
//! `buildMockResponsesFromSpec` (mock-spec-routes.js and
//! mock-example-generator.js at f522d89, run under Node without faker), and
//! hostile specs.
use super::spec::{build, parse_and_validate};
use serde_json::{json, Value};

/// What Bruno's builder gave for a spec, field by field.
fn projected(spec: &str) -> Vec<Value> {
    let spec = parse_and_validate(spec).expect("a valid spec");
    build(&spec, true)
        .iter()
        .map(|r| {
            json!({
                "name": r.name,
                "url": r.request.url,
                "method": r.request.method,
                "status": r.response.status,
                "statusText": r.response.status_text,
                "type": r.response.body_type,
                "content": r.response.content,
                "ct": r.response.headers[0].value,
            })
        })
        .collect()
}

fn same_as_bruno(spec: &str, bruno: &str) {
    let ours = projected(spec);
    let theirs: Vec<Value> = serde_json::from_str(bruno).unwrap();
    assert_eq!(ours.len(), theirs.len(), "{ours:#?}");
    for (a, b) in ours.iter().zip(&theirs) {
        assert_eq!(a, b);
    }
}

const S1: &str = r##"{"openapi":"3.1.0","info":{"title":"t","version":"1"},
"components":{"schemas":{
 "Node":{"type":"object","properties":{"id":{"type":"integer","minimum":2.5},"child":{"$ref":"#/components/schemas/Node"},"tags":{"type":"array","items":{"type":"string","enum":["a","b"]}}}},
 "Base":{"type":"object","properties":{"a":{"type":"string","format":"uuid"}},"required":["a"]},
 "Mix":{"allOf":[{"$ref":"#/components/schemas/Base"},{"type":"object","properties":{"b":{"type":"number","maximum":-5}}},{"example":{"ignored":true}}]},
 "Pick":{"oneOf":[{"type":"boolean"},{"type":"string"}]},
 "Any":{"anyOf":[{"type":["null","string"]},{"type":"integer"}]},
 "Deep":{"type":"array","items":{"type":"array","minItems":1,"items":{"type":"array","minItems":10,"items":{"type":"integer","default":4}}}}
}},
"paths":{
 "/nodes/{id}/":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Node"}}}}}}},
 "mix":{"post":{"operationId":"makeMix","responses":{"201":{"description":"made","content":{"application/vnd.api+json":{"schema":{"$ref":"#/components/schemas/Mix"}}}},"default":{"description":"err"}}}},
 "/pick":{"get":{"summary":"","responses":{"200":{"content":{"text/plain":{"schema":{"$ref":"#/components/schemas/Pick"}}}},"2XX":{"description":"also","content":{"application/xml":{"schema":{"type":"string"}}}}}}},
 "/any":{"put":{"responses":{"200":{"description":"","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Any"}}}}}}},
 "/deep":{"get":{"responses":{"200":{"description":"d","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Deep"}}}}}}},
 "/ex":{"get":{"description":"has ex","responses":{"200":{"description":"e","content":{"application/json":{"examples":{"first":{"value":"plain"},"second":{"value":{"x":1}}},"schema":{"type":"object"}}}},
   "404":{"description":"nf","content":{"application/json":{"example":"{\"already\":true}"}}},
   "500":{"description":"boom","content":{"text/html":{"example":"<b>x</b>"}}}}}},
 "/missing":{"get":{"responses":{"200":{"description":"m","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Nope"}}}}}}},
 "/onlydefault":{"get":{"responses":{"default":{"description":"x"}}}},
 "/a//b/{x}{y}":{"delete":{"responses":{"204":{"description":"gone"}}}}
}}"##;
const S1_BRUNO: &str = r##"[{"name":"GET /nodes/:id","url":"/nodes/:id","method":"GET","status":200,"statusText":"ok","type":"json","content":"{\n  \"id\": 3,\n  \"child\": null,\n  \"tags\": [\n    \"a\",\n    \"a\"\n  ]\n}","ct":"application/json"},{"name":"makeMix","url":"/mix","method":"POST","status":201,"statusText":"made","type":"json","content":"{\n  \"a\": \"00000000-0000-4000-8000-000000000000\",\n  \"b\": -5\n}","ct":"application/vnd.api+json"},{"name":"GET /pick (200)","url":"/pick","method":"GET","status":200,"statusText":"OK","type":"json","content":"true","ct":"application/json"},{"name":"GET /pick (200 also)","url":"/pick","method":"GET","status":200,"statusText":"also","type":"text","content":"string","ct":"application/xml"},{"name":"PUT /any","url":"/any","method":"PUT","status":200,"statusText":"OK","type":"json","content":"{}","ct":"application/json"},{"name":"GET /deep","url":"/deep","method":"GET","status":200,"statusText":"d","type":"json","content":"[\n  [\n    [\n      4,\n      4,\n      4,\n      4,\n      4\n    ]\n  ],\n  [\n    [\n      4,\n      4,\n      4,\n      4,\n      4\n    ]\n  ]\n]","ct":"application/json"},{"name":"GET /ex (200 e)","url":"/ex","method":"GET","status":200,"statusText":"e","type":"json","content":"\"plain\"","ct":"application/json"},{"name":"GET /ex (404 nf)","url":"/ex","method":"GET","status":404,"statusText":"nf","type":"json","content":"{\"already\":true}","ct":"application/json"},{"name":"GET /ex (500 boom)","url":"/ex","method":"GET","status":500,"statusText":"boom","type":"text","content":"<b>x</b>","ct":"text/html"},{"name":"GET /missing","url":"/missing","method":"GET","status":200,"statusText":"m","type":"json","content":"{}","ct":"application/json"},{"name":"DELETE /a/b/:x:y","url":"/a/b/:x:y","method":"DELETE","status":204,"statusText":"gone","type":"json","content":"{}","ct":"application/json"}]"##;

#[test]
fn openapi_3_1_refs_cycles_all_of_one_of_any_of_nested_arrays_and_examples_match_bruno() {
    same_as_bruno(S1, S1_BRUNO);
}

const S2: &str = r##"{"swagger":"2.0","info":{"title":"t","version":"1"},"produces":["application/xml"],
"definitions":{"Pet":{"type":"object","properties":{"name":{"type":"string"},"age":{"type":"integer"}}}},
"paths":{
 "/pets":{"get":{"produces":["application/json"],"responses":{"200":{"description":"list","schema":{"type":"array","items":{"$ref":"#/definitions/Pet"}}}}},
          "post":{"responses":{"201":{"description":"made","schema":{"$ref":"#/definitions/Pet"}},"400":{"description":"bad"}}}},
 "/pets/{id}":{"get":{"responses":{"200":{"description":"one","examples":{"text/plain":"hi","application/json":{"name":"Rex"}}},"404":{"description":"nf","examples":{"application/xml":"<e/>"}}}}}
}}"##;
const S2_BRUNO: &str = r##"[{"name":"GET /pets","url":"/pets","method":"GET","status":200,"statusText":"list","type":"json","content":"[\n  {\n    \"name\": \"string\",\n    \"age\": 1\n  },\n  {\n    \"name\": \"string\",\n    \"age\": 1\n  }\n]","ct":"application/json"},{"name":"POST /pets (201 made)","url":"/pets","method":"POST","status":201,"statusText":"made","type":"json","content":"{\n  \"name\": \"string\",\n  \"age\": 1\n}","ct":"application/json"},{"name":"POST /pets (400 bad)","url":"/pets","method":"POST","status":400,"statusText":"bad","type":"json","content":"{}","ct":"application/json"},{"name":"GET /pets/:id (200 one)","url":"/pets/:id","method":"GET","status":200,"statusText":"one","type":"json","content":"{\n  \"name\": \"Rex\"\n}","ct":"application/json"},{"name":"GET /pets/:id (404 nf)","url":"/pets/:id","method":"GET","status":404,"statusText":"nf","type":"text","content":"<e/>","ct":"application/xml"}]"##;

#[test]
fn swagger_2_produces_examples_and_definitions_match_bruno() {
    same_as_bruno(S2, S2_BRUNO);
}

const S3: &str = r##"{"openapi":"3.0.0","info":{"title":"t","version":"1"},
"components":{"schemas":{"A":{"type":"object","properties":{"n":{"type":"number"},"m":{"type":"number","minimum":3},"i":{"type":"integer","maximum":0},"j":{"type":"integer","exclusiveMinimum":true,"minimum":5},"nul":{"example":null},"d":{"default":"dflt","enum":["z"]},"arr0":{"type":"array","minItems":0},"arr7":{"type":"array","minItems":7,"items":{"type":"boolean"}},"date":{"type":"string","format":"date-time"},"emailish":{"type":"string","format":"email"},"objnoprops":{"type":"object"},"untyped":{},"props_only":{"properties":{"k":{"type":"string"}}}}}}},
"paths":{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"application/problem+json":{"schema":{"$ref":"#/components/schemas/A"}}}}}},
 "patch":{"responses":{"200":{"description":"txt","content":{"text/csv":{"schema":{"type":"string"}}}}}},
 "options":{"responses":{"200":{"description":"txt","content":{"text/plain":{"schema":{"type":"integer"}}}}}},
 "head":{"responses":{"200":{"description":"h"}}},
 "trace":{"responses":{"200":{"description":"t"}}}}}}"##;
const S3_BRUNO: &str = r##"[{"name":"GET /a","url":"/a","method":"GET","status":200,"statusText":"ok","type":"json","content":"{\n  \"n\": 1,\n  \"m\": 3,\n  \"i\": 0,\n  \"j\": 5,\n  \"nul\": null,\n  \"d\": \"dflt\",\n  \"arr0\": [\n    null,\n    null\n  ],\n  \"arr7\": [\n    true,\n    true,\n    true,\n    true,\n    true\n  ],\n  \"date\": \"string\",\n  \"emailish\": \"string\",\n  \"objnoprops\": {},\n  \"untyped\": null,\n  \"props_only\": {\n    \"k\": \"string\"\n  }\n}","ct":"application/problem+json"},{"name":"PATCH /a","url":"/a","method":"PATCH","status":200,"statusText":"txt","type":"text","content":"string","ct":"text/csv"},{"name":"HEAD /a","url":"/a","method":"HEAD","status":200,"statusText":"h","type":"json","content":"{}","ct":"application/json"},{"name":"OPTIONS /a","url":"/a","method":"OPTIONS","status":200,"statusText":"txt","type":"json","content":"1","ct":"application/json"}]"##;

#[test]
fn primitive_fallbacks_formats_bounds_and_media_types_match_bruno() {
    same_as_bruno(S3, S3_BRUNO);
}

const S4: &str = r##"{"openapi":"3.0.0","info":{"title":"t","version":"1"},
"paths":{"/k":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"type":"object","properties":{"b":{"type":"string"},"2":{"type":"integer"},"1":{"type":"boolean"}}}}}}}}},
 "/e":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"examples":{"1":{"value":"one"},"0":{"value":"zero"}}}}}}}}}}"##;
const S4_BRUNO: &str = r##"[{"name":"GET /k","url":"/k","method":"GET","status":200,"statusText":"ok","type":"json","content":"{\n  \"1\": true,\n  \"2\": 1,\n  \"b\": \"string\"\n}","ct":"application/json"},{"name":"GET /e","url":"/e","method":"GET","status":200,"statusText":"ok","type":"json","content":"\"zero\"","ct":"application/json"}]"##;

#[test]
fn integer_like_keys_are_ordered_and_picked_as_javascript_does() {
    same_as_bruno(S4, S4_BRUNO);
}

/// Bruno's appendMockResponses keeps the first response of a route key
/// (method, route, status) when a server is created from a spec; `/dup`
/// and `/dup/` are the same route.
#[test]
fn creating_from_a_spec_keeps_the_first_response_of_a_route_like_append_mock_responses() {
    let spec = json!({"openapi":"3.0.0","info":{"title":"t","version":"1"},"paths":{
        "/dup":{"get":{"summary":"First","responses":{"200":{"description":"a","content":{"application/json":{"example":{"v":1}}}}}}},
        "/dup/":{"get":{"summary":"Second","responses":{"200":{"description":"b","content":{"application/json":{"example":{"v":2}}}}}}}}});
    let next = build(&spec, true);
    assert_eq!(next.len(), 2);
    // What the create flow stores.
    let stored = super::routes::append(&[], next);
    let http: Vec<_> = stored.iter().filter_map(|r| r.http()).collect();
    assert_eq!(http.len(), 1);
    assert_eq!(http[0].name, "First");
    assert_eq!(
        serde_json::from_str::<Value>(&http[0].response.content).unwrap(),
        json!({"v": 1})
    );
}

/// Sync with Spec (mergeMockResponsesByRouteKey, keepExistingName): an
/// edited name and the rules stay, the body and status text take the spec's,
/// and a response the spec no longer has stays.
#[test]
fn sync_keeps_edited_names_rules_and_responses_the_spec_dropped() {
    let spec = json!({"openapi":"3.0.0","info":{"title":"t","version":"1"},"paths":{
        "/a":{"get":{"summary":"A","responses":{"200":{"description":"fresh","content":{"application/json":{"example":{"v":2}}}}}}}}});
    let mut first = build(&spec, true);
    first[0].name = "My edited name".into();
    first[0].response.content = "{\"v\":1}".into();
    first[0].uid = "kept-uid".into();
    let mut gone = first[0].clone();
    gone.request.url = "/old".into();
    gone.uid = "old-uid".into();
    let existing = vec![
        super::file::Route::Http(first.remove(0)),
        super::file::Route::Http(gone),
    ];
    let merged = super::routes::merge(&existing, build(&spec, true), true);
    let http: Vec<_> = merged.iter().filter_map(|r| r.http()).collect();
    assert_eq!(http.len(), 2);
    assert_eq!(http[0].uid, "kept-uid");
    assert_eq!(http[0].name, "My edited name");
    assert_eq!(http[0].response.status_text, "fresh");
    assert_eq!(
        serde_json::from_str::<Value>(&http[0].response.content).unwrap(),
        json!({"v": 2})
    );
    assert_eq!(http[1].request.url, "/old");
}

/// parseAndValidateApiSpec reads `spec.openapi || spec.swagger`: an empty
/// openapi falls back to swagger.
#[test]
fn an_empty_openapi_falls_back_to_swagger_as_bruno() {
    assert!(parse_and_validate(
        "{\"openapi\":\"\",\"swagger\":\"2.0\",\"info\":{},\"paths\":{\"/a\":{}}}"
    )
    .is_ok());
    assert!(parse_and_validate(
        "{\"openapi\":false,\"swagger\":\"2.0\",\"info\":{},\"paths\":{\"/a\":{}}}"
    )
    .is_ok());
}

#[test]
fn versions_and_paths_are_checked_like_bruno() {
    let msg = |t: &str| parse_and_validate(t).unwrap_err().to_string();
    let version = "API spec must have an openapi or swagger version and an info object.";
    // A number is not a version (YAML `openapi: 3.0`).
    assert_eq!(msg("openapi: 3.0\ninfo: {}\npaths: {/a: {}}\n"), version);
    assert_eq!(msg("openapi: '  '\ninfo: {}\npaths: {/a: {}}\n"), version);
    assert_eq!(msg("openapi: '3'\ninfo: []\npaths: {/a: {}}\n"), version);
    assert_eq!(msg("- openapi: '3'\n"), version);
    assert_eq!(
        msg("openapi: '3'\ninfo: {}\npaths: [1]\n"),
        "API spec does not define any paths."
    );
    assert!(parse_and_validate("swagger: '2.0'\ninfo: {}\npaths: {/a: {}}\n").is_ok());
}

/// Run `body` on a thread with `stack` bytes, failing after `secs`.
fn bounded<T: Send + 'static>(
    stack: usize,
    secs: u64,
    body: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            let _ = tx.send(body());
        })
        .unwrap();
    rx.recv_timeout(crate::test_time::scaled(std::time::Duration::from_secs(
        secs,
    )))
    .expect("finished in time")
}

/// A "billion laughs" YAML spec is refused (or read) quickly, without
/// expanding its aliases into memory.
#[test]
fn billion_laughs_yaml_is_not_expanded() {
    let mut yaml = String::from("openapi: 3.0.0\ninfo: {title: t}\na0: &a0 [lol, lol, lol, lol, lol, lol, lol, lol, lol, lol]\n");
    for i in 1..10 {
        let p = i - 1;
        yaml.push_str(&format!(
            "a{i}: &a{i} [*a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}, *a{p}]\n"
        ));
    }
    yaml.push_str("paths:\n  /x:\n    get:\n      responses:\n        '200':\n          description: ok\n          content:\n            application/json:\n              example: *a9\n");
    let result = bounded(2 << 20, 20, move || {
        parse_and_validate(&yaml).map(|spec| build(&spec, true).len())
    });
    assert!(result.is_err(), "{result:?}");
}

/// Deeply nested JSON and YAML are refused on the mock-spec thread's
/// default stack, not overflowing it. (Refusing takes time quadratic in
/// the nesting: about 4 s for 20k levels in a debug build.)
#[test]
fn deeply_nested_specs_are_refused_without_overflowing_the_stack() {
    let json = format!(
        "{{\"openapi\":\"3.0.0\",\"info\":{{}},\"paths\":{{\"/a\":{}{}}}}}",
        "[".repeat(10_000),
        "]".repeat(10_000)
    );
    let yaml = format!(
        "openapi: 3.0.0\ninfo: {{}}\npaths:\n  /a: {}{}\n",
        "[".repeat(10_000),
        "]".repeat(10_000)
    );
    for text in [json, yaml] {
        let result = bounded(2 << 20, 60, move || parse_and_validate(&text).is_ok());
        assert!(!result);
    }
}

/// A spec with a long chain of `$ref`s, each to the next schema.
fn ref_chain(length: usize) -> Value {
    let mut schemas = serde_json::Map::new();
    for i in 0..length {
        schemas.insert(
            format!("S{i}"),
            json!({"$ref": format!("#/components/schemas/S{}", i + 1)}),
        );
    }
    schemas.insert(format!("S{length}"), json!({"type": "integer"}));
    json!({"openapi":"3.0.0","info":{"title":"t","version":"1"},
        "components":{"schemas": schemas},
        "paths":{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/S0"}}}}}}}}})
}

const CHILD: &str = "BRUNO_B24_QA_REF_CHAIN_CHILD";

/// The child half of the test below: generate the chained spec on a
/// thread with the spec reader thread's default 2 MiB stack (Create and
/// Sync generate there). A stack overflow aborts this process only.
#[test]
fn ref_chain_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let spec = ref_chain(200_000);
    let error = bounded(2 << 20, 120, move || {
        super::spec::generate(&spec, true).map(|r| r.len())
    })
    .unwrap_err();
    assert_eq!(error.to_string(), super::spec::TOO_DEEP);
    // A chain Node's stack would follow still generates.
    let spec = ref_chain(5_000);
    let routes = bounded(2 << 20, 120, move || build(&spec, true));
    assert_eq!(routes[0].response.content, "1");
}

/// Bruno's generator throws on a too deep chain (RangeError), which the
/// IPC handler turns into an error toast; the port must not crash.
#[test]
fn a_long_ref_chain_does_not_crash() {
    let exe = std::env::current_exe().unwrap();
    let status = std::process::Command::new(exe)
        .args([
            "mock::b24_qa_tests::ref_chain_child",
            "--exact",
            "--include-ignored",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{status:?}");
}

/// A YAML float example keeps serde's spelling (D52 accepts `1.0` for
/// Bruno's `1`); an integer stays an integer.
#[test]
fn yaml_numbers_in_examples() {
    let spec = parse_and_validate("openapi: 3.0.0\ninfo: {}\npaths:\n  /n:\n    get:\n      responses:\n        '200':\n          description: ok\n          content:\n            application/json:\n              example: {a: 1, b: 2.5}\n").unwrap();
    let routes = build(&spec, true);
    let body: Value = serde_json::from_str(&routes[0].response.content).unwrap();
    assert_eq!(body, json!({"a": 1, "b": 2.5}));
}

/// More of buildMockResponsesFromSpec under Node (no faker): a response
/// `$ref` (not followed), oneOf through a `$ref`, enum / null default /
/// empty enum, a type list, a fractional `minItems`, a self-
/// referencing array, `~1` in a pointer (not unescaped), array indexes,
/// external and http `$ref`s (never followed: `{}`), status keys read
/// by JS `Number` (exponent, zero, a range), and media types
/// (parameters, jsonp, json-seq, JSON text, externalValue, `*/*`).
const S5: &str = r##"{"openapi":"3.0.3","info":{"title":"t","version":"1"},"components":{"responses":{"Ok":{"description":"from ref","content":{"application/json":{"example":{"r":1}}}}},"schemas":{"Pet":{"oneOf":[{"$ref":"#/components/schemas/Dog"},{"type":"string"}]},"Dog":{"type":"object","properties":{"bark":{"type":"boolean"},"kind":{"type":"string","enum":["big","small"]},"nick":{"type":"string","default":null},"none":{"enum":[]},"tri":{"type":["integer","null"],"maximum":-3}}},"Ext":{"$ref":"./other.yaml#/components/schemas/Secret"},"Web":{"$ref":"http://127.0.0.1:9/schemas/secret.json"},"Arr":{"type":"array","minItems":3,"items":{"type":"integer"}},"Arr2":{"type":"array","minItems":2.5,"items":{"type":"boolean"}},"Arr3":{"type":"array","minItems":9,"items":{"$ref":"#/components/schemas/Arr3"}},"Esc":{"$ref":"#/components/schemas/a~1b"},"a~1b":{"type":"integer","example":42},"Idx":{"$ref":"#/components/schemas/Tuple/items/0"},"Tuple":{"items":[{"type":"string","example":"first"}]}}},"paths":{"/refresp":{"get":{"responses":{"200":{"$ref":"#/components/responses/Ok"}}}},"/pet":{"get":{"summary":"","operationId":"getPet","description":"d","responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Pet"}}}}}}},"/ext":{"get":{"responses":{"200":{"description":"e","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Ext"}}}}}}},"/web":{"get":{"responses":{"200":{"description":"w","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Web"}}}}}}},"/arr":{"get":{"responses":{"200":{"description":"a","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Arr"}}}},"201":{"description":"b","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Arr2"}}}},"202":{"description":"c","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Arr3"}}}}}}},"/esc":{"get":{"responses":{"200":{"description":"x","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Esc"}}}},"201":{"description":"i","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Idx"}}}}}}},"/codes":{"get":{"responses":{"1e2":{"description":"exp"},"0":{"description":"zero"},"3XX":{"description":"range"},"204":{"description":"n"}}}},"/media":{"get":{"responses":{"200":{"description":"a","content":{"application/json; charset=utf-8":{"example":"abc"},"text/html":{"example":"x"}}},"201":{"description":"b","content":{"application/jsonp":{"example":"abc"}}},"202":{"description":"c","content":{"application/json-seq":{"example":"abc"}}},"203":{"description":"d","content":{"application/json":{"example":"123"}}},"205":{"description":"f","content":{"application/json":{"examples":{"ext":{"externalValue":"http://127.0.0.1:9/x.json"}},"schema":{"type":"integer"}}}},"206":{"description":"g","content":{"*/*":{"schema":{"type":"string"}}}},"207":{"description":"h","content":{"text/plain":{"example":{"obj":true}}}}}}}}}"##;
const S5_BRUNO: &str = r##"[{"name":"GET /refresp","url":"/refresp","method":"GET","status":200,"statusText":"OK","type":"json","content":"{}","ct":"application/json"},{"name":"getPet","url":"/pet","method":"GET","status":200,"statusText":"ok","type":"json","content":"{\n  \"bark\": true,\n  \"kind\": \"big\",\n  \"nick\": null,\n  \"none\": null,\n  \"tri\": -3\n}","ct":"application/json"},{"name":"GET /ext","url":"/ext","method":"GET","status":200,"statusText":"e","type":"json","content":"{}","ct":"application/json"},{"name":"GET /web","url":"/web","method":"GET","status":200,"statusText":"w","type":"json","content":"{}","ct":"application/json"},{"name":"GET /arr (200 a)","url":"/arr","method":"GET","status":200,"statusText":"a","type":"json","content":"[\n  1,\n  1,\n  1\n]","ct":"application/json"},{"name":"GET /arr (201 b)","url":"/arr","method":"GET","status":201,"statusText":"b","type":"json","content":"[\n  true,\n  true,\n  true\n]","ct":"application/json"},{"name":"GET /arr (202 c)","url":"/arr","method":"GET","status":202,"statusText":"c","type":"json","content":"[\n  null,\n  null,\n  null,\n  null,\n  null\n]","ct":"application/json"},{"name":"GET /esc (200 x)","url":"/esc","method":"GET","status":200,"statusText":"x","type":"json","content":"42","ct":"application/json"},{"name":"GET /esc (201 i)","url":"/esc","method":"GET","status":201,"statusText":"i","type":"json","content":"\"first\"","ct":"application/json"},{"name":"GET /codes (200 zero)","url":"/codes","method":"GET","status":200,"statusText":"zero","type":"json","content":"{}","ct":"application/json"},{"name":"GET /codes (100 exp)","url":"/codes","method":"GET","status":100,"statusText":"exp","type":"json","content":"{}","ct":"application/json"},{"name":"GET /codes (204 n)","url":"/codes","method":"GET","status":204,"statusText":"n","type":"json","content":"{}","ct":"application/json"},{"name":"GET /codes (200 range)","url":"/codes","method":"GET","status":200,"statusText":"range","type":"json","content":"{}","ct":"application/json"},{"name":"GET /media (200 a)","url":"/media","method":"GET","status":200,"statusText":"a","type":"json","content":"\"abc\"","ct":"application/json; charset=utf-8"},{"name":"GET /media (201 b)","url":"/media","method":"GET","status":201,"statusText":"b","type":"text","content":"abc","ct":"application/jsonp"},{"name":"GET /media (202 c)","url":"/media","method":"GET","status":202,"statusText":"c","type":"json","content":"\"abc\"","ct":"application/json-seq"},{"name":"GET /media (203 d)","url":"/media","method":"GET","status":203,"statusText":"d","type":"json","content":"123","ct":"application/json"},{"name":"GET /media (205 f)","url":"/media","method":"GET","status":205,"statusText":"f","type":"json","content":"1","ct":"application/json"},{"name":"GET /media (206 g)","url":"/media","method":"GET","status":206,"statusText":"g","type":"text","content":"string","ct":"*/*"},{"name":"GET /media (207 h)","url":"/media","method":"GET","status":207,"statusText":"h","type":"json","content":"{\n  \"obj\": true\n}","ct":"application/json"}]"##;

#[test]
fn response_refs_odd_schemas_status_keys_and_media_types_match_bruno() {
    same_as_bruno(S5, S5_BRUNO);
}

/// External `$ref`s, to a file next to the spec or to a server, are never
/// followed when a mock server reads its spec (readMockServerSpec parses
/// the file alone): the file's value is not used and no connection is
/// made.
#[test]
fn external_refs_are_never_read_or_fetched() {
    use std::io::Read as _;
    let dir = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::write(
        dir.path().join("other.yaml"),
        "components:\n  schemas:\n    Secret: {type: string, example: LEAKED-FROM-FILE}\n",
    )
    .unwrap();
    let spec = format!(
        "openapi: 3.0.0\ninfo: {{title: t, version: '1'}}\npaths:\n  /file:\n    get:\n      responses:\n        200:\n          description: f\n          content:\n            application/json:\n              schema: {{$ref: './other.yaml#/components/schemas/Secret'}}\n  /web:\n    get:\n      responses:\n        200:\n          description: w\n          content:\n            application/json:\n              schema: {{$ref: 'http://127.0.0.1:{port}/secret.json'}}\n  /abs:\n    get:\n      responses:\n        200:\n          $ref: 'file://{}/other.yaml#/components/schemas/Secret'\n",
        dir.path().display().to_string().replace('\\', "/")
    );
    let path = dir.path().join("spec.yaml");
    std::fs::write(&path, spec).unwrap();
    let spec = super::spec::read(&path).expect("the spec reads");
    let routes = build(&spec, true);
    assert_eq!(routes.len(), 3);
    for route in &routes {
        assert!(
            !route.response.content.contains("LEAKED"),
            "{}",
            route.response.content
        );
        assert_eq!(route.response.content, "{}");
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    match listener.accept() {
        Ok((mut stream, _)) => {
            let mut buf = [0u8; 256];
            let n = stream.read(&mut buf).unwrap_or(0);
            panic!(
                "a connection was made: {:?}",
                String::from_utf8_lossy(&buf[..n])
            );
        }
        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock),
    }
}

/// A YAML spec with unquoted status keys (`200:`, as most YAML specs are
/// written; js-yaml reads them as the object keys "200") builds the same
/// responses as the same spec in JSON.
#[test]
fn unquoted_yaml_status_keys_build_as_json_does() {
    let yaml = "openapi: 3.0.0\ninfo: {title: t, version: '1'}\npaths:\n  /a:\n    get:\n      responses:\n        200:\n          description: ok\n          content:\n            application/json:\n              example: {v: 1}\n        404:\n          description: nf\n        default:\n          description: d\n";
    let json = r#"{"openapi":"3.0.0","info":{"title":"t","version":"1"},"paths":{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"example":{"v":1}}}},"404":{"description":"nf"},"default":{"description":"d"}}}}}}"#;
    assert_eq!(projected(yaml), projected(json));
    assert_eq!(projected(yaml).len(), 2);
}

/// A spec just over the size limit is refused without being parsed.
#[test]
fn an_oversized_spec_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.json");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(crate::apispec::MAX_SPEC_BYTES + 1).unwrap();
    let error = bounded(2 << 20, 20, move || {
        super::spec::read(&path)
            .map(|_| ())
            .unwrap_err()
            .to_string()
    });
    assert!(error.contains("larger than"), "{error}");
}

/// A spec that is missing reports Bruno's message.
#[test]
fn a_missing_spec_reports_bruno_message() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gone.yaml");
    let error = super::spec::read(&path).unwrap_err().to_string();
    assert_eq!(
        error,
        format!(
            "File does not exist at \"{}\". Please check the selected file and retry.",
            path.display()
        )
    );
}
