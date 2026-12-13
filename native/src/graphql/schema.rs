use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;

pub const INTROSPECTION: &str = r#"query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types {
      kind name description
      fields(includeDeprecated: true) {
        name description isDeprecated deprecationReason
        args { name defaultValue type { ...TypeRef } }
        type { ...TypeRef }
      }
      enumValues(includeDeprecated: true) {
        name description isDeprecated deprecationReason
      }
      inputFields { name description defaultValue type { ...TypeRef } }
      possibleTypes { name }
    }
  }
}
fragment TypeRef on __Type {
  kind name
  ofType { kind name
    ofType { kind name
      ofType { kind name
        ofType { kind name
          ofType { kind name
            ofType { kind name }
          }
        }
      }
    }
  }
}"#;

pub struct Schema {
    pub types: Vec<Type>,
}

pub struct Type {
    pub name: String,
    pub kind: String,
    pub description: String,
    pub members: Vec<Member>,
}

pub struct Member {
    pub signature: String,
    pub description: String,
    pub target: Option<String>,
}

fn type_ref(ty: &Value) -> (String, Option<String>) {
    match ty["kind"].as_str() {
        Some("LIST" | "NON_NULL") => {
            let (inner, target) = type_ref(&ty["ofType"]);
            let text = if ty["kind"] == "LIST" {
                format!("[{inner}]")
            } else {
                format!("{inner}!")
            };
            (text, target)
        }
        _ => {
            let name = ty["name"].as_str();
            (name.unwrap_or("…").into(), name.map(str::to_owned))
        }
    }
}

fn items<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn default_value(field: &Value) -> String {
    field["defaultValue"]
        .as_str()
        .map(|s| format!(" = {s}"))
        .unwrap_or_default()
}

fn member(field: &Value) -> Option<Member> {
    let mut signature = field["name"].as_str()?.to_owned();
    let args: Vec<_> = items(field, "args")
        .iter()
        .filter_map(|arg| {
            let name = arg["name"].as_str()?;
            let (ty, _) = type_ref(&arg["type"]);
            Some(format!("{name}: {ty}{}", default_value(arg)))
        })
        .collect();
    if !args.is_empty() {
        signature.push_str(&format!("({})", args.join(", ")));
    }
    let mut target = None;
    if !field["type"].is_null() {
        let (ty, name) = type_ref(&field["type"]);
        signature.push_str(&format!(": {ty}{}", default_value(field)));
        target = name;
    }
    let mut description = field["description"].as_str().unwrap_or_default().to_owned();
    if field["isDeprecated"] == true {
        signature.push_str("  (deprecated)");
        if let Some(reason) = field["deprecationReason"].as_str() {
            description.push_str(&format!(" {reason}"));
        }
    }
    Some(Member {
        signature,
        description,
        target,
    })
}

impl Schema {
    pub fn parse(status: u16, bytes: &[u8]) -> Result<Self> {
        let json: Value = serde_json::from_slice(bytes)
            .with_context(|| format!("Expected introspection JSON (HTTP {status})"))?;
        if let Some(message) = json["errors"][0]["message"].as_str() {
            bail!("Introspection failed (HTTP {status}): {message}");
        }
        ensure!(
            (200..300).contains(&status),
            "Introspection failed (HTTP {status})"
        );
        let schema = &json["data"]["__schema"];
        let roots = [
            ("queryType", "query"),
            ("mutationType", "mutation"),
            ("subscriptionType", "subscription"),
        ];
        let mut types = Vec::new();
        for ty in items(schema, "types") {
            let Some(name) = ty["name"].as_str().filter(|s| !s.starts_with("__")) else {
                continue;
            };
            let kind = roots
                .iter()
                .find(|(key, _)| schema[*key]["name"] == name)
                .map_or_else(
                    || ty["kind"].as_str().unwrap_or("type").to_ascii_lowercase(),
                    |(_, kind)| kind.to_string(),
                );
            let members = ["fields", "inputFields", "enumValues", "possibleTypes"]
                .into_iter()
                .flat_map(|key| items(ty, key))
                .filter_map(member)
                .collect();
            types.push(Type {
                name: name.into(),
                kind,
                description: ty["description"].as_str().unwrap_or_default().into(),
                members,
            });
        }
        ensure!(
            !types.is_empty(),
            "No GraphQL types returned by introspection"
        );
        types.sort_by_cached_key(|ty| {
            let rank = roots
                .iter()
                .position(|(_, kind)| ty.kind == *kind)
                .unwrap_or(roots.len());
            (rank, ty.name.to_ascii_lowercase())
        });
        Ok(Self { types })
    }
}
