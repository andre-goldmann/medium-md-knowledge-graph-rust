//! Combination evidence: why two Articles of a Combination were allowed together.
//!
//! A pair qualifies when it shares a Concept that appears in at most half of
//! the Articles in the run, when one Article links directly to the other, or
//! when article-level semantic similarity meets the configured threshold. A
//! Generic concept does not count, and neither does a Concept that selected
//! the Articles for the run. When a shared Concept remains, the semantic line
//! is left off. An Idea that claims a Combination without pairwise evidence
//! is dropped. A single-article Idea needs no cross-article evidence.

use std::collections::{BTreeMap, BTreeSet};

use crate::relationships::is_generic_concept;

pub const SHARED_CONCEPT: &str = "shared_concept";
pub const EXPLICIT_LINK: &str = "explicit_link";
pub const SEMANTIC_SIMILARITY: &str = "semantic_similarity";

#[derive(Clone, Debug, PartialEq)]
pub struct PairEvidence {
    pub article_a: String,
    pub article_b: String,
    pub kind: String,
    pub concept: Option<String>,
    pub link_target: Option<String>,
    pub source_section: Option<String>,
    pub target_section: Option<String>,
    pub score: Option<f64>,
}

impl PairEvidence {
    fn concept(article_a: String, article_b: String, concept: String) -> Self {
        Self {
            article_a,
            article_b,
            kind: SHARED_CONCEPT.into(),
            concept: Some(concept),
            link_target: None,
            source_section: None,
            target_section: None,
            score: None,
        }
    }

    fn link(article_a: String, article_b: String, link_target: String) -> Self {
        Self {
            article_a,
            article_b,
            kind: EXPLICIT_LINK.into(),
            concept: None,
            link_target: Some(link_target),
            source_section: None,
            target_section: None,
            score: None,
        }
    }

    fn semantic(
        article_a: String,
        article_b: String,
        source_section: Option<String>,
        target_section: Option<String>,
        score: f64,
    ) -> Self {
        Self {
            article_a,
            article_b,
            kind: SEMANTIC_SIMILARITY.into(),
            concept: None,
            link_target: None,
            source_section,
            target_section,
            score: Some(score),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunArticle {
    pub id: i64,
    pub path: String,
    pub concepts: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub struct ExplicitLink {
    pub article_id: i64,
    pub target_article_id: i64,
}

#[derive(Clone, Debug)]
pub struct EvidenceItem {
    pub source_section: Option<String>,
    pub target_section: Option<String>,
    pub score: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SemanticEdge {
    pub source_id: i64,
    pub target_id: i64,
    pub score: f64,
    pub evidence: Vec<EvidenceItem>,
}

#[derive(Clone, Debug)]
pub struct PairEvidenceIndex {
    evidence_by_pair: BTreeMap<(i64, i64), Vec<PairEvidence>>,
    paths: BTreeMap<i64, String>,
}

impl PairEvidenceIndex {
    pub fn evidence_for(&self, a: i64, b: i64) -> &[PairEvidence] {
        self.evidence_by_pair
            .get(&canonical(a, b))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

fn canonical(a: i64, b: i64) -> (i64, i64) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Qualifying evidence for every pair of Articles in the run.
///
/// `graph_df` and `graph_total` count every Article in the graph, the same
/// boundary related-article edges use. `omitted_concepts` are the canonical
/// Concepts the active Concept filter resolved.
pub fn build_pair_evidence_index(
    articles: &[RunArticle],
    graph_df: &BTreeMap<String, usize>,
    graph_total: usize,
    links: &[ExplicitLink],
    semantic: &[SemanticEdge],
    similarity_threshold: f64,
    generic_df_ratio: f64,
    omitted_concepts: &BTreeSet<String>,
) -> PairEvidenceIndex {
    let mut paths = BTreeMap::new();
    let mut names_by_article = BTreeMap::new();
    let mut df: BTreeMap<String, usize> = BTreeMap::new();
    for article in articles {
        paths.insert(article.id, article.path.clone());
        names_by_article.insert(article.id, article.concepts.clone());
        for name in &article.concepts {
            *df.entry(name.clone()).or_insert(0) += 1;
        }
    }
    let ids: Vec<i64> = articles.iter().map(|article| article.id).collect();
    let total = ids.len();
    let run_ids: BTreeSet<i64> = ids.iter().copied().collect();
    let link_rows: Vec<&ExplicitLink> = links
        .iter()
        .filter(|link| {
            run_ids.contains(&link.article_id) && run_ids.contains(&link.target_article_id)
        })
        .collect();
    let semantic_rows: Vec<&SemanticEdge> = semantic
        .iter()
        .filter(|row| run_ids.contains(&row.source_id) && run_ids.contains(&row.target_id))
        .collect();

    let mut evidence_by_pair = BTreeMap::new();
    let mut ordered = ids.clone();
    ordered.sort_unstable();
    for i in 0..ordered.len() {
        for j in (i + 1)..ordered.len() {
            let a = ordered[i];
            let b = ordered[j];
            let mut items = Vec::new();
            let shared: Vec<String> = names_by_article[&a]
                .intersection(&names_by_article[&b])
                .filter(|name| {
                    !omitted_concepts.contains(*name)
                        && !is_generic_concept(
                            graph_df.get(*name).copied().unwrap_or(0),
                            graph_total,
                            generic_df_ratio,
                        )
                        && df.get(*name).copied().unwrap_or(0) * 2 <= total
                })
                .cloned()
                .collect();
            for name in &shared {
                items.push(PairEvidence::concept(
                    paths[&a].clone(),
                    paths[&b].clone(),
                    name.clone(),
                ));
            }
            for row in &link_rows {
                if canonical(row.article_id, row.target_article_id) == (a, b) {
                    items.push(PairEvidence::link(
                        paths[&row.article_id].clone(),
                        paths[&row.target_article_id].clone(),
                        paths[&row.target_article_id].clone(),
                    ));
                }
            }
            if shared.is_empty() {
                for row in &semantic_rows {
                    if canonical(row.source_id, row.target_id) != (a, b)
                        || row.score < similarity_threshold
                    {
                        continue;
                    }
                    items.push(PairEvidence::semantic(
                        paths[&a].clone(),
                        paths[&b].clone(),
                        first_section(row, true),
                        first_section(row, false),
                        first_score(row),
                    ));
                }
            }
            if !items.is_empty() {
                evidence_by_pair.insert((a, b), items);
            }
        }
    }
    PairEvidenceIndex {
        evidence_by_pair,
        paths,
    }
}

fn first_section(row: &SemanticEdge, source: bool) -> Option<String> {
    for item in &row.evidence {
        let value = if source {
            item.source_section.as_ref()
        } else {
            item.target_section.as_ref()
        };
        if let Some(text) = value {
            if !text.is_empty() {
                return Some(text.clone());
            }
        }
    }
    None
}

fn first_score(row: &SemanticEdge) -> f64 {
    for item in &row.evidence {
        if let Some(score) = item.score {
            return score;
        }
    }
    row.score
}

#[derive(Clone, Debug, PartialEq)]
pub struct Idea {
    pub name: String,
    pub articles: Vec<String>,
    pub pair_evidence: Vec<PairEvidence>,
}

impl Idea {
    pub fn is_combination(&self) -> bool {
        self.articles.len() >= 2
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CombinationCheck {
    pub ideas: Vec<Idea>,
    pub dropped: Vec<(String, String)>,
}

pub fn attach_combination_evidence(
    ideas: &[Idea],
    index: &PairEvidenceIndex,
    ids_by_path: &BTreeMap<String, i64>,
) -> Result<CombinationCheck, String> {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for idea in ideas {
        if !idea.is_combination() {
            kept.push(idea.clone());
            continue;
        }
        let mut articles = idea.articles.clone();
        articles.sort();
        let mut evidence = Vec::new();
        let mut failed: Option<(String, String)> = None;
        for i in 0..articles.len() {
            for j in (i + 1)..articles.len() {
                let path_a = &articles[i];
                let path_b = &articles[j];
                let id_a = ids_by_path.get(path_a).ok_or_else(|| {
                    format!("combination '{}': unknown article '{path_a}'", idea.name)
                })?;
                let id_b = ids_by_path.get(path_b).ok_or_else(|| {
                    format!("combination '{}': unknown article '{path_b}'", idea.name)
                })?;
                let pair_evidence = index.evidence_for(*id_a, *id_b);
                if pair_evidence.is_empty() {
                    failed = Some((path_a.clone(), path_b.clone()));
                    break;
                }
                evidence.extend(pair_evidence.iter().cloned());
            }
            if failed.is_some() {
                break;
            }
        }
        if let Some((path_a, path_b)) = failed {
            dropped.push((
                idea.name.clone(),
                format!(
                    "claims a Combination but the pair '{path_a}' + '{path_b}' lacks qualifying evidence (a shared concept in at most half of the run's articles, an explicit link between the two, or semantic similarity at the graph's threshold)"
                ),
            ));
            continue;
        }
        let mut kept_idea = idea.clone();
        kept_idea.pair_evidence = evidence;
        kept.push(kept_idea);
    }
    let _ = index.paths;
    Ok(CombinationCheck {
        ideas: kept,
        dropped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(id: i64, path: &str, concepts: &[&str]) -> RunArticle {
        RunArticle {
            id,
            path: path.into(),
            concepts: concepts.iter().map(|name| (*name).to_string()).collect(),
        }
    }

    fn ids(articles: &[RunArticle]) -> BTreeMap<String, i64> {
        articles
            .iter()
            .map(|article| (article.path.clone(), article.id))
            .collect()
    }

    fn graph_df(articles: &[RunArticle]) -> (BTreeMap<String, usize>, usize) {
        let mut df = BTreeMap::new();
        for article in articles {
            for name in &article.concepts {
                *df.entry(name.clone()).or_insert(0) += 1;
            }
        }
        let total = articles.len();
        (df, total)
    }

    #[test]
    fn shared_concept_in_at_most_half_the_run_qualifies_and_generic_does_not() {
        // Four Articles. "Kafka" is in two of them (half, not more). "API" is
        // in three, so it is generic at ratio 0.5 and also in more than half
        // of the run.
        let articles = vec![
            article(1, "a.md", &["Kafka", "API"]),
            article(2, "b.md", &["Kafka", "API"]),
            article(3, "c.md", &["API"]),
            article(4, "d.md", &["Rust"]),
        ];
        let (df, total) = graph_df(&articles);
        let index =
            build_pair_evidence_index(&articles, &df, total, &[], &[], 0.55, 0.5, &BTreeSet::new());
        let kafka = index.evidence_for(1, 2);
        assert_eq!(kafka.len(), 1);
        assert_eq!(kafka[0].kind, SHARED_CONCEPT);
        assert_eq!(kafka[0].concept.as_deref(), Some("Kafka"));
        assert!(index.evidence_for(1, 3).is_empty());
    }

    #[test]
    fn filter_concept_does_not_count_and_semantic_is_left_off_when_a_concept_remains() {
        let articles = vec![
            article(1, "a.md", &["Kafka", "Rust"]),
            article(2, "b.md", &["Kafka", "Rust"]),
            article(3, "c.md", &["Other"]),
            article(4, "d.md", &["Else"]),
        ];
        let (df, total) = graph_df(&articles);
        let mut omitted = BTreeSet::new();
        omitted.insert("Kafka".into());
        let semantic = vec![SemanticEdge {
            source_id: 1,
            target_id: 2,
            score: 0.9,
            evidence: vec![EvidenceItem {
                source_section: Some("A > Intro".into()),
                target_section: Some("B > Intro".into()),
                score: Some(0.91),
            }],
        }];
        let index =
            build_pair_evidence_index(&articles, &df, total, &[], &semantic, 0.55, 0.5, &omitted);
        let evidence = index.evidence_for(1, 2);
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].concept.as_deref(), Some("Rust"));
        assert!(evidence.iter().all(|item| item.kind != SEMANTIC_SIMILARITY));
    }

    #[test]
    fn explicit_link_and_semantic_similarity_qualify_when_no_shared_concept_remains() {
        let articles = vec![
            article(1, "a.md", &["Alpha"]),
            article(2, "b.md", &["Beta"]),
        ];
        let (df, total) = graph_df(&articles);
        let links = vec![ExplicitLink {
            article_id: 1,
            target_article_id: 2,
        }];
        let index = build_pair_evidence_index(
            &articles,
            &df,
            total,
            &links,
            &[],
            0.55,
            0.5,
            &BTreeSet::new(),
        );
        let evidence = index.evidence_for(1, 2);
        assert_eq!(evidence[0].kind, EXPLICIT_LINK);
        assert_eq!(evidence[0].link_target.as_deref(), Some("b.md"));

        let semantic = vec![SemanticEdge {
            source_id: 2,
            target_id: 1,
            score: 0.6,
            evidence: vec![EvidenceItem {
                source_section: Some("B > Body".into()),
                target_section: Some("A > Body".into()),
                score: Some(0.62),
            }],
        }];
        let only_semantic = build_pair_evidence_index(
            &articles,
            &df,
            total,
            &[],
            &semantic,
            0.55,
            0.5,
            &BTreeSet::new(),
        );
        let item = &only_semantic.evidence_for(1, 2)[0];
        assert_eq!(item.kind, SEMANTIC_SIMILARITY);
        assert_eq!(item.article_a, "a.md");
        assert_eq!(item.article_b, "b.md");
        assert_eq!(item.score, Some(0.62));
        // Sections stay on the stored edge. They are not swapped to follow
        // the canonical article order.
        assert_eq!(item.source_section.as_deref(), Some("B > Body"));
        assert_eq!(item.target_section.as_deref(), Some("A > Body"));

        let below = build_pair_evidence_index(
            &articles,
            &df,
            total,
            &[],
            &semantic,
            0.7,
            0.5,
            &BTreeSet::new(),
        );
        assert!(below.evidence_for(1, 2).is_empty());
    }

    #[test]
    fn a_combination_without_pairwise_evidence_is_dropped() {
        let articles = vec![
            article(1, "a.md", &["Alpha"]),
            article(2, "b.md", &["Beta"]),
            article(3, "c.md", &["Gamma"]),
        ];
        let (df, total) = graph_df(&articles);
        let links = vec![ExplicitLink {
            article_id: 1,
            target_article_id: 2,
        }];
        let index = build_pair_evidence_index(
            &articles,
            &df,
            total,
            &links,
            &[],
            0.55,
            0.5,
            &BTreeSet::new(),
        );
        let ideas = vec![
            Idea {
                name: "Solo".into(),
                articles: vec!["a.md".into()],
                pair_evidence: vec![],
            },
            Idea {
                name: "Linked".into(),
                articles: vec!["b.md".into(), "a.md".into()],
                pair_evidence: vec![],
            },
            Idea {
                name: "Loose".into(),
                articles: vec!["a.md".into(), "c.md".into()],
                pair_evidence: vec![],
            },
        ];
        let check = attach_combination_evidence(&ideas, &index, &ids(&articles)).unwrap();
        assert_eq!(
            check
                .ideas
                .iter()
                .map(|idea| idea.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Solo", "Linked"]
        );
        assert_eq!(check.ideas[1].pair_evidence[0].kind, EXPLICIT_LINK);
        assert!(check.dropped[0].0 == "Loose");
        assert!(check.dropped[0].1.contains("lacks qualifying evidence"));
        assert!(check.dropped[0].1.contains("a.md"));
        assert!(check.dropped[0].1.contains("c.md"));
    }
}
