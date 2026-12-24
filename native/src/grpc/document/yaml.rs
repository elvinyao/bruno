use super::{auth_keys, Request, Row, Value, PHASES};
mod patch;
use anyhow::{bail, ensure, Context, Result};
use serde_yaml_ng::{from_str, to_string, Mapping};

pub(super) const TEMPLATE: &str =
    "info:\n  name: ''\n  type: grpc\n  seq: 1\n\ngrpc:\n  url: ''\n  method: ''\n";

fn string(value: &Value) -> Result<String> {
    match value {
        Value::Null => Ok(String::new()),
        Value::String(s) => Ok(s.clone()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Number(n) => Ok(n.to_string()),
        _ => bail!("Expected a scalar gRPC field"),
    }
}

fn rows(value: &Value, messages: bool) -> Result<Vec<Row>> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    if let Some(s) = value.as_str().filter(|_| messages) {
        return Ok(vec![Row {
            value: s.into(),
            ..Row::message(1)
        }]);
    }
    let mut rows = Vec::new();
    for item in value.as_sequence().context("Expected a gRPC list")? {
        let mut extra = item
            .as_mapping()
            .context("Expected a gRPC list entry")?
            .clone();
        let (name, value) = if messages {
            ("title", "message")
        } else {
            ("name", "value")
        };
        extra.remove(name);
        extra.remove(value);
        if !messages {
            extra.remove("disabled");
        }
        let mut row = Row {
            name: string(&item[name])?,
            value: string(&item[value])?,
            disabled: !messages && item["disabled"].as_bool().unwrap_or(false),
            ..Default::default()
        };
        if !extra.is_empty() {
            row.extra = Value::Mapping(extra);
        }
        if messages && row.name.is_empty() {
            row.name = format!("message {}", rows.len() + 1);
        }
        rows.push(row);
    }
    Ok(rows)
}

pub(super) fn parse(text: &str) -> Result<Request> {
    let doc: Value = from_str(text)?;
    let grpc = &doc["grpc"];
    ensure!(
        doc["info"]["type"] == "grpc" && grpc.is_mapping(),
        "Expected an OpenCollection gRPC request"
    );
    let mut vars = std::collections::BTreeMap::new();
    if let Some(list) = doc["runtime"]["variables"].as_sequence() {
        for item in list {
            if let Some(name) = item["name"].as_str().filter(|_| item["disabled"] != true) {
                let val = &item["value"];
                vars.insert(
                    name.into(),
                    val.as_str()
                        .map(str::to_owned)
                        .unwrap_or(serde_json::to_string(val)?),
                );
            }
        }
    }
    let auth = &grpc["auth"];
    let mode = if auth.is_mapping() {
        string(auth.get("type").unwrap_or(&auth["mode"]))?
    } else {
        string(auth)?
    };
    let mut request = Request {
        name: string(&doc["info"]["name"])?,
        url: string(&grpc["url"])?,
        proto: string(&grpc["protoFilePath"])?,
        method: string(&grpc["method"])?,
        kind: string(&grpc["methodType"])?,
        metadata: rows(&grpc["metadata"], false)?,
        messages: rows(&grpc["message"], true)?,
        vars,
        auth_fields: if mode == "oauth2" {
            bruno_files::oauth2_yaml_fields(auth)?
        } else {
            auth_keys(&mode)
                .iter()
                .copied()
                .filter(|&name| !auth[name].is_null())
                .map(|name| {
                    Ok(bruno_files::Field {
                        data_type: String::new(),
                        description: String::new(),
                        name: name.into(),
                        value: string(&auth[name])?,
                        enabled: true,
                    })
                })
                .collect::<Result<_>>()?
        },
        auth: mode,
        scripts: Default::default(),
        docs: crate::ws::yaml_docs(&doc["docs"]),
    };
    request.sort_auth();
    if let Some(scripts) = doc["runtime"]["scripts"].as_sequence() {
        for script in scripts {
            if script["disabled"] != true {
                if let (Some(phase), Some(code)) =
                    (script["type"].as_str(), script["code"].as_str())
                {
                    request.add_script(phase, code);
                }
            }
        }
    }
    Ok(request)
}

fn entries(rows: &[Row], messages: bool) -> Value {
    let mut list = Vec::new();
    for row in rows {
        let mut item = row.extra.clone();
        if messages {
            item["title"] = row.name.clone().into();
            item["message"] = row.value.clone().into();
        } else {
            item["name"] = row.name.clone().into();
            item["value"] = row.value.clone().into();
            if row.disabled {
                item["disabled"] = true.into();
            }
        }
        list.push(item);
    }
    Value::Sequence(list)
}

// Patch only the edited keys of ordinary block mappings. Verify the full
// YAML tree afterward so unsupported layouts fail before writing.
fn replace(text: &mut String, section: &str, key: &str, value: &Value) -> Result<()> {
    let mut pos = 0;
    let mut lines = text.split_inclusive('\n');
    let heading = format!("{section}:");
    loop {
        let line = lines
            .next()
            .context("Expected a block-style YAML request")?;
        pos += line.len();
        if line.trim_end() == heading {
            break;
        }
    }
    let mut indent = None;
    let mut start = None;
    let mut end = pos;
    for line in lines {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            pos += line.len();
            continue;
        }
        let pad = line.len() - line.trim_start().len();
        if pad == 0 {
            break;
        }
        let width = *indent.get_or_insert(pad);
        if pad == width && !line.trim_start().starts_with('-') {
            if start.is_some() {
                break;
            }
            if line.trim_start().starts_with(&format!("{key}:")) {
                start = Some(pos);
            }
        }
        pos += line.len();
        end = pos;
    }
    let mut map = Mapping::new();
    map.insert(key.into(), value.clone());
    let mut replacement = String::new();
    let pad = " ".repeat(indent.unwrap_or(2));
    let start = start.unwrap_or(end);
    if !text[..start].ends_with('\n') {
        replacement.push('\n');
    }
    for line in to_string(&map)?.lines() {
        replacement.push_str(&pad);
        replacement.push_str(line);
        replacement.push('\n');
    }
    text.replace_range(start..end, &replacement);
    Ok(())
}

fn extra_metadata() -> anyhow::Error {
    bruno_files::Error::Unsupported("switching auth with extra metadata").into()
}

/// Whether an auth mapping holds only the keys of `mode` (and its type), so
/// replacing it loses nothing.
fn understood(auth: &Value, mode: &str) -> bool {
    auth.as_mapping().is_some_and(|map| {
        map.keys().all(|key| {
            key.as_str()
                .is_some_and(|key| matches!(key, "type" | "mode") || auth_keys(mode).contains(&key))
        })
    })
}

fn edit_auth(root: &mut Value, old: &Request, new: &Request) -> Result<()> {
    if old.auth == new.auth && old.auth_fields == new.auth_fields {
        return Ok(());
    }
    let auth = &mut root["grpc"]["auth"];
    if new.auth == "oauth2" {
        // OpenCollection nests OAuth 2.0 (flow, credentials, tokenConfig...).
        let previous: &[bruno_files::Field] = if old.auth == "oauth2" {
            &old.auth_fields
        } else {
            if auth.is_mapping() && !understood(auth, &old.auth) {
                return Err(extra_metadata());
            }
            *auth = Value::Mapping(Mapping::new());
            &[]
        };
        bruno_files::oauth2_yaml_write(auth, previous, &new.auth_fields)?;
        auth["type"] = "oauth2".into();
        return Ok(());
    }
    if old.auth == "oauth2" {
        // Leaving OAuth 2.0 replaces its nested mapping, so refuse when it
        // holds keys Bruno's fields do not cover (like HTTP's `set_auth`).
        if auth.is_mapping() && !bruno_files::oauth2_yaml_known_only(auth) {
            return Err(extra_metadata());
        }
        *auth = Value::Null;
    }
    if !auth.is_mapping() {
        if new.auth_fields.is_empty() {
            *auth = new.auth.clone().into();
            return Ok(());
        }
        *auth = Value::Mapping(Mapping::new());
    }
    let map = auth.as_mapping_mut().unwrap();
    for field in &old.auth_fields {
        if !new.auth_fields.iter().any(|next| next.name == field.name) {
            map.remove(field.name.as_str());
        }
    }
    // OpenCollection uses a scalar for inheritance. Leave extensions in
    // their mapping when a request carries provider-specific options.
    if new.auth_fields.is_empty()
        && map
            .keys()
            .all(|key| matches!(key.as_str(), Some("type" | "mode")))
    {
        *auth = new.auth.clone().into();
        return Ok(());
    }
    let mode = if map.contains_key("mode") && !map.contains_key("type") {
        "mode"
    } else {
        "type"
    };
    map.insert(mode.into(), new.auth.clone().into());
    for field in &new.auth_fields {
        if !old.auth_fields.contains(field) {
            map.insert(field.name.clone().into(), field.value.clone().into());
        }
    }
    Ok(())
}

// Preserve original sequence positions, even when disabled rows share a phase
// with an active hook. Extra fields on a cleared hook stay on an empty row.
fn edit_scripts(root: &mut Value, old: &Request, new: &Request) -> Result<Vec<usize>> {
    if old.scripts == new.scripts {
        return Ok(vec![]);
    }
    ensure!(
        root["runtime"].is_mapping() || root["runtime"].is_null(),
        "Expected a runtime mapping"
    );
    let scripts = &mut root["runtime"]["scripts"];
    if scripts.is_null() {
        *scripts = Value::Sequence(vec![]);
    }
    let list = scripts
        .as_sequence_mut()
        .context("Expected a scripts list")?;
    let mut removed = Vec::new();
    for (phase, _) in PHASES {
        if old.scripts.get(phase) == new.scripts.get(phase) {
            continue;
        }
        let mut source = new.scripts.get(phase);
        for (index, row) in list.iter_mut().enumerate() {
            if row["disabled"] == true || row["type"] != phase {
                continue;
            }
            if let Some(code) = source.take() {
                row["code"] = code.clone().into();
            } else if row.as_mapping().is_some_and(|map| {
                map.keys()
                    .all(|key| matches!(key.as_str(), Some("code" | "type" | "disabled")))
            }) {
                removed.push(index);
            } else {
                row["code"] = "".into();
            }
        }
        if let Some(code) = source {
            let mut row = Value::Null;
            row["type"] = phase.into();
            row["code"] = code.clone().into();
            list.push(row);
        }
    }
    removed.sort_unstable();
    for &index in removed.iter().rev() {
        list.remove(index);
    }
    Ok(removed)
}

pub(super) fn edit(text: &str, old: &Request, new: &Request) -> Result<String> {
    let mut expected: Value = from_str(text)?;
    let mut output = text.replace("\r\n", "\n");
    let mut change = |section: &str, key: &str, value: Value| -> Result<()> {
        replace(&mut output, section, key, &value)?;
        expected[section][key] = value;
        Ok(())
    };
    if old.name != new.name {
        change("info", "name", new.name.clone().into())?;
    }
    for (key, previous, next) in [
        ("url", &old.url, &new.url),
        ("method", &old.method, &new.method),
        ("methodType", &old.kind, &new.kind),
        ("protoFilePath", &old.proto, &new.proto),
    ] {
        if previous != next {
            change("grpc", key, next.clone().into())?;
        }
    }
    if old.metadata != new.metadata {
        change("grpc", "metadata", entries(&new.metadata, false))?;
    }
    if old.messages != new.messages {
        let value = match new.messages.as_slice() {
            [single] if single.name == "message 1" && single.extra.is_null() => {
                single.value.clone().into()
            }
            messages => entries(messages, true),
        };
        change("grpc", "message", value)?;
    }
    let previous = expected.clone();
    edit_auth(&mut expected, old, new)?;
    let removed = edit_scripts(&mut expected, old, new)?;
    if old.docs != new.docs {
        crate::ws::set_yaml_docs(&mut expected, &new.docs)?;
    }
    if previous != expected {
        output = patch::render(&output, &previous, &expected, &removed)?;
    }
    ensure!(
        from_str::<Value>(&output)? == expected,
        "Cannot safely patch this YAML layout"
    );
    if text.contains("\r\n") {
        output = output.replace('\n', "\r\n");
    }
    Ok(output)
}

#[test]
fn preserves_runtime_comments_descriptions_and_custom_titles() -> Result<()> {
    let text = format!("{TEMPLATE}  metadata:\n    - name: trace\n      value: abc\n      description: keep\n  message: '{{}}'\n\n# Keep this\nruntime:\n  variables:\n    - name: who\n      value: Ada\n");
    let req = parse(&text)?;
    assert_eq!(req.vars["who"], "Ada");
    let mut new = req.clone();
    new.metadata[0].disabled = true;
    new.messages[0].name = "Greeting".into();
    let out = edit(&text, &req, &new)?;
    assert!(out.contains("# Keep this\nruntime:"));
    assert!(out.contains("description: keep"));
    assert!(parse(&out)? == new);
    Ok(())
}
