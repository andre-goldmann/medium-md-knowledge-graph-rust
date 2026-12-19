//! In-process `en_core_web_sm` via `spacy-rs`.
//!
//! The Python pipeline keeps spaCy. This module is the Rust side of that same
//! model: an EntityRuler for the controlled vocabulary, English noun chunks for
//! Candidate phrases, and the named-entity labels the Python extractor keeps.
//! The first run unpacks the MIT-licensed `en_core_web_sm` 3.8.0 weights into
//! `models/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::copy;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use spacy::pipeline::{EntityRuler, RulerPattern};

use crate::vocab::{self, ConceptSpec};

const MODEL_VERSION: &str = "3.8.0";
const CONCEPT_LABEL: &str = "CONCEPT";
const MIN_NER_SURFACE_CHARS: usize = 2;

const NER_ACCEPTED: &[&str] = &[
    "PERSON",
    "ORG",
    "GPE",
    "PRODUCT",
    "EVENT",
    "FAC",
    "NORP",
    "WORK_OF_ART",
    "LAW",
    "LANGUAGE",
];

const NER_REJECTED: &[&str] = &[
    "DATE",
    "TIME",
    "PERCENT",
    "MONEY",
    "CARDINAL",
    "ORDINAL",
    "QUANTITY",
];

pub struct ChunkLinguistics {
    pub noun_chunks: Vec<String>,
    pub ruler: BTreeMap<String, i64>,
    pub ner: BTreeMap<String, i64>,
}

pub fn load_pipeline(model: &str, vocabulary: &[ConceptSpec]) -> Result<spacy::Language, String> {
    let path = ensure_model(model)?;
    let mut nlp = spacy::load(&path).map_err(|err| {
        format!(
            "failed to load spaCy model '{}': {err}",
            path.display()
        )
    })?;
    let mut ruler = EntityRuler::with_options(&nlp, spacy::attrs::ORTH, true);
    let patterns = ruler_patterns(vocabulary);
    ruler.add_patterns(&nlp, &patterns).map_err(|err| {
        format!("failed to add vocabulary patterns to the entity ruler: {err}")
    })?;
    nlp.add_pipe_before("entity_ruler", ruler, "ner");
    Ok(nlp)
}

pub fn read_chunks(
    nlp: &spacy::Language,
    texts: &[String],
    alias_index: &BTreeMap<String, String>,
) -> Result<Vec<ChunkLinguistics>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let docs = nlp.pipe(texts, 64).map_err(|err| format!("spaCy pipeline failed: {err}"))?;
    let mut reads = Vec::with_capacity(docs.len());
    for doc in &docs {
        let chunks = doc
            .noun_chunks()
            .map_err(|err| format!("spaCy noun chunks failed: {err}"))?;
        let mut ruler = BTreeMap::new();
        let mut ner = BTreeMap::new();
        for ent in doc.ents() {
            if ent.label_() == CONCEPT_LABEL {
                if let Some(canonical) = alias_index.get(&vocab::normalize_label(ent.text())) {
                    *ruler.entry(canonical.clone()).or_insert(0) += 1;
                }
                continue;
            }
            if !ner_surface_allowed(ent.label_(), ent.text()) {
                continue;
            }
            if let Some(canonical) = alias_index.get(&vocab::normalize_label(ent.text())) {
                *ruler.entry(canonical.clone()).or_insert(0) += 1;
                continue;
            }
            let name = ent.text().trim();
            if name.is_empty() {
                continue;
            }
            *ner.entry(name.to_string()).or_insert(0) += 1;
        }
        reads.push(ChunkLinguistics {
            noun_chunks: chunks.iter().map(|span| span.text().to_string()).collect(),
            ruler,
            ner,
        });
    }
    Ok(reads)
}

fn ner_surface_allowed(label: &str, surface: &str) -> bool {
    if NER_REJECTED.contains(&label) || !NER_ACCEPTED.contains(&label) {
        return false;
    }
    surface.trim().chars().count() >= MIN_NER_SURFACE_CHARS
}

fn ruler_patterns(vocabulary: &[ConceptSpec]) -> Vec<RulerPattern> {
    let mut patterns = Vec::new();
    let mut seen = BTreeSet::new();
    for spec in vocabulary {
        let mut surfaces = vec![spec.name.clone()];
        surfaces.extend(spec.aliases.iter().cloned());
        for surface in surfaces {
            let tokens = surface_tokens(&surface);
            if tokens.is_empty() {
                continue;
            }
            let signature = serde_json::to_string(&tokens).unwrap_or_default();
            if !seen.insert(signature) {
                continue;
            }
            patterns.push(RulerPattern::tokens(
                CONCEPT_LABEL,
                serde_json::Value::Array(tokens),
            ));
        }
    }
    patterns
}

fn surface_tokens(surface: &str) -> Vec<serde_json::Value> {
    let mut tokens = Vec::new();
    for word in surface.split_whitespace() {
        for (index, part) in word.split('-').enumerate() {
            if index > 0 {
                tokens.push(serde_json::json!({"ORTH": "-"}));
            }
            if !part.is_empty() {
                tokens.push(serde_json::json!({"LOWER": part.to_lowercase()}));
            }
        }
    }
    tokens
}

fn ensure_model(model: &str) -> Result<PathBuf, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let direct = PathBuf::from(model);
    if let Some(path) = pipeline_dir(&direct) {
        return Ok(path);
    }
    let cached = PathBuf::from("models").join(model);
    if let Some(path) = pipeline_dir(&cached) {
        return Ok(path);
    }
    if model != "en_core_web_sm" {
        return Err(format!(
            "spaCy model '{model}' was not found. Unpack the pipeline so '{}/config.cfg' exists.",
            cached.display()
        ));
    }
    download_en_core_web_sm(&cached)?;
    pipeline_dir(&cached).ok_or_else(|| {
        format!(
            "downloaded en_core_web_sm but '{}' has no config.cfg",
            cached.display()
        )
    })
}

fn unpack_wheel(wheel: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(wheel)
        .map_err(|err| format!("failed to open '{}': {err}", wheel.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| format!("failed to read the spaCy wheel: {err}"))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|err| format!("failed to read a spaCy wheel entry: {err}"))?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(name);
        if entry.is_dir() {
            fs::create_dir_all(&out)
                .map_err(|err| format!("failed to create '{}': {err}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create '{}': {err}", parent.display()))?;
        }
        let mut output = File::create(&out)
            .map_err(|err| format!("failed to create '{}': {err}", out.display()))?;
        copy(&mut entry, &mut output).map_err(|err| {
            format!("failed to unpack '{}' from the spaCy wheel: {err}", out.display())
        })?;
    }
    Ok(())
}

fn pipeline_dir(path: &Path) -> Option<PathBuf> {
    if path.join("config.cfg").is_file() {
        return Some(path.to_path_buf());
    }
    let name = path.file_name()?.to_string_lossy();
    let nested = path.join(name.as_ref());
    if nested.join("config.cfg").is_file() {
        return Some(nested);
    }
    None
}

fn download_en_core_web_sm(dest: &Path) -> Result<(), String> {
    let url = format!(
        "https://github.com/explosion/spacy-models/releases/download/en_core_web_sm-{MODEL_VERSION}/en_core_web_sm-{MODEL_VERSION}-py3-none-any.whl"
    );
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|err| format!("failed to create '{}': {err}", parent.display()))?;
    let staging = parent.join(format!(".en_core_web_sm-{MODEL_VERSION}-staging"));
    if staging.exists() {
        fs::remove_dir_all(&staging)
            .map_err(|err| format!("failed to clear '{}': {err}", staging.display()))?;
    }
    fs::create_dir_all(&staging)
        .map_err(|err| format!("failed to create '{}': {err}", staging.display()))?;
    let wheel = staging.join("model.whl");
    let curl = Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&wheel)
        .arg(&url)
        .output()
        .map_err(|err| format!("failed to run curl for the spaCy model: {err}"))?;
    if !curl.status.success() {
        let detail = String::from_utf8_lossy(&curl.stderr);
        return Err(format!("failed to download {url}: {detail}"));
    }
    let unpacked = staging.join("unpacked");
    unpack_wheel(&wheel, &unpacked)?;
    let inner = unpacked.join(format!("en_core_web_sm/en_core_web_sm-{MODEL_VERSION}"));
    if !inner.join("config.cfg").is_file() {
        return Err(format!(
            "the spaCy wheel did not contain '{}'",
            inner.display()
        ));
    }
    if dest.exists() {
        fs::remove_dir_all(dest)
            .map_err(|err| format!("failed to replace '{}': {err}", dest.display()))?;
    }
    fs::rename(&inner, dest).map_err(|err| {
        format!(
            "failed to move the spaCy model from '{}' to '{}': {err}",
            inner.display(),
            dest.display()
        )
    })?;
    let _ = fs::remove_dir_all(&staging);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_returns_noun_chunks_and_an_organization() {
        let nlp = load_pipeline("en_core_web_sm", &[]).expect("model");
        let reads = read_chunks(
            &nlp,
            &["Apple is buying a U.K. startup.".to_string()],
            &BTreeMap::new(),
        )
        .expect("read");
        assert_eq!(reads.len(), 1);
        assert!(
            reads[0].noun_chunks.iter().any(|chunk| chunk.contains("Apple")),
            "{:?}",
            reads[0].noun_chunks
        );
        assert!(
            reads[0].ner.contains_key("Apple"),
            "{:?}",
            reads[0].ner
        );
    }

    #[test]
    fn a_vocabulary_pattern_is_kept_and_a_date_entity_is_rejected() {
        let vocabulary = [crate::vocab::ConceptSpec {
            name: "Apache Kafka".into(),
            category: "tech".into(),
            aliases: vec!["Kafka".into()],
            case_sensitive: false,
        }];
        let nlp = load_pipeline("en_core_web_sm", &vocabulary).expect("model");
        let alias_index = BTreeMap::from([
            ("apache kafka".into(), "Apache Kafka".into()),
            ("kafka".into(), "Apache Kafka".into()),
        ]);
        let reads = read_chunks(
            &nlp,
            &["We deployed Kafka on Monday.".to_string()],
            &alias_index,
        )
        .expect("read");
        assert_eq!(reads.len(), 1);
        assert!(
            reads[0].ruler.contains_key("Apache Kafka"),
            "{:?}",
            reads[0].ruler
        );
        assert!(
            !reads[0].ner.keys().any(|name| name.eq_ignore_ascii_case("Monday")),
            "{:?}",
            reads[0].ner
        );
    }
}
