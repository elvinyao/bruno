//! Bruno's Variables sidebar (`components/VariablesSidebar`): every
//! variable a request or folder can resolve, grouped by the scope it comes
//! from, and the variables the request uses.
//!
//! The model here is plain data built from what the app read; `ui` draws
//! it and `write` changes a variable where it is defined.
pub mod ui;
pub mod write;

#[cfg(test)]
mod tests;

use bruno_files::{Field, Request, Scope};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

/// Bruno's `SCOPES`, in its section order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Undefined,
    Runtime,
    Request,
    Folder,
    Environment,
    Collection,
    Global,
    ProcessEnv,
}

impl Kind {
    /// Bruno's `SCOPE_TITLES`.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Undefined => "Not defined",
            Kind::Runtime => "Runtime Variable",
            Kind::Request => "Request Variable",
            Kind::Folder => "Folder Variable",
            Kind::Environment => "Collection Environment",
            Kind::Collection => "Collection Variable",
            Kind::Global => "Global Environment",
            Kind::ProcessEnv => "Process Env (.env)",
        }
    }

    /// The section key Bruno persists collapse state and column widths by.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Undefined => "undefined",
            Kind::Runtime => "runtime",
            Kind::Request => "request",
            Kind::Folder => "folder",
            Kind::Environment => "environment",
            Kind::Collection => "collection",
            Kind::Global => "global",
            Kind::ProcessEnv => "process.env",
        }
    }

    /// Bruno's `EDITABLE_SCOPES`.
    pub fn editable(self) -> bool {
        matches!(
            self,
            Kind::Runtime
                | Kind::Request
                | Kind::Folder
                | Kind::Environment
                | Kind::Collection
                | Kind::Global
        )
    }

    /// Whether the section title opens where the variables are defined
    /// (Bruno's `NAVIGATION_SCOPE_INFO`).
    pub fn navigable(self) -> bool {
        matches!(
            self,
            Kind::Request | Kind::Folder | Kind::Environment | Kind::Collection | Kind::Global
        )
    }
}

/// Where a section's variables are defined.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    None,
    /// The request of the active tab (its file, if saved).
    Request(Option<PathBuf>),
    /// A folder, by its directory.
    Folder(PathBuf),
    /// The active collection environment, by file name.
    Environment(String),
    Collection,
    /// The active global environment, by file name.
    Global(String),
}

/// A section's scope pill: a folder name, or an environment with its color.
#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    pub label: String,
    pub color: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    /// The name a `{{reference}}` uses: `process.env.` + name for .env rows.
    pub reference: String,
    /// The stored text (Bruno's `rawValue`).
    pub raw: String,
    /// What the row shows: the stored text, or, in "Used in request", a
    /// value that holds references with them resolved.
    pub value: String,
    pub data_type: String,
    pub secret: bool,
    pub read_only: bool,
    /// A post-response variable of the request (read-only).
    pub post_response: bool,
    /// For a secret environment row: the port keeps no secret values (D10).
    pub no_value: bool,
}

impl Row {
    fn stored(field: &Field) -> Self {
        Self {
            name: field.name.clone(),
            reference: field.name.clone(),
            raw: field.value.clone(),
            value: field.value.clone(),
            data_type: if field.data_type.is_empty() {
                "string".into()
            } else {
                field.data_type.clone()
            },
            secret: false,
            read_only: false,
            post_response: false,
            no_value: false,
        }
    }

    fn mapped(name: &str, value: &str, secret: bool, prefix: &str) -> Self {
        Self {
            name: name.to_owned(),
            reference: format!("{prefix}{name}"),
            raw: value.to_owned(),
            value: value.to_owned(),
            data_type: data_type_of(value).into(),
            secret,
            read_only: false,
            post_response: false,
            no_value: false,
        }
    }

    /// Whether the value is a JSON object or array (Bruno's
    /// `isObjectOrArray` after `parseValueByDataType`).
    pub fn is_object(&self) -> bool {
        self.data_type == "object" && is_json_container(&self.value)
    }
}

fn is_json_container(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text.trim())
        .is_ok_and(|v| v.is_object() || v.is_array())
}

/// `getDataTypeFromValue` for a runtime or .env string.
fn data_type_of(_value: &str) -> &'static str {
    "string"
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Bruno's section key: the scope, or `folder:<dir>` per folder.
    pub key: String,
    pub kind: Kind,
    pub pill: Option<Pill>,
    pub owner: Owner,
    pub rows: Vec<Row>,
}

impl Section {
    fn new(kind: Kind, rows: Vec<Row>) -> Self {
        Self {
            key: kind.key().into(),
            kind,
            pill: None,
            owner: Owner::None,
            rows,
        }
    }

    pub fn title(&self) -> &'static str {
        self.kind.title()
    }

    pub fn editable(&self) -> bool {
        self.kind.editable()
    }
}

/// A collection or global environment as the sidebar lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvLayer {
    pub file: String,
    pub color: Option<String>,
    /// Its own variables, in file order.
    pub own: Vec<Field>,
    /// Its own enabled secret names (no values, D10).
    pub secrets: Vec<String>,
    /// Variables inherited from parent environments, and whether each is
    /// a secret.
    pub inherited: Vec<(Field, bool)>,
}

impl EnvLayer {
    pub fn name(&self) -> &str {
        crate::envmodel::stem(&self.file)
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut push = |row: Row, rows: &mut Vec<Row>| match seen.get(&row.name) {
            // Bruno's `winningVariables`: a secret beats a plain row of the
            // same name; otherwise the first one stands.
            Some(&at) if row.secret && !rows[at].secret => rows[at] = row,
            Some(_) => {}
            None => {
                seen.insert(row.name.clone(), rows.len());
                rows.push(row);
            }
        };
        for field in self.own.iter().filter(|f| f.enabled && !f.name.is_empty()) {
            push(Row::stored(field), &mut rows);
        }
        for name in &self.secrets {
            let mut row = Row::mapped(name, "", true, "");
            row.no_value = true;
            push(row, &mut rows);
        }
        for (field, secret) in self.inherited.iter().filter(|(f, _)| f.enabled) {
            let mut row = Row::stored(field);
            row.secret = *secret;
            row.no_value = *secret;
            if *secret {
                row.raw.clear();
                row.value.clear();
            }
            row.read_only = true;
            push(row, &mut rows);
        }
        rows
    }
}

/// A folder around the request, innermost first.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderLayer {
    pub dir: PathBuf,
    pub name: String,
    pub scope: Scope,
}

/// What the sidebar reads from disk, off the UI thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    /// Folders around the request or folder, innermost first; for a
    /// folder's own settings, that folder comes first.
    pub folders: Vec<FolderLayer>,
    pub collection: Scope,
    pub environment: Option<EnvLayer>,
    pub global: Option<EnvLayer>,
    pub process_env: BTreeMap<String, String>,
}

/// The request the sidebar looks at, from its tab as edited.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestLayer {
    pub path: Option<PathBuf>,
    pub request: Request,
}

/// Everything the sections are built from.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub runtime: BTreeMap<String, String>,
    pub request: Option<RequestLayer>,
    pub disk: Disk,
}

/// Bruno's `getSidebarSections`: every variable the request or folder can
/// resolve, grouped by scope from highest to lowest precedence; empty
/// sections are left out.
pub fn all_sections(inputs: &Inputs) -> Vec<Section> {
    let mut sections = vec![Section::new(
        Kind::Runtime,
        inputs
            .runtime
            .iter()
            .filter(|(name, _)| !name.starts_with("process.env."))
            .map(|(name, value)| Row::mapped(name, value, false, ""))
            .collect(),
    )];
    if let Some(request) = &inputs.request {
        let mut rows: Vec<Row> = enabled(&request.request.vars).map(Row::stored).collect();
        rows.extend(enabled(&request.request.post_vars).map(|field| {
            let mut row = Row::stored(field);
            row.read_only = true;
            row.post_response = true;
            row
        }));
        let mut section = Section::new(Kind::Request, rows);
        section.owner = Owner::Request(request.path.clone());
        sections.push(section);
    }
    for folder in &inputs.disk.folders {
        let mut section = Section::new(
            Kind::Folder,
            enabled(&folder.scope.vars).map(Row::stored).collect(),
        );
        section.key = format!("folder:{}", folder.dir.display());
        section.owner = Owner::Folder(folder.dir.clone());
        section.pill = Some(Pill {
            label: folder.name.clone(),
            color: None,
        });
        sections.push(section);
    }
    if let Some(env) = &inputs.disk.environment {
        let mut section = Section::new(Kind::Environment, env.rows());
        section.owner = Owner::Environment(env.file.clone());
        section.pill = Some(Pill {
            label: env.name().into(),
            color: env.color.clone(),
        });
        sections.push(section);
    }
    let mut collection = Section::new(
        Kind::Collection,
        enabled(&inputs.disk.collection.vars)
            .map(Row::stored)
            .collect(),
    );
    collection.owner = Owner::Collection;
    sections.push(collection);
    if let Some(env) = &inputs.disk.global {
        let mut section = Section::new(Kind::Global, env.rows());
        section.owner = Owner::Global(env.file.clone());
        section.pill = Some(Pill {
            label: env.name().into(),
            color: env.color.clone(),
        });
        sections.push(section);
    }
    sections.push(Section::new(
        Kind::ProcessEnv,
        inputs
            .disk
            .process_env
            .iter()
            .map(|(name, value)| Row::mapped(name, value, true, "process.env."))
            .collect(),
    ));
    sections.retain(|s| !s.rows.is_empty());
    sections
}

fn enabled(fields: &[Field]) -> impl Iterator<Item = &Field> {
    fields.iter().filter(|f| f.enabled && !f.name.is_empty())
}

/// Bruno's `extractSensitiveVarNames`: the trimmed, non-empty names of
/// every `{{name}}` (`/\{\{([^}]+)\}\}/g`).
pub fn reference_names(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = value;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        match after.find('}') {
            Some(close) if close > 0 && after[close..].starts_with("}}") => {
                let name = after[..close].trim();
                if !name.is_empty() {
                    names.push(name.to_owned());
                }
                rest = &after[close + 2..];
            }
            _ => rest = &rest[open + 1..],
        }
    }
    names
}

/// Bruno's `holdsVariableReference` (`/\{\{([^}]+)\}\}/`).
pub fn holds_reference(value: &str) -> bool {
    let mut rest = value;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        if let Some(close) = after.find('}') {
            if close > 0 && after[close..].starts_with("}}") {
                return true;
            }
        }
        rest = &rest[open + 1..];
    }
    false
}

fn collect_fields(fields: &[Field], found: &mut Vec<String>) {
    for field in fields.iter().filter(|f| f.enabled) {
        found.extend(reference_names(&field.name));
        found.extend(reference_names(&field.value));
    }
}

/// The authentication a request sends: its own, or the nearest folder's
/// or the collection's when it inherits (Bruno's `resolveInheritedAuth`).
fn resolved_auth<'a>(request: &'a Request, disk: &'a Disk) -> &'a [Field] {
    if request.auth_type != "inherit" {
        return &request.auth;
    }
    for folder in &disk.folders {
        if folder.scope.auth_type != "inherit" && !folder.scope.auth_type.is_empty() {
            return &folder.scope.auth;
        }
    }
    &disk.collection.auth
}

/// Bruno's `getRequestReferences`: the names a request's URL, params,
/// headers (with the collection's and folders'), body, auth, assertions
/// and variables use, and the names of its own variables.
pub fn request_references(request: &Request, disk: &Disk) -> Vec<String> {
    let mut found = Vec::new();
    found.extend(reference_names(&request.url));
    collect_fields(&request.params, &mut found);
    collect_fields(&request.path_params, &mut found);
    // mergeHeaders: collection, then folders outermost first, then the
    // request's own.
    collect_fields(&disk.collection.headers, &mut found);
    for folder in disk.folders.iter().rev() {
        collect_fields(&folder.scope.headers, &mut found);
    }
    collect_fields(&request.headers, &mut found);
    match request.body_type.as_str() {
        "formUrlEncoded" => collect_fields(&request.form, &mut found),
        "multipartForm" => {
            for field in request.multipart.iter().filter(|f| f.enabled) {
                found.extend(reference_names(&field.name));
                if let bruno_files::MultipartValue::Text(text) = &field.value {
                    found.extend(reference_names(text));
                }
            }
        }
        "graphql" => {
            found.extend(reference_names(&request.graphql.query));
            found.extend(reference_names(&request.graphql.variables));
        }
        "none" => {}
        _ => found.extend(reference_names(&request.body)),
    }
    for field in resolved_auth(request, disk) {
        found.extend(reference_names(&field.value));
    }
    collect_fields(&request.assertions, &mut found);
    for vars in [&request.vars, &request.post_vars] {
        found.extend(enabled(vars).map(|f| f.name.clone()));
        collect_fields(vars, &mut found);
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|name| !name.starts_with('?') && seen.insert(name.clone()));
    found
}

fn is_dynamic(name: &str) -> bool {
    name.strip_prefix('$')
        .is_some_and(|rest| !rest.starts_with("oauth2.") && bruno_http::dynamic::is_dynamic(rest))
}

/// The row a name resolves to: the first section holding it, and there the
/// last editable match, else the first (Bruno's `findWinningRow`).
fn winning(sections: &[Section], name: &str) -> Option<(usize, usize)> {
    let find = |pre_only: bool| {
        sections.iter().enumerate().find_map(|(s, section)| {
            let matches: Vec<usize> = section
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.reference == name && !(pre_only && row.post_response))
                .map(|(i, _)| i)
                .collect();
            let row = matches
                .iter()
                .rev()
                .find(|&&i| !section.rows[i].read_only)
                .or(matches.first())?;
            Some((s, *row))
        })
    };
    find(true).or_else(|| find(false))
}

/// Bruno's `getUsedSections`: the variables the request references, each
/// in the section its value resolves from, with references inside a used
/// value counted too; names that resolve nowhere lead in "Not defined".
pub fn used_sections(
    sections: &[Section],
    references: &[String],
    interpolate: &dyn Fn(&str) -> String,
) -> Vec<Section> {
    struct Walk<'a> {
        sections: &'a [Section],
        interpolate: &'a dyn Fn(&str) -> String,
        by_section: BTreeMap<usize, Vec<Row>>,
        undefined: Vec<Row>,
        /// Each name met, with where its used row went.
        seen: HashMap<String, Option<(usize, usize)>>,
    }
    impl Walk<'_> {
        fn add(&mut self, name: &str, ancestors: &[String]) -> Option<(usize, usize)> {
            if let Some(found) = self.seen.get(name) {
                return *found;
            }
            if is_dynamic(name) {
                return None;
            }
            self.seen.insert(name.to_owned(), None);
            let Some((s, r)) = winning(self.sections, name) else {
                self.undefined.push(Row {
                    name: name.to_owned(),
                    reference: name.to_owned(),
                    raw: String::new(),
                    value: String::new(),
                    data_type: "string".into(),
                    secret: false,
                    read_only: false,
                    post_response: false,
                    no_value: false,
                });
                return None;
            };
            let mut row = self.sections[s].rows[r].clone();
            if holds_reference(&row.value) {
                row.value = (self.interpolate)(&row.value);
            }
            let raw = row.raw.clone();
            let rows = self.by_section.entry(s).or_default();
            rows.push(row);
            let at = (s, rows.len() - 1);
            self.seen.insert(name.to_owned(), Some(at));
            if !ancestors.iter().any(|a| a == name) {
                let mut path = ancestors.to_vec();
                path.push(name.to_owned());
                for child in reference_names(&raw) {
                    if let Some((cs, cr)) = self.add(&child, &path) {
                        if self.by_section[&cs][cr].secret {
                            if let Some(rows) = self.by_section.get_mut(&at.0) {
                                rows[at.1].secret = true;
                            }
                        }
                    }
                }
            }
            Some(at)
        }
    }
    let mut walk = Walk {
        sections,
        interpolate,
        by_section: BTreeMap::new(),
        undefined: Vec::new(),
        seen: HashMap::new(),
    };
    for name in references {
        walk.add(name, &[]);
    }
    let mut used: Vec<Section> = Vec::new();
    if !walk.undefined.is_empty() {
        used.push(Section::new(Kind::Undefined, walk.undefined));
    }
    for (s, rows) in walk.by_section {
        let mut section = sections[s].clone();
        section.rows = rows;
        used.push(section);
    }
    used
}

/// Bruno's `countRows`.
pub fn count_rows(sections: &[Section]) -> usize {
    sections.iter().map(|s| s.rows.len()).sum()
}

/// Where Bruno's "Add to" puts a new variable (`VARIABLE_ADD_SCOPES`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AddScope {
    Request,
    Folder,
    Collection,
    Environment,
    Global,
}

impl AddScope {
    pub fn kind(self) -> Kind {
        match self {
            AddScope::Request => Kind::Request,
            AddScope::Folder => Kind::Folder,
            AddScope::Collection => Kind::Collection,
            AddScope::Environment => Kind::Environment,
            AddScope::Global => Kind::Global,
        }
    }
}

/// One choice of Bruno's `getAvailableAddToScopes`.
#[derive(Clone, Debug, PartialEq)]
pub struct AddTarget {
    pub scope: AddScope,
    pub label: String,
    pub enabled: bool,
}

/// What the "Add to" choices are built from.
#[derive(Clone, Debug, Default)]
pub struct AddContext {
    pub environment: Option<String>,
    pub global: Option<String>,
    /// The request is a request (not a folder or nothing).
    pub request: bool,
    /// The folder a new folder variable goes to, and whether it is the
    /// folder being edited (its own settings) rather than a parent.
    pub folder: Option<(String, bool)>,
    /// There is a collection (false in the global environments table).
    pub collection: bool,
}

/// Bruno's `getAvailableAddToScopes` in `SCOPE_CONFIG` order.
pub fn add_targets(context: &AddContext) -> Vec<AddTarget> {
    let mut targets = vec![AddTarget {
        scope: AddScope::Global,
        label: match &context.global {
            Some(name) => format!("Global Environment ({name})"),
            None => "Global Environment".into(),
        },
        enabled: context.global.is_some(),
    }];
    if context.collection {
        targets.push(AddTarget {
            scope: AddScope::Environment,
            label: match &context.environment {
                Some(name) => format!("Collection Environment ({name})"),
                None => "Collection Environment".into(),
            },
            enabled: context.environment.is_some(),
        });
        targets.push(AddTarget {
            scope: AddScope::Collection,
            label: "Collection Variable".into(),
            enabled: true,
        });
    }
    if context.request {
        targets.push(AddTarget {
            scope: AddScope::Request,
            label: "Request Variable".into(),
            enabled: true,
        });
    }
    if let Some((name, own)) = &context.folder {
        targets.push(AddTarget {
            scope: AddScope::Folder,
            label: if *own {
                "Folder".into()
            } else {
                format!("Parent Folder ({name})")
            },
            enabled: true,
        });
    }
    targets
}

/// The sidebar's order of "Add to" choices (`ADD_TO_SCOPE_ORDER`).
pub fn sidebar_order(mut targets: Vec<AddTarget>) -> Vec<AddTarget> {
    let order = [
        AddScope::Request,
        AddScope::Folder,
        AddScope::Collection,
        AddScope::Environment,
        AddScope::Global,
    ];
    targets.sort_by_key(|t| order.iter().position(|s| *s == t.scope));
    targets
}

/// `inferDataTypeFromText`: what a typed value looks like as JSON; a
/// number that would not read back the same (`007`, `1e3`) stays a string.
pub fn infer_data_type(text: &str) -> &'static str {
    let trimmed = text.trim();
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(serde_json::Value::Bool(_)) => "boolean",
        Ok(serde_json::Value::Object(_) | serde_json::Value::Array(_)) => "object",
        Ok(serde_json::Value::Number(n)) => {
            let shown = n.as_f64().map(crate::vartype::js_number);
            if shown.as_deref() == Some(trimmed) {
                "number"
            } else {
                "string"
            }
        }
        _ => "string",
    }
}

/// How a value shows in a cell: masked secrets as `********`; a value that
/// holds a reference as it is; anything else as `JSON.stringify` of the
/// typed value (Bruno's `valueToEditorText`).
pub fn cell_text(row: &Row, masked: bool) -> String {
    if masked {
        return "********".into();
    }
    if row.is_object() {
        return serde_json::from_str::<serde_json::Value>(row.value.trim())
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or_else(|| row.value.clone());
    }
    if holds_reference(&row.value) {
        return row.value.clone();
    }
    match crate::vartype::held_value(&row.value, &row.data_type) {
        serde_json::Value::Number(n) => n
            .as_f64()
            .map_or_else(|| n.to_string(), crate::vartype::js_number),
        held => serde_json::to_string(&held).unwrap_or_else(|_| row.value.clone()),
    }
}

/// What the copy button copies (`toDisplayString`): strings as they are,
/// objects as JSON.
pub fn copy_text(row: &Row) -> String {
    if row.is_object() {
        return serde_json::from_str::<serde_json::Value>(row.value.trim())
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or_else(|| row.value.clone());
    }
    row.value.clone()
}
