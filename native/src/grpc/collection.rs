use super::document::{Request, Row};
use crate::workspace::Selection;
use anyhow::{ensure, Context, Result};
use bruno_http::interpolate;
use bruno_script::State;
use std::collections::BTreeMap;
use std::{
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
    pub fn resolve(&self, request: &mut Request) -> Result<State> {
        let mut state = State::default();
        state.scopes.request = request.vars.clone();
        if let Some(root) = &self.root {
            let scopes = match &self.path {
                Some(path) => bruno_files::read_inheritance(root, path)?,
                None => vec![bruno_files::read_collection(root)?],
            };
            if request.auth == "inherit" {
                if let Some(scope) = scopes
                    .iter()
                    .rev()
                    .find(|s| !matches!(s.auth_type.as_str(), "" | "inherit"))
                {
                    request.auth = scope.auth_type.clone();
                    request.auth_fields = scope.auth.clone();
                }
            }
            let mut metadata = Vec::new();
            let collection_layer = [
                "collection.bru",
                "opencollection.yml",
                "opencollection.yaml",
            ]
            .iter()
            .any(|name| root.join(name).is_file());
            state.scopes.collection_name = root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            for (index, scope) in scopes.into_iter().enumerate() {
                let vars = if index == 0 && collection_layer {
                    &mut state.scopes.collection
                } else {
                    &mut state.scopes.folder
                };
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
            self.selection.load_environment(root, &mut state)?;
        }
        Ok(state)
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
            // The collection's Protobuf settings: enabled import paths, and
            // its proto files when the request names none.
            // Like Bruno, a listed file or directory that is gone is skipped
            // rather than failing the whole load.
            let protobuf = crate::collconfig::read(root)?.protobuf;
            includes.extend(
                protobuf
                    .include_dirs(root)
                    .into_iter()
                    .filter(|d| d.is_dir()),
            );
            if files.is_empty() {
                let listed: Vec<PathBuf> = protobuf
                    .proto_files
                    .iter()
                    .map(|path| root.join(path))
                    .collect();
                let missing = listed.iter().filter(|f| !f.is_file()).count();
                files.extend(listed.into_iter().filter(|f| f.is_file()));
                ensure!(
                    !files.is_empty() || missing == 0,
                    "None of the collection's proto files was found"
                );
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

pub(super) fn authorize(
    metadata: &mut Vec<Row>,
    auth: bruno_http::Auth,
    vars: &BTreeMap<String, String>,
) -> Result<()> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use bruno_http::{ApiKeyLocation, Auth};
    let resolve = |s: &str| interpolate(s, vars);
    let (name,value) = match auth {
        Auth::None => return Ok(()),
        Auth::Bearer(token) => ("authorization".into(),format!("Bearer {}",resolve(&token))),
        Auth::Basic {username,password} => {
            let encoded = STANDARD.encode(format!("{}:{}",resolve(&username),resolve(&password)));
            ("authorization".into(),format!("Basic {encoded}"))
        }
        Auth::ApiKey {name,value,location:ApiKeyLocation::Header} => (resolve(&name),resolve(&value)),
        Auth::Wsse {username,password} => ("x-wsse".into(),bruno_http::wsse_header(&resolve(&username),&resolve(&password))),
        _ => anyhow::bail!("gRPC supports Basic, Bearer, WSSE and header API keys. Use metadata for other authorization."),
    };
    merge(
        metadata,
        vec![Row {
            name,
            value,
            ..Default::default()
        }],
    );
    Ok(())
}

/// Like Bruno's mergeHeaders, only enabled rows replace inherited ones.
fn merge(metadata: &mut Vec<Row>, layer: Vec<Row>) {
    metadata.retain(|row| {
        !layer
            .iter()
            .any(|next| !next.disabled && next.name.eq_ignore_ascii_case(&row.name))
    });
    metadata.extend(layer);
}

#[tokio::test]
async fn reads_environment_and_imports_from_collection() -> Result<()> {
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
        r#"{"protobuf":{"protoFiles":[{"path":"abc.proto"}],"importPaths":[{"path":"schemas","enabled":true},{"path":"missing","enabled":false},{"path":"unset"}]}}"#,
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
            ..Default::default()
        },
    };
    let mut req = Document::new().request;
    req.url = "grpc://{{host}}".into();
    let state = collection.resolve(&mut req)?;
    let (tx, _) = std::sync::mpsc::channel();
    let mut hooks = super::hooks::Hooks::new(state, Default::default(), tx);
    hooks.begin(&mut req).await?;
    assert_eq!(req.url, "grpc://localhost:1234");
    assert_eq!(req.metadata[0].value, "42");
    assert_eq!(collection.compile("", "")?[0].path, "/Api/Ping");
    Ok(())
}

#[tokio::test]
async fn resolves_saved_and_inherited_authorization_for_grpc() -> Result<()> {
    use super::Document;
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("collection.bru"),
        "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{value}}\n}\n",
    )?;
    for (name,src,expected) in [
        ("inherit.bru", "meta {\n  type: grpc\n}\n\ngrpc {\n  auth: inherit\n}\n", "Bearer example"),
        ("direct.bru", "meta {\n  type: grpc\n}\n\ngrpc {\n  auth: basic\n}\n\nauth:basic {\n  username: a\n  password: b\n}\n", "Basic YTpi"),
        ("direct.yml","info:\n  type: grpc\ngrpc:\n  auth:\n    type: bearer\n    token: '{{value}}'\n","Bearer example")
    ] {
        let path = dir.path().join(name);
        fs::write(&path,src)?;
        let mut req = Document::open(&path)?.request;
        req.vars.insert("value".into(),"example".into());
        req.metadata.push(Row{name:"Authorization".into(),value:"old".into(),..Default::default()});
        let state = Collection {root:Some(dir.path().into()),path:Some(path),..Default::default()}.resolve(&mut req)?;
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut hooks = super::hooks::Hooks::new(state, Default::default(), tx);
        let mut discovery = req.clone();
        req.add_script("grpc:before-call-start", "bru.setVar('value', 'after-hook');");
        hooks.prepare(&mut discovery, false).await?;
        assert_eq!(discovery.metadata.len(), 1);
        assert_eq!(discovery.metadata[0].value, expected);
        hooks.begin(&mut req).await?;
        assert_eq!(req.metadata.len(), 1);
        assert_eq!(req.metadata[0].value, expected.replace("example","after-hook"));
    }
    Ok(())
}

#[cfg(test)]
mod b8_wsse {
    use super::*;

    #[test]
    fn wsse_becomes_metadata() {
        let mut metadata = vec![Row {
            name: "X-WSSE".into(),
            value: "old".into(),
            ..Default::default()
        }];
        let vars = BTreeMap::from([("u".to_owned(), "bob".to_owned())]);
        let auth = bruno_http::Auth::Wsse {
            username: "{{u}}".into(),
            password: "p".into(),
        };
        authorize(&mut metadata, auth, &vars).unwrap();
        assert_eq!(metadata.len(), 1);
        assert_eq!(metadata[0].name, "x-wsse");
        assert!(metadata[0]
            .value
            .starts_with("UsernameToken Username=\"bob\", PasswordDigest=\""));
        let digest = bruno_http::Auth::Digest {
            username: "u".into(),
            password: "p".into(),
        };
        assert!(authorize(&mut metadata, digest, &vars).is_err());
    }
}
