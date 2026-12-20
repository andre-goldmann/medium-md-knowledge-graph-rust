//! Brave-place indexes for the live look: Brave, then Exa, Tavily, Firecrawl.

use super::brave_api::BraveSearch;
use super::exa_api::ExaSearch;
use super::firecrawl_api::FirecrawlSearch;
use super::idea_queries::{IdeaQuery, QueryKind};
use super::tavily_api::TavilySearch;
use super::web_hits::{RawHit, SearchIndex};
use super::zai_api::{ZaiClient, ZaiWebSearch};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BravePlaceSlot {
    Brave,
    Exa,
    Tavily,
    Firecrawl,
}

impl BravePlaceSlot {
    pub fn label(&self) -> &'static str {
        match self {
            BravePlaceSlot::Brave => "Brave",
            BravePlaceSlot::Exa => "Exa",
            BravePlaceSlot::Tavily => "Tavily",
            BravePlaceSlot::Firecrawl => "Firecrawl",
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            BravePlaceSlot::Brave => Some(BravePlaceSlot::Exa),
            BravePlaceSlot::Exa => Some(BravePlaceSlot::Tavily),
            BravePlaceSlot::Tavily => Some(BravePlaceSlot::Firecrawl),
            BravePlaceSlot::Firecrawl => None,
        }
    }
}

#[derive(Copy, Clone)]
pub struct BravePlaceClients<'a> {
    pub brave: Option<&'a dyn BraveSearch>,
    pub exa: Option<&'a dyn ExaSearch>,
    pub tavily: Option<&'a dyn TavilySearch>,
    pub firecrawl: Option<&'a dyn FirecrawlSearch>,
}

pub fn gather_paired_hits(
    clients: BravePlaceClients<'_>,
    zai: Option<&ZaiClient>,
    queries: &[IdeaQuery; 3],
) -> (Vec<RawHit>, Vec<String>) {
    let mut notes = Vec::new();
    let mut hits = Vec::new();
    let mut slot = BravePlaceSlot::Brave;

    if clients.brave.is_none() {
        notes.push(
            "Brave Web Search: no API key in the Markdowner state directory".into(),
        );
    }
    if zai.is_none() {
        notes.push(
            "z.ai web-search: no Standard API key in the Markdowner state directory".into(),
        );
    }

    for query in queries {
        let slot_for_query = slot;
        let query_text = query.text.clone();
        let query_kind = query.kind;
        let (bp_hits, bp_notes, new_slot, zai_hits, zai_err) = std::thread::scope(|scope| {
            let brave_query = query_text.clone();
            let brave_place = scope.spawn(move || {
                brave_place_search(clients, slot_for_query, &brave_query, query_kind)
            });
            let zai_handle = zai.map(|zai| {
                let zai_query = query_text.clone();
                scope.spawn(move || zai.search(&zai_query, query_kind))
            });
            let (bp_hits, bp_notes, new_slot) = brave_place.join().unwrap();
            let (zai_hits, zai_err) = match zai_handle {
                Some(handle) => match handle.join().unwrap() {
                    Ok(batch) => (batch, None),
                    Err(reason) => (Vec::new(), Some(reason)),
                },
                None => (Vec::new(), None),
            };
            (bp_hits, bp_notes, new_slot, zai_hits, zai_err)
        });
        hits.extend(bp_hits);
        hits.extend(zai_hits);
        notes.extend(bp_notes);
        if let Some(reason) = zai_err {
            notes.push(format!("z.ai query '{}': {reason}", query.text));
        }
        slot = new_slot;
    }

    (hits, notes)
}

fn brave_place_search(
    clients: BravePlaceClients<'_>,
    mut slot: BravePlaceSlot,
    query: &str,
    kind: QueryKind,
) -> (Vec<RawHit>, Vec<String>, BravePlaceSlot) {
    let mut notes = Vec::new();
    let mut hits = Vec::new();

    loop {
        match search_slot(clients, slot, query, kind) {
            SlotOutcome::Hits(batch) => {
                hits.extend(batch);
                break;
            }
            SlotOutcome::QuotaExhausted => {
                let Some(next) = slot.next() else {
                    notes.push(format!(
                        "{} Web Search: quota or credits exhausted; no further fallback index",
                        slot.label()
                    ));
                    break;
                };
                notes.push(format!(
                    "{} Web Search: quota or credits exhausted; trying {}",
                    slot.label(),
                    next.label()
                ));
                slot = next;
            }
            SlotOutcome::MissingKey => {
                if slot == BravePlaceSlot::Brave {
                    break;
                }
                notes.push(format!(
                    "{} Web Search: no API key in the Markdowner state directory",
                    slot.label()
                ));
                let Some(next) = slot.next() else {
                    break;
                };
                slot = next;
            }
            SlotOutcome::UnusableKey => {
                if slot == BravePlaceSlot::Brave {
                    notes.push(format!("{} query '{}': unauthorized API key", slot.label(), query));
                    break;
                }
                notes.push(format!(
                    "{} Web Search: unusable API key in the Markdowner state directory",
                    slot.label()
                ));
                let Some(next) = slot.next() else {
                    break;
                };
                slot = next;
            }
            SlotOutcome::Failed(reason) => {
                notes.push(format!("{} query '{}': {reason}", slot.label(), query));
                break;
            }
        }
    }

    (hits, notes, slot)
}

enum SlotOutcome {
    Hits(Vec<RawHit>),
    QuotaExhausted,
    MissingKey,
    UnusableKey,
    Failed(String),
}

fn search_slot(
    clients: BravePlaceClients<'_>,
    slot: BravePlaceSlot,
    query: &str,
    kind: QueryKind,
) -> SlotOutcome {
    match slot {
        BravePlaceSlot::Brave => match clients.brave {
            None => SlotOutcome::MissingKey,
            Some(brave) => map_brave_result(brave.search(query, kind)),
        },
        BravePlaceSlot::Exa => match clients.exa {
            None => SlotOutcome::MissingKey,
            Some(exa) => map_result(exa.search(query, kind), SearchIndex::Exa),
        },
        BravePlaceSlot::Tavily => match clients.tavily {
            None => SlotOutcome::MissingKey,
            Some(tavily) => map_result(tavily.search(query, kind), SearchIndex::Tavily),
        },
        BravePlaceSlot::Firecrawl => match clients.firecrawl {
            None => SlotOutcome::MissingKey,
            Some(firecrawl) => map_result(firecrawl.search(query, kind), SearchIndex::Firecrawl),
        },
    }
}

fn map_brave_result(result: Result<Vec<RawHit>, String>) -> SlotOutcome {
    match result {
        Ok(hits) => SlotOutcome::Hits(hits),
        Err(reason) => map_error_reason(&reason),
    }
}

fn map_result(result: Result<Vec<RawHit>, String>, _index: SearchIndex) -> SlotOutcome {
    match result {
        Ok(hits) => SlotOutcome::Hits(hits),
        Err(reason) => map_error_reason(&reason),
    }
}

fn map_error_reason(reason: &str) -> SlotOutcome {
    if reason.contains("quota or credits exhausted") {
        return SlotOutcome::QuotaExhausted;
    }
    if reason == "the API key is missing" {
        return SlotOutcome::MissingKey;
    }
    if reason == "unauthorized API key" {
        return SlotOutcome::UnusableKey;
    }
    SlotOutcome::Failed(reason.to_string())
}

#[cfg(test)]
pub(crate) mod stand_ins {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    pub struct StandInBrave {
        pub responses: HashMap<String, Vec<RawHit>>,
        pub errors: HashMap<String, String>,
        pub calls: Arc<AtomicUsize>,
    }

    impl BraveSearch for StandInBrave {
        fn search(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(reason) = self.errors.get(query) {
                return Err(reason.clone());
            }
            let mut hits = self.responses.get(query).cloned().unwrap_or_default();
            for (rank, hit) in hits.iter_mut().enumerate() {
                hit.query_kind = query_kind;
                hit.index = SearchIndex::Brave;
                hit.rank = rank;
            }
            Ok(hits)
        }
    }

    pub struct StandInExa {
        pub responses: HashMap<String, Vec<RawHit>>,
        pub errors: HashMap<String, String>,
        pub calls: Arc<AtomicUsize>,
    }

    impl ExaSearch for StandInExa {
        fn search(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(reason) = self.errors.get(query) {
                return Err(reason.clone());
            }
            let mut hits = self.responses.get(query).cloned().unwrap_or_default();
            for (rank, hit) in hits.iter_mut().enumerate() {
                hit.query_kind = query_kind;
                hit.index = SearchIndex::Exa;
                hit.rank = rank;
            }
            Ok(hits)
        }
    }

    pub struct StandInTavily {
        pub responses: HashMap<String, Vec<RawHit>>,
        pub errors: HashMap<String, String>,
        pub calls: Arc<AtomicUsize>,
    }

    impl TavilySearch for StandInTavily {
        fn search(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(reason) = self.errors.get(query) {
                return Err(reason.clone());
            }
            let mut hits = self.responses.get(query).cloned().unwrap_or_default();
            for (rank, hit) in hits.iter_mut().enumerate() {
                hit.query_kind = query_kind;
                hit.index = SearchIndex::Tavily;
                hit.rank = rank;
            }
            Ok(hits)
        }
    }

    pub struct StandInFirecrawl {
        pub responses: HashMap<String, Vec<RawHit>>,
        pub errors: HashMap<String, String>,
        pub calls: Arc<AtomicUsize>,
    }

    impl FirecrawlSearch for StandInFirecrawl {
        fn search(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(reason) = self.errors.get(query) {
                return Err(reason.clone());
            }
            let mut hits = self.responses.get(query).cloned().unwrap_or_default();
            for (rank, hit) in hits.iter_mut().enumerate() {
                hit.query_kind = query_kind;
                hit.index = SearchIndex::Firecrawl;
                hit.rank = rank;
            }
            Ok(hits)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stand_ins::{StandInBrave, StandInExa, StandInFirecrawl, StandInTavily};
    use super::*;
    use crate::ideas::product_owner::http_retry::HttpError;
    use crate::ideas::product_owner::idea_queries::build_queries;
    use crate::ideas::product_owner::{IdeaKind, ReportIdea};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn idea() -> ReportIdea {
        ReportIdea {
            name: "Shelf".into(),
            kind: IdeaKind::SingleArticle,
            section: "### 1. Shelf (Single-article Idea)\n\nPitch: A shelf.\n- Solution: A catalog.\n".into(),
        }
    }

    fn hit(url: &str, index: SearchIndex) -> RawHit {
        RawHit {
            title: url.into(),
            url: url.into(),
            snippet: "s".into(),
            query_kind: QueryKind::IdeaName,
            index,
            rank: 0,
        }
    }

    #[test]
    fn gather_runs_three_brave_queries_one_at_a_time() {
        let queries = build_queries(&idea());
        let brave_calls = Arc::new(AtomicUsize::new(0));
        let brave = StandInBrave {
            responses: HashMap::from([
                (
                    queries[0].text.clone(),
                    vec![hit("https://a.example", SearchIndex::Brave)],
                ),
                (
                    queries[1].text.clone(),
                    vec![hit("https://b.example", SearchIndex::Brave)],
                ),
                (
                    queries[2].text.clone(),
                    vec![hit("https://c.example", SearchIndex::Brave)],
                ),
            ]),
            errors: HashMap::new(),
            calls: Arc::clone(&brave_calls),
        };
        let clients = BravePlaceClients {
            brave: Some(&brave as &dyn BraveSearch),
            exa: None,
            tavily: None,
            firecrawl: None,
        };
        let (hits, _) = gather_paired_hits(clients, None, &queries);
        assert_eq!(hits.len(), 3);
        assert_eq!(brave_calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn brave_quota_moves_later_queries_to_exa_and_keeps_hits() {
        let queries = build_queries(&idea());
        let brave = StandInBrave {
            responses: HashMap::from([(
                queries[0].text.clone(),
                vec![hit("https://kept.example", SearchIndex::Brave)],
            )]),
            errors: HashMap::from([(
                queries[1].text.clone(),
                HttpError::QuotaExhausted.into_message(),
            )]),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let exa_calls = Arc::new(AtomicUsize::new(0));
        let exa = StandInExa {
            responses: HashMap::from([
                (
                    queries[1].text.clone(),
                    vec![hit("https://exa-1.example", SearchIndex::Exa)],
                ),
                (
                    queries[2].text.clone(),
                    vec![hit("https://exa-2.example", SearchIndex::Exa)],
                ),
            ]),
            errors: HashMap::new(),
            calls: Arc::clone(&exa_calls),
        };
        let clients = BravePlaceClients {
            brave: Some(&brave as &dyn BraveSearch),
            exa: Some(&exa as &dyn ExaSearch),
            tavily: None,
            firecrawl: None,
        };
        let mut slot = BravePlaceSlot::Brave;
        let mut all_hits = Vec::new();
        let mut all_notes = Vec::new();
        for query in &queries {
            let (hits, notes, new_slot) =
                brave_place_search(clients, slot, &query.text, query.kind);
            all_hits.extend(hits);
            all_notes.extend(notes);
            slot = new_slot;
        }
        assert!(all_hits.iter().any(|h| h.url == "https://kept.example"));
        assert!(all_hits.iter().any(|h| h.url == "https://exa-1.example"));
        assert_eq!(exa_calls.load(Ordering::SeqCst), 2);
        assert!(all_notes.iter().any(|n| n.contains("Brave") && n.contains("quota")));
        assert!(all_notes.iter().any(|n| n.contains("Exa")));
    }

    #[test]
    fn brave_burst_limit_does_not_start_exa() {
        let queries = build_queries(&idea());
        let brave = StandInBrave {
            responses: HashMap::new(),
            errors: HashMap::from([(
                queries[0].text.clone(),
                HttpError::RateLimited.into_message(),
            )]),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let exa_calls = Arc::new(AtomicUsize::new(0));
        let exa = StandInExa {
            responses: HashMap::new(),
            errors: HashMap::new(),
            calls: Arc::clone(&exa_calls),
        };
        let clients = BravePlaceClients {
            brave: Some(&brave as &dyn BraveSearch),
            exa: Some(&exa as &dyn ExaSearch),
            tavily: None,
            firecrawl: None,
        };
        let (_, notes, slot) =
            brave_place_search(clients, BravePlaceSlot::Brave, &queries[0].text, queries[0].kind);
        assert_eq!(slot, BravePlaceSlot::Brave);
        assert_eq!(exa_calls.load(Ordering::SeqCst), 0);
        assert!(notes[0].contains("rate limit"));
    }

    #[test]
    fn exa_quota_and_missing_exa_key_continue_to_tavily() {
        let queries = build_queries(&idea());
        let exa = StandInExa {
            responses: HashMap::new(),
            errors: HashMap::from([(
                queries[0].text.clone(),
                HttpError::QuotaExhausted.into_message(),
            )]),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let tavily_calls = Arc::new(AtomicUsize::new(0));
        let tavily = StandInTavily {
            responses: HashMap::from([(
                queries[0].text.clone(),
                vec![hit("https://tavily.example", SearchIndex::Tavily)],
            )]),
            errors: HashMap::new(),
            calls: Arc::clone(&tavily_calls),
        };
        let clients = BravePlaceClients {
            brave: None,
            exa: Some(&exa as &dyn ExaSearch),
            tavily: Some(&tavily as &dyn TavilySearch),
            firecrawl: None,
        };
        let (hits, notes, slot) =
            brave_place_search(clients, BravePlaceSlot::Exa, &queries[0].text, queries[0].kind);
        assert_eq!(hits[0].url, "https://tavily.example");
        assert_eq!(slot, BravePlaceSlot::Tavily);
        assert_eq!(tavily_calls.load(Ordering::SeqCst), 1);
        assert!(notes.iter().any(|n| n.contains("Exa")));
    }

    #[test]
    fn tavily_quota_continues_to_firecrawl_search_hits_only() {
        let queries = build_queries(&idea());
        let tavily = StandInTavily {
            responses: HashMap::new(),
            errors: HashMap::from([(
                queries[0].text.clone(),
                HttpError::QuotaExhausted.into_message(),
            )]),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let firecrawl_calls = Arc::new(AtomicUsize::new(0));
        let firecrawl = StandInFirecrawl {
            responses: HashMap::from([(
                queries[0].text.clone(),
                vec![hit("https://fc.example", SearchIndex::Firecrawl)],
            )]),
            errors: HashMap::new(),
            calls: Arc::clone(&firecrawl_calls),
        };
        let clients = BravePlaceClients {
            brave: None,
            exa: None,
            tavily: Some(&tavily as &dyn TavilySearch),
            firecrawl: Some(&firecrawl as &dyn FirecrawlSearch),
        };
        let (hits, _, slot) =
            brave_place_search(clients, BravePlaceSlot::Tavily, &queries[0].text, queries[0].kind);
        assert_eq!(hits[0].index, SearchIndex::Firecrawl);
        assert_eq!(slot, BravePlaceSlot::Firecrawl);
        assert_eq!(firecrawl_calls.load(Ordering::SeqCst), 1);
    }
}