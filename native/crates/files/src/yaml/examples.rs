//! The `examples` list of an OpenCollection HTTP request, as bruno-filestore's
//! `parseHttpRequest` and `stringifyHttpRequest` read and write it. An
//! example's request has the shape of the `http` node, so it is read and
//! written by the same code as the request itself.
use super::*;
use crate::example::{Example, ExampleBody, ExampleResponse};

const UNTITLED: &str = "Untitled Example";

/// An example's request: `http` fields read as an HTTP request.
fn read_request(node: &Value) -> Result<Request> {
    let mut http = match node {
        Value::Mapping(map) => Value::Mapping(map.clone()),
        _ => Value::Mapping(Mapping::new()),
    };
    if http["method"].is_null() {
        http["method"] = "GET".into();
    }
    let mut root = Mapping::new();
    let mut info = Mapping::new();
    info.insert("type".into(), "http".into());
    root.insert("info".into(), Value::Mapping(info));
    root.insert("http".into(), http);
    let full = request_value(&Value::Mapping(root))?;
    Ok(example_part(&full))
}

/// The fields of a request that an example keeps.
fn example_part(r: &Request) -> Request {
    Request {
        method: r.method.clone(),
        url: r.url.clone(),
        headers: r.headers.clone(),
        params: r.params.clone(),
        path_params: r.path_params.clone(),
        body_type: r.body_type.clone(),
        body: r.body.clone(),
        graphql: r.graphql.clone(),
        form: r.form.clone(),
        multipart: r.multipart.clone(),
        binary: r.binary.clone(),
        ..Request::default()
    }
}

fn read_example(node: &Value) -> Result<Example> {
    let name = match &node["name"] {
        Value::Null => UNTITLED.to_owned(),
        v => scalar(v, UNTITLED)?,
    };
    let description = match &node["description"] {
        Value::String(text) if !text.trim().is_empty() => text.clone(),
        Value::Mapping(_) => node["description"]["content"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_default()
            .to_owned(),
        _ => String::new(),
    };
    let request = if node["request"].is_null() {
        Request::default()
    } else {
        read_request(&node["request"])?
    };
    let response = match &node["response"] {
        Value::Null => None,
        res => {
            let status = match &res["status"] {
                Value::Null => None,
                v => Some(scalar(v, "")?),
            };
            let status_text = match &res["statusText"] {
                Value::Null => None,
                v => Some(scalar(v, "")?).filter(|t| !t.is_empty()),
            };
            let headers = list(&res["headers"])?
                .iter()
                .map(read_field)
                .collect::<Result<Vec<_>>>()?;
            let body = match &res["body"] {
                Value::Null => None,
                b => Some(ExampleBody {
                    kind: Some(scalar(&b["type"], "")?)
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| "text".into()),
                    content: Some(scalar(&b["data"], "")?),
                }),
            };
            Some(ExampleResponse {
                status,
                status_text,
                headers,
                body,
            })
        }
    };
    Ok(Example {
        name,
        description,
        request,
        response,
        error: None,
        source: None,
    })
}

pub(crate) fn examples(text: &str) -> Result<Vec<Example>> {
    let root = load(text)?;
    let Some(list) = root.get("examples").and_then(Value::as_sequence) else {
        return Ok(vec![]);
    };
    Ok(list
        .iter()
        .map(|node| {
            read_example(node).unwrap_or_else(|e| Example {
                error: Some(e.to_string()),
                source: Some(serde_yaml_ng::to_string(node).unwrap_or_default()),
                ..Example::default()
            })
        })
        .collect())
}

/// What `stringifyHttpRequest` writes for an example, read back.
pub(crate) fn normalized_example(example: &Example) -> Example {
    if example.error.is_some() {
        return example.clone();
    }
    let mut request = example_part(&example.request);
    if request.method.is_empty() {
        request.method = "GET".into();
    }
    request.method = request.method.to_ascii_uppercase();
    // A .yml file holds the active body only.
    let mode = request.body_type.clone();
    if !matches!(mode.as_str(), "json" | "xml" | "text" | "sparql") {
        request.body.clear();
    }
    if mode != "graphql" {
        request.graphql = Graphql::default();
    }
    if mode != "formUrlEncoded" {
        request.form.clear();
    }
    if mode != "multipartForm" {
        request.multipart.clear();
    }
    if mode != "file" {
        request.binary.clear();
    }
    let response = example.response.as_ref().map(|res| ExampleResponse {
        status: res
            .status
            .as_deref()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|n| *n > 0)
            .map(|n| n.to_string()),
        status_text: res.status_text.clone().filter(|t| !t.is_empty()),
        headers: res
            .headers
            .iter()
            .map(|h| Field {
                name: h.name.clone(),
                value: h.value.clone(),
                ..Field::default()
            })
            .collect(),
        body: res
            .body
            .as_ref()
            .filter(|b| !b.kind.is_empty() && b.content.is_some())
            .cloned(),
    });
    Example {
        name: if example.name.is_empty() {
            UNTITLED.into()
        } else {
            example.name.clone()
        },
        description: if example.description.trim().is_empty() {
            String::new()
        } else {
            example.description.clone()
        },
        request,
        response,
        error: None,
        source: None,
    }
}

/// An example's `request` node: the request's `http` node, written by the
/// request writer from a blank request, in filestore's key order.
fn request_node(r: &Request) -> Result<Value> {
    let mut root = load("info:\n  type: http\nhttp:\n  method: GET\n  url: ''\n")?;
    let blank = request_value(&root)?;
    let mut wanted = blank.clone();
    wanted.method = if r.method.is_empty() {
        "GET".into()
    } else {
        r.method.to_ascii_uppercase()
    };
    wanted.url.clone_from(&r.url);
    wanted.headers.clone_from(&r.headers);
    wanted.params.clone_from(&r.params);
    wanted.path_params.clone_from(&r.path_params);
    wanted.body_type.clone_from(&r.body_type);
    wanted.body = r
        .raw_body(&r.body_type)
        .map(str::to_owned)
        .unwrap_or_default();
    wanted.graphql = r.graphql.clone();
    wanted.form.clone_from(&r.form);
    wanted.multipart.clone_from(&r.multipart);
    wanted.binary.clone_from(&r.binary);
    update(&mut root, &blank, &wanted)?;
    let http = &root["http"];
    let mut node = Mapping::new();
    node.insert("url".into(), http["url"].clone());
    node.insert("method".into(), http["method"].clone());
    for key in ["headers", "params", "body"] {
        if !http[key].is_null() {
            node.insert(key.into(), http[key].clone());
        }
    }
    Ok(Value::Mapping(node))
}

fn example_node(example: &Example) -> Result<Value> {
    let mut node = Mapping::new();
    node.insert(
        "name".into(),
        if example.name.is_empty() {
            UNTITLED
        } else {
            example.name.as_str()
        }
        .into(),
    );
    if !example.description.trim().is_empty() {
        node.insert("description".into(), example.description.clone().into());
    }
    node.insert("request".into(), request_node(&example.request)?);
    if let Some(res) = &example.response {
        let mut out = Mapping::new();
        if let Some(code) = res
            .status
            .as_deref()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|n| *n > 0)
        {
            out.insert("status".into(), code.into());
        }
        if let Some(text) = res.status_text.as_deref().filter(|t| !t.is_empty()) {
            out.insert("statusText".into(), text.into());
        }
        if !res.headers.is_empty() {
            let rows = res
                .headers
                .iter()
                .map(|h| {
                    let mut row = Mapping::new();
                    row.insert("name".into(), h.name.clone().into());
                    row.insert("value".into(), h.value.clone().into());
                    Value::Mapping(row)
                })
                .collect();
            out.insert("headers".into(), Value::Sequence(rows));
        }
        if let Some(body) = &res.body {
            if let (false, Some(content)) = (body.kind.is_empty(), &body.content) {
                let mut b = Mapping::new();
                b.insert("type".into(), body.kind.clone().into());
                b.insert("data".into(), content.clone().into());
                out.insert("body".into(), Value::Mapping(b));
            }
        }
        node.insert("response".into(), Value::Mapping(out));
    }
    Ok(Value::Mapping(node))
}

pub(crate) fn edit_examples(text: &str, examples: &[Example]) -> Result<String> {
    let root = load(text)?;
    let current = root
        .get("examples")
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    let old = self::examples(text)?;
    let mut nodes = Vec::with_capacity(examples.len());
    // Which stored node each example keeps, matched in file order so that
    // equal examples keep their own nodes.
    let mut kept_from = Vec::with_capacity(examples.len());
    let mut used = vec![false; old.len()];
    let mut next = 0;
    for example in examples {
        // An example kept unchanged keeps its node, unknown keys included.
        let found = (next..old.len())
            .chain(0..next.min(old.len()))
            .find(|&i| !used[i] && old[i] == *example && i < current.len());
        if let Some(i) = found {
            used[i] = true;
            next = i + 1;
        }
        kept_from.push(found);
        let kept = found.map(|i| current[i].clone());
        nodes.push(match kept {
            Some(node) => node,
            None if example.error.is_some() => {
                return Err(Unsupported(
                    "an example that cannot be read cannot be changed",
                ))
            }
            None => example_node(example)?,
        });
    }
    let set = |root: &mut Value| -> Result<()> {
        let map = root
            .as_mapping_mut()
            .ok_or(Invalid("expected a YAML mapping"))?;
        if nodes.is_empty() {
            map.remove("examples");
        } else {
            map.insert("examples".into(), Value::Sequence(nodes.clone()));
        }
        Ok(())
    };
    match patch_value(text, set) {
        Ok(out) => Ok(out),
        // Rewrite the whole list when the patcher cannot follow the change.
        Err(_) if !current.is_empty() => {
            let without = patch_value(text, |root| {
                if let Some(map) = root.as_mapping_mut() {
                    map.remove("examples");
                }
                Ok(())
            });
            match without.and_then(|without| patch_value(&without, set)) {
                Ok(out) => Ok(out),
                Err(e) => splice(text, &current, &kept_from, &nodes).ok_or(e),
            }
        }
        Err(e) => splice(text, &current, &kept_from, &nodes).ok_or(e),
    }
}

/// The bytes of the file's top-level `examples:` entry: its key line and
/// every line up to the next top-level key (or the end of the file).
pub(super) fn region(text: &str) -> Option<Range<usize>> {
    let mut at = 0;
    let mut start = None;
    for line in text.split_inclusive('\n') {
        let here = at;
        at += line.len();
        match start {
            None => {
                if line
                    .strip_prefix("examples")
                    .is_some_and(|r| r.trim_start_matches([' ', '\t']).starts_with(':'))
                {
                    start = Some(here);
                }
            }
            Some(begin) => {
                let top = line
                    .chars()
                    .next()
                    .is_some_and(|c| !matches!(c, ' ' | '\t' | '\r' | '\n' | '#' | '-'))
                    || line.starts_with("---");
                if top {
                    return Some(begin..here);
                }
            }
        }
    }
    start.map(|begin| begin..text.len())
}

/// Rewrite the `examples` entry as text, for files the source patcher
/// cannot parse (tree-sitter-yaml stops past about 32.7k lines, as a long
/// response body makes them): kept examples keep their exact lines, the
/// others are patched in their own lines where the stored example at the
/// same place is not kept, else written as the patcher appends a new
/// node. None when the entry is not a plain block list.
fn splice(
    text: &str,
    current: &[Value],
    kept_from: &[Option<usize>],
    nodes: &[Value],
) -> Option<String> {
    let nl = newline(text);
    let (range, items, column) = match region(text) {
        Some(range) => {
            let (items, column) = items(&text[range.clone()])?;
            (range, items, column)
        }
        None => (text.len()..text.len(), vec![], 0),
    };
    if items.len() != current.len() {
        return None;
    }
    let mut body = String::new();
    let push = |body: &mut String, item: &str| {
        body.push_str(item);
        if !item.ends_with('\n') {
            body.push_str(nl);
        }
    };
    for (k, (node, kept)) in nodes.iter().zip(kept_from).enumerate() {
        // The stored example in this place, when no kept one is it.
        let replaced = (kept.is_none() && k < items.len() && !kept_from.contains(&Some(k)))
            .then(|| patch_item(items[k], &current[k], node))
            .flatten();
        match (kept, replaced) {
            (Some(i), _) => push(&mut body, items.get(*i)?),
            (None, Some(item)) => push(&mut body, &item),
            (None, None) => {
                let block = serde_yaml_ng::to_string(&Value::Sequence(vec![node.clone()])).ok()?;
                let pad = " ".repeat(column);
                for line in block.lines() {
                    body.push_str(&pad);
                    body.push_str(line);
                    body.push_str(nl);
                }
            }
        }
    }
    let mut out = String::with_capacity(text.len() + body.len());
    out.push_str(&text[..range.start]);
    if !nodes.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str("examples:");
        out.push_str(nl);
        out.push_str(&body);
    }
    out.push_str(&text[range.end..]);
    Some(out)
}

/// One list item's lines with its example changed, by the source patcher
/// on those lines alone.
fn patch_item(item: &str, old: &Value, new: &Value) -> Option<String> {
    let original = load(item).ok()?;
    if original != Value::Sequence(vec![old.clone()]) {
        return None;
    }
    let desired = Value::Sequence(vec![new.clone()]);
    let out = super::patch::render(item, &original, &desired, None, None).ok()?;
    (load(&out).ok()? == desired).then_some(out)
}

/// The items of an `examples:` entry's block list, each with its lines,
/// and the column of their dashes. Lines before the first item (comments)
/// are dropped with the key line.
fn items(entry: &str) -> Option<(Vec<&str>, usize)> {
    let mut lines = entry.split_inclusive('\n');
    let key = lines.next()?;
    // `examples:` with nothing after the colon but a comment.
    let after = key.split_once(':')?.1.trim();
    if !(after.is_empty() || after.starts_with('#')) {
        return None;
    }
    let mut at = key.len();
    let mut column = None;
    let mut starts = vec![];
    for line in lines {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        let dash = rest.starts_with("- ") || rest.trim_end() == "-";
        if !rest.trim().is_empty() && !rest.starts_with('#') {
            match column {
                None if dash => column = Some(indent),
                None => return None,
                Some(c) if dash && indent == c => {}
                Some(c) if indent <= c => return None,
                Some(_) => {}
            }
            if dash && Some(indent) == column {
                starts.push(at);
            }
        }
        at += line.len();
    }
    let column = column.unwrap_or(0);
    let mut items = vec![];
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(entry.len());
        items.push(&entry[start..end]);
    }
    Some((items, column))
}
