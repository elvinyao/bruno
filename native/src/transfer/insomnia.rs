//! Insomnia v4 exports and v5 collections → Bruno collection JSON, ported
//! from `insomnia-to-bruno.js` and `env-utils.js`.
use super::js::{self, at, path, truthy};
use super::{common, uid};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};

/// The importer's `isInsomniaCollection`.
pub fn is_insomnia(data: &Value) -> bool {
    if let Some(kind) = at(data, "type").as_str() {
        if kind.starts_with("collection.insomnia.rest/5") {
            return at(data, "collection").is_array();
        }
    }
    if at(data, "_type").as_str() == Some("export") {
        return at(data, "resources").is_array() && at(data, "__export_format").is_number();
    }
    false
}

/// `normalizeVariables`: `{{ _.name }}` becomes `{{name}}`.
fn normalize(value: &Value) -> String {
    let mut text = match value {
        Value::Null => String::new(),
        other => js::string_of(other),
    };
    let mut found = vec![];
    let mut i = 0;
    while let Some(start) = text[i..].find("{{") {
        let start = i + start;
        let Some(end) = text[start + 2..].find("}}") else {
            break;
        };
        let end = start + 2 + end + 2;
        found.push(text[start..end].to_owned());
        i = end;
    }
    for variable in found {
        let replaced = variable.replacen("_.", "", 1).replace(' ', "");
        text = text.replacen(&variable, &replaced, 1);
    }
    text
}

fn graphql(text: &Value) -> Value {
    let parsed = text
        .as_str()
        .and_then(|t| serde_json::from_str::<Value>(t).ok());
    match parsed {
        Some(g) if !g.is_null() => {
            let variables = match at(&g, "variables") {
                Value::Null if g.get("variables").is_none() => Value::Null,
                v => js::stringify(v, 2).into(),
            };
            let mut out = Map::new();
            out.insert("query".into(), normalize(at(&g, "query")).into());
            if !variables.is_null() {
                out.insert("variables".into(), variables);
            }
            Value::Object(out)
        }
        _ => json!({"query": "", "variables": ""}),
    }
}

fn duplicate_suffix(items: &[&Value], index: usize) -> Value {
    suffixed(at(items[index], "name"), &items[..index])
}

/// `addSuffixToDuplicateName`: `name_N` after N earlier items of that name.
fn suffixed(name: &Value, before: &[&Value]) -> Value {
    let count = before
        .iter()
        .filter(|other| at(other, "name") == name)
        .count();
    if count == 0 {
        name.clone()
    } else {
        format!("{}_{count}", js::string_of(name)).into()
    }
}

fn description(v: &Value) -> Option<Value> {
    // `description: header.description` keeps undefined out of JSON.
    v.get("description").cloned()
}

fn row(p: &Value, extra: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    map.insert("uid".into(), uid().into());
    if let Some(name) = p.get("name") {
        map.insert("name".into(), name.clone());
    }
    map.insert("value".into(), normalize(at(p, "value")).into());
    if let Some(d) = description(p) {
        map.insert("description".into(), d);
    }
    for (k, v) in extra {
        map.insert(k.into(), v);
    }
    Value::Object(map)
}

fn request_item(request: &Value, index: usize, all: &[&Value]) -> Value {
    let name = suffixed(at(request, "name"), &all[..index.min(all.len())]);
    let mut req = Map::new();
    req.insert("url".into(), normalize(at(request, "url")).into());
    if let Some(m) = request.get("method") {
        req.insert("method".into(), m.clone());
    }
    req.insert(
        "auth".into(),
        json!({"mode": "none", "basic": null, "bearer": null, "digest": null}),
    );
    req.insert("headers".into(), json!([]));
    req.insert("params".into(), json!([]));
    req.insert(
        "body".into(),
        json!({"mode": "none", "json": null, "text": null, "xml": null, "formUrlEncoded": [], "multipartForm": []}),
    );
    let mut item =
        json!({"uid": uid(), "name": name, "type": "http-request", "request": Value::Object(req)});
    for h in js::items(at(request, "headers")) {
        let r = row(h, vec![("enabled", (!truthy(at(h, "disabled"))).into())]);
        item["request"]["headers"]
            .as_array_mut()
            .expect("array")
            .push(r);
    }
    for p in js::items(at(request, "parameters")) {
        let r = row(
            p,
            vec![
                ("type", "query".into()),
                ("enabled", (!truthy(at(p, "disabled"))).into()),
            ],
        );
        item["request"]["params"]
            .as_array_mut()
            .expect("array")
            .push(r);
    }
    for p in js::items(at(request, "pathParameters")) {
        let mut r = row(p, vec![("type", "path".into()), ("enabled", true.into())]);
        r["description"] = "".into();
        item["request"]["params"]
            .as_array_mut()
            .expect("array")
            .push(r);
    }
    let auth = path(request, "authentication.type");
    let auth = auth.as_str().unwrap_or("");
    let auth_value = |k: &str| {
        let v = path(request, &format!("authentication.{k}"));
        normalize(if v.is_null() { &Value::Null } else { v })
    };
    if auth == "basic" {
        item["request"]["auth"]["mode"] = "basic".into();
        item["request"]["auth"]["basic"] =
            json!({"username": auth_value("username"), "password": auth_value("password")});
    } else if auth == "bearer" {
        item["request"]["auth"]["mode"] = "bearer".into();
        item["request"]["auth"]["bearer"] = json!({"token": auth_value("token")});
    }
    let body = at(request, "body");
    let raw_mime = at(body, "mimeType");
    let mime = raw_mime
        .as_str()
        .map(|m| m.split(';').next().unwrap_or(""))
        .unwrap_or("");
    let text = || normalize(at(body, "text"));
    let b = &mut item["request"]["body"];
    if mime == "application/json" {
        b["mode"] = "json".into();
        b["json"] = text().into();
    } else if mime == "application/x-www-form-urlencoded" {
        b["mode"] = "formUrlEncoded".into();
        for p in js::items(at(body, "params")) {
            let r = row(p, vec![("enabled", (!truthy(at(p, "disabled"))).into())]);
            b["formUrlEncoded"].as_array_mut().expect("array").push(r);
        }
    } else if mime == "multipart/form-data" {
        b["mode"] = "multipartForm".into();
        for p in js::items(at(body, "params")) {
            let mut r = row(p, vec![("enabled", (!truthy(at(p, "disabled"))).into())]);
            r["type"] = "text".into();
            b["multipartForm"].as_array_mut().expect("array").push(r);
        }
    } else if mime == "text/plain" || (raw_mime.as_str() == Some("") && truthy(at(body, "text"))) {
        b["mode"] = "text".into();
        b["text"] = text().into();
    } else if mime == "text/xml" || mime == "application/xml" {
        b["mode"] = "xml".into();
        b["xml"] = text().into();
    } else if mime == "application/graphql" {
        item["type"] = "graphql-request".into();
        item["request"]["body"]["mode"] = "graphql".into();
        item["request"]["body"]["graphql"] = graphql(at(body, "text"));
    }
    let encode = path(request, "settings.encodeUrl") != &Value::Bool(false)
        && at(request, "settingEncodeUrl") != &Value::Bool(false);
    item["settings"] = json!({"encodeUrl": encode, "forwardAuthorizationHeader": false});
    item
}

/// `flattenObject` from bruno-converters' utils.
pub fn flatten(value: &Value) -> Vec<(String, Value)> {
    fn step(v: &Value, path: String, out: &mut Vec<(String, Value)>) {
        match v {
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    let p = if path.is_empty() {
                        format!("[{i}]")
                    } else {
                        format!("{path}[{i}]")
                    };
                    step(x, p, out);
                }
            }
            Value::Object(m) => {
                for (k, x) in m {
                    let p = if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    };
                    step(x, p, out);
                }
            }
            other => {
                if let Some(slot) = out.iter_mut().find(|(k, _)| *k == path) {
                    slot.1 = other.clone();
                } else {
                    out.push((path, other.clone()));
                }
            }
        }
    }
    let mut out = vec![];
    step(value, String::new(), &mut out);
    out
}

fn env(name: &Value, flat: &[(String, Value)], index: usize) -> Value {
    let variables: Vec<Value> = flat
        .iter()
        .map(|(k, v)| {
            json!({"uid": uid(), "name": k, "value": js::string_of(v), "type": "text", "enabled": true, "secret": false})
        })
        .collect();
    let name = match name {
        Value::Null => String::new(),
        other => js::string_of(other).trim().to_owned(),
    };
    let name = if name.is_empty() {
        format!("Environment {}", index + 1)
    } else {
        name
    };
    json!({"uid": uid(), "name": name, "variables": variables})
}

fn merged(base: &[(String, Value)], sub: &[(String, Value)]) -> Vec<(String, Value)> {
    let mut out = base.to_vec();
    for (k, v) in sub {
        match out.iter_mut().find(|(key, _)| key == k) {
            Some(slot) => slot.1 = v.clone(),
            None => out.push((k.clone(), v.clone())),
        }
    }
    out
}

fn data(env: &Value) -> Value {
    match at(env, "data") {
        v if truthy(v) => v.clone(),
        _ => json!({}),
    }
}

/// `buildV5Environments`.
pub fn v5_environments(base: &Value) -> Vec<Value> {
    if !base.is_object() {
        return vec![];
    }
    let base_flat = flatten(&data(base));
    let mut out = vec![env(at(base, "name"), &base_flat, 0)];
    for (i, sub) in js::items(at(base, "subEnvironments"))
        .into_iter()
        .enumerate()
    {
        if !at(base, "subEnvironments").is_array() {
            break;
        }
        let flat = merged(&base_flat, &flatten(&data(sub)));
        out.push(env(at(sub, "name"), &flat, i + 1));
    }
    out
}

/// `buildV4Environments`.
pub fn v4_environments(resources: &[Value], workspace: &Value) -> Vec<Value> {
    let envs: Vec<&Value> = resources
        .iter()
        .filter(|r| at(r, "_type").as_str() == Some("environment"))
        .collect();
    let is_base = |e: &&Value| at(e, "parentId") == workspace;
    let base = envs.iter().find(|e| is_base(e)).copied();
    let mut out = vec![];
    let base_flat = base.map(|b| flatten(&data(b))).unwrap_or_default();
    if let Some(b) = base {
        out.push(env(at(b, "name"), &base_flat, 0));
    }
    for (i, sub) in envs.iter().filter(|e| !is_base(e)).enumerate() {
        let flat = merged(&base_flat, &flatten(&data(sub)));
        out.push(env(at(sub, "name"), &flat, i + 1));
    }
    out
}

fn v5_items(items: &Value) -> Result<Vec<Value>> {
    let list = items
        .as_array()
        .ok_or_else(|| anyhow!("Invalid items format: expected array"))?;
    let all: Vec<&Value> = list.iter().collect();
    let mut out = vec![];
    for (index, item) in list.iter().enumerate() {
        if !truthy(item) {
            continue;
        }
        if truthy(at(item, "method")) && truthy(at(item, "url")) {
            let or = |k: &str, d: Value| match at(item, k) {
                v if truthy(v) => v.clone(),
                _ => d,
            };
            let request = json!({
                "name": or("name", "Untitled Request".into()),
                "url": or("url", "".into()),
                "method": or("method", "".into()),
                "headers": or("headers", json!([])),
                "parameters": or("parameters", json!([])),
                "pathParameters": or("pathParameters", json!([])),
                "authentication": or("authentication", json!({})),
                "body": or("body", json!({})),
                "settings": or("settings", json!({}))
            });
            out.push(request_item(&request, index, &all));
        } else if let Some(children) = at(item, "children").as_array() {
            let name = match at(item, "name") {
                v if truthy(v) => v.clone(),
                _ => "Untitled Folder".into(),
            };
            out.push(json!({
                "uid": uid(), "name": name, "type": "folder",
                "items": v5_items(&Value::Array(children.clone()))?
            }));
        }
    }
    Ok(out)
}

/// The folders and requests under `parent`. `open` holds the ids of the
/// folders being built above, so a group that names itself or an ancestor
/// as its parent ends there instead of recursing forever.
fn v4_folders<'v>(
    resources: &[&'v Value],
    parent: &'v Value,
    open: &mut Vec<&'v Value>,
) -> Vec<Value> {
    if open.contains(&parent) {
        return vec![];
    }
    open.push(parent);
    let groups: Vec<&Value> = resources
        .iter()
        .copied()
        .filter(|r| at(r, "_type").as_str() == Some("request_group") && at(r, "parentId") == parent)
        .collect();
    let requests: Vec<&Value> = resources
        .iter()
        .copied()
        .filter(|r| at(r, "_type").as_str() == Some("request") && at(r, "parentId") == parent)
        .collect();
    let mut out: Vec<Value> = groups
        .iter()
        .enumerate()
        .map(|(index, folder)| {
            let name = duplicate_suffix(&groups, index);
            let id = at(folder, "_id");
            let children: Vec<&Value> = resources
                .iter()
                .copied()
                .filter(|r| at(r, "_type").as_str() == Some("request") && at(r, "parentId") == id)
                .collect();
            let mut items = v4_folders(resources, id, open);
            items.extend(
                children
                    .iter()
                    .enumerate()
                    .map(|(i, r)| request_item(r, i, &children)),
            );
            json!({"uid": uid(), "name": name, "type": "folder", "items": items})
        })
        .collect();
    out.extend(
        requests
            .iter()
            .enumerate()
            .map(|(i, r)| request_item(r, i, &requests)),
    );
    open.pop();
    out
}

/// `insomniaToBruno`.
pub fn to_bruno(data: &Value) -> Result<Value> {
    let fail = |e: anyhow::Error| anyhow!("Import collection failed: {e}");
    let mut collection = if at(data, "type")
        .as_str()
        .is_some_and(|t| t.starts_with("collection.insomnia.rest/5"))
    {
        let name = match at(data, "name") {
            v if truthy(v) => v.clone(),
            _ => "Untitled Collection".into(),
        };
        let mut c =
            json!({"name": name, "uid": uid(), "version": "1", "items": [], "environments": []});
        let mut inner = || -> Result<()> {
            if at(data, "collection").is_array() {
                c["items"] = Value::Array(v5_items(at(data, "collection"))?);
            }
            if truthy(at(data, "environments")) {
                c["environments"] = Value::Array(v5_environments(at(data, "environments")));
            }
            Ok(())
        };
        inner().map_err(|e| {
            fail(anyhow!(
                "An error occurred while parsing the Insomnia v5 collection: {e}"
            ))
        })?;
        c
    } else {
        let resources: Vec<Value> = match at(data, "resources") {
            Value::Array(a) => a.clone(),
            Value::Null => vec![],
            _ => bail!("Import collection failed: An error occurred while parsing the Insomnia collection: insomniaResources.find is not a function"),
        };
        let Some(workspace) = resources
            .iter()
            .find(|r| at(r, "_type").as_str() == Some("workspace"))
        else {
            bail!("Import collection failed: An error occurred while parsing the Insomnia collection: Collection not found inside Insomnia export");
        };
        let id = at(workspace, "_id");
        let tree: Vec<&Value> = resources
            .iter()
            .filter(|r| matches!(at(r, "_type").as_str(), Some("request" | "request_group")))
            .collect();
        let mut c =
            json!({"name": "", "uid": uid(), "version": "1", "items": [], "environments": []});
        match workspace.get("name") {
            Some(n) => c["name"] = n.clone(),
            None => {
                c.as_object_mut().expect("object").shift_remove("name");
            }
        }
        c["items"] = Value::Array(v4_folders(&tree, id, &mut vec![]));
        c["environments"] = Value::Array(v4_environments(&resources, id));
        c
    };
    common::transform_items(&mut collection);
    common::hydrate_seq(&mut collection);
    Ok(collection)
}
