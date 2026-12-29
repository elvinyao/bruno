//! Compute the desired semantic changes separately from source edits. Only
//! supported fields are projected to the public model. Unknown nodes remain
//! in the semantic tree and are covered by the final equality check.
use super::*;
use serde_yaml_ng::{Mapping, Value};
mod actions;
mod examples;
mod oauth2;
mod patch;
mod upload;

fn load(s: &str) -> Result<Value> {
    serde_yaml_ng::from_str(s).map_err(|e| {
        let loc = e.location();
        Error::Yaml {
            line: loc.as_ref().map_or(0, |v| v.line()),
            column: loc.as_ref().map_or(0, |v| v.column()),
        }
    })
}

fn scalar(v: &Value, default: &str) -> Result<String> {
    Ok(match v {
        Value::Null => default.into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return Err(Unsupported("expected a YAML scalar")),
    })
}

fn list(v: &Value) -> Result<&[Value]> {
    match v {
        Value::Null => Ok(&[]),
        Value::Sequence(rows) if rows.iter().all(Value::is_mapping) => Ok(rows),
        _ => Err(Unsupported("expected a YAML list of mappings")),
    }
}

fn read_field(row: &Value) -> Result<Field> {
    let value = &row["value"];
    let value = if value.is_mapping() {
        value
            .get("data")
            .ok_or(Unsupported("unknown typed value"))?
    } else {
        value
    };
    Ok(Field {
        name: scalar(&row["name"], "")?,
        value: scalar(value, "")?,
        enabled: row["disabled"] != true,
        ..Field::default()
    })
}

fn data_type(row: &Value) -> String {
    row["value"]
        .get("type")
        .and_then(Value::as_str)
        .map_or("", stored_data_type)
        .to_owned()
}

/// A described variable with the data type of a `{type, data}` value.
fn typed_field(row: &Value) -> Result<Field> {
    let mut field = described_field(row)?;
    field.data_type = data_type(row);
    Ok(field)
}

fn variables(v: &Value) -> Result<Vec<Field>> {
    list(v)?.iter().map(typed_field).collect()
}

// A typed value is metadata the editor shows, like a plain value.
fn typed_value(v: &Value) -> bool {
    v.as_mapping().is_some_and(|map| {
        map.len() == 2
            && map.contains_key("type")
            && map.contains_key("data")
            && !map.values().any(|v| v.is_mapping() || v.is_sequence())
    })
}

fn tags(info: &Value) -> Vec<String> {
    info["tags"]
        .as_sequence()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| scalar(item, "").ok())
                .filter(|tag| !tag.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn docs(root: &Value) -> String {
    root["docs"]
        .as_str()
        .or_else(|| root["docs"]["content"].as_str())
        .unwrap_or_default()
        .into()
}

fn fields(v: &Value) -> Result<Vec<Field>> {
    list(v)?.iter().map(read_field).collect()
}

fn described_field(row: &Value) -> Result<Field> {
    let mut field = read_field(row)?;
    let description = &row["description"];
    field.description = description
        .as_str()
        .or_else(|| description["content"].as_str())
        .unwrap_or_default()
        .to_owned();
    Ok(field)
}

fn described_fields(v: &Value) -> Result<Vec<Field>> {
    list(v)?.iter().map(described_field).collect()
}

// Keep the original representation, including format and extension keys on
// rich descriptions. Empty strings preserve comments on the existing key.
fn set_description(row: &mut Value, text: &str) -> Result<()> {
    let description = &mut row["description"];
    let target = if description.is_mapping() {
        description
            .get_mut("content")
            .ok_or(Unsupported("unknown description object"))?
    } else {
        description
    };
    if !target.is_null() && !target.is_string() {
        return Err(Unsupported("non-text description"));
    }
    *target = text.to_owned().into();
    Ok(())
}

fn scripts(node: &Value) -> Result<[String; 3]> {
    let mut found = [None, None, None];
    for row in list(&node["scripts"])? {
        if let Some(i) = SCRIPTS.iter().position(|&k| row["type"] == k) {
            if found[i].replace(scalar(&row["code"], "")?).is_some() {
                return Err(Unsupported("duplicate YAML script type"));
            }
        }
    }
    Ok(found.map(Option::unwrap_or_default))
}
pub(super) fn oauth2_fields(node: &Value) -> Result<Vec<Field>> {
    oauth2::read(node)
}

pub(super) fn oauth2_known_only(node: &Value) -> bool {
    oauth2::known_only(node)
}

pub(super) fn oauth2_write(node: &mut Value, old: &[Field], new: &[Field]) -> Result<()> {
    if !node.is_mapping() {
        *node = Value::Mapping(Mapping::new());
    }
    if node.get("type").is_none() {
        node["type"] = "oauth2".into();
    }
    oauth2::write(node, old, new)
}

const SCRIPTS: [&str; 3] = ["before-request", "after-response", "tests"];

fn auth(v: &Value, default: &str) -> Result<(String, Vec<Field>)> {
    let mode = if v.is_mapping() {
        scalar(v.get("type").unwrap_or(&v["mode"]), default)?
    } else {
        scalar(v, default)?
    };
    if mode == "oauth2" {
        return Ok((mode, oauth2::read(v)?));
    }
    let mut fields = vec![];
    if let Some(mapping) = v.as_mapping() {
        for (key, val) in mapping {
            if let Some(k) = key.as_str().filter(|k| auth_keys(&mode).contains(k)) {
                fields.push(Field {
                    name: k.into(),
                    value: if mode == "oauth1" && k == "privateKey" && val.is_mapping() {
                        oauth1::read_key(val)?
                    } else {
                        scalar(val, "")?
                    },
                    ..Field::default()
                });
            }
        }
        if mode == "akamai-edgegrid" && !fields.iter().any(|f| f.name == "maxBodySize") {
            // bruno-filestore leaves an empty body limit out.
            fields.push(Field {
                name: "maxBodySize".into(),
                ..Field::default()
            });
        }
    }
    Ok((mode, fields))
}

pub(super) fn environment(text: &str, editing: bool) -> Result<scope::Environment> {
    let root = load(text)?;
    if !root.is_mapping() || (editing && (root.get("http").is_some() || root.get("info").is_some()))
    {
        return Err(Invalid("expected YAML environment"));
    }
    let mut env = scope::Environment::default();
    if !root["extends"].is_null() {
        env.parent = Some(scalar(&root["extends"], "")?);
    }
    // Bruno ignores a color it cannot use, so never refuse the file for it.
    env.color = root["color"]
        .as_str()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    for row in list(&root["variables"])? {
        if editing && !matches!(row["secret"], Value::Null | Value::Bool(_)) {
            return Err(Unsupported("unknown environment secret flag"));
        }
        if row["secret"] != true {
            env.fields.push(if editing {
                typed_field(row)?
            } else {
                read_field(row)?
            });
        } else if editing || row["disabled"] != true {
            env.secrets.push(scalar(&row["name"], "")?);
            env.secret_slots.push(env.fields.len());
        }
    }
    Ok(env)
}

pub(super) fn edit_environment(
    text: &str,
    fields: &[Option<Field>],
    extra: &[Field],
) -> Result<String> {
    let original = load(text)?;
    let mut desired = original.clone();
    let mut fields = fields.iter();
    let mut rows = Vec::new();
    let mut removed = Vec::new();
    for mut row in list(&original["variables"])?.iter().cloned() {
        // Secret declarations occupy source slots but have no editable value.
        if row["secret"] != true {
            let Some(field) = fields.next().ok_or(Invalid("missing environment row"))? else {
                if !simple(
                    &row,
                    &["name", "value", "description", "secret", "disabled"],
                ) {
                    return Err(Unsupported("deleting a variable with metadata"));
                }
                removed.push(true);
                continue;
            };
            let before = typed_field(&row)?;
            // Environment rows have stable source slots, so a rename cannot
            // accidentally transfer metadata to a different variable.
            if field.name != before.name {
                row["name"] = field.name.clone().into();
            }
            set_field(&mut row, field)?;
            if field.description != before.description {
                set_description(&mut row, &field.description)?;
            }
        }
        removed.push(false);
        rows.push(row);
    }
    for field in extra {
        rows.push(new_field(field, None)?);
    }
    desired["variables"] = Value::Sequence(rows);
    let out = patch::render(text, &original, &desired, None, Some(&removed))?;
    if load(&out)? != desired {
        return Err(Unsupported("YAML edit would change other data"));
    }
    Ok(out)
}

/// Put an environment's variables in the order `perm` gives (`perm[k]` is
/// the variable that comes k-th); secret declarations keep their places.
pub(super) fn reorder_environment(text: &str, perm: &[usize]) -> Result<String> {
    let original = load(text)?;
    let rows = list(&original["variables"])?;
    let plain: Vec<usize> = (0..rows.len())
        .filter(|&i| rows[i]["secret"] != true)
        .collect();
    if plain.len() != perm.len() {
        return Err(Unsupported("reordering variables"));
    }
    let mut order: Vec<usize> = (0..rows.len()).collect();
    for (slot, &k) in plain.iter().zip(perm) {
        order[*slot] = *plain.get(k).ok_or(Invalid("missing environment row"))?;
    }
    patch::reorder_sequence(text, "variables", &order)
}

pub(super) fn scope(text: &str) -> Result<Scope> {
    let root = load(text)?;
    let request = &root["request"];
    let [pre_script, post_script, tests] = scripts(request)?;
    // bruno-filestore's toBrunoAuth: a folder or collection with no auth
    // reads as No Auth (its writer leaves `none` out).
    let (auth_type, auth) = auth(&request["auth"], "none")?;
    Ok(Scope {
        docs: docs(&root),
        headers: described_fields(&request["headers"])?,
        vars: variables(&request["variables"])?,
        post_vars: actions::read(&request["actions"])?,
        auth_type,
        auth,
        pre_script,
        post_script,
        tests,
    })
}

// OpenCollection also allows named variants. Edit the selected one in place
// (or the first when none is selected), preserving the other variants.
fn variant(body: &Value) -> Result<Option<usize>> {
    if !body.is_sequence() {
        return Ok(None);
    }
    let variants = list(body)?;
    if variants.is_empty() {
        return Err(Invalid("empty GraphQL body variants"));
    }
    Ok(Some(
        variants
            .iter()
            .position(|v| v["selected"] == true)
            .unwrap_or(0),
    ))
}

pub(super) fn request(text: &str) -> Result<Request> {
    request_value(&load(text)?)
}

fn request_value(root: &Value) -> Result<Request> {
    let info = &root["info"];
    let kind = scalar(&info["type"], "http")?;
    check_protocol(&kind)?;
    let http = &root[kind.as_str()];
    let runtime = &root["runtime"];
    if !http.is_mapping() || !matches!(kind.as_str(), "http" | "graphql") {
        return Err(Unsupported(
            "expected OpenCollection HTTP or GraphQL request",
        ));
    }
    let mut payload = &http["body"];
    if kind == "graphql" {
        if let Some(index) = variant(payload)? {
            payload = &payload[index]["body"];
        }
    }
    for v in [info, runtime, payload, &root["settings"]] {
        if !(v.is_mapping() || v.is_null()) {
            return Err(Unsupported("expected YAML mapping"));
        }
    }
    let default_method = if kind == "graphql" { "POST" } else { "" };
    let method = scalar(&http["method"], default_method)?.to_ascii_uppercase();
    if method.is_empty() {
        return Err(Invalid("missing HTTP method"));
    }
    let mut params = vec![];
    let mut path_params = vec![];
    for row in list(&http["params"])? {
        match scalar(&row["type"], "query")?.as_str() {
            "query" => params.push(described_field(row)?),
            "path" => path_params.push(described_field(row)?),
            _ => return Err(Unsupported("unknown parameter type")),
        }
    }
    let mut body_type = if kind == "graphql" {
        kind
    } else {
        scalar(&payload["type"], "none")?
    };
    let graphql = if body_type == "graphql" {
        Graphql {
            query: scalar(&payload["query"], "")?,
            variables: scalar(&payload["variables"], "")?,
            operation_name: scalar(&payload["operationName"], "")?,
        }
    } else {
        Graphql::default()
    };
    let (multipart, binary) = upload::read(&http["body"]["data"], &mut body_type)?;
    let form = if body_type == "form-urlencoded" {
        body_type = "formUrlEncoded".into();
        fields(&http["body"]["data"])?
    } else {
        vec![]
    };
    let mut assertions = Vec::new();
    for row in list(&runtime["assertions"])? {
        let operator = scalar(&row["operator"], "")?;
        let expected = scalar(&row["value"], "")?;
        // `toBrunoAssertions`: a description string, or a rich one's
        // content, when it has text.
        let description = row["description"]
            .as_str()
            .or_else(|| row["description"]["content"].as_str())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_default();
        assertions.push(Field {
            name: scalar(&row["expression"], "")?,
            value: format!("{operator} {expected}").trim_end().into(),
            enabled: row["disabled"] != true,
            description: description.to_owned(),
            ..Field::default()
        });
    }
    let body = if raw(&body_type) {
        scalar(&http["body"]["data"], "")?
    } else {
        String::new()
    };
    let [pre_script, post_script, tests] = scripts(runtime)?;
    let (auth_type, auth) = auth(&http["auth"], "none")?;
    let mut settings = Settings::read(root["settings"].is_mapping(), |key| {
        // OpenCollection defaults encoding on inside a settings map.
        // Like filestore: flags are `toBool(value, default)`, and only a
        // YAML number or `inherit` is kept as the timeout (else 0).
        let settings = &root["settings"];
        let fallback = if key == "encodeUrl" && settings.is_mapping() {
            "true"
        } else {
            ""
        };
        Ok(match (&settings[key], key) {
            (Value::Bool(b), "encodeUrl" | "followRedirects" | "forwardAuthorizationHeader") => {
                b.to_string()
            }
            (Value::Number(n), "timeout" | "maxRedirects") => n.to_string(),
            (Value::String(s), "timeout") if s == "inherit" => s.clone(),
            _ => fallback.into(),
        })
    })?;
    // filestore's normalizeOmitHeaders: strings only, trimmed.
    if let Some(list) = root["settings"]["omitHeaders"].as_sequence() {
        settings.omit_headers =
            crate::normalize_omit_headers(list.iter().map(|v| v.as_str().unwrap_or_default()));
    }
    let oauth2_params = if auth_type == "oauth2" {
        oauth2::read_params(&http["auth"])
    } else {
        Vec::new()
    };
    Ok(Request {
        oauth2_params,
        docs: docs(root),
        tags: tags(info),
        settings,
        name: scalar(&info["name"], "")?,
        method,
        url: scalar(&http["url"], "")?,
        headers: described_fields(&http["headers"])?,
        params,
        path_params,
        assertions,
        form,
        multipart,
        binary,
        graphql,
        body_type,
        body,
        inactive_bodies: Default::default(),
        auth_type,
        auth,
        vars: variables(&runtime["variables"])?,
        post_vars: actions::read(&runtime["actions"])?,
        pre_script,
        post_script,
        tests,
    })
}

fn simple(row: &Value, keys: &[&str]) -> bool {
    row.as_mapping().is_some_and(|map| {
        map.iter().all(|(k, v)| {
            k.as_str().is_some_and(|s| keys.contains(&s))
                && ((!v.is_mapping() && !v.is_sequence()) || (k == "value" && typed_value(v)))
        })
    })
}

fn set_field(row: &mut Value, f: &Field) -> Result<()> {
    let mut before = read_field(row)?;
    before.data_type = data_type(row);
    if before.name != f.name {
        if !simple(row, &["type", "name", "value", "disabled", "description"]) {
            return Err(Unsupported("renaming a field with metadata"));
        }
        row["name"] = f.name.clone().into();
    }
    if before.data_type != f.data_type {
        let kind = stored_data_type(&f.data_type);
        if kind != f.data_type && f.data_type != "string" {
            return Err(Invalid("unknown variable data type"));
        }
        if kind.is_empty() {
            // Bruno writes plain strings for the implicit string type.
            if row["value"].is_mapping() {
                row["value"] = f.value.clone().into();
            }
        } else if row["value"].is_mapping() {
            row["value"]["type"] = kind.into();
        } else {
            let data = std::mem::take(&mut row["value"]);
            row["value"] = Value::Mapping(Mapping::new());
            row["value"]["type"] = kind.into();
            row["value"]["data"] = data;
        }
    }
    if before.value != f.value {
        if row["value"].is_mapping() {
            row["value"]["data"] = f.value.clone().into();
        } else {
            row["value"] = f.value.clone().into();
        }
    }
    if before.enabled != f.enabled {
        row["disabled"] = (!f.enabled).into();
    }
    Ok(())
}

// Query and path rows can be interleaved. Keep the other kind at its original
// position even when a query row is removed.
fn set_fields(node: &mut Value, kind: Option<&str>, old: &[Field], new: &[Field]) -> Result<()> {
    if old == new {
        return Ok(());
    }
    let (keep, extra) = align(old, new);
    let mut keep = old.iter().zip(keep);
    let mut rows = vec![];
    for mut row in list(node)?.iter().cloned() {
        if kind.is_some_and(|k| (k == "path") != (row["type"] == "path")) {
            rows.push(row);
            continue;
        }
        let (before, retained) = keep.next().ok_or(Invalid("inconsistent field list"))?;
        match retained {
            Some(f) => {
                set_field(&mut row, f)?;
                if before.description != f.description {
                    set_description(&mut row, &f.description)?;
                }
                rows.push(row);
            }
            None if !simple(&row, &["type", "name", "value", "disabled", "description"]) => {
                return Err(Unsupported("deleting a field with metadata"))
            }
            None => {}
        }
    }
    for f in extra {
        rows.push(new_field(f, kind)?);
    }
    *node = Value::Sequence(rows);
    Ok(())
}

fn new_field(f: &Field, kind: Option<&str>) -> Result<Value> {
    let mut row = Value::Mapping(Mapping::new());
    row["name"] = f.name.clone().into();
    let kind_name = stored_data_type(&f.data_type);
    if kind_name.is_empty() {
        row["value"] = f.value.clone().into();
    } else {
        row["value"]["type"] = kind_name.into();
        row["value"]["data"] = f.value.clone().into();
    }
    if let Some(k) = kind {
        row["type"] = k.into();
    }
    if !f.description.is_empty() {
        set_description(&mut row, &f.description)?;
    }
    if !f.enabled {
        row["disabled"] = true.into();
    }
    Ok(row)
}

/// Bruno's unary assertion operators, written with no `value`.
const UNARY_ASSERTIONS: [&str; 12] = [
    "isEmpty",
    "isNotEmpty",
    "isNull",
    "isUndefined",
    "isDefined",
    "isTruthy",
    "isFalsy",
    "isJson",
    "isNumber",
    "isString",
    "isBoolean",
    "isArray",
];

fn set_assertion(row: &mut Value, field: &Field) -> Result<()> {
    let (operator, expected) = field.value.split_once(' ').unwrap_or((&field.value, ""));
    row["expression"] = field.name.clone().into();
    row["operator"] = operator.into();
    if UNARY_ASSERTIONS.contains(&operator) && expected.is_empty() {
        if let Some(map) = row.as_mapping_mut() {
            map.remove("value");
        }
    } else if scalar(&row["value"], "")? != expected || row["value"].is_null() {
        row["value"] = expected.into();
    }
    let before = row["description"]
        .as_str()
        .or_else(|| row["description"]["content"].as_str())
        .unwrap_or_default();
    if before.trim().is_empty() && field.description.trim().is_empty() {
        // Nothing to show either way: leave an empty key as it was.
    } else if field.description.trim().is_empty() {
        if let Some(map) = row.as_mapping_mut() {
            map.remove("description");
        }
    } else if before != field.description {
        set_description(row, &field.description)?;
    }
    let enabled = row["disabled"] != true;
    if enabled != field.enabled {
        row["disabled"] = (!field.enabled).into();
    }
    Ok(())
}

fn set_assertions(node: &mut Value, old: &[Field], new: &[Field]) -> Result<()> {
    let (keep, extra) = align(old, new);
    let mut rows = Vec::with_capacity(new.len());
    for ((row, original), field) in list(node)?.iter().zip(old).zip(keep) {
        if field == Some(original) {
            rows.push(row.clone());
            continue;
        }
        if field.is_none_or(|f| row["expression"] != f.name)
            && !simple(
                row,
                &["expression", "operator", "value", "disabled", "description"],
            )
        {
            return Err(Unsupported(
                "deleting or renaming an assertion with metadata",
            ));
        }
        if let Some(field) = field {
            let mut updated = row.clone();
            set_assertion(&mut updated, field)?;
            rows.push(updated);
        }
    }
    for field in extra {
        let mut row = Value::Mapping(Mapping::new());
        set_assertion(&mut row, field)?;
        rows.push(row);
    }
    *node = Value::Sequence(rows);
    Ok(())
}

fn set_auth(http: &mut Value, old: &Request, new: &Request) -> Result<()> {
    set_auth_fields(http, old, new)?;
    if new.auth_type == "oauth2" && old.oauth2_params != new.oauth2_params {
        oauth2::write_params(&mut http["auth"], &new.oauth2_params)?;
    }
    Ok(())
}

fn set_auth_fields(http: &mut Value, old: &Request, new: &Request) -> Result<()> {
    if old.auth_type == new.auth_type && old.auth == new.auth {
        return Ok(());
    }
    let value = &http["auth"];
    if old.auth_type != new.auth_type {
        let mut known = auth_keys(&old.auth_type).to_vec();
        known.extend(["type", "mode"]);
        let mut previous = value.clone();
        if old.auth_type == "oauth1" && simple(&previous["privateKey"], &["type", "value"]) {
            // A typed key is part of OAuth1, including when leaving this mode.
            previous["privateKey"] = Value::Null;
        }
        let understood = if old.auth_type == "oauth2" {
            oauth2::known_only(value)
        } else {
            simple(&previous, &known)
        };
        if value.is_mapping() && !understood {
            return Err(Unsupported("switching auth with extra metadata"));
        }
        match new.auth_type.as_str() {
            "none" => {
                if let Some(map) = http.as_mapping_mut() {
                    map.remove("auth");
                }
                return Ok(());
            }
            "inherit" => {
                http["auth"] = "inherit".into();
                return Ok(());
            }
            mode => {
                http["auth"] = Value::Null;
                http["auth"]["type"] = mode.into();
            }
        }
    }
    if new.auth_type == "oauth2" {
        let previous = if old.auth_type == "oauth2" {
            old.auth.as_slice()
        } else {
            &[]
        };
        return oauth2::write(&mut http["auth"], previous, &new.auth);
    }
    let map = http["auth"]
        .as_mapping_mut()
        .ok_or(Invalid("expected auth mapping"))?;
    for f in &old.auth {
        if !new.auth.iter().any(|field| field.name == f.name) {
            map.remove(f.name.as_str());
        }
    }
    for f in &new.auth {
        if !old.auth.contains(f) || old.auth_type != new.auth_type {
            if f.name == "maxBodySize" && f.value.is_empty() {
                // bruno-filestore leaves an empty (null) body limit out.
                map.remove("maxBodySize");
                continue;
            }
            let value = if new.auth_type == "oauth1" {
                oauth1::yaml_value(f, map.get(f.name.as_str()))?
            } else if f.name == "maxBodySize" {
                // Bruno keeps the EdgeGrid body limit as a number.
                f.value
                    .parse::<u64>()
                    .map(Value::from)
                    .map_err(|_| Invalid("Max Body Size must be a number of bytes"))?
            } else {
                f.value.clone().into()
            };
            map.insert(f.name.clone().into(), value);
        }
    }
    Ok(())
}

fn update(root: &mut Value, old: &Request, new: &Request) -> Result<()> {
    let before = &old.settings;
    let after = &new.settings;
    let fresh = root["settings"].is_null();
    if before.encode_url != after.encode_url || (before != after && fresh) {
        root["settings"]["encodeUrl"] = after.encode_url.into();
    }
    if before.timeout_ms != after.timeout_ms
        || (before != after && after.timeout_ms.is_none() && fresh)
    {
        root["settings"]["timeout"] = match after.timeout_ms {
            Some(ms) => ms.into(),
            None => "inherit".into(),
        };
    }
    if before.max_redirects != after.max_redirects {
        root["settings"]["maxRedirects"] = (after.max_redirects as u64).into();
    }
    if before.follow_redirects != after.follow_redirects {
        root["settings"]["followRedirects"] = after.follow_redirects.into();
    }
    if before.forward_authorization != after.forward_authorization {
        root["settings"]["forwardAuthorizationHeader"] = after.forward_authorization.into();
    }
    if before.omit_headers != after.omit_headers {
        let names = crate::normalize_omit_headers(after.omit_headers.iter().map(String::as_str));
        if names.is_empty() {
            if let Some(settings) = root["settings"].as_mapping_mut() {
                settings.remove("omitHeaders");
            }
        } else {
            root["settings"]["omitHeaders"] =
                Value::Sequence(names.into_iter().map(Value::from).collect());
        }
    }
    if old.name != new.name {
        root["info"]["name"] = new.name.clone().into();
    }
    if old.tags != new.tags {
        if new.tags.is_empty() {
            if let Some(info) = root["info"].as_mapping_mut() {
                info.remove("tags");
            }
        } else {
            root["info"]["tags"] =
                Value::Sequence(new.tags.iter().map(|t| t.clone().into()).collect());
        }
    }
    if old.docs != new.docs {
        // The source patcher cannot delete text with a `#`, which it cannot
        // tell from a comment. An empty string reads as no docs in Bruno too.
        let removable = (root["docs"].is_string() || simple(&root["docs"], &["type", "content"]))
            && !old.docs.contains('#');
        let docs = &mut root["docs"];
        if new.docs.is_empty() && removable {
            if let Some(map) = root.as_mapping_mut() {
                map.remove("docs");
            }
        } else if docs.is_mapping() {
            if !docs["content"].is_null() && !docs["content"].is_string() {
                return Err(Unsupported("non-text request documentation"));
            }
            docs["content"] = new.docs.clone().into();
        } else {
            *docs = new.docs.clone().into();
        }
    }
    let kind = if new.body_type == "graphql" {
        "graphql"
    } else {
        "http"
    };
    let http = &mut root[kind];
    let switching = (old.body_type == "graphql") != (new.body_type == "graphql");
    if old.method != new.method || switching {
        http["method"] = new.method.clone().into();
    }
    if old.url != new.url {
        http["url"] = new.url.clone().into();
    }
    if old.headers != new.headers {
        set_fields(&mut http["headers"], None, &old.headers, &new.headers)?;
    }
    if old.params != new.params || old.path_params != new.path_params {
        set_fields(&mut http["params"], Some("query"), &old.params, &new.params)?;
        set_fields(
            &mut http["params"],
            Some("path"),
            &old.path_params,
            &new.path_params,
        )?;
    }
    if switching && !http["body"].is_null() {
        let known: &[&str] = if old.body_type == "graphql" {
            &["query", "variables", "operationName"]
        } else {
            &["type", "data"]
        };
        if !simple(&http["body"], known) {
            return Err(Unsupported("replacing body variants or structured data"));
        }
        http.as_mapping_mut().unwrap().remove("body");
    }
    if new.body_type == "graphql" {
        if switching || old.graphql != new.graphql {
            let mut body = &mut http["body"];
            if let Some(index) = variant(body)? {
                body = &mut body[index]["body"];
            }
            let before = &old.graphql;
            let after = &new.graphql;
            if switching || before.query != after.query {
                body["query"] = after.query.clone().into();
            }
            if before.variables != after.variables {
                body["variables"] = after.variables.clone().into();
            }
            if before.operation_name != after.operation_name {
                body["operationName"] = after.operation_name.clone().into();
            }
        }
    } else if upload::changed(old, new) {
        upload::edit(http, old, new)?;
    } else if new.body_type == "formUrlEncoded" {
        if old.body_type != new.body_type {
            http["body"]["type"] = "form-urlencoded".into();
            http["body"]["data"] = Value::Sequence(vec![]);
        }
        if old.form != new.form {
            set_fields(&mut http["body"]["data"], None, &old.form, &new.form)?;
        }
    } else if old.body != new.body || old.body_type != new.body_type {
        if old.body_type == "formUrlEncoded" {
            return Err(Unsupported(
                "replacing a structured form with a different body",
            ));
        }
        if new.body_type == "none" {
            if !http["body"].is_null() && !simple(&http["body"], &["type", "data"]) {
                return Err(Unsupported("removing body with metadata"));
            }
            http.as_mapping_mut().unwrap().remove("body");
        } else {
            if old.body_type != new.body_type {
                http["body"]["type"] = new.body_type.clone().into();
            }
            if old.body != new.body || http["body"]["data"].is_null() {
                http["body"]["data"] = new.body.clone().into();
            }
        }
    }
    set_auth(http, old, new)?;
    if old.assertions != new.assertions {
        set_assertions(
            &mut root["runtime"]["assertions"],
            &old.assertions,
            &new.assertions,
        )?;
    }
    if old.post_vars != new.post_vars {
        actions::write(
            &mut root["runtime"]["actions"],
            &old.post_vars,
            &new.post_vars,
        )?;
    }
    if old.vars != new.vars {
        set_fields(
            &mut root["runtime"]["variables"],
            None,
            &old.vars,
            &new.vars,
        )?;
    }
    set_scripts(
        root,
        "runtime",
        [
            (&old.pre_script, &new.pre_script),
            (&old.post_script, &new.post_script),
            (&old.tests, &new.tests),
        ],
    )
}

fn set_scripts(root: &mut Value, section: &str, changes: [(&str, &str); 3]) -> Result<()> {
    for (i, (before, after)) in changes.into_iter().enumerate() {
        if before == after {
            continue;
        }
        let node = &mut root[section]["scripts"];
        if node.is_null() {
            *node = Value::Sequence(vec![]);
        }
        let rows = node
            .as_sequence_mut()
            .ok_or(Invalid("expected scripts list"))?;
        if let Some(row) = rows.iter_mut().find(|r| r["type"] == SCRIPTS[i]) {
            row["code"] = after.into();
        } else {
            let mut row = Value::Mapping(Mapping::new());
            row["type"] = SCRIPTS[i].into();
            row["code"] = after.into();
            rows.push(row);
        }
    }
    Ok(())
}

fn collection_mapping(text: &str) -> Result<Value> {
    let original = load(text)?;
    if !original.is_mapping()
        || !(original["request"].is_mapping() || original["request"].is_null())
    {
        return Err(Invalid("expected an OpenCollection mapping"));
    }
    Ok(original)
}

/// The tags of a folder.yml's `info` node.
pub(super) fn folder_tags(text: &str) -> Result<Vec<String>> {
    Ok(tags(&load(text)?["info"]))
}

/// Replace the tags of a folder.yml's `info` node.
pub(super) fn edit_tags(text: &str, new: &[String]) -> Result<String> {
    patch_value(text, |doc| {
        if !doc["info"].is_mapping() && !doc["info"].is_null() {
            return Err(Unsupported("info is not a mapping"));
        }
        if new.is_empty() {
            if let Some(info) = doc["info"].as_mapping_mut() {
                info.remove("tags");
            }
        } else {
            doc["info"]["tags"] = Value::Sequence(new.iter().map(|t| t.clone().into()).collect());
        }
        Ok(())
    })
}

pub(super) fn edit_collection_settings(text: &str, old: &Scope, new: &Scope) -> Result<String> {
    // The source patcher needs a mapping node even in a newly touched file.
    let initialized;
    let text = if text
        .lines()
        .all(|line| line.trim().is_empty() || line.trim_start().starts_with('#'))
    {
        let nl = newline(text);
        let separator = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            nl
        };
        initialized = format!("{text}{separator}{{}}{nl}");
        &initialized
    } else {
        text
    };
    let original = collection_mapping(text)?;
    let mut desired = original.clone();
    for (key, before, after) in [
        ("headers", &old.headers, &new.headers),
        ("variables", &old.vars, &new.vars),
    ] {
        if before != after {
            set_fields(&mut desired["request"][key], None, before, after)?;
        }
    }
    if old.post_vars != new.post_vars {
        actions::write(
            &mut desired["request"]["actions"],
            &old.post_vars,
            &new.post_vars,
        )?;
    }
    set_scripts(
        &mut desired,
        "request",
        [
            (&old.pre_script, &new.pre_script),
            (&old.post_script, &new.post_script),
            (&old.tests, &new.tests),
        ],
    )?;
    if old.docs != new.docs {
        let docs = &mut desired["docs"];
        if docs.is_null() {
            docs["type"] = "text/markdown".into();
        }
        let content = if docs.is_mapping() {
            &mut docs["content"]
        } else {
            docs
        };
        if !content.is_null() && !content.is_string() {
            return Err(Unsupported("non-text collection documentation"));
        }
        *content = new.docs.clone().into();
    }
    let output = patch::render(text, &original, &desired, None, None)?;
    if load(&output)? != desired {
        return Err(Unsupported("collection edit would change other YAML data"));
    }
    Ok(output)
}

pub(super) fn edit_collection_auth(text: &str, old: &Request, new: &Request) -> Result<String> {
    let original = collection_mapping(text)?;
    let mut desired = original.clone();
    // Scalar auth (e.g. "auth: bearer") has no field map yet.
    if old.auth_type == new.auth_type && desired["request"]["auth"].is_string() {
        desired["request"]["auth"] = Value::Null;
        desired["request"]["auth"]["type"] = new.auth_type.clone().into();
    }
    set_auth(&mut desired["request"], old, new)?;
    let output = patch::render(text, &original, &desired, None, None)?;
    if load(&output)? != desired {
        return Err(Unsupported(
            "collection auth edit would change other YAML data",
        ));
    }
    Ok(output)
}

/// B22: add what a gRPC or WebSocket editor does not write to the `.yml`
/// text of a migrated request: `runtime.variables`, `runtime.assertions`
/// and scripts of the given types (appended to `runtime.scripts`). The
/// parts must be absent; each is read back afterwards.
pub(super) fn add_runtime(
    text: &str,
    vars: &[Field],
    assertions: &[Field],
    scripts: &[(&str, &str)],
) -> Result<String> {
    let original = load(text)?;
    if !original.is_mapping()
        || !(original["runtime"].is_mapping() || original["runtime"].is_null())
    {
        return Err(Unsupported("expected a runtime mapping"));
    }
    let mut desired = original.clone();
    let runtime = &mut desired["runtime"];
    if !vars.is_empty() {
        if !runtime["variables"].is_null() {
            return Err(Unsupported("the request already has runtime variables"));
        }
        set_fields(&mut runtime["variables"], None, &[], vars)?;
    }
    if !assertions.is_empty() {
        if !runtime["assertions"].is_null() {
            return Err(Unsupported("the request already has runtime assertions"));
        }
        set_assertions(&mut runtime["assertions"], &[], assertions)?;
    }
    for (kind, code) in scripts.iter().filter(|(_, code)| !code.is_empty()) {
        let node = &mut runtime["scripts"];
        if node.is_null() {
            *node = Value::Sequence(vec![]);
        }
        let rows = node
            .as_sequence_mut()
            .ok_or(Invalid("expected scripts list"))?;
        if rows.iter().any(|r| r["type"] == *kind) {
            return Err(Unsupported("the request already has this script"));
        }
        let mut row = Value::Mapping(Mapping::new());
        row["type"] = (*kind).into();
        row["code"] = (*code).into();
        rows.push(row);
    }
    if desired == original {
        return Ok(text.to_owned());
    }
    let output = patch::render(text, &original, &desired, None, None)?;
    let back = load(&output)?;
    if back != desired {
        return Err(Unsupported("runtime edit would change other YAML data"));
    }
    // Read the parts back as a request's runtime reads them.
    let runtime = &back["runtime"];
    let plain = |f: &Field| Field {
        data_type: stored_data_type(&f.data_type).to_owned(),
        ..f.clone()
    };
    let got = variables(&runtime["variables"])?;
    if got.iter().map(plain).ne(vars.iter().map(plain)) {
        return Err(Unsupported("the request's variables would change in YML"));
    }
    let mut got = Vec::new();
    for row in list(&runtime["assertions"])? {
        let operator = scalar(&row["operator"], "")?;
        let expected = scalar(&row["value"], "")?;
        let description = row["description"]
            .as_str()
            .or_else(|| row["description"]["content"].as_str())
            .unwrap_or_default()
            .trim()
            .to_owned();
        got.push((
            scalar(&row["expression"], "")?,
            format!("{operator} {expected}").trim_end().to_owned(),
            row["disabled"] != true,
            description,
        ));
    }
    let want = assertions.iter().map(|f| {
        (
            f.name.clone(),
            f.value.trim_end().to_owned(),
            f.enabled,
            f.description.trim().to_owned(),
        )
    });
    if got.into_iter().ne(want) {
        return Err(Unsupported("the request's assertions would change in YML"));
    }
    for (kind, code) in scripts.iter().filter(|(_, code)| !code.is_empty()) {
        let row = list(&runtime["scripts"])?
            .iter()
            .find(|r| r["type"] == *kind)
            .ok_or(Unsupported("a script would change in YML"))?;
        if scalar(&row["code"], "")? != *code {
            return Err(Unsupported("a script would change in YML"));
        }
    }
    Ok(output)
}

pub(super) fn set_meta(text: &str, name: Option<&str>, seq: Option<usize>) -> Result<String> {
    let original = load(text)?;
    if !original.is_mapping() {
        return Err(Invalid("expected a YAML mapping"));
    }
    let mut desired = original.clone();
    if !desired["info"].is_mapping() && !desired["info"].is_null() {
        return Err(Unsupported("info is not a mapping"));
    }
    if let Some(name) = name {
        desired["info"]["name"] = name.into();
    }
    if let Some(seq) = seq {
        desired["info"]["seq"] = (seq as u64).into();
    }
    if desired == original {
        return Ok(text.to_owned());
    }
    let output = patch::render(text, &original, &desired, None, None)?;
    if load(&output)? != desired {
        return Err(Unsupported("metadata edit would change other YAML data"));
    }
    Ok(output)
}

pub(super) use examples::{edit_examples, examples, normalized_example};

pub(super) fn edit(text: &str, old: &Request, new: &Request) -> Result<String> {
    let mut original = load(text)?;
    let mut rename = None;
    if (old.body_type == "graphql") != (new.body_type == "graphql") {
        let (from, to) = if new.body_type == "graphql" {
            ("http", "graphql")
        } else {
            ("graphql", "http")
        };
        let root = original
            .as_mapping_mut()
            .ok_or(Invalid("expected request mapping"))?;
        if root.contains_key(to) {
            return Err(Unsupported(
                "request already has both HTTP and GraphQL data",
            ));
        }
        // Keep the key in its original slot so the source patcher can still
        // match every nested node by index, including comments and extensions.
        let index = root
            .iter()
            .position(|(key, _)| key == from)
            .ok_or(Invalid("missing request"))?;
        *root = std::mem::take(root)
            .into_iter()
            .map(|(key, value)| (if key == from { to.into() } else { key }, value))
            .collect();
        rename = Some((index, to));
    }
    let mut desired = original.clone();
    if let Some((_, kind)) = rename {
        desired["info"]["type"] = kind.into();
    }
    update(&mut desired, old, new)?;
    let out = patch::render(text, &original, &desired, rename, None)?;
    if load(&out)? != desired {
        return Err(Unsupported("YAML edit would change other data"));
    }
    Ok(out)
}

/// Apply a semantic change to a YAML mapping document, editing only the
/// source lines of the nodes that change.
pub(super) fn patch_value(
    text: &str,
    change: impl FnOnce(&mut Value) -> Result<()>,
) -> Result<String> {
    let original = load(text)?;
    if !original.is_mapping() {
        return Err(Invalid("expected a YAML mapping"));
    }
    let mut desired = original.clone();
    change(&mut desired)?;
    if desired == original {
        return Ok(text.to_owned());
    }
    let output = patch::render(text, &original, &desired, None, None)?;
    if load(&output)? != desired {
        return Err(Unsupported("edit would change other YAML data"));
    }
    Ok(output)
}

/// Move an environment's secret declarations after its plain variables,
/// the order Bruno's envToJson lists them in (B22 migration).
pub(super) fn secrets_last(text: &str) -> Result<String> {
    let original = load(text)?;
    if original["variables"].is_null() {
        return Ok(text.to_owned());
    }
    let rows = list(&original["variables"])?;
    let (secret, plain): (Vec<usize>, Vec<usize>) =
        (0..rows.len()).partition(|&i| rows[i]["secret"] == true);
    let order: Vec<usize> = plain.into_iter().chain(secret).collect();
    if order.iter().copied().eq(0..rows.len()) {
        return Ok(text.to_owned());
    }
    patch::reorder_sequence(text, "variables", &order)
}
