use super::*;
use std::ops::Range;

struct Block<'a> {
    key: &'a str,
    range: Range<usize>,
    inner: &'a str,
}

// In Bruno v2 only a closing brace in column zero ends a block.
fn blocks(source: &str) -> Result<Vec<Block<'_>>> {
    let mut result = Vec::new();
    let mut lines = source.split_inclusive('\n');
    let mut end = 0;
    while let Some(line) = lines.next() {
        let start = end;
        end += line.len();
        if comment(line.trim()) {
            continue;
        }
        let Some(key) = line.trim().strip_suffix('{') else {
            continue;
        };
        let body = end;
        loop {
            let line = lines.next().context("Unclosed Bruno block")?;
            let offset = end;
            end += line.len();
            if line.trim_end() == "}" {
                result.push(Block {
                    key: key.trim(),
                    range: start..end,
                    inner: &source[body..offset],
                });
                break;
            }
        }
    }
    Ok(result)
}

fn comment(line: &str) -> bool {
    line.is_empty() || line.starts_with('#') || line.starts_with("//")
}

fn rows(inner: &str, replacing: bool) -> Result<Vec<Field>> {
    let mut lines = inner.lines();
    let mut rows = Vec::new();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if comment(line) {
            ensure!(
                !replacing || line.is_empty(),
                "Edit would remove a Bruno comment"
            );
            continue;
        }
        let (key, raw) = line.split_once(':').context("Expected a key and value")?;
        let name = key.trim_end().trim_start_matches('~').trim_matches('"');
        let mut value = raw.trim().to_owned();
        if value == "'''" {
            let mut body = Vec::new();
            loop {
                let part = lines.next().context("Unclosed Bruno multiline value")?;
                if part.trim() == "'''" {
                    break;
                }
                // bruno-lang drops a line's first four characters, so a
                // shorter blank line (Bruno's own empty message) is empty.
                let blank = part.len() < 4 && part.trim().is_empty();
                body.push(
                    part.strip_prefix("    ")
                        .unwrap_or(if blank { "" } else { part }),
                );
            }
            value = body.join("\n");
        }
        rows.push(Field {
            data_type: String::new(),
            description: String::new(),
            name: name.to_owned(),
            value,
            enabled: !key.starts_with('~'),
        });
    }
    Ok(rows)
}

fn scalar<'a>(inner: &'a str, key: &str) -> Result<&'a str> {
    optional_scalar(inner, key)?.context("Missing WebSocket field")
}

fn optional_scalar<'a>(inner: &'a str, key: &str) -> Result<Option<&'a str>> {
    let mut values = inner
        .lines()
        .filter_map(|line| line.trim().split_once(':'))
        .filter(|(k, _)| k.trim() == key);
    let value = values.next().map(|(_, v)| v.trim());
    ensure!(
        values.next().is_none() && value != Some("'''"),
        "Expected one single-line {key}"
    );
    Ok(value)
}

pub(super) fn parse(source: &str) -> Result<Request> {
    let blocks = blocks(source)?;
    let one = |key: &str| -> Result<Option<&str>> {
        let mut found = blocks.iter().filter(|b| b.key == key);
        let first = found.next();
        ensure!(found.next().is_none(), "Duplicate {key} block");
        Ok(first.map(|b| b.inner))
    };
    let meta = one("meta")?.context("Missing meta block")?;
    ensure!(
        scalar(meta, "type")? == "ws",
        "Expected a WebSocket request"
    );
    let ws = one("ws")?.context("Missing ws block")?;
    let auth_type = optional_scalar(ws, "auth")?.unwrap_or("none");
    let mut auth = match auth_type {
        "basic" | "bearer" | "apikey" | "apiKey" | "oauth2" => {
            let block = format!("auth:{auth_type}");
            rows(one(&block)?.unwrap_or_default(), false)?
        }
        _ => Vec::new(),
    };
    for field in &mut auth {
        if field.name == "placement" && field.value == "queryparams" {
            field.value = "query".into();
        }
    }
    let pre_script = one("script:pre-request")?
        .unwrap_or_default()
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    let mut request = Request {
        name: scalar(meta, "name")?.into(),
        url: scalar(ws, "url")?.into(),
        headers: rows(one("headers")?.unwrap_or_default(), false)?,
        vars: rows(one("vars:pre-request")?.unwrap_or_default(), false)?,
        auth_type: auth_type.into(),
        auth,
        pre_script,
        messages: Vec::new(),
        selected: 0,
        timeout: None,
        keep_alive: None,
        docs: docs(one("docs")?.unwrap_or_default()),
    };
    if let Some(settings) = one("settings")? {
        request.timeout = optional_scalar(settings, "timeout")?.map(str::to_owned);
        request.keep_alive = optional_scalar(settings, "keepAliveInterval")?.map(str::to_owned);
    }
    for var in &mut request.vars {
        var.name = var.name.trim_start_matches('@').to_owned();
    }
    for block in blocks.iter().filter(|b| b.key == "body:ws") {
        let mut message = Payload::default();
        for row in rows(block.inner, false)? {
            match row.name.as_str() {
                "name" => message.name = row.value,
                "type" if !row.value.is_empty() => message.kind = row.value,
                "content" => message.data = row.value,
                "selected" if row.value == "true" => request.selected = request.messages.len(),
                _ => (),
            }
        }
        request.messages.push(message);
    }
    Ok(request)
}

fn replace_row(block: &str, key: &str, value: &str, nl: &str) -> String {
    let mut output = String::new();
    let mut found = false;
    for line in block.split_inclusive('\n') {
        if line
            .trim()
            .split_once(':')
            .is_some_and(|(k, _)| k.trim() == key)
        {
            found = true;
            output.push_str(&format!("  {key}: {value}{nl}"));
        } else {
            if !found && line.trim_end() == "}" {
                output.push_str(&format!("  {key}: {value}{nl}"));
            }
            output.push_str(line);
        }
    }
    output
}

fn remove_row(block: &str, key: &str) -> String {
    block
        .split_inclusive('\n')
        .filter(|line| {
            !line
                .trim()
                .split_once(':')
                .is_some_and(|(k, _)| k.trim() == key)
        })
        .collect()
}

const SETTINGS: [&str; 2] = ["timeout", "keepAliveInterval"];

fn setting_values(request: &Request) -> [&Option<String>; 2] {
    [&request.timeout, &request.keep_alive]
}

fn edit_settings(raw: &str, old: &Request, request: &Request, nl: &str) -> Result<String> {
    let mut block = raw.to_owned();
    for ((key, old), new) in SETTINGS
        .iter()
        .zip(setting_values(old))
        .zip(setting_values(request))
    {
        if old == new {
            continue;
        }
        block = match new {
            Some(value) => {
                ensure!(
                    !value.contains(['\r', '\n']) && value.trim() != "'''",
                    "Expected a single-line setting"
                );
                replace_row(&block, key, value.trim(), nl)
            }
            None => remove_row(&block, key),
        };
    }
    Ok(block)
}

fn new_settings(request: &Request, nl: &str) -> Result<String> {
    let mut block = format!("settings {{{nl}}}{nl}");
    let empty = Request {
        timeout: None,
        keep_alive: None,
        ..request.clone()
    };
    block = edit_settings(&block, &empty, request, nl)?;
    Ok(block)
}

fn auth_row(field: &Field, nl: &str) -> Result<String> {
    let value = if field.name == "placement" && field.value == "query" {
        "queryparams"
    } else {
        &field.value
    };
    ensure!(
        !value.contains(['\r', '\n']) && value != "'''",
        "Expected a single-line auth value"
    );
    Ok(format!("  {}: {value}{nl}", field.name))
}

// Keep comments, unedited rows and extension fields verbatim. A mode switch
// removes the old credentials instead of leaving an inactive block on disk.
fn edit_auth(inner: &str, old: &Request, req: &Request, nl: &str) -> Result<String> {
    let switching = old.auth_type != req.auth_type;
    let mut result = String::new();
    let mut lines = inner.split_inclusive('\n');
    let mut index = 0;
    while let Some(line) = lines.next() {
        if comment(line.trim()) {
            result.push_str(line);
            continue;
        }
        let mut raw = line.to_owned();
        if line
            .split_once(':')
            .is_some_and(|(_, value)| value.trim() == "'''")
        {
            for part in lines.by_ref() {
                raw.push_str(part);
                if part.trim() == "'''" {
                    break;
                }
            }
        }
        let previous = old.auth.get(index).context("Unexpected Bruno auth field")?;
        let current = req.auth.get(index);
        if !switching && current == Some(previous) {
            result.push_str(&raw);
        } else {
            ensure!(
                auth_keys(&old.auth_type).contains(&previous.name.as_str()),
                "Cannot remove extra Bruno auth fields"
            );
            if !switching {
                result.push_str(&auth_row(current.context("Missing auth field")?, nl)?);
            }
        }
        index += 1;
    }
    if switching {
        return Ok(result);
    }
    for field in req.auth.iter().skip(index) {
        result.push_str(&auth_row(field, nl)?);
    }
    Ok(format!("auth:{} {{{nl}{result}}}{nl}", req.auth_type))
}

/// The docs block's text: empty lines after the brace skipped, then the
/// two-space indent removed, as Bruno reads `docs`.
fn docs(inner: &str) -> String {
    inner
        .trim_start_matches(['\r', '\n'])
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn script(code: &str, nl: &str) -> String {
    text_block("script:pre-request", code, nl)
}

/// A block of indented text, or nothing for empty text.
fn text_block(key: &str, code: &str, nl: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    let mut result = format!("{key} {{{nl}");
    for line in code.split('\n') {
        if !line.is_empty() {
            result.push_str("  ");
        }
        result.push_str(line);
        result.push_str(nl);
    }
    result.push('}');
    result.push_str(nl);
    result
}

fn headers(request: &Request) -> Result<String> {
    let mut out = String::new();
    if !request.headers.is_empty() {
        out.push_str("headers {\n");
        for h in &request.headers {
            ensure!(
                !h.name.contains([':', '\r', '\n', '"']) && !h.value.contains(['\n', '\r']),
                "Expected single-line headers"
            );
            let key = if h.name.contains(['{', '}', ' ']) {
                format!("\"{}\"", h.name)
            } else {
                h.name.clone()
            };
            let prefix = if h.enabled { "" } else { "~" };
            out.push_str(&format!("  {prefix}{key}: {}\n", h.value));
        }
        out.push_str("}\n");
    }
    Ok(out)
}

fn bodies(request: &Request) -> Result<String> {
    let mut out = String::new();
    for (i, msg) in request.messages.iter().enumerate() {
        ensure!(
            !msg.name.contains(['\r', '\n']) && !msg.kind.contains(['\r', '\n']),
            "Expected a single-line message name and type"
        );
        ensure!(
            !msg.data.contains("'''") && !msg.data.contains('\r'),
            "Bruno messages cannot contain triple quotes or carriage returns"
        );
        if i != 0 {
            out.push('\n');
        }
        out.push_str(&format!(
            "body:ws {{\n  name: {}\n  type: {}\n",
            msg.name, msg.kind
        ));
        if i == request.selected {
            out.push_str("  selected: true\n");
        }
        out.push_str("  content: '''\n    ");
        out.push_str(&msg.data.replace('\n', "\n    "));
        out.push_str("\n  '''\n}\n");
    }
    Ok(out)
}

pub(super) fn render(source: &str, old: &Request, request: &Request) -> Result<String> {
    ensure!(
        !request.name.contains(['\r', '\n']) && !request.url.contains(['\r', '\n']),
        "Expected a single-line name and URL"
    );
    let nl = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::new();
    if source.is_empty() {
        out = format!("meta {{\n  name: {}\n  type: ws\n  seq: 1\n}}\n\nws {{\n  url: {}\n  body: ws\n  auth: {}\n}}\n", request.name,request.url,request.auth_type);
    }
    let switching = old.auth_type != request.auth_type;
    let old_block = format!("auth:{}", old.auth_type);
    let mut write_auth = switching || old.auth != request.auth;
    let mut write_script = old.pre_script != request.pre_script;
    let mut write_docs = old.docs != request.docs;
    let mut write_headers = source.is_empty() || old.headers != request.headers;
    let mut write_settings = old.timeout != request.timeout || old.keep_alive != request.keep_alive;
    let replace_bodies =
        source.is_empty() || old.messages != request.messages || old.selected != request.selected;
    let mut wrote_bodies = false;
    let mut last = 0;
    for block in blocks(source)? {
        let gap = &source[last..block.range.start];
        if !(block.key == "body:ws" && wrote_bodies && gap.trim().is_empty()) {
            out.push_str(gap);
        }
        last = block.range.end;
        let raw = &source[block.range.clone()];
        match block.key {
            "meta" if old.name != request.name => {
                out.push_str(&replace_row(raw, "name", &request.name, nl))
            }
            "ws" if old.url != request.url || switching => {
                let mut ws = raw.to_owned();
                if old.url != request.url {
                    ws = replace_row(&ws, "url", &request.url, nl);
                }
                if switching {
                    ws = replace_row(&ws, "auth", &request.auth_type, nl);
                }
                out.push_str(&ws);
            }
            key if write_auth && key == old_block && !auth_keys(&old.auth_type).is_empty() => {
                out.push_str(&edit_auth(block.inner, old, request, nl)?);
                write_auth = switching;
            }
            "settings" if write_settings => {
                out.push_str(&edit_settings(raw, old, request, nl)?);
                write_settings = false;
            }
            "script:pre-request" if write_script => {
                out.push_str(&script(&request.pre_script, nl));
                write_script = false;
            }
            "docs" if write_docs => {
                out.push_str(&text_block("docs", &request.docs, nl));
                write_docs = false;
            }
            "headers" if write_headers => {
                rows(block.inner, true)?;
                out.push_str(&headers(request)?.replace('\n', nl));
                write_headers = false;
            }
            "body:ws" if replace_bodies => {
                ensure!(
                    rows(block.inner, true)?.iter().all(|r| matches!(
                        r.name.as_str(),
                        "name" | "type" | "selected" | "content"
                    )),
                    "Cannot replace a message with unknown fields"
                );
                if !wrote_bodies {
                    out.push_str(&bodies(request)?.replace('\n', nl));
                    wrote_bodies = true;
                }
            }
            _ => out.push_str(raw),
        }
    }
    out.push_str(&source[last..]);
    if write_auth && !auth_keys(&request.auth_type).is_empty() {
        out.push_str(nl);
        out.push_str(&edit_auth("", request, request, nl)?);
    }
    if write_headers && !request.headers.is_empty() {
        out.push_str(&format!("{nl}{}", headers(request)?.replace('\n', nl)));
    }
    if replace_bodies && !wrote_bodies {
        out.push_str(&format!("{nl}{}", bodies(request)?.replace('\n', nl)));
    }
    if write_script && !request.pre_script.is_empty() {
        out.push_str(nl);
        out.push_str(&script(&request.pre_script, nl));
    }
    if write_settings && (request.timeout.is_some() || request.keep_alive.is_some()) {
        out.push_str(nl);
        out.push_str(&new_settings(request, nl)?);
    }
    if write_docs && !request.docs.is_empty() {
        out.push_str(nl);
        out.push_str(&text_block("docs", &request.docs, nl));
    }
    Ok(out)
}
