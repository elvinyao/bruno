use super::document::{Request, Row};
use crate::workspace::Selection;
use anyhow::{ensure, Context, Result};
use bruno_http::interpolate;
use bruno_script::State;
use std::collections::BTreeMap;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
pub(super) struct Collection {
    pub root: Option<PathBuf>,
    pub path: Option<PathBuf>,
    pub selection: Selection,
    /// The session's OAuth 2.0 tokens, when opened from a collection.
    pub tokens: Option<crate::oauth2::Tokens>,
}

impl Collection {
    /// The OAuth 2.0 context of a call that uses `network`.
    pub fn oauth(&self, network: Option<bruno_http::Network>) -> Option<super::hooks::OAuth> {
        Some(super::hooks::OAuth {
            tokens: self.tokens.clone()?,
            root: self.root.clone(),
            selection: self.selection.clone(),
            network,
        })
    }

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
        // Paths the collection or the request names stay inside it, unless
        // the user picked them in this app (decision D-consent).
        if !include.trim().is_empty() {
            includes.push(super::picked::allowed(base, include)?);
        }
        if !proto.trim().is_empty() {
            files.push(super::picked::allowed(base, proto)?);
        }
        if let Some(root) = &self.root {
            // The collection's enabled import paths. A request with no
            // proto file uses server reflection, as in Bruno (decision
            // D15), so the collection's own proto files are not compiled
            // here. Like Bruno, a listed directory that is gone is skipped.
            let protobuf = crate::collconfig::read(root)?.protobuf;
            for listed in protobuf.import_paths.iter().filter(|p| p.enabled) {
                let dir = super::picked::allowed(root, &listed.path)?;
                if dir.is_dir() {
                    includes.push(dir);
                }
            }
        }
        ensure!(!files.is_empty(), "No proto file selected");
        for file in &mut files {
            *file = bruno_files::paths::canonical(file)
                .with_context(|| format!("Cannot load {}", file.display()))?;
            includes.push(
                file.parent()
                    .context("Expected a .proto file")?
                    .to_path_buf(),
            );
        }
        includes.push(base.to_path_buf());
        // The same canonical form as the files: protox finds a file's
        // include folder by comparing path parts, and Windows'
        // `canonicalize` adds a verbatim prefix the files do not have.
        let includes = includes
            .iter()
            .map(|dir| bruno_files::paths::canonical(dir))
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
        tokens: None,
    };
    let mut req = Document::new().request;
    req.url = "grpc://{{host}}".into();
    let state = collection.resolve(&mut req)?;
    let (tx, _) = std::sync::mpsc::channel();
    let mut hooks = super::hooks::Hooks::new(state, Default::default(), tx);
    hooks.begin(&mut req).await?;
    assert_eq!(req.url, "grpc://localhost:1234");
    assert_eq!(req.metadata[0].value, "42");
    assert_eq!(collection.compile("abc.proto", "")?[0].path, "/Api/Ping");
    // D15: no proto file means reflection; the collection's listed proto
    // files are not compiled in its place.
    let err = collection.compile("", "").err().unwrap();
    assert_eq!(err.to_string(), "No proto file selected");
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
