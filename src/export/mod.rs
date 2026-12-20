//! Concept pages, related-article reports, and the standalone Obsidian vault.
//!
//! The writers read the SQLite graph. They do not parse the corpus again
//! except to copy each article body into its vault note.

mod names;
mod render;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::settings::Settings;

const RELATIONSHIP_ORDER: [&str; 4] = [
    "RELATED_TO",
    "SHARES_CONCEPT",
    "SEMANTICALLY_SIMILAR",
    "LINKS_TO",
];

#[derive(Clone, Debug)]
pub struct ExportStats {
    pub concept_pages: usize,
    pub related_reports: usize,
    pub vault: VaultStats,
}

#[derive(Clone, Debug)]
pub struct VaultStats {
    pub files_written: usize,
    pub article_notes: usize,
    pub concept_pages: usize,
    pub data_files: usize,
}

#[derive(Clone, Debug)]
pub struct ArticleRow {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub author: String,
    pub source_url: String,
    pub published_at: String,
    pub content_hash: String,
    pub reading_time: String,
    pub post_id: String,
    pub email_digest_subject: String,
}

#[derive(Clone, Debug)]
pub struct RelatedEdge {
    pub source_id: i64,
    pub target_id: i64,
    pub relationship_type: String,
    pub score: f64,
    pub evidence: Vec<Value>,
    pub extraction_method: String,
}

impl RelatedEdge {
    fn partner(&self, article_id: i64) -> i64 {
        if self.source_id == article_id {
            self.target_id
        } else {
            self.source_id
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportBundle {
    pub articles: Vec<ArticleRow>,
    pub article_targets: Vec<(i64, String)>,
    pub source_article_targets: Vec<(i64, String)>,
    pub report_basenames: Vec<(i64, String)>,
    pub concept_slug_by_name: Vec<(String, String)>,
    /// `(concept id, concept name, filename stem)`.
    pub concept_files: Vec<(i64, String, String)>,
}

impl ExportBundle {
    fn article(&self, id: i64) -> Option<&ArticleRow> {
        self.articles.iter().find(|article| article.id == id)
    }

    fn target<'a>(&'a self, pairs: &'a [(i64, String)], id: i64) -> Option<&'a str> {
        pairs
            .iter()
            .find(|(article_id, _)| *article_id == id)
            .map(|(_, value)| value.as_str())
    }
}

pub fn write_all(conn: &Connection, settings: &Settings) -> Result<ExportStats, String> {
    let reports_dir = export_related_dir(settings);
    ensure_export_paths_safe(
        &settings.paths.articles_dir,
        settings.paths.library_home.as_deref(),
        &[
            settings.paths.concepts_dir.as_path(),
            reports_dir.as_path(),
            settings.paths.vault_dir.as_path(),
        ],
    )?;
    let bundle = load_export_bundle(conn)?;
    let concept_pages = write_concept_pages(conn, &settings.paths.concepts_dir, &bundle)?;
    let reports = write_related_reports(
        conn,
        &reports_dir,
        clamp_top_n(settings.export.related_top_n),
        &bundle,
    )?;
    let vault = write_vault(conn, settings, &bundle)?;
    Ok(ExportStats {
        concept_pages: concept_pages.len(),
        related_reports: reports.len(),
        vault,
    })
}

pub fn export_related_dir(settings: &Settings) -> PathBuf {
    settings
        .paths
        .concepts_dir
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("export")
        .join("related")
}

fn clamp_top_n(value: i64) -> usize {
    usize::try_from(value).unwrap_or(0)
}

/// Printable related-article report for one article.
///
/// `query` is an article id, a stored path, a unique file stem, or an exact title.
pub fn render_report(conn: &Connection, query: &str, top_n: usize) -> Result<String, String> {
    let bundle = load_export_bundle(conn)?;
    let article = find_article(&bundle.articles, query)
        .cloned()
        .ok_or_else(|| format!("no article matches '{query}'."))?;
    let edges = load_related_edges(conn, article.id)?;
    Ok(render::render_related_report(
        &article, &edges, top_n, &bundle,
    ))
}

pub fn find_article<'a>(articles: &'a [ArticleRow], query: &str) -> Option<&'a ArticleRow> {
    let stripped = query.trim();
    if !stripped.is_empty() && stripped.chars().all(|ch| ch.is_ascii_digit()) {
        if let Ok(target_id) = stripped.parse::<i64>() {
            if let Some(article) = articles.iter().find(|article| article.id == target_id) {
                return Some(article);
            }
        }
    }
    let lowered = stripped.to_ascii_lowercase();
    if let Some(article) = articles
        .iter()
        .find(|article| article.path.to_ascii_lowercase() == lowered)
    {
        return Some(article);
    }
    let stem_matches: Vec<&ArticleRow> = articles
        .iter()
        .filter(|article| names::article_stem(&article.path).to_ascii_lowercase() == lowered)
        .collect();
    if stem_matches.len() == 1 {
        return Some(stem_matches[0]);
    }
    articles
        .iter()
        .find(|article| !article.title.is_empty() && article.title.to_ascii_lowercase() == lowered)
}

fn write_concept_pages(
    conn: &Connection,
    concepts_dir: &Path,
    bundle: &ExportBundle,
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(concepts_dir).map_err(|err| {
        format!(
            "failed to create '{}': {err}",
            concepts_dir.display()
        )
    })?;
    let keep = bundle
        .concept_files
        .iter()
        .map(|(_, _, filename)| filename.clone())
        .collect();
    prune_stale_markdown(concepts_dir, &keep)?;
    let mut written = Vec::new();
    for (concept_id, _, filename) in &bundle.concept_files {
        let page = load_concept_page(conn, *concept_id)?;
        let path = concepts_dir.join(format!("{filename}.md"));
        let text = render::render_concept_page(
            &page.name,
            &page.category,
            &page.status,
            &page.aliases,
            &page.articles,
            &bundle.source_article_targets,
        );
        write_text(&path, &text)?;
        written.push(path);
    }
    Ok(written)
}

fn write_related_reports(
    conn: &Connection,
    export_dir: &Path,
    top_n: usize,
    bundle: &ExportBundle,
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(export_dir)
        .map_err(|err| format!("failed to create '{}': {err}", export_dir.display()))?;
    let keep = bundle
        .report_basenames
        .iter()
        .map(|(_, name)| name.clone())
        .collect();
    prune_stale_markdown(export_dir, &keep)?;
    let mut written = Vec::new();
    for article in &bundle.articles {
        let edges = load_related_edges(conn, article.id)?;
        let filename = bundle
            .target(&bundle.report_basenames, article.id)
            .unwrap_or("untitled");
        let path = export_dir.join(format!("{filename}.md"));
        write_text(
            &path,
            &render::render_related_report(article, &edges, top_n, bundle),
        )?;
        written.push(path);
    }
    Ok(written)
}

fn write_vault(conn: &Connection, settings: &Settings, bundle: &ExportBundle) -> Result<VaultStats, String> {
    let vault_dir = &settings.paths.vault_dir;
    let version = &settings.pipeline.processing_version;
    let mut stats = VaultStats {
        files_written: 0,
        article_notes: write_article_notes(conn, vault_dir, &settings.paths.articles_dir, bundle, version)?,
        concept_pages: write_vault_concept_pages(conn, vault_dir, bundle, version)?,
        data_files: write_vault_data(conn, vault_dir, bundle, settings, version)?,
    };
    write_vault_readme(vault_dir, bundle, settings, version)?;
    let obsidian_files = write_vault_obsidian_config(vault_dir)?;
    stats.files_written =
        stats.article_notes + stats.concept_pages + stats.data_files + 1 + obsidian_files;
    Ok(stats)
}

fn write_article_notes(
    conn: &Connection,
    vault_dir: &Path,
    articles_dir: &Path,
    bundle: &ExportBundle,
    processing_version: &str,
) -> Result<usize, String> {
    let notes_dir = vault_dir.join("articles");
    fs::create_dir_all(&notes_dir)
        .map_err(|err| format!("failed to create '{}': {err}", notes_dir.display()))?;
    let keep = bundle
        .article_targets
        .iter()
        .map(|(_, target)| target.clone())
        .collect();
    prune_vault_article_notes(&notes_dir, &keep)?;
    for article in &bundle.articles {
        let target = bundle
            .target(&bundle.article_targets, article.id)
            .map(str::to_string)
            .unwrap_or_else(|| format!("articles/{}", names::article_stem(&article.path)));
        let note_path = vault_dir.join(format!("{target}.md"));
        let source = articles_dir.join(&article.path);
        let body = if source.is_file() {
            let text = fs::read_to_string(&source).map_err(|err| {
                format!("failed to read '{}': {err}", source.display())
            })?;
            crate::parse::parse_article(&article.path, &text)
                .body
                .trim_end()
                .to_string()
        } else {
            format!(
                "(source file articles/{} is no longer present)",
                article.path
            )
        };
        let mut lines = article_note_frontmatter(article, processing_version);
        lines.push(String::new());
        lines.push(body);
        lines.extend(concept_section(
            &load_article_mentions(conn, article.id)?,
            bundle,
        ));
        let related = load_related_edges(conn, article.id)?
            .into_iter()
            .filter(|edge| RELATIONSHIP_ORDER.contains(&edge.relationship_type.as_str()))
            .take(50)
            .collect::<Vec<_>>();
        lines.extend(related_section(article, &related, bundle));
        lines.push(String::new());
        write_text(&note_path, &lines.join("\n"))?;
    }
    Ok(bundle.articles.len())
}

fn article_note_frontmatter(article: &ArticleRow, processing_version: &str) -> Vec<String> {
    let mut lines = vec!["---".to_string(), format!("title: {}", render::yaml_str(&article.title))];
    if !article.author.is_empty() {
        lines.push(format!("author: {}", render::yaml_str(&article.author)));
    }
    if !article.published_at.is_empty() {
        lines.push(format!(
            "published: {}",
            render::yaml_str(&article.published_at)
        ));
    }
    if !article.source_url.is_empty() {
        lines.push(format!(
            "original_url: {}",
            render::yaml_str(&article.source_url)
        ));
    }
    if !article.reading_time.is_empty() {
        lines.push(format!(
            "reading_time: {}",
            render::yaml_str(&article.reading_time)
        ));
    }
    if !article.post_id.is_empty() {
        lines.push(format!(
            "medium_post_id: {}",
            render::yaml_str(&article.post_id)
        ));
    }
    if !article.email_digest_subject.is_empty() {
        lines.push(format!(
            "email_digest_subject: {}",
            render::yaml_str(&article.email_digest_subject)
        ));
    }
    lines.push(format!(
        "source_file: articles/{}",
        article.path
    ));
    lines.push(format!("content_sha256: {}", article.content_hash));
    lines.push("type: article".to_string());
    lines.push("tags:".to_string());
    lines.push("  - medium-article".to_string());
    lines.push(format!("processing_version: {processing_version}"));
    lines.push("---".to_string());
    lines
}

struct Mention {
    name: String,
    frequency: i64,
    salient: bool,
    quotes: Vec<String>,
}

fn concept_section(mentions: &[Mention], bundle: &ExportBundle) -> Vec<String> {
    let mut lines = vec![String::new(), "## Concepts".to_string(), String::new()];
    if mentions.is_empty() {
        lines.push("_No vocabulary concepts detected._".to_string());
        return lines;
    }
    for mention in mentions {
        let slug = bundle
            .concept_slug_by_name
            .iter()
            .find(|(name, _)| name == &mention.name)
            .map(|(_, slug)| slug.clone())
            .unwrap_or_else(|| mention.name.clone());
        let flag = if mention.salient {
            "salient"
        } else if mention.frequency > 0 {
            "passing"
        } else {
            "mention"
        };
        lines.push(format!(
            "- [[concepts/{slug}|{}]] — {}× ({flag})",
            mention.name, mention.frequency
        ));
        if let Some(quote) = mention.quotes.first() {
            lines.push(format!("  - > {quote}"));
        }
    }
    lines
}

fn related_section(article: &ArticleRow, edges: &[RelatedEdge], bundle: &ExportBundle) -> Vec<String> {
    let mut lines = vec![
        String::new(),
        "## Related articles".to_string(),
        String::new(),
    ];
    if edges.is_empty() {
        lines.push("_No related articles._".to_string());
        return lines;
    }
    for edge in edges {
        let Some(other) = bundle.article(edge.partner(article.id)) else {
            continue;
        };
        let other_link = render::wiki_link(other, &bundle.article_targets);
        lines.push(format!(
            "- {other_link} — {} (score {:.2}, method `{}`)",
            edge.relationship_type, edge.score, edge.extraction_method
        ));
        let evidence = edge
            .evidence
            .iter()
            .filter(|item| item.get("type").and_then(Value::as_str) != Some("GENERIC_CONCEPTS_IGNORED"))
            .take(6);
        for item in evidence {
            lines.push(format!(
                "  {}",
                render::evidence_line(edge, item, &other_link, bundle)
            ));
        }
    }
    lines
}

struct ConceptDetail {
    id: i64,
    path: String,
    title: String,
    frequency: i64,
    in_heading: bool,
    salient: bool,
    quotes: Vec<String>,
}

fn write_vault_concept_pages(
    conn: &Connection,
    vault_dir: &Path,
    bundle: &ExportBundle,
    processing_version: &str,
) -> Result<usize, String> {
    let concepts_dir = vault_dir.join("concepts");
    fs::create_dir_all(&concepts_dir)
        .map_err(|err| format!("failed to create '{}': {err}", concepts_dir.display()))?;
    let keep = bundle
        .concept_files
        .iter()
        .map(|(_, _, filename)| filename.clone())
        .collect();
    prune_stale_markdown(&concepts_dir, &keep)?;
    let df_by_concept = document_frequencies(conn)?;
    let total_articles = bundle.articles.len();
    let mut count = 0;
    for (concept_id, name, filename) in &bundle.concept_files {
        let category = concept_category(conn, *concept_id)?;
        let df = df_by_concept.get(concept_id).copied().unwrap_or(0);
        let idf = if df > 0 && total_articles > 0 {
            (total_articles as f64 / df as f64).ln()
        } else {
            0.0
        };
        let generic = total_articles > 0 && (df as f64) / (total_articles as f64) > 0.5;
        let details = load_concept_article_details(conn, *concept_id)?;
        let mut lines = vec![
            "---".to_string(),
            format!("title: {}", render::yaml_str(name)),
            "type: concept".to_string(),
            format!("category: {}", render::yaml_str(&category)),
            format!("article_count: {}", details.len()),
            format!("idf: {idf:.4}"),
            format!("generic: {}", if generic { "true" } else { "false" }),
            format!("processing_version: {processing_version}"),
            "---".to_string(),
            String::new(),
            format!("# {name}"),
            String::new(),
            format!(
                "- Document frequency: {df} of {total_articles} articles{}",
                if generic {
                    " — generic concept, does not drive edges"
                } else {
                    ""
                }
            ),
            format!("- IDF weight: {idf:.4}"),
        ];
        if !details.is_empty() {
            lines.push(String::new());
            lines.push("## Articles (MENTIONS)".to_string());
            for detail in &details {
                let target = bundle
                    .target(&bundle.article_targets, detail.id)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("articles/{}", names::article_stem(&detail.path)));
                let salient = if detail.salient { "salient" } else { "passing" };
                let heading = if detail.in_heading { ", in heading" } else { "" };
                lines.push(format!(
                    "- [[{target}|{}]] — {}× ({salient}{heading})",
                    detail.title, detail.frequency
                ));
                for quote in &detail.quotes {
                    lines.push(format!("  - > {quote}"));
                }
            }
        }
        lines.push(String::new());
        write_text(&concepts_dir.join(format!("{filename}.md")), &lines.join("\n"))?;
        count += 1;
    }
    Ok(count)
}

fn write_vault_data(
    conn: &Connection,
    vault_dir: &Path,
    bundle: &ExportBundle,
    settings: &Settings,
    processing_version: &str,
) -> Result<usize, String> {
    let data_dir = vault_dir.join("data");
    fs::create_dir_all(&data_dir)
        .map_err(|err| format!("failed to create '{}': {err}", data_dir.display()))?;
    let mut nodes = Vec::new();
    for article in &bundle.articles {
        let node_id = if article.post_id.is_empty() {
            format!("path:{}", article.path)
        } else {
            article.post_id.clone()
        };
        nodes.push(json!({
            "id": node_id,
            "type": "article",
            "path": format!("articles/{}", article.path),
            "title": article.title,
            "post_id": article.post_id,
        }));
    }
    for (_, name, filename) in &bundle.concept_files {
        nodes.push(json!({
            "id": format!("concept:{filename}"),
            "type": "concept",
            "path": format!("concepts/{filename}"),
            "title": name,
        }));
    }
    let article_node_ids: HashMap<i64, String> = bundle
        .articles
        .iter()
        .map(|article| {
            let node_id = if article.post_id.is_empty() {
                format!("path:{}", article.path)
            } else {
                article.post_id.clone()
            };
            (article.id, node_id)
        })
        .collect();
    let mut edges = Vec::new();
    let mut stmt = conn
        .prepare(
            "SELECT source_id, target_id, relationship_type, score, evidence, extraction_method
             FROM article_relationships
             ORDER BY source_id, target_id, relationship_type",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(db_err)?;
    for row in rows {
        let (source_id, target_id, relationship_type, score, evidence, method) = row.map_err(db_err)?;
        let evidence_value = serde_json::from_str::<Value>(&evidence).unwrap_or(Value::Array(Vec::new()));
        let source = article_node_ids
            .get(&source_id)
            .cloned()
            .map(Value::String)
            .unwrap_or(Value::from(source_id));
        let target = article_node_ids
            .get(&target_id)
            .cloned()
            .map(Value::String)
            .unwrap_or(Value::from(target_id));
        edges.push(json!({
            "source": source,
            "target": target,
            "source_path": bundle.target(&bundle.article_targets, source_id).unwrap_or(""),
            "target_path": bundle.target(&bundle.article_targets, target_id).unwrap_or(""),
            "type": relationship_type,
            "score": score,
            "method": method,
            "evidence": evidence_value,
        }));
    }
    drop(stmt);
    let relationships = &settings.relationships;
    let graph = json!({
        "version": processing_version,
        "settings": {
            "related_to": {
                "minimum_semantic_similarity": relationships.minimum_semantic_similarity,
                "overlap_rule": {
                    "minimum_semantic_similarity": relationships.overlap_minimum_semantic_similarity,
                    "minimum_idf_sum": relationships.overlap_minimum_idf_sum,
                },
                "multi_concept_rule": {
                    "minimum_semantic_similarity": relationships.multi_minimum_semantic_similarity,
                    "minimum_shared_concepts": relationships.multi_minimum_shared_concepts,
                    "minimum_idf_sum": relationships.multi_minimum_idf_sum,
                },
            },
            "shares_concept": {
                "minimum_idf_sum": relationships.minimum_idf_sum,
                "minimum_specific_concepts": relationships.minimum_specific_concepts,
            },
            "similar_to": {
                "minimum_article_similarity": relationships.minimum_article_similarity,
            },
        },
        "nodes": nodes,
        "edges": edges,
    });
    write_text(
        &data_dir.join("graph.json"),
        &serde_json::to_string_pretty(&graph).map_err(|err| format!("failed to encode graph.json: {err}"))?,
    )?;
    let diagnostics = load_pair_diagnostics(conn)?;
    write_text(
        &data_dir.join("pair-scores.json"),
        &serde_json::to_string_pretty(&diagnostics)
            .map_err(|err| format!("failed to encode pair-scores.json: {err}"))?,
    )?;
    Ok(2)
}

fn load_pair_diagnostics(conn: &Connection) -> Result<Vec<Value>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.path, b.path, pd.semantic_score, pd.idf_weighted_jaccard,
                    pd.specific_shared, pd.generic_shared, pd.specific_idf_sum, pd.fired_rules
             FROM pair_diagnostics pd
             JOIN articles a ON a.id = pd.source_id
             JOIN articles b ON b.id = pd.target_id
             ORDER BY pd.source_id, pd.target_id",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, String>(7)?,
            ))
        })
        .map_err(db_err)?;
    let mut diagnostics = Vec::new();
    for row in rows {
        let (source_path, target_path, semantic, jaccard, specific, generic, idf_sum, rules) =
            row.map_err(db_err)?;
        diagnostics.push(json!({
            "a": source_path,
            "b": target_path,
            "semantic": semantic,
            "idf_weighted_jaccard": jaccard,
            "specific_shared": parse_json_or_empty(&specific),
            "generic_shared": parse_json_or_empty(&generic),
            "specific_idf_sum": idf_sum,
            "fired_rules": parse_json_or_empty(&rules),
        }));
    }
    Ok(diagnostics)
}

fn write_vault_readme(
    vault_dir: &Path,
    bundle: &ExportBundle,
    settings: &Settings,
    processing_version: &str,
) -> Result<(), String> {
    let related = &settings.relationships;
    let lines = [
        "# Medium Knowledge Vault".to_string(),
        String::new(),
        format!("Processing version: `{processing_version}`."),
        String::new(),
        "Standalone, offline-generated Obsidian vault. All wiki-links are".to_string(),
        "path-qualified and resolvable; all quotes are verbatim article text.".to_string(),
        String::new(),
        "## Content".to_string(),
        String::new(),
        format!(
            "- `articles/` — {} article notes with concepts and evidence",
            bundle.articles.len()
        ),
        format!(
            "- `concepts/` — {} concept pages with IDF and quotes",
            bundle.concept_files.len()
        ),
        "- `data/graph.json` — the full graph with evidence".to_string(),
        "- `data/pair-scores.json` — per-pair calibration diagnostics".to_string(),
        String::new(),
        "## Relationship rules (RELATED_TO)".to_string(),
        String::new(),
        "- explicit link between articles".to_string(),
        format!(
            "- semantic similarity ≥ {}",
            related.minimum_semantic_similarity
        ),
        format!(
            "- semantic ≥ {} and specific IDF sum ≥ {}",
            related.overlap_minimum_semantic_similarity, related.overlap_minimum_idf_sum
        ),
        format!(
            "- semantic ≥ {}, ≥ {} specific shared concepts, IDF sum ≥ {}",
            related.multi_minimum_semantic_similarity,
            related.multi_minimum_shared_concepts,
            related.multi_minimum_idf_sum
        ),
        String::new(),
        "Generic concepts (document frequency > 50%) never drive edges.".to_string(),
        String::new(),
        "Regenerate with `knowledge run` (full pipeline) or `knowledge export`.".to_string(),
        String::new(),
    ];
    write_text(&vault_dir.join("README.md"), &lines.join("\n"))
}

fn write_vault_obsidian_config(vault_dir: &Path) -> Result<usize, String> {
    let obsidian_dir = vault_dir.join(".obsidian");
    fs::create_dir_all(&obsidian_dir)
        .map_err(|err| format!("failed to create '{}': {err}", obsidian_dir.display()))?;
    let files = [
        (
            "app.json",
            json!({"alwaysUpdateLinks": true, "newLinkFormat": "shortest", "showLineNumber": true}),
        ),
        (
            "core-plugins.json",
            json!([
                "file-explorer",
                "global-search",
                "switcher",
                "graph",
                "backlink",
                "outgoing-link",
                "tag-pane",
                "page-preview",
                "note-composer",
                "command-palette",
                "outline",
                "word-count",
                "file-recovery"
            ]),
        ),
        (
            "graph.json",
            json!({
                "colorGroups": [
                    {"query": "path:articles", "color": {"a": 1, "rgb": 6176120}},
                    {"query": "path:concepts", "color": {"a": 1, "rgb": 16182432}}
                ],
                "showAttachments": false
            }),
        ),
        ("appearance.json", json!({"accentColor": ""})),
    ];
    for (filename, payload) in files {
        let text = serde_json::to_string_pretty(&payload)
            .map_err(|err| format!("failed to encode {filename}: {err}"))?;
        write_text(&obsidian_dir.join(filename), &text)?;
    }
    Ok(4)
}

fn load_export_bundle(conn: &Connection) -> Result<ExportBundle, String> {
    let articles = list_articles(conn)?;
    let paths: Vec<(i64, String)> = articles
        .iter()
        .map(|article| (article.id, article.path.clone()))
        .collect();
    let names = names::article_path_export_maps(&paths);
    let concept_rows = list_exported_concepts(conn)?;
    let filenames = names::concept_filename_map(
        &concept_rows
            .iter()
            .map(|(id, name, _, _)| (*id, name.clone()))
            .collect::<Vec<_>>(),
    );
    let filename_by_id: HashMap<i64, String> = filenames.into_iter().collect();
    let mut concept_files = Vec::new();
    let mut concept_slug_by_name = Vec::new();
    for (id, name, _, _) in &concept_rows {
        let filename = filename_by_id
            .get(id)
            .cloned()
            .unwrap_or_else(|| names::slugify(name));
        concept_slug_by_name.push((name.clone(), filename.clone()));
        concept_files.push((*id, name.clone(), filename));
    }
    Ok(ExportBundle {
        articles,
        article_targets: names.vault_wiki_targets,
        source_article_targets: names.source_wiki_targets,
        report_basenames: names.report_basenames,
        concept_slug_by_name,
        concept_files,
    })
}

pub(crate) fn list_articles(conn: &Connection) -> Result<Vec<ArticleRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, path, title, author, source_url, published_at, content_hash,
                    reading_time, post_id, email_digest_subject
             FROM articles ORDER BY path",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ArticleRow {
                id: row.get(0)?,
                path: row.get(1)?,
                title: row.get(2)?,
                author: row.get(3)?,
                source_url: row.get(4)?,
                published_at: row.get(5)?,
                content_hash: row.get(6)?,
                reading_time: row.get(7)?,
                post_id: row.get(8)?,
                email_digest_subject: row.get(9)?,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

fn list_exported_concepts(conn: &Connection) -> Result<Vec<(i64, String, String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.name, c.category, c.status FROM concepts c
             WHERE c.status = 'approved'
               AND c.id IN (
                   SELECT ac.concept_id FROM article_concepts ac
                   UNION
                   SELECT cc.concept_id FROM chunk_concepts cc
               )
             ORDER BY c.name",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
            ))
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

struct ConceptPage {
    name: String,
    category: String,
    status: String,
    aliases: Vec<String>,
    articles: Vec<(i64, String, String)>,
}

fn load_concept_page(conn: &Connection, concept_id: i64) -> Result<ConceptPage, String> {
    let mut stmt = conn
        .prepare("SELECT name, category, status FROM concepts WHERE id = ?1")
        .map_err(db_err)?;
    let mut rows = stmt.query(params![concept_id]).map_err(db_err)?;
    let Some(row) = rows.next().map_err(db_err)? else {
        return Err(format!("unknown concept id {concept_id}"));
    };
    let page = ConceptPage {
        name: row.get(0).map_err(db_err)?,
        category: row.get(1).map_err(db_err)?,
        status: row.get(2).map_err(db_err)?,
        aliases: Vec::new(),
        articles: Vec::new(),
    };
    drop(rows);
    drop(stmt);
    let mut page = page;
    let mut alias_stmt = conn
        .prepare("SELECT alias FROM concept_aliases WHERE concept_id = ?1 ORDER BY alias")
        .map_err(db_err)?;
    page.aliases = alias_stmt
        .query_map(params![concept_id], |row| row.get(0))
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    let mut article_stmt = conn
        .prepare(
            "SELECT DISTINCT a.id, a.path, a.title
             FROM articles a
             WHERE a.id IN (
                 SELECT ac.article_id FROM article_concepts ac WHERE ac.concept_id = ?1
                 UNION
                 SELECT ch.article_id FROM chunk_concepts cc
                 JOIN chunks ch ON ch.id = cc.chunk_id WHERE cc.concept_id = ?1
             )
             ORDER BY a.path",
        )
        .map_err(db_err)?;
    page.articles = article_stmt
        .query_map(params![concept_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(page)
}

fn load_concept_article_details(conn: &Connection, concept_id: i64) -> Result<Vec<ConceptDetail>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.path, a.title, ac.frequency, ac.in_heading, ac.salient, ac.quotes
             FROM article_concepts ac
             JOIN articles a ON a.id = ac.article_id
             WHERE ac.concept_id = ?1
             ORDER BY ac.frequency DESC, a.path",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![concept_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .map_err(db_err)?;
    let mut details = Vec::new();
    for row in rows {
        let (id, path, title, frequency, in_heading, salient, quotes) = row.map_err(db_err)?;
        details.push(ConceptDetail {
            id,
            path: path.clone(),
            title: if title.is_empty() { path } else { title },
            frequency,
            in_heading: in_heading != 0,
            salient: salient != 0,
            quotes: string_array(&quotes),
        });
    }
    Ok(details)
}

fn load_article_mentions(conn: &Connection, article_id: i64) -> Result<Vec<Mention>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.name, ac.frequency, ac.salient, ac.quotes
             FROM article_concepts ac
             JOIN concepts c ON c.id = ac.concept_id
             WHERE ac.article_id = ?1 AND c.status = 'approved'
             ORDER BY ac.salient DESC, ac.frequency DESC, c.name",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![article_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(db_err)?;
    let mut mentions = Vec::new();
    for row in rows {
        let (name, frequency, salient, quotes) = row.map_err(db_err)?;
        mentions.push(Mention {
            name,
            frequency,
            salient: salient != 0,
            quotes: string_array(&quotes),
        });
    }
    Ok(mentions)
}

fn load_related_edges(conn: &Connection, article_id: i64) -> Result<Vec<RelatedEdge>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT source_id, target_id, relationship_type, score, evidence, extraction_method
             FROM article_relationships
             WHERE source_id = ?1 OR target_id = ?1",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![article_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(db_err)?;
    let mut edges = Vec::new();
    for row in rows {
        let (source_id, target_id, relationship_type, score, evidence, extraction_method) =
            row.map_err(db_err)?;
        edges.push(RelatedEdge {
            source_id,
            target_id,
            relationship_type,
            score,
            evidence: match serde_json::from_str::<Value>(&evidence) {
                Ok(Value::Array(items)) => items,
                _ => Vec::new(),
            },
            extraction_method,
        });
    }
    edges.sort_by(|left, right| {
        left.relationship_type
            .cmp(&right.relationship_type)
            .then(
                right
                    .score
                    .partial_cmp(&left.score)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(right.evidence.len().cmp(&left.evidence.len()))
            .then(left.source_id.cmp(&right.source_id))
            .then(left.target_id.cmp(&right.target_id))
    });
    Ok(edges)
}

fn document_frequencies(conn: &Connection) -> Result<HashMap<i64, i64>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT concept_id, COUNT(*) FROM article_concepts
             WHERE method != 'frontmatter_tag'
             GROUP BY concept_id",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
        .map_err(db_err)?;
    rows.collect::<Result<HashMap<_, _>, _>>().map_err(db_err)
}

fn concept_category(conn: &Connection, concept_id: i64) -> Result<String, String> {
    conn.query_row(
        "SELECT category FROM concepts WHERE id = ?1",
        params![concept_id],
        |row| row.get(0),
    )
    .map_err(|err| format!("unknown concept id {concept_id}: {err}"))
}

fn string_array(text: &str) -> Vec<String> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_json_or_empty(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Array(Vec::new()))
}

fn prune_stale_markdown(directory: &Path, keep_stems: &HashSet<String>) -> Result<usize, String> {
    let mut removed = 0;
    for path in markdown_files(directory, false)? {
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        if !keep_stems.contains(stem) {
            fs::remove_file(&path)
                .map_err(|err| format!("failed to remove '{}': {err}", path.display()))?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn prune_vault_article_notes(notes_root: &Path, keep_targets: &HashSet<String>) -> Result<usize, String> {
    let Some(vault_dir) = notes_root.parent() else {
        return Ok(0);
    };
    let mut removed = 0;
    for path in markdown_files(notes_root, true)? {
        let relative = path
            .strip_prefix(vault_dir)
            .map_err(|_| format!("'{}' is outside the vault", path.display()))?;
        let rel = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let rel = rel.strip_suffix(".md").unwrap_or(&rel);
        if !keep_targets.contains(rel) {
            fs::remove_file(&path)
                .map_err(|err| format!("failed to remove '{}': {err}", path.display()))?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn markdown_files(directory: &Path, recursive: bool) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    if directory.exists() {
        collect_markdown(directory, recursive, &mut files)?;
    }
    Ok(files)
}

fn collect_markdown(directory: &Path, recursive: bool, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|err| format!("failed to read '{}': {err}", directory.display()))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("failed to read '{}': {err}", directory.display()))?;
        let path = entry.path();
        if path.is_dir() {
            if recursive {
                collect_markdown(&path, true, files)?;
            }
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            files.push(path);
        }
    }
    Ok(())
}

fn ensure_export_paths_safe(
    articles_dir: &Path,
    library_home: Option<&Path>,
    outputs: &[&Path],
) -> Result<(), String> {
    if let Some(home) = library_home {
        for output in outputs {
            if !crate::library_home::is_allowed_generated_location(output, home, articles_dir) {
                return Err(format!(
                    "Export path '{}' must be a generated subfolder of the library home '{}', not the Article root.",
                    output.display(),
                    home.display()
                ));
            }
        }
        return Ok(());
    }
    let source = resolve_path(articles_dir)?;
    for output in outputs {
        let target = resolve_path(output)?;
        if source == target {
            return Err(format!(
                "Export path '{}' must not equal articles_dir '{}'.",
                target.display(),
                source.display()
            ));
        }
        if target.starts_with(&source) {
            return Err(format!(
                "Export path '{}' cannot reside inside articles_dir '{}'.",
                target.display(),
                source.display()
            ));
        }
        if source.starts_with(&target) {
            return Err(format!(
                "Export path '{}' cannot contain articles_dir '{}'.",
                target.display(),
                source.display()
            ));
        }
    }
    Ok(())
}

fn resolve_path(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| format!("failed to read the working directory: {err}"))?
            .join(path)
    };
    let mut tail = Vec::new();
    let mut existing = absolute.clone();
    while !existing.exists() {
        let Some(parent) = existing.parent() else {
            break;
        };
        if parent == existing {
            break;
        }
        if let Some(name) = existing.file_name() {
            tail.push(name.to_os_string());
        }
        existing = parent.to_path_buf();
    }
    let mut resolved = if existing.exists() {
        fs::canonicalize(&existing)
            .map_err(|err| format!("failed to resolve '{}': {err}", existing.display()))?
    } else {
        normalize_lexical(&existing)
    };
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir => out.push("/"),
            Component::Normal(part) => out.push(part),
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
        }
    }
    out
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create '{}': {err}", parent.display()))?;
        }
    }
    fs::write(path, text).map_err(|err| format!("failed to write '{}': {err}", path.display()))
}

fn db_err(err: impl std::fmt::Display) -> String {
    format!("export database read failed: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::storage::connect_memory;

    #[test]
    fn export_refuses_a_destination_inside_articles() {
        let root = scratch("overlap");
        let articles = root.join("articles");
        fs::create_dir_all(articles.join("nested")).unwrap();
        let error = ensure_export_paths_safe(&articles, None, &[articles.join("nested").as_path()])
            .unwrap_err();
        assert!(error.contains("cannot reside inside articles_dir"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn export_writes_pages_reports_and_vault_notes() {
        let root = scratch("write");
        let articles_dir = root.join("articles");
        fs::create_dir_all(&articles_dir).unwrap();
        fs::write(
            articles_dir.join("alpha.md"),
            "# Alpha\n\nKafka brokers keep the log.\n",
        )
        .unwrap();
        let concepts_dir = root.join("concepts");
        fs::create_dir_all(&concepts_dir).unwrap();
        fs::write(concepts_dir.join("stale.md"), "old\n").unwrap();

        let conn = connect_memory().unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, author, content_hash, created_at, updated_at)
             VALUES ('alpha.md', 'Alpha', 'Ada', 'hash', 't', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO concepts (name, category, status, created_at)
             VALUES ('Apache Kafka', 'technology', 'approved', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO concept_aliases (concept_id, alias) VALUES (1, 'Kafka')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO article_concepts
             (article_id, concept_id, method, processing_version, frequency, in_heading, salient, quotes)
             VALUES (1, 1, 'vocabulary_match_longest_first', 'v4', 2, 0, 1, ?1)",
            params![r#"["Kafka brokers keep the log."]"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
             VALUES ('beta.md', 'Beta', 'hash', 't', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO article_relationships
             (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
             VALUES (1, 2, 'SHARES_CONCEPT', 0.4, ?1, 'concept_overlap', 'v4')",
            params![r#"[{"type":"SHARED_CONCEPT","concept":"Apache Kafka","source_quotes":["Kafka brokers"]}]"#],
        )
        .unwrap();

        let mut settings = Settings::default();
        settings.paths.articles_dir = articles_dir;
        settings.paths.concepts_dir = concepts_dir.clone();
        settings.paths.vault_dir = root.join("vault");
        settings.export.related_top_n = 10;
        let stats = write_all(&conn, &settings).unwrap();
        assert_eq!(stats.concept_pages, 1);
        assert_eq!(stats.related_reports, 2);
        assert_eq!(stats.vault.article_notes, 2);
        assert_eq!(stats.vault.concept_pages, 1);
        assert!(!concepts_dir.join("stale.md").exists());

        let concept = fs::read_to_string(concepts_dir.join("apache-kafka.md")).unwrap();
        assert!(concept.contains("# Apache Kafka"));
        assert!(concept.contains("- Aliases: Kafka"));
        assert!(concept.contains("[[articles/alpha|Alpha]]"));
        let report = fs::read_to_string(root.join("export/related/alpha.md")).unwrap();
        assert!(report.contains("# Related articles: Alpha"));
        assert!(report.contains("## Shared concepts (SHARES_CONCEPT)"));
        assert!(report.contains("[[concepts/apache-kafka|Apache Kafka]]"));
        let note = fs::read_to_string(root.join("vault/articles/alpha.md")).unwrap();
        assert!(note.contains("Kafka brokers keep the log."));
        assert!(note.contains("[[concepts/apache-kafka|Apache Kafka]] — 2× (salient)"));
        assert!(root.join("vault/data/graph.json").is_file());
        assert!(root.join("vault/.obsidian/graph.json").is_file());
        let report_text = render_report(&conn, "alpha", 10).unwrap();
        assert!(report_text.contains("# Related articles: Alpha"));
        assert!(render_report(&conn, "does-not-exist", 10)
            .unwrap_err()
            .contains("no article matches"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn find_article_uses_id_path_unique_stem_then_title() {
        let articles = vec![
            sample_article(1, "guides/post.md", "Guides Post"),
            sample_article(2, "notes/post.md", "Notes Post"),
            sample_article(3, "solo.md", "Solo Title"),
        ];
        assert_eq!(find_article(&articles, " 3 ").unwrap().path, "solo.md");
        assert_eq!(
            find_article(&articles, "notes/post.md").unwrap().id,
            2
        );
        assert_eq!(find_article(&articles, "solo").unwrap().title, "Solo Title");
        assert!(find_article(&articles, "post").is_none());
        assert_eq!(
            find_article(&articles, "guides post").unwrap().id,
            1
        );
    }

    fn sample_article(id: i64, path: &str, title: &str) -> ArticleRow {
        ArticleRow {
            id,
            path: path.to_string(),
            title: title.to_string(),
            author: String::new(),
            source_url: String::new(),
            published_at: String::new(),
            content_hash: String::new(),
            reading_time: String::new(),
            post_id: String::new(),
            email_digest_subject: String::new(),
        }
    }

    fn scratch(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("knowledge-export-{label}-{}-{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
