//! Window-free rules of Bruno's environment Import and Export modals: reading
//! Bruno and Postman environment files, the review step's grouping and the
//! names imports land under, and the JSON files an export writes.
use anyhow::{Context, Result};
use bruno_files::{EnvironmentSeed, Field};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// One environment variable as Bruno exports and imports it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
    pub enabled: bool,
    pub secret: bool,
    /// `number`, `boolean` or `object`; empty for a string.
    pub data_type: String,
    pub description: String,
}

impl EnvVar {
    pub fn from_field(field: &Field) -> Self {
        Self {
            name: field.name.clone(),
            value: field.value.clone(),
            enabled: field.enabled,
            secret: false,
            data_type: field.data_type.clone(),
            description: field.description.clone(),
        }
    }

    pub fn secret(name: &str, enabled: bool) -> Self {
        Self {
            name: name.to_owned(),
            enabled,
            secret: true,
            ..Default::default()
        }
    }

    /// Bruno's `buildEnvVariable`: a secret's value is never exported.
    fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), self.name.clone().into());
        let value = if self.secret { "" } else { &self.value };
        map.insert("value".into(), value.into());
        map.insert("type".into(), "text".into());
        map.insert("enabled".into(), self.enabled.into());
        map.insert("secret".into(), self.secret.into());
        if !self.data_type.is_empty() && self.data_type != "string" {
            map.insert("dataType".into(), self.data_type.clone().into());
        }
        if !self.description.is_empty() {
            map.insert("description".into(), self.description.clone().into());
        }
        Value::Object(map)
    }
}

/// An environment read from an import file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportedEnv {
    pub name: String,
    pub variables: Vec<EnvVar>,
    pub color: Option<String>,
    pub parent: Option<String>,
    pub file_name: String,
}

impl ImportedEnv {
    /// What is written to disk. Secret values have no store here, so only
    /// the secret's name is declared.
    pub fn seed(&self) -> EnvironmentSeed {
        let mut seed = EnvironmentSeed {
            color: self.color.clone(),
            parent: self.parent.clone(),
            ..Default::default()
        };
        for var in &self.variables {
            if var.secret {
                if !seed.secrets.iter().any(|(n, _)| *n == var.name) {
                    seed.secrets.push((var.name.clone(), var.enabled));
                }
            } else {
                seed.fields.push(Field {
                    name: var.name.clone(),
                    value: var.value.clone(),
                    enabled: var.enabled,
                    data_type: var.data_type.clone(),
                    description: var.description.clone(),
                });
            }
        }
        seed
    }
}

/// A file or entry that could not be read, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Unreadable {
    pub file_name: String,
    pub error: String,
}

fn unreadable(file_name: &str, error: impl Into<String>) -> Unreadable {
    Unreadable {
        file_name: file_name.to_owned(),
        error: error.into(),
    }
}

/// JavaScript's `String(number)`: the shortest digits that read back, in
/// plain notation from 1e-6 up to 1e21 and in exponent notation outside.
fn js_number(n: f64) -> String {
    if n == 0. {
        return "0".into();
    }
    let sign = if n < 0. { "-" } else { "" };
    // Rust's `{:e}` gives the same shortest digits: `d.ddde±x`.
    let exp_form = format!("{:e}", n.abs());
    let (mantissa, exponent) = exp_form.split_once('e').unwrap_or((&exp_form, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = digits.len() as i32;
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let body = if k <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - k) as usize))
    } else if 0 < point && point <= 21 {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let rest = if k > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        let e = point - 1;
        let e_sign = if e < 0 { "-" } else { "+" };
        format!("{}{rest}e{e_sign}{}", &digits[..1], e.abs())
    };
    format!("{sign}{body}")
}

/// `coerceEnvName`: a non-blank string, or a finite number as text.
fn coerce_name(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => n.as_f64().map(js_number),
        _ => None,
    }
}

/// JavaScript truthiness of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A hex color Bruno can show, as `polished` parses it: exactly `#` and 3,
/// 4, 6 or 8 hex digits, with no padding. Other colors are dropped, as
/// Bruno drops a color it cannot parse.
fn coerce_color(value: &Value) -> Option<String> {
    let color = value.as_str()?;
    if color.trim() != color {
        return None;
    }
    crate::theme::parse_hex(color)?;
    Some(color.to_owned())
}

/// A JSON value as text, as JavaScript would show it in a text field.
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn valid_parent(name: &str) -> Option<String> {
    let name = name.trim();
    crate::fsops::name_error(name)
        .is_none()
        .then(|| name.to_owned())
}

/// `dedupeImportedSecrets`: of secrets sharing a name keep the first one
/// with a value, or the first.
fn dedupe_secrets(vars: Vec<EnvVar>) -> Vec<EnvVar> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for var in vars
        .iter()
        .filter(|v| v.secret && !v.name.trim().is_empty())
    {
        *counts.entry(var.name.trim().to_owned()).or_default() += 1;
    }
    let mut survivors: HashMap<String, usize> = HashMap::new();
    for (index, var) in vars.iter().enumerate() {
        let name = var.name.trim();
        if !var.secret || counts.get(name).is_none_or(|n| *n < 2) {
            continue;
        }
        match survivors.get(name) {
            Some(&kept) if !(vars[kept].value.is_empty() && !var.value.is_empty()) => {}
            _ => {
                survivors.insert(name.to_owned(), index);
            }
        }
    }
    vars.into_iter()
        .enumerate()
        .filter(|(index, var)| {
            let name = var.name.trim();
            !var.secret
                || counts.get(name).is_none_or(|n| *n < 2)
                || survivors.get(name) == Some(index)
        })
        .map(|(_, var)| var)
        .collect()
}

fn bruno_env(env: &Value, file_name: &str) -> Result<ImportedEnv, String> {
    if !env.is_object() {
        return Err("Invalid environment: expected an object".into());
    }
    let name = coerce_name(&env["name"]).ok_or("Invalid environment: missing or invalid name")?;
    let rows = env["variables"]
        .as_array()
        .ok_or("Invalid environment: missing or invalid variables array")?;
    let mut variables = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if !row.is_object() {
            return Err(format!(
                "Invalid variable at index {index}: expected an object"
            ));
        }
        let var_name = row["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .ok_or_else(|| format!("Invalid variable at index {index}: missing or invalid name"))?;
        // `!!obj.secret`.
        let secret = truthy(&row["secret"]);
        variables.push(EnvVar {
            name: var_name.to_owned(),
            value: if secret {
                String::new()
            } else {
                text(&row["value"])
            },
            enabled: row["enabled"] != Value::Bool(false),
            secret,
            data_type: row["dataType"]
                .as_str()
                .filter(|t| matches!(*t, "number" | "boolean" | "object"))
                .unwrap_or_default()
                .to_owned(),
            description: row["description"].as_str().unwrap_or_default().to_owned(),
        });
    }
    const BAD_PARENT: &str = "Invalid environment: extends is not a valid environment name";
    let parent = match &env["extends"] {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(valid_parent(s).ok_or(BAD_PARENT)?),
        // `validatedEnvironmentExtendsFrom` also takes a list of names. An
        // environment here has one parent: the first name is kept.
        Value::Array(names) if !names.is_empty() => {
            let names: Option<Vec<String>> = names
                .iter()
                .map(|n| n.as_str().and_then(valid_parent))
                .collect();
            Some(names.ok_or(BAD_PARENT)?.swap_remove(0))
        }
        _ => return Err(BAD_PARENT.into()),
    };
    Ok(ImportedEnv {
        name,
        variables: dedupe_secrets(variables),
        color: coerce_color(&env["color"]),
        parent,
        file_name: file_name.to_owned(),
    })
}

/// Postman's `description` is a string or `{ content }`.
fn postman_description(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Object(map) => map.get("content").map(text).unwrap_or_default(),
        _ => String::new(),
    }
}

/// `invalidVariableCharacterRegex`: anything but ASCII word characters,
/// `-` and `.` becomes `_`, once per UTF-16 unit as JavaScript replaces it.
fn postman_name(key: &str) -> String {
    let mut out = String::new();
    for c in key.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}

/// An array without Bruno's export info is read as Postman, as Bruno does,
/// and then has no name.
fn postman_env(env: &Value, file_name: &str) -> Result<ImportedEnv, String> {
    let values = match &env["values"] {
        Value::Null => &[][..],
        Value::Array(rows) => rows.as_slice(),
        _ => return Err("Unable to parse the postman environment json file".into()),
    };
    let mut variables = Vec::new();
    for row in values {
        if row["key"].is_null() && row["value"].is_null() {
            continue;
        }
        variables.push(EnvVar {
            name: postman_name(&text(&row["key"])),
            value: text(&row["value"]),
            enabled: row["enabled"] != Value::Bool(false),
            secret: row["type"] == "secret" || row["secret"] == true,
            data_type: String::new(),
            description: postman_description(&row["description"]),
        });
    }
    let name = coerce_name(&env["name"]).ok_or("Invalid environment: missing or invalid name")?;
    Ok(ImportedEnv {
        name,
        variables: dedupe_secrets(variables),
        color: None,
        parent: None,
        file_name: file_name.to_owned(),
    })
}

fn is_bruno_info(value: &Value) -> bool {
    value["info"]["type"] == "bruno-environment"
}

/// `detectEnvironmentFormat`.
fn is_postman(data: &Value) -> bool {
    if is_bruno_info(data) {
        false
    } else if let Some(rows) = data.as_array() {
        !rows.iter().any(is_bruno_info)
    } else {
        truthy(&data["id"]) && truthy(&data["values"])
    }
}

/// Read import files as Bruno's Import environments modal does: only JSON
/// files, Postman or Bruno format, single objects, arrays or the
/// `{ info, environments }` export.
pub fn read_files(files: &[(String, Vec<u8>)]) -> (Vec<ImportedEnv>, Vec<Unreadable>) {
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    for (file_name, bytes) in files {
        if !file_name.to_lowercase().ends_with(".json") {
            invalid.push(unreadable(file_name, "Only JSON files are supported"));
            continue;
        }
        let text = String::from_utf8_lossy(bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let data: Value = match serde_json::from_str(text) {
            Ok(data @ (Value::Object(_) | Value::Array(_))) => data,
            _ => {
                invalid.push(unreadable(file_name, "Unable to parse JSON"));
                continue;
            }
        };
        if is_postman(&data) {
            match postman_env(&data, file_name) {
                Ok(env) => valid.push(env),
                Err(error) => invalid.push(unreadable(file_name, error)),
            }
            continue;
        }
        let entries: Vec<&Value> = match (&data, data["environments"].as_array()) {
            (_, Some(list)) if is_bruno_info(&data) => list.iter().collect(),
            (Value::Array(list), _) => list.iter().collect(),
            _ => vec![&data],
        };
        for entry in entries {
            match bruno_env(entry, file_name) {
                Ok(env) => valid.push(env),
                Err(error) => invalid.push(unreadable(file_name, error)),
            }
        }
    }
    (valid, invalid)
}

/// `normalizeEnvName`.
pub fn normalize(name: &str) -> String {
    name.to_lowercase().trim().to_owned()
}

/// `generateCopyName`: `<name> copy`, then `<name> copy 2` and so on.
pub fn copy_name(base: &str, existing: &[String]) -> String {
    let taken: HashSet<String> = existing.iter().map(|n| normalize(n)).collect();
    let mut name = format!("{base} copy");
    let mut counter = 1;
    while taken.contains(&normalize(&name)) {
        counter += 1;
        name = format!("{base} copy {counter}");
    }
    name
}

/// Whether an import lands as a new environment or meets an existing name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    New,
    Duplicate,
}

/// The status of each importable environment against `existing` names.
pub fn statuses(valid: &[ImportedEnv], existing: &[String]) -> Vec<Status> {
    let taken: HashSet<String> = existing.iter().map(|n| normalize(n)).collect();
    valid
        .iter()
        .map(|env| {
            if taken.contains(&normalize(&env.name)) {
                Status::Duplicate
            } else {
                Status::New
            }
        })
        .collect()
}

/// `orderEnvironmentsByInheritance`: parents before the environments that
/// extend them, among the given indices, otherwise in the given order.
pub fn inheritance_order(envs: &[ImportedEnv], chosen: &[usize]) -> Vec<usize> {
    let mut first: HashMap<&str, usize> = HashMap::new();
    for &i in chosen {
        first.entry(envs[i].name.as_str()).or_insert(i);
    }
    let mut ordered = Vec::new();
    let mut placed = HashSet::new();
    fn place(
        i: usize,
        envs: &[ImportedEnv],
        first: &HashMap<&str, usize>,
        seen: &mut HashSet<usize>,
        placed: &mut HashSet<usize>,
        ordered: &mut Vec<usize>,
    ) {
        if placed.contains(&i) || !seen.insert(i) {
            return;
        }
        if let Some(&parent) = envs[i].parent.as_deref().and_then(|p| first.get(p)) {
            place(parent, envs, first, seen, placed, ordered);
        }
        placed.insert(i);
        ordered.push(i);
    }
    for &i in chosen {
        place(
            i,
            envs,
            &first,
            &mut HashSet::new(),
            &mut placed,
            &mut ordered,
        );
    }
    ordered
}

/// One write of an import.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Create `name` from the environment at `index`.
    Create { index: usize, name: String },
    /// Overwrite the existing environment named `existing`.
    Replace { index: usize, existing: String },
}

/// The writes of an import, as Bruno's `commitEnvironments` plans them:
/// parents first, a duplicate lands as a copy unless Replace was chosen,
/// and an `extends` follows its parent to the name it landed under.
/// Returns each step with the parent to write.
pub fn plan(
    envs: &[ImportedEnv],
    statuses: &[Status],
    chosen: &[usize],
    replace: &HashSet<usize>,
    existing: &[String],
) -> Vec<(Step, Option<String>)> {
    let mut names: Vec<String> = existing.to_vec();
    let mut replaced = HashSet::new();
    let mut landed: HashMap<String, String> = HashMap::new();
    let mut steps = Vec::new();
    for index in inheritance_order(envs, chosen) {
        let env = &envs[index];
        let parent = env
            .parent
            .as_ref()
            .map(|p| landed.get(p).cloned().unwrap_or_else(|| p.clone()));
        let normalized = normalize(&env.name);
        let step = if statuses[index] == Status::Duplicate
            && replace.contains(&index)
            && !replaced.contains(&normalized)
        {
            let Some(target) = existing.iter().find(|n| normalize(n) == normalized) else {
                continue;
            };
            replaced.insert(normalized);
            Step::Replace {
                index,
                existing: target.clone(),
            }
        } else {
            let taken = |name: &str, names: &[String]| {
                names.iter().any(|n| normalize(n) == normalize(name))
            };
            let name = if statuses[index] == Status::Duplicate || taken(&env.name, &names) {
                copy_name(&env.name, &names)
            } else {
                env.name.clone()
            };
            // create-environment sanitizes the name, then makes it unique.
            let mut name = crate::fsops::sanitize_name(&name);
            if taken(&name, &names) {
                name = copy_name(&name, &names);
            }
            names.push(name.clone());
            Step::Create { index, name }
        };
        let name = match &step {
            Step::Create { name, .. } => name.clone(),
            Step::Replace { existing, .. } => existing.clone(),
        };
        landed.entry(env.name.clone()).or_insert(name);
        steps.push((step, parent));
    }
    steps
}

/// An environment to export.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExportEnv {
    pub name: String,
    pub variables: Vec<EnvVar>,
    pub color: Option<String>,
    pub parent: Option<String>,
}

impl ExportEnv {
    fn to_json(&self, info: Option<&Value>) -> Value {
        let mut map = Map::new();
        map.insert("name".into(), self.name.clone().into());
        map.insert(
            "variables".into(),
            self.variables.iter().map(EnvVar::to_json).collect(),
        );
        if let Some(color) = &self.color {
            map.insert("color".into(), color.clone().into());
        }
        if let Some(parent) = &self.parent {
            map.insert("extends".into(), parent.clone().into());
        }
        if let Some(info) = info {
            map.insert("info".into(), info.clone());
        }
        Value::Object(map)
    }
}

/// The Export Format choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// One environment as a single JSON object.
    SingleObject,
    /// All environments in one JSON file.
    SingleFile,
    /// Each environment as its own JSON file in a new folder.
    Folder,
}

/// The format after the selection changed, as Bruno adjusts it.
pub fn adjust_format(format: ExportFormat, selected: usize) -> ExportFormat {
    match format {
        _ if selected <= 1 => ExportFormat::SingleObject,
        ExportFormat::SingleObject => ExportFormat::SingleFile,
        other => other,
    }
}

/// Milliseconds since the epoch as JavaScript's `toISOString`.
pub fn iso8601(time: SystemTime) -> String {
    let ms = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let (secs, millis) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn info(now: &str) -> Value {
    json!({
        "type": "bruno-environment",
        "exportedAt": now,
        "exportedUsing": format!("Bruno Native/v{}", env!("CARGO_PKG_VERSION")),
    })
}

/// A file name from an environment name: anything but ASCII letters,
/// digits, `-` and `_` becomes `_`, once per UTF-16 unit.
pub fn file_base(name: &str) -> String {
    if name.is_empty() {
        return "environment".into();
    }
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}

/// `generateUniqueName`: `base`, `base copy`, `base copy 2` and so on.
fn unique_candidates(base: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(base.to_owned())
        .chain(std::iter::once(format!("{base} copy")))
        .chain((2..).map(move |n| format!("{base} copy {n}")))
        .take(1000)
}

fn write_unique(dir: &Path, base: &str, text: &str) -> Result<PathBuf> {
    for name in unique_candidates(base) {
        let path = dir.join(format!("{name}.json"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e).with_context(|| format!("Could not create {}", path.display()))
            }
        }
    }
    anyhow::bail!("Too many files named \"{base}\"")
}

fn mkdir_unique(dir: &Path, base: &str) -> Result<PathBuf> {
    for name in unique_candidates(base) {
        let path = dir.join(&name);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e).with_context(|| format!("Could not create {}", path.display()))
            }
        }
    }
    anyhow::bail!("Too many folders named \"{base}\"")
}

fn pretty(value: &Value) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}

/// Write the export into the existing directory `dir`, never replacing a
/// file. `kind` is `collection` or `global`. Returns what was created.
pub fn export(
    dir: &Path,
    envs: &[ExportEnv],
    format: ExportFormat,
    kind: &str,
    now: &str,
) -> Result<PathBuf> {
    anyhow::ensure!(
        dir.is_absolute(),
        "Export path must be an absolute directory path"
    );
    anyhow::ensure!(
        dir.is_dir(),
        "Export path: {} is not an existing directory",
        dir.display()
    );
    let info = info(now);
    match format {
        ExportFormat::Folder => {
            let folder = mkdir_unique(dir, &format!("bruno-{kind}-environments"))?;
            for env in envs {
                write_unique(
                    &folder,
                    &file_base(&env.name),
                    &pretty(&env.to_json(Some(&info)))?,
                )?;
            }
            Ok(folder)
        }
        ExportFormat::SingleFile => {
            let data = json!({
                "info": info,
                "environments": envs.iter().map(|e| e.to_json(None)).collect::<Vec<_>>(),
            });
            write_unique(dir, &format!("bruno-{kind}-environments"), &pretty(&data)?)
        }
        ExportFormat::SingleObject => {
            anyhow::ensure!(
                envs.len() == 1,
                "Single object export requires exactly one environment"
            );
            let env = &envs[0];
            write_unique(
                dir,
                &file_base(&env.name),
                &pretty(&env.to_json(Some(&info)))?,
            )
        }
    }
}

/// `getInheritedEnvironments`: the chain an environment extends, root
/// first, and the name of a missing parent.
fn inherited(envs: &[(String, Option<String>)], index: usize) -> (Vec<usize>, Option<String>) {
    let mut chain = Vec::new();
    let mut walked = vec![envs[index].0.clone()];
    let mut current = index;
    while let Some(parent) = &envs[current].1 {
        let Some(found) = envs.iter().position(|(name, _)| name == parent) else {
            chain.reverse();
            return (chain, Some(parent.clone()));
        };
        if walked.contains(&envs[found].0) {
            break;
        }
        walked.push(envs[found].0.clone());
        chain.push(found);
        current = found;
    }
    chain.reverse();
    (chain, None)
}

/// The environments an export lists: all of them, or with a preselection
/// those and what they inherit from.
pub fn export_visible(envs: &[(String, Option<String>)], preselected: &[usize]) -> Vec<usize> {
    if preselected.is_empty() {
        return (0..envs.len()).collect();
    }
    let mut visible = HashSet::new();
    for &i in preselected {
        visible.insert(i);
        visible.extend(inherited(envs, i).0);
    }
    (0..envs.len()).filter(|i| visible.contains(i)).collect()
}

/// For each selected environment, the names it inherits from that are not
/// selected, a missing parent first. Bruno warns "inherits …".
pub fn unselected_parents(
    envs: &[(String, Option<String>)],
    selected: &[bool],
) -> Vec<Vec<String>> {
    (0..envs.len())
        .map(|i| {
            if !selected[i] {
                return Vec::new();
            }
            let (chain, missing) = inherited(envs, i);
            missing
                .into_iter()
                .chain(
                    chain
                        .into_iter()
                        .filter(|&p| !selected[p])
                        .map(|p| envs[p].0.clone()),
                )
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
        list.iter()
            .map(|(n, t)| (n.to_string(), t.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn reads_bruno_single_array_and_export_formats() {
        let (valid, invalid) = read_files(&files(&[
            (
                "one.json",
                r##"{"name":"Local","variables":[{"name":"host","value":"x","enabled":false},
                {"name":"n","value":5,"dataType":"number"},
                {"name":"token","value":"s3","secret":true}],"color":"#CE4F3B","extends":"Base"}"##,
            ),
            ("arr.json", r#"[{"name":"A","variables":[]}]"#),
            (
                "all.json",
                r#"{"info":{"type":"bruno-environment"},"environments":[{"name":2,"variables":[],"color":"red"}]}"#,
            ),
            ("bad.json", "{oops"),
            ("env.yml", "name: x"),
        ]));
        assert_eq!(valid.len(), 2);
        let local = &valid[0];
        assert_eq!(local.parent.as_deref(), Some("Base"));
        assert_eq!(local.color.as_deref(), Some("#CE4F3B"));
        assert!(!local.variables[0].enabled);
        assert_eq!(local.variables[1].value, "5");
        assert_eq!(local.variables[1].data_type, "number");
        assert!(local.variables[2].secret);
        assert_eq!(local.variables[2].value, "");
        assert_eq!(valid[1].name, "2");
        assert_eq!(valid[1].color, None);
        let errors: Vec<_> = invalid.iter().map(|u| u.error.as_str()).collect();
        assert_eq!(
            errors,
            [
                "Invalid environment: missing or invalid name",
                "Unable to parse JSON",
                "Only JSON files are supported"
            ]
        );
        let seed = local.seed();
        assert_eq!(seed.fields.len(), 2);
        assert_eq!(seed.secrets, [("token".to_string(), true)]);
    }

    #[test]
    fn reads_postman_environments() {
        let (valid, invalid) = read_files(&files(&[
            (
                "pm.json",
                r#"{"id":"1","name":"PM","values":[{"key":"base url","value":"u","enabled":true},
                {"key":"s","value":"v","type":"secret"},{"key":"s","value":"","type":"secret"},
                {"key":null,"value":null},{"key":"off","value":1,"enabled":false,
                "description":{"content":"d"}}]}"#,
            ),
            ("noname.json", r#"{"id":"1","values":[]}"#),
        ]));
        assert_eq!(invalid.len(), 1);
        let vars = &valid[0].variables;
        let names: Vec<_> = vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["base_url", "s", "off"]);
        assert_eq!(vars[1].value, "v");
        assert_eq!(vars[2].value, "1");
        assert_eq!(vars[2].description, "d");
        assert!(!vars[2].enabled);
    }

    #[test]
    fn invalid_variables_and_extends_are_reported() {
        let (_, invalid) = read_files(&files(&[
            ("a.json", r#"{"name":"A","variables":[{"value":1}]}"#),
            ("b.json", r#"{"name":"B"}"#),
            ("c.json", r#"{"name":"C","variables":[],"extends":"a/b"}"#),
        ]));
        let errors: Vec<_> = invalid.iter().map(|u| u.error.as_str()).collect();
        assert_eq!(
            errors,
            [
                "Invalid variable at index 0: missing or invalid name",
                "Invalid environment: missing or invalid variables array",
                "Invalid environment: extends is not a valid environment name"
            ]
        );
    }

    fn env(name: &str, parent: Option<&str>) -> ImportedEnv {
        ImportedEnv {
            name: name.into(),
            parent: parent.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn plan_orders_parents_copies_and_replaces() {
        let envs = vec![
            env("child", Some("Base")),
            env("Base", None),
            env("local", None),
            env("local", None),
            env("Other", None),
        ];
        let existing = vec!["base".to_string(), "Local".to_string()];
        let statuses = statuses(&envs, &existing);
        assert_eq!(
            statuses,
            [
                Status::New,
                Status::Duplicate,
                Status::Duplicate,
                Status::Duplicate,
                Status::New
            ]
        );
        let replace: HashSet<usize> = [2, 3].into();
        let steps = plan(&envs, &statuses, &[0, 1, 2, 3], &replace, &existing);
        assert_eq!(
            steps,
            [
                (
                    Step::Create {
                        index: 1,
                        name: "Base copy".into()
                    },
                    None
                ),
                (
                    Step::Create {
                        index: 0,
                        name: "child".into()
                    },
                    Some("Base copy".into())
                ),
                (
                    Step::Replace {
                        index: 2,
                        existing: "Local".into()
                    },
                    None
                ),
                (
                    Step::Create {
                        index: 3,
                        name: "local copy".into()
                    },
                    None
                ),
            ]
        );
        assert_eq!(
            copy_name("a", &["A copy".into(), "a copy 2".into()]),
            "a copy 3"
        );
    }

    #[test]
    fn export_writes_bruno_json_without_replacing() {
        let dir = tempfile::tempdir().unwrap();
        let envs = vec![
            ExportEnv {
                name: "Local Dev".into(),
                variables: vec![
                    EnvVar {
                        name: "n".into(),
                        value: "1".into(),
                        enabled: true,
                        data_type: "number".into(),
                        ..Default::default()
                    },
                    EnvVar::secret("token", false),
                ],
                color: Some("#CE4F3B".into()),
                parent: Some("Base".into()),
            },
            ExportEnv {
                name: "Base".into(),
                ..Default::default()
            },
        ];
        let now = "2026-12-17T00:00:00.000Z";
        let one = export(
            dir.path(),
            &envs[..1],
            ExportFormat::SingleObject,
            "collection",
            now,
        )
        .unwrap();
        assert_eq!(one.file_name().unwrap(), "Local_Dev.json");
        let data: Value = serde_json::from_str(&fs::read_to_string(&one).unwrap()).unwrap();
        assert_eq!(data["extends"], "Base");
        assert_eq!(data["info"]["type"], "bruno-environment");
        assert_eq!(
            data["variables"][0],
            json!({"name":"n","value":"1","type":"text","enabled":true,"secret":false,"dataType":"number"})
        );
        assert_eq!(data["variables"][1]["value"], "");
        let again = export(
            dir.path(),
            &envs[..1],
            ExportFormat::SingleObject,
            "collection",
            now,
        )
        .unwrap();
        assert_eq!(again.file_name().unwrap(), "Local_Dev copy.json");
        let all = export(dir.path(), &envs, ExportFormat::SingleFile, "global", now).unwrap();
        assert_eq!(all.file_name().unwrap(), "bruno-global-environments.json");
        let data: Value = serde_json::from_str(&fs::read_to_string(&all).unwrap()).unwrap();
        assert_eq!(data["environments"][1]["name"], "Base");
        assert!(data["environments"][0]["info"].is_null());
        let folder = export(dir.path(), &envs, ExportFormat::Folder, "collection", now).unwrap();
        assert!(folder.join("Base.json").is_file());
        // The files read back as an import.
        let (valid, invalid) = read_files(&[(
            "x.json".into(),
            fs::read(dir.path().join("bruno-global-environments.json")).unwrap(),
        )]);
        assert!(invalid.is_empty());
        assert_eq!(valid.len(), 2);
        assert!(export(
            Path::new("rel"),
            &envs,
            ExportFormat::Folder,
            "collection",
            now
        )
        .is_err());
    }

    #[test]
    fn export_selection_rules() {
        let envs = vec![
            ("a".to_string(), None),
            ("b".to_string(), Some("a".to_string())),
            ("c".to_string(), Some("b".to_string())),
            ("d".to_string(), Some("gone".to_string())),
        ];
        assert_eq!(export_visible(&envs, &[2]), [0, 1, 2]);
        assert_eq!(export_visible(&envs, &[]), [0, 1, 2, 3]);
        let notes = unselected_parents(&envs, &[false, true, true, true]);
        assert_eq!(notes[2], ["a"]);
        assert_eq!(notes[1], ["a"]);
        assert_eq!(notes[3], ["gone"]);
        assert!(notes[0].is_empty());
        assert_eq!(
            adjust_format(ExportFormat::Folder, 1),
            ExportFormat::SingleObject
        );
        assert_eq!(
            adjust_format(ExportFormat::SingleObject, 2),
            ExportFormat::SingleFile
        );
        assert_eq!(adjust_format(ExportFormat::Folder, 3), ExportFormat::Folder);
        assert_eq!(file_base("é/x"), "__x");
    }

    #[test]
    fn iso_dates() {
        use std::time::Duration;
        assert_eq!(iso8601(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        let t = UNIX_EPOCH + Duration::from_millis(1_798_000_000_123);
        assert_eq!(iso8601(t), "2026-12-23T04:26:40.123Z");
    }
}

#[cfg(test)]
#[path = "envio_qa_tests.rs"]
mod qa_tests;
