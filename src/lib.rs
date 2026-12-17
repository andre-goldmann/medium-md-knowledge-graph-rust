//! Offline-first knowledge graph for Medium articles saved as Markdown.
//!
//! This crate ports the Python pipeline's pure decisions first: vocabulary
//! matching, the publication-date window, combination evidence, relationship
//! synthesis, and the connection-validity verifier. `knowledge verify` reads
//! a SQLite graph that already stores those edges.

pub mod candidates;
pub mod chunk;
pub mod combination;
pub mod connection;
pub mod dates;
pub mod embed;
pub mod graph_store;
pub mod parse;
pub mod pipeline;
pub mod relationships;
pub mod settings;
pub mod similarity;
pub mod storage;
pub mod verifier;
pub mod vocab;
pub mod window;

pub use settings::Settings;
