//! Which variables a collection's sensitive fields send (Bruno's
//! `collectSentVariableUids`), for the warnings on environment rows and on
//! folder and collection Vars rows (B20). Read off the UI thread.
use bruno_files::{Field, Scope};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One sensitive value and the variables around where it is sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SentField {
    pub value: String,
    /// The request's own variables (none for folder and collection auth).
    pub vars: Vec<Field>,
    /// The folders around it, innermost first, with their variables.
    pub folders: Vec<(PathBuf, Vec<Field>)>,
}

/// Where a variable a sensitive field uses resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Environment,
    Global,
    Collection,
    Folder(PathBuf),
}

fn sensitive_values(auth_type: &str, auth: &[Field]) -> Vec<String> {
    let names = crate::sensitive::sensitive_auth_fields(auth_type);
    auth.iter()
        .filter(|f| f.enabled && names.contains(&f.name.as_str()) && !f.value.is_empty())
        .map(|f| f.value.clone())
        .collect()
}

fn folder_scope(dir: &Path, cache: &mut HashMap<PathBuf, Scope>) -> Scope {
    cache
        .entry(dir.to_path_buf())
        .or_insert_with(|| {
            ["folder.bru", "folder.yml", "folder.yaml"]
                .iter()
                .map(|name| dir.join(name))
                .find(|p| p.is_file())
                .and_then(|p| bruno_files::read_scope(&p).ok())
                .unwrap_or_default()
        })
        .clone()
}

/// The folders from `dir` up to (not including) `root`, innermost first.
fn chain(root: &Path, dir: &Path, cache: &mut HashMap<PathBuf, Scope>) -> Vec<(PathBuf, Scope)> {
    let mut out = Vec::new();
    let mut current = Some(dir.to_path_buf());
    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        out.push((dir.clone(), folder_scope(&dir, cache)));
        current = dir.parent().map(Path::to_path_buf);
    }
    out
}

/// Every sensitive value the collection's auth sends: the collection's,
/// each folder's and each request's (an inheriting request sends its
/// nearest folder's or the collection's).
pub fn scan(root: &Path, requests: &[PathBuf], folders: &[PathBuf]) -> Vec<SentField> {
    let mut cache = HashMap::new();
    let collection = bruno_files::read_collection(root).unwrap_or_default();
    let mut fields: Vec<SentField> = sensitive_values(&collection.auth_type, &collection.auth)
        .into_iter()
        .map(|value| SentField {
            value,
            ..Default::default()
        })
        .collect();
    for dir in folders {
        let around = chain(root, dir, &mut cache);
        let Some((_, own)) = around.first() else {
            continue;
        };
        for value in sensitive_values(&own.auth_type, &own.auth) {
            fields.push(SentField {
                value,
                vars: Vec::new(),
                folders: around
                    .iter()
                    .map(|(d, s)| (d.clone(), s.vars.clone()))
                    .collect(),
            });
        }
    }
    for path in requests {
        let Ok(doc) = bruno_files::Document::open(path) else {
            continue;
        };
        let request = &doc.request;
        let around = path
            .parent()
            .map(|dir| chain(root, dir, &mut cache))
            .unwrap_or_default();
        let values = if request.auth_type == "inherit" {
            around
                .iter()
                .map(|(_, s)| s)
                .find(|s| !s.auth_type.is_empty() && s.auth_type != "inherit")
                .map_or_else(
                    || sensitive_values(&collection.auth_type, &collection.auth),
                    |s| sensitive_values(&s.auth_type, &s.auth),
                )
        } else {
            sensitive_values(&request.auth_type, &request.auth)
        };
        for value in values {
            fields.push(SentField {
                value,
                vars: request.vars.clone(),
                folders: around
                    .iter()
                    .map(|(d, s)| (d.clone(), s.vars.clone()))
                    .collect(),
            });
        }
    }
    fields
}

fn defines<'a>(fields: &'a [Field], name: &str) -> Option<&'a Field> {
    fields.iter().rev().find(|f| f.enabled && f.name == name)
}

/// The names of the plain (non-secret) rows of `target` that a sensitive
/// field sends: each name resolves request, folders, environment,
/// collection, then global, as Bruno's `resolveSensitiveVariable`.
pub fn used_names(
    fields: &[SentField],
    target: &Target,
    environment: &[Field],
    collection: &[Field],
    global: &[Field],
) -> HashSet<String> {
    let mut used = HashSet::new();
    for field in fields {
        for name in crate::varpanel::reference_names(&field.value) {
            if defines(&field.vars, &name).is_some() {
                continue;
            }
            let mut found: Option<(Target, &Field)> =
                field.folders.iter().find_map(|(dir, vars)| {
                    defines(vars, &name).map(|f| (Target::Folder(dir.clone()), f))
                });
            if found.is_none() {
                found = defines(environment, &name)
                    .map(|f| (Target::Environment, f))
                    .or_else(|| defines(collection, &name).map(|f| (Target::Collection, f)))
                    .or_else(|| defines(global, &name).map(|f| (Target::Global, f)));
            }
            if let Some((at, row)) = found {
                if at == *target && !crate::sensitive::is_dotenv_reference(&row.value) {
                    used.insert(name);
                }
            }
        }
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: &str) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }

    #[test]
    fn scan_finds_request_folder_and_collection_secrets() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = bruno_files::paths::canonical(dir.path())?;
        std::fs::write(
            root.join("bruno.json"),
            r#"{"version":"1","name":"c","type":"collection"}"#,
        )?;
        std::fs::write(
            root.join("collection.bru"),
            "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{ctoken}}\n}\n",
        )?;
        let users = root.join("users");
        std::fs::create_dir_all(&users)?;
        std::fs::write(
            users.join("folder.bru"),
            "meta {\n  name: users\n}\n\nvars:pre-request {\n  fpw: plain\n}\n",
        )?;
        std::fs::write(
            users.join("get.bru"),
            "meta {\n  name: get\n  type: http\n  seq: 1\n}\n\nget {\n  url: x\n  body: none\n  auth: basic\n}\n\nauth:basic {\n  username: u\n  password: {{fpw}}\n}\n",
        )?;
        std::fs::write(
            root.join("inherit.bru"),
            "meta {\n  name: inherit\n  type: http\n  seq: 2\n}\n\nget {\n  url: x\n  body: none\n  auth: inherit\n}\n",
        )?;
        let fields = scan(
            &root,
            &[users.join("get.bru"), root.join("inherit.bru")],
            std::slice::from_ref(&users),
        );
        let values: Vec<&str> = fields.iter().map(|f| f.value.as_str()).collect();
        assert_eq!(values, vec!["{{ctoken}}", "{{fpw}}", "{{ctoken}}"]);
        let folder = used_names(&fields, &Target::Folder(users.clone()), &[], &[], &[]);
        assert_eq!(folder, HashSet::from(["fpw".to_owned()]));
        // `ctoken` resolves from the environment before the collection.
        let env = [field("ctoken", "abc")];
        let collection = [field("ctoken", "zzz")];
        assert_eq!(
            used_names(&fields, &Target::Environment, &env, &collection, &[]),
            HashSet::from(["ctoken".to_owned()])
        );
        assert!(used_names(&fields, &Target::Collection, &env, &collection, &[]).is_empty());
        // A value kept in .env counts as a secret (D37).
        let env = [field("ctoken", "{{process.env.CTOKEN}}")];
        assert!(used_names(&fields, &Target::Environment, &env, &[], &[]).is_empty());
        Ok(())
    }
}
