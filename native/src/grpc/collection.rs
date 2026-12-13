use super::document::{Request, Row};
use crate::workspace::Selection;
use anyhow::{ensure, Context, Result};
use bruno_http::interpolate;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Default)]
pub(super) struct Collection {
    pub root: Option<PathBuf>,
    pub path: Option<PathBuf>,
    pub selection: Selection,
}

impl Collection {
    pub fn resolve(&self, request: &mut Request) -> Result<()> {
        let mut vars = BTreeMap::new();
        if let Some(root) = &self.root {
            let scopes = match &self.path {
                Some(path) => bruno_files::read_inheritance(root, path)?,
                None => vec![bruno_files::read_collection(root)?],
            };
            let mut metadata = Vec::new();
            for scope in scopes {
                for field in scope.vars.into_iter().filter(|f| f.enabled) {
                    vars.insert(field.name, field.value);
                }
                merge(
                    &mut metadata,
                    scope
                        .headers
                        .into_iter()
                        .map(|h| Row {
                            name: h.name,
                            value: h.value,
                            disabled: !h.enabled,
                            ..Row::default()
                        })
                        .collect(),
                );
            }
            merge(&mut metadata, std::mem::take(&mut request.metadata));
            request.metadata = metadata;
            if let Some(name) = &self.selection.environment {
                ensure!(
                    Path::new(name).file_name() == Some(name.as_ref()),
                    "Invalid environment name"
                );
                let path = root.join("environments").join(name);
                for field in bruno_files::read_environment(&path)?
                    .into_iter()
                    .filter(|f| f.enabled)
                {
                    vars.insert(field.name, field.value);
                }
            }
            let dotenv = self.selection.dotenv.as_deref().unwrap_or(".env");
            if self.selection.dotenv.is_some() || root.join(dotenv).try_exists()? {
                for field in bruno_files::read_active_dotenv(root, dotenv)?
                    .into_iter()
                    .filter(|f| f.enabled)
                {
                    vars.insert(format!("process.env.{}", field.name), field.value);
                }
            }
        }
        vars.append(&mut request.vars);
        request.url = interpolate(&request.url, &vars);
        for row in &mut request.metadata {
            row.name = interpolate(&row.name, &vars);
            row.value = interpolate(&row.value, &vars);
        }
        request.vars = vars;
        Ok(())
    }

    pub fn compile(&self, proto: &str, include: &str) -> Result<Vec<super::wire::Method>> {
        let base = self
            .root
            .as_deref()
            .or_else(|| self.path.as_deref().and_then(Path::parent))
            .unwrap_or(Path::new("."));
        let mut files = Vec::new();
        let mut includes = Vec::new();
        if !include.trim().is_empty() {
            includes.push(base.join(include.trim()));
        }
        if !proto.trim().is_empty() {
            files.push(base.join(proto.trim()));
        }
        if let Some(root) = &self.root {
            for name in ["bruno.json", "opencollection.yml", "opencollection.yaml"] {
                let path = root.join(name);
                if !path.try_exists()? {
                    continue;
                }
                let doc: serde_yaml_ng::Value =
                    serde_yaml_ng::from_str(&fs::read_to_string(path)?)?;
                let config = if name == "bruno.json" {
                    &doc["protobuf"]
                } else {
                    &doc["config"]["protobuf"]
                };
                for (key, list) in [("importPaths", &mut includes), ("protoFiles", &mut files)] {
                    if key == "protoFiles" && !list.is_empty() {
                        continue;
                    }
                    for item in config[key].as_sequence().into_iter().flatten() {
                        if item["disabled"] == true || item["enabled"] == false {
                            continue;
                        }
                        if let Some(relative) = item["path"].as_str() {
                            list.push(root.join(relative));
                        }
                    }
                }
                break;
            }
        }
        ensure!(
            !files.is_empty(),
            "Choose a .proto file or configure collection protobuf.protoFiles"
        );
        for file in &mut files {
            *file = file
                .canonicalize()
                .with_context(|| format!("Cannot load {}", file.display()))?;
            includes.push(
                file.parent()
                    .context("Expected a .proto file")?
                    .to_path_buf(),
            );
        }
        includes.push(base.to_path_buf());
        let includes = includes
            .into_iter()
            .map(fs::canonicalize)
            .collect::<std::io::Result<Vec<_>>>()?;
        let pool = protox::Compiler::new(includes)?
            .open_files(files)?
            .descriptor_pool();
        let mut methods = Vec::new();
        for service in pool.services() {
            methods.extend(service.methods().map(super::wire::Method::new));
        }
        ensure!(
            !methods.is_empty(),
            "No RPC services in the loaded definitions"
        );
        methods.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(methods)
    }
}

fn merge(metadata: &mut Vec<Row>, layer: Vec<Row>) {
    metadata.retain(|row| {
        !layer
            .iter()
            .any(|next| next.name.eq_ignore_ascii_case(&row.name))
    });
    metadata.extend(layer);
}

#[test]
fn reads_environment_and_imports_from_collection() -> Result<()> {
    use super::document::Document;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("environments"))?;
    fs::create_dir(root.join("schemas"))?;
    fs::write(
        root.join("environments/test.bru"),
        "vars {\n  host: localhost:1234\n}\n",
    )?;
    fs::write(root.join(".env.dev"), "ID=42\n")?;
    fs::write(
        root.join("collection.bru"),
        "headers {\n  id: {{process.env.ID}}\n}\n",
    )?;
    fs::write(
        root.join("bruno.json"),
        r#"{"protobuf":{"protoFiles":[{"path":"abc.proto"}],"importPaths":[{"path":"schemas"},{"path":"missing","enabled":false}]}}"#,
    )?;
    fs::write(
        root.join("schemas/types.proto"),
        r#"syntax="proto3"; message Test {}"#,
    )?;
    fs::write(
        root.join("abc.proto"),
        r#"syntax="proto3"; import "types.proto"; service Api {rpc Ping(Test) returns(Test);}"#,
    )?;
    let collection = Collection {
        root: Some(root.into()),
        path: Some(root.join("rpc.bru")),
        selection: Selection {
            modules: false,
            environment: Some("test.bru".into()),
            dotenv: Some(".env.dev".into()),
        },
    };
    let mut req = Document::new().request;
    req.url = "grpc://{{host}}".into();
    collection.resolve(&mut req)?;
    assert_eq!(req.url, "grpc://localhost:1234");
    assert_eq!(req.metadata[0].value, "42");
    assert_eq!(collection.compile("", "")?[0].path, "/Api/Ping");
    Ok(())
}
