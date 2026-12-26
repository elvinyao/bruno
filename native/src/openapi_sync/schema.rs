//! Bruno's openapi-schema.js: what the spec's request body schema declares,
//! for the merge that keeps a user's JSON body (Preserve values). Schemas
//! are references into the spec, compared by identity as the JS compares
//! objects.
use serde_json::Value;
use std::collections::HashSet;

/// The schemas a body node is made of: itself, what it references and its
/// allOf / oneOf / anyOf parts, flattened.
#[derive(Clone)]
pub struct Node<'a> {
    pub spec: &'a Value,
    pub schemas: Vec<&'a Value>,
}

type Seen = HashSet<*const Value>;

fn id(v: &Value) -> *const Value {
    v as *const Value
}

fn has(v: &Value, key: &str) -> bool {
    v.as_object().is_some_and(|m| m.contains_key(key))
}

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_object().and_then(|m| m.get(key))
}

/// `safeDecodeURIComponent`: the text when it does not decode.
fn decode(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3).and_then(|h| {
                std::str::from_utf8(h)
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            });
            match hex {
                Some(b) => {
                    out.push(b);
                    i += 3;
                    continue;
                }
                None => return part.to_owned(),
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| part.to_owned())
}

/// `resolveSpecRef`: a local `#/...` reference.
pub fn resolve_ref<'a>(spec: &'a Value, reference: &Value) -> Option<&'a Value> {
    let reference = reference.as_str()?.strip_prefix("#/")?;
    let mut node = spec;
    for part in reference.split('/') {
        let key = decode(part).replace("~1", "/").replace("~0", "~");
        node = match node {
            Value::Object(m) => m.get(&key)?,
            Value::Array(a) => a.get(key.parse::<usize>().ok().filter(|_| {
                key.bytes().all(|b| b.is_ascii_digit()) && (key == "0" || !key.starts_with('0'))
            })?)?,
            _ => return None,
        };
    }
    Some(node)
}

/// `derefSpecObject`: follow `$ref`s until a value that is not one.
pub fn deref<'a>(spec: &'a Value, value: Option<&'a Value>) -> Option<&'a Value> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut current = value;
    while let Some(v) = current {
        let Some(r) = get(v, "$ref").and_then(Value::as_str) else {
            break;
        };
        if !v.is_object() || !seen.insert(r.to_owned()) {
            break;
        }
        current = resolve_ref(spec, &Value::String(r.to_owned()));
    }
    current
}

/// `declaredSchemaNode`.
pub fn node<'a>(spec: &'a Value, schemas: &[Option<&'a Value>]) -> Option<Node<'a>> {
    fn visit<'a>(
        spec: &'a Value,
        schema: Option<&'a Value>,
        seen: &mut Seen,
        flat: &mut Vec<&'a Value>,
    ) {
        let Some(schema) = schema.filter(|s| s.is_object()) else {
            return;
        };
        if !seen.insert(id(schema)) {
            return;
        }
        if let Some(r) = get(schema, "$ref").filter(|r| r.is_string()) {
            visit(spec, resolve_ref(spec, r), seen, flat);
        }
        flat.push(schema);
        for key in ["allOf", "oneOf", "anyOf"] {
            if let Some(parts) = get(schema, key).and_then(Value::as_array) {
                for part in parts {
                    visit(spec, Some(part), seen, flat);
                }
            }
        }
    }
    let mut seen = Seen::new();
    let mut flat = Vec::new();
    for schema in schemas {
        visit(spec, *schema, &mut seen, &mut flat);
    }
    (!flat.is_empty()).then_some(Node {
        spec,
        schemas: flat,
    })
}

fn properties_of<'a>(node: Option<&Node<'a>>) -> Vec<&'a serde_json::Map<String, Value>> {
    node.map_or_else(Vec::new, |n| {
        n.schemas
            .iter()
            .filter_map(|s| get(s, "properties").and_then(Value::as_object))
            .collect()
    })
}

fn declares_in(properties: &serde_json::Map<String, Value>, key: &str) -> bool {
    properties
        .get(key)
        .is_some_and(|v| v != &Value::Bool(false))
}

pub fn declares_key(node: Option<&Node>, key: &str) -> bool {
    properties_of(node).iter().any(|p| declares_in(p, key))
}

pub fn declared_keys(node: Option<&Node>) -> Vec<String> {
    properties_of(node)
        .iter()
        .flat_map(|p| {
            p.iter()
                .filter(|(_, v)| *v != &Value::Bool(false))
                .map(|(k, _)| k.clone())
        })
        .collect()
}

pub fn child<'a>(node: Option<&Node<'a>>, key: &str) -> Option<Node<'a>> {
    let n = node?;
    let parts: Vec<Option<&Value>> = properties_of(node)
        .into_iter()
        .filter(|p| declares_in(p, key))
        .map(|p| p.get(key))
        .collect();
    self::node(n.spec, &parts)
}

pub fn items<'a>(node: Option<&Node<'a>>) -> Option<Node<'a>> {
    let n = node?;
    let mut parts: Vec<Option<&Value>> = Vec::new();
    for s in &n.schemas {
        parts.push(get(s, "items"));
        if let Some(prefix) = get(s, "prefixItems").and_then(Value::as_array) {
            parts.extend(prefix.iter().map(Some));
        }
    }
    self::node(n.spec, &parts)
}

const SCALAR_TYPES: [&str; 4] = ["string", "number", "integer", "boolean"];

/// `[].concat(schema.type ?? [])`.
fn types_of(schema: &Value) -> Vec<&Value> {
    match get(schema, "type") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
    }
}

fn is_type(t: &Value, names: &[&str]) -> bool {
    t.as_str().is_some_and(|s| names.contains(&s))
}

fn is_structure(v: &Value) -> bool {
    v.is_object() || v.is_array()
}

fn allows_structure(schema: &Value) -> bool {
    !types_of(schema)
        .iter()
        .all(|t| is_type(t, &["null"]) || is_type(t, &SCALAR_TYPES))
        || get(schema, "properties").is_some_and(Value::is_object)
        || has(schema, "items")
        || has(schema, "additionalProperties")
        || get(schema, "const").is_some_and(is_structure)
        || get(schema, "enum")
            .and_then(Value::as_array)
            .is_some_and(|e| e.iter().any(is_structure))
}

fn leaves_type_open(spec: &Value, alternative: &Value) -> bool {
    match node(spec, &[Some(alternative)]) {
        None => true,
        Some(n) => n
            .schemas
            .iter()
            .all(|s| types_of(s).is_empty() && !has(s, "const") && !has(s, "enum")),
    }
}

fn has_open_alternative(spec: &Value, schema: &Value) -> bool {
    types_of(schema).is_empty()
        && ["oneOf", "anyOf"].iter().any(|k| {
            get(schema, k)
                .and_then(Value::as_array)
                .is_some_and(|alts| alts.iter().any(|a| leaves_type_open(spec, a)))
        })
}

pub fn declares_only_scalars(node: Option<&Node>) -> bool {
    let Some(n) = node else {
        return false;
    };
    n.schemas
        .iter()
        .any(|s| types_of(s).iter().any(|t| is_type(t, &SCALAR_TYPES)))
        && !n
            .schemas
            .iter()
            .any(|s| allows_structure(s) || has_open_alternative(n.spec, s))
}

fn is_integer(v: &Value) -> bool {
    match v {
        Value::Number(n) => {
            n.is_i64()
                || n.is_u64()
                || n.as_f64()
                    .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
        }
        _ => false,
    }
}

fn json_types_of(v: &Value) -> &'static [&'static str] {
    match v {
        Value::Null => &["null"],
        Value::Array(_) => &["array"],
        Value::Object(_) => &["object"],
        Value::Number(_) if is_integer(v) => &["integer", "number"],
        Value::Number(_) => &["number"],
        Value::String(_) => &["string"],
        Value::Bool(_) => &["boolean"],
    }
}

pub fn declares_type_of(node: Option<&Node>, value: &Value) -> bool {
    let Some(n) = node else {
        return false;
    };
    let types = json_types_of(value);
    n.schemas
        .iter()
        .any(|s| types_of(s).iter().any(|t| is_type(t, types)))
}

fn is_null_only(schema: &Value) -> bool {
    let types = types_of(schema);
    (!types.is_empty() && types.iter().all(|t| is_type(t, &["null"])))
        || get(schema, "enum")
            .and_then(Value::as_array)
            .is_some_and(|e| !e.is_empty() && e.iter().all(Value::is_null))
        || get(schema, "const").is_some_and(Value::is_null)
}

fn alternatives_in_ancestry<'a>(
    spec: &'a Value,
    schema: &'a Value,
    seen: &mut Seen,
) -> Vec<&'a Value> {
    if !seen.insert(id(schema)) {
        return vec![];
    }
    let branches = |key: &str| -> Vec<&'a Value> {
        get(schema, key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|b| deref(spec, Some(b)))
                    .filter(|b| b.is_object())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = branches("oneOf");
    out.extend(branches("anyOf"));
    for parent in branches("allOf") {
        out.extend(alternatives_in_ancestry(spec, parent, seen));
    }
    out
}

fn pins_shape(spec: &Value, schema: Option<&Value>, seen: &mut Seen) -> bool {
    let Some(schema) = schema.filter(|s| s.is_object()) else {
        return false;
    };
    if !seen.insert(id(schema)) {
        return false;
    }
    !types_of(schema).is_empty()
        || has(schema, "properties")
        || has(schema, "example")
        || pins_shape(
            spec,
            get(schema, "$ref").and_then(|r| resolve_ref(spec, r)),
            seen,
        )
        || get(schema, "allOf")
            .and_then(Value::as_array)
            .is_some_and(|parts| parts.iter().any(|p| pins_shape(spec, Some(p), seen)))
}

fn offers_choice(spec: &Value, schema: &Value, seen: &mut Seen) -> bool {
    if !seen.insert(id(schema)) {
        return false;
    }
    let shapes: Vec<&Value> = alternatives_in_ancestry(spec, schema, &mut Seen::new())
        .into_iter()
        .filter(|a| !is_null_only(a))
        .collect();
    shapes.len() > 1
        || shapes.iter().any(|shape| {
            !pins_shape(spec, Some(shape), &mut Seen::new()) && offers_choice(spec, shape, seen)
        })
}

fn leaves_shape_open(spec: &Value, schema: &Value) -> bool {
    match deref(spec, Some(schema)) {
        Some(own) if own.is_object() => {
            !pins_shape(spec, Some(schema), &mut Seen::new())
                && offers_choice(spec, own, &mut Seen::new())
        }
        _ => false,
    }
}

pub fn key_leaves_shape_open(node: Option<&Node>, key: &str) -> bool {
    let schemas: Vec<&Value> = properties_of(node)
        .into_iter()
        .filter(|p| declares_in(p, key))
        .filter_map(|p| p.get(key))
        .collect();
    match node {
        Some(n) if !schemas.is_empty() => schemas.iter().all(|s| leaves_shape_open(n.spec, s)),
        _ => false,
    }
}

pub fn items_leave_shape_open(node: Option<&Node>) -> bool {
    let Some(n) = node else {
        return false;
    };
    let items: Vec<&Value> = n.schemas.iter().filter_map(|s| get(s, "items")).collect();
    !items.is_empty()
        && !n.schemas.iter().any(|s| has(s, "example"))
        && items.iter().all(|s| leaves_shape_open(n.spec, s))
}

fn ref_name(schema: &Value) -> Option<String> {
    get(schema, "$ref")
        .and_then(Value::as_str)
        .map(|r| r.rsplit('/').next().unwrap_or("").to_owned())
}

struct Alternative<'a> {
    name: Option<String>,
    node: Node<'a>,
}

fn alternatives_of<'a>(node: &Node<'a>) -> Vec<Alternative<'a>> {
    node.schemas
        .iter()
        .flat_map(|s| {
            ["oneOf", "anyOf"].into_iter().flat_map(move |k| {
                get(s, k)
                    .and_then(Value::as_array)
                    .map(|a| a.iter().collect::<Vec<_>>())
                    .unwrap_or_default()
            })
        })
        .filter_map(|alt| {
            self::node(node.spec, &[Some(alt)]).map(|n| Alternative {
                name: ref_name(alt),
                node: n,
            })
        })
        .collect()
}

/// `String(value)` as an object key.
fn key_text(v: &Value) -> String {
    crate::transfer::js::string_of(v)
}

/// `===` between a JSON value and a schema's enum or const value: objects
/// and arrays are never the same object.
fn strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(_) | Value::Array(_), _) | (_, Value::Object(_) | Value::Array(_)) => false,
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

fn matches_discriminator(alt: &Alternative, discriminator: &Value, value: &Value) -> bool {
    let property = get(discriminator, "propertyName")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mapping = get(discriminator, "mapping").filter(|m| m.is_object());
    let mapped = mapping.and_then(|m| get(m, &key_text(value)));
    if let Some(Value::String(mapped)) = mapped {
        return alt.name.as_deref() == Some(mapped.rsplit('/').next().unwrap_or(""));
    }
    if alt.name.as_deref() == Some(key_text(value).as_str()) {
        return true;
    }
    child(Some(&alt.node), property).is_some_and(|p| {
        p.schemas.iter().any(|s| {
            get(s, "enum")
                .and_then(Value::as_array)
                .is_some_and(|e| e.iter().any(|x| strict_eq(x, value)))
                || get(s, "const").is_some_and(|c| strict_eq(c, value))
        })
    })
}

fn discriminator_of<'a>(node: &Node<'a>) -> Option<&'a Value> {
    node.schemas
        .iter()
        .filter_map(|s| get(s, "discriminator"))
        .find(|d| d.is_object() && get(d, "propertyName").is_some_and(Value::is_string))
}

fn written_for<'b, 'a>(
    node: &Node<'a>,
    alternatives: &'b [Alternative<'a>],
    value: &Value,
) -> Option<&'b Alternative<'a>> {
    if let Some(d) = discriminator_of(node) {
        let property = get(d, "propertyName").and_then(Value::as_str).unwrap_or("");
        if let Some(v) = get(value, property) {
            let matched: Vec<&Alternative> = alternatives
                .iter()
                .filter(|a| matches_discriminator(a, d, v))
                .collect();
            if matched.len() == 1 {
                return Some(matched[0]);
            }
        }
    }
    let keys: Vec<&String> = value
        .as_object()
        .map(|m| m.keys().collect())
        .unwrap_or_default();
    let scores: Vec<usize> = alternatives
        .iter()
        .map(|a| {
            keys.iter()
                .filter(|k| declares_key(Some(&a.node), k))
                .count()
        })
        .collect();
    let best = *scores.iter().max()?;
    let first = scores.iter().position(|s| *s == best)?;
    let last = scores.iter().rposition(|s| *s == best)?;
    (best > 0 && first == last).then(|| &alternatives[first])
}

/// `otherAlternativeKeys`: keys only another oneOf/anyOf alternative than
/// the one `value` is written for declares.
pub fn other_alternative_keys(node: Option<&Node>, value: &Value) -> HashSet<String> {
    let Some(n) = node else {
        return HashSet::new();
    };
    let alternatives = alternatives_of(n);
    if alternatives.len() <= 1 {
        return HashSet::new();
    }
    let Some(own) = written_for(n, &alternatives, value) else {
        return HashSet::new();
    };
    let in_alternatives: Seen = alternatives
        .iter()
        .flat_map(|a| a.node.schemas.iter().map(|s| id(s)))
        .collect();
    let shared = Node {
        spec: n.spec,
        schemas: n
            .schemas
            .iter()
            .filter(|s| !in_alternatives.contains(&id(s)))
            .copied()
            .collect(),
    };
    declared_keys(Some(n))
        .into_iter()
        .filter(|k| !declares_key(Some(&own.node), k) && !declares_key(Some(&shared), k))
        .collect()
}

/// `noAlternativeAllows`.
pub fn no_alternative_allows(node: Option<&Node>, value: &Value) -> bool {
    let Some(n) = node else {
        return false;
    };
    if value.is_null() {
        return false;
    }
    let alternatives = alternatives_of(n);
    !alternatives.is_empty()
        && alternatives
            .iter()
            .all(|a| a.node.schemas.iter().any(|s| !types_of(s).is_empty()))
        && !declares_type_of(node, value)
}

/// `missingDiscriminatorOf`: the discriminator a user object lacks, with
/// the value of the alternative it is written for.
pub fn missing_discriminator(node: Option<&Node>, value: &Value) -> Option<(String, Value)> {
    let n = node?;
    let d = discriminator_of(n)?;
    let property = get(d, "propertyName")?.as_str()?.to_owned();
    if has(value, &property) {
        return None;
    }
    let alternatives = alternatives_of(n);
    if alternatives.len() <= 1 {
        return None;
    }
    let own = written_for(n, &alternatives, value)?;
    let mapping = get(d, "mapping").and_then(Value::as_object);
    let mapped = mapping.and_then(|m| {
        m.iter()
            .find(|(_, v)| {
                v.as_str().is_some_and(|v| {
                    Some(v.rsplit('/').next().unwrap_or("")) == own.name.as_deref()
                })
            })
            .map(|(k, _)| k.clone())
    });
    let value = mapped.or_else(|| own.name.clone())?;
    Some((property, Value::String(value)))
}
