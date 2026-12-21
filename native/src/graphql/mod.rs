//! GraphQL documents share HTTP transport, authentication and script state.
mod builder;
#[cfg(test)]
mod builder_qa_tests;
#[cfg(test)]
mod builder_tests;
mod builder_ui;
mod cache;
#[cfg(test)]
mod cache_qa_tests;
mod docs;
mod format;
mod schema;
mod sdl_extras;
mod service;
#[cfg(test)]
mod service_qa_tests;
#[cfg(test)]
mod service_tests;
mod websocket;
pub use websocket::subscribe;
#[cfg(test)]
mod tests;
mod ui;
pub use schema::{Schema, INTROSPECTION};
pub use ui::Panel;

use anyhow::{bail, ensure, Context, Result};
use bruno_files::Graphql;
use bruno_http::{interpolate_json, BodyKind};
use graphql_parser::query::{parse_query, Definition, OperationDefinition};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

struct Operation {
    name: String,
    kind: &'static str,
}

fn operations(query: &str) -> Result<Vec<Operation>> {
    ensure!(!query.trim().is_empty(), "Enter a GraphQL query");
    let doc = parse_query::<String>(query).context("Invalid GraphQL document")?;
    let mut operations = Vec::new();
    let mut names = HashSet::new();
    for definition in doc.definitions {
        let Definition::Operation(operation) = definition else {
            continue;
        };
        let (name, kind) = match operation {
            OperationDefinition::SelectionSet(_) => (None, "query"),
            OperationDefinition::Query(op) => (op.name, "query"),
            OperationDefinition::Mutation(op) => (op.name, "mutation"),
            OperationDefinition::Subscription(op) => (op.name, "subscription"),
        };
        let name = name.unwrap_or_default();
        ensure!(
            names.insert(name.clone()),
            "Duplicate GraphQL operation name"
        );
        operations.push(Operation { name, kind });
    }
    ensure!(!operations.is_empty(), "No GraphQL operation found");
    ensure!(
        operations.len() == 1 || !names.contains(""),
        "Name each operation when sending multiple GraphQL operations"
    );
    Ok(operations)
}

// Give scripts a JSON body. Keep templates with unquoted placeholders as
// source until scripts have supplied the values used by those placeholders.
pub fn script_body(body: &Graphql) -> String {
    let mut payload = json!({ "query": body.query });
    if !body.variables.trim().is_empty() {
        payload["variables"] = serde_json::from_str::<Value>(&body.variables)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| Value::String(body.variables.clone()));
    }
    if !body.operation_name.is_empty() {
        payload["operationName"] = body.operation_name.clone().into();
    }
    payload.to_string()
}

pub fn prepare(wire: &mut bruno_http::Request) -> Result<BodyKind> {
    let mut payload: Map<String, Value> = serde_json::from_str(&wire.body)
        .context("Expected a GraphQL request object after pre-request scripts")?;
    let variables = payload.remove("variables");
    let resolved = interpolate_json(&serde_json::to_string(&payload)?, &wire.vars);
    payload = serde_json::from_str(&resolved)?;
    if let Some(value) = variables {
        let template = match value {
            Value::String(raw) => raw,
            value => value.to_string(),
        };
        let vars: Value = serde_json::from_str(&interpolate_json(&template, &wire.vars))
            .context("Invalid GraphQL variables JSON")?;
        ensure!(vars.is_object(), "GraphQL variables must be a JSON object");
        payload.insert("variables".into(), vars);
    }

    let query = payload
        .get("query")
        .and_then(Value::as_str)
        .context("Missing GraphQL query")?;
    let ops = operations(query)?;
    let selected = match payload.get("operationName") {
        None | Some(Value::Null) => "",
        Some(Value::String(name)) => name,
        _ => bail!("GraphQL operationName must be a string"),
    };
    let op = if selected.is_empty() {
        ensure!(ops.len() == 1, "Select a GraphQL operation before sending");
        payload.remove("operationName");
        &ops[0]
    } else {
        ops.iter()
            .find(|op| op.name == selected)
            .context("Selected operation is missing from the GraphQL document")?
    };
    let websocket = wire
        .resolved_url()
        .is_ok_and(|u| matches!(u.scheme(), "ws" | "wss"));
    ensure!(
        !websocket || op.kind == "subscription",
        "Use an HTTP(S) URL for queries and mutations"
    );
    if op.kind == "subscription" && !websocket {
        // GraphQL over SSE, distinct connections mode. The normal HTTP
        // observer owns streaming, cancellation and bounded previews.
        wire.headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("accept"));
        wire.headers
            .push(("Accept".into(), "text/event-stream".into()));
    }
    wire.method = wire.method.trim().to_ascii_uppercase();
    match wire.method.as_str() {
        "GET" if op.kind == "mutation" => bail!("Use POST to send GraphQL mutations"),
        "GET" | "POST" => {}
        _ => bail!("Use GET or POST for GraphQL"),
    }
    wire.body = serde_json::to_string(&payload)?;
    Ok(BodyKind::Graphql(payload))
}
#[cfg(test)]
mod b13_qa_tests;
#[cfg(test)]
mod b13_tests;
