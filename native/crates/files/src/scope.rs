use super::*;
use std::collections::HashSet;

/// One unmerged collection/folder layer. The caller chooses runtime precedence
/// and script order. No script is executed by this library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub docs: String,
    pub vars: Vec<Field>,
    pub post_vars: Vec<Field>,
    pub headers: Vec<Field>,
    pub auth_type: String,
    pub auth: Vec<Field>,
    pub pre_script: String,
    pub post_script: String,
    pub tests: String,
}

pub fn read_scope(path: &Path) -> Result<Scope> {
    let text = read(path)?;
    match format(path)? {
        Format::Bru => bru::scope(strip_bom(&text)),
        Format::Yaml => yaml::scope(strip_bom(&text)),
    }
}

fn layer(dir: &Path, stem: &str, yaml_stem: &str) -> Result<Option<Scope>> {
    let mut found = None;
    for name in [
        format!("{stem}.bru"),
        format!("{yaml_stem}.yml"),
        format!("{yaml_stem}.yaml"),
    ] {
        let path = dir.join(name);
        if path.try_exists()? {
            if found.is_some() {
                return Err(Unsupported("ambiguous scope files"));
            }
            found = Some(read_scope(&path)?);
        }
    }
    Ok(found)
}

/// Read collection.bru or opencollection.yml/.yaml in the supplied directory.
pub fn read_collection(root: &Path) -> Result<Scope> {
    Ok(layer(root, "collection", "opencollection")?.unwrap_or_default())
}

/// Existing scopes, outermost first. Both paths resolve relative to the
/// current directory. The request itself need not exist.
pub fn read_inheritance(root: &Path, request_path: &Path) -> Result<Vec<Scope>> {
    let root = root.canonicalize()?;
    let parent = std::path::absolute(request_path)?
        .parent()
        .ok_or(Invalid("missing request directory"))?
        .canonicalize()?;
    let relative = parent
        .strip_prefix(&root)
        .map_err(|_| Invalid("request outside collection"))?;
    let mut layers = vec![];
    if let Some(scope) = layer(&root, "collection", "opencollection")? {
        layers.push(scope);
    }
    let mut current = root.clone();
    for part in relative {
        current.push(part);
        if let Some(scope) = layer(&current, "folder", "folder")? {
            layers.push(scope);
        }
    }
    Ok(layers)
}

#[derive(Default)]
pub(super) struct Environment {
    pub fields: Vec<Field>,
    pub secrets: Vec<String>,
    pub parent: Option<String>,
}

/// Read non-secret variables. Resolve a single same-extension sibling parent
/// per layer. Enabled child values and secret declarations shadow parents.
/// Disabled rows are retained, so callers should filter on Field::enabled.
pub fn read_environment(path: &Path) -> Result<Vec<Field>> {
    let layers = environment_layers(path, |_| {})?;
    Ok(merge_layers(layers))
}

/// Watch every input, including a missing parent so creating it repairs a broken chain.
pub fn environment_inputs(path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let _ = environment_layers(path, |file| files.push(file.to_owned()));
    files
}

fn environment_layers(path: &Path, mut visit: impl FnMut(&Path)) -> Result<Vec<Environment>> {
    let mut current = path.to_owned();
    let mut seen = HashSet::new();
    let mut layers = vec![];
    loop {
        if !seen.insert(current.clone()) || seen.len() > 64 {
            return Err(Invalid(
                "cyclic or excessively deep environment inheritance",
            ));
        }
        visit(&current);
        let text = read(&current)?;
        let env = match format(&current)? {
            Format::Bru => bru::environment(strip_bom(&text), false)?,
            Format::Yaml => yaml::environment(strip_bom(&text), false)?,
        };
        let parent = env.parent.clone();
        layers.push(env);
        let Some(name) = parent else { break };
        if name.is_empty() || name.contains(['/', '\\', ':']) || matches!(name.as_str(), "." | "..")
        {
            return Err(Invalid("invalid environment reference"));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .ok_or(Invalid("missing environment extension"))?;
        current = path.with_file_name(format!("{name}.{ext}"));
    }
    Ok(layers)
}

fn merge_layers(layers: Vec<Environment>) -> Vec<Field> {
    let mut result: Vec<Field> = vec![];
    for env in layers.into_iter().rev() {
        let overrides: HashSet<_> = env
            .fields
            .iter()
            .filter(|f| f.enabled)
            .map(|f| &f.name)
            .chain(env.secrets.iter())
            .collect();
        result.retain(|f| f.enabled && !overrides.contains(&f.name));
        result.extend(
            env.fields
                .into_iter()
                .filter(|f| !env.secrets.contains(&f.name)),
        );
    }
    result
}

pub fn valid_dotenv_name(filename: &str) -> bool {
    filename == ".env"
        || filename.strip_prefix(".env.").is_some_and(|s| {
            !s.is_empty()
                // Win32 strips trailing periods, potentially opening a different file.
                && !(cfg!(windows) && s.ends_with('.'))
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}

/// Read just the caller's selected .env or .env.* file under root.
pub fn read_active_dotenv(root: &Path, filename: &str) -> Result<Vec<Field>> {
    if !valid_dotenv_name(filename) {
        return Err(Invalid("invalid dotenv filename"));
    }
    read_dotenv(&root.join(filename))
}

/// Parse literal dotenv values without reading or mutating the process
/// environment. Last assignment wins. Supports export and multiline quotes.
pub fn read_dotenv(path: &Path) -> Result<Vec<Field>> {
    let text = read(path)?;
    let text = strip_bom(&text).replace("\r\n", "\n").replace('\r', "\n");
    let mut input = text.as_str();
    let mut fields: Vec<Field> = vec![];
    while !input.is_empty() {
        let (line, rest) = input.split_once('\n').unwrap_or((input, ""));
        input = rest;
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line
            .strip_prefix("export")
            .filter(|s| s.starts_with(char::is_whitespace))
            .unwrap_or(line)
            .trim_start();
        let index = line
            .find(['=', ':'])
            .ok_or(Invalid("expected dotenv assignment"))?;
        let key = line[..index].trim_end();
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(Invalid("invalid dotenv key"));
        }
        let raw = line[index + 1..].trim_start();
        let value = match raw.chars().next() {
            Some(quote @ ('\'' | '"' | '\x60')) => {
                let mut chunk = &raw[1..];
                let mut value = String::new();
                loop {
                    let mut escaped = false;
                    let end = chunk.find(|c| {
                        let close = c == quote && !escaped;
                        escaped = c == '\\' && !escaped;
                        close
                    });
                    if let Some(end) = end {
                        value.push_str(&chunk[..end]);
                        let tail = chunk[end + 1..].trim_start();
                        if !tail.is_empty() && !tail.starts_with('#') {
                            return Err(Invalid("trailing data after dotenv quote"));
                        }
                        break;
                    }
                    if input.is_empty() {
                        return Err(Invalid("unterminated dotenv quote"));
                    }
                    value.push_str(chunk);
                    value.push('\n');
                    (chunk, input) = input.split_once('\n').unwrap_or((input, ""));
                }
                if quote == '"' {
                    value.replace("\\n", "\n").replace("\\r", "\r")
                } else {
                    value
                }
            }
            _ => raw.split('#').next().unwrap_or("").trim_end().to_owned(),
        };
        if let Some(f) = fields.iter_mut().find(|f| f.name == key) {
            f.value = value;
        } else {
            fields.push(Field {
                data_type: String::new(),
                description: String::new(),
                name: key.into(),
                value,
                enabled: true,
            });
        }
    }
    Ok(fields)
}
