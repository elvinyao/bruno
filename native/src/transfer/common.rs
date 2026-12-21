//! Steps every importer shares (`common/index.js` of bruno-converters).
use super::js::{at, truthy};
use serde_json::Value;

fn is_request(item: &Value) -> bool {
    item.get("request").is_some()
        && matches!(
            at(item, "type").as_str(),
            Some("http-request" | "graphql-request")
        )
        && item.get("items").is_none_or(|i| !truthy(i))
}

/// `hydrateSeqInCollection`: requests without a seq are numbered in order.
pub fn hydrate_seq(collection: &mut Value) {
    fn walk(items: &mut Value) {
        let mut index = 1;
        if let Some(items) = items.as_array_mut() {
            for item in items {
                if is_request(item) && !truthy(at(item, "seq")) {
                    item["seq"] = index.into();
                    index += 1;
                }
                if item
                    .get("items")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
                {
                    walk(&mut item["items"]);
                }
            }
        }
    }
    if let Some(items) = collection.get_mut("items") {
        walk(items);
    }
}

/// `transformExampleStatusInCollection`: string statuses become numbers.
pub fn example_status(collection: &mut Value) {
    fn walk(items: &mut Value) {
        let Some(items) = items.as_array_mut() else {
            return;
        };
        for item in items {
            if let Some(examples) = item.get_mut("examples").and_then(Value::as_array_mut) {
                for ex in examples {
                    if let Some(Value::String(s)) = ex.pointer("/response/status").cloned().as_ref()
                    {
                        let status = if s.is_empty() {
                            Value::Null
                        } else {
                            js_number(s)
                        };
                        ex["response"]["status"] = status;
                    }
                }
            }
            if item
                .get("items")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                walk(&mut item["items"]);
            }
        }
    }
    if let Some(items) = collection.get_mut("items") {
        walk(items);
    }
}

/// JavaScript `Number(text)` as JSON (NaN reads as null, as JSON writes it).
pub fn js_number(text: &str) -> Value {
    let t = text.trim();
    if t.is_empty() {
        return 0.into();
    }
    let parsed = if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok().map(|n| n as f64)
    } else if t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'))
    {
        t.parse::<f64>().ok()
    } else {
        None
    };
    match parsed {
        Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => (f as i64).into(),
        Some(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        None => Value::Null,
    }
}

/// `transformItemsInCollection`: `http`/`graphql` item types get their
/// `-request` suffix and `query` rows become `params`.
pub fn transform_items(collection: &mut Value) {
    fn walk(items: &mut Value) {
        let Some(items) = items.as_array_mut() else {
            return;
        };
        for item in items {
            let kind = at(item, "type").as_str().unwrap_or("").to_owned();
            if matches!(kind.as_str(), "http" | "graphql") {
                item["type"] = format!("{kind}-request").into();
                if let Some(request) = item.get_mut("request").and_then(Value::as_object_mut) {
                    if let Some(query) = request.shift_remove("query") {
                        if truthy(&query) {
                            let params: Vec<Value> = query
                                .as_array()
                                .cloned()
                                .unwrap_or_default()
                                .into_iter()
                                .map(|mut q| {
                                    if let Some(m) = q.as_object_mut() {
                                        m.insert("type".into(), "query".into());
                                        if !m.get("uid").is_some_and(truthy) {
                                            m.insert("uid".into(), super::uid().into());
                                        }
                                    }
                                    q
                                })
                                .collect();
                            request.insert("params".into(), Value::Array(params));
                        }
                    }
                    if let Some(forms) = request
                        .get_mut("body")
                        .and_then(|b| b.get_mut("multipartForm"))
                        .and_then(Value::as_array_mut)
                    {
                        for form in forms {
                            if !truthy(at(form, "type")) {
                                form["type"] = "text".into();
                            }
                        }
                    }
                }
            }
            if item
                .get("items")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                walk(&mut item["items"]);
            }
        }
    }
    if let Some(items) = collection.get_mut("items") {
        walk(items);
    }
}

/// `sanitizeTag`: BRU tags keep letters, digits, `-` and `_`; YAML keeps
/// the trimmed text.
pub fn sanitize_tag(tag: &Value, yml: bool) -> Option<String> {
    let text = match tag {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Object(m) => match m.get("name") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => super::js::string_of(other),
        },
        _ => return None,
    };
    let trimmed = text.trim();
    if yml {
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    let mut out = String::new();
    let mut last_underscore = false;
    for c in trimmed.chars() {
        let mapped = if c.is_alphanumeric() || c == '-' {
            c
        } else {
            '_'
        };
        if mapped == '_' {
            if last_underscore {
                continue;
            }
            last_underscore = true;
        } else {
            last_underscore = false;
        }
        out.push(mapped);
    }
    let out = out.trim_start_matches(|c: char| !c.is_alphanumeric());
    let out = out.trim_end_matches(|c: char| !c.is_alphanumeric());
    (!out.is_empty()).then(|| out.to_owned())
}

/// `sanitizeTags`: unique, non-empty.
pub fn sanitize_tags(tags: &Value, yml: bool) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for tag in tags.as_array().map(Vec::as_slice).unwrap_or_default() {
        if let Some(t) = sanitize_tag(tag, yml) {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

/// Bruno's `sanitizeName` for file and folder names.
pub fn sanitize_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || (c as u32) < 0x20
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_start_matches(|c: char| c.is_whitespace() || c == '-');
    trimmed
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned()
}
