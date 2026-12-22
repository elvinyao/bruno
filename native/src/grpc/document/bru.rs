use super::{auth_keys, Request, Row};
use anyhow::{ensure, Context, Result};
use std::ops::Range;

pub(super) const TEMPLATE: &str =
    "meta {\n  name: \n  type: grpc\n  seq: 1\n}\n\ngrpc {\n  url: \n  method: \n  body: grpc\n}\n";

struct Block<'a> {
    name: &'a str,
    range: Range<usize>,
    body: &'a str,
}

// Only a '}' in column zero ends a Bruno block. Nested JSON and scripts
// remain opaque when editing other sections.
fn blocks(text: &str) -> Result<Vec<Block<'_>>> {
    let mut lines = text.split_inclusive('\n');
    let mut offset = 0;
    let mut blocks = Vec::new();
    while let Some(line) = lines.next() {
        let start = offset;
        offset += line.len();
        let line = line.trim();
        if line.starts_with(['#', '/']) {
            continue;
        }
        let Some(name) = line.strip_suffix('{') else {
            continue;
        };
        let inner = offset;
        loop {
            let line = lines
                .next()
                .context("Missing closing brace in Bruno file")?;
            offset += line.len();
            if line.trim_end() == "}" {
                blocks.push(Block {
                    name: name.trim_end(),
                    range: start..offset,
                    body: &text[inner..offset - line.len()],
                });
                break;
            }
        }
    }
    Ok(blocks)
}

fn scalar(body: &str, key: &str) -> String {
    body.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.trim() == key).then(|| value.trim().to_string())
        })
        .unwrap_or_default()
}

fn rows(body: &str) -> Result<Vec<Row>> {
    let mut lines = body.lines();
    let mut rows = vec![];
    let mut annotation = String::new();
    while let Some(line) = lines.next() {
        let item = line.trim();
        if item.is_empty() || item.starts_with(['@', '#', '/']) {
            annotation.push_str(line);
            annotation.push('\n');
            continue;
        }
        let (key, value) = item.split_once(':').context("Expected name: value")?;
        let mut value = value.trim().to_string();
        if value == "'''" {
            let mut content = Vec::new();
            loop {
                let line = lines.next().context("Unclosed triple-quoted value")?;
                if line.trim() == "'''" {
                    break;
                }
                content.push(line.strip_prefix("    ").unwrap_or(line));
            }
            value = content.join("\n");
        }
        rows.push(Row {
            name: key.trim_start_matches('~').trim().trim_matches('"').into(),
            disabled: key.starts_with('~'),
            value,
            annotation: std::mem::take(&mut annotation),
            ..Default::default()
        });
    }
    Ok(rows)
}

pub(super) fn parse(text: &str) -> Result<Request> {
    let blocks = blocks(text)?;
    let get = |name: &str| blocks.iter().find(|b| b.name == name).map(|b| b.body);
    let meta = get("meta").context("Missing meta block")?;
    ensure!(scalar(meta, "type") == "grpc", "Expected a gRPC request");
    let grpc = get("grpc").context("Missing grpc block")?;
    let mut req = Request {
        name: scalar(meta, "name"),
        url: scalar(grpc, "url"),
        method: scalar(grpc, "method"),
        kind: scalar(grpc, "methodType"),
        proto: scalar(grpc, "protoPath"),
        auth: scalar(grpc, "auth"),
        ..Default::default()
    };
    if let Some(body) =
        get(&format!("auth:{}", req.auth)).filter(|_| !auth_keys(&req.auth).is_empty())
    {
        req.auth_fields = rows(body)?
            .into_iter()
            .filter(|r| auth_keys(&req.auth).contains(&r.name.as_str()))
            .map(|r| bruno_files::Field {
                data_type: String::new(),
                description: String::new(),
                name: r.name,
                value: r.value,
                enabled: !r.disabled,
            })
            .collect();
        req.sort_auth();
    }
    for block in blocks {
        match block.name {
            name if script_phase(name).is_some() => {
                let source = block
                    .body
                    .lines()
                    .map(|line| line.strip_prefix("  ").unwrap_or(line))
                    .collect::<Vec<_>>()
                    .join("\n");
                req.add_script(script_phase(name).unwrap(), &source)
            }
            "docs" => {
                req.docs = block
                    .body
                    .trim_start_matches(['\r', '\n'])
                    .lines()
                    .map(|line| line.strip_prefix("  ").unwrap_or(line))
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            "metadata" => req.metadata.extend(rows(block.body)?),
            "body:grpc" => {
                let mut message = Row::message(req.messages.len() + 1);
                for field in rows(block.body)? {
                    match field.name.as_str() {
                        "name" => message.name = field.value,
                        "content" => message.value = field.value,
                        _ => anyhow::bail!("Unsupported gRPC message field {}", field.name),
                    }
                }
                req.messages.push(message);
            }
            "vars:pre-request" => {
                req.vars.extend(
                    rows(block.body)?
                        .into_iter()
                        .filter(|r| !r.disabled)
                        .map(|r| (r.name, r.value)),
                );
            }
            _ => {}
        }
    }
    Ok(req)
}

fn script_phase(name: &str) -> Option<&str> {
    if name == "tests" {
        Some(name)
    } else {
        name.strip_prefix("script:")
            .filter(|p| p.starts_with("grpc:"))
    }
}

/// The docs block, written as Bruno does: each non-empty line indented.
fn docs_block(docs: &str) -> String {
    let mut out = String::from("docs {\n");
    for line in docs.split('\n') {
        if !line.is_empty() {
            out.push_str("  ");
        }
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

fn script_block(phase: &str, code: &str) -> String {
    let prefix = if phase == "tests" { "" } else { "script:" };
    format!("{prefix}{phase} {{\n  {}\n}}\n", code.replace('\n', "\n  "))
}

// Preserve annotations, unrecognized fields and their original spelling.
fn auth_body(body: &str, mode: &str, request: &Request) -> Result<String> {
    use std::fmt::Write;
    let mut output = String::new();
    let mut remaining = if mode == request.auth {
        request.auth_fields.clone()
    } else {
        vec![]
    };
    let mut lines = body.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let Some((key, value)) = line.split_once(':') else {
            output.push_str(line);
            continue;
        };
        let key = key.trim().trim_start_matches('~').trim_matches('"');
        let mut raw = line.to_string();
        if value.trim() == "'''" {
            for next in lines.by_ref() {
                raw.push_str(next);
                if next.trim() == "'''" {
                    break;
                }
            }
        }
        if !auth_keys(mode).contains(&key) {
            output.push_str(&raw);
            continue;
        }
        if let Some(i) = remaining.iter().position(|f| f.name == key) {
            let field = remaining.remove(i);
            let previous = rows(&raw)?.pop().context("Invalid authorization field")?;
            if previous.value == field.value && previous.disabled != field.enabled {
                output.push_str(&raw);
            } else {
                writeln!(
                    output,
                    "  {}{key}: {}",
                    if field.enabled { "" } else { "~" },
                    auth_value(&field.value)?
                )?;
            }
        }
    }
    for field in remaining {
        writeln!(
            output,
            "  {}{}: {}",
            if field.enabled { "" } else { "~" },
            field.name,
            auth_value(&field.value)?
        )?;
    }
    Ok(output)
}

fn auth_value(value: &str) -> Result<String> {
    if value.trim() != value || value.contains('\n') {
        multiline(value)
    } else {
        Ok(value.into())
    }
}

fn update(body: &str, changes: &[(&str, &str, &str)]) -> String {
    let mut lines = body.lines().map(str::to_string).collect::<Vec<_>>();
    for &(key, old, new) in changes {
        if old == new {
            continue;
        }
        let row = format!("  {key}: {new}");
        if let Some(index) = lines
            .iter()
            .position(|l| l.split_once(':').is_some_and(|(k, _)| k.trim() == key))
        {
            lines[index] = row;
        } else {
            lines.push(row);
        }
    }
    format!("{}\n", lines.join("\n"))
}

pub(super) fn edit(text: &str, old: &Request, new: &Request) -> Result<String> {
    use std::fmt::Write;
    for value in [&new.url, &new.name, &new.method, &new.kind, &new.proto] {
        ensure!(
            !value.contains(['\n', '\r']),
            "Expected single-line request fields"
        );
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut output = String::new();
    let mut pos = 0;
    let mut metadata = old.metadata != new.metadata;
    let mut messages = old.messages != new.messages;
    let mut scripts = new.scripts.clone();
    let mut docs = old.docs != new.docs;
    let auth_changed = old.auth != new.auth || old.auth_fields != new.auth_fields;
    let mut append_auth = auth_changed && !new.auth_fields.is_empty();
    let write_metadata = |out: &mut String| -> Result<()> {
        if !new.metadata.is_empty() {
            out.push_str("metadata {\n");
            for r in &new.metadata {
                ensure!(
                    !r.name.is_empty() && !r.name.contains([':', '\n', '\r']),
                    "Invalid metadata key"
                );
                let prefix = if r.disabled { "~" } else { "" };
                let value = if r.value.contains('\n') {
                    multiline(&r.value)?
                } else {
                    r.value.clone()
                };
                writeln!(out, "{}  {prefix}{}: {value}", r.annotation, r.name)?;
            }
            out.push_str("}\n");
        }
        Ok(())
    };
    let write_messages = |out: &mut String| -> Result<()> {
        for (i, r) in new.messages.iter().enumerate() {
            ensure!(!r.name.contains(['\r', '\n']), "Invalid message title");
            if i > 0 {
                out.push('\n');
            }
            writeln!(
                out,
                "body:grpc {{\n  name: {}\n  content: {}\n}}",
                r.name,
                multiline(&r.value)?
            )?;
        }
        Ok(())
    };
    let text = text.replace("\r\n", "\n");
    for block in blocks(&text)? {
        output.push_str(&text[pos..block.range.start]);
        pos = block.range.end;
        match block.name {
            "meta" if old.name != new.name => {
                let body = update(block.body, &[("name", &old.name, &new.name)]);
                writeln!(output, "meta {{\n{body}}}")?;
            }
            "grpc"
                if old.url != new.url
                    || old.method != new.method
                    || old.kind != new.kind
                    || old.proto != new.proto
                    || old.auth != new.auth =>
            {
                let body = update(
                    block.body,
                    &[
                        ("url", &old.url, &new.url),
                        ("method", &old.method, &new.method),
                        ("methodType", &old.kind, &new.kind),
                        ("protoPath", &old.proto, &new.proto),
                        ("auth", &old.auth, &new.auth),
                    ],
                );
                writeln!(output, "grpc {{\n{body}}}")?;
            }
            name if auth_changed && name.starts_with("auth:") => {
                let mode = &name["auth:".len()..];
                if (mode == new.auth || mode == old.auth) && !auth_keys(mode).is_empty() {
                    let body = auth_body(block.body, mode, new)?;
                    if !body.trim().is_empty() {
                        writeln!(output, "{name} {{\n{body}}}")?;
                    }
                    if mode == new.auth {
                        append_auth = false;
                    }
                } else {
                    output.push_str(&text[block.range]);
                }
            }
            name if script_phase(name).is_some() => {
                let phase = script_phase(name).unwrap();
                if old.scripts.get(phase) == new.scripts.get(phase) {
                    output.push_str(&text[block.range]);
                } else if let Some(code) = scripts.remove(phase) {
                    output.push_str(&script_block(phase, &code));
                }
                scripts.remove(phase);
            }
            "docs" if old.docs != new.docs => {
                if docs && !new.docs.is_empty() {
                    output.push_str(&docs_block(&new.docs));
                }
                docs = false;
            }
            "metadata" if old.metadata != new.metadata => {
                if metadata {
                    write_metadata(&mut output)?;
                    metadata = false;
                }
            }
            "body:grpc" if old.messages != new.messages => {
                if messages {
                    write_messages(&mut output)?;
                    messages = false;
                }
            }
            _ => output.push_str(&text[block.range]),
        }
    }
    output.push_str(&text[pos..]);
    if metadata || messages {
        if !output.ends_with('\n') {
            output.push('\n');
        }
        if metadata {
            output.push('\n');
            write_metadata(&mut output)?;
        }
        if messages {
            output.push('\n');
            write_messages(&mut output)?;
        }
    }
    if append_auth {
        let body = auth_body("", &new.auth, new)?;
        writeln!(output, "\nauth:{} {{\n{body}}}", new.auth)?;
    }
    for (phase, code) in scripts {
        output.push('\n');
        output.push_str(&script_block(&phase, &code));
    }
    if docs && !new.docs.is_empty() {
        if !output.ends_with('\n') {
            output.push('\n');
        }
        output.push('\n');
        output.push_str(&docs_block(&new.docs));
    }
    Ok(output.replace('\n', nl))
}

fn multiline(value: &str) -> Result<String> {
    ensure!(
        !value.contains("'''"),
        "Triple quotes cannot be embedded in a Bruno message"
    );
    Ok(format!("'''\n    {}\n  '''", value.replace('\n', "\n    ")))
}

#[test]
fn keeps_other_blocks_and_annotated_rows() -> Result<()> {
    let text = format!("{TEMPLATE}\nmetadata {{\n  @description('trace')\n  ~trace: old\n}}\n\nscript:grpc:before-call-start {{\n  // preserve\n}}\n");
    let req = parse(&text)?;
    let mut new = req.clone();
    new.metadata[0].value = "abc".into();
    new.method = "/echo.Provider/Echo".into();
    let out = edit(&text, &req, &new)?;
    assert!(out.contains("@description('trace')\n  ~trace: abc"));
    assert!(out.ends_with("script:grpc:before-call-start {\n  // preserve\n}\n"));
    assert!(parse(&out)? == new);
    Ok(())
}
