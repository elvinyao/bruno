//! OpenAPI 3.x and Swagger 2.0 → Bruno collection JSON, ported from
//! `openapi-to-bruno.js`, `swagger2-to-bruno.js` and `openapi-common.js`.
//! Schema composition is merged rather than flattened with Bruno's full
//! constraint solver, and request names drop Markdown with a small reader
//! instead of markdown-it.
use super::common::{self, sanitize_tag, sanitize_tags};
use super::js::{self, at, path, truthy};
use super::{uid, Issue};
use anyhow::{anyhow, Result};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The importer's `isOpenApiSpec` (OpenAPI 3 or Swagger 2).
pub fn is_openapi(data: &Value) -> bool {
    if !at(data, "info").is_object() {
        return false;
    }
    let non_blank = |k: &str| at(data, k).as_str().is_some_and(|s| !s.trim().is_empty());
    non_blank("openapi") || non_blank("swagger")
}

pub fn is_swagger2(data: &Value) -> bool {
    truthy(at(data, "swagger")) && js::string_of(at(data, "swagger")).starts_with('2')
}

/// Import options of the Import Collection dialog for OpenAPI.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// `tags` or `path`.
    pub group_by: String,
    /// `request` or `collection`.
    pub auth_placement: String,
    /// summary, operationId, description or path.
    pub request_name_source: String,
    /// Tags keep any text in OpenCollection (YAML) collections.
    pub yml: bool,
    /// The collection's existing auth, when syncing (unused by imports).
    pub collection_auth: Option<Value>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            group_by: "tags".into(),
            auth_placement: "request".into(),
            request_name_source: "summary".into(),
            yml: false,
            collection_auth: None,
        }
    }
}

impl Options {
    /// Options from the JS `options` argument.
    #[cfg(test)]
    pub fn from_json(v: &Value) -> Self {
        let text = |k: &str| at(v, k).as_str().map(str::to_owned);
        Self {
            group_by: text("groupBy").unwrap_or_else(|| "tags".into()),
            auth_placement: text("authPlacement").unwrap_or_default(),
            request_name_source: text("requestNameSource").unwrap_or_default(),
            yml: at(v, "collectionFormat").as_str() == Some("yml"),
            collection_auth: v.get("collectionAuth").cloned(),
        }
    }
}

// ---------------------------------------------------------------------------
// $ref resolution

/// Inline `#/...` references. A reference met again inside itself resolves
/// to `{}`, as Bruno's placeholder does. Bruno's JS shares one object per
/// reference; here every use is a copy. Each reference is resolved once and
/// cached; copies of a cached schema are what can grow without bound (a
/// graph that shares branches doubles at every level), so a copy bigger
/// than [`COPY_LIMIT`], or one that no longer fits in `budget`, is stubbed:
/// only that use of the schema is cut, the rest of the spec (its paths
/// included) is still read, and the reference is recorded in `stubbed` for
/// the import's warnings.
struct Resolver<'a> {
    root: &'a Value,
    /// `#/components/` for OpenAPI 3, any `#/` for Swagger 2.
    prefix: &'static str,
    named_maps: &'static [&'static str],
    done: HashMap<String, (Value, usize)>,
    stack: Vec<String>,
    budget: Cell<usize>,
    /// References stubbed because a copy was too big or nested too deep.
    stubbed: Vec<String>,
}

/// Nodes the resolver may copy out of cached references in all.
const REF_BUDGET: usize = 1_000_000;
/// The largest single copy of a cached reference.
const COPY_LIMIT: usize = 50_000;
/// Copies this small are always made: there is at most one per reference
/// the spec spells out, so they stay in proportion to the spec.
const SMALL_COPY: usize = 256;
/// References nested deeper than this resolve like a cycle.
const REF_DEPTH_LIMIT: usize = 64;
/// A resolved schema bigger than this is stored with its allOf merged, so
/// allOf chains that share branches (D0 → D1, D2; D1 → D2, D3; …) stay
/// linear in size.
const FLATTEN_AT: usize = 2_000;

const OAS_MAPS: &[&str] = &[
    "properties",
    "patternProperties",
    "definitions",
    "$defs",
    "dependentSchemas",
    "schemas",
    "responses",
    "parameters",
    "requestBodies",
    "headers",
    "securitySchemes",
    "links",
    "callbacks",
    "pathItems",
    "paths",
    "webhooks",
    "content",
    "encoding",
    "variables",
];
const SWAGGER_MAPS: &[&str] = &[
    "definitions",
    "parameters",
    "responses",
    "securityDefinitions",
    "paths",
    "properties",
    "headers",
];

fn pointer<'v>(root: &'v Value, reference: &str) -> Option<&'v Value> {
    let path = reference.strip_prefix('#')?;
    let mut node = root;
    for part in path.split('/').skip(1) {
        let key = part.replace("~1", "/").replace("~0", "~");
        node = match node {
            Value::Object(m) => m.get(&key)?,
            Value::Array(a) => a.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
        if !truthy(node) && !node.is_array() && !node.is_object() {
            return None;
        }
    }
    Some(node)
}

/// Where a resolved schema came from, for discriminator values.
const NAME_KEY: &str = "$$bruno-component";

fn cycle_stub(target: &Value) -> Value {
    let kind = match target.get("type") {
        Some(t) => t.clone(),
        None if target.get("properties").is_some() || target.get("allOf").is_some() => {
            "object".into()
        }
        None => return json!({}),
    };
    json!({"type": kind})
}

fn reference_only(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() == 1 && m.get("$ref").is_some_and(Value::is_string))
}

impl Resolver<'_> {
    /// Count one node. Plain nodes never stop: every reference is walked
    /// once, so they are bounded by the spec itself.
    fn spend(&self) {
        self.budget.set(self.budget.get().saturating_sub(1));
    }

    fn stub(&mut self, reference: &str, target: &Value) -> Value {
        if !self.stubbed.iter().any(|r| r == reference) {
            self.stubbed.push(reference.to_owned());
        }
        cycle_stub(target)
    }

    fn resolve(&mut self, v: &Value, map: bool) -> Value {
        self.spend();
        match v {
            Value::Array(a) => Value::Array(a.iter().map(|x| self.resolve(x, map)).collect()),
            Value::Object(m) => {
                if !map {
                    if let Some(reference) = m.get("$ref").and_then(Value::as_str) {
                        if reference.starts_with(self.prefix) {
                            return self.resolve_reference(v, reference);
                        }
                        if self.prefix == "#/" {
                            return v.clone();
                        }
                    }
                }
                let mut out = Map::new();
                for (key, value) in m {
                    let child = if map {
                        Some(self.resolve(value, false))
                    } else if key == "example" {
                        let data = self.example_data(value, &mut vec![]);
                        (!reference_only(&data)).then_some(data)
                    } else if key == "examples" {
                        self.examples(value)
                    } else {
                        let named = self.named_maps.contains(&key.as_str()) && value.is_object();
                        Some(self.resolve(value, named))
                    };
                    if let Some(child) = child {
                        out.insert(key.clone(), child);
                    }
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }

    fn resolve_reference(&mut self, v: &Value, reference: &str) -> Value {
        let Some(target) = pointer(self.root, reference) else {
            return v.clone();
        };
        if let Some((done, size)) = self.done.get(reference) {
            // A copy of a schema resolved before holds its nodes again.
            let left = self.budget.get();
            if *size > SMALL_COPY && (*size > COPY_LIMIT || *size > left) {
                return self.stub(reference, target);
            }
            self.budget.set(left.saturating_sub(*size));
            return done.clone();
        }
        if self.stack.iter().any(|r| r == reference) {
            // Bruno follows its placeholder for one more level:
            // the type survives, the properties do not.
            return cycle_stub(target);
        }
        if self.stack.len() >= REF_DEPTH_LIMIT {
            return self.stub(reference, target);
        }
        let target = target.clone();
        self.stack.push(reference.to_owned());
        let mut resolved = self.resolve(&target, false);
        self.stack.pop();
        let is_schema = reference.starts_with("#/components/schemas/")
            || reference.starts_with("#/definitions/");
        let mut size = node_count(&resolved);
        if is_schema && size > FLATTEN_AT && only_all_of(&resolved) {
            resolved = resolve_composition(&resolved);
            size = node_count(&resolved);
        }
        if let (Some(name), Some(m)) = (reference.rsplit('/').next(), resolved.as_object_mut()) {
            if is_schema {
                m.insert(NAME_KEY.into(), name.into());
            }
        }
        self.done
            .insert(reference.to_owned(), (resolved.clone(), size));
        resolved
    }

    /// Example data is copied as written, except a whole-value reference to
    /// `#/components/examples/...`, which is inlined.
    fn example_data(&mut self, data: &Value, inlining: &mut Vec<String>) -> Value {
        self.spend();
        if reference_only(data) {
            let reference = at(data, "$ref").as_str().unwrap_or("");
            if reference.starts_with("#/components/examples/")
                && inlining.iter().any(|r| r == reference)
            {
                // An example that refers back to itself stops there.
                return json!({});
            }
            if reference.starts_with("#/components/examples/") && self.budget.get() == 0 {
                if !self.stubbed.iter().any(|r| r == reference) {
                    self.stubbed.push(reference.to_owned());
                }
                return json!({});
            }
            if reference.starts_with("#/components/examples/") {
                if let Some(example) = pointer(self.root, reference) {
                    let inner = example
                        .get("value")
                        .or_else(|| example.get("dataValue"))
                        .cloned();
                    if let Some(inner) = inner {
                        inlining.push(reference.to_owned());
                        let out = self.example_data(&inner, inlining);
                        inlining.pop();
                        return out;
                    }
                }
            }
        }
        match data {
            Value::Array(a) => {
                Value::Array(a.iter().map(|x| self.example_data(x, inlining)).collect())
            }
            Value::Object(m) => Value::Object(
                m.iter()
                    .map(|(k, x)| (k.clone(), self.example_data(x, inlining)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn examples(&mut self, value: &Value) -> Option<Value> {
        match value {
            Value::Array(a) => {
                let values: Vec<Value> = a
                    .iter()
                    .map(|x| self.example_data(x, &mut vec![]))
                    .filter(|x| !reference_only(x))
                    .collect();
                (!values.is_empty()).then_some(Value::Array(values))
            }
            Value::Object(m) => {
                let mut out = Map::new();
                for (name, example) in m {
                    let reference = at(example, "$ref").as_str();
                    if self.prefix != "#/"
                        && reference.is_some_and(|r| {
                            r.starts_with("#/components/")
                                && !r.starts_with("#/components/examples/")
                        })
                    {
                        continue;
                    }
                    let resolved = if self.prefix == "#/" {
                        if reference_only(example) {
                            continue;
                        }
                        self.example_data(example, &mut vec![])
                    } else {
                        self.example_object(example)
                    };
                    if reference_only(&resolved)
                        || ["value", "dataValue"]
                            .iter()
                            .any(|k| resolved.get(*k).is_some_and(reference_only))
                    {
                        continue;
                    }
                    out.insert(name.clone(), resolved);
                }
                (!out.is_empty()).then_some(Value::Object(out))
            }
            other => Some(other.clone()),
        }
    }

    fn example_object(&mut self, example: &Value) -> Value {
        if let Some(reference) = at(example, "$ref").as_str() {
            if reference.starts_with("#/components/examples/") {
                if self.stack.iter().any(|r| r == reference) {
                    return json!({});
                }
                if let Some(target) = pointer(self.root, reference).cloned() {
                    self.stack.push(reference.to_owned());
                    let out = self.example_object(&target);
                    self.stack.pop();
                    return out;
                }
                return example.clone();
            }
        }
        match example {
            Value::Object(m) => Value::Object(
                m.iter()
                    .map(|(k, x)| {
                        let v = if k == "value" || k == "dataValue" {
                            self.example_data(x, &mut vec![])
                        } else {
                            self.resolve(x, false)
                        };
                        (k.clone(), v)
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

/// The spec with its references inlined, and the references that were
/// too big or too deep to inline (imported as an empty schema).
fn resolve_refs(spec: &Value, swagger: bool) -> (Value, Vec<String>) {
    let mut resolver = Resolver {
        root: spec,
        prefix: if swagger { "#/" } else { "#/components/" },
        named_maps: if swagger { SWAGGER_MAPS } else { OAS_MAPS },
        done: HashMap::new(),
        stack: vec![],
        budget: Cell::new(REF_BUDGET),
        stubbed: vec![],
    };
    let out = resolver.resolve(spec, false);
    (out, resolver.stubbed)
}

/// allOf is the schema's only composition keyword (merging it loses no
/// alternative a request could offer).
fn only_all_of(s: &Value) -> bool {
    at(s, "allOf").as_array().is_some_and(|a| !a.is_empty())
        && s.get("oneOf").is_none()
        && s.get("anyOf").is_none()
        && s.get("not").is_none()
}

fn node_count(v: &Value) -> usize {
    1 + match v {
        Value::Array(a) => a.iter().map(node_count).sum(),
        Value::Object(m) => m.values().map(node_count).sum(),
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Schema composition (merged)

fn has_composition(s: &Value) -> bool {
    s.is_object()
        && (["allOf", "oneOf", "anyOf"]
            .iter()
            .any(|k| at(s, k).as_array().is_some_and(|a| !a.is_empty()))
            || s.get("not").is_some())
}

fn has_alternatives(s: &Value) -> bool {
    ["oneOf", "anyOf"].iter().any(|k| {
        at(s, k).as_array().is_some_and(|a| {
            a.iter()
                .filter(|b| {
                    !(at(b, "type").as_str() == Some("null")
                        && b.as_object().is_some_and(|m| m.len() == 1))
                })
                .count()
                > 1
        })
    })
}

fn without_composition(s: &Value) -> Value {
    let mut out = s.clone();
    if let Some(m) = out.as_object_mut() {
        for k in ["allOf", "oneOf", "anyOf", "not"] {
            m.shift_remove(k);
        }
    }
    out
}

fn merge_into(base: &mut Map<String, Value>, other: &Value) {
    let Some(other) = other.as_object() else {
        return;
    };
    for (k, v) in other {
        match k.as_str() {
            "properties" => {
                let props = base.entry("properties").or_insert_with(|| json!({}));
                if let (Some(target), Some(src)) = (props.as_object_mut(), v.as_object()) {
                    for (name, prop) in src {
                        match target.get_mut(name) {
                            Some(existing) if existing.is_object() && prop.is_object() => {
                                let mut merged = existing.as_object().cloned().unwrap_or_default();
                                merge_into(&mut merged, prop);
                                *existing = Value::Object(merged);
                            }
                            _ => {
                                target.insert(name.clone(), prop.clone());
                            }
                        }
                    }
                }
            }
            "required" => {
                let req = base.entry("required").or_insert_with(|| json!([]));
                if let (Some(target), Some(src)) = (req.as_array_mut(), v.as_array()) {
                    for r in src {
                        if !target.contains(r) {
                            target.push(r.clone());
                        }
                    }
                }
            }
            _ => {
                if !base.contains_key(k) {
                    base.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

/// Give the discriminator property the chosen subtype's name (or its
/// mapping key) as its example.
fn label_discriminator(base: &mut Map<String, Value>, discriminator: &Value, chosen: &Value) {
    let (Some(property), Some(name)) = (
        at(discriminator, "propertyName").as_str(),
        chosen.get(NAME_KEY).and_then(Value::as_str),
    ) else {
        return;
    };
    let value = js::entries(at(discriminator, "mapping"))
        .into_iter()
        .find(|(_, target)| {
            target
                .as_str()
                .is_some_and(|t| t.rsplit('/').next() == Some(name))
        })
        .map(|(k, _)| k.clone())
        .unwrap_or_else(|| name.to_owned());
    let props = base.entry("properties").or_insert_with(|| json!({}));
    if let Some(props) = props.as_object_mut() {
        // Only a property some schema declares gets the label; it replaces
        // an example the property inherits.
        if let Some(p) = props.get_mut(property).and_then(Value::as_object_mut) {
            if !p.contains_key("enum") && !p.contains_key("const") {
                p.insert("example".into(), value.into());
            }
        }
    }
}

/// `resolveSchemaComposition`, simplified: allOf branches merge into the
/// schema, the first non-null oneOf/anyOf branch is taken.
fn resolve_composition(schema: &Value) -> Value {
    resolve_composition_depth(schema, 0)
}

fn resolve_composition_depth(schema: &Value, depth: usize) -> Value {
    if !has_composition(schema) || depth > 16 {
        return if depth > 16 {
            without_composition(schema)
        } else {
            schema.clone()
        };
    }
    // allOf branches first, in order; the schema's own keywords then refine
    // and win over what the branches declared.
    let mut base = Map::new();
    for branch in at(schema, "allOf")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let branch = resolve_composition_depth(branch, depth + 1);
        merge_into(&mut base, &branch);
    }
    let own = without_composition(schema);
    for (k, v) in own.as_object().cloned().unwrap_or_default() {
        if k == "properties" || k == "required" {
            merge_into(&mut base, &json!({ k: v }));
        } else {
            base.insert(k, v);
        }
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(branches) = at(schema, key).as_array() {
            let pick = branches
                .iter()
                .find(|b| {
                    at(b, "type").as_str() != Some("null") && b.get("const") != Some(&Value::Null)
                })
                .or_else(|| branches.first());
            if let Some(branch) = pick {
                let resolved = resolve_composition_depth(branch, depth + 1);
                merge_into(&mut base, &resolved);
                label_discriminator(&mut base, at(schema, "discriminator"), branch);
            }
        }
    }
    if schema.get(NAME_KEY).is_some() {
        let discriminator = base.get("discriminator").cloned().unwrap_or_default();
        label_discriminator(&mut base, &discriminator, schema);
    }
    base.shift_remove(NAME_KEY);
    if let Some(n) = schema.get(NAME_KEY) {
        base.insert(NAME_KEY.into(), n.clone());
    }
    Value::Object(base)
}

// ---------------------------------------------------------------------------
// Example generation

const EXAMPLE_VALUE_LIMIT: usize = 5000;

struct Gen {
    values: usize,
    depth: usize,
}

impl Gen {
    fn new() -> Self {
        Self {
            values: 0,
            depth: 0,
        }
    }
    fn count(&mut self) -> bool {
        self.values += 1;
        self.values <= EXAMPLE_VALUE_LIMIT
    }
    fn deeper<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> T,
        fallback: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if self.depth > 48 {
            return fallback(self);
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }
}

fn primitive_default(schema: &Value) -> Value {
    match at(schema, "type").as_str() {
        Some("integer" | "number") => 0.into(),
        Some("boolean") => false.into(),
        _ => "".into(),
    }
}

fn empty_json_body(schema: &Value, g: &mut Gen) -> Value {
    if !schema.is_object() {
        return json!({});
    }
    let mut out = Map::new();
    for (name, prop) in js::entries(at(schema, "properties")) {
        let value = g.deeper(|g| default_value_for_schema(prop, g), |_| "".into());
        out.insert(name.clone(), value);
    }
    Value::Object(out)
}

fn default_value_for_schema(raw: &Value, g: &mut Gen) -> Value {
    if !g.count() {
        return "".into();
    }
    let schema = resolve_composition(raw);
    default_value(&schema, g)
}

fn default_value(schema: &Value, g: &mut Gen) -> Value {
    if !schema.is_object() {
        return "".into();
    }
    if let Some(example) = schema.get("example") {
        return example.clone();
    }
    if let Some(c) = schema.get("const") {
        return c.clone();
    }
    if let Some(first) = at(schema, "enum").as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    if at(schema, "type").as_str() == Some("object") || truthy(at(schema, "properties")) {
        return empty_json_body(schema, g);
    }
    if at(schema, "type").as_str() == Some("array") {
        let items = at(schema, "items");
        if truthy(items) {
            let items = resolve_composition(items);
            return default_array(&items, g);
        }
        return json!([]);
    }
    primitive_default(schema)
}

fn default_array(items: &Value, g: &mut Gen) -> Value {
    if !items.is_object() {
        return json!([]);
    }
    if at(items, "type").as_str() == Some("object") || truthy(at(items, "properties")) {
        return json!([empty_json_body(items, g)]);
    }
    if let Some(example) = items.get("example") {
        return if example.is_array() {
            example.clone()
        } else {
            json!([example])
        };
    }
    let value = g.deeper(|g| default_value_for_schema(items, g), |_| "".into());
    if value == json!("") || value == json!(0) || value == json!(false) {
        json!([])
    } else {
        json!([value])
    }
}

/// `getExampleFromSchema`.
fn example_from_schema(raw: &Value) -> Value {
    let mut g = Gen::new();
    let schema = resolve_composition(raw);
    if !schema.is_object() {
        return "".into();
    }
    if let Some(example) = schema.get("example") {
        return example.clone();
    }
    let kind = at(&schema, "type").as_str();
    if kind == Some("object")
        || (truthy(at(&schema, "properties")) && at(&schema, "type").is_null())
    {
        return empty_json_body(&schema, &mut g);
    }
    if kind == Some("array") {
        let items = at(&schema, "items");
        if !truthy(items) {
            return json!([]);
        }
        let items = resolve_composition(items);
        if !items.is_object() {
            return json!([]);
        }
        if at(&items, "type").as_str() == Some("object") || truthy(at(&items, "properties")) {
            return json!([empty_json_body(&items, &mut g)]);
        }
        return match at(&items, "type").as_str() {
            Some("integer" | "number" | "boolean" | "string") => json!([primitive_default(&items)]),
            _ => json!([]),
        };
    }
    primitive_default(&schema)
}

fn json_body(raw: &Value) -> String {
    let mut g = Gen::new();
    let schema = resolve_composition(raw);
    let value = if let Some(example) = schema.get("example") {
        example.clone()
    } else if at(&schema, "type").as_str() == Some("array") {
        let items = at(&schema, "items");
        if truthy(items) {
            json!([default_value_for_schema(items, &mut g)])
        } else {
            json!([])
        }
    } else {
        empty_json_body(&schema, &mut g)
    };
    js::stringify(&value, 2)
}

/// `buildXmlBody`.
fn xml_body(raw: &Value) -> String {
    if !truthy(raw) {
        return String::new();
    }
    let schema = resolve_composition(raw);
    if let Some(Value::String(s)) = schema.get("example") {
        return s.clone();
    }
    let example = schema
        .get("example")
        .filter(|e| e.is_object() || e.is_array())
        .cloned();
    let chooses = example.is_some() && raw.get("example").is_some() && has_alternatives(raw);
    let properties = if chooses {
        None
    } else {
        schema.get("properties").filter(|p| truthy(p)).cloned()
    };
    if properties.is_none() && example.is_none() {
        return String::new();
    }
    let root = path(&schema, "xml.name")
        .as_str()
        .unwrap_or("root")
        .to_owned();
    let mut g = Gen::new();
    fn element(
        name: &str,
        raw: &Value,
        given: Option<&Value>,
        indent: &str,
        g: &mut Gen,
    ) -> Option<String> {
        let within = given.is_some() || g.count();
        let prop = resolve_composition(if raw.is_object() { raw } else { &Value::Null });
        let xml_name = path(&prop, "xml.name").as_str().unwrap_or(name).to_owned();
        if truthy(path(&prop, "xml.attribute")) {
            return None;
        }
        let wrap = |children: Vec<String>| {
            if children.is_empty() {
                format!("{indent}<{xml_name}></{xml_name}>")
            } else {
                format!(
                    "{indent}<{xml_name}>\n{}\n{indent}</{xml_name}>",
                    children.join("\n")
                )
            }
        };
        if !within {
            return Some(wrap(vec![]));
        }
        let deeper = format!("{indent}  ");
        if let Some(Value::Object(m)) = given {
            let children = m
                .iter()
                .filter_map(|(k, v)| {
                    element(k, at(at(&prop, "properties"), k), Some(v), &deeper, g)
                })
                .collect();
            return Some(wrap(children));
        }
        if at(&prop, "type").as_str() == Some("object") || truthy(at(&prop, "properties")) {
            if g.depth > 24 {
                return Some(wrap(vec![]));
            }
            g.depth += 1;
            let children = js::entries(at(&prop, "properties"))
                .into_iter()
                .filter_map(|(k, p)| element(k, p, None, &deeper, g))
                .collect();
            g.depth -= 1;
            return Some(wrap(children));
        }
        let content = match given {
            Some(v) if !v.is_null() => js::string_of(v),
            _ => String::new(),
        };
        Some(format!("{indent}<{xml_name}>{content}</{xml_name}>"))
    }
    let attributes: Vec<String> = properties
        .as_ref()
        .map(|p| {
            js::entries(p)
                .into_iter()
                .filter_map(|(name, p)| {
                    let p = resolve_composition(p);
                    truthy(path(&p, "xml.attribute")).then(|| {
                        let attr = path(&p, "xml.name").as_str().unwrap_or(name).to_owned();
                        let value = example
                            .as_ref()
                            .and_then(|e| e.get(name))
                            .filter(|v| !v.is_null())
                            .map(js::string_of)
                            .unwrap_or_default();
                        format!("{attr}=\"{value}\"")
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let children: Vec<String> = match &properties {
        Some(p) => js::entries(p)
            .into_iter()
            .filter_map(|(k, prop)| {
                let value = example.as_ref().and_then(|e| e.get(k)).filter(|_| true);
                element(k, prop, value, "  ", &mut g)
            })
            .collect(),
        None => js::entries(example.as_ref().unwrap_or(&Value::Null))
            .into_iter()
            .filter_map(|(k, v)| element(k, &json!({}), Some(v), "  ", &mut g))
            .collect(),
    };
    let attrs = if attributes.is_empty() {
        String::new()
    } else {
        format!(" {}", attributes.join(" "))
    };
    let kids = if children.is_empty() {
        String::new()
    } else {
        format!("\n{}\n", children.join("\n"))
    };
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{root}{attrs}>{kids}</{root}>")
}

fn form_value(value: Option<&Value>, inherited: bool) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::Object(_)) if inherited => String::new(),
        Some(v) => js::string_of(v),
    }
}

fn form_fields(raw: &Value) -> Vec<(String, Value, String)> {
    let schema = resolve_composition(raw);
    if let Some(Value::Object(example)) = schema.get("example") {
        let inherited = raw.get("example").is_none();
        return example
            .iter()
            .map(|(name, v)| (name.clone(), json!({}), form_value(Some(v), inherited)))
            .collect();
    }
    js::entries(at(&schema, "properties"))
        .into_iter()
        .map(|(name, raw_prop)| {
            let prop = resolve_composition(raw_prop);
            let inherited = raw_prop.get("example").is_none() && raw_prop.get("default").is_none();
            let value = prop
                .get("example")
                .filter(|v| !v.is_null())
                .or_else(|| prop.get("default").filter(|v| !v.is_null()));
            let value = match value {
                Some(v) => form_value(Some(v), inherited),
                None => String::new(),
            };
            (name.clone(), prop, value)
        })
        .collect()
}

fn text_example(raw: &Value) -> String {
    let schema = resolve_composition(raw);
    let inherited = raw.get("example").is_none();
    match schema.get("example") {
        None => String::new(),
        Some(Value::Object(_)) if inherited => String::new(),
        Some(v) => js::string_of(v),
    }
}

fn json_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[\w\-.+]+/([\w\-.+]+\+)?json$").expect("regex"))
}
fn xml_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[\w\-.+]+/([\w\-.+]+\+)?xml$").expect("regex"))
}
fn html_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[\w\-.+]+/([\w\-.+]+\+)?html$").expect("regex"))
}

/// The body mode `BODY_TYPE_HANDLERS` picks for a content type.
fn body_mode(mime: &str) -> Option<&'static str> {
    if json_re().is_match(mime) {
        Some("json")
    } else if mime == "application/x-www-form-urlencoded" {
        Some("formUrlEncoded")
    } else if mime == "multipart/form-data" {
        Some("multipartForm")
    } else if xml_re().is_match(mime) || mime == "application/xml" {
        Some("xml")
    } else if mime == "application/sparql-query" {
        Some("sparql")
    } else if mime.starts_with("text/") || mime == "application/octet-stream" || mime == "*/*" {
        Some("text")
    } else {
        None
    }
}

/// Fill `body` for `mode` from a (raw) schema, as the JS handlers do.
fn fill_body(body: &mut Value, mode: &str, schema: Option<&Value>) {
    match mode {
        "json" => {
            if let Some(s) = schema.filter(|s| truthy(s)) {
                body["json"] = json_body(s).into();
            }
        }
        "formUrlEncoded" => {
            if let Some(s) = schema.filter(|s| truthy(s)) {
                for (name, prop, value) in form_fields(s) {
                    body["formUrlEncoded"].as_array_mut().expect("array").push(json!({
                        "uid": uid(), "name": name, "value": value,
                        "description": at(&prop, "description").as_str().unwrap_or(""), "enabled": true
                    }));
                }
            }
        }
        "multipartForm" => {
            if let Some(s) = schema.filter(|s| truthy(s)) {
                for (name, prop, value) in form_fields(s) {
                    let file = at(&prop, "type").as_str() == Some("string")
                        && at(&prop, "format").as_str() == Some("binary");
                    body["multipartForm"].as_array_mut().expect("array").push(json!({
                        "uid": uid(), "type": if file { "file" } else { "text" }, "name": name,
                        "value": if file { json!([]) } else { json!(value) },
                        "description": at(&prop, "description").as_str().unwrap_or(""), "enabled": true
                    }));
                }
            }
        }
        "xml" => body["xml"] = xml_body(schema.unwrap_or(&Value::Null)).into(),
        "sparql" => body["sparql"] = text_example(schema.unwrap_or(&Value::Null)).into(),
        "text" => body["text"] = text_example(schema.unwrap_or(&Value::Null)).into(),
        _ => {}
    }
}

fn response_body_type(content_type: &str) -> &'static str {
    let c = content_type.to_lowercase();
    if json_re().is_match(&c) {
        "json"
    } else if xml_re().is_match(&c) {
        "xml"
    } else if html_re().is_match(&c) {
        "html"
    } else {
        "text"
    }
}

fn status_text(code: i64) -> &'static str {
    match code {
        100 => "Continue",
        101 => "Switching Protocols",
        102 => "Processing",
        103 => "Early Hints",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        208 => "Already Reported",
        226 => "IM Used",
        300 => "Multiple Choice",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        306 => "unused",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Entity",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => "Unknown",
    }
}

/// `createBrunoExample`.
fn bruno_example(
    item: &Value,
    value: &Value,
    name: &str,
    description: &Value,
    status: &str,
    content_type: Option<&str>,
    request_body: Option<(&Value, &str)>,
) -> Value {
    let sanitized = name.replace("\r\n", " ").replace('\n', " ");
    let sanitized = sanitized.trim();
    let name = if sanitized.is_empty() {
        format!("{status} Response")
    } else {
        sanitized.to_owned()
    };
    let numeric = common::js_number(status);
    let status_value = numeric
        .as_f64()
        .filter(|f| f.is_finite())
        .map(|_| numeric.clone())
        .unwrap_or(Value::Null);
    let status_text_value = match status_value.as_f64() {
        Some(f) if f != 0.0 => Value::from(status_text(f as i64)),
        _ => Value::Null,
    };
    let body = &item["request"]["body"];
    let mut body_copy = json!({
        "mode": body["mode"], "json": body["json"], "text": body["text"], "xml": body["xml"],
        "sparql": match &body["sparql"] { v if truthy(v) => v.clone(), _ => Value::Null },
        "formUrlEncoded": body["formUrlEncoded"].as_array().cloned().unwrap_or_default(),
        "multipartForm": body["multipartForm"].as_array().cloned().unwrap_or_default()
    });
    let kind = response_body_type(content_type.unwrap_or(""));
    let kind = if content_type.is_none() { "text" } else { kind };
    let content = if kind == "xml" && (value.is_object() || value.is_array()) {
        xml_body(&json!({"example": value})).into()
    } else if value.is_object() || value.is_array() || value.is_null() {
        js::stringify(value, 2).into()
    } else {
        value.clone()
    };
    let headers = match content_type {
        Some(ct) => {
            json!([{"uid": uid(), "name": "Content-Type", "value": ct, "description": "", "enabled": true}])
        }
        None => json!([]),
    };
    if let Some((schema, ct)) = request_body {
        let ct = ct.to_lowercase();
        if let Some(mode) = body_mode(&ct) {
            body_copy["mode"] = mode.into();
            if mode == "formUrlEncoded" {
                body_copy["formUrlEncoded"] = json!([]);
            } else if mode == "multipartForm" {
                body_copy["multipartForm"] = json!([]);
            }
            fill_body(&mut body_copy, mode, Some(schema));
        }
    }
    let mut ex = json!({
        "uid": uid(),
        "itemUid": item["uid"],
        "name": name,
        "type": "http-request",
        "request": {
            "url": item["request"]["url"], "method": item["request"]["method"],
            "headers": item["request"]["headers"], "params": item["request"]["params"],
            "body": body_copy
        },
        "response": {
            "status": status_value, "statusText": status_text_value, "headers": headers,
            "body": {"type": kind, "content": content}
        }
    });
    if !description.is_null() {
        ex["description"] = description.clone();
    }
    ex
}

// ---------------------------------------------------------------------------
// Request names

const NAME_MAX_LENGTH: usize = 100;
const NAME_MAX_BYTES: usize = 200;
const NAME_SOURCE_MAX: usize = 10000;

/// `normalizeItemName`.
pub fn normalize_item_name(name: &str) -> String {
    let collapsed = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    trimmed
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned()
}

fn fits(name: &str) -> bool {
    name.chars().count() <= NAME_MAX_LENGTH && name.len() <= NAME_MAX_BYTES
}

fn cap_name(text: &str) -> String {
    let name = normalize_item_name(text);
    if fits(&name) {
        return name;
    }
    let chars: Vec<char> = name.chars().collect();
    let (mut end, mut bytes) = (0, 0);
    while end < chars.len() {
        bytes += chars[end].len_utf8();
        if end + 1 > NAME_MAX_LENGTH || bytes > NAME_MAX_BYTES {
            break;
        }
        end += 1;
    }
    let cut: String = chars[..end].iter().collect();
    let next_is_space = chars.get(end).is_some_and(|c| c.is_whitespace());
    let word_cut = if next_is_space {
        cut.clone()
    } else {
        match cut.trim_end().rfind(char::is_whitespace) {
            Some(i) if !cut.ends_with(char::is_whitespace) => cut[..i].trim_end().to_owned(),
            _ => cut.trim_end().to_owned(),
        }
    };
    let shortened = if word_cut.chars().count() * 2 >= cut.chars().count() {
        word_cut
    } else {
        cut
    };
    let shortened = shortened
        .trim_end_matches(|c: char| c.is_whitespace() || ",;:([{\u{2013}\u{2014}-".contains(c));
    normalize_item_name(shortened)
}

/// Plain text lines of a Markdown text: emphasis, code marks, links and
/// HTML tags are dropped; tables and fenced code are skipped.
fn markdown_lines(text: &str) -> Vec<String> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static EMPH: OnceLock<Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("regex"));
    let tag = TAG.get_or_init(|| Regex::new(r"</?[A-Za-z][^>]*>").expect("regex"));
    let emph = EMPH.get_or_init(|| Regex::new(r"(\*\*|__|\*|`|~~)").expect("regex"));
    let text: String = text.chars().take(NAME_SOURCE_MAX).collect();
    let mut lines = vec![];
    let mut fenced = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced || t.starts_with('|') || t.starts_with("    ") {
            continue;
        }
        let t = t.trim_start_matches('#').trim_start_matches('>').trim();
        let t = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
            .unwrap_or(t);
        let t = link.replace_all(t, "$1");
        let t = tag.replace_all(&t, "");
        let t = emph.replace_all(&t, "");
        let t = t
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"");
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            lines.push(t);
        }
    }
    lines
}

fn first_sentence(text: &str) -> String {
    static LIST: OnceLock<Regex> = OnceLock::new();
    let list = LIST.get_or_init(|| Regex::new(r"^\d+[.)]\s+").expect("regex"));
    let number = list.find(text).map(|m| m.as_str()).unwrap_or("");
    let body = &text[number.len()..];
    let chars: Vec<(usize, char)> = body.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        if matches!(c, '.' | '!' | '?') && (i == 0 || !matches!(chars[i - 1].1, '.' | '!' | '?')) {
            let mut j = i;
            while j < chars.len() && matches!(chars[j].1, '.' | '!' | '?') {
                j += 1;
            }
            while j < chars.len()
                && matches!(chars[j].1, '"' | '\'' | '\u{2019}' | '\u{201D}' | ')' | ']')
            {
                j += 1;
            }
            if j < chars.len() && chars[j].1.is_whitespace() {
                let before: String = body[..pos]
                    .chars()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let lower = before.to_lowercase();
                let abbreviation = c == '.'
                    && ["e.g", "i.e", "etc", "vs", "cf", "approx", "incl"]
                        .iter()
                        .any(|a| {
                            lower.ends_with(a)
                                && lower[..lower.len() - a.len()]
                                    .chars()
                                    .last()
                                    .is_none_or(|p| !p.is_alphanumeric())
                        });
                if !abbreviation {
                    let end = chars[j].0;
                    return format!("{number}{}", &body[..end]);
                }
            }
            i = j.max(i + 1);
            continue;
        }
        if matches!(c, '\u{3002}' | '\u{FF01}' | '\u{FF1F}') {
            let mut j = i;
            while j < chars.len() && matches!(chars[j].1, '\u{3002}' | '\u{FF01}' | '\u{FF1F}') {
                j += 1;
            }
            while j < chars.len()
                && matches!(
                    chars[j].1,
                    '\u{300D}' | '\u{300F}' | '\u{FF09}' | '\u{201D}' | '\u{2019}'
                )
            {
                j += 1;
            }
            let end = chars.get(j).map_or(body.len(), |x| x.0);
            return format!("{number}{}", body[..end].trim_end_matches('\u{3002}'));
        }
        i += 1;
    }
    text.to_owned()
}

fn spec_text(v: &Value) -> String {
    match v {
        Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => js::number_text(n),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

fn summary_name(summary: &str) -> String {
    let written = normalize_item_name(summary);
    if !summary.contains(['\r', '\n']) && fits(&written) {
        return written;
    }
    let name = normalize_item_name(&markdown_lines(summary).join(" "));
    if fits(&name) {
        name
    } else {
        cap_name(&first_sentence(&name))
    }
}

fn description_name(description: &str) -> String {
    let first = markdown_lines(description)
        .into_iter()
        .next()
        .unwrap_or_default();
    cap_name(&first_sentence(&first))
}

fn identifier_name(text: &str) -> String {
    cap_name(&text.chars().take(NAME_SOURCE_MAX).collect::<String>())
}

fn file_key(name: &str) -> String {
    common::sanitize_name(name).to_lowercase()
}

fn unique_file_base(base: &str, method: &str, used: &mut HashSet<String>) -> String {
    let mut unique = base.to_owned();
    if used.contains(&file_key(&unique)) {
        unique = format!("{base} ({})", method.to_uppercase());
    }
    let mut counter = 1;
    while used.contains(&file_key(&unique)) {
        unique = format!("{base} ({counter})");
        counter += 1;
    }
    used.insert(file_key(&unique));
    unique
}

/// `getRequestName`: the name, and a file name when it differs.
fn request_name(req: &Req, source: &str, used: &mut HashSet<String>) -> (String, Option<String>) {
    const SOURCES: [&str; 4] = ["summary", "operationId", "description", "path"];
    let preferred = if SOURCES.contains(&source) {
        source
    } else {
        "summary"
    };
    let fields: Vec<&str> = if preferred == "path" {
        vec![]
    } else {
        std::iter::once(preferred)
            .chain(
                SOURCES
                    .iter()
                    .copied()
                    .filter(|s| *s != preferred && *s != "path"),
            )
            .collect()
    };
    let op = &req.operation;
    let usable = |n: String| {
        if common::sanitize_name(&n).is_empty() {
            String::new()
        } else {
            n
        }
    };
    let field_name = fields.iter().fold(String::new(), |name, field| {
        if !name.is_empty() {
            return name;
        }
        usable(match *field {
            "summary" => summary_name(&spec_text(at(op, "summary"))),
            "operationId" => identifier_name(&spec_text(at(op, "operationId"))),
            _ => description_name(&spec_text(at(op, "description"))),
        })
    });
    let path_name = identifier_name(&req.original_path);
    let method_path = identifier_name(&format!(
        "{} {}",
        req.method.to_uppercase(),
        req.original_path
    ));
    let name = if !field_name.is_empty() {
        field_name.clone()
    } else if !path_name.is_empty() {
        path_name
    } else {
        method_path.clone()
    };
    let base = if field_name.is_empty() {
        method_path
    } else {
        field_name
    };
    let base = unique_file_base(&base, &req.method, used);
    if base == name {
        (name, None)
    } else {
        (name, Some(format!("{base}.bru")))
    }
}

// ---------------------------------------------------------------------------
// Parameters

fn serialize_param(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Object(_) | Value::Array(_) => js::stringify(v, 0),
        other => js::string_of(other),
    }
}

#[derive(Clone)]
struct Entry {
    name: Option<String>,
    value: String,
    enabled: bool,
}

fn entry(value: String, enabled: bool) -> Entry {
    Entry {
        name: None,
        value,
        enabled,
    }
}

fn entries_from_value(val: &Value, param: &Value) -> Option<Vec<Entry>> {
    let query = matches!(at(param, "in").as_str(), Some("query" | "querystring"));
    let style = at(param, "style");
    let form = query && (style.is_null() || style.as_str() == Some("form"));
    let explode = at(param, "explode").as_bool().unwrap_or(form);
    let delimiter = if query {
        match style.as_str() {
            Some("pipeDelimited") => "|",
            Some("spaceDelimited") => " ",
            _ => ",",
        }
    } else {
        ","
    };
    match val {
        Value::Array(a) => {
            if a.is_empty() {
                return None;
            }
            let members: Vec<String> = a.iter().map(serialize_param).collect();
            Some(if form && explode {
                members.into_iter().map(|v| entry(v, true)).collect()
            } else {
                vec![entry(members.join(delimiter), true)]
            })
        }
        Value::Object(m) => {
            if m.is_empty() {
                return None;
            }
            if form && explode {
                return Some(
                    m.iter()
                        .map(|(k, v)| Entry {
                            name: Some(k.clone()),
                            value: serialize_param(v),
                            enabled: true,
                        })
                        .collect(),
                );
            }
            let flat: Vec<String> = if explode {
                m.iter()
                    .map(|(k, v)| format!("{k}={}", serialize_param(v)))
                    .collect()
            } else {
                m.iter()
                    .flat_map(|(k, v)| [k.clone(), serialize_param(v)])
                    .collect()
            };
            Some(vec![entry(flat.join(delimiter), true)])
        }
        other => {
            let value = serialize_param(other);
            (!value.is_empty()).then(|| vec![entry(value, true)])
        }
    }
}

fn param_schema(param: &Value) -> Value {
    let raw = match at(param, "schema") {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    };
    let mut schema = resolve_composition(&raw);
    if !schema.is_object() {
        schema = json!({});
    }
    if let Some(items) = schema.get("items").cloned() {
        if has_composition(&items) {
            let mut items = resolve_composition(&items);
            if let Some(m) = items.as_object_mut() {
                for k in ["example", "default"] {
                    if m.get(k).is_some_and(Value::is_object) {
                        m.shift_remove(k);
                    }
                }
            }
            schema["items"] = items;
        }
    }
    schema
}

fn declared_values(param: &Value, schema: &Value) -> Vec<Option<Value>> {
    let mut values = vec![param.get("example").cloned()];
    for ex in js::items(at(param, "examples")) {
        let v = if ex.is_object() {
            ex.get("dataValue").or_else(|| ex.get("value")).cloned()
        } else {
            None
        };
        values.push(v);
    }
    values.push(schema.get("default").cloned());
    values.push(schema.get("example").cloned());
    values.push(
        at(schema, "examples")
            .as_array()
            .and_then(|a| a.first().cloned()),
    );
    values
}

fn entries_from_declared(param: &Value, schema: &Value) -> Option<Vec<Entry>> {
    declared_values(param, schema)
        .into_iter()
        .flatten()
        .find_map(|v| entries_from_value(&v, param))
}

fn enum_entries(list: &[Value], default: Option<&Value>, required: bool) -> Vec<Entry> {
    let default = default.map(js::string_of);
    list.iter()
        .enumerate()
        .map(|(i, v)| {
            let text = js::string_of(v);
            let first = list.iter().position(|x| x == v) == Some(i) && i == 0;
            let enabled = default.as_ref().is_some_and(|d| *d == text)
                || (default.is_none() && first && required);
            entry(text, enabled)
        })
        .collect()
}

fn parameter_entries(param: &Value, fallback: Option<&Value>) -> Vec<Entry> {
    let schema = param_schema(param);
    let required = truthy(at(param, "required"));
    if let Some(list) = at(&schema, "enum").as_array().filter(|l| !l.is_empty()) {
        return enum_entries(list, schema.get("default"), required);
    }
    let items = at(&schema, "items");
    if at(&schema, "type").as_str() == Some("array") {
        if let Some(list) = at(items, "enum").as_array().filter(|l| !l.is_empty()) {
            if let Some(declared) = entries_from_declared(param, &schema) {
                return declared;
            }
            return enum_entries(list, items.get("default"), required);
        }
    }
    if let Some(declared) = entries_from_declared(param, &schema) {
        return declared;
    }
    let mut enabled = required || declared_values(param, &schema).iter().any(Option::is_some);
    if let Some(fallback) = fallback {
        if let Some(e) = entries_from_value(fallback, param) {
            return e;
        }
    }
    if (at(&schema, "nullable") == &Value::Bool(true)
        || at(param, "allowEmptyValue") == &Value::Bool(true))
        && !required
    {
        enabled = false;
    }
    if at(&schema, "type").as_str() == Some("array") && truthy(items) {
        let value = if let Some(e) = items.get("example") {
            js::string_of(e)
        } else if let Some(first) = at(items, "enum").as_array().and_then(|a| a.first()) {
            js::string_of(first)
        } else if let Some(d) = items.get("default") {
            js::string_of(d)
        } else {
            String::new()
        };
        return vec![entry(value, enabled)];
    }
    if let Some(min) = schema.get("minimum") {
        return vec![entry(js::string_of(min), enabled)];
    }
    vec![entry(String::new(), enabled)]
}

fn declares_value(schema: &Value) -> bool {
    schema.get("example").is_some()
        || schema.get("default").is_some()
        || at(schema, "examples")
            .as_array()
            .is_some_and(|a| !a.is_empty())
        || at(schema, "enum").as_array().is_some_and(|a| !a.is_empty())
}

fn expandable_schema(param: &Value) -> Option<Value> {
    let schema = at(param, "schema");
    if !schema.is_object() {
        return None;
    }
    let kept_whole =
        !matches!(at(param, "in").as_str(), Some("header" | "path")) && has_alternatives(schema);
    if has_composition(schema) && !kept_whole {
        let resolved = resolve_composition(schema);
        if truthy(at(&resolved, "properties")) {
            return Some(resolved);
        }
    }
    truthy(at(schema, "properties")).then(|| schema.clone())
}

fn temp_param(param: &Value, name: &str, prop_schema: Value, required: bool) -> Value {
    let mut p = param.clone();
    if let Some(m) = p.as_object_mut() {
        m.shift_remove("example");
        m.shift_remove("examples");
        m.insert("name".into(), name.into());
        m.insert("schema".into(), prop_schema);
        m.insert("required".into(), required.into());
    }
    p
}

fn prop_with_parent_example(prop: &Value, parent_example: &Value, name: &str) -> Value {
    match (prop.get("example"), parent_example.get(name)) {
        (None, Some(v)) => {
            let mut p = if prop.is_object() {
                prop.clone()
            } else {
                json!({})
            };
            p["example"] = v.clone();
            p
        }
        _ => prop.clone(),
    }
}

fn object_value(param: &Value, schema: &Value) -> Value {
    let example = match at(schema, "example") {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    };
    let required: Vec<&Value> = at(schema, "required")
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let mut out = Map::new();
    for (name, raw) in js::entries(at(schema, "properties")) {
        let prop = resolve_composition(raw);
        let prop = if prop.is_object() { prop } else { json!({}) };
        let prop_schema = prop_with_parent_example(&prop, &example, name);
        let is_required = required.iter().any(|r| r.as_str() == Some(name));
        let entries = parameter_entries(
            &temp_param(param, name, prop_schema.clone(), is_required),
            None,
        );
        let picked = entries.iter().find(|e| e.enabled).or(entries.first());
        if let Some(p) = picked {
            if !p.value.is_empty() || declares_value(&prop_schema) {
                out.insert(name.clone(), p.value.clone().into());
            }
        }
    }
    Value::Object(out)
}

fn push_param(
    item: &mut Value,
    location: &str,
    name: &str,
    value: &str,
    description: &str,
    enabled: bool,
) {
    match location {
        "query" | "querystring" | "path" => {
            let kind = if location == "path" { "path" } else { "query" };
            item["request"]["params"].as_array_mut().expect("array").push(json!({
                "uid": uid(), "name": name, "value": value, "description": description, "enabled": enabled, "type": kind
            }));
        }
        "header" => {
            item["request"]["headers"].as_array_mut().expect("array").push(json!({
                "uid": uid(), "name": name, "value": value, "description": description, "enabled": enabled
            }));
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Auth

fn auth_template() -> Value {
    json!({"mode": "none", "basic": null, "bearer": null, "digest": null, "apikey": null, "oauth2": null})
}

fn oauth2_flow(scheme: &Value) -> (&'static str, Value) {
    let flows = match at(scheme, "flows") {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    };
    let (grant, key) = if truthy(at(&flows, "authorizationCode")) {
        ("authorization_code", "authorizationCode")
    } else if truthy(at(&flows, "implicit")) {
        ("implicit", "implicit")
    } else if truthy(at(&flows, "password")) {
        ("password", "password")
    } else {
        ("client_credentials", "clientCredentials")
    };
    let config = match at(&flows, key) {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    };
    (grant, config)
}

fn or_text(v: &Value, fallback: &str) -> Value {
    if truthy(v) {
        v.clone()
    } else {
        fallback.into()
    }
}

fn oauth2_config(
    grant: &str,
    auth_url: &Value,
    token_url: &Value,
    refresh_url: &Value,
    scope: String,
) -> Value {
    json!({
        "grantType": grant,
        "authorizationUrl": or_text(auth_url, "{{oauth_authorize_url}}"),
        "accessTokenUrl": or_text(token_url, "{{oauth_token_url}}"),
        "refreshTokenUrl": or_text(refresh_url, "{{oauth_refresh_url}}"),
        "callbackUrl": "{{oauth_callback_url}}",
        "clientId": "{{oauth_client_id}}",
        "clientSecret": "{{oauth_client_secret}}",
        "scope": scope,
        "state": "{{oauth_state}}",
        "credentialsPlacement": "header",
        "tokenPlacement": "header",
        "tokenHeaderPrefix": "Bearer",
        "autoFetchToken": false,
        "autoRefreshToken": true
    })
}

fn scopes_text(scopes: &Value) -> String {
    match scopes {
        Value::Array(a) => a.iter().map(js::string_of).collect::<Vec<_>>().join(" "),
        Value::Object(m) => m.keys().cloned().collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

/// `buildCollectionAuth` (OpenAPI 3 security scheme or Swagger 2 definition).
fn collection_auth(scheme: Option<&Value>, swagger: bool) -> Value {
    let mut auth = auth_template();
    let Some(s) = scheme.filter(|s| truthy(s)) else {
        return auth;
    };
    let kind = at(s, "type").as_str().unwrap_or("");
    let http = at(s, "scheme").as_str();
    if (swagger && kind == "basic") || (!swagger && kind == "http" && http == Some("basic")) {
        auth["mode"] = "basic".into();
        auth["basic"] = json!({"username": "{{username}}", "password": "{{password}}"});
    } else if !swagger && kind == "http" && http == Some("bearer") {
        auth["mode"] = "bearer".into();
        auth["bearer"] = json!({"token": "{{token}}"});
    } else if !swagger && kind == "http" && http == Some("digest") {
        auth["mode"] = "digest".into();
        auth["digest"] = json!({"username": "{{username}}", "password": "{{password}}"});
    } else if kind == "apiKey" {
        auth["mode"] = "apikey".into();
        let placement = if at(s, "in").as_str() == Some("query") {
            "queryparams"
        } else {
            "header"
        };
        let mut apikey = json!({"value": "{{apiKey}}", "placement": placement});
        if let Some(name) = s.get("name") {
            apikey["key"] = name.clone();
        }
        auth["apikey"] = apikey;
    } else if kind == "oauth2" {
        auth["mode"] = "oauth2".into();
        auth["oauth2"] = if swagger {
            swagger_oauth2(s, None)
        } else {
            let (grant, flow) = oauth2_flow(s);
            oauth2_config(
                grant,
                at(&flow, "authorizationUrl"),
                at(&flow, "tokenUrl"),
                at(&flow, "refreshUrl"),
                scopes_text(at(&flow, "scopes")),
            )
        };
    }
    auth
}

fn swagger_oauth2(def: &Value, requested: Option<&Value>) -> Value {
    let grant = match at(def, "flow").as_str() {
        Some("implicit") => "implicit",
        Some("password") => "password",
        Some("application") => "client_credentials",
        Some("accessCode") => "authorization_code",
        _ => "client_credentials",
    };
    let scope = match requested
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
    {
        Some(a) => a.iter().map(js::string_of).collect::<Vec<_>>().join(" "),
        None => scopes_text(&match at(def, "scopes") {
            v if truthy(v) => v.clone(),
            _ => json!({}),
        }),
    };
    oauth2_config(
        grant,
        at(def, "authorizationUrl"),
        at(def, "tokenUrl"),
        &Value::Null,
        scope,
    )
}

fn requirement_scheme(req: &Value) -> Option<String> {
    req.as_object().and_then(|m| m.keys().next().cloned())
}

fn operation_scheme(security: &Value) -> Option<String> {
    security
        .as_array()
        .and_then(|a| a.first())
        .and_then(requirement_scheme)
}

#[derive(Clone)]
struct CollectionScheme {
    name: String,
    scheme: Value,
    promoted: bool,
}

fn opts_out(security: &Value, scheme: Option<&CollectionScheme>) -> bool {
    match security.as_array() {
        Some(a) => a
            .iter()
            .all(|r| r.as_object().is_some_and(|m| m.is_empty())),
        None => scheme.is_some_and(|s| s.promoted),
    }
}

fn inherits(security: &Value, scheme: Option<&CollectionScheme>) -> bool {
    scheme.is_some_and(|s| operation_scheme(security).as_deref() == Some(s.name.as_str()))
}

fn auth_identity(auth: &Value) -> Option<String> {
    if !auth.is_object() {
        return None;
    }
    let mode = at(auth, "mode");
    Some(match mode.as_str() {
        Some("apikey") => format!(
            "apikey:{}:{}",
            js::string_of(path(auth, "apikey.key")),
            js::string_of(path(auth, "apikey.placement"))
        ),
        Some("oauth2") => format!("oauth2:{}", js::string_of(path(auth, "oauth2.grantType"))),
        _ => js::string_of(mode),
    })
}

fn resolve_collection_scheme(
    global: &Value,
    requests: &[Req],
    schemes: &Value,
    collection_auth_value: Option<&Value>,
    swagger: bool,
) -> Option<CollectionScheme> {
    let get = |name: &str| schemes.get(name).filter(|_| true).cloned();
    if let Some(name) = js::items(global)
        .into_iter()
        .filter_map(requirement_scheme)
        .find(|n| get(n).is_some())
    {
        return Some(CollectionScheme {
            scheme: get(&name)?,
            name,
            promoted: false,
        });
    }
    let mut secured: Vec<String> = vec![];
    for r in requests {
        if let Some(n) = operation_scheme(at(&r.operation, "security")) {
            if !secured.contains(&n) {
                secured.push(n);
            }
        }
    }
    let shared = (secured.len() == 1)
        .then(|| secured[0].clone())
        .filter(|n| get(n).is_some());
    let Some(collection_auth_value) = collection_auth_value else {
        return shared.map(|name| CollectionScheme {
            scheme: get(&name).unwrap_or_default(),
            name,
            promoted: true,
        });
    };
    let identity = auth_identity(collection_auth_value);
    let matching: Vec<String> = match identity.as_deref() {
        None | Some("none") => vec![],
        Some(id) => schemes
            .as_object()
            .map(|m| {
                m.keys()
                    .filter(|n| {
                        auth_identity(&collection_auth(get(n).as_ref(), swagger)).as_deref()
                            == Some(id)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
    };
    let name = if matching.len() == 1 {
        Some(matching[0].clone())
    } else {
        matching
            .into_iter()
            .find(|n| shared.as_deref() == Some(n.as_str()))
    };
    name.map(|name| CollectionScheme {
        scheme: get(&name).unwrap_or_default(),
        name,
        promoted: true,
    })
}

// ---------------------------------------------------------------------------
// Requests

struct Req {
    method: String,
    path: String,
    original_path: String,
    operation: Value,
    servers: Option<Value>,
}

fn ensure_url(url: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([^:])/{2,}").expect("regex"))
        .replace_all(url, "$1/")
        .into_owned()
}

fn request_template(
    req: &Req,
    name: String,
    filename: Option<String>,
    url: String,
    tags: Vec<String>,
) -> Value {
    let mut item = Map::new();
    item.insert("uid".into(), uid().into());
    item.insert("name".into(), name.into());
    if let Some(f) = filename {
        item.insert("filename".into(), f.into());
    }
    item.insert("type".into(), "http-request".into());
    item.insert(
        "settings".into(),
        json!({"forwardAuthorizationHeader": false}),
    );
    item.insert("tags".into(), json!(tags));
    item.insert(
        "request".into(),
        json!({
            "docs": at(&req.operation, "description").as_str().unwrap_or(""),
            "url": ensure_url(&url),
            "method": req.method.to_uppercase(),
            "auth": {"mode": "inherit", "basic": null, "bearer": null, "digest": null, "apikey": null, "oauth2": null},
            "headers": [],
            "params": [],
            "body": {"mode": "none", "json": null, "text": null, "xml": null, "formUrlEncoded": [], "multipartForm": []},
            "script": {"res": null}
        }),
    );
    Value::Object(item)
}

struct Ctx<'a> {
    options: &'a Options,
    schemes: Value,
    scheme: Option<CollectionScheme>,
    swagger: bool,
    consumes: Value,
    produces: Value,
}

fn server_vars(server: &Value) -> Vec<(String, String, bool)> {
    static RESERVED: OnceLock<Regex> = OnceLock::new();
    let reserved = RESERVED.get_or_init(|| Regex::new(r"^(\$|process(\.|$))").expect("regex"));
    let url = js::string_of(at(server, "url"));
    let mut vars = vec![];
    let variables = at(server, "variables");
    if variables.as_object().is_some_and(|m| !m.is_empty()) {
        let mut template = url.clone();
        for (name, _) in js::entries(variables) {
            template = template.replace(&format!("{{{name}}}"), &format!("{{{{{name}}}}}"));
        }
        let template = template
            .strip_suffix('/')
            .map(str::to_owned)
            .unwrap_or(template);
        if template != "{{baseUrl}}" {
            vars.push(("baseUrl".into(), template, false));
        }
        for (name, variable) in js::entries(variables) {
            let value = match variable.get("default") {
                Some(d) => d.clone(),
                None => match at(variable, "enum").as_array().and_then(|e| e.first()) {
                    Some(e) => e.clone(),
                    None if truthy(at(variable, "enum")) => Value::Null,
                    None => "".into(),
                },
            };
            let placeholder = value.as_str() == Some(&format!("{{{{{name}}}}}"));
            if placeholder && reserved.is_match(name) {
                continue;
            }
            let text = if placeholder {
                String::new()
            } else {
                js::string_of(&value)
            };
            vars.push((name.clone(), text, placeholder));
        }
    } else {
        let mut url = url;
        for (name, variable) in js::entries(variables) {
            let sub = match variable.get("default") {
                Some(d) => js::string_of(d),
                None => at(variable, "enum")
                    .as_array()
                    .and_then(|e| e.first())
                    .map(js::string_of)
                    .unwrap_or(format!("{{{{{name}}}}}")),
            };
            url = url.replace(&format!("{{{name}}}"), &sub);
        }
        let url = url.strip_suffix('/').map(str::to_owned).unwrap_or(url);
        vars.push(("baseUrl".into(), url, false));
    }
    vars
}

fn links_script(op: &Value) -> Option<String> {
    let mut script = vec![];
    for (status, response) in js::entries(at(op, "responses")) {
        if response.get("links").is_none() {
            continue;
        }
        script.push(format!("if (res.status === {status}) {{"));
        for link in js::items(at(response, "links")) {
            for (parameter, expression) in js::entries(at(link, "parameters")) {
                let expr = js::string_of(expression);
                let value = if expr == "$response.body" {
                    "res.body".to_owned()
                } else if let Some(p) = expr.strip_prefix("$response.body#") {
                    format!("res.body{}", p.replacen('/', ".", 1))
                } else {
                    expr
                };
                script.push(format!(
                    "  bru.setVar('{}_{parameter}', {value});",
                    js::string_of(at(link, "operationId"))
                ));
            }
        }
        script.push("}".into());
    }
    (!script.is_empty()).then(|| script.join("\n"))
}

fn apply_auth(item: &mut Value, auth: &Value, swagger: bool, requested: Option<&Value>) {
    let kind = at(auth, "type").as_str().unwrap_or("");
    let http = at(auth, "scheme").as_str();
    let a = &mut item["request"]["auth"];
    if (swagger && kind == "basic") || (!swagger && kind == "http" && http == Some("basic")) {
        a["mode"] = "basic".into();
        a["basic"] = json!({"username": "{{username}}", "password": "{{password}}"});
    } else if !swagger && kind == "http" && http == Some("bearer") {
        a["mode"] = "bearer".into();
        a["bearer"] = json!({"token": "{{token}}"});
    } else if !swagger && kind == "http" && http == Some("digest") {
        a["mode"] = "digest".into();
        a["digest"] = json!({"username": "{{username}}", "password": "{{password}}"});
    } else if kind == "apiKey" {
        let placement = if at(auth, "in").as_str() == Some("query") {
            "queryparams"
        } else {
            "header"
        };
        a["mode"] = "apikey".into();
        let mut apikey = json!({"value": "{{apiKey}}", "placement": placement});
        if let Some(n) = auth.get("name") {
            apikey["key"] = n.clone();
        }
        a["apikey"] = apikey;
        let name = js::string_of(at(auth, "name"));
        let description = at(auth, "description").as_str().unwrap_or("").to_owned();
        match at(auth, "in").as_str() {
            Some("header") => push_param(item, "header", &name, "{{apiKey}}", &description, true),
            Some("cookie") if !swagger => {
                push_param(item, "header", &name, "{{apiKey}}", &description, true)
            }
            Some("query") => push_param(item, "query", &name, "{{apiKey}}", &description, true),
            _ => {}
        }
    } else if kind == "oauth2" {
        a["mode"] = "oauth2".into();
        a["oauth2"] = if swagger {
            swagger_oauth2(auth, requested)
        } else {
            let (grant, flow) = oauth2_flow(auth);
            oauth2_config(
                grant,
                at(&flow, "authorizationUrl"),
                at(&flow, "tokenUrl"),
                at(&flow, "refreshUrl"),
                scopes_text(at(&flow, "scopes")),
            )
        };
    }
}

fn transform(req: &Req, used: &mut HashSet<String>, ctx: &Ctx) -> Value {
    let op = &req.operation;
    let (name, filename) = request_name(req, &ctx.options.request_name_source, used);
    let url_path = if ctx.swagger {
        req.path.clone()
    } else {
        static R: OnceLock<Regex> = OnceLock::new();
        let id = js::string_of(at(op, "operationId"));
        R.get_or_init(|| Regex::new(r"\{([a-zA-Z]+)\}").expect("regex"))
            .replace_all(&req.path, format!("{{{{{id}_$1}}}}").as_str())
            .into_owned()
    };
    let tags = sanitize_tags(
        &match at(op, "tags") {
            v if truthy(v) => v.clone(),
            _ => json!([]),
        },
        ctx.options.yml,
    );
    let mut item = request_template(
        req,
        name,
        filename,
        format!("{{{{baseUrl}}}}{url_path}"),
        tags,
    );
    if let Some(server) = req
        .servers
        .as_ref()
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
    {
        let vars: Vec<Value> = server_vars(server)
            .into_iter()
            .filter(|(_, _, secret)| !secret)
            .map(|(name, value, _)| json!({"uid": uid(), "name": name, "value": value, "enabled": true, "local": false}))
            .collect();
        item["request"]["vars"] = json!({"req": vars, "res": []});
    }
    if ctx.swagger {
        swagger_params(&mut item, op, ctx);
    } else {
        for param in js::items(at(op, "parameters")) {
            let location = at(param, "in").as_str().unwrap_or("").to_owned();
            let schema = expandable_schema(param);
            let query = matches!(location.as_str(), "query" | "querystring");
            match schema {
                Some(schema) if query => {
                    let example = match at(&schema, "example") {
                        v if truthy(v) => v.clone(),
                        _ => json!({}),
                    };
                    let required: Vec<Value> = at(&schema, "required")
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    for (prop_name, raw) in js::entries(at(&schema, "properties")) {
                        let prop = resolve_composition(raw);
                        let prop = if prop.is_object() { prop } else { json!({}) };
                        let is_required = required.iter().any(|r| r.as_str() == Some(prop_name));
                        let prop_schema = prop_with_parent_example(&prop, &example, prop_name);
                        let description =
                            at(&prop, "description").as_str().unwrap_or("").to_owned();
                        for e in parameter_entries(
                            &temp_param(param, prop_name, prop_schema, is_required),
                            None,
                        ) {
                            push_param(
                                &mut item,
                                &location,
                                prop_name,
                                &e.value,
                                &description,
                                e.enabled,
                            );
                        }
                    }
                }
                schema => {
                    let fallback = schema.as_ref().map(|s| object_value(param, s));
                    let description = at(param, "description").as_str().unwrap_or("").to_owned();
                    let name = js::string_of(at(param, "name"));
                    for e in parameter_entries(param, fallback.as_ref()) {
                        push_param(
                            &mut item,
                            &location,
                            e.name.as_deref().unwrap_or(&name),
                            &e.value,
                            &description,
                            e.enabled,
                        );
                    }
                }
            }
        }
    }
    let security = at(op, "security");
    let scheme_name = operation_scheme(security);
    if opts_out(security, ctx.scheme.as_ref()) {
        item["request"]["auth"]["mode"] = "none".into();
    }
    let inherit = if ctx.swagger {
        inherits(security, ctx.scheme.as_ref())
            && ctx.scheme.as_ref().is_some_and(|s| {
                let requested = security.get(0).and_then(|r| r.get(&s.name));
                at(&s.scheme, "type").as_str() != Some("oauth2")
                    || !requested
                        .and_then(Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                    || {
                        let mut a: Vec<String> = requested
                            .and_then(Value::as_array)
                            .map(|a| a.iter().map(js::string_of).collect())
                            .unwrap_or_default();
                        let mut b: Vec<String> = at(&s.scheme, "scopes")
                            .as_object()
                            .map(|m| m.keys().cloned().collect())
                            .unwrap_or_default();
                        a.sort();
                        a.dedup();
                        b.sort();
                        a == b
                    }
            })
    } else {
        inherits(security, ctx.scheme.as_ref())
    };
    if !inherit {
        if let Some(auth) = scheme_name.as_ref().and_then(|n| ctx.schemes.get(n)) {
            let requested = scheme_name
                .as_ref()
                .and_then(|n| security.get(0).and_then(|r| r.get(n)))
                .cloned();
            apply_auth(&mut item, &auth.clone(), ctx.swagger, requested.as_ref());
        }
    }
    let mut request_bodies: Vec<(Option<String>, Value, Value, Value, String)> = vec![];
    if ctx.swagger {
        swagger_body_and_examples(&mut item, op, ctx);
        return item;
    }
    if truthy(at(op, "requestBody")) {
        let content = path(op, "requestBody.content");
        let first = content.as_object().and_then(|m| m.iter().next());
        let (mime, body_content) = match first {
            Some((k, v)) => (k.to_lowercase(), v.clone()),
            None => (String::new(), json!({})),
        };
        let mut schema = body_content.get("schema").cloned();
        if schema.as_ref().and_then(|s| s.get("example")).is_none() {
            let level = body_content.get("example").cloned().or_else(|| {
                at(&body_content, "examples")
                    .as_object()
                    .and_then(|m| m.values().next())
                    .and_then(|e| e.get("value").cloned())
            });
            if let Some(example) = level {
                let mut s = schema
                    .clone()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                s["example"] = example;
                schema = Some(s);
            }
        }
        if let Some(mode) = body_mode(&mime) {
            item["request"]["body"]["mode"] = mode.into();
            let mut body = item["request"]["body"].take();
            fill_body(&mut body, mode, schema.as_ref());
            item["request"]["body"] = body;
        }
    }
    if let Some(script) = links_script(op) {
        item["request"]["script"]["res"] = script.into();
    }
    if truthy(at(op, "responses")) {
        for (content_type, content) in js::entries(path(op, "requestBody.content")) {
            if truthy(at(content, "examples")) {
                for (key, example) in js::entries(at(content, "examples")) {
                    let value = example
                        .get("value")
                        .cloned()
                        .unwrap_or_else(|| example.clone());
                    request_bodies.push((
                        Some(key.clone()),
                        json!({"example": value}),
                        at(example, "summary").clone(),
                        at(example, "description").clone(),
                        content_type.clone(),
                    ));
                }
            } else if let Some(example) = content.get("example") {
                request_bodies.push((
                    None,
                    json!({"example": example}),
                    Value::Null,
                    Value::Null,
                    content_type.clone(),
                ));
            } else if truthy(at(content, "schema")) {
                request_bodies.push((
                    None,
                    at(content, "schema").clone(),
                    Value::Null,
                    Value::Null,
                    content_type.clone(),
                ));
            }
        }
        let mut examples = vec![];
        let mut add = |value: &Value,
                       name: String,
                       description: Value,
                       status: &str,
                       ct: Option<&str>,
                       key: Option<&str>| {
            let keyed: Vec<&(Option<String>, Value, Value, Value, String)> =
                request_bodies.iter().filter(|r| r.0.is_some()).collect();
            let unkeyed: Vec<&(Option<String>, Value, Value, Value, String)> =
                request_bodies.iter().filter(|r| r.0.is_none()).collect();
            let matching = key.and_then(|k| keyed.iter().find(|r| r.0.as_deref() == Some(k)));
            if let Some(m) = matching {
                examples.push(bruno_example(
                    &item,
                    value,
                    &name,
                    &description,
                    status,
                    ct,
                    Some((&m.1, &m.4)),
                ));
            } else if !keyed.is_empty() {
                for rb in keyed {
                    let label = if truthy(&rb.2) {
                        js::string_of(&rb.2)
                    } else {
                        rb.0.clone().unwrap_or_default()
                    };
                    let combined = format!("{name} ({label})");
                    let desc = if truthy(&description) {
                        description.clone()
                    } else if truthy(&rb.3) {
                        rb.3.clone()
                    } else {
                        "".into()
                    };
                    examples.push(bruno_example(
                        &item,
                        value,
                        &combined,
                        &desc,
                        status,
                        ct,
                        Some((&rb.1, &rb.4)),
                    ));
                }
            } else if let Some(rb) = unkeyed.first() {
                examples.push(bruno_example(
                    &item,
                    value,
                    &name,
                    &description,
                    status,
                    ct,
                    Some((&rb.1, &rb.4)),
                ));
            } else {
                examples.push(bruno_example(
                    &item,
                    value,
                    &name,
                    &description,
                    status,
                    ct,
                    None,
                ));
            }
        };
        for (status, response) in js::entries(at(op, "responses")) {
            let response_description = || match at(response, "description") {
                v if truthy(v) => v.clone(),
                _ => Value::from(""),
            };
            if truthy(at(response, "content")) {
                for (ct, content) in js::entries(at(response, "content")) {
                    if truthy(at(content, "examples")) {
                        for (key, example) in js::entries(at(content, "examples")) {
                            let name = if truthy(at(example, "summary")) {
                                js::string_of(at(example, "summary"))
                            } else if !key.is_empty() {
                                key.clone()
                            } else {
                                format!("{status} Response")
                            };
                            let description = match at(example, "description") {
                                v if truthy(v) => v.clone(),
                                _ => Value::from(""),
                            };
                            let value = example
                                .get("value")
                                .cloned()
                                .unwrap_or_else(|| example.clone());
                            add(&value, name, description, status, Some(ct), Some(key));
                        }
                    } else if let Some(example) = content.get("example") {
                        add(
                            example,
                            format!("{status} Response"),
                            response_description(),
                            status,
                            Some(ct),
                            None,
                        );
                    } else if truthy(at(content, "schema")) {
                        let value = example_from_schema(at(content, "schema"));
                        add(
                            &value,
                            format!("{status} Response"),
                            response_description(),
                            status,
                            Some(ct),
                            None,
                        );
                    }
                }
            } else {
                add(
                    &"".into(),
                    format!("{status} Response"),
                    response_description(),
                    status,
                    None,
                    None,
                );
            }
        }
        if !examples.is_empty() {
            item["examples"] = Value::Array(examples);
        }
    }
    item
}

fn swagger_param_value(p: &Value) -> String {
    if let Some(e) = p.get("example") {
        return js::string_of(e);
    }
    if let Some(d) = p.get("default") {
        return js::string_of(d);
    }
    at(p, "enum")
        .as_array()
        .and_then(|e| e.first())
        .map(js::string_of)
        .unwrap_or_default()
}

fn swagger_entries(p: &Value) -> Vec<Entry> {
    let required = truthy(at(p, "required"));
    if let Some(list) = at(p, "enum").as_array().filter(|l| !l.is_empty()) {
        return enum_entries(list, p.get("default"), required);
    }
    let items = at(p, "items");
    if at(p, "type").as_str() == Some("array") {
        if let Some(list) = at(items, "enum").as_array().filter(|l| !l.is_empty()) {
            let format = at(p, "collectionFormat").as_str().unwrap_or("csv");
            let sep = match format {
                "pipes" => "|",
                "ssv" => " ",
                "tsv" => "\t",
                _ => ",",
            };
            if let Some(Value::Array(d)) = p.get("default") {
                if format == "multi" {
                    return d.iter().map(|v| entry(js::string_of(v), true)).collect();
                }
                return vec![entry(
                    d.iter().map(js::string_of).collect::<Vec<_>>().join(sep),
                    true,
                )];
            }
            if format == "multi" {
                return enum_entries(list, items.get("default"), required);
            }
            return vec![entry(
                list.iter().map(js::string_of).collect::<Vec<_>>().join(sep),
                required,
            )];
        }
    }
    let value = swagger_param_value(p);
    let enabled = required || !value.is_empty();
    vec![entry(value, enabled)]
}

fn swagger_params(item: &mut Value, op: &Value, _ctx: &Ctx) {
    for param in js::items(at(op, "parameters")) {
        let location = at(param, "in").as_str().unwrap_or("");
        if !matches!(location, "query" | "path" | "header") {
            continue;
        }
        let object = (at(param, "type").as_str() == Some("object")
            && truthy(at(param, "properties")))
            || truthy(path(param, "schema.properties"));
        if object {
            let props = match at(param, "properties") {
                v if truthy(v) => v.clone(),
                _ => path(param, "schema.properties").clone(),
            };
            let required = match at(param, "required") {
                v if truthy(v) => v.clone(),
                _ => path(param, "schema.required").clone(),
            };
            let example = match path(param, "schema.example") {
                v if truthy(v) => v.clone(),
                _ => match at(param, "example") {
                    v if truthy(v) => v.clone(),
                    _ => json!({}),
                },
            };
            for (name, prop) in js::entries(&props) {
                let is_required = required
                    .as_array()
                    .is_some_and(|a| a.iter().any(|r| r.as_str() == Some(name)));
                let mut temp = prop_with_parent_example(prop, &example, name);
                if !temp.is_object() {
                    temp = json!({});
                }
                temp["name"] = name.clone().into();
                temp["in"] = location.into();
                temp["required"] = is_required.into();
                let description = at(prop, "description").as_str().unwrap_or("").to_owned();
                for e in swagger_entries(&temp) {
                    push_param(item, location, name, &e.value, &description, e.enabled);
                }
            }
        } else {
            let description = at(param, "description").as_str().unwrap_or("").to_owned();
            let name = js::string_of(at(param, "name"));
            for e in swagger_entries(param) {
                push_param(item, location, &name, &e.value, &description, e.enabled);
            }
        }
    }
}

fn swagger_body_and_examples(item: &mut Value, op: &Value, ctx: &Ctx) {
    let list = |own: &Value, global: &Value| -> Vec<String> {
        let v = if truthy(own) {
            own
        } else if truthy(global) {
            global
        } else {
            &Value::Null
        };
        match v {
            Value::Array(a) => a.iter().map(js::string_of).collect(),
            Value::Null => vec!["application/json".into()],
            other => vec![js::string_of(other)],
        }
    };
    let consumes = list(at(op, "consumes"), &ctx.consumes);
    let produces = list(at(op, "produces"), &ctx.produces);
    let params = js::items(at(op, "parameters"));
    let body_param = params
        .iter()
        .rev()
        .find(|p| at(p, "in").as_str() == Some("body"))
        .copied();
    let form: Vec<&Value> = params
        .iter()
        .copied()
        .filter(|p| at(p, "in").as_str() == Some("formData"))
        .collect();
    let first_consume = consumes
        .first()
        .cloned()
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "application/json".into());
    if let Some(bp) = body_param.filter(|b| truthy(at(b, "schema"))) {
        if let Some(mode) = body_mode(&first_consume.to_lowercase()) {
            item["request"]["body"]["mode"] = mode.into();
            let mut body = item["request"]["body"].take();
            fill_body(&mut body, mode, Some(at(bp, "schema")));
            item["request"]["body"] = body;
        }
    }
    if body_param.is_none() && !form.is_empty() {
        let has_file = form.iter().any(|p| at(p, "type").as_str() == Some("file"));
        if has_file || consumes.iter().any(|c| c == "multipart/form-data") {
            item["request"]["body"]["mode"] = "multipartForm".into();
            for p in form {
                let file = at(p, "type").as_str() == Some("file");
                let row = json!({
                    "uid": uid(), "type": if file { "file" } else { "text" }, "name": at(p, "name"),
                    "value": if file { json!([]) } else { json!(swagger_param_value(p)) },
                    "description": at(p, "description").as_str().unwrap_or(""), "enabled": true
                });
                item["request"]["body"]["multipartForm"]
                    .as_array_mut()
                    .expect("array")
                    .push(row);
            }
        } else {
            item["request"]["body"]["mode"] = "formUrlEncoded".into();
            for p in form {
                let row = json!({
                    "uid": uid(), "name": at(p, "name"), "value": swagger_param_value(p),
                    "description": at(p, "description").as_str().unwrap_or(""), "enabled": true
                });
                item["request"]["body"]["formUrlEncoded"]
                    .as_array_mut()
                    .expect("array")
                    .push(row);
            }
        }
    }
    if !truthy(at(op, "responses")) {
        return;
    }
    let body_schema = body_param
        .filter(|b| truthy(at(b, "schema")))
        .map(|b| at(b, "schema").clone());
    let body_ct = body_param.map(|_| first_consume.clone());
    let request_body = match (&body_schema, &body_ct) {
        (Some(s), Some(ct)) => Some((s, ct.as_str())),
        _ => None,
    };
    let response_ct = produces
        .first()
        .cloned()
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "application/json".into());
    let mut examples = vec![];
    for (status, response) in js::entries(at(op, "responses")) {
        if status == "default" {
            continue;
        }
        let description = match at(response, "description") {
            v if truthy(v) => v.clone(),
            _ => Value::from(""),
        };
        let name = format!("{status} Response");
        if truthy(at(response, "examples")) {
            for (mime, value) in js::entries(at(response, "examples")) {
                examples.push(bruno_example(
                    item,
                    value,
                    &name,
                    &description,
                    status,
                    Some(mime),
                    request_body,
                ));
            }
        } else if truthy(at(response, "schema")) {
            let value = example_from_schema(at(response, "schema"));
            examples.push(bruno_example(
                item,
                &value,
                &name,
                &description,
                status,
                Some(&response_ct),
                request_body,
            ));
        } else if truthy(at(response, "description")) {
            examples.push(bruno_example(
                item,
                &"".into(),
                &name,
                &description,
                status,
                None,
                request_body,
            ));
        }
    }
    if !examples.is_empty() {
        item["examples"] = Value::Array(examples);
    }
}

fn folder(name: &str, items: Vec<Value>) -> Value {
    json!({
        "uid": uid(), "name": name, "type": "folder",
        "root": {
            "request": {"auth": {"mode": "inherit", "basic": null, "bearer": null, "digest": null, "apikey": null, "oauth2": null}},
            "meta": {"name": name}
        },
        "items": items
    })
}

fn group_by_tags(requests: &[Req], yml: bool) -> (Vec<(String, Vec<usize>)>, Vec<usize>) {
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    let mut ungrouped = vec![];
    for (i, r) in requests.iter().enumerate() {
        let first = at(&r.operation, "tags")
            .as_array()
            .and_then(|t| t.first())
            .cloned();
        let tag = first.and_then(|t| match t {
            Value::String(s) => sanitize_tag(&Value::String(s.trim().to_owned()), yml),
            _ => None,
        });
        match tag {
            Some(tag) => match groups.iter_mut().find(|(n, _)| *n == tag) {
                Some(g) => g.1.push(i),
                None => groups.push((tag, vec![i])),
            },
            None => ungrouped.push(i),
        }
    }
    (groups, ungrouped)
}

struct PathGroup {
    name: String,
    requests: Vec<usize>,
    subs: Vec<PathGroup>,
}

fn group_by_path(requests: &[Req], ctx: &Ctx) -> Vec<Value> {
    let mut groups: Vec<PathGroup> = vec![];
    fn sub<'a>(list: &'a mut Vec<PathGroup>, name: &str) -> &'a mut PathGroup {
        let i = match list.iter().position(|g| g.name == name) {
            Some(i) => i,
            None => {
                list.push(PathGroup {
                    name: name.to_owned(),
                    requests: vec![],
                    subs: vec![],
                });
                list.len() - 1
            }
        };
        &mut list[i]
    }
    for (i, r) in requests.iter().enumerate() {
        let segments: Vec<&str> = r
            .original_path
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        if segments.is_empty() {
            sub(&mut groups, "Root").requests.push(i);
            continue;
        }
        let mut group = sub(&mut groups, segments[0]);
        for s in &segments[1..] {
            group = sub(&mut group.subs, s);
        }
        group.requests.push(i);
    }
    fn build(group: &PathGroup, requests: &[Req], ctx: &Ctx) -> Vec<Value> {
        let mut used = HashSet::new();
        let mut items: Vec<Value> = group
            .requests
            .iter()
            .map(|i| transform(&requests[*i], &mut used, ctx))
            .collect();
        for s in &group.subs {
            let children = build(s, requests, ctx);
            if !children.is_empty() {
                items.push(folder(&s.name, children));
            }
        }
        items
    }
    groups
        .iter()
        .map(|g| folder(&g.name, build(g, requests, ctx)))
        .collect()
}

fn tag_descriptions(tags: &Value, yml: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for tag in js::items(tags) {
        if let (Some(name), Some(docs)) =
            (at(tag, "name").as_str(), at(tag, "description").as_str())
        {
            if let Some(key) = sanitize_tag(&Value::String(name.to_owned()), yml) {
                if !docs.is_empty() {
                    match out.iter_mut().find(|(k, _)| *k == key) {
                        Some(slot) => slot.1 = docs.to_owned(),
                        None => out.push((key, docs.to_owned())),
                    }
                }
            }
        }
    }
    out
}

fn merge_params(path_params: &Value, op_params: &Value) -> Value {
    let key = |p: &Value| {
        format!(
            "{}:{}",
            js::string_of(at(p, "name")),
            js::string_of(at(p, "in"))
        )
    };
    let ops: Vec<&Value> = js::items(op_params);
    let overrides: HashSet<String> = ops.iter().map(|p| key(p)).collect();
    let mut out: Vec<Value> = js::items(path_params)
        .into_iter()
        .filter(|p| !overrides.contains(&key(p)))
        .cloned()
        .collect();
    out.extend(ops.into_iter().cloned());
    Value::Array(out)
}

const OAS_METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];
const SWAGGER_METHODS: [&str; 7] = ["get", "put", "post", "delete", "options", "head", "patch"];

fn requests(spec: &Value, swagger: bool) -> Vec<Req> {
    let mut out = vec![];
    static PLACEHOLDER: OnceLock<Regex> = OnceLock::new();
    let placeholder = PLACEHOLDER.get_or_init(|| Regex::new(r"\{([^}]+)\}").expect("regex"));
    for (path_key, item) in js::entries(at(spec, "paths")) {
        let path_params = match at(item, "parameters") {
            v if truthy(v) => v.clone(),
            _ => json!([]),
        };
        for (method, op) in js::entries(item) {
            let methods: &[&str] = if swagger {
                &SWAGGER_METHODS
            } else {
                &OAS_METHODS
            };
            if !methods.contains(&method.to_lowercase().as_str()) {
                continue;
            }
            let mut operations = vec![op.clone()];
            if !swagger {
                if let Some(variants) = at(op, "x-bruno-variants").as_array() {
                    operations.extend(variants.iter().filter(|v| v.is_object()).cloned());
                }
            }
            for mut operation in operations {
                if !operation.is_object() {
                    operation = json!({});
                }
                operation
                    .as_object_mut()
                    .expect("object")
                    .shift_remove("x-bruno-variants");
                let merged = merge_params(&path_params, at(&operation, "parameters"));
                operation["parameters"] = merged;
                let servers = if swagger {
                    None
                } else {
                    match at(&operation, "servers") {
                        v if truthy(v) => Some(v.clone()),
                        _ => match at(item, "servers") {
                            v if truthy(v) => Some(v.clone()),
                            _ => None,
                        },
                    }
                };
                out.push(Req {
                    method: method.clone(),
                    path: placeholder.replace_all(path_key, ":$1").into_owned(),
                    original_path: path_key.clone(),
                    operation,
                    servers,
                });
            }
        }
    }
    out
}

/// `openApiToBruno` (Swagger 2 specs go to the Swagger converter).
#[cfg(test)]
pub fn to_bruno(spec: &Value, options: &Options) -> Result<Value> {
    to_bruno_with_issues(spec, options).map(|(c, _)| c)
}

/// [`to_bruno`] with the import's warnings: schemas too big or too deeply
/// nested to inline, imported as empty schemas.
pub fn to_bruno_with_issues(spec: &Value, options: &Options) -> Result<(Value, Vec<Issue>)> {
    if !spec.is_object() {
        return Err(anyhow!(
            "Cannot read properties of {} (reading 'swagger')",
            if spec.is_null() { "null" } else { "undefined" }
        ));
    }
    let swagger = is_swagger2(spec);
    let (data, stubbed) = resolve_refs(spec, swagger);
    let issues = stub_issues(&stubbed);
    convert(data, swagger, options).map(|c| (c, issues))
}

/// One warning per stubbed reference (the first few named, the rest counted).
fn stub_issues(stubbed: &[String]) -> Vec<Issue> {
    const NAMED: usize = 20;
    let mut issues: Vec<Issue> = stubbed
        .iter()
        .take(NAMED)
        .map(|r| {
            Issue::warning(
                r,
                "Schema too large or too deeply nested to inline; imported as an empty schema",
            )
        })
        .collect();
    if stubbed.len() > NAMED {
        issues.push(Issue::warning(
            "components",
            &format!(
                "{} more schemas were too large or too deeply nested to inline",
                stubbed.len() - NAMED
            ),
        ));
    }
    issues
}

fn convert(data: Value, swagger: bool, options: &Options) -> Result<Value> {
    let mut collection =
        json!({"name": "", "uid": uid(), "version": "1", "items": [], "environments": []});
    let title = path(&data, "info.title")
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let name = title.unwrap_or("Untitled Collection").to_owned();
    collection["name"] = name.clone().into();
    let mut environments = vec![];
    if swagger {
        let host = at(&data, "host").as_str().unwrap_or("");
        let base = at(&data, "basePath").as_str().unwrap_or("");
        let urls: Vec<String> = if host.is_empty() && base.is_empty() {
            vec![]
        } else if host.is_empty() {
            vec![base.trim_end_matches('/').to_owned()]
        } else {
            let schemes: Vec<String> =
                match at(&data, "schemes").as_array().filter(|a| !a.is_empty()) {
                    Some(a) => a.iter().map(js::string_of).collect(),
                    None => vec!["https".into()],
                };
            schemes
                .iter()
                .map(|s| {
                    format!("{s}://{host}{base}")
                        .trim_end_matches('/')
                        .to_owned()
                })
                .collect()
        };
        for (i, url) in urls.iter().enumerate() {
            let env_name = if urls.len() > 1 {
                format!("Environment {}", i + 1)
            } else {
                "Environment".into()
            };
            environments.push(json!({
                "uid": uid(), "name": env_name,
                "variables": [{"uid": uid(), "name": "baseUrl", "value": url, "type": "text", "enabled": true, "secret": false}]
            }));
        }
    } else {
        let mut used: HashSet<String> = HashSet::new();
        for (index, server) in js::items(at(&data, "servers")).into_iter().enumerate() {
            let label = match at(server, "name") {
                v if truthy(v) => v.clone(),
                _ => at(server, "description").clone(),
            };
            let mut env_name = if truthy(&label) {
                normalize_item_name(&js::string_of(&label))
            } else {
                String::new()
            };
            if env_name.is_empty() {
                env_name = format!("Environment {}", index + 1);
            }
            if used.contains(&env_name) {
                let mut counter = 2;
                while used.contains(&format!("{env_name} ({counter})")) {
                    counter += 1;
                }
                env_name = format!("{env_name} ({counter})");
            }
            used.insert(env_name.clone());
            let variables: Vec<Value> = server_vars(server)
                .into_iter()
                .map(|(n, v, secret)| json!({"uid": uid(), "name": n, "value": v, "type": "text", "enabled": true, "secret": secret}))
                .collect();
            environments.push(json!({"uid": uid(), "name": env_name, "variables": variables}));
        }
    }
    let schemes = if swagger {
        at(&data, "securityDefinitions").clone()
    } else {
        path(&data, "components.securitySchemes").clone()
    };
    let schemes = if schemes.is_object() {
        schemes
    } else {
        json!({})
    };
    let all = requests(&data, swagger);
    if !swagger {
        static NAME: OnceLock<Regex> = OnceLock::new();
        let valid = NAME.get_or_init(|| Regex::new(r"^[\w\-.]+$").expect("regex"));
        let mut secrets: Vec<String> = vec![];
        for r in &all {
            if let Some(server) = r
                .servers
                .as_ref()
                .and_then(Value::as_array)
                .and_then(|a| a.first())
            {
                for (n, _, secret) in server_vars(server) {
                    if secret && valid.is_match(&n) && !secrets.contains(&n) {
                        secrets.push(n);
                    }
                }
            }
        }
        for env in &mut environments {
            for s in &secrets {
                let vars = env["variables"].as_array_mut().expect("array");
                if !vars.iter().any(|v| v["name"] == s.as_str()) {
                    vars.push(json!({"uid": uid(), "name": s, "value": "", "type": "text", "enabled": true, "secret": true}));
                }
            }
        }
    }
    collection["environments"] = Value::Array(environments);
    let mut scheme = if options.auth_placement == "collection" {
        resolve_collection_scheme(
            at(&data, "security"),
            &all,
            &schemes,
            options.collection_auth.as_ref(),
            swagger,
        )
    } else {
        None
    };
    if swagger && options.auth_placement == "collection" {
        // A promoted scheme that no request inherits stays per request.
        let nothing_inherits = scheme.as_ref().is_some_and(|s| s.promoted)
            && !all.iter().any(|r| {
                let security = at(&r.operation, "security");
                inherits(security, scheme.as_ref())
            });
        if nothing_inherits {
            scheme = None;
        }
    }
    let ctx = Ctx {
        options,
        schemes: schemes.clone(),
        scheme: scheme.clone(),
        swagger,
        consumes: at(&data, "consumes").clone(),
        produces: at(&data, "produces").clone(),
    };
    let items = if options.group_by == "path" {
        group_by_path(&all, &ctx)
    } else {
        let mut used = HashSet::new();
        let (groups, ungrouped) = group_by_tags(&all, options.yml);
        let docs = tag_descriptions(at(&data, "tags"), options.yml);
        let mut items: Vec<Value> = groups
            .iter()
            .map(|(name, members)| {
                let children = members
                    .iter()
                    .map(|i| transform(&all[*i], &mut used, &ctx))
                    .collect();
                let mut f = folder(name, children);
                if let Some((_, d)) = docs.iter().find(|(k, _)| k == name) {
                    f["root"]["docs"] = d.clone().into();
                }
                f
            })
            .collect();
        items.extend(
            ungrouped
                .iter()
                .map(|i| transform(&all[*i], &mut used, &ctx)),
        );
        items
    };
    collection["items"] = Value::Array(items);
    let supported = js::items(at(&data, "security"))
        .into_iter()
        .filter_map(|s| requirement_scheme(s).and_then(|n| schemes.get(&n).cloned()))
        .find(truthy);
    let supported = if schemes.as_object().is_some_and(|m| !m.is_empty()) {
        supported
    } else {
        None
    };
    let auth = collection_auth(
        scheme.as_ref().map(|s| &s.scheme).or(supported.as_ref()),
        swagger,
    );
    collection["root"] = json!({
        "request": {"auth": auth},
        "meta": {"name": name},
        "docs": path(&data, "info.description").as_str().unwrap_or("")
    });
    common::transform_items(&mut collection);
    common::hydrate_seq(&mut collection);
    Ok(collection)
}
