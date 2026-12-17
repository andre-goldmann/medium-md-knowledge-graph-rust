//! Chunk cosine similarity and the article-level top-k mean.
//!
//! Vectors are L2-normalized, so similarity is the dot product. Evidence keeps
//! the top-k cross-article matches at or above the chunk threshold. The
//! article score used by relationship rules is the mean of the top-k matches
//! with no threshold, so a pair just below the evidence cutoff still carries
//! its true score.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

#[derive(Clone, Debug, PartialEq)]
pub struct ChunkMeta {
    pub chunk_id: i64,
    pub article_id: i64,
    pub heading_path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChunkMatch {
    pub source_chunk_id: i64,
    pub target_chunk_id: i64,
    pub score: f64,
    pub source_heading_path: String,
    pub target_heading_path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArticlePairMatches {
    pub article_a_id: i64,
    pub article_b_id: i64,
    pub article_score: f64,
    pub raw_score: f64,
    pub matches: Vec<ChunkMatch>,
}

#[derive(Clone)]
struct HeapEntry {
    score: f64,
    source_chunk_id: i64,
    target_chunk_id: i64,
    matched: Option<ChunkMatch>,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.score == other.score
            && self.source_chunk_id == other.source_chunk_id
            && self.target_chunk_id == other.target_chunk_id
    }
}

impl Eq for HeapEntry {}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Min-heap by score, then by chunk ids, matching `heapq` replacement order.
impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .partial_cmp(&other.score)
            .unwrap_or(Ordering::Equal)
            .then(self.source_chunk_id.cmp(&other.source_chunk_id))
            .then(self.target_chunk_id.cmp(&other.target_chunk_id))
    }
}

fn push_top_k(heap: &mut BinaryHeap<std::cmp::Reverse<HeapEntry>>, entry: HeapEntry, top_k: usize) {
    if top_k == 0 {
        return;
    }
    if heap.len() < top_k {
        heap.push(std::cmp::Reverse(entry));
        return;
    }
    if let Some(std::cmp::Reverse(smallest)) = heap.peek() {
        if entry.score > smallest.score {
            heap.pop();
            heap.push(std::cmp::Reverse(entry));
        }
    }
}

/// `matrix[i]` is the embedding of `chunk_meta[i]`.
pub fn compute_article_pair_matches(
    matrix: &[Vec<f64>],
    chunk_meta: &[ChunkMeta],
    top_k: usize,
    threshold: f64,
) -> Vec<ArticlePairMatches> {
    if chunk_meta.len() < 2 || matrix.len() != chunk_meta.len() {
        return Vec::new();
    }
    let mut evidence: BTreeMap<(i64, i64), BinaryHeap<std::cmp::Reverse<HeapEntry>>> =
        BTreeMap::new();
    let mut raw: BTreeMap<(i64, i64), BinaryHeap<std::cmp::Reverse<HeapEntry>>> = BTreeMap::new();
    for i in 0..chunk_meta.len() - 1 {
        let a = &chunk_meta[i];
        for j in (i + 1)..chunk_meta.len() {
            let b = &chunk_meta[j];
            if a.article_id == b.article_id {
                continue;
            }
            let score = dot(&matrix[i], &matrix[j]);
            let key = if a.article_id <= b.article_id {
                (a.article_id, b.article_id)
            } else {
                (b.article_id, a.article_id)
            };
            if score >= 0.0 {
                let raw_entry = HeapEntry {
                    score,
                    source_chunk_id: a.chunk_id.min(b.chunk_id),
                    target_chunk_id: a.chunk_id.max(b.chunk_id),
                    matched: None,
                };
                push_top_k(raw.entry(key).or_default(), raw_entry, top_k);
            }
            if score < threshold {
                continue;
            }
            let (source, target) = if a.article_id <= b.article_id {
                (a, b)
            } else {
                (b, a)
            };
            let matched = ChunkMatch {
                source_chunk_id: source.chunk_id,
                target_chunk_id: target.chunk_id,
                score,
                source_heading_path: source.heading_path.clone(),
                target_heading_path: target.heading_path.clone(),
            };
            let entry = HeapEntry {
                score,
                source_chunk_id: matched.source_chunk_id,
                target_chunk_id: matched.target_chunk_id,
                matched: Some(matched),
            };
            push_top_k(evidence.entry(key).or_default(), entry, top_k);
        }
    }

    let mut keys: BTreeMap<(i64, i64), ()> = BTreeMap::new();
    for key in evidence.keys().chain(raw.keys()) {
        keys.insert(*key, ());
    }
    let mut results = Vec::new();
    for key in keys.into_keys() {
        let mut matches: Vec<ChunkMatch> = evidence
            .remove(&key)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|std::cmp::Reverse(entry)| entry.matched)
            .collect();
        matches.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.source_chunk_id.cmp(&b.source_chunk_id))
                .then(a.target_chunk_id.cmp(&b.target_chunk_id))
        });
        let raw_heap = raw.remove(&key).unwrap_or_default();
        let raw_scores: Vec<f64> = raw_heap
            .into_iter()
            .map(|std::cmp::Reverse(entry)| entry.score)
            .collect();
        let raw_score = if raw_scores.is_empty() {
            0.0
        } else {
            raw_scores.iter().sum::<f64>() / raw_scores.len() as f64
        };
        let article_score = if matches.is_empty() {
            0.0
        } else {
            matches.iter().map(|item| item.score).sum::<f64>() / matches.len() as f64
        };
        results.push(ArticlePairMatches {
            article_a_id: key.0,
            article_b_id: key.1,
            article_score,
            raw_score,
            matches,
        });
    }
    results
}

fn dot(left: &[f64], right: &[f64]) -> f64 {
    left.iter().zip(right).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_k_mean_keeps_raw_score_below_the_evidence_threshold() {
        let matrix = vec![
            vec![1.0, 0.0],
            vec![1.0, 0.0],
            vec![0.6, 0.8],
            vec![0.0, 1.0],
        ];
        let meta = vec![
            ChunkMeta {
                chunk_id: 1,
                article_id: 1,
                heading_path: "A > X".into(),
            },
            ChunkMeta {
                chunk_id: 2,
                article_id: 2,
                heading_path: "B > X".into(),
            },
            ChunkMeta {
                chunk_id: 3,
                article_id: 2,
                heading_path: "B > Y".into(),
            },
            ChunkMeta {
                chunk_id: 4,
                article_id: 3,
                heading_path: "C > X".into(),
            },
        ];
        let top2 = compute_article_pair_matches(&matrix, &meta, 2, 0.5);
        let pair = top2
            .iter()
            .find(|pair| (pair.article_a_id, pair.article_b_id) == (1, 2))
            .unwrap();
        assert!((pair.article_score - 0.8).abs() < 1e-9);
        assert_eq!(pair.matches[0].source_chunk_id, 1);
        assert_eq!(pair.matches[0].target_chunk_id, 2);
        assert_eq!(pair.matches[0].source_heading_path, "A > X");
        let zero = top2
            .iter()
            .find(|pair| (pair.article_a_id, pair.article_b_id) == (1, 3))
            .unwrap();
        assert!(zero.raw_score.abs() < 1e-9);
        assert!(zero.matches.is_empty());
        assert!(top2
            .iter()
            .all(|pair| pair.article_a_id < pair.article_b_id));
    }
}
