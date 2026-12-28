//! The variables an editor knows about, with the scope each comes from, for
//! colouring `{{name}}`, the hover card and `{{` completion.
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

/// Bruno's `AUTOCOMPLETE_SCOPES`, in its `VARIABLE_SCOPE_DISPLAY_ORDER`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Scope {
    Global,
    Collection,
    Environment,
    Folder,
    Request,
    Runtime,
    ProcessEnv,
    Dynamic,
}

impl Scope {
    /// Bruno's `SCOPE_LABEL`.
    pub fn label(self) -> &'static str {
        match self {
            Scope::Global => "Global",
            Scope::Collection => "Collection",
            Scope::Environment => "Environment",
            Scope::Folder => "Folder",
            Scope::Request => "Request",
            Scope::Runtime => "Runtime",
            Scope::ProcessEnv => "Process Env",
            Scope::Dynamic => "Dynamic",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    pub value: String,
    pub scope: Scope,
}

/// Every variable that resolves, the most specific scope winning as in
/// Bruno's `getAllVariables`: global, collection, environment, folders,
/// request, then runtime. `process.env` is kept apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub(super) vars: BTreeMap<String, Var>,
    pub(super) process_env: BTreeMap<String, String>,
    /// The selected collection environment, if any.
    environment: Option<String>,
    /// The saved variable each name resolves to for the sensitive field
    /// warning, in Bruno's `getVariableScope` order (request, folders,
    /// environment, collection, global; runtime never counts), and
    /// whether it is a secret environment variable (name only, D10).
    saved: BTreeMap<String, (Scope, bool)>,
    stamp: std::sync::OnceLock<u64>,
    /// Every value by the name interpolation looks it up by.
    flat: std::sync::OnceLock<BTreeMap<String, String>>,
}

/// What a placeholder's name resolves to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found<'a> {
    Var(&'a Var),
    ProcessEnv(&'a str),
    /// `process.env.NAME` with no such name set.
    NoProcessEnv,
    /// A dynamic variable; `true` for the time-based ones.
    Dynamic(bool),
    /// `$name` that is no dynamic variable.
    UnknownDynamic,
    Missing,
}

impl Found<'_> {
    pub fn valid(self) -> bool {
        matches!(
            self,
            Found::Var(_) | Found::ProcessEnv(_) | Found::Dynamic(_)
        )
    }
}

impl Known {
    /// Add `(name, value)` pairs at `scope`, replacing less specific ones.
    pub fn add<'a>(&mut self, scope: Scope, vars: impl IntoIterator<Item = (&'a str, &'a str)>) {
        self.changed();
        let saved = is_saved(scope);
        for (name, value) in vars {
            if name.trim().is_empty() {
                continue;
            }
            if saved {
                // A value kept in a .env file counts as a secret (D37).
                self.saved.insert(
                    name.to_owned(),
                    (scope, crate::sensitive::is_dotenv_reference(value)),
                );
            }
            self.vars.insert(
                name.to_owned(),
                Var {
                    value: value.to_owned(),
                    scope,
                },
            );
        }
    }

    /// Secret variables of a global or collection environment, by name
    /// only: they resolve nothing here, but a sensitive field that names
    /// one is stored safely, as in Bruno's `isSecretEnvironmentVariable`.
    pub fn add_secret_names<'a>(&mut self, scope: Scope, names: impl IntoIterator<Item = &'a str>) {
        for name in names {
            if !name.trim().is_empty() {
                self.saved.insert(name.to_owned(), (scope, true));
            }
        }
    }

    fn changed(&mut self) {
        self.stamp = Default::default();
        self.flat = Default::default();
    }

    /// The `process.env` names and values.
    pub fn set_process_env(&mut self, env: BTreeMap<String, String>) {
        self.changed();
        self.process_env = env;
    }

    /// The selected collection environment's name.
    pub fn set_environment(&mut self, name: Option<String>) {
        self.environment = name;
    }

    /// The `process.env` names and values.
    pub fn process_env(&self) -> &BTreeMap<String, String> {
        &self.process_env
    }

    pub fn environment(&self) -> Option<&str> {
        self.environment.as_deref()
    }

    /// `value` with its placeholders resolved against every variable, as
    /// the hover card shows it (Bruno's `interpolate(value, variables)`).
    pub fn interpolate(&self, value: &str) -> String {
        bruno_http::interpolate(value, self.values())
    }

    /// Every value by the name interpolation looks it up by.
    pub fn values(&self) -> &BTreeMap<String, String> {
        self.flat.get_or_init(|| {
            let mut flat: BTreeMap<String, String> = self
                .process_env
                .iter()
                .map(|(k, v)| (format!("process.env.{k}"), v.clone()))
                .collect();
            for (name, var) in &self.vars {
                flat.insert(name.clone(), var.value.clone());
            }
            flat
        })
    }

    /// Add the enabled, named fields at `scope`.
    pub fn add_fields(&mut self, scope: Scope, fields: &[bruno_files::Field]) {
        self.add(
            scope,
            fields
                .iter()
                .filter(|f| f.enabled)
                .map(|f| (f.name.as_str(), f.value.as_str())),
        );
    }

    /// Resolve a placeholder's inner text as the request's interpolation
    /// does: a `$word` dynamic variable first, then the trimmed name, then
    /// `process.env.NAME`.
    pub fn find(&self, raw: &str) -> Found<'_> {
        if let Some(name) = bruno_http::dynamic::placeholder_name(raw) {
            if bruno_http::dynamic::is_dynamic(name) {
                return Found::Dynamic(bruno_http::dynamic::is_time_based(name));
            }
        }
        let name = raw.trim();
        if let Some(var) = self.vars.get(name) {
            return Found::Var(var);
        }
        if let Some(key) = name.strip_prefix("process.env.") {
            return self
                .process_env
                .get(key)
                .map_or(Found::NoProcessEnv, |value| Found::ProcessEnv(value));
        }
        if name.starts_with('$') {
            return Found::UnknownDynamic;
        }
        Found::Missing
    }

    /// The scope of the saved variable `name` resolves to: none for
    /// runtime, `process.env` and dynamic names, as Bruno's
    /// `resolveSensitiveVariable` skips them, and none for a secret
    /// environment variable (`isSecretEnvironmentVariable`).
    pub fn saved_scope(&self, name: &str) -> Option<Scope> {
        match self.saved.get(name) {
            Some(&(scope, false)) => Some(scope),
            _ => None,
        }
    }

    /// A fingerprint of which names resolve, so coloured text is laid out
    /// again only when that changes.
    /// Computed once; [`Known::add`] and [`Known::set_process_env`] start
    /// it over, and code that fills `vars` or `process_env` directly must
    /// do so before the first call.
    pub fn stamp(&self) -> u64 {
        *self.stamp.get_or_init(|| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            for name in self.vars.keys() {
                name.hash(&mut hasher);
            }
            0xffu8.hash(&mut hasher);
            for name in self.process_env.keys() {
                name.hash(&mut hasher);
            }
            hasher.finish()
        })
    }

    /// Every name completion offers, with its scope, in Bruno's display
    /// order: by scope, then by name; dynamic variables last.
    pub fn hints(&self) -> Vec<(String, Scope)> {
        let mut hints: Vec<(String, Scope)> = self
            .vars
            .iter()
            .map(|(name, var)| (name.clone(), var.scope))
            .chain(
                self.process_env
                    .keys()
                    .map(|key| (format!("process.env.{key}"), Scope::ProcessEnv)),
            )
            .collect();
        hints.extend(
            bruno_http::dynamic::NAMES
                .iter()
                .map(|name| (format!("${name}"), Scope::Dynamic)),
        );
        hints.sort_by(super::marks::hint_order);
        hints
    }
}

/// The scopes `getVariableScope` reads saved variables from.
fn is_saved(scope: Scope) -> bool {
    matches!(
        scope,
        Scope::Global | Scope::Collection | Scope::Environment | Scope::Folder | Scope::Request
    )
}

/// Bruno's `variableNameRegex` (`^[\w-.]*$`).
pub fn valid_name(name: &str) -> bool {
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
