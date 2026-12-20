//! Search hits the live look merges from Brave-place indexes and z.ai before classification.

use std::collections::HashMap;

use super::idea_queries::QueryKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchIndex {
    Brave,
    Exa,
    Tavily,
    Firecrawl,
    Zai,
}

impl SearchIndex {
    pub fn label(&self) -> &'static str {
        match self {
            SearchIndex::Brave => "Brave",
            SearchIndex::Exa => "Exa",
            SearchIndex::Tavily => "Tavily",
            SearchIndex::Firecrawl => "Firecrawl",
            SearchIndex::Zai => "z.ai",
        }
    }

    pub fn is_brave_place(self) -> bool {
        !matches!(self, SearchIndex::Zai)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub query_kind: QueryKind,
    pub index: SearchIndex,
    pub rank: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MergedHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub query_kind: QueryKind,
    pub indexes: Vec<SearchIndex>,
    pub excerpt: String,
}

pub fn merge_hits(hits: Vec<RawHit>) -> (Vec<MergedHit>, Vec<String>) {
    let mut notes = Vec::new();
    let mut by_url: HashMap<String, MergedHit> = HashMap::new();
    for hit in hits {
        let key = normalize_url(&hit.url);
        if key.is_empty() {
            continue;
        }
        if let Some(existing) = by_url.get_mut(&key) {
            if !existing.indexes.contains(&hit.index) {
                notes.push(format!(
                    "URL '{}' appeared in both {} and {}",
                    hit.url,
                    existing.indexes[0].label(),
                    hit.index.label()
                ));
                existing.indexes.push(hit.index);
            }
            if existing.title.trim().is_empty() && !hit.title.trim().is_empty() {
                existing.title = hit.title.clone();
            }
            if existing.snippet.trim().is_empty() && !hit.snippet.trim().is_empty() {
                existing.snippet = hit.snippet.clone();
            }
        } else {
            by_url.insert(
                key,
                MergedHit {
                    title: hit.title,
                    url: hit.url,
                    snippet: hit.snippet,
                    query_kind: hit.query_kind,
                    indexes: vec![hit.index],
                    excerpt: String::new(),
                },
            );
        }
    }
    let mut merged: Vec<MergedHit> = by_url.into_values().collect();
    merged.sort_by(|left, right| left.url.cmp(&right.url));
    (merged, notes)
}

/// The first five http or https URLs to read, by query priority and index
/// interleave within each query.
pub fn urls_to_read(hits: &[RawHit]) -> Vec<String> {
    let kinds = [
        QueryKind::IdeaName,
        QueryKind::PitchSolution,
        QueryKind::Premises,
    ];
    let mut chosen = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for kind in kinds {
        let max_rank = hits
            .iter()
            .filter(|hit| hit.query_kind == kind)
            .map(|hit| hit.rank)
            .max()
            .unwrap_or(0);
        for rank in 0..=max_rank {
            if chosen.len() >= 5 {
                return chosen;
            }
            if let Some(hit) = hits.iter().find(|hit| {
                hit.query_kind == kind && hit.index.is_brave_place() && hit.rank == rank
            }) {
                push_url(hit, &mut chosen, &mut seen);
            }
            if chosen.len() >= 5 {
                return chosen;
            }
            if let Some(hit) = hits
                .iter()
                .find(|hit| hit.query_kind == kind && hit.index == SearchIndex::Zai && hit.rank == rank)
            {
                push_url(hit, &mut chosen, &mut seen);
            }
        }
    }
    chosen
}

fn push_url(hit: &RawHit, chosen: &mut Vec<String>, seen: &mut std::collections::HashSet<String>) {
    let Some(url) = readable_url(&hit.url) else {
        return;
    };
    let key = normalize_url(&url);
    if seen.insert(key) {
        chosen.push(url);
    }
}

pub fn readable_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.starts_with("http://") || url.starts_with("https://") {
        Some(url.to_string())
    } else {
        None
    }
}

pub fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

pub fn trim_excerpt(text: &str, max_chars: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        collapsed.chars().take(max_chars).collect()
    }
}

pub fn attach_excerpts(hits: &mut [MergedHit], reads: &[(String, String, String)]) {
    let mut by_url: HashMap<String, (String, String)> = HashMap::new();
    for (title, url, excerpt) in reads {
        by_url.insert(normalize_url(url), (title.clone(), excerpt.clone()));
    }
    for hit in hits.iter_mut() {
        if let Some((title, excerpt)) = by_url.get(&normalize_url(&hit.url)) {
            if hit.title.trim().is_empty() {
                hit.title = title.clone();
            }
            hit.excerpt = excerpt.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(
        url: &str,
        kind: QueryKind,
        index: SearchIndex,
        rank: usize,
    ) -> RawHit {
        RawHit {
            title: url.into(),
            url: url.into(),
            snippet: format!("snippet-{url}"),
            query_kind: kind,
            index,
            rank,
        }
    }

    #[test]
    fn duplicate_urls_merge_and_note_both_indexes() {
        let hits = vec![
            raw("https://example.com/a", QueryKind::IdeaName, SearchIndex::Brave, 0),
            raw("https://example.com/a/", QueryKind::IdeaName, SearchIndex::Zai, 0),
        ];
        let (merged, notes) = merge_hits(hits);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].indexes.len(), 2);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("Brave"));
        assert!(notes[0].contains("z.ai"));
    }

    #[test]
    fn url_selection_skips_a_seen_url_and_takes_the_next_rank() {
        let hits = vec![
            raw("https://a.example", QueryKind::IdeaName, SearchIndex::Brave, 0),
            raw("https://a.example", QueryKind::IdeaName, SearchIndex::Brave, 1),
            raw("https://b.example", QueryKind::IdeaName, SearchIndex::Zai, 0),
        ];
        assert_eq!(
            urls_to_read(&hits),
            vec!["https://a.example".to_string(), "https://b.example".to_string()]
        );
    }

    #[test]
    fn url_selection_respects_query_priority_and_interleave() {
        let hits = vec![
            raw("https://a.example", QueryKind::IdeaName, SearchIndex::Brave, 0),
            raw("https://b.example", QueryKind::IdeaName, SearchIndex::Zai, 0),
            raw("https://c.example", QueryKind::PitchSolution, SearchIndex::Brave, 0),
            raw("https://d.example", QueryKind::Premises, SearchIndex::Brave, 0),
            raw("https://e.example", QueryKind::Premises, SearchIndex::Zai, 0),
            raw("https://f.example", QueryKind::Premises, SearchIndex::Brave, 1),
        ];
        assert_eq!(
            urls_to_read(&hits),
            vec![
                "https://a.example".to_string(),
                "https://b.example".to_string(),
                "https://c.example".to_string(),
                "https://d.example".to_string(),
                "https://e.example".to_string(),
            ]
        );
    }

    #[test]
    fn excerpts_trim_to_five_hundred_characters() {
        let long = "word ".repeat(200);
        let trimmed = trim_excerpt(&long, 500);
        assert!(trimmed.chars().count() <= 500);
    }
}