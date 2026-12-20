//! `knowledge` command line.
//!
//! `run` builds the graph and writes the export. `export` rewrites the concept
//! pages, related-article reports, and Obsidian vault from the stored graph.
//! `report` prints one of those reports. `search` queries the FTS index.
//! `eval` scores labeled pairs. `verify` scores the connection-validity
//! benchmark. `ideas` asks one Agent for product Ideas from a current graph.
//! `product-owner` takes one named Idea from the current Idea report to a
//! project description and a backlog. `markdowner` admits new Articles from
//! Medium mail into the Article library.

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
    /// Take one named Idea from the current Idea report to a project description and a backlog
    ProductOwner {
        /// The Agent to ask (required; accepted values: zai, grok)
        #[arg(long, default_value = "")]
        agent: String,
        /// The name of the published Idea to write up
        #[arg(long, default_value = "")]
        idea: String,
        /// The GitHub owner whose own repositories the live look gathers (default andre-goldmann)
        #[arg(long, default_value = "")]
        owner: String,
    },
    /// Admit new Articles from Medium mail into the Article library
    Markdowner,
    /// Upload newly admitted Article files to the backend (Markdowner stays unaware)
    UploadArticles {
        /// Article paths relative to the Markdowner library
        paths: Vec<String>,
    },
    /// Headless HTTP API for the phone and upload token
    Serve {
        /// Listen address (localhost only in production)
        #[arg(long, default_value = "127.0.0.1:8787")]
        bind: String,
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
    if matches!(cli.command, Command::Markdowner) {
        return knowledge::markdowner::run();
    }
    if let Command::UploadArticles { paths } = &cli.command {
        let uploaded = knowledge::markdowner::upload::upload_from_markdowner(paths)?;
        for path in &uploaded {
            println!("uploaded {path}");
        }
        return Ok(0);
    }
    let settings = load_settings(&cli.config)?;
    match cli.command {
        Command::Serve { bind } => serve_command(&settings, &bind),
        Command::Verify { pairs } => verify_command(&settings, &pairs),
        Command::Run { force } => run_command(&settings, force),
        Command::Report { article } => report_command(&settings, &article),
        Command::Export => export_command(&settings),
        Command::Search { query, limit } => search_command(&settings, &query, limit),
        Command::Eval { pairs } => eval_command(&settings, &pairs),
        Command::Ideas {
            agent,
            after,
            force,
            concepts,
        } => ideas_command(&settings, &agent, &after, force, &concepts),
        Command::ProductOwner {
            agent,
            idea,
            owner,
        } => product_owner_command(&settings, &agent, &idea, &owner),
        Command::Markdowner => unreachable!("markdowner returns before settings load"),
        Command::UploadArticles { .. } => unreachable!("upload returns before settings load"),
    }
}

fn serve_command(settings: &knowledge::Settings, bind: &str) -> Result<u8, String> {
    use std::net::SocketAddr;
    use std::sync::Arc;

    let addr: SocketAddr = bind
        .parse()
        .map_err(|_| format!("invalid bind address '{bind}'"))?;
    let tokens = knowledge::api::auth::load_tokens_from_env()?;
    let state = Arc::new(knowledge::api::ApiState::new(settings.clone(), tokens));
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|err| format!("failed to start async runtime: {err}"))?;
    runtime.block_on(knowledge::api::serve(addr, state))?;
    Ok(0)
}

fn run_command(settings: &knowledge::Settings, force: bool) -> Result<u8, String> {
    let mut encoder = knowledge::embed::MiniLm::load(&settings.embeddings)?;
    let stats = knowledge::pipeline::run_pipeline(settings, force, &mut encoder)?;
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
    print_export(settings, &stats_as_export(&stats));
    Ok(0)
}

fn export_command(settings: &knowledge::Settings) -> Result<u8, String> {
    let conn = open_database(settings)?;
    let exported = knowledge::export::write_all(&conn, settings)?;
    print_export(settings, &exported);
    Ok(0)
}

fn report_command(settings: &knowledge::Settings, article: &str) -> Result<u8, String> {
    let conn = open_database(settings)?;
    let top_n = usize::try_from(settings.export.related_top_n).unwrap_or(0);
    let report = knowledge::export::render_report(&conn, article, top_n)?;
    print!("{report}");
    Ok(0)
}

fn search_command(settings: &knowledge::Settings, query: &str, limit: i64) -> Result<u8, String> {
    let conn = open_database(settings)?;
    println!("{}", knowledge::search::search_json(&conn, query, limit)?);
    Ok(0)
}

fn eval_command(settings: &knowledge::Settings, pairs_path: &PathBuf) -> Result<u8, String> {
    if !pairs_path.exists() {
        return Err(format!("Pairs file not found: '{}'", pairs_path.display()));
    }
    let conn = open_database(settings)?;
    let pairs = knowledge::eval::load_labeled_pairs(pairs_path)?;
    let metrics = knowledge::eval::evaluate_pairs(&conn, &pairs)?;
    println!("{}", knowledge::eval::metrics_to_json(&metrics)?);
    Ok(0)
}

fn open_database(settings: &knowledge::Settings) -> Result<rusqlite::Connection, String> {
    let db_path = &settings.paths.database_path;
    if !db_path.exists() {
        return Err(format!(
            "No knowledge database found at '{}'. Run 'knowledge run' first.",
            db_path.display()
        ));
    }
    knowledge::graph_store::connect(db_path)
}

fn stats_as_export(stats: &knowledge::pipeline::RunStats) -> knowledge::export::ExportStats {
    knowledge::export::ExportStats {
        concept_pages: stats.concept_pages,
        related_reports: stats.related_reports,
        vault: knowledge::export::VaultStats {
            article_notes: stats.vault_article_notes,
            concept_pages: stats.vault_concept_pages,
            data_files: 2,
            files_written: stats.vault_files,
        },
    }
}

fn print_export(settings: &knowledge::Settings, exported: &knowledge::export::ExportStats) {
    println!(
        "Wrote {} concept page(s) and {} related-article report(s).",
        exported.concept_pages, exported.related_reports
    );
    println!(
        "Vault ({}): {} article note(s), {} concept page(s), {} file(s) total.",
        settings.paths.vault_dir.display(),
        exported.vault.article_notes,
        exported.vault.concept_pages,
        exported.vault.files_written
    );
}

fn ideas_command(
    settings: &knowledge::Settings,
    agent: &str,
    after: &str,
    force: bool,
    concepts: &[String],
) -> Result<u8, String> {
    let mut client = knowledge::ideas::LiveClient::from_settings(settings);
    knowledge::ideas::run_ideas(
        settings,
        &knowledge::ideas::IdeasRequest {
            agent,
            force,
            concepts,
            after,
        },
        &mut client,
    )
}

fn product_owner_command(
    settings: &knowledge::Settings,
    agent: &str,
    idea: &str,
    owner: &str,
) -> Result<u8, String> {
    let mut client = knowledge::ideas::LiveClient::from_settings(settings);
    let mut live_look = knowledge::ideas::product_owner::CliLiveLook::from_settings(settings);
    knowledge::ideas::product_owner::run_pass(
        settings,
        &knowledge::ideas::product_owner::PassRequest {
            agent,
            idea,
            owner,
        },
        &mut client,
        &mut live_look,
    )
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
