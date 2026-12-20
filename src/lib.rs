//! Offline-first knowledge graph for Medium articles saved as Markdown.
//!
//! Vocabulary matching, the publication-date window, combination evidence,
//! relationship synthesis, and the connection-validity verifier are in place.
//! `knowledge run` builds the SQLite graph. `knowledge export` writes concept
//! pages, related-article reports, and the Obsidian vault from that graph.
//! `knowledge report`, `search`, and `eval` read that graph.
//! `knowledge run` embeds chunks with in-process MiniLM.
//! `knowledge ideas` proposes product Ideas from a current graph.
//! `knowledge product-owner` takes one named published Idea to a German
//! project description and backlog, remembered as an analyzed idea, with a
//! live look that gathers own repositories, public projects, taken names,
//! and covered premises through the gh, host, and Grok CLIs.
//! `knowledge markdowner` admits new Articles from Medium mail into the
//! Article library.
//! Path search stops at `traversal.max_hops` and drops generic concept
//! shortcuts. Agent tools stay off until `features.phase4_agent_tools` is set.

pub mod agent;
pub mod api;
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
pub mod library_home;
pub mod markdowner;
pub mod parse;
pub mod pipeline;
pub mod relationships;
pub mod search;
pub mod settings;
pub mod similarity;
pub mod spacy_nlp;
pub mod storage;
pub mod traversal;
pub mod verifier;
pub mod vocab;
pub mod window;

pub use settings::Settings;
