//! Read an open collection from disk into Bruno's collection JSON (for
//! Export to Postman and documentation) and into a single OpenCollection
//! YAML document (Share as "Single File (YAML)").
use super::js::at;
use crate::workspace::{item_order, Tree};
use anyhow::{Context, Result};
use bruno_files::{Document, EnvironmentDocument, Field, FolderSettings, Request, Scope};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn rows(fields: &[Field], extra: impl Fn(&Field) -> Vec<(&'static str, Value)>) -> Value {
    Value::Array(
        fields
            .iter()
            .map(|f| {
                let mut m = Map::new();
                m.insert("name".into(), f.name.clone().into());
                m.insert("value".into(), f.value.clone().into());
                m.insert("enabled".into(), f.enabled.into());
                if !f.description.is_empty() {
                    m.insert("description".into(), f.description.clone().into());
                }
                for (k, v) in extra(f) {
                    m.insert(k.into(), v);
                }
                Value::Object(m)
            })
            .collect(),
    )
}

fn plain(fields: &[Field]) -> Value {
    rows(fields, |_| vec![])
}

fn field<'a>(fields: &'a [Field], name: &str) -> &'a str {
    fields
        .iter()
        .find(|f| f.name == name)
        .map_or("", |f| f.value.as_str())
}

/// Fields of the active auth mode → Bruno's auth object.
pub fn auth_json(mode: &str, fields: &[Field]) -> Value {
    let mode = if mode.is_empty() { "none" } else { mode };
    let mut auth = json!({"mode": mode});
    let f = |n: &str| Value::from(field(fields, n));
    match mode {
        "basic" | "digest" | "wsse" => {
            auth[mode] = json!({"username": f("username"), "password": f("password")})
        }
        "bearer" => auth["bearer"] = json!({"token": f("token")}),
        "apikey" => {
            let placement = if field(fields, "placement") == "query" {
                "queryparams"
            } else {
                "header"
            };
            auth["apikey"] = json!({"key": f("key"), "value": f("value"), "placement": placement});
        }
        "ntlm" => {
            auth["ntlm"] =
                json!({"username": f("username"), "password": f("password"), "domain": f("domain")})
        }
        "awsv4" => {
            auth["awsv4"] = Value::Object(
                bruno_files::AWSV4_FIELDS
                    .iter()
                    .map(|k| ((*k).to_owned(), f(k)))
                    .collect(),
            );
        }
        "akamai-edgegrid" => {
            let mut m: Map<String, Value> = bruno_files::EDGEGRID_FIELDS
                .iter()
                .map(|k| ((*k).to_owned(), f(k)))
                .collect();
            let max = field(fields, "maxBodySize");
            m.insert(
                "maxBodySize".into(),
                max.parse::<u64>().map_or(Value::Null, Value::from),
            );
            auth["akamaiEdgegrid"] = Value::Object(m);
        }
        "oauth1" => {
            let mut m: Map<String, Value> = Map::new();
            for k in bruno_files::OAUTH1_FIELDS {
                let v = field(fields, k);
                match *k {
                    "includeBodyHash" => {
                        m.insert((*k).into(), (v == "true").into());
                    }
                    "privateKey" => {
                        match v.strip_prefix("@file(").and_then(|p| p.strip_suffix(')')) {
                            Some(p) => {
                                m.insert("privateKey".into(), p.into());
                                m.insert("privateKeyType".into(), "file".into());
                            }
                            None => {
                                m.insert("privateKey".into(), v.into());
                                m.insert("privateKeyType".into(), "text".into());
                            }
                        }
                    }
                    _ => {
                        m.insert((*k).into(), v.into());
                    }
                }
            }
            auth["oauth1"] = Value::Object(m);
        }
        "oauth2" => {
            let pairs = [
                ("grant_type", "grantType"),
                ("authorization_url", "authorizationUrl"),
                ("access_token_url", "accessTokenUrl"),
                ("refresh_token_url", "refreshTokenUrl"),
                ("callback_url", "callbackUrl"),
                ("client_id", "clientId"),
                ("client_secret", "clientSecret"),
                ("username", "username"),
                ("password", "password"),
                ("credentials_placement", "credentialsPlacement"),
                ("scope", "scope"),
                ("state", "state"),
                ("pkce", "pkce"),
                ("credentials_id", "credentialsId"),
                ("token_source", "tokenSource"),
                ("token_placement", "tokenPlacement"),
                ("token_header_prefix", "tokenHeaderPrefix"),
                ("token_query_key", "tokenQueryKey"),
                ("auto_fetch_token", "autoFetchToken"),
                ("auto_refresh_token", "autoRefreshToken"),
            ];
            let mut m = Map::new();
            for (from, to) in pairs {
                if let Some(x) = fields.iter().find(|x| x.name == from) {
                    let v = if matches!(from, "pkce" | "auto_fetch_token" | "auto_refresh_token") {
                        Value::Bool(x.value == "true")
                    } else {
                        x.value.clone().into()
                    };
                    m.insert(to.into(), v);
                }
            }
            auth["oauth2"] = Value::Object(m);
        }
        _ => {}
    }
    auth
}

/// A request → Bruno's request item JSON.
pub fn request_json(r: &Request, seq: usize) -> Value {
    let mut params = plain(&r.params).as_array().cloned().unwrap_or_default();
    for p in &mut params {
        p["type"] = "query".into();
    }
    for p in plain(&r.path_params)
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let mut p = p;
        p["type"] = "path".into();
        params.push(p);
    }
    let mut body = json!({"mode": r.body_type});
    match r.body_type.as_str() {
        "json" | "text" | "xml" | "sparql" => body[r.body_type.as_str()] = r.body.clone().into(),
        "formUrlEncoded" => body["formUrlEncoded"] = plain(&r.form),
        "multipartForm" => {
            body["multipartForm"] = Value::Array(
                r.multipart
                    .iter()
                    .map(|m| {
                        let (kind, value) = match &m.value {
                            bruno_files::MultipartValue::Text(t) => ("text", Value::from(t.clone())),
                            bruno_files::MultipartValue::Files(f) => ("file", json!(f)),
                        };
                        let mut row = json!({"type": kind, "name": m.name, "value": value, "enabled": m.enabled});
                        if !m.content_type.is_empty() {
                            row["contentType"] = m.content_type.clone().into();
                        }
                        row
                    })
                    .collect(),
            )
        }
        "file" => {
            body["file"] = Value::Array(
                r.binary
                    .iter()
                    .map(|b| json!({"filePath": b.file_path, "contentType": b.content_type, "selected": b.selected}))
                    .collect(),
            )
        }
        "graphql" => body["graphql"] = json!({"query": r.graphql.query, "variables": r.graphql.variables}),
        _ => {}
    }
    let mut settings = json!({
        "encodeUrl": r.settings.encode_url,
        "followRedirects": r.settings.follow_redirects,
        "maxRedirects": r.settings.max_redirects,
        "forwardAuthorizationHeader": r.settings.forward_authorization,
    });
    if let Some(t) = r.settings.timeout_ms {
        settings["timeout"] = t.into();
    }
    json!({
        "type": if r.body_type == "graphql" { "graphql-request" } else { "http-request" },
        "name": r.name,
        "seq": seq,
        "tags": r.tags,
        "settings": settings,
        "request": {
            "url": r.url,
            "method": r.method,
            "headers": plain(&r.headers),
            "params": params,
            "body": body,
            "auth": auth_json(&r.auth_type, &r.auth),
            "script": {"req": r.pre_script, "res": r.post_script},
            "vars": {"req": plain(&r.vars), "res": plain(&r.post_vars)},
            "assertions": plain(&r.assertions),
            "tests": r.tests,
            "docs": r.docs
        }
    })
}

fn scope_request(scope: &Scope) -> Value {
    json!({
        "headers": plain(&scope.headers),
        "auth": auth_json(if scope.auth_type.is_empty() { "none" } else { &scope.auth_type }, &scope.auth),
        "script": {"req": scope.pre_script, "res": scope.post_script},
        "vars": {"req": plain(&scope.vars), "res": plain(&scope.post_vars)},
        "tests": scope.tests
    })
}

/// A collection read for export, with what could not be read.
pub struct Read {
    pub collection: Value,
    /// Item types left out, such as "gRPC" or "WebSocket".
    pub skipped: Vec<String>,
}

fn folder_scope(dir: &Path) -> (Scope, Vec<String>) {
    let seed = ("folder.yml", String::new());
    match FolderSettings::open(dir, seed) {
        Ok(s) => (s.scope().clone(), s.tags().to_vec()),
        Err(_) => (Scope::default(), vec![]),
    }
}

/// Read the collection at `root` as Bruno's collection JSON.
pub fn read_collection(root: &Path) -> Result<Read> {
    let tree = Tree::scan(root)?;
    let mut skipped: Vec<String> = vec![];
    // (depth, items) stack; the bottom holds the collection's items.
    let mut stack: Vec<(PathBuf, Value)> = vec![(root.to_owned(), json!({"items": []}))];
    let close = |stack: &mut Vec<(PathBuf, Value)>| {
        let (_, folder) = stack.pop().expect("folder");
        stack.last_mut().expect("parent").1["items"]
            .as_array_mut()
            .expect("items")
            .push(folder);
    };
    for row in &tree.rows {
        while stack.len() > 1 && !row.path.starts_with(&stack.last().expect("top").0) {
            close(&mut stack);
        }
        let (name, seq) = item_order(&row.path, row.directory);
        if row.directory {
            let (scope, tags) = folder_scope(&row.path);
            let mut folder = json!({
                "type": "folder",
                "name": name,
                "seq": seq,
                "items": [],
                "root": {"request": scope_request(&scope), "docs": scope.docs, "meta": {"name": name, "seq": seq, "tags": tags}}
            });
            if seq.is_none() {
                folder.as_object_mut().expect("object").shift_remove("seq");
            }
            stack.push((row.path.clone(), folder));
            continue;
        }
        let item = match Document::open(&row.path) {
            Ok(doc) => request_json(&doc.request, seq.unwrap_or(1)),
            Err(bruno_files::Error::Grpc) => {
                skipped.push("gRPC".into());
                json!({"type": "grpc-request", "name": name, "seq": seq.unwrap_or(1), "request": {}})
            }
            Err(bruno_files::Error::WebSocket) => {
                skipped.push("WebSocket".into());
                json!({"type": "ws-request", "name": name, "seq": seq.unwrap_or(1), "request": {}})
            }
            Err(e) => return Err(e).with_context(|| format!("read {}", row.path.display())),
        };
        let mut item = item;
        item["filename"] = row
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into();
        stack.last_mut().expect("parent").1["items"]
            .as_array_mut()
            .expect("items")
            .push(item);
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    let items = stack
        .pop()
        .map(|(_, v)| v["items"].clone())
        .unwrap_or_default();
    let scope = &tree.scope;
    let config = crate::collconfig::read(root).ok();
    let mut environments = vec![];
    for file in &tree.environments {
        if let Ok(doc) = EnvironmentDocument::open(root, file) {
            let mut vars: Vec<Value> = doc
                .variables()
                .map(|f| json!({"name": f.name, "value": f.value, "enabled": f.enabled, "secret": false, "type": "text"}))
                .collect();
            for s in doc.secret_names() {
                vars.push(json!({"name": s, "value": "", "enabled": true, "secret": true, "type": "text"}));
            }
            let mut env = json!({"name": doc.name(), "variables": vars});
            if let Some(c) = doc.color() {
                env["color"] = c.into();
            }
            environments.push(env);
        }
    }
    skipped.sort();
    skipped.dedup();
    let version = config
        .as_ref()
        .map(|c| c.version.clone())
        .unwrap_or_default();
    let mut brunoconfig =
        json!({"name": tree.title, "type": "collection", "ignore": ["node_modules", ".git"]});
    if !version.is_empty() {
        brunoconfig["version"] = version.into();
    }
    Ok(Read {
        collection: json!({
            "name": tree.title,
            "version": "1",
            "items": items,
            "environments": environments,
            "brunoConfig": brunoconfig,
            "root": {"request": scope_request(scope), "docs": scope.docs}
        }),
        skipped,
    })
}

/// The OpenCollection YAML form of a request file: the file itself for a
/// YAML collection, or the request written once to a scratch YAML file.
fn item_yaml(path: &Path, seq: usize) -> Result<Option<serde_yaml_ng::Value>> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if matches!(ext, "yml" | "yaml") {
        return Ok(Some(serde_yaml_ng::from_str(&fs::read_to_string(path)?)?));
    }
    let doc = match Document::open(path) {
        Ok(doc) => doc,
        Err(bruno_files::Error::Grpc | bruno_files::Error::WebSocket) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let dir = tempfile::tempdir()?;
    let scratch = dir.path().join("item.yml");
    Document::create_in_sequence(&scratch, doc.request.clone(), seq)?;
    Ok(Some(serde_yaml_ng::from_str(&fs::read_to_string(
        &scratch,
    )?)?))
}

fn folder_yaml(dir: &Path, name: &str, seq: Option<usize>) -> Result<serde_yaml_ng::Value> {
    for file in ["folder.yml", "folder.yaml"] {
        let p = dir.join(file);
        if p.is_file() {
            return Ok(serde_yaml_ng::from_str(&fs::read_to_string(p)?)?);
        }
    }
    let (scope, tags) = folder_scope(dir);
    let scratch = tempfile::tempdir()?;
    let mut info = serde_yaml_ng::Mapping::new();
    info.insert("name".into(), name.into());
    info.insert("type".into(), "folder".into());
    if let Some(s) = seq {
        info.insert("seq".into(), (s as u64).into());
    }
    let mut doc = serde_yaml_ng::Mapping::new();
    doc.insert("info".into(), info.into());
    let seed = format!(
        "{}\nrequest:\n  auth: inherit\n",
        serde_yaml_ng::to_string(&doc)?
    );
    fs::write(scratch.path().join("folder.yml"), &seed)?;
    let mut settings = FolderSettings::open(scratch.path(), ("folder.yml", seed))?;
    *settings.scope_mut() = scope;
    *settings.tags_mut() = tags;
    settings.save()?;
    Ok(serde_yaml_ng::from_str(&fs::read_to_string(
        scratch.path().join("folder.yml"),
    )?)?)
}

fn collection_yaml(root: &Path, name: &str) -> Result<serde_yaml_ng::Value> {
    for file in ["opencollection.yml", "opencollection.yaml"] {
        let p = root.join(file);
        if p.is_file() {
            return Ok(serde_yaml_ng::from_str(&fs::read_to_string(p)?)?);
        }
    }
    let scope = bruno_files::read_collection(root).unwrap_or_default();
    let scratch = tempfile::tempdir()?;
    let mut info = serde_yaml_ng::Mapping::new();
    info.insert("name".into(), name.into());
    let mut doc = serde_yaml_ng::Mapping::new();
    doc.insert("opencollection".into(), "1.0.0".into());
    doc.insert("info".into(), info.into());
    fs::write(
        scratch.path().join("opencollection.yml"),
        serde_yaml_ng::to_string(&doc)?,
    )?;
    let mut settings = bruno_files::CollectionSettings::open(scratch.path())?;
    *settings.scope_mut() = Scope {
        auth_type: settings.scope().auth_type.clone(),
        auth: settings.scope().auth.clone(),
        ..scope.clone()
    };
    settings.save()?;
    if !matches!(scope.auth_type.as_str(), "" | "none" | "inherit") {
        let mut auth = bruno_files::CollectionAuth::open(scratch.path())?;
        auth.request_mut().auth_type = scope.auth_type.clone();
        auth.request_mut().auth = scope.auth.clone();
        auth.save()?;
    }
    Ok(serde_yaml_ng::from_str(&fs::read_to_string(
        scratch.path().join("opencollection.yml"),
    )?)?)
}

fn env_yaml(collection: &Value) -> serde_yaml_ng::Value {
    let envs: Vec<serde_yaml_ng::Value> = super::js::items(at(collection, "environments"))
        .into_iter()
        .map(|env| {
            let mut m = serde_yaml_ng::Mapping::new();
            m.insert(
                "name".into(),
                at(env, "name")
                    .as_str()
                    .unwrap_or("Untitled Environment")
                    .into(),
            );
            if let Some(c) = at(env, "color").as_str() {
                m.insert("color".into(), c.into());
            }
            let vars: Vec<serde_yaml_ng::Value> = super::js::items(at(env, "variables"))
                .into_iter()
                .map(|v| {
                    let mut x = serde_yaml_ng::Mapping::new();
                    x.insert("name".into(), at(v, "name").as_str().unwrap_or("").into());
                    if at(v, "secret") == &Value::Bool(true) {
                        x.insert("secret".into(), true.into());
                    } else {
                        x.insert("value".into(), at(v, "value").as_str().unwrap_or("").into());
                    }
                    if at(v, "enabled") == &Value::Bool(false) {
                        x.insert("disabled".into(), true.into());
                    }
                    serde_yaml_ng::Value::Mapping(x)
                })
                .collect();
            m.insert("variables".into(), vars.into());
            serde_yaml_ng::Value::Mapping(m)
        })
        .collect();
    serde_yaml_ng::Value::Sequence(envs)
}

/// The collection as one bundled OpenCollection document; `keep` picks the
/// requests and environments to include (all for Share).
pub fn opencollection(
    root: &Path,
    keep: &dyn Fn(&Path) -> bool,
    environments: Option<&[String]>,
) -> Result<serde_yaml_ng::Value> {
    let tree = Tree::scan(root)?;
    let read = read_collection(root)?;
    let mut top = collection_yaml(root, &tree.title)?;
    let mut stack: Vec<(PathBuf, serde_yaml_ng::Value)> =
        vec![(root.to_owned(), serde_yaml_ng::Value::Sequence(vec![]))];
    fn push(stack: &mut [(PathBuf, serde_yaml_ng::Value)], v: serde_yaml_ng::Value) {
        let top = stack.last_mut().expect("top");
        match &mut top.1 {
            serde_yaml_ng::Value::Sequence(s) => s.push(v),
            serde_yaml_ng::Value::Mapping(m) => {
                let items = m
                    .entry("items".into())
                    .or_insert_with(|| serde_yaml_ng::Value::Sequence(vec![]));
                if let serde_yaml_ng::Value::Sequence(s) = items {
                    s.push(v);
                }
            }
            _ => {}
        }
    }
    let close = |stack: &mut Vec<(PathBuf, serde_yaml_ng::Value)>| {
        let (_, folder) = stack.pop().expect("folder");
        push(stack, folder);
    };
    for row in &tree.rows {
        while stack.len() > 1 && !row.path.starts_with(&stack.last().expect("top").0) {
            close(&mut stack);
        }
        let (name, seq) = item_order(&row.path, row.directory);
        if row.directory {
            let mut folder = folder_yaml(&row.path, &name, seq)?;
            if let Some(m) = folder.as_mapping_mut() {
                m.insert("items".into(), serde_yaml_ng::Value::Sequence(vec![]));
            }
            stack.push((row.path.clone(), folder));
        } else if keep(&row.path) {
            if let Some(item) = item_yaml(&row.path, seq.unwrap_or(1))? {
                push(&mut stack, item);
            }
        }
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    let items = stack
        .pop()
        .map(|(_, v)| v)
        .unwrap_or(serde_yaml_ng::Value::Sequence(vec![]));
    let mut envs = read.collection["environments"].clone();
    if let (Some(keep), Some(list)) = (environments, envs.as_array_mut()) {
        list.retain(|e| {
            at(e, "name")
                .as_str()
                .is_some_and(|n| keep.iter().any(|k| k == n))
        });
    }
    let m = top
        .as_mapping_mut()
        .context("opencollection.yml is not a mapping")?;
    m.shift_remove("bundled");
    let envs = env_yaml(&json!({"environments": envs}));
    if envs.as_sequence().is_some_and(|s| !s.is_empty()) {
        let config = m
            .entry("config".into())
            .or_insert_with(|| serde_yaml_ng::Value::Mapping(Default::default()));
        if let Some(c) = config.as_mapping_mut() {
            c.insert("environments".into(), envs);
        }
    }
    if items.as_sequence().is_some_and(|s| !s.is_empty()) {
        m.insert("items".into(), items);
    }
    m.insert("bundled".into(), true.into());
    Ok(top)
}

/// The file name a Single File (YAML) export suggests.
pub fn yaml_file_name(name: &str) -> String {
    format!("{}.yml", super::write::safe_name(name))
}
