//! Mima MCP server: an MCP surface over the translation project state the
//! desktop app keeps on disk.
//!
//! The crate is both a library (so the Mima UI can host the server in a
//! background thread) and the `mima-mcp` binary (for headless use).

pub mod http;
pub mod jobs;
pub mod rpc;
pub mod saves;
pub mod store;
pub mod tools;

pub use http::{serve, spawn, ServerHandle};
