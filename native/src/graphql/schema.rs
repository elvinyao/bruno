//! A GraphQL schema for the Docs explorer, built like graphql-js's
//! `buildClientSchema` (introspection JSON) or `buildSchema` (SDL).
use anyhow::{bail, ensure, Context, Result};
use graphql_parser::schema as ast;
use serde_json::Value;
use std::collections::HashMap;

pub const INTROSPECTION: &str = r#"query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types { ...FullType }
  }
}
fragment FullType on __Type {
  kind name description
  fields(includeDeprecated: true) {
    name description
    args { ...InputValue }
    type { ...TypeRef }
    isDeprecated deprecationReason
  }
  inputFields { ...InputValue }
  interfaces { ...TypeRef }
  enumValues(includeDeprecated: true) {
    name description isDeprecated deprecationReason
  }
  possibleTypes { ...TypeRef }
}
fragment InputValue on __InputValue {
  name description type { ...TypeRef } defaultValue
}
fragment TypeRef on __Type {
  kind name
  ofType { kind name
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
  }
}"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Scalar,
    Object,
    Interface,
    Union,
    Enum,
    InputObject,
}

impl Kind {
    fn from_introspection(kind: &str) -> Option<Self> {
        Some(match kind {
            "SCALAR" => Self::Scalar,
            "OBJECT" => Self::Object,
            "INTERFACE" => Self::Interface,
            "UNION" => Self::Union,
            "ENUM" => Self::Enum,
            "INPUT_OBJECT" => Self::InputObject,
            _ => return None,
        })
    }

    /// Types whose page lists fields and offers a search box.
    pub fn has_fields(self) -> bool {
        matches!(self, Self::Object | Self::Interface | Self::InputObject)
    }
}

/// A type reference such as `[User!]!`: its text and the named type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeRef {
    pub text: String,
    pub named: String,
}

#[derive(Clone, Debug, Default)]
pub struct Arg {
    pub name: String,
    pub description: String,
    pub ty: Option<TypeRef>,
    pub default: Option<String>,
    pub deprecation: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Field {
    pub name: String,
    pub description: String,
    pub args: Vec<Arg>,
    pub ty: Option<TypeRef>,
    /// An input field's default value.
    pub default: Option<String>,
    pub deprecation: Option<String>,
    /// The directives written on the field (SDL only), as text.
    pub directives: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct EnumValue {
    pub name: String,
    pub description: String,
    pub deprecation: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Type {
    pub name: String,
    pub kind: Kind,
    pub description: String,
    pub fields: Vec<Field>,
    pub interfaces: Vec<String>,
    /// A union's members, or an interface's implementations.
    pub possible: Vec<String>,
    pub values: Vec<EnumValue>,
}

impl Type {
    fn new(name: String, kind: Kind, description: String) -> Self {
        Self {
            name,
            kind,
            description,
            fields: Vec::new(),
            interfaces: Vec::new(),
            possible: Vec::new(),
            values: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Schema {
    pub description: String,
    pub query: Option<String>,
    pub mutation: Option<String>,
    pub subscription: Option<String>,
    /// Every type, in the order the schema lists them.
    pub types: Vec<Type>,
    index: HashMap<String, usize>,
    /// graphql-js `validateSchema` messages for the problems checked here.
    pub warnings: Vec<String>,
    /// The introspection JSON or schema file text it was read from, kept
    /// for the schema cache.
    pub raw: Option<std::sync::Arc<String>>,
}

const BUILTIN_SCALARS: [&str; 5] = ["String", "Int", "Float", "Boolean", "ID"];

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn items<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn deprecation(node: &Value) -> Option<String> {
    (node["isDeprecated"] == true).then(|| {
        node["deprecationReason"]
            .as_str()
            .unwrap_or("No longer supported")
            .to_owned()
    })
}

/// A type reference from introspection, bounded by the query's depth.
fn type_ref(ty: &Value) -> Option<TypeRef> {
    let mut wrappers = Vec::new();
    let mut node = ty;
    loop {
        match node["kind"].as_str() {
            Some("LIST") => wrappers.push(true),
            Some("NON_NULL") => wrappers.push(false),
            _ => break,
        }
        node = &node["ofType"];
    }
    let named = node["name"].as_str()?.to_owned();
    let mut text = named.clone();
    for list in wrappers.into_iter().rev() {
        text = if list {
            format!("[{text}]")
        } else {
            format!("{text}!")
        };
    }
    Some(TypeRef { text, named })
}

fn arg(node: &Value) -> Option<Arg> {
    Some(Arg {
        name: node["name"].as_str()?.to_owned(),
        description: text(&node["description"]),
        ty: type_ref(&node["type"]),
        default: node["defaultValue"].as_str().map(str::to_owned),
        deprecation: deprecation(node),
    })
}

impl Schema {
    fn finish(mut self) -> Result<Self> {
        ensure!(
            !self.types.is_empty(),
            "No GraphQL types found in the schema"
        );
        self.index = self
            .types
            .iter()
            .enumerate()
            .map(|(i, t)| (t.name.clone(), i))
            .collect();
        // Interfaces list their implementations, as graphql-js computes them.
        let mut implementations: HashMap<String, Vec<String>> = HashMap::new();
        for ty in &self.types {
            for interface in &ty.interfaces {
                implementations
                    .entry(interface.clone())
                    .or_default()
                    .push(ty.name.clone());
            }
        }
        for ty in &mut self.types {
            if ty.kind == Kind::Interface && ty.possible.is_empty() {
                ty.possible = implementations.remove(&ty.name).unwrap_or_default();
            }
        }
        if self.query.is_none() {
            self.warnings
                .push("Query root type must be provided.".into());
        }
        for ty in &self.types {
            if ty.kind.has_fields() && ty.fields.is_empty() && !ty.name.starts_with("__") {
                self.warnings
                    .push(format!("Type {} must define one or more fields.", ty.name));
            }
        }
        Ok(self)
    }

    pub fn get(&self, name: &str) -> Option<&Type> {
        self.index.get(name).map(|&i| &self.types[i])
    }

    /// The schema from an introspection reply (`{"data": {"__schema"}}`,
    /// `{"__schema"}` or the `__schema` object itself).
    pub fn from_introspection(json: &Value) -> Result<Self> {
        let schema = if json["data"]["__schema"].is_object() {
            &json["data"]["__schema"]
        } else if json["__schema"].is_object() {
            &json["__schema"]
        } else if json["types"].is_array() {
            json
        } else {
            bail!("Expected an introspection result with __schema");
        };
        let mut result = Self {
            description: text(&schema["description"]),
            query: schema["queryType"]["name"].as_str().map(str::to_owned),
            mutation: schema["mutationType"]["name"].as_str().map(str::to_owned),
            subscription: schema["subscriptionType"]["name"]
                .as_str()
                .map(str::to_owned),
            ..Default::default()
        };
        for node in items(schema, "types") {
            let (Some(name), Some(kind)) = (
                node["name"].as_str(),
                node["kind"].as_str().and_then(Kind::from_introspection),
            ) else {
                continue;
            };
            let mut ty = Type::new(name.to_owned(), kind, text(&node["description"]));
            for field in items(node, "fields") {
                let Some(name) = field["name"].as_str() else {
                    continue;
                };
                ty.fields.push(Field {
                    name: name.to_owned(),
                    description: text(&field["description"]),
                    args: items(field, "args").iter().filter_map(arg).collect(),
                    ty: type_ref(&field["type"]),
                    default: None,
                    deprecation: deprecation(field),
                    directives: Vec::new(),
                });
            }
            for input in items(node, "inputFields").iter().filter_map(arg) {
                ty.fields.push(Field {
                    name: input.name,
                    description: input.description,
                    args: Vec::new(),
                    ty: input.ty,
                    default: input.default,
                    deprecation: input.deprecation,
                    directives: Vec::new(),
                });
            }
            let names = |key: &str| -> Vec<String> {
                items(node, key)
                    .iter()
                    .filter_map(|i| i["name"].as_str().map(str::to_owned))
                    .collect()
            };
            ty.interfaces = names("interfaces");
            ty.possible = names("possibleTypes");
            for value in items(node, "enumValues") {
                let Some(name) = value["name"].as_str() else {
                    continue;
                };
                ty.values.push(EnumValue {
                    name: name.to_owned(),
                    description: text(&value["description"]),
                    deprecation: deprecation(value),
                });
            }
            result.types.push(ty);
        }
        result.finish()
    }

    /// The schema of an introspection reply as `fetchGqlSchema` gets it.
    pub fn parse(status: u16, bytes: &[u8]) -> Result<Self> {
        let json: Value = serde_json::from_slice(bytes)
            .with_context(|| format!("Expected introspection JSON (HTTP {status})"))?;
        // Bruno checks only the status and `data`: a reply with data loads
        // even when it also lists errors.
        let ok = (200..300).contains(&status) && json["data"].is_object();
        if let Some(message) = json["errors"][0]["message"].as_str().filter(|_| !ok) {
            bail!("Introspection failed (HTTP {status}): {message}");
        }
        ensure!(
            (200..300).contains(&status),
            "Introspection failed (HTTP {status})"
        );
        ensure!(
            json["data"].is_object(),
            "No data returned from introspection query"
        );
        let mut schema = Self::from_introspection(&json)?;
        schema.raw = Some(std::sync::Arc::new(
            String::from_utf8_lossy(bytes).into_owned(),
        ));
        Ok(schema)
    }

    /// A schema file: introspection JSON, else SDL.
    pub fn from_file(text: &str) -> Result<Self> {
        let text = text.trim_start_matches('\u{feff}');
        let mut schema = match serde_json::from_str::<Value>(text) {
            Ok(json) => Self::from_introspection(&json),
            Err(_) => Self::from_sdl(text),
        }?;
        schema.raw = Some(std::sync::Arc::new(text.to_owned()));
        Ok(schema)
    }

    /// A schema from SDL, as graphql-js `buildSchema`: root types from the
    /// `schema` definition or named Query, Mutation and Subscription.
    pub fn from_sdl(sdl: &str) -> Result<Self> {
        use ast::{Definition, TypeExtension as E};
        // A described `schema` and `extend schema`, which graphql_parser
        // does not read, are taken out first.
        let extras = super::sdl_extras::split(sdl);
        let document =
            ast::parse_schema::<String>(&extras.sdl).context("Invalid GraphQL schema")?;
        let mut result = Self::default();
        let mut roots = (None, None, None);
        let mut has_definition = false;
        let mut extensions = Vec::new();
        for definition in document.definitions {
            match definition {
                Definition::SchemaDefinition(schema) => {
                    roots = (schema.query, schema.mutation, schema.subscription);
                    has_definition = true;
                }
                Definition::TypeDefinition(def) => result.types.push(sdl_type(def)),
                Definition::TypeExtension(ext) => extensions.push(ext),
                Definition::DirectiveDefinition(_) => {}
            }
        }
        for ext in extensions {
            let mut add = Type::new(String::new(), Kind::Scalar, String::new());
            add.name = match ext {
                E::Object(e) => {
                    add.fields = sdl_fields(e.fields);
                    add.interfaces = e.implements_interfaces;
                    e.name
                }
                E::Interface(e) => {
                    add.fields = sdl_fields(e.fields);
                    add.interfaces = e.implements_interfaces;
                    e.name
                }
                E::InputObject(e) => {
                    add.fields = e.fields.into_iter().map(sdl_input_field).collect();
                    e.name
                }
                E::Enum(e) => {
                    add.values = sdl_values(e.values);
                    e.name
                }
                E::Union(e) => {
                    add.possible = e.types;
                    e.name
                }
                E::Scalar(_) => continue,
            };
            if let Some(ty) = result.types.iter_mut().find(|t| t.name == add.name) {
                ty.fields.extend(add.fields);
                ty.interfaces.extend(add.interfaces);
                ty.values.extend(add.values);
                ty.possible.extend(add.possible);
            }
        }
        // graphql-js adds the built-in scalars.
        for scalar in BUILTIN_SCALARS {
            if !result.types.iter().any(|t| t.name == scalar) {
                result
                    .types
                    .push(Type::new(scalar.into(), Kind::Scalar, String::new()));
            }
        }
        let named = |name: &str| {
            result
                .types
                .iter()
                .any(|t| t.name == name && t.kind == Kind::Object)
                .then(|| name.to_owned())
        };
        let (mut query, mut mutation, mut subscription) = roots;
        for (operation, ty) in extras.operations {
            match operation.as_str() {
                "query" => query = Some(ty),
                "mutation" => mutation = Some(ty),
                "subscription" => subscription = Some(ty),
                _ => {}
            }
        }
        // With no `schema` definition, graphql-js takes the types named
        // Query, Mutation and Subscription.
        let pick = |root: Option<String>, name: &str| {
            if has_definition {
                root.or_else(|| named(name))
            } else {
                named(name).or(root)
            }
        };
        result.query = pick(query, "Query");
        result.mutation = pick(mutation, "Mutation");
        result.subscription = pick(subscription, "Subscription");
        if let Some(description) = extras.description {
            result.description = description;
        }
        result.finish()
    }
}

fn sdl_type_ref(ty: &ast::Type<'_, String>) -> TypeRef {
    let mut node = ty;
    let named = loop {
        match node {
            ast::Type::ListType(inner) | ast::Type::NonNullType(inner) => node = inner,
            ast::Type::NamedType(name) => break name.clone(),
        }
    };
    TypeRef {
        text: ty.to_string(),
        named,
    }
}

fn sdl_deprecation(directives: &[ast::Directive<'_, String>]) -> Option<String> {
    let directive = directives.iter().find(|d| d.name == "deprecated")?;
    Some(
        directive
            .arguments
            .iter()
            .find(|(name, _)| name == "reason")
            .map(|(_, value)| match value {
                ast::Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "No longer supported".into()),
    )
}

fn sdl_directives(directives: &[ast::Directive<'_, String>]) -> Vec<String> {
    directives
        .iter()
        .map(|d| {
            let mut text = format!("@{}", d.name);
            if !d.arguments.is_empty() {
                let args: Vec<String> = d
                    .arguments
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}"))
                    .collect();
                text.push_str(&format!("({})", args.join(", ")));
            }
            text
        })
        .collect()
}

fn sdl_arg(input: ast::InputValue<'_, String>) -> Arg {
    Arg {
        deprecation: sdl_deprecation(&input.directives),
        ty: Some(sdl_type_ref(&input.value_type)),
        default: input.default_value.map(|v| v.to_string()),
        description: input.description.unwrap_or_default(),
        name: input.name,
    }
}

fn sdl_input_field(input: ast::InputValue<'_, String>) -> Field {
    let directives = sdl_directives(&input.directives);
    let arg = sdl_arg(input);
    Field {
        name: arg.name,
        description: arg.description,
        args: Vec::new(),
        ty: arg.ty,
        default: arg.default,
        deprecation: arg.deprecation,
        directives,
    }
}

fn sdl_fields(fields: Vec<ast::Field<'_, String>>) -> Vec<Field> {
    fields
        .into_iter()
        .map(|field| Field {
            deprecation: sdl_deprecation(&field.directives),
            directives: sdl_directives(&field.directives),
            ty: Some(sdl_type_ref(&field.field_type)),
            args: field.arguments.into_iter().map(sdl_arg).collect(),
            default: None,
            description: field.description.unwrap_or_default(),
            name: field.name,
        })
        .collect()
}

fn sdl_values(values: Vec<ast::EnumValue<'_, String>>) -> Vec<EnumValue> {
    values
        .into_iter()
        .map(|value| EnumValue {
            deprecation: sdl_deprecation(&value.directives),
            description: value.description.unwrap_or_default(),
            name: value.name,
        })
        .collect()
}

fn sdl_type(def: ast::TypeDefinition<'_, String>) -> Type {
    use ast::TypeDefinition as D;
    let describe = |d: Option<String>| d.unwrap_or_default();
    match def {
        D::Scalar(t) => Type::new(t.name, Kind::Scalar, describe(t.description)),
        D::Object(t) => {
            let mut ty = Type::new(t.name, Kind::Object, describe(t.description));
            ty.fields = sdl_fields(t.fields);
            ty.interfaces = t.implements_interfaces;
            ty
        }
        D::Interface(t) => {
            let mut ty = Type::new(t.name, Kind::Interface, describe(t.description));
            ty.fields = sdl_fields(t.fields);
            ty.interfaces = t.implements_interfaces;
            ty
        }
        D::Union(t) => {
            let mut ty = Type::new(t.name, Kind::Union, describe(t.description));
            ty.possible = t.types;
            ty
        }
        D::Enum(t) => {
            let mut ty = Type::new(t.name, Kind::Enum, describe(t.description));
            ty.values = sdl_values(t.values);
            ty
        }
        D::InputObject(t) => {
            let mut ty = Type::new(t.name, Kind::InputObject, describe(t.description));
            ty.fields = t.fields.into_iter().map(sdl_input_field).collect();
            ty
        }
    }
}
