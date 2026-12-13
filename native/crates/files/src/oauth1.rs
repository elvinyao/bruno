//! Use OpenCollection field names in the editor and @file(path) for key files.
use crate::{Field, Invalid, Result, Unsupported};
use serde_yaml_ng::Value;

pub const OAUTH1_FIELDS: &[&str] = &[
    "consumerKey",
    "consumerSecret",
    "accessToken",
    "accessTokenSecret",
    "callbackUrl",
    "verifier",
    "signatureMethod",
    "privateKey",
    "timestamp",
    "nonce",
    "version",
    "realm",
    "placement",
    "includeBodyHash",
];

const BRU_NAMES: &[(&str, &str)] = &[
    ("consumer_key", "consumerKey"),
    ("consumer_secret", "consumerSecret"),
    ("access_token", "accessToken"),
    ("token_secret", "accessTokenSecret"),
    ("callback_url", "callbackUrl"),
    ("signature_method", "signatureMethod"),
    ("private_key", "privateKey"),
    ("include_body_hash", "includeBodyHash"),
];

pub(super) fn from_bru(name: &str) -> &str {
    BRU_NAMES
        .iter()
        .find(|(bru, _)| *bru == name)
        .map_or(name, |pair| pair.1)
}

pub(super) fn to_bru(name: &str) -> &str {
    BRU_NAMES
        .iter()
        .find(|(_, yaml)| *yaml == name)
        .map_or(name, |pair| pair.0)
}

pub(super) fn read_key(key: &Value) -> Result<String> {
    let value = key["value"]
        .as_str()
        .ok_or(Invalid("expected OAuth1 privateKey.value"))?;
    match key["type"].as_str() {
        Some("file") => Ok(format!("@file({value})")),
        Some("text") => Ok(value.to_owned()),
        _ => Err(Unsupported("OAuth1 privateKey type")),
    }
}

pub(super) fn yaml_value(field: &Field, existing: Option<&Value>) -> Result<Value> {
    match field.name.as_str() {
        "includeBodyHash" => field
            .value
            .parse::<bool>()
            .map(Value::Bool)
            .map_err(|_| Invalid("expected a boolean for includeBodyHash")),
        "privateKey" => {
            let mut key = existing
                .filter(|v| v.is_mapping())
                .cloned()
                .unwrap_or_default();
            let (kind, value) = match field
                .value
                .strip_prefix("@file(")
                .and_then(|v| v.strip_suffix(')'))
            {
                Some(path) => ("file", path),
                None => ("text", field.value.as_str()),
            };
            key["type"] = kind.into();
            key["value"] = value.into();
            Ok(key)
        }
        _ => Ok(field.value.clone().into()),
    }
}
