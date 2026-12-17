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
    let mut paths: Vec<_> = PATHS.iter().map(|(_, path)| *path).collect();
    paths.extend([&["type"][..], &["mode"][..]]);
    known(node, &paths)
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
