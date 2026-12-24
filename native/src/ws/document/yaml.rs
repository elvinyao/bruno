use super::*;
use serde_yaml_ng::Value;
use tree_sitter::{Node, Parser};

fn scalar(value: &Value) -> Result<String> {
    Ok(match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => bail!("Expected a YAML scalar"),
    })
}

fn list(value: &Value) -> Result<&[Value]> {
    match value {
        Value::Null => Ok(&[]),
        Value::Sequence(items) => Ok(items),
        _ => bail!("Expected a YAML list"),
    }
}

fn fields(value: &Value) -> Result<Vec<Field>> {
    list(value)?
        .iter()
        .map(|row| {
            let value = &row["value"];
            Ok(Field {
                data_type: String::new(),
                description: String::new(),
                name: scalar(&row["name"])?,
                value: scalar(value.get("data").unwrap_or(value))?,
                enabled: row["disabled"] != true,
            })
        })
        .collect()
}

fn payload(value: &Value, name: String) -> Result<Payload> {
    ensure!(value.is_mapping(), "Expected a WebSocket message");
    Ok(Payload {
        name,
        kind: value["type"].as_str().unwrap_or("text").into(),
        data: scalar(&value["data"])?,
    })
}

fn auth(node: &Value) -> Result<(String, Vec<Field>)> {
    let mode = match node {
        Value::Null => "none",
        Value::String(mode) => mode.as_str(),
        Value::Mapping(_) => node
            .get("type")
            .unwrap_or(&node["mode"])
            .as_str()
            .context("Missing WebSocket authorization type")?,
        _ => bail!("Invalid WebSocket authorization"),
    };
    if mode == "oauth2" {
        let mut fields = bruno_files::oauth2_yaml_fields(node)?;
        sort_oauth2(&mut fields);
        return Ok((mode.into(), fields));
    }
    let mut fields = Vec::new();
    for &key in auth_keys(mode) {
        fields.push(Field {
            data_type: String::new(),
            description: String::new(),
            name: key.into(),
            value: scalar(&node[key])?,
            enabled: true,
        });
    }
    Ok((mode.into(), fields))
}

fn setting(value: &Value) -> Option<String> {
    match value {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// OpenCollection keeps settings as numbers, written as Bruno's
/// `Number(text)` gives them: blank is 0, `1e3` is 1000, `-5.0` is -5.
/// Text that is not a number (Bruno writes 0) stays text, so the file reads
/// back as edited; the Settings tab marks it invalid.
fn setting_value(text: &str) -> Value {
    let text = text.trim();
    if text.is_empty() {
        return 0.into();
    }
    if let Ok(n) = text.parse::<i64>() {
        return n.into();
    }
    match text.parse::<f64>().ok().filter(|n| n.is_finite()) {
        Some(n) if n.fract() == 0. && n.abs() < 9_007_199_254_740_992. => (n as i64).into(),
        Some(n) => n.into(),
        None => text.into(),
    }
}

/// A setting as typed, in the form the .yml file reads back.
pub(super) fn canonical_setting(text: &str) -> String {
    setting(&setting_value(text)).unwrap_or_default()
}

/// `docs` as text, or a `{ type, content }` mapping's content.
/// A string as Bruno's `stringifyYml` writes it (yaml, `PLAIN` strings):
/// plain where YAML reads it back as the same string, else quoted, double
/// unless only single quotes avoid escaping. `flow` forbids `,[]{}` in a
/// plain scalar.
pub(crate) fn plain_scalar(text: &str, flow: bool) -> String {
    let value = Value::String(text.to_owned());
    let plain = serde_yaml_ng::to_string(&value).unwrap_or_default();
    let plain = plain.strip_suffix('\n').unwrap_or(&plain);
    let safe = !text.is_empty()
        && plain == text
        && !(flow && plain.contains([',', '[', ']', '{', '}']))
        && serde_yaml_ng::from_str::<Value>(plain).ok() == Some(value);
    if safe {
        plain.to_owned()
    } else if text.contains('"') && !text.contains('\'') && !text.chars().any(char::is_control) {
        format!("'{text}'")
    } else {
        serde_json::to_string(text).unwrap_or_default()
    }
}

pub(crate) fn docs(value: &Value) -> String {
    value
        .as_str()
        .or_else(|| value["content"].as_str())
        .unwrap_or_default()
        .to_owned()
}

/// Write the docs into `root`: the content of a `{ type, content }` mapping,
/// else a plain string; empty docs remove the key, as Bruno writes none.
/// Returns the section and key that changed.
pub(crate) fn set_docs(root: &mut Value, docs: &str) -> Result<(&'static str, &'static str)> {
    let current = &mut root["docs"];
    if docs.is_empty() {
        if let Some(map) = root.as_mapping_mut() {
            map.remove("docs");
        }
        Ok(("", "docs"))
    } else if current.is_mapping() {
        ensure!(
            current["content"].is_null() || current["content"].is_string(),
            "Cannot rewrite these docs"
        );
        current["content"] = docs.into();
        Ok(("docs", "content"))
    } else {
        *current = docs.into();
        Ok(("", "docs"))
    }
}

pub(super) fn parse(source: &str) -> Result<Request> {
    let root: Value = serde_yaml_ng::from_str(source)?;
    let ws = &root["websocket"];
    ensure!(
        root["info"]["type"] == "websocket" && ws.is_mapping(),
        "Expected a WebSocket request"
    );
    let (auth_type, auth) = auth(&ws["auth"])?;
    let mut scripts = list(&root["runtime"]["scripts"])?
        .iter()
        .filter(|row| row["type"] == "before-request" && row["disabled"] != true);
    let pre_script = scripts
        .next()
        .map(|row| scalar(&row["code"]))
        .transpose()?
        .unwrap_or_default();
    ensure!(
        scripts.next().is_none(),
        "Duplicate WebSocket pre-request script"
    );
    let mut request = Request {
        name: scalar(&root["info"]["name"])?,
        url: scalar(&ws["url"])?,
        headers: fields(&ws["headers"])?,
        vars: fields(&root["runtime"]["variables"])?,
        auth_type,
        auth,
        pre_script,
        messages: Vec::new(),
        selected: 0,
        timeout: setting(&root["settings"]["timeout"]),
        keep_alive: setting(&root["settings"]["keepAliveInterval"]),
        docs: docs(&root["docs"]),
    };
    let message = &ws["message"];
    if let Some(variants) = message.as_sequence() {
        for (i, variant) in variants.iter().enumerate() {
            if variant["selected"] == true {
                request.selected = i;
            }
            request
                .messages
                .push(payload(&variant["message"], scalar(&variant["title"])?)?);
        }
    } else if !message.is_null() {
        request.messages.push(payload(message, String::new())?);
    }
    Ok(request)
}

fn check_keys(row: &Value, keys: &[&str]) -> Result<()> {
    let map = row.as_mapping().context("Expected a YAML mapping")?;
    ensure!(
        map.keys()
            .all(|k| k.as_str().is_some_and(|s| keys.contains(&s))),
        "Edit would discard extra YAML fields"
    );
    Ok(())
}

fn messages(original: &Value, request: &Request) -> Result<Value> {
    if original.is_mapping() {
        check_keys(original, &["type", "data"])?;
    } else {
        for variant in list(original)? {
            check_keys(variant, &["title", "selected", "message"])?;
            check_keys(&variant["message"], &["type", "data"])?;
        }
    }
    let mut variants = Vec::new();
    for (i, payload) in request.messages.iter().enumerate() {
        let mut msg = Value::Null;
        msg["type"] = payload.kind.clone().into();
        msg["data"] = payload.data.clone().into();
        if request.messages.len() == 1 && payload.name.is_empty() {
            return Ok(msg);
        }
        let mut variant = Value::Null;
        variant["title"] = payload.name.clone().into();
        variant["selected"] = (request.selected == i).into();
        variant["message"] = msg;
        variants.push(variant);
    }
    Ok(Value::Sequence(variants))
}

// Locate nested mappings and sequences independently of quoting and indentation.
// Only fields edited by the workspace are replaced. Reparse the entire result
// to verify that unrelated keys, including runtime and settings, still match.
fn container(mut node: Node<'_>) -> Result<Node<'_>> {
    while !matches!(
        node.kind(),
        "flow_mapping" | "block_mapping" | "flow_sequence" | "block_sequence"
    ) {
        let child = node
            .named_children(&mut node.walk())
            .find(|n| n.kind() != "comment");
        node = child.context("Unsupported YAML structure")?;
    }
    Ok(node)
}

fn child<'a>(map: Node<'a>, source: &str, key: &str) -> Result<Node<'a>> {
    container(
        pair(map, source, key)
            .and_then(|p| p.child_by_field_name("value"))
            .context("Missing YAML section")?,
    )
}

fn pair<'a>(node: Node<'a>, source: &str, key: &str) -> Option<Node<'a>> {
    node.named_children(&mut node.walk()).find(|p| {
        p.child_by_field_name("key").is_some_and(|k| {
            serde_yaml_ng::from_str::<String>(&source[k.byte_range()])
                .as_deref()
                .ok()
                == Some(key)
        })
    })
}

fn has_comment(node: Node<'_>) -> bool {
    node.kind() == "comment" || node.named_children(&mut node.walk()).any(has_comment)
}

fn remove_pair(map: Node<'_>, pair: Node<'_>) -> Result<std::ops::Range<usize>> {
    ensure!(!has_comment(pair), "Edit would remove a YAML comment");
    let mut range = pair.byte_range();
    if map.kind() == "flow_mapping" {
        if let Some(comma) = pair.next_sibling().filter(|n| n.kind() == ",") {
            range.end = comma.end_byte();
        } else if let Some(comma) = pair.prev_sibling().filter(|n| n.kind() == ",") {
            range.start = comma.start_byte();
        }
    }
    Ok(range)
}

fn format_value(map: Node<'_>, value: &Value, nl: &str, indent: &str) -> Result<String> {
    if map.kind() == "block_mapping" {
        if value.is_mapping() || value.is_sequence() {
            let mut text = String::new();
            for line in serde_yaml_ng::to_string(value)?.lines() {
                text.push_str(nl);
                text.push_str(indent);
                text.push_str("  ");
                text.push_str(line);
            }
            return Ok(text);
        }
        if value
            .as_str()
            .is_some_and(|s| s.contains('\n') && !s.ends_with('\n'))
        {
            let scalar = serde_yaml_ng::to_string(value)?;
            let block = scalar
                .trim_end_matches('\n')
                .replace('\n', &format!("{nl}{indent}"));
            return Ok(format!(" {block}"));
        }
    }
    Ok(format!(" {}", serde_json::to_string(value)?))
}

fn patch(
    source: &str,
    root: &Value,
    updates: &[(&str, &str)],
    script_index: Option<usize>,
) -> Result<String> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_yaml::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("Invalid YAML")?;
    ensure!(!tree.root_node().has_error(), "Unsupported YAML syntax");
    let top = container(tree.root_node())?;
    let mut output = source.to_owned();
    let mut edits = Vec::new();
    let nl = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    for &(section, key) in updates {
        let (map, parent) = match section {
            "" => (top, root),
            "auth" => (
                child(child(top, source, "websocket")?, source, "auth")?,
                &root["websocket"]["auth"],
            ),
            "script" => {
                let seq = child(child(top, source, "runtime")?, source, "scripts")?;
                let scripts = &root["runtime"]["scripts"];
                if let Some(index) = script_index {
                    let item = seq
                        .named_children(&mut seq.walk())
                        .filter(|n| n.kind() != "comment")
                        .nth(index)
                        .context("Missing YAML script")?;
                    (container(item)?, &scripts[index])
                } else {
                    // Insert a single item without reserializing other scripts.
                    let row = serde_json::to_string(&scripts[0])?;
                    let pos = seq.start_byte();
                    if seq.kind() == "flow_sequence" {
                        edits.push((pos + 1..pos + 1, format!("{row}, ")));
                    } else {
                        let indent = " ".repeat(seq.start_position().column);
                        edits.push((pos..pos, format!("- {row}{nl}{indent}")));
                    }
                    continue;
                }
            }
            _ => (child(top, source, section)?, &root[section]),
        };
        let value = &parent[key];
        let indent = " ".repeat(map.start_position().column);
        let formatted = format_value(map, value, nl, &indent)?;
        if let Some(p) = pair(map, source, key) {
            if parent.get(key).is_none() {
                edits.push((remove_pair(map, p)?, String::new()));
                continue;
            }
            if matches!(section, "auth" | "script") {
                if let Some(node) = p.child_by_field_name("value") {
                    ensure!(!has_comment(node), "Edit would remove a YAML comment");
                    let end = node.start_byte()
                        + source[node.byte_range()]
                            .trim_end_matches(['\r', '\n'])
                            .len();
                    edits.push((node.start_byte()..end, formatted.trim_start().to_owned()));
                    continue;
                }
            }
            let colon = p.child_by_field_name("key").unwrap().end_byte();
            let start = colon
                + source[colon..p.end_byte()]
                    .find(':')
                    .context("Missing colon")?
                + 1;
            let end = start
                + source[start..p.end_byte()]
                    .trim_end_matches(['\r', '\n'])
                    .len();
            ensure!(!has_comment(p), "Edit would remove a YAML comment");
            edits.push((start..end, formatted));
        } else if map.kind() == "flow_mapping" {
            let pos = map.end_byte() - 1;
            let comma = if map.named_child_count() == 0 {
                ""
            } else {
                ", "
            };
            edits.push((pos..pos, format!("{comma}{key}:{formatted}")));
        } else {
            let pos = map.start_byte();
            edits.push((pos..pos, format!("{key}:{formatted}{nl}{indent}")));
        }
    }
    edits.sort_by_key(|(r, _)| r.start);
    for (range, text) in edits.into_iter().rev() {
        output.replace_range(range, &text);
    }
    ensure!(
        &serde_yaml_ng::from_str::<Value>(&output)? == root,
        "Cannot preserve YAML structure"
    );
    Ok(output)
}

fn update_auth(
    ws: &mut Value,
    old: &Request,
    req: &Request,
    updates: &mut Vec<(&str, &str)>,
) -> Result<()> {
    if old.auth_type == req.auth_type && old.auth == req.auth {
        return Ok(());
    }
    if req.auth_type == "oauth2" {
        // OpenCollection nests OAuth 2.0: the auth mapping is written whole.
        let previous: &[Field] = if old.auth_type == "oauth2" {
            &old.auth
        } else {
            if ws["auth"].is_mapping() {
                let mut keys = auth_keys(&old.auth_type).to_vec();
                keys.extend(["type", "mode"]);
                check_keys(&ws["auth"], &keys)?;
            }
            ws["auth"] = Value::Mapping(Default::default());
            &[]
        };
        bruno_files::oauth2_yaml_write(&mut ws["auth"], previous, &req.auth)?;
        ws["auth"]["type"] = "oauth2".into();
        updates.push(("websocket", "auth"));
        return Ok(());
    }
    if old.auth_type == "oauth2" {
        // Leaving OAuth 2.0 replaces its nested mapping, so refuse when it
        // holds keys Bruno's fields do not cover (like HTTP's `set_auth`).
        if ws["auth"].is_mapping() && !bruno_files::oauth2_yaml_known_only(&ws["auth"]) {
            return Err(
                bruno_files::Error::Unsupported("switching auth with extra metadata").into(),
            );
        }
        ws["auth"] = Value::Null;
    }
    if old.auth_type == req.auth_type && ws["auth"].is_mapping() {
        for &key in auth_keys(&req.auth_type) {
            if let Some(field) = req
                .auth
                .iter()
                .find(|f| f.name == key && !old.auth.contains(f))
            {
                ws["auth"][key] = field.value.clone().into();
                updates.push(("auth", key));
            }
        }
        return Ok(());
    }
    if ws["auth"].is_mapping() {
        let mut keys = auth_keys(&old.auth_type).to_vec();
        keys.extend(["type", "mode"]);
        check_keys(&ws["auth"], &keys)?;
    }
    updates.push(("websocket", "auth"));
    match req.auth_type.as_str() {
        "none" => {
            ws.as_mapping_mut()
                .context("Expected WebSocket mapping")?
                .remove("auth");
        }
        "inherit" => ws["auth"] = "inherit".into(),
        mode => {
            let mut auth = Value::Null;
            auth["type"] = mode.into();
            for field in &req.auth {
                auth[&field.name] = field.value.clone().into();
            }
            ws["auth"] = auth;
        }
    }
    Ok(())
}

fn update_script(
    root: &mut Value,
    code: &str,
    updates: &mut Vec<(&str, &str)>,
) -> Result<Option<usize>> {
    let runtime = &mut root["runtime"];
    ensure!(
        runtime.is_mapping() || runtime.is_null(),
        "Expected a runtime mapping"
    );
    let scripts = list(&runtime["scripts"])?;
    let index = scripts
        .iter()
        .position(|row| row["type"] == "before-request" && row["disabled"] != true);
    if let Some(i) = index {
        runtime["scripts"][i]["code"] = code.into();
        updates.push(("script", "code"));
    } else {
        let mut row = Value::Null;
        row["type"] = "before-request".into();
        row["code"] = code.into();
        if scripts.is_empty() {
            updates.push(if runtime.is_null() {
                ("", "runtime")
            } else {
                ("runtime", "scripts")
            });
            runtime["scripts"] = Value::Sequence(vec![row]);
        } else {
            runtime["scripts"].as_sequence_mut().unwrap().insert(0, row);
            updates.push(("script", "code"));
        }
    }
    Ok(index)
}

pub(super) fn render(source: &str, old: &Request, request: &Request) -> Result<String> {
    let new = source.is_empty();
    let mut root: Value = if new {
        serde_yaml_ng::from_str(
            "info:\n  type: websocket\n  seq: 1\nwebsocket:\n  auth: inherit\n",
        )?
    } else {
        serde_yaml_ng::from_str(source)?
    };
    let mut updates = Vec::new();
    if new || old.name != request.name {
        root["info"]["name"] = request.name.clone().into();
        updates.push(("info", "name"));
    }
    let ws = &mut root["websocket"];
    update_auth(ws, old, request, &mut updates)?;
    if new || old.url != request.url {
        ws["url"] = request.url.clone().into();
        updates.push(("websocket", "url"));
    }
    if old.headers != request.headers {
        for header in list(&ws["headers"])? {
            check_keys(header, &["name", "value", "disabled"])?;
            ensure!(
                !header["value"].is_mapping(),
                "Cannot rewrite typed headers"
            );
        }
        let mut rows = Vec::new();
        for header in &request.headers {
            let mut row = Value::Null;
            row["name"] = header.name.clone().into();
            row["value"] = header.value.clone().into();
            if !header.enabled {
                row["disabled"] = true.into();
            }
            rows.push(row);
        }
        ws["headers"] = Value::Sequence(rows);
        updates.push(("websocket", "headers"));
    }
    if new || old.messages != request.messages || old.selected != request.selected {
        ws["message"] = messages(&ws["message"], request)?;
        updates.push(("websocket", "message"));
    }
    if old.timeout != request.timeout || old.keep_alive != request.keep_alive {
        let existed = root["settings"].is_mapping();
        if !existed {
            root["settings"] = Value::Mapping(Default::default());
        }
        let settings = &mut root["settings"];
        for (key, old, new) in [
            ("timeout", &old.timeout, &request.timeout),
            ("keepAliveInterval", &old.keep_alive, &request.keep_alive),
        ] {
            if old == new && existed {
                continue;
            }
            match new {
                Some(text) => settings[key] = setting_value(text),
                None => {
                    if let Some(map) = settings.as_mapping_mut() {
                        map.remove(key);
                    }
                }
            }
            if existed {
                updates.push(("settings", key));
            }
        }
        if !existed {
            updates.push(("", "settings"));
        }
    }
    if old.docs != request.docs && !(new && request.docs.is_empty()) {
        updates.push(set_docs(&mut root, &request.docs)?);
    }
    let script_index = if old.pre_script != request.pre_script {
        update_script(&mut root, &request.pre_script, &mut updates)?
    } else {
        None
    };
    if new {
        Ok(serde_yaml_ng::to_string(&root)?)
    } else {
        patch(source, &root, &updates, script_index)
    }
}
