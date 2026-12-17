//! The connection-validity and answer-faithfulness verifier.
//!
//! Connection validity scores each labeled pair from the links the graph
//! stored. A strongly related pair needs `RELATED_TO` and `SHARES_CONCEPT`,
//! and every listed shared concept named by its canonical name or an alias.
//! A partially related pair needs the shared-concept link and must not carry
//! the same-theme link. An unrelated pair must carry neither. Article order
//! is ignored. Similarity edges and explicit links are reported and never
//! change a verdict.

use std::collections::{BTreeMap, BTreeSet};

use crate::vocab::normalize_label;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairRelation {
    StronglyRelated,
    PartiallyRelated,
    Unrelated,
}

impl PairRelation {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "strongly_related" => Self::StronglyRelated,
            "partially_related" => Self::PartiallyRelated,
            "unrelated" => Self::Unrelated,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::StronglyRelated => "strongly_related",
            Self::PartiallyRelated => "partially_related",
            Self::Unrelated => "unrelated",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkKind {
    SameTheme,
    SharedConcept,
}

impl LinkKind {
    fn label(self) -> &'static str {
        match self {
            Self::SameTheme => "same-theme",
            Self::SharedConcept => "shared-concept",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabeledPair {
    pub source: String,
    pub target: String,
    pub relation: PairRelation,
    pub shared_concepts: Vec<String>,
    pub quotes: Vec<String>,
    pub hard_negative: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredLink {
    pub source: String,
    pub target: String,
    pub concepts: Vec<String>,
    pub evidence_chunks: Vec<String>,
    pub score: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ConnectionValidityInput {
    pub articles: BTreeSet<String>,
    /// Normalized alias or name to the canonical name, as stored by ingestion.
    pub alias_table: BTreeMap<String, String>,
    pub pairs: Vec<LabeledPair>,
    pub same_theme_links: Vec<StoredLink>,
    pub shared_concept_links: Vec<StoredLink>,
    pub similarity_edges: Vec<StoredLink>,
    pub explicit_links: Vec<StoredLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairResult {
    pub pair: LabeledPair,
    pub passed: bool,
    pub reasons: Vec<String>,
    pub quote_hits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionValidityResult {
    pub pairs: Vec<PairResult>,
    pub hard_negatives_with_forbidden_link: usize,
    pub similarity_edges_by_relation: BTreeMap<String, usize>,
    pub explicit_links_by_relation: BTreeMap<String, usize>,
}

impl ConnectionValidityResult {
    pub fn passed(&self) -> bool {
        self.pairs.iter().all(|result| result.passed)
    }

    pub fn passed_count(&self) -> usize {
        self.pairs.iter().filter(|result| result.passed).count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerCheck {
    pub question: String,
    pub article: String,
    pub positive: bool,
    pub passages: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citation {
    pub article: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerCase {
    pub check: AnswerCheck,
    pub refused: bool,
    pub citations: Vec<Citation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerCaseResult {
    pub check: AnswerCheck,
    pub passed: bool,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct VerificationReport {
    pub answer_faithfulness: Option<Vec<AnswerCaseResult>>,
    pub connection_validity: Option<ConnectionValidityResult>,
}

pub fn verify(
    connection: Option<&ConnectionValidityInput>,
    answers: Option<&[AnswerCase]>,
    ingested_articles: Option<&BTreeSet<String>>,
) -> VerificationReport {
    VerificationReport {
        answer_faithfulness: answers.map(|cases| {
            let articles = ingested_articles.cloned().unwrap_or_default();
            cases
                .iter()
                .map(|case| verify_answer_case(case, &articles))
                .collect()
        }),
        connection_validity: connection.map(verify_connection),
    }
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn verify_answer_case(case: &AnswerCase, articles: &BTreeSet<String>) -> AnswerCaseResult {
    let mut reasons = Vec::new();
    if !articles.contains(&case.check.article) {
        reasons.push(format!("article not ingested: {}", case.check.article));
        return AnswerCaseResult {
            check: case.check.clone(),
            passed: false,
            reasons,
        };
    }
    let mut outside: BTreeSet<&str> = BTreeSet::new();
    for citation in &case.citations {
        if citation.article != case.check.article {
            outside.insert(&citation.article);
        }
    }
    if !outside.is_empty() {
        reasons.push(format!(
            "citation from another article: {}",
            outside.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    if case.check.positive {
        if case.refused {
            reasons.push("reader refused a positive check".into());
        }
        let own: Vec<&str> = case
            .citations
            .iter()
            .filter(|citation| citation.article == case.check.article)
            .map(|citation| citation.text.as_str())
            .collect();
        for passage in &case.check.passages {
            let collapsed = collapse_whitespace(passage);
            let found = own
                .iter()
                .any(|text| collapse_whitespace(text).contains(&collapsed));
            if !found {
                reasons.push(format!("passage not found in one cited chunk: {passage:?}"));
            }
        }
    } else if !case.refused {
        reasons.push("negative was not refused".into());
    }
    AnswerCaseResult {
        check: case.check.clone(),
        passed: reasons.is_empty(),
        reasons,
    }
}

fn links_between<'a>(links: &'a [StoredLink], source: &str, target: &str) -> Vec<&'a StoredLink> {
    links
        .iter()
        .filter(|link| {
            (link.source == source && link.target == target)
                || (link.source == target && link.target == source)
        })
        .collect()
}

fn concept_index(alias_table: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut index = BTreeMap::new();
    for (alias, canonical) in alias_table {
        let canonical_key = normalize_label(canonical);
        index
            .entry(canonical_key.clone())
            .or_insert_with(|| canonical_key.clone());
        index.insert(normalize_label(alias), canonical_key);
    }
    index
}

fn concept_key(name: &str, index: &BTreeMap<String, String>) -> String {
    let normalized = normalize_label(name);
    index.get(&normalized).cloned().unwrap_or(normalized)
}

struct Policy {
    required: &'static [LinkKind],
    forbidden: &'static [LinkKind],
    scores_listed_concepts: bool,
}

fn policy(relation: PairRelation) -> Policy {
    match relation {
        PairRelation::StronglyRelated => Policy {
            required: &[LinkKind::SameTheme, LinkKind::SharedConcept],
            forbidden: &[],
            scores_listed_concepts: true,
        },
        PairRelation::PartiallyRelated => Policy {
            required: &[LinkKind::SharedConcept],
            forbidden: &[LinkKind::SameTheme],
            scores_listed_concepts: true,
        },
        PairRelation::Unrelated => Policy {
            required: &[],
            forbidden: &[LinkKind::SameTheme, LinkKind::SharedConcept],
            scores_listed_concepts: false,
        },
    }
}

fn verify_connection(connection: &ConnectionValidityInput) -> ConnectionValidityResult {
    let index = concept_index(&connection.alias_table);
    let mut pairs = Vec::new();
    let mut hard_negatives_with_forbidden_link = 0;
    let mut similarity_edges_by_relation = BTreeMap::from([
        ("strongly_related".into(), 0),
        ("partially_related".into(), 0),
        ("unrelated".into(), 0),
    ]);
    let mut explicit_links_by_relation = similarity_edges_by_relation.clone();

    for pair in &connection.pairs {
        let mut reasons = Vec::new();
        let missing: Vec<&str> = [pair.source.as_str(), pair.target.as_str()]
            .into_iter()
            .filter(|article| !connection.articles.contains(*article))
            .collect();
        if !missing.is_empty() {
            reasons.push(format!("article not ingested: {}", missing.join(", ")));
            pairs.push(PairResult {
                pair: pair.clone(),
                passed: false,
                reasons,
                quote_hits: vec![],
            });
            continue;
        }

        let theme = links_between(&connection.same_theme_links, &pair.source, &pair.target);
        let concepts = links_between(&connection.shared_concept_links, &pair.source, &pair.target);
        let similarity = links_between(&connection.similarity_edges, &pair.source, &pair.target);
        let explicit = links_between(&connection.explicit_links, &pair.source, &pair.target);
        let present = |kind: LinkKind| match kind {
            LinkKind::SameTheme => !theme.is_empty(),
            LinkKind::SharedConcept => !concepts.is_empty(),
        };
        let rule = policy(pair.relation);
        for kind in rule.required {
            if !present(*kind) {
                reasons.push(format!("missing {} link", kind.label()));
            }
        }
        let mut forbidden_present = false;
        for kind in rule.forbidden {
            if present(*kind) {
                forbidden_present = true;
                reasons.push(format!("forbidden {} link", kind.label()));
            }
        }
        if rule.scores_listed_concepts {
            let stored: BTreeSet<String> = concepts
                .iter()
                .flat_map(|link| link.concepts.iter())
                .map(|name| concept_key(name, &index))
                .collect();
            for concept in &pair.shared_concepts {
                if !stored.contains(&concept_key(concept, &index)) {
                    reasons.push(format!("missing shared concept: {concept}"));
                }
            }
        }
        let mut evidence_chunks = Vec::new();
        for link in theme
            .iter()
            .chain(concepts.iter())
            .chain(similarity.iter())
            .chain(explicit.iter())
        {
            evidence_chunks.extend(link.evidence_chunks.iter().cloned());
        }
        let quote_hits = pair
            .quotes
            .iter()
            .filter(|quote| {
                evidence_chunks
                    .iter()
                    .any(|chunk| chunk.contains(quote.as_str()))
            })
            .cloned()
            .collect();
        if pair.hard_negative && forbidden_present {
            hard_negatives_with_forbidden_link += 1;
        }
        *similarity_edges_by_relation
            .get_mut(pair.relation.as_str())
            .unwrap() += similarity.len();
        *explicit_links_by_relation
            .get_mut(pair.relation.as_str())
            .unwrap() += explicit.len();
        pairs.push(PairResult {
            pair: pair.clone(),
            passed: reasons.is_empty(),
            reasons,
            quote_hits,
        });
    }

    ConnectionValidityResult {
        pairs,
        hard_negatives_with_forbidden_link,
        similarity_edges_by_relation,
        explicit_links_by_relation,
    }
}

pub fn format_report(report: &VerificationReport) -> String {
    let mut lines = Vec::new();
    match &report.answer_faithfulness {
        None => lines.push("answer faithfulness: NOT RUN (no reader responses supplied)".into()),
        Some(cases) => {
            let passed = cases.iter().filter(|case| case.passed).count();
            let verdict = if passed == cases.len() {
                "PASS"
            } else {
                "FAIL"
            };
            lines.push(format!(
                "answer faithfulness: {verdict} ({passed}/{} cases)",
                cases.len()
            ));
            for case in cases {
                let marker = if case.passed { "pass" } else { "FAIL" };
                lines.push(format!(
                    "  [{marker}] {}",
                    collapse_whitespace(&case.check.question)
                ));
                for reason in &case.reasons {
                    lines.push(format!("      - {reason}"));
                }
            }
        }
    }
    match &report.connection_validity {
        None => lines.push("connection validity: NOT RUN (connection input not supplied)".into()),
        Some(connection) => {
            let verdict = if connection.passed() { "PASS" } else { "FAIL" };
            lines.push(format!(
                "connection validity: {verdict} ({}/{} pairs)",
                connection.passed_count(),
                connection.pairs.len()
            ));
            for result in &connection.pairs {
                let marker = if result.passed { "pass" } else { "FAIL" };
                let hard = if result.pair.hard_negative {
                    " (hard negative)"
                } else {
                    ""
                };
                lines.push(format!(
                    "  [{marker}] {} -> {} [{}]{hard}",
                    result.pair.source,
                    result.pair.target,
                    result.pair.relation.as_str()
                ));
                for quote in &result.quote_hits {
                    lines.push(format!("      evidence quote hit: {quote:?}"));
                }
                for reason in &result.reasons {
                    lines.push(format!("      - {reason}"));
                }
            }
            lines.push(format!(
                "hard negatives with a forbidden link: {}",
                connection.hard_negatives_with_forbidden_link
            ));
            lines.push(format!(
                "similarity edges by relation: {}",
                format_counts(&connection.similarity_edges_by_relation)
            ));
            lines.push(format!(
                "explicit links by relation: {}",
                format_counts(&connection.explicit_links_by_relation)
            ));
        }
    }
    lines.join("\n")
}

fn format_counts(counts: &BTreeMap<String, usize>) -> String {
    ["strongly_related", "partially_related", "unrelated"]
        .into_iter()
        .map(|relation| format!("{relation}={}", counts.get(relation).copied().unwrap_or(0)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(source: &str, target: &str, concepts: &[&str]) -> StoredLink {
        StoredLink {
            source: source.into(),
            target: target.into(),
            concepts: concepts.iter().map(|name| (*name).to_string()).collect(),
            evidence_chunks: vec![],
            score: Some(1.0),
        }
    }

    fn pair(
        source: &str,
        target: &str,
        relation: PairRelation,
        concepts: &[&str],
        hard: bool,
    ) -> LabeledPair {
        LabeledPair {
            source: source.into(),
            target: target.into(),
            relation,
            shared_concepts: concepts.iter().map(|name| (*name).to_string()).collect(),
            quotes: vec![],
            hard_negative: hard,
        }
    }

    #[test]
    fn connection_policies_and_alias_match() {
        let mut alias = BTreeMap::new();
        alias.insert("angular".into(), "Angular".into());
        let input = ConnectionValidityInput {
            articles: BTreeSet::from(["alpha.md".into(), "beta.md".into(), "gamma.md".into()]),
            alias_table: alias,
            pairs: vec![
                pair(
                    "alpha.md",
                    "beta.md",
                    PairRelation::StronglyRelated,
                    &["angular"],
                    false,
                ),
                pair(
                    "alpha.md",
                    "gamma.md",
                    PairRelation::PartiallyRelated,
                    &["Angular"],
                    false,
                ),
                pair("beta.md", "gamma.md", PairRelation::Unrelated, &[], true),
                pair(
                    "alpha.md",
                    "missing.md",
                    PairRelation::Unrelated,
                    &[],
                    false,
                ),
            ],
            same_theme_links: vec![link("beta.md", "alpha.md", &[])],
            shared_concept_links: vec![
                link("alpha.md", "beta.md", &["Angular"]),
                link("gamma.md", "alpha.md", &["Angular"]),
            ],
            similarity_edges: vec![link("alpha.md", "beta.md", &[])],
            explicit_links: vec![],
        };
        let result = verify_connection(&input);
        assert!(result.pairs[0].passed, "{:?}", result.pairs[0].reasons);
        assert!(result.pairs[1].passed, "{:?}", result.pairs[1].reasons);
        assert!(result.pairs[2].passed, "{:?}", result.pairs[2].reasons);
        assert!(!result.pairs[3].passed);
        assert!(result.pairs[3].reasons[0].contains("article not ingested: missing.md"));
        assert!(!result.passed());
        assert_eq!(result.similarity_edges_by_relation["strongly_related"], 1);
    }

    #[test]
    fn partial_pair_fails_when_the_same_theme_link_is_present() {
        let input = ConnectionValidityInput {
            articles: BTreeSet::from(["a.md".into(), "b.md".into()]),
            alias_table: BTreeMap::new(),
            pairs: vec![pair(
                "a.md",
                "b.md",
                PairRelation::PartiallyRelated,
                &["Rust"],
                false,
            )],
            same_theme_links: vec![link("a.md", "b.md", &[])],
            shared_concept_links: vec![link("a.md", "b.md", &["Rust"])],
            similarity_edges: vec![],
            explicit_links: vec![],
        };
        let result = verify_connection(&input);
        assert!(!result.pairs[0].passed);
        assert!(result.pairs[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("forbidden same-theme")));
    }

    #[test]
    fn positive_answer_needs_the_passage_inside_one_cited_chunk() {
        let articles = BTreeSet::from(["a.md".into()]);
        let case = AnswerCase {
            check: AnswerCheck {
                question: "Where is the budget?".into(),
                article: "a.md".into(),
                positive: true,
                passages: vec!["token budget".into()],
            },
            refused: false,
            citations: vec![Citation {
                article: "a.md".into(),
                text: "The token   budget stays local.".into(),
            }],
        };
        assert!(verify_answer_case(&case, &articles).passed);
        let mut refused = case.clone();
        refused.refused = true;
        assert!(!verify_answer_case(&refused, &articles).passed);
    }
}
