//! laertes-search — login-free structured search engine (library part).
//!
//! Pipeline: sources → fetch → html strip → injection filter → keyword windows →
//! dedup → markdown compress within a byte budget.

pub mod compress;
pub mod dedup;
pub mod extract;
pub mod fetch;
pub mod html;
pub mod model;
pub mod rpc;
pub mod sanitize;
pub mod search;
pub mod sources;
pub mod tools;

/// User agent for every outbound request. Some login-free APIs reject empty UAs.
pub const USER_AGENT: &str = concat!(
    "laertes-search/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/LaertesAI/laertes-search)"
);