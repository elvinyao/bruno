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
    Ok(read_inheritance_layers(root, request_path)?
        .into_iter()
        .map(|(_, scope)| scope)
        .collect())
}

/// [read_inheritance] with the folder each layer is read from: `root` for
/// the collection, then `root` joined with each folder on the way down, as
/// the caller spelled `root`.
pub fn read_inheritance_layers(
    root: &Path,
    request_path: &Path,
) -> Result<Vec<(std::path::PathBuf, Scope)>> {
    let shown = root.to_path_buf();
    let root = crate::paths::canonical(root)?;
    let parent = crate::paths::canonical(
        std::path::absolute(request_path)?
            .parent()
            .ok_or(Invalid("missing request directory"))?,
    )?;
    let relative =
        crate::paths::relative_to(&parent, &root).ok_or(Invalid("request outside collection"))?;
    let mut layers = vec![];
    if let Some(scope) = layer(&root, "collection", "opencollection")? {
        layers.push((shown.clone(), scope));
    }
    let mut current = root.clone();
    let mut dir = shown;
    for part in &relative {
        current.push(part);
        dir.push(part);
        if let Some(scope) = layer(&current, "folder", "folder")? {
            layers.push((dir.clone(), scope));
        }
    }
    Ok(layers)
}

#[derive(Default)]
pub(super) struct Environment {
    pub fields: Vec<Field>,
    pub secrets: Vec<String>,
    /// For each secret, how many of `fields` come before it in the file.
    pub secret_slots: Vec<usize>,
    pub parent: Option<String>,
    pub color: Option<String>,
}

/// Read non-secret variables. Resolve a single same-extension sibling parent
/// per layer. Enabled child values and secret declarations shadow parents.
/// Disabled rows are retained, so callers should filter on Field::enabled.
pub fn read_environment(path: &Path) -> Result<Vec<Field>> {
    let layers = environment_layers(path, |_| {})?;
    Ok(merge_layers(layers))
}

/// [`read_environment`] and the names of the secret variables that win
/// after inheritance (names only: no secret value is ever read).
pub fn read_environment_with_secrets(path: &Path) -> Result<(Vec<Field>, Vec<String>)> {
    let layers = environment_layers(path, |_| {})?;
    let secrets = winning_secrets(&layers);
    Ok((merge_layers(layers), secrets))
}

/// Names whose winning declaration is a secret, layer by layer from the
/// outermost parent: an enabled plain row or a secret in a nearer layer
/// replaces the parent's, and a secret beats a plain row in its own layer.
fn winning_secrets(layers: &[Environment]) -> Vec<String> {
    let mut secret: std::collections::BTreeMap<&str, bool> = Default::default();
    for env in layers.iter().rev() {
        for field in env.fields.iter().filter(|f| f.enabled) {
            secret.insert(&field.name, false);
        }
        for name in &env.secrets {
            secret.insert(name, true);
        }
    }
    secret
        .into_iter()
        .filter(|&(_, is)| is)
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// The color of a collection environment file, if it has a usable one.
pub fn read_environment_color(path: &Path) -> Result<Option<String>> {
    let text = read(path)?;
    Ok(match format(path)? {
        Format::Bru => bru::environment(strip_bom(&text), false)?,
        Format::Yaml => yaml::environment(strip_bom(&text), false)?,
    }
    .color)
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
/// environment, like dotenv 16. Last assignment wins. Supports export and
/// multiline quotes. Lines dotenv cannot read are skipped.
pub fn read_dotenv(path: &Path) -> Result<Vec<Field>> {
    parse_dotenv(&read(path)?)
}

/// JavaScript's `\s`, which `String.prototype.trim` also removes.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// A line terminator for JavaScript's multiline `^`, `$` and `.`. Carriage
/// returns were already turned into line feeds.
fn js_line_end(c: char) -> bool {
    matches!(c, '\n' | '\u{2028}' | '\u{2029}')
}

fn skip_space(text: &str, at: usize) -> usize {
    text[at..]
        .find(|c| !js_space(c))
        .map_or(text.len(), |n| at + n)
}

/// dotenv's tail `\s*(?:#.*)?$` at `at`.
fn tail_matches(text: &str, at: usize) -> bool {
    let run = &text[at..];
    let end = skip_space(text, at);
    end == text.len() || run[..end - at].contains(js_line_end) || text[end..].starts_with('#')
}

/// The end of the line that holds `at`: the next terminator or the end.
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find(js_line_end).map_or(text.len(), |n| at + n)
}

/// dotenv's quoted alternative `'(?:\\'|[^'])*'` for the quote at `open`,
/// tried longest first as the regex backtracks: the first unescaped quote,
/// then each escaped one from the last back. Returns the end after the
/// closing quote whose tail matches.
fn close_quote(text: &str, open: usize, quote: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut escaped = Vec::new();
    let mut hard = None;
    let mut i = open + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&quote) {
            escaped.push(i + 1);
            i += 2;
        } else if bytes[i] == quote {
            hard = Some(i);
            break;
        } else {
            i += 1;
        }
    }
    hard.into_iter()
        .chain(escaped.into_iter().rev())
        .map(|close| close + 1)
        .find(|&end| tail_matches(text, end))
}

/// One dotenv `LINE` match whose key starts at `at`: the key, the raw
/// value and the end of the match.
fn dotenv_line(text: &str, at: usize) -> Option<(&str, &str, usize)> {
    let key_at = |at: usize| {
        let len = text[at..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
            .unwrap_or(text.len() - at);
        (len > 0).then_some(at + len)
    };
    let assignment = |key: usize, key_end: usize| {
        // `\s*=\s*?` or `:\s+?`; the lazy space is taken by the value.
        let start = {
            let after = skip_space(text, key_end);
            if text[after..].starts_with('=') {
                after + 1
            } else if text[key_end..].starts_with(':') && text[key_end + 1..].starts_with(js_space)
            {
                let space = text[key_end + 1..].chars().next()?;
                key_end + 1 + space.len_utf8()
            } else {
                return None;
            }
        };
        let quoted = skip_space(text, start);
        let value_end = match text.as_bytes().get(quoted) {
            Some(&q @ (b'\'' | b'"' | b'`')) => close_quote(text, quoted, q),
            _ => None,
        }
        .or_else(|| {
            // `[^#\r\n]+`, which runs to a hash or a line feed.
            let end = text[start..]
                .find(['#', '\n'])
                .map_or(text.len(), |n| start + n);
            (end > start).then_some(end)
        })
        .unwrap_or(start);
        // The tail's greedy `\s*` gives back space until `#` or `$` fits.
        let end = {
            let after = skip_space(text, value_end);
            if text[after..].starts_with('#') {
                line_end(text, after)
            } else if after == text.len() {
                after
            } else {
                text[value_end..after]
                    .rfind(js_line_end)
                    .map_or(after, |n| value_end + n)
            }
        };
        Some((&text[key..key_end], &text[start..value_end], end))
    };
    if let Some(rest) = text[at..].strip_prefix("export") {
        let after = skip_space(text, at + 6);
        if rest.starts_with(js_space) {
            if let Some(found) = key_at(after).and_then(|end| assignment(after, end)) {
                return Some(found);
            }
        }
    }
    key_at(at).and_then(|end| assignment(at, end))
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(js_space)
}

/// A key JavaScript keeps first, in numeric order, in an object.
fn array_index(key: &str) -> Option<u32> {
    let n: u32 = key.parse().ok()?;
    (n != u32::MAX && n.to_string() == key).then_some(n)
}

/// One assignment of dotenv text, in file order: the key, the value as
/// dotenv reads it, and the bytes of the original text from the key's
/// first byte to the raw value's last (an `export ` prefix, the line's
/// indent and a trailing comment lie outside it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotenvEntry {
    pub name: String,
    pub value: String,
    pub span: std::ops::Range<usize>,
}

/// Every assignment dotenv reads in `text`, duplicates included, with
/// where it stands in `text` itself (B20: a value is replaced whole and a
/// `NAME=` inside another value's body is never taken for an assignment).
pub fn dotenv_entries(text: &str) -> Vec<DotenvEntry> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    // `offsets[k]`: the original byte of the normalized byte `k`.
    let mut offsets = Vec::with_capacity(normalized.len() + 1);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        offsets.push(i);
        i += if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            2
        } else {
            1
        };
    }
    offsets.push(text.len());
    let text = normalized.as_str();
    let base = text.as_ptr() as usize;
    let mut entries = Vec::new();
    let mut line = 0;
    while line < text.len() {
        let start = skip_space(text, line);
        if start == text.len() {
            break;
        }
        let next = match dotenv_line(text, start) {
            Some((key, raw, end)) => {
                let value = js_trim(raw);
                let quote = value.chars().next();
                let mut value = match quote {
                    Some(q @ ('\'' | '"' | '`')) if value.len() >= 2 && value.ends_with(q) => {
                        value[1..value.len() - 1].to_owned()
                    }
                    _ => value.to_owned(),
                };
                if quote == Some('"') {
                    value = value.replace("\\n", "\n").replace("\\r", "\r");
                }
                let key_at = key.as_ptr() as usize - base;
                let raw_end = raw.as_ptr() as usize - base + raw.len();
                // A raw value's trailing space belongs to the line, not it.
                let raw_end = raw_end - (raw.len() - raw.trim_end_matches(js_space).len());
                entries.push(DotenvEntry {
                    name: key.to_owned(),
                    value,
                    span: offsets[key_at]..offsets[raw_end.max(key_at + key.len())],
                });
                end
            }
            None => start,
        };
        // The next match starts on a later line.
        line = text[next..].find(js_line_end).map_or(text.len(), |n| {
            let at = next + n;
            at + text[at..].chars().next().map_or(1, char::len_utf8)
        });
    }
    entries
}

/// The variables of dotenv text, as `read_dotenv` reads a file. Like
/// dotenv, this never refuses a text: lines it cannot read are skipped.
pub fn parse_dotenv(text: &str) -> Result<Vec<Field>> {
    let mut fields: Vec<Field> = vec![];
    let mut index: std::collections::HashMap<String, usize> = Default::default();
    for entry in dotenv_entries(text) {
        if entry.name == "__proto__" {
            continue;
        }
        match index.get(&entry.name) {
            Some(&i) => fields[i].value = entry.value,
            None => {
                index.insert(entry.name.clone(), fields.len());
                fields.push(Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: entry.name,
                    value: entry.value,
                    enabled: true,
                });
            }
        }
    }
    // JavaScript objects list array-index keys first, in numeric order.
    fields.sort_by_key(|f| array_index(&f.name).map_or((1, 0), |n| (0, n)));
    Ok(fields)
}
