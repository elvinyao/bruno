//! B18: Bruno's OpenAPI sync. A collection connects to an OpenAPI 3.x spec
//! (a URL, a local file or a workspace API spec); the sync tab compares the
//! spec with the last synced copy and with the collection, and writes the
//! changes the user accepts while keeping their values, scripts and tests.
pub mod engine;
pub mod merge;
pub mod schema;
pub mod store;
pub mod textdiff;
pub mod ui;

#[cfg(test)]
mod engine_tests;
#[cfg(test)]
mod fix1_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod store_tests;
