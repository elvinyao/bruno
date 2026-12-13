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
    let keys: &[&str] = match mode {
        "basic" => &["username", "password"],
        "bearer" => &["token"],
        "apikey" | "apiKey" => &["key", "value", "placement"],
        _ => &[],
    };
    let mut fields = Vec::new();
    for &key in keys {
        if let Some(value) = node.get(key) {
            fields.push(Field {
                name: key.into(),
                value: scalar(value)?,
                enabled: true,
            });
        }
    }
    Ok((mode.into(), fields))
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

// Locate the two nested mappings independently of quoting and indentation.
// Only fields edited by the workspace are replaced. Reparse the entire result
// to verify that unrelated keys, including runtime and settings, still match.
fn mapping(mut node: Node<'_>) -> Result<Node<'_>> {
    while !matches!(node.kind(), "flow_mapping" | "block_mapping") {
        let child = node
            .named_children(&mut node.walk())
            .find(|n| n.kind() != "comment");
        node = child.context("Unsupported YAML mapping")?;
    }
    Ok(node)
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

fn patch(source: &str, root: &Value, updates: &[(&str, &str)]) -> Result<String> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_yaml::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("Invalid YAML")?;
    ensure!(!tree.root_node().has_error(), "Unsupported YAML syntax");
    let top = mapping(tree.root_node())?;
    let mut output = source.to_owned();
    let mut edits = Vec::new();
    let nl = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    for &(section, key) in updates {
        let parent = pair(top, source, section)
            .and_then(|p| p.child_by_field_name("value"))
            .context("Missing section")?;
        let map = mapping(parent)?;
        let value = &root[section][key];
        let indent = " ".repeat(map.start_position().column);
        let formatted =
            if map.kind() == "block_mapping" && (value.is_mapping() || value.is_sequence()) {
                let block = serde_yaml_ng::to_string(value)?;
                let mut text = String::new();
                for line in block.lines() {
                    text.push_str(nl);
                    text.push_str(&indent);
                    text.push_str("  ");
                    text.push_str(line);
                }
                text
            } else {
                format!(" {}", serde_json::to_string(value)?)
            };
        if let Some(p) = pair(map, source, key) {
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
    if new {
        Ok(serde_yaml_ng::to_string(&root)?)
    } else {
        patch(source, &root, &updates)
    }
}
