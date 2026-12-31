//! B17: Bruno's mock servers: the workspace's `mocks/*.yml` files, the
//! routes their responses make, the rules that pick a response and the
//! loopback HTTP server that answers with it.
pub mod file;
pub mod pages;
pub mod qs;
pub mod routes;
pub mod rules;
pub mod server;
pub mod spec;
pub mod store;
pub mod ui;

#[cfg(test)]
mod b24_qa_tests;
#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod fix1_tests;
#[cfg(test)]
mod qa_tests;
#[cfg(test)]
mod qs_tests;
#[cfg(test)]
mod routes_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod server_tests;
#[cfg(test)]
mod server_wire_tests;
#[cfg(test)]
mod spec_tests;
#[cfg(test)]
mod store_tests;
