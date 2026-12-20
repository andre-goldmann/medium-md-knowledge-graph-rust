//! Pipeline settings loaded from `config/settings.yaml`.
//!
//! Relative paths stay relative unless `paths.library_home` is set. The CLI
//! resolves them against the working directory, the same way the Python loader
//! does. Unknown keys are ignored.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug)]
pub struct Settings {
    pub paths: PathsSettings,
    pub chunking: ChunkingSettings,
    pub extraction: ExtractionSettings,
    pub embeddings: EmbeddingsSettings,
    pub relationships: RelationshipsSettings,
    pub export: ExportSettings,
    pub pipeline: PipelineSettings,
    pub traversal: TraversalSettings,
    pub features: FeaturesSettings,
    pub ideas: IdeasSettings,
}

#[derive(Clone, Debug)]
pub struct PathsSettings {
    /// When set, Articles live at this root and generated outputs use subfolders here.
    pub library_home: Option<PathBuf>,
    /// When true, only `*.md` files directly under `articles_dir` are Articles.
    pub root_article_scan: bool,
    pub articles_dir: PathBuf,
    pub concepts_dir: PathBuf,
    pub vault_dir: PathBuf,
    pub database_path: PathBuf,
    pub embeddings_path: PathBuf,
    pub concepts_config: PathBuf,
    pub corpus_vocabulary_config: PathBuf,
    pub exclude_dirs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ChunkingSettings {
    pub target_tokens: i64,
    pub overlap_tokens: i64,
    pub max_tokens: i64,
    pub min_tokens: i64,
}

#[derive(Clone, Debug)]
pub struct ExtractionSettings {
    pub spacy_model: String,
    pub max_candidate_noun_phrases: i64,
}

#[derive(Clone, Debug)]
pub struct EmbeddingsSettings {
    pub model_name: String,
    pub device: String,
    pub batch_size: i64,
    pub normalize: bool,
}

#[derive(Clone, Debug)]
pub struct RelationshipsSettings {
    pub top_k_chunk_matches: usize,
    pub salient_min_count: i64,
    pub generic_df_ratio: f64,
    pub minimum_idf_sum: f64,
    pub minimum_specific_concepts: usize,
    pub minimum_semantic_similarity: f64,
    pub overlap_minimum_semantic_similarity: f64,
    pub overlap_minimum_idf_sum: f64,
    pub multi_minimum_semantic_similarity: f64,
    pub multi_minimum_shared_concepts: usize,
    pub multi_minimum_idf_sum: f64,
    pub minimum_chunk_similarity: f64,
    pub minimum_article_similarity: f64,
}

impl From<&RelationshipsSettings> for crate::relationships::RelationshipsSettings {
    fn from(settings: &RelationshipsSettings) -> Self {
        Self {
            top_k_chunk_matches: settings.top_k_chunk_matches,
            salient_min_count: settings.salient_min_count,
            generic_df_ratio: settings.generic_df_ratio,
            minimum_idf_sum: settings.minimum_idf_sum,
            minimum_specific_concepts: settings.minimum_specific_concepts,
            minimum_semantic_similarity: settings.minimum_semantic_similarity,
            overlap_minimum_semantic_similarity: settings.overlap_minimum_semantic_similarity,
            overlap_minimum_idf_sum: settings.overlap_minimum_idf_sum,
            multi_minimum_semantic_similarity: settings.multi_minimum_semantic_similarity,
            multi_minimum_shared_concepts: settings.multi_minimum_shared_concepts,
            multi_minimum_idf_sum: settings.multi_minimum_idf_sum,
            minimum_chunk_similarity: settings.minimum_chunk_similarity,
            minimum_article_similarity: settings.minimum_article_similarity,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub related_top_n: i64,
}

#[derive(Clone, Debug)]
pub struct PipelineSettings {
    pub processing_version: String,
}

#[derive(Clone, Debug)]
pub struct TraversalSettings {
    pub max_hops: i64,
}

#[derive(Clone, Debug)]
pub struct FeaturesSettings {
    pub phase4_agent_tools: bool,
}

#[derive(Clone, Debug)]
pub struct IdeasSettings {
    pub zai_model: String,
    pub output_dir: PathBuf,
    pub language: String,
    pub max_ideas: i64,
    pub platform_description: String,
    pub request_timeout_seconds: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            paths: PathsSettings {
                library_home: None,
                root_article_scan: false,
                articles_dir: PathBuf::from("articles"),
                concepts_dir: PathBuf::from("concepts"),
                vault_dir: PathBuf::from("vault"),
                database_path: PathBuf::from("data/knowledge.db"),
                embeddings_path: PathBuf::from("data/embeddings.npy"),
                concepts_config: PathBuf::from("config/concepts.yaml"),
                corpus_vocabulary_config: PathBuf::from("config/corpus-vocabulary.yaml"),
                exclude_dirs: vec!["evals".into()],
            },
            chunking: ChunkingSettings {
                target_tokens: 190,
                overlap_tokens: 30,
                max_tokens: 256,
                min_tokens: 20,
            },
            extraction: ExtractionSettings {
                spacy_model: "en_core_web_sm".into(),
                max_candidate_noun_phrases: 20,
            },
            embeddings: EmbeddingsSettings {
                model_name: "sentence-transformers/all-MiniLM-L6-v2".into(),
                device: "cpu".into(),
                batch_size: 16,
                normalize: true,
            },
            relationships: RelationshipsSettings {
                top_k_chunk_matches: 3,
                salient_min_count: 2,
                generic_df_ratio: 0.5,
                minimum_idf_sum: 1.2,
                minimum_specific_concepts: 2,
                minimum_semantic_similarity: 0.58,
                overlap_minimum_semantic_similarity: 0.55,
                overlap_minimum_idf_sum: 2.5,
                multi_minimum_semantic_similarity: 0.45,
                multi_minimum_shared_concepts: 3,
                multi_minimum_idf_sum: 2.5,
                minimum_chunk_similarity: 0.5,
                minimum_article_similarity: 0.55,
            },
            export: ExportSettings { related_top_n: 10 },
            pipeline: PipelineSettings {
                processing_version: "v4".into(),
            },
            traversal: TraversalSettings { max_hops: 4 },
            features: FeaturesSettings {
                phase4_agent_tools: false,
            },
            ideas: IdeasSettings {
                zai_model: "glm-5.4".into(),
                output_dir: PathBuf::from("local-medium-out"),
                language: "en".into(),
                max_ideas: 15,
                platform_description: "the existing sales platform of about 25 Spring Boot services and 2 Angular frontends".into(),
                request_timeout_seconds: 600,
            },
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawSettings {
    #[serde(default)]
    paths: Option<RawPaths>,
    #[serde(default)]
    chunking: Option<RawChunking>,
    #[serde(default)]
    extraction: Option<RawExtraction>,
    #[serde(default)]
    embeddings: Option<RawEmbeddings>,
    #[serde(default)]
    relationships: Option<RawRelationships>,
    #[serde(default)]
    export: Option<RawExport>,
    #[serde(default)]
    pipeline: Option<RawPipeline>,
    #[serde(default)]
    traversal: Option<RawTraversal>,
    #[serde(default)]
    features: Option<RawFeatures>,
    #[serde(default)]
    ideas: Option<RawIdeas>,
}

#[derive(Debug, Default, Deserialize)]
struct RawPaths {
    library_home: Option<PathBuf>,
    articles_dir: Option<PathBuf>,
    concepts_dir: Option<PathBuf>,
    vault_dir: Option<PathBuf>,
    database_path: Option<PathBuf>,
    embeddings_path: Option<PathBuf>,
    concepts_config: Option<PathBuf>,
    corpus_vocabulary_config: Option<PathBuf>,
    exclude_dirs: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
struct RawChunking {
    target_tokens: Option<i64>,
    overlap_tokens: Option<i64>,
    chunk_size: Option<i64>,
    chunk_overlap: Option<i64>,
    max_tokens: Option<i64>,
    min_tokens: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawExtraction {
    spacy_model: Option<String>,
    max_candidate_noun_phrases: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawEmbeddings {
    model_name: Option<String>,
    device: Option<String>,
    batch_size: Option<i64>,
    normalize: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawRelationships {
    top_k_chunk_matches: Option<usize>,
    concepts: Option<RawConcepts>,
    shares_concept: Option<RawShares>,
    related_to: Option<RawRelated>,
    similar_to: Option<RawSimilar>,
}

#[derive(Debug, Default, Deserialize)]
struct RawConcepts {
    salient_min_count: Option<i64>,
    generic_df_ratio: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawShares {
    minimum_idf_sum: Option<f64>,
    minimum_specific_concepts: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
struct RawRelated {
    minimum_semantic_similarity: Option<f64>,
    overlap_rule: Option<RawOverlap>,
    multi_concept_rule: Option<RawMulti>,
}

#[derive(Debug, Default, Deserialize)]
struct RawOverlap {
    minimum_semantic_similarity: Option<f64>,
    minimum_idf_sum: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawMulti {
    minimum_semantic_similarity: Option<f64>,
    minimum_shared_concepts: Option<usize>,
    minimum_idf_sum: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawSimilar {
    minimum_chunk_similarity: Option<f64>,
    minimum_article_similarity: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawExport {
    related_top_n: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawPipeline {
    processing_version: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawTraversal {
    max_hops: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawFeatures {
    phase4_agent_tools: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawIdeas {
    zai_model: Option<String>,
    output_dir: Option<PathBuf>,
    language: Option<String>,
    max_ideas: Option<i64>,
    platform_description: Option<String>,
    request_timeout_seconds: Option<u64>,
}

fn from_raw(raw: RawSettings) -> Settings {
    let mut settings = Settings::default();
    if let Some(paths) = raw.paths {
        if let Some(home) = paths.library_home {
            settings.paths.library_home = Some(home);
        }
        assign_path(&mut settings.paths.articles_dir, paths.articles_dir);
        assign_path(&mut settings.paths.concepts_dir, paths.concepts_dir);
        assign_path(&mut settings.paths.vault_dir, paths.vault_dir);
        assign_path(&mut settings.paths.database_path, paths.database_path);
        assign_path(&mut settings.paths.embeddings_path, paths.embeddings_path);
        assign_path(&mut settings.paths.concepts_config, paths.concepts_config);
        assign_path(
            &mut settings.paths.corpus_vocabulary_config,
            paths.corpus_vocabulary_config,
        );
        if let Some(exclude) = paths.exclude_dirs {
            settings.paths.exclude_dirs = exclude;
        }
    }
    if let Some(chunking) = raw.chunking {
        settings.chunking.target_tokens = chunking
            .target_tokens
            .or(chunking.chunk_size)
            .unwrap_or(settings.chunking.target_tokens);
        settings.chunking.overlap_tokens = chunking
            .overlap_tokens
            .or(chunking.chunk_overlap)
            .unwrap_or(settings.chunking.overlap_tokens);
        assign(&mut settings.chunking.max_tokens, chunking.max_tokens);
        assign(&mut settings.chunking.min_tokens, chunking.min_tokens);
    }
    if let Some(extraction) = raw.extraction {
        assign(&mut settings.extraction.spacy_model, extraction.spacy_model);
        assign(
            &mut settings.extraction.max_candidate_noun_phrases,
            extraction.max_candidate_noun_phrases,
        );
    }
    if let Some(embeddings) = raw.embeddings {
        assign(&mut settings.embeddings.model_name, embeddings.model_name);
        assign(&mut settings.embeddings.device, embeddings.device);
        assign(&mut settings.embeddings.batch_size, embeddings.batch_size);
        assign(&mut settings.embeddings.normalize, embeddings.normalize);
    }
    if let Some(relationships) = raw.relationships {
        assign(
            &mut settings.relationships.top_k_chunk_matches,
            relationships.top_k_chunk_matches,
        );
        if let Some(concepts) = relationships.concepts {
            assign(
                &mut settings.relationships.salient_min_count,
                concepts.salient_min_count,
            );
            assign(
                &mut settings.relationships.generic_df_ratio,
                concepts.generic_df_ratio,
            );
        }
        if let Some(shares) = relationships.shares_concept {
            assign(
                &mut settings.relationships.minimum_idf_sum,
                shares.minimum_idf_sum,
            );
            assign(
                &mut settings.relationships.minimum_specific_concepts,
                shares.minimum_specific_concepts,
            );
        }
        if let Some(related) = relationships.related_to {
            assign(
                &mut settings.relationships.minimum_semantic_similarity,
                related.minimum_semantic_similarity,
            );
            if let Some(overlap) = related.overlap_rule {
                assign(
                    &mut settings.relationships.overlap_minimum_semantic_similarity,
                    overlap.minimum_semantic_similarity,
                );
                assign(
                    &mut settings.relationships.overlap_minimum_idf_sum,
                    overlap.minimum_idf_sum,
                );
            }
            if let Some(multi) = related.multi_concept_rule {
                assign(
                    &mut settings.relationships.multi_minimum_semantic_similarity,
                    multi.minimum_semantic_similarity,
                );
                assign(
                    &mut settings.relationships.multi_minimum_shared_concepts,
                    multi.minimum_shared_concepts,
                );
                assign(
                    &mut settings.relationships.multi_minimum_idf_sum,
                    multi.minimum_idf_sum,
                );
            }
        }
        if let Some(similar) = relationships.similar_to {
            assign(
                &mut settings.relationships.minimum_chunk_similarity,
                similar.minimum_chunk_similarity,
            );
            assign(
                &mut settings.relationships.minimum_article_similarity,
                similar.minimum_article_similarity,
            );
        }
    }
    if let Some(export) = raw.export {
        assign(&mut settings.export.related_top_n, export.related_top_n);
    }
    if let Some(pipeline) = raw.pipeline {
        assign(
            &mut settings.pipeline.processing_version,
            pipeline.processing_version,
        );
    }
    if let Some(traversal) = raw.traversal {
        assign(&mut settings.traversal.max_hops, traversal.max_hops);
    }
    if let Some(features) = raw.features {
        assign(
            &mut settings.features.phase4_agent_tools,
            features.phase4_agent_tools,
        );
    }
    if let Some(ideas) = raw.ideas {
        assign(&mut settings.ideas.zai_model, ideas.zai_model);
        assign_path(&mut settings.ideas.output_dir, ideas.output_dir);
        assign(&mut settings.ideas.language, ideas.language);
        assign(&mut settings.ideas.max_ideas, ideas.max_ideas);
        assign(
            &mut settings.ideas.platform_description,
            ideas.platform_description,
        );
        assign(
            &mut settings.ideas.request_timeout_seconds,
            ideas.request_timeout_seconds,
        );
    }
    settings
}

pub fn load_settings(path: &Path) -> Result<Settings, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read settings '{}': {err}", path.display()))?;
    let raw: RawSettings = serde_yaml::from_str(&text)
        .map_err(|err| format!("failed to parse settings '{}': {err}", path.display()))?;
    let mut settings = from_raw(raw);
    crate::library_home::finalize_library_home(&mut settings);
    Ok(settings)
}

fn assign<T>(slot: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *slot = value;
    }
}

fn assign_path(slot: &mut PathBuf, value: Option<PathBuf>) {
    if let Some(value) = value {
        *slot = value;
    }
}
