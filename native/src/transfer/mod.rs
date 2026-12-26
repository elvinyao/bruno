//! Bruno's Import and Share (export) of collections: reading Postman,
//! Insomnia, OpenAPI / Swagger, Bruno JSON and OpenCollection files into a
//! Bruno collection, writing it to disk, and exporting a collection as a
//! ZIP, a single OpenCollection YAML file, a Postman collection or HTML
//! documentation.
pub mod bulk;
pub mod common;
pub mod detect;
pub mod docs;
pub mod export;
pub mod insomnia;
pub mod js;
pub mod openapi;
pub mod postman;
pub mod postman_export;
pub mod translate;
pub mod ui;
pub mod write;
pub mod zip;

#[cfg(test)]
mod b15d_qa_tests;
#[cfg(test)]
mod bulk_tests;
#[cfg(test)]
mod fix1_tests;
#[cfg(test)]
mod fix_tests;
#[cfg(test)]
mod fs_qa_tests;
#[cfg(test)]
mod golden_tests;
#[cfg(test)]
mod parity_qa_tests;
#[cfg(test)]
mod qa_tests;

use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

/// A unique id like Bruno's 21-character nanoid uids.
pub fn uid() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    const ALPHABET: &[u8] = b"useandom26T198340PX75pxJACKVERYMINDBUSHWOLFGQZbfghjklqvwyzrict";
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x =
        n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ nanos.rotate_left(17) ^ std::process::id() as u64;
    let mut out = String::with_capacity(21);
    for _ in 0..21 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push(ALPHABET[(x % ALPHABET.len() as u64) as usize] as char);
    }
    out
}

/// An item an import skipped or changed, for the "Imported with issues" note.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub path: String,
    /// `error` (skipped) or `warning`.
    pub severity: &'static str,
    pub message: String,
    pub source: Option<Value>,
}

impl Issue {
    pub fn error(path: &str, message: &str) -> Self {
        Self {
            path: path.into(),
            severity: "error",
            message: message.into(),
            source: None,
        }
    }
    pub fn warning(path: &str, message: &str) -> Self {
        Self {
            path: path.into(),
            severity: "warning",
            message: message.into(),
            source: None,
        }
    }
    pub fn with_source(mut self, source: Value) -> Self {
        self.source = Some(source);
        self
    }
    #[cfg(test)]
    pub fn to_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("path".into(), self.path.clone().into());
        map.insert("severity".into(), self.severity.into());
        map.insert("message".into(), self.message.clone().into());
        if let Some(s) = &self.source {
            map.insert("sourceItem".into(), s.clone());
        }
        Value::Object(map)
    }
}
