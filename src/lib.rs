//! Offline-first knowledge graph for Medium articles saved as Markdown.
//!
//! Vocabulary matching, the publication-date window, combination evidence,
//! relationship synthesis, and the connection-validity verifier are in place.
//! `knowledge run` builds the SQLite graph. `knowledge export` writes concept
//! pages, related-article reports, and the Obsidian vault from that graph.
//! `knowledge report`, `search`, and `eval` read that graph.
//! `knowledge ideas` proposes product Ideas from a current graph.

pub mod candidates;
pub mod chunk;
pub mod combination;
pub mod connection;
pub mod dates;
pub mod embed;
pub mod eval;
pub mod export;
pub mod graph_store;
pub mod ideas;
pub mod parse;
pub mod pipeline;
pub mod relationships;
pub mod search;
pub mod settings;
pub mod similarity;
pub mod storage;
pub mod verifier;
pub mod vocab;
pub mod window;

pub use settings::Settings;
