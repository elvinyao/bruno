//! Project OpenCollection OAuth flows to the same field names as auth:oauth2.
use super::*;

const PATHS: &[(&str, &[&str])] = &[
    ("grant_type", &["flow"]),
    ("username", &["resourceOwner", "username"]),
    ("password", &["resourceOwner", "password"]),
    ("authorization_url", &["authorizationUrl"]),
    ("access_token_url", &["accessTokenUrl"]),
    ("refresh_token_url", &["refreshTokenUrl"]),
    ("callback_url", &["callbackUrl"]),
    ("client_id", &["credentials", "clientId"]),
    ("client_secret", &["credentials", "clientSecret"]),
    ("credentials_placement", &["credentials", "placement"]),
    ("scope", &["scope"]),
    ("state", &["state"]),
    ("pkce", &["pkce", "disabled"]),
    ("credentials_id", &["tokenConfig", "id"]),
    ("token_source", &["tokenConfig", "source"]),
    (
        "token_header_prefix",
        &["tokenConfig", "placement", "header"],
    ),
    ("token_query_key", &["tokenConfig", "placement", "query"]),
    ("auto_fetch_token", &["settings", "autoFetchToken"]),
    ("auto_refresh_token", &["settings", "autoRefreshToken"]),
];

pub(super) fn read(node: &Value) -> Result<Vec<Field>> {
    let mut fields = vec![];
    let mut push = |name: &str, value: String| {
        fields.push(Field {
            data_type: String::new(),
            description: String::new(),
            name: name.into(),
            value,
            enabled: true,
        })
    };
    let placement = &node["tokenConfig"]["placement"];
    if placement.get("header").is_some() {
        push("token_placement", "header".into());
    } else if placement.get("query").is_some() {
        push("token_placement", "url".into());
    }
    for &(key, path) in PATHS {
        if key == "pkce" && node["pkce"].is_mapping() {
            push(key, (node["pkce"]["disabled"] != true).to_string());
        } else if let Some(value) = path.iter().try_fold(node, |v, part| v.get(*part)) {
            let mut text = scalar(value, "")?;
            if key == "grant_type" && text == "resource_owner_password_credentials" {
                text = "password".into();
            }
            push(key, text);
        }
    }
    Ok(fields)
}

pub(super) fn known_only(node: &Value) -> bool {
    fn known(node: &Value, paths: &[&[&str]]) -> bool {
        if let Some(map) = node.as_mapping() {
            return map.iter().all(|(key, child)| {
                let nested: Vec<_> = paths
                    .iter()
                    .filter_map(|path| {
                        let (head, tail) = path.split_first()?;
                        (key.as_str() == Some(*head)).then_some(tail)
                    })
                    .collect();
                !nested.is_empty() && known(child, &nested)
            });
        }
        !node.is_sequence() && paths.iter().any(|p| p.is_empty())
    }
    let mut node = node.clone();
    // Additional parameters are read and written whole (read_params).
    if node["additionalParameters"].is_mapping() {
        if let Some(map) = node.as_mapping_mut() {
            map.remove("additionalParameters");
        }
    }
    let mut paths: Vec<_> = PATHS.iter().map(|(_, path)| *path).collect();
    paths.extend([&["type"][..], &["mode"][..]]);
    known(&node, &paths)
}

pub(super) fn write(node: &mut Value, old: &[Field], new: &[Field]) -> Result<()> {
    for &(key, path) in PATHS {
        let field = new.iter().find(|f| f.name == key);
        if field == old.iter().find(|f| f.name == key) {
            continue;
        }
        if key == "pkce" && field.is_none() {
            if !simple(&node["pkce"], &["disabled"]) {
                return Err(Unsupported("removing PKCE with extra metadata"));
            }
            node.as_mapping_mut()
                .ok_or(Invalid("expected auth mapping"))?
                .remove("pkce");
            continue;
        }
        let (last, parents) = path.split_last().unwrap();
        let mut parent = &mut *node;
        for part in parents {
            if parent.is_null() {
                *parent = Value::Mapping(Mapping::new());
            }
            parent = parent
                .as_mapping_mut()
                .ok_or(Invalid("expected OAuth mapping"))?
                .entry(Value::from(*part))
                .or_insert(Value::Null);
        }
        if parent.is_null() {
            *parent = Value::Mapping(Mapping::new());
        }
        let map = parent
            .as_mapping_mut()
            .ok_or(Invalid("expected OAuth mapping"))?;
        if let Some(field) = field {
            let value = match key {
                "grant_type" if field.value == "password" => {
                    Value::String("resource_owner_password_credentials".into())
                }
                "pkce" => Value::Bool(field.value == "false"),
                "auto_fetch_token" | "auto_refresh_token" => Value::Bool(field.value == "true"),
                _ => Value::String(field.value.clone()),
            };
            map.insert(Value::from(*last), value);
        } else {
            map.remove(*last);
        }
    }
    Ok(())
}

/// OpenCollection `additionalParameters` keys, by Bruno's request kind.
const PARAM_KEYS: [(&str, &str); 3] = [
    ("authorization", "authorizationRequest"),
    ("token", "accessTokenRequest"),
    ("refresh", "refreshTokenRequest"),
];

/// filestore's reverse of `mapAdditionalParameters`: each `{name, value,
/// placement}` with placement header, query or body, all enabled.
pub(super) fn read_params(node: &Value) -> Vec<crate::OAuth2Param> {
    let mut out = Vec::new();
    for (kind, key) in PARAM_KEYS {
        let Some(list) = node["additionalParameters"][key].as_sequence() else {
            continue;
        };
        for item in list {
            let Some(name) = item["name"].as_str().filter(|n| !n.trim().is_empty()) else {
                continue;
            };
            let send_in = match item["placement"].as_str() {
                Some("header") => "headers",
                Some("query") => "queryparams",
                Some("body") => "body",
                _ => continue,
            };
            out.push(crate::OAuth2Param {
                kind: kind.into(),
                send_in: send_in.into(),
                name: name.trim().into(),
                value: item["value"].as_str().unwrap_or_default().into(),
                enabled: true,
            });
        }
    }
    crate::normalize_oauth2_params(&out)
}

/// filestore's `mapAdditionalParameters`: named rows, their placement and a
/// non-empty value; no enabled flag (OpenCollection has none).
pub(super) fn write_params(node: &mut Value, params: &[crate::OAuth2Param]) -> Result<()> {
    let params = crate::normalize_oauth2_params(params);
    let mut groups = Mapping::new();
    for (kind, key) in PARAM_KEYS {
        let items: Vec<Value> = params
            .iter()
            .filter(|p| p.kind == kind && !p.name.trim().is_empty())
            .map(|p| {
                let mut item = Mapping::new();
                item.insert("name".into(), p.name.trim().into());
                if !p.value.is_empty() {
                    item.insert("value".into(), p.value.clone().into());
                }
                let placement = match p.send_in.as_str() {
                    "headers" => "header",
                    "queryparams" => "query",
                    _ => "body",
                };
                item.insert("placement".into(), placement.into());
                Value::Mapping(item)
            })
            .collect();
        if !items.is_empty() {
            groups.insert(key.into(), Value::Sequence(items));
        }
    }
    let map = node
        .as_mapping_mut()
        .ok_or(Invalid("expected OAuth mapping"))?;
    if groups.is_empty() {
        map.remove("additionalParameters");
    } else {
        map.insert("additionalParameters".into(), Value::Mapping(groups));
    }
    Ok(())
}
