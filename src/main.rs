//! `knowledge` command line.
//!
//! `verify` is the gate that is implemented: it scores the connection-validity
//! benchmark against the stored graph. The other commands keep the same
//! names and flags. Their pipeline stages are the next slice of the port.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use knowledge::connection::{build_connection_input, load_pairs_jsonl};
use knowledge::settings::load_settings;
use knowledge::storage;
use knowledge::verifier::{self, verify};
use knowledge::vocab::load_merged_vocabulary;

#[derive(Parser)]
#[command(
    name = "knowledge",
    about = "Offline-first, explainable Markdown knowledge graph for Medium articles."
)]
struct Cli {
    /// Path to settings.yaml
    #[arg(short, long, default_value = "config/settings.yaml")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run pipeline stages 1-7 over articles/
    Run {
        /// Reprocess all articles, even unchanged ones
        #[arg(long)]
        force: bool,
    },
    /// Print the ranked, evidence-cited report for one article
    Report { article: String },
    /// Regenerate concept pages and related-article reports
    Export,
    /// FTS search across articles, chunks, and concepts
    Search {
        query: String,
        /// Max hits per category
        #[arg(long, default_value_t = 10)]
        limit: i64,
    },
    /// Evaluate relationship quality on labeled article pairs
    Eval {
        #[arg(long, default_value = "fixtures/evals/labeled-pairs.yaml")]
        pairs: PathBuf,
    },
    /// Run the connection-validity suite on a labeled-pair benchmark
    Verify {
        #[arg(long, default_value = "fixtures/evals/connection-validity.pairs.jsonl")]
        pairs: PathBuf,
    },
    /// Propose product Ideas from the current graph by asking one Agent
    Ideas {
        /// The Agent to ask for Ideas (required; accepted values: zai, grok)
        #[arg(long, default_value = "")]
        agent: String,
        /// Keep only Articles published on or after this day (day.month.year)
        #[arg(long, default_value = "")]
        after: String,
        /// Ask the Agent even when nothing is stale
        #[arg(long)]
        force: bool,
        /// Restrict which Articles ground Ideas by Concept
        #[arg(long = "concept")]
        concepts: Vec<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> Result<u8, String> {
    let settings = load_settings(&cli.config)?;
    match cli.command {
        Command::Verify { pairs } => verify_command(&settings, &pairs),
        Command::Run { force } => run_command(&settings, force),
        Command::Report { .. } => not_ported("report"),
        Command::Export => not_ported("export"),
        Command::Search { .. } => not_ported("search"),
        Command::Eval { .. } => not_ported("eval"),
        Command::Ideas { .. } => not_ported("ideas"),
    }
}

fn run_command(settings: &knowledge::Settings, force: bool) -> Result<u8, String> {
    eprintln!(
        "MiniLM is not linked in this build, so each chunk gets a zero vector. SHARES_CONCEPT and explicit links are stored. Similarity rules do not fire."
    );
    let mut encode = knowledge::embed::zero_vectors;
    let stats = knowledge::pipeline::run_pipeline(settings, force, &mut encode)?;
    println!(
        "Processed {} article(s) ({} unchanged, {} removed) into {}.",
        stats.processed,
        stats.skipped,
        stats.removed,
        settings.paths.database_path.display()
    );
    println!(
        "Chunks: {}; embeddings encoded {}, reused {} cached vector(s).",
        stats.chunks_stored, stats.embeddings_encoded, stats.embeddings_cached
    );
    println!(
        "Concepts: {} ({} candidates).",
        stats.concepts_stored, stats.candidate_concepts
    );
    println!(
        "Chunk similarity pairs: {}; article relationships: {}.",
        stats.chunk_similarity_pairs, stats.relationships
    );
    println!("Concept pages and the vault export are not ported yet.");
    Ok(0)
}

fn not_ported(command: &str) -> Result<u8, String> {
    Err(format!(
        "knowledge {command} is not ported yet. vocabulary matching, the publication-date window, combination evidence, relationship synthesis, and knowledge verify are."
    ))
}

fn verify_command(settings: &knowledge::Settings, pairs_path: &PathBuf) -> Result<u8, String> {
    if !pairs_path.exists() {
        return Err(format!("Pairs file not found: '{}'", pairs_path.display()));
    }
    let db_path = &settings.paths.database_path;
    if !db_path.exists() {
        return Err(format!(
            "No knowledge database found at '{}'. Run 'knowledge run' first.",
            db_path.display()
        ));
    }
    let pairs = load_pairs_jsonl(pairs_path)?;
    let pair_count = pairs.len();
    let vocabulary = load_merged_vocabulary(
        &settings.paths.concepts_config,
        Some(&settings.paths.corpus_vocabulary_config),
    )?;
    let conn = storage::connect_readonly(db_path)?;
    let connection = build_connection_input(&conn, pairs, &vocabulary)?;
    let report = verify(Some(&connection), None, None);
    println!(
        "Verifying {pair_count} pair(s) from '{}' against '{}'.",
        pairs_path.display(),
        db_path.display()
    );
    println!("{}", verifier::format_report(&report));
    let passed = report
        .connection_validity
        .as_ref()
        .is_some_and(|result| result.passed());
    Ok(if passed { 0 } else { 1 })
}
