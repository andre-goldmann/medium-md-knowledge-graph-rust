//! Evidence-backed article relationship synthesis.
//!
//! `LINKS_TO`, `SHARES_CONCEPT`, and `SEMANTICALLY_SIMILAR` are stored on
//! their own. `RELATED_TO` is synthesized from tiered rules over an explicit
//! link, semantic similarity, and the IDF weight of shared specific Concepts.
//! A Generic concept never drives an edge.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::similarity::{ArticlePairMatches, ChunkMatch};

pub const EXPLICIT_LINK: &str = "LINKS_TO";
pub const SHARES_CONCEPT: &str = "SHARES_CONCEPT";
pub const SEMANTICALLY_SIMILAR: &str = "SEMANTICALLY_SIMILAR";
pub const RELATED_TO: &str = "RELATED_TO";

const METHOD_EXPLICIT_LINK: &str = "explicit_link";
const METHOD_IDF_WEIGHTED_CONCEPTS: &str = "idf_weighted_salient_concepts";
const METHOD_MINILM_CHUNK_COSINE: &str = "minilm_chunk_cosine";
const METHOD_RULE_AGGREGATION: &str = "rule_v1(semantic+idf_concepts+links)";

const MAX_CONCEPT_EVIDENCE: usize = 5;
const MAX_SEMANTIC_EVIDENCE: usize = 2;
const MAX_QUOTES_PER_CONCEPT: usize = 2;

#[derive(Clone, Debug, Default)]
pub struct ConceptMentionStats {
    pub frequency: i64,
    pub in_heading: bool,
    pub salient: bool,
    pub quotes: Vec<String>,
}

impl ConceptMentionStats {
    pub fn salient(quotes: &[&str]) -> Self {
        Self {
            frequency: 2,
            in_heading: false,
            salient: true,
            quotes: quotes.iter().map(|quote| (*quote).to_string()).collect(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LinkEvidence {
    pub article_id: i64,
    pub target_article_id: i64,
    pub link_type: String,
    pub target: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct RelationshipRecord {
    pub source_id: i64,
    pub target_id: i64,
    pub relationship_type: String,
    pub score: f64,
    pub evidence: Vec<Value>,
    pub extraction_method: String,
    pub processing_version: String,
}

#[derive(Clone, Debug, Default)]
pub struct ConceptOverlap {
    pub specific: Vec<String>,
    pub generic: Vec<String>,
    pub specific_idf_sum: f64,
    pub idf_weighted_jaccard: f64,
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

impl Default for RelationshipsSettings {
    fn default() -> Self {
        Self {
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
        }
    }
}

pub fn concept_idf(df_count: usize, total_articles: usize) -> f64 {
    if df_count == 0 || total_articles == 0 {
        return 0.0;
    }
    (total_articles as f64 / df_count as f64).ln()
}

pub fn is_generic_concept(df_count: usize, total_articles: usize, generic_df_ratio: f64) -> bool {
    if total_articles == 0 || df_count == 0 {
        return false;
    }
    (df_count as f64 / total_articles as f64) > generic_df_ratio
}

pub fn analyze_concept_overlap(
    stats_a: &BTreeMap<String, ConceptMentionStats>,
    stats_b: &BTreeMap<String, ConceptMentionStats>,
    df_counts: &BTreeMap<String, usize>,
    total_articles: usize,
    generic_df_ratio: f64,
) -> ConceptOverlap {
    let salient_a: BTreeSet<&str> = stats_a
        .iter()
        .filter(|(_, stats)| stats.salient)
        .map(|(name, _)| name.as_str())
        .collect();
    let salient_b: BTreeSet<&str> = stats_b
        .iter()
        .filter(|(_, stats)| stats.salient)
        .map(|(name, _)| name.as_str())
        .collect();
    let inter: BTreeSet<&str> = salient_a.intersection(&salient_b).copied().collect();
    if inter.is_empty() {
        return ConceptOverlap::default();
    }
    let union: BTreeSet<&str> = salient_a.union(&salient_b).copied().collect();
    let mut specific = Vec::new();
    let mut generic = Vec::new();
    for name in &inter {
        if is_generic_concept(
            df_counts.get(*name).copied().unwrap_or(0),
            total_articles,
            generic_df_ratio,
        ) {
            generic.push((*name).to_string());
        } else {
            specific.push((*name).to_string());
        }
    }
    let weight =
        |name: &str| concept_idf(df_counts.get(name).copied().unwrap_or(0), total_articles);
    let specific_idf_sum = specific.iter().map(|name| weight(name)).sum();
    let inter_weight: f64 = inter.iter().map(|name| weight(name)).sum();
    let union_weight: f64 = union.iter().map(|name| weight(name)).sum();
    ConceptOverlap {
        specific,
        generic,
        specific_idf_sum,
        idf_weighted_jaccard: inter_weight / union_weight.max(1e-9),
    }
}

pub fn synthesize_related_reasons(
    explicit_link: bool,
    semantic_score: f64,
    overlap: &ConceptOverlap,
    settings: &RelationshipsSettings,
) -> Vec<String> {
    let mut reasons = Vec::new();
    if explicit_link {
        reasons.push("explicit_link".to_string());
    }
    if semantic_score >= settings.minimum_semantic_similarity {
        reasons.push("strong_semantic_similarity".to_string());
    }
    if semantic_score >= settings.overlap_minimum_semantic_similarity
        && overlap.specific_idf_sum >= settings.overlap_minimum_idf_sum
    {
        reasons.push("specific_concepts_plus_similarity".to_string());
    }
    if semantic_score >= settings.multi_minimum_semantic_similarity
        && overlap.specific.len() >= settings.multi_minimum_shared_concepts
        && overlap.specific_idf_sum >= settings.multi_minimum_idf_sum
    {
        reasons.push("multi_concept_overlap".to_string());
    }
    reasons
}

pub fn related_score(semantic_score: f64, overlap: &ConceptOverlap, explicit_link: bool) -> f64 {
    let mut score = 0.6 * semantic_score + 0.4 * (overlap.specific_idf_sum / 6.0).min(1.0);
    if explicit_link {
        score += 0.6;
    }
    score.min(1.0)
}

fn round_places(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor).round() / factor
}

fn concept_evidence(
    overlap: &ConceptOverlap,
    stats_a: &BTreeMap<String, ConceptMentionStats>,
    stats_b: &BTreeMap<String, ConceptMentionStats>,
    df_counts: &BTreeMap<String, usize>,
    total_articles: usize,
) -> Vec<Value> {
    let mut ranked = overlap.specific.clone();
    ranked.sort_by(|left, right| {
        let left_idf = concept_idf(df_counts.get(left).copied().unwrap_or(0), total_articles);
        let right_idf = concept_idf(df_counts.get(right).copied().unwrap_or(0), total_articles);
        right_idf
            .partial_cmp(&left_idf)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.cmp(right))
    });
    ranked
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let idf = concept_idf(df_counts.get(&name).copied().unwrap_or(0), total_articles);
            let empty = ConceptMentionStats::default();
            let source = stats_a.get(&name).unwrap_or(&empty);
            let target = stats_b.get(&name).unwrap_or(&empty);
            let mut item = json!({
                "type": "SHARED_CONCEPT",
                "concept": name,
                "idf": round_places(idf, 4),
                "source_mentions": source.frequency,
                "target_mentions": target.frequency,
            });
            if index < MAX_CONCEPT_EVIDENCE {
                let source_quotes: Vec<_> = source
                    .quotes
                    .iter()
                    .take(MAX_QUOTES_PER_CONCEPT)
                    .cloned()
                    .collect();
                let target_quotes: Vec<_> = target
                    .quotes
                    .iter()
                    .take(MAX_QUOTES_PER_CONCEPT)
                    .cloned()
                    .collect();
                if !source_quotes.is_empty() {
                    item["source_quotes"] = json!(source_quotes);
                }
                if !target_quotes.is_empty() {
                    item["target_quotes"] = json!(target_quotes);
                }
            }
            item
        })
        .collect()
}

fn semantic_evidence(matches: &[ChunkMatch]) -> Vec<Value> {
    let mut ordered = matches.to_vec();
    ordered.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    ordered
        .into_iter()
        .take(MAX_SEMANTIC_EVIDENCE)
        .map(|item| {
            json!({
                "type": "SEMANTIC_SIMILARITY",
                "source_section": item.source_heading_path,
                "target_section": item.target_heading_path,
                "score": round_places(item.score, 6),
            })
        })
        .collect()
}

fn link_evidence(links: &[LinkEvidence]) -> Vec<Value> {
    links
        .iter()
        .map(|link| {
            json!({
                "type": "EXPLICIT_LINK",
                "link_type": link.link_type,
                "target": link.target,
                "label": link.label,
            })
        })
        .collect()
}

fn generic_evidence(overlap: &ConceptOverlap) -> Vec<Value> {
    if overlap.generic.is_empty() {
        return Vec::new();
    }
    vec![json!({
        "type": "GENERIC_CONCEPTS_IGNORED",
        "concepts": overlap.generic,
    })]
}

pub struct RelationshipBuild {
    pub records: Vec<RelationshipRecord>,
    pub diagnostics: Vec<Value>,
}

pub fn build_relationships(
    article_pair_matches: &[ArticlePairMatches],
    concept_details_by_article: &BTreeMap<i64, BTreeMap<String, ConceptMentionStats>>,
    resolved_links: &[LinkEvidence],
    settings: &RelationshipsSettings,
    processing_version: &str,
) -> RelationshipBuild {
    let mut records = Vec::new();
    let mut diagnostics = Vec::new();
    let total_articles = concept_details_by_article.len();
    let mut df_counts: BTreeMap<String, usize> = BTreeMap::new();
    for stats in concept_details_by_article.values() {
        for name in stats.keys() {
            *df_counts.entry(name.clone()).or_insert(0) += 1;
        }
    }

    let mut links_by_pair: BTreeMap<(i64, i64), Vec<LinkEvidence>> = BTreeMap::new();
    for link in resolved_links {
        links_by_pair
            .entry(canonical(link.article_id, link.target_article_id))
            .or_default()
            .push(link.clone());
    }
    let mut matches_by_pair: BTreeMap<(i64, i64), &ArticlePairMatches> = BTreeMap::new();
    for pair_match in article_pair_matches {
        let pair = canonical(pair_match.article_a_id, pair_match.article_b_id);
        matches_by_pair.entry(pair).or_insert(pair_match);
    }
    let mut pairs: BTreeSet<(i64, i64)> = matches_by_pair.keys().copied().collect();
    let article_ids: Vec<i64> = concept_details_by_article.keys().copied().collect();
    for source_id in &article_ids {
        for target_id in &article_ids {
            if source_id < target_id {
                pairs.insert((*source_id, *target_id));
            }
        }
    }
    pairs.extend(links_by_pair.keys().copied());

    for (source_id, target_id) in pairs {
        let empty = BTreeMap::new();
        let stats_a = concept_details_by_article.get(&source_id).unwrap_or(&empty);
        let stats_b = concept_details_by_article.get(&target_id).unwrap_or(&empty);
        let overlap = analyze_concept_overlap(
            stats_a,
            stats_b,
            &df_counts,
            total_articles,
            settings.generic_df_ratio,
        );
        let links = links_by_pair
            .get(&(source_id, target_id))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let pair_match = matches_by_pair.get(&(source_id, target_id)).copied();
        let semantic_score = pair_match.map(|pair| pair.raw_score).unwrap_or(0.0);

        if !overlap.specific.is_empty()
            && (overlap.specific_idf_sum >= settings.minimum_idf_sum
                || overlap.specific.len() >= settings.minimum_specific_concepts)
        {
            let mut evidence =
                concept_evidence(&overlap, stats_a, stats_b, &df_counts, total_articles);
            evidence.extend(generic_evidence(&overlap));
            records.push(RelationshipRecord {
                source_id,
                target_id,
                relationship_type: SHARES_CONCEPT.into(),
                score: round_places(overlap.idf_weighted_jaccard, 6),
                evidence,
                extraction_method: METHOD_IDF_WEIGHTED_CONCEPTS.into(),
                processing_version: processing_version.into(),
            });
        }

        if let Some(pair_match) = pair_match {
            if semantic_score >= settings.minimum_article_similarity {
                records.push(RelationshipRecord {
                    source_id,
                    target_id,
                    relationship_type: SEMANTICALLY_SIMILAR.into(),
                    score: round_places(semantic_score, 6),
                    evidence: semantic_evidence(&pair_match.matches),
                    extraction_method: METHOD_MINILM_CHUNK_COSINE.into(),
                    processing_version: processing_version.into(),
                });
            }
        }

        if !links.is_empty() {
            let mut by_direction: BTreeMap<(i64, i64), Vec<LinkEvidence>> = BTreeMap::new();
            for link in links {
                by_direction
                    .entry((link.article_id, link.target_article_id))
                    .or_default()
                    .push(link.clone());
            }
            for ((link_source, link_target), directed) in by_direction {
                records.push(RelationshipRecord {
                    source_id: link_source,
                    target_id: link_target,
                    relationship_type: EXPLICIT_LINK.into(),
                    score: 1.0,
                    evidence: link_evidence(&directed),
                    extraction_method: METHOD_EXPLICIT_LINK.into(),
                    processing_version: processing_version.into(),
                });
            }
        }

        let reasons =
            synthesize_related_reasons(!links.is_empty(), semantic_score, &overlap, settings);
        diagnostics.push(json!({
            "source_id": source_id,
            "target_id": target_id,
            "semantic_score": round_places(semantic_score, 6),
            "idf_weighted_jaccard": round_places(overlap.idf_weighted_jaccard, 6),
            "specific_shared": overlap.specific,
            "generic_shared": overlap.generic,
            "specific_idf_sum": round_places(overlap.specific_idf_sum, 4),
            "fired_rules": reasons,
        }));
        if !reasons.is_empty() {
            let mut evidence = vec![json!({
                "type": "RULE",
                "rules": reasons,
                "semantic_score": round_places(semantic_score, 6),
                "specific_idf_sum": round_places(overlap.specific_idf_sum, 4),
                "specific_shared_concepts": overlap.specific.len(),
            })];
            if !overlap.specific.is_empty() {
                evidence.extend(concept_evidence(
                    &overlap,
                    stats_a,
                    stats_b,
                    &df_counts,
                    total_articles,
                ));
            }
            if let Some(pair_match) = pair_match {
                evidence.extend(semantic_evidence(&pair_match.matches));
            }
            evidence.extend(generic_evidence(&overlap));
            evidence.extend(link_evidence(links));
            records.push(RelationshipRecord {
                source_id,
                target_id,
                relationship_type: RELATED_TO.into(),
                score: round_places(
                    related_score(semantic_score, &overlap, !links.is_empty()),
                    6,
                ),
                evidence,
                extraction_method: METHOD_RULE_AGGREGATION.into(),
                processing_version: processing_version.into(),
            });
        }
    }
    RelationshipBuild {
        records,
        diagnostics,
    }
}

fn canonical(first: i64, second: i64) -> (i64, i64) {
    if first <= second {
        (first, second)
    } else {
        (second, first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::similarity::{ArticlePairMatches, ChunkMatch};

    fn salient(names: &[&str]) -> BTreeMap<String, ConceptMentionStats> {
        names
            .iter()
            .map(|name| ((*name).to_string(), ConceptMentionStats::salient(&[])))
            .collect()
    }

    fn pair(score: f64) -> ArticlePairMatches {
        ArticlePairMatches {
            article_a_id: 1,
            article_b_id: 2,
            article_score: score,
            raw_score: score,
            matches: vec![ChunkMatch {
                source_chunk_id: 1,
                target_chunk_id: 2,
                score,
                source_heading_path: "A > Kafka".into(),
                target_heading_path: "B > Kafka".into(),
            }],
        }
    }

    fn rt() -> RelationshipsSettings {
        RelationshipsSettings {
            minimum_semantic_similarity: 0.75,
            minimum_article_similarity: 0.85,
            overlap_minimum_semantic_similarity: 0.7,
            overlap_minimum_idf_sum: 1.5,
            multi_minimum_semantic_similarity: 0.5,
            multi_minimum_shared_concepts: 2,
            multi_minimum_idf_sum: 1.5,
            ..RelationshipsSettings::default()
        }
    }

    #[test]
    fn idf_and_genericity() {
        assert!(concept_idf(4, 4).abs() < 1e-12);
        assert!((concept_idf(1, 4) - 4f64.ln()).abs() < 1e-12);
        assert_eq!(concept_idf(0, 4), 0.0);
        assert!(is_generic_concept(3, 4, 0.5));
        assert!(!is_generic_concept(2, 4, 0.5));
        assert!(!is_generic_concept(0, 4, 0.5));
    }

    #[test]
    fn shares_concept_uses_idf_weighted_jaccard_and_ignores_generic() {
        let details = BTreeMap::from([
            (1, salient(&["B", "C"])),
            (2, salient(&["B", "C", "D"])),
            (3, salient(&["Z"])),
            (4, salient(&["W"])),
        ]);
        let built = build_relationships(&[], &details, &[], &rt(), "v1");
        let share: Vec<_> = built
            .records
            .iter()
            .filter(|record| record.relationship_type == SHARES_CONCEPT)
            .collect();
        assert_eq!(share.len(), 1);
        assert_eq!((share[0].source_id, share[0].target_id), (1, 2));
        let inter = 2.0 * 2f64.ln();
        let union = inter + 4f64.ln();
        assert!((share[0].score - inter / union).abs() < 1e-3);
        assert_eq!(share[0].extraction_method, METHOD_IDF_WEIGHTED_CONCEPTS);

        let generic = BTreeMap::from([
            (1, salient(&["X"])),
            (2, salient(&["X"])),
            (3, salient(&["X"])),
            (4, salient(&["X", "Y"])),
        ]);
        let built = build_relationships(&[], &generic, &[], &rt(), "v1");
        assert!(built
            .records
            .iter()
            .all(|record| record.relationship_type != SHARES_CONCEPT));
        let diag = built
            .diagnostics
            .iter()
            .find(|item| item["source_id"] == 1 && item["target_id"] == 2)
            .unwrap();
        assert_eq!(diag["generic_shared"][0], "X");
        assert_eq!(diag["specific_shared"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn tiered_rules_and_directional_links() {
        let overlap = ConceptOverlap {
            specific: vec!["A".into(), "B".into(), "C".into()],
            generic: vec![],
            specific_idf_sum: 3.0,
            idf_weighted_jaccard: 0.4,
        };
        let mut settings = rt();
        settings.overlap_minimum_semantic_similarity = 0.55;
        settings.overlap_minimum_idf_sum = 2.5;
        settings.multi_minimum_semantic_similarity = 0.45;
        settings.multi_minimum_shared_concepts = 3;
        settings.multi_minimum_idf_sum = 2.5;
        settings.minimum_semantic_similarity = 0.75;
        assert_eq!(
            synthesize_related_reasons(false, 0.6, &overlap, &settings),
            vec![
                "specific_concepts_plus_similarity".to_string(),
                "multi_concept_overlap".to_string()
            ]
        );
        assert_eq!(
            synthesize_related_reasons(false, 0.5, &overlap, &settings),
            vec!["multi_concept_overlap".to_string()]
        );
        assert!(synthesize_related_reasons(false, 0.1, &overlap, &settings).is_empty());

        let scored = ConceptOverlap {
            specific_idf_sum: 6.0,
            ..ConceptOverlap::default()
        };
        assert!((related_score(0.5, &scored, false) - 0.7).abs() < 1e-9);
        assert!((related_score(0.0, &scored, true) - 1.0).abs() < 1e-9);

        let links = vec![LinkEvidence {
            article_id: 5,
            target_article_id: 2,
            link_type: "wiki_link".into(),
            target: "b".into(),
            label: "B".into(),
        }];
        let built = build_relationships(&[], &BTreeMap::new(), &links, &rt(), "v1");
        let link_rows: Vec<_> = built
            .records
            .iter()
            .filter(|record| record.relationship_type == EXPLICIT_LINK)
            .collect();
        assert_eq!((link_rows[0].source_id, link_rows[0].target_id), (5, 2));
        let related: Vec<_> = built
            .records
            .iter()
            .filter(|record| record.relationship_type == RELATED_TO)
            .collect();
        assert_eq!((related[0].source_id, related[0].target_id), (2, 5));
        assert!((related[0].score - 0.6).abs() < 1e-9);
        assert_eq!(
            related[0]
                .evidence
                .iter()
                .find(|item| item["type"] == "EXPLICIT_LINK")
                .unwrap()["label"],
            "B"
        );

        let _ = pair(0.9);
    }
}
