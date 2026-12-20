//! Pipeline stages 1–7. A run writes the SQLite graph, then the concept pages,
//! related-article reports, and Obsidian vault.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::candidates::{self, strip_markdown};
use crate::chunk::{self, Chunk};
use crate::embed::{self, EMBEDDING_DIM};
use crate::graph_store::{self, ENTITY_RULER, NOUN_PHRASE, SPACY_NER, VOCAB_MATCH};
use crate::parse::{self, ParsedArticle};
use crate::relationships::{self, ConceptMentionStats};
use crate::settings::Settings;
use crate::similarity::{self, ChunkMeta};
use crate::vocab::{self, ConceptSpec};

/// Stages recorded when one Article's chunks, mentions, and links are stored.
pub(crate) const ARTICLE_STAGES: &[&str] = &["1", "2", "3", "4"];
/// Stages recorded when embeddings, relationships, and export finish for the graph.
pub(crate) const GRAPH_STAGES: &[&str] = &["5", "6", "7"];

#[derive(Clone, Debug, Default)]
pub struct RunStats {
    pub scanned: usize,
    pub processed: usize,
    pub skipped: usize,
    pub removed: usize,
    pub chunks_stored: usize,
    pub embeddings_encoded: usize,
    pub embeddings_cached: usize,
    pub concepts_stored: i64,
    pub candidate_concepts: usize,
    pub chunk_similarity_pairs: usize,
    pub relationships: usize,
    pub concept_pages: usize,
    pub related_reports: usize,
    pub vault_article_notes: usize,
    pub vault_concept_pages: usize,
    pub vault_files: usize,
}

pub fn run_pipeline(
    settings: &Settings,
    force: bool,
    encoder: &mut dyn embed::TextEncoder,
) -> Result<RunStats, String> {
    let articles_dir = &settings.paths.articles_dir;
    if !articles_dir.is_dir() {
        return Err(format!(
            "Configured articles_dir '{}' does not exist or is not a directory.",
            articles_dir.display()
        ));
    }
    let vocabulary = vocab::load_merged_vocabulary(
        &settings.paths.concepts_config,
        Some(&settings.paths.corpus_vocabulary_config),
    )?;
    let matchers = vocab::build_matchers(&vocabulary)?;
    let alias_index = vocab::build_alias_index(&vocabulary);
    let files = crate::library_home::scan_article_paths(&settings.paths)?;
    let mut hashes = BTreeMap::new();
    for path in &files {
        let rel = rel_path(articles_dir, path);
        hashes.insert(rel, sha256_file(path)?);
    }
    let mut stats = RunStats {
        scanned: hashes.len(),
        ..RunStats::default()
    };
    let conn = graph_store::connect(&settings.paths.database_path)?;
    let mut concept_ids = BTreeMap::new();
    graph_store::with_transaction(&conn, |conn| {
        for spec in &vocabulary {
            let id = graph_store::upsert_concept(
                conn,
                &spec.name,
                &spec.category,
                "approved",
                &spec.aliases,
            )?;
            concept_ids.insert(spec.name.clone(), id);
        }
        Ok(())
    })?;
    let model_version = settings.embeddings.model_name.clone();
    let processing_version = settings.pipeline.processing_version.clone();
    let mut to_process = Vec::new();
    for (path, hash) in &hashes {
        if !force && graph_store::state_matches(&conn, path, hash, &model_version, &processing_version)? {
            stats.skipped += 1;
        } else {
            to_process.push(path.clone());
        }
    }
    let keep: Vec<String> = hashes.keys().cloned().collect();
    // Taken before delete_missing so a deletion-only run still differs from
    // `keep`. Comparing after the delete hides that change and leaves links
    // on unchanged Articles pointing at a removed target.
    let prev_inventory: BTreeSet<String> = crate::storage::list_article_paths(&conn)?
        .into_iter()
        .map(|article| article.path)
        .collect();
    stats.removed = graph_store::delete_missing(&conn, &keep)?;

    let nlp = if to_process.is_empty() {
        None
    } else {
        Some(crate::spacy_nlp::load_pipeline(
            &settings.extraction.spacy_model,
            &vocabulary,
        )?)
    };
    let mut parsed_by_path = BTreeMap::new();
    let mut articles_by_path = BTreeMap::new();
    for article in crate::storage::list_article_paths(&conn)? {
        articles_by_path.insert(article.path, article.id);
    }
    for rel in &to_process {
        let text = fs::read_to_string(articles_dir.join(rel))
            .map_err(|err| format!("failed to read '{rel}': {err}"))?;
        let parsed = parse::parse_article(rel, &text);
        let id = graph_store::upsert_article(
            &conn,
            rel,
            hashes.get(rel).map(String::as_str).unwrap_or(""),
            &parsed.title,
            &parsed.frontmatter.author,
            &parsed.frontmatter.source_url,
            &parsed.frontmatter.published_at,
            &parsed.frontmatter.tags,
            &parsed.frontmatter.reading_time,
            &parsed.frontmatter.post_id,
            &parsed.frontmatter.email_digest_subject,
        )?;
        articles_by_path.insert(rel.clone(), id);
        parsed_by_path.insert(rel.clone(), parsed);
    }
    let all_paths: Vec<String> = articles_by_path.keys().cloned().collect();
    let categories: BTreeMap<&str, &str> = vocabulary.iter().map(|spec| (spec.name.as_str(), spec.category.as_str())).collect();
    for rel in &to_process {
        let parsed = parsed_by_path.get(rel).unwrap();
        let article_id = articles_by_path[rel];
        let rel_path = rel.clone();
        let content_hash = hashes.get(rel).cloned().unwrap_or_default();
        graph_store::with_savepoint(&conn, "article", |conn| {
            graph_store::remove_stages(conn, &rel_path, ARTICLE_STAGES)?;
            let chunks = chunk::chunk_prose(&parsed.prose_blocks, &settings.chunking, &mut |text| {
                encoder.count_tokens(text)
            });
            let stored = graph_store::replace_chunks(
                conn,
                article_id,
                &chunks
                    .iter()
                    .map(|chunk| {
                        (
                            chunk.position,
                            chunk.heading_path.clone(),
                            chunk.text.clone(),
                            chunk.token_count,
                        )
                    })
                    .collect::<Vec<_>>(),
            )?;
            stats.chunks_stored += stored.len();
            store_mentions(
                conn,
                article_id,
                parsed,
                &chunks,
                &stored,
                &matchers,
                &vocabulary,
                &categories,
                &alias_index,
                &mut concept_ids,
                settings.relationships.salient_min_count,
                settings.extraction.max_candidate_noun_phrases,
                nlp.as_ref()
                    .ok_or_else(|| "the spaCy model is loaded when an article is processed".to_string())?,
                &processing_version,
                &mut stats,
            )?;
            let links = parse::resolve_links(parsed, &all_paths);
            let rows = link_rows(links, &articles_by_path);
            graph_store::replace_links(conn, article_id, &rows, &processing_version)?;
            graph_store::record_state(
                conn,
                &rel_path,
                &content_hash,
                ARTICLE_STAGES,
                &model_version,
                &processing_version,
            )?;
            Ok(())
        })?;
        stats.processed += 1;
    }

    let keep_set: BTreeSet<String> = keep.iter().cloned().collect();
    if prev_inventory != keep_set {
        refresh_stored_links(
            &conn,
            articles_dir,
            &keep,
            &to_process,
            &articles_by_path,
            &processing_version,
        )?;
    }

    let chunk_rows = graph_store::list_chunks(&conn)?;
    let inputs: Vec<String> = chunk_rows
        .iter()
        .map(|chunk| embed::embedding_input(&chunk.heading_path, &chunk.text))
        .collect();
    let matrix = embed_matrix(&conn, &inputs, &model_version, encoder, &mut stats)?;
    for (index, chunk) in chunk_rows.iter().enumerate() {
        graph_store::set_embedding_index(&conn, chunk.id, index as i64)?;
    }
    graph_store::save_npy(&settings.paths.embeddings_path, &matrix)?;

    let meta: Vec<ChunkMeta> = chunk_rows
        .iter()
        .map(|chunk| ChunkMeta {
            chunk_id: chunk.id,
            article_id: chunk.article_id,
            heading_path: chunk.heading_path.clone(),
        })
        .collect();
    let matrix_f64: Vec<Vec<f64>> = matrix
        .iter()
        .map(|row| row.iter().map(|value| *value as f64).collect())
        .collect();
    let pairs = similarity::compute_article_pair_matches(
        &matrix_f64,
        &meta,
        settings.relationships.top_k_chunk_matches,
        settings.relationships.minimum_chunk_similarity,
    );
    let mut similarity_rows = Vec::new();
    for pair in &pairs {
        for item in &pair.matches {
            similarity_rows.push((item.source_chunk_id, item.target_chunk_id, item.score));
        }
    }
    stats.chunk_similarity_pairs = similarity_rows.len();
    let mut details = graph_store::concept_details(&conn)?;
    for article_id in graph_store::article_ids(&conn)? {
        details.entry(article_id).or_default();
    }
    let links = graph_store::resolved_links(&conn)?;
    let built = relationships::build_relationships(
        &pairs,
        &details,
        &links,
        &(&settings.relationships).into(),
        &processing_version,
    );
    graph_store::with_transaction(&conn, |conn| {
        for path in hashes.keys() {
            graph_store::remove_stages(conn, path, GRAPH_STAGES)?;
        }
        graph_store::replace_relationships(conn, &built.records)?;
        graph_store::replace_similarities(conn, &similarity_rows, &model_version, &processing_version)?;
        graph_store::replace_pair_diagnostics(conn, &built.diagnostics)?;
        Ok(())
    })?;
    graph_store::rebuild_fts(&conn)?;
    graph_store::delete_unmentioned_candidates(&conn)?;
    stats.relationships = built.records.len();
    stats.concepts_stored = graph_store::count_concepts(&conn)?;
    let exported = crate::export::write_all(&conn, settings)?;
    stats.concept_pages = exported.concept_pages;
    stats.related_reports = exported.related_reports;
    stats.vault_article_notes = exported.vault.article_notes;
    stats.vault_concept_pages = exported.vault.concept_pages;
    stats.vault_files = exported.vault.files_written;
    graph_store::append_stages(
        &conn,
        &hashes,
        GRAPH_STAGES,
        &model_version,
        &processing_version,
    )?;
    let _ = ConceptMentionStats::default();
    Ok(stats)
}

fn store_mentions(
    conn: &rusqlite::Connection,
    article_id: i64,
    parsed: &ParsedArticle,
    chunks: &[Chunk],
    stored: &[(i64, usize, String, String)],
    matchers: &[vocab::ConceptMatcher],
    vocabulary: &[ConceptSpec],
    categories: &BTreeMap<&str, &str>,
    alias_index: &BTreeMap<String, String>,
    concept_ids: &mut BTreeMap<String, i64>,
    salient_min_count: i64,
    max_candidates: i64,
    nlp: &spacy::Language,
    processing_version: &str,
    stats: &mut RunStats,
) -> Result<(), String> {
    let _ = (chunks, vocabulary);
    let mut mentions: BTreeMap<String, (i64, bool, Vec<String>)> = BTreeMap::new();
    let blocks = std::iter::once(parse::ProseBlock {
        heading_path: String::new(),
        text: parsed.title.clone(),
        raw_line: format!("# {}", parsed.title),
        kind: "heading".into(),
    })
    .chain(parsed.prose_blocks.iter().cloned());
    for block in blocks {
        let hits = vocab::find_mentions(&block.text, matchers)?;
        for hit in hits {
            let entry = mentions.entry(hit.concept).or_insert((0, false, Vec::new()));
            entry.0 += 1;
            if block.kind == "heading" {
                entry.1 = true;
            }
            if entry.2.len() < 2 && parsed.raw_text.contains(&block.raw_line) && !entry.2.contains(&block.raw_line) {
                let mut quote = block.raw_line.trim().to_string();
                if quote.len() > 240 {
                    let mut end = 240;
                    while end > 0 && !quote.is_char_boundary(end) {
                        end -= 1;
                    }
                    quote.truncate(end);
                }
                if quote.len() >= 12 {
                    entry.2.push(quote);
                }
            }
        }
    }
    let mut rows = Vec::new();
    for (name, (frequency, in_heading, quotes)) in &mentions {
        let id = concept_id(conn, concept_ids, name, categories.get(name.as_str()).copied().unwrap_or("concept"), "approved")?;
        rows.push((id, *frequency, *in_heading, *frequency >= salient_min_count || *in_heading, quotes.clone()));
    }
    let mut tag_ids = Vec::new();
    for tag in &parsed.frontmatter.tags {
        if let Some(canonical) = alias_index.get(&vocab::normalize_label(tag)) {
            tag_ids.push(concept_id(
                conn,
                concept_ids,
                canonical,
                categories.get(canonical.as_str()).copied().unwrap_or("concept"),
                "approved",
            )?);
        }
    }
    graph_store::replace_article_mentions(conn, article_id, &rows, &tag_ids, processing_version)?;

    for (chunk_id, _, _, text) in stored {
        let hits = vocab::find_mentions(text, matchers)?;
        let mut counts: BTreeMap<String, i64> = BTreeMap::new();
        for hit in hits {
            *counts.entry(hit.concept).or_insert(0) += 1;
        }
        for (name, frequency) in counts {
            let id = concept_id(conn, concept_ids, &name, categories.get(name.as_str()).copied().unwrap_or("concept"), "approved")?;
            graph_store::add_chunk_mention(conn, *chunk_id, id, frequency, VOCAB_MATCH, processing_version)?;
        }
    }

    let texts: Vec<String> = stored
        .iter()
        .map(|(_, _, _, text)| strip_markdown(text))
        .collect();
    let linguistics = crate::spacy_nlp::read_chunks(nlp, &texts, alias_index)?;
    for (index, read) in linguistics.iter().enumerate() {
        for (name, frequency) in &read.ruler {
            let id = concept_id(
                conn,
                concept_ids,
                name,
                categories.get(name.as_str()).copied().unwrap_or("concept"),
                "approved",
            )?;
            graph_store::add_chunk_mention(
                conn,
                stored[index].0,
                id,
                *frequency,
                ENTITY_RULER,
                processing_version,
            )?;
        }
        for (name, frequency) in &read.ner {
            let id = concept_id(conn, concept_ids, name, "candidate", "candidate")?;
            graph_store::add_chunk_mention(
                conn,
                stored[index].0,
                id,
                *frequency,
                SPACY_NER,
                processing_version,
            )?;
        }
    }
    let phrases: Vec<Vec<String>> = linguistics
        .iter()
        .map(|read| read.noun_chunks.clone())
        .collect();
    for candidate in candidates::extract_candidate_mentions(
        &texts,
        &phrases,
        alias_index,
        max_candidates.max(0) as usize,
    ) {
        let id = concept_id(conn, concept_ids, &candidate.name, "candidate", "candidate")?;
        stats.candidate_concepts += 1;
        for (index, frequency) in candidate.counts {
            graph_store::add_chunk_mention(
                conn,
                stored[index].0,
                id,
                frequency,
                NOUN_PHRASE,
                processing_version,
            )?;
        }
    }
    Ok(())
}

fn concept_id(
    conn: &rusqlite::Connection,
    cache: &mut BTreeMap<String, i64>,
    name: &str,
    category: &str,
    status: &str,
) -> Result<i64, String> {
    if let Some(id) = cache.get(name) {
        return Ok(*id);
    }
    let id = graph_store::upsert_concept(conn, name, category, status, &[])?;
    cache.insert(name.to_string(), id);
    Ok(id)
}

fn embed_matrix(
    conn: &rusqlite::Connection,
    inputs: &[String],
    model_version: &str,
    encoder: &mut dyn embed::TextEncoder,
    stats: &mut RunStats,
) -> Result<Vec<Vec<f32>>, String> {
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    let hashes: Vec<String> = inputs.iter().map(|text| sha256_text(text)).collect();
    let mut matrix = vec![vec![0.0; EMBEDDING_DIM]; inputs.len()];
    let mut misses = Vec::new();
    for (index, hash) in hashes.iter().enumerate() {
        if let Some(bytes) = graph_store::cache_get(conn, model_version, hash)? {
            if bytes.len() == EMBEDDING_DIM * 4 {
                let mut row = vec![0.0; EMBEDDING_DIM];
                for (slot, chunk) in row.iter_mut().zip(bytes.chunks_exact(4)) {
                    *slot = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                }
                matrix[index] = row;
                stats.embeddings_cached += 1;
                continue;
            }
        }
        misses.push(index);
    }
    if !misses.is_empty() {
        let texts: Vec<String> = misses.iter().map(|index| inputs[*index].clone()).collect();
        let encoded = encoder.encode(&texts)?;
        if encoded.len() != misses.len() {
            return Err(format!(
                "encoder returned {} vectors for {} chunks",
                encoded.len(),
                misses.len()
            ));
        }
        for (row_index, index) in misses.iter().enumerate() {
            let row = normalize_dim(&encoded[row_index]);
            let mut bytes = Vec::with_capacity(row.len() * 4);
            for value in &row {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            graph_store::cache_put(conn, model_version, &hashes[*index], row.len() as i64, &bytes)?;
            matrix[*index] = row;
        }
        stats.embeddings_encoded += misses.len();
    }
    Ok(matrix.into_iter().map(|row| embed::l2_normalize(&row)).collect())
}

fn normalize_dim(row: &[f32]) -> Vec<f32> {
    let mut out = row.to_vec();
    out.resize(EMBEDDING_DIM, 0.0);
    out.truncate(EMBEDDING_DIM);
    out
}

/// Article Markdown files directly under `dir` (no subfolders).
pub(crate) fn scan_root_articles(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let entries = fs::read_dir(dir).map_err(|err| {
        format!(
            "failed to read articles directory '{}': {err}",
            dir.display()
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|err| {
            format!(
                "failed to read entry under '{}': {err}",
                dir.display()
            )
        })?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

pub(crate) fn scan_articles(dir: &Path, exclude: &[String]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let excluded: BTreeSet<&str> = exclude.iter().map(String::as_str).collect();
    walk(dir, dir, &excluded, &mut files)?;
    files.sort();
    Ok(files)
}

fn walk(root: &Path, dir: &Path, exclude: &BTreeSet<&str>, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|err| {
        format!(
            "failed to read articles directory '{}': {err}",
            dir.display()
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|err| {
            format!(
                "failed to read entry under '{}': {err}",
                dir.display()
            )
        })?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || exclude.contains(name.as_ref()) {
            continue;
        }
        if path.is_dir() {
            walk(root, &path, exclude, files)?;
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            files.push(path);
        }
    }
    Ok(())
}

fn refresh_stored_links(
    conn: &rusqlite::Connection,
    articles_dir: &Path,
    keep: &[String],
    skip: &[String],
    articles_by_path: &BTreeMap<String, i64>,
    processing_version: &str,
) -> Result<(), String> {
    let all_paths: Vec<String> = keep.to_vec();
    for rel in keep {
        if skip.iter().any(|path| path == rel) {
            continue;
        }
        let Some(&article_id) = articles_by_path.get(rel) else {
            continue;
        };
        let text = fs::read_to_string(articles_dir.join(rel))
            .map_err(|err| format!("failed to read '{rel}': {err}"))?;
        let parsed = parse::parse_article(rel, &text);
        let links = parse::resolve_links(&parsed, &all_paths);
        let rows = link_rows(links, articles_by_path);
        graph_store::replace_links(conn, article_id, &rows, processing_version)?;
        graph_store::remove_stages(conn, rel, GRAPH_STAGES)?;
    }
    Ok(())
}

fn link_rows(
    links: Vec<parse::LinkRef>,
    articles_by_path: &BTreeMap<String, i64>,
) -> Vec<graph_store::ArticleLinkRow> {
    links
        .into_iter()
        .map(|link| {
            let target_article_id = link
                .target_article_path
                .as_ref()
                .and_then(|path| articles_by_path.get(path).copied());
            graph_store::ArticleLinkRow {
                link_type: link.link_type,
                target: link.target,
                label: link.label,
                source_heading_path: link.source_heading_path,
                target_article_id,
                target_article_path: link.target_article_path,
            }
        })
        .collect()
}

pub(crate) fn rel_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|err| format!("failed to read '{}': {err}", path.display()))?;
    Ok(sha256_text_bytes(&bytes))
}

fn sha256_text(text: &str) -> String {
    sha256_text_bytes(text.as_bytes())
}

pub(crate) fn sha256_text_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
struct FixedEncoder;

#[cfg(test)]
impl embed::TextEncoder for FixedEncoder {
    fn encode(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        Ok(texts.iter().map(|_| vec![1.0; EMBEDDING_DIM]).collect())
    }

    fn count_tokens(&mut self, text: &str) -> usize {
        chunk::whitespace_tokens(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::load_settings;

    #[test]
    fn scan_articles_surfaces_unreadable_directories() {
        let root = std::env::temp_dir().join(format!("kg-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let blocked = root.join("blocked");
        fs::create_dir(&blocked).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&blocked).unwrap().permissions();
            perms.set_mode(0o000);
            fs::set_permissions(&blocked, perms).unwrap();
        }
        let result = scan_articles(&root, &[]);
        #[cfg(unix)]
        {
            assert!(result.is_err(), "{result:?}");
        }
        #[cfg(not(unix))]
        {
            let _ = result;
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_small_article_is_stored_without_calling_minilm() {
        let root = std::env::temp_dir().join(format!("kg-run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("articles")).unwrap();
        fs::create_dir_all(root.join("config")).unwrap();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        fs::copy(manifest.join("config/settings.yaml"), root.join("config/settings.yaml")).unwrap();
        fs::copy(manifest.join("config/concepts.yaml"), root.join("config/concepts.yaml")).unwrap();
        fs::copy(
            manifest.join("config/corpus-vocabulary.yaml"),
            root.join("config/corpus-vocabulary.yaml"),
        )
        .unwrap();
        let mut settings_text = fs::read_to_string(root.join("config/settings.yaml")).unwrap();
        settings_text = settings_text
            .replace("articles_dir: articles", "articles_dir: articles")
            .replace("database_path: data/knowledge.db", "database_path: data/knowledge.db");
        let articles = root.join("articles");
        let database = root.join("data").join("knowledge.db");
        let embeddings = root.join("data").join("embeddings.npy");
        settings_text = settings_text
            .replace("articles_dir: articles", &format!("articles_dir: {}", articles.display()))
            .replace(
                "database_path: data/knowledge.db",
                &format!("database_path: {}", database.display()),
            )
            .replace(
                "embeddings_path: data/embeddings.npy",
                &format!("embeddings_path: {}", embeddings.display()),
            )
            .replace(
                "concepts_config: config/concepts.yaml",
                &format!("concepts_config: {}", root.join("config/concepts.yaml").display()),
            )
            .replace(
                "corpus_vocabulary_config: config/corpus-vocabulary.yaml",
                &format!(
                    "corpus_vocabulary_config: {}",
                    root.join("config/corpus-vocabulary.yaml").display()
                ),
            )
            .replace(
                "concepts_dir: concepts",
                &format!("concepts_dir: {}", root.join("concepts").display()),
            )
            .replace(
                "vault_dir: vault",
                &format!("vault_dir: {}", root.join("vault").display()),
            );
        fs::write(root.join("config/settings.yaml"), settings_text).unwrap();
        fs::write(
            root.join("articles/personal-ai-agent.md"),
            "# Personal\n\nA Personal AI Agent keeps the local notes and the private history of every conversation the operator starts on this machine during the week.\n",
        )
        .unwrap();
        let settings = load_settings(&root.join("config/settings.yaml")).unwrap();
        let mut encode = FixedEncoder;
        let stats = run_pipeline(&settings, true, &mut encode).unwrap();
        assert_eq!(stats.processed, 1);
        assert!(stats.chunks_stored >= 1);
        assert!(stats.concepts_stored > 0);
        assert!(stats.concept_pages >= 1);
        assert!(stats.related_reports >= 1);
        assert!(root.join("concepts").join("ai-agents.md").is_file());
        assert!(root.join("vault/articles/personal-ai-agent.md").is_file());
        let stages: String = rusqlite::Connection::open(&database)
            .unwrap()
            .query_row(
                "SELECT stages_completed FROM processing_state WHERE path = 'personal-ai-agent.md'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stages.contains("\"7\""), "{stages}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_an_article_refreshes_links_from_unchanged_articles() {
        let root = std::env::temp_dir().join(format!("kg-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("articles")).unwrap();
        fs::create_dir_all(root.join("config")).unwrap();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        fs::copy(manifest.join("config/settings.yaml"), root.join("config/settings.yaml")).unwrap();
        fs::copy(manifest.join("config/concepts.yaml"), root.join("config/concepts.yaml")).unwrap();
        fs::copy(
            manifest.join("config/corpus-vocabulary.yaml"),
            root.join("config/corpus-vocabulary.yaml"),
        )
        .unwrap();
        let articles = root.join("articles");
        let database = root.join("data").join("knowledge.db");
        let embeddings = root.join("data").join("embeddings.npy");
        let settings_text = fs::read_to_string(root.join("config/settings.yaml"))
            .unwrap()
            .replace("articles_dir: articles", &format!("articles_dir: {}", articles.display()))
            .replace(
                "database_path: data/knowledge.db",
                &format!("database_path: {}", database.display()),
            )
            .replace(
                "embeddings_path: data/embeddings.npy",
                &format!("embeddings_path: {}", embeddings.display()),
            )
            .replace(
                "concepts_config: config/concepts.yaml",
                &format!("concepts_config: {}", root.join("config/concepts.yaml").display()),
            )
            .replace(
                "corpus_vocabulary_config: config/corpus-vocabulary.yaml",
                &format!(
                    "corpus_vocabulary_config: {}",
                    root.join("config/corpus-vocabulary.yaml").display()
                ),
            )
            .replace(
                "concepts_dir: concepts",
                &format!("concepts_dir: {}", root.join("concepts").display()),
            )
            .replace(
                "vault_dir: vault",
                &format!("vault_dir: {}", root.join("vault").display()),
            );
        fs::write(root.join("config/settings.yaml"), settings_text).unwrap();
        fs::write(
            root.join("articles/source.md"),
            "# Source\n\nA Personal AI Agent keeps the local notes. See [the other note](other.md) for the private history of every conversation the operator starts on this machine during the week.\n",
        )
        .unwrap();
        fs::write(
            root.join("articles/other.md"),
            "# Other\n\nThe other note stores the private history of every conversation the operator starts on this machine during the week.\n",
        )
        .unwrap();
        let settings = load_settings(&root.join("config/settings.yaml")).unwrap();
        let mut encode = FixedEncoder;
        run_pipeline(&settings, true, &mut encode).unwrap();
        let resolved_link = |conn: &rusqlite::Connection| -> (i64, Option<i64>) {
            conn.query_row(
                "SELECT resolved, target_article_id FROM article_links
                 WHERE link_type = 'markdown_link' AND target = 'other.md'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
        };
        {
            let conn = rusqlite::Connection::open(&database).unwrap();
            let (resolved, target_id) = resolved_link(&conn);
            assert_eq!(resolved, 1, "the first run should resolve the link");
            assert!(target_id.is_some());
        }
        fs::remove_file(root.join("articles/other.md")).unwrap();
        let mut encode = FixedEncoder;
        run_pipeline(&settings, false, &mut encode).unwrap();
        let conn = rusqlite::Connection::open(&database).unwrap();
        let (resolved, target_id) = resolved_link(&conn);
        assert_eq!(resolved, 0, "{resolved} target={target_id:?}");
        assert!(target_id.is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
