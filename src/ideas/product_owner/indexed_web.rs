//! Gather Brave-place and z.ai hits, read top pages, classify them, and fall back
//! to Grok web search when needed.

use super::brave_api::BraveClient;
use super::brave_place::{gather_paired_hits, BravePlaceClients};
use super::exa_api::ExaClient;
use super::firecrawl_api::FirecrawlClient;
use super::idea_queries::build_queries;
use super::markdowner_secrets::{
    brave_api_key, exa_api_key, firecrawl_api_key, tavily_api_key, zai_standard_api_key,
};
use super::report::ReportIdea;
use super::tavily_api::TavilyClient;
use super::web_classifier::{classify_hits, ClassifyOutcome};
use super::web_hits::{
    attach_excerpts, merge_hits, urls_to_read, MergedHit, RawHit,
};
use super::web_search::{GrokSearch, WebFindings, WebSearch};
use super::zai_api::{PageRead, ZaiClient, ZaiWebReader};
use crate::ideas::client::ModelClient;

pub struct IndexedWebLook {
    brave: Option<BraveClient>,
    exa: Option<ExaClient>,
    tavily: Option<TavilyClient>,
    firecrawl: Option<FirecrawlClient>,
    zai: Option<ZaiClient>,
    grok: GrokSearch,
}

impl IndexedWebLook {
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        Self {
            brave: BraveClient::from_key(brave_api_key()),
            exa: ExaClient::from_key(exa_api_key()),
            tavily: TavilyClient::from_key(tavily_api_key()),
            firecrawl: FirecrawlClient::from_key(firecrawl_api_key()),
            zai: ZaiClient::from_key(zai_standard_api_key()),
            grok: GrokSearch::from_settings(settings),
        }
    }

    pub fn look(
        &self,
        idea: &ReportIdea,
        agent: &str,
        client: &mut dyn ModelClient,
    ) -> (Result<WebFindings, String>, Vec<String>) {
        let queries = build_queries(idea);
        let (raw_hits, gather_notes) = self.gather_hits(&queries);
        finish_look(
            idea,
            raw_hits,
            gather_notes,
            self.zai.as_ref(),
            agent,
            client,
            &self.grok,
        )
    }

    fn gather_hits(&self, queries: &[super::idea_queries::IdeaQuery; 3]) -> (Vec<RawHit>, Vec<String>) {
        let clients = BravePlaceClients {
            brave: self
                .brave
                .as_ref()
                .map(|client| client as &dyn super::brave_api::BraveSearch),
            exa: self
                .exa
                .as_ref()
                .map(|client| client as &dyn super::exa_api::ExaSearch),
            tavily: self
                .tavily
                .as_ref()
                .map(|client| client as &dyn super::tavily_api::TavilySearch),
            firecrawl: self
                .firecrawl
                .as_ref()
                .map(|client| client as &dyn super::firecrawl_api::FirecrawlSearch),
        };
        gather_paired_hits(clients, self.zai.as_ref(), queries)
    }

    fn read_urls(&self, urls: &[String]) -> (Vec<PageRead>, Vec<String>) {
        read_urls_with_zai(self.zai.as_ref(), urls)
    }
}

fn read_urls_with_zai(zai: Option<&ZaiClient>, urls: &[String]) -> (Vec<PageRead>, Vec<String>) {
        let Some(zai) = zai else {
            return (Vec::new(), Vec::new());
        };
        let reads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let notes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for url in urls {
                let reads = std::sync::Arc::clone(&reads);
                let notes = std::sync::Arc::clone(&notes);
                let url = url.clone();
                scope.spawn(move || match zai.read(&url) {
                    Ok(read) => reads.lock().unwrap().push(read),
                    Err(reason) => notes
                        .lock()
                        .unwrap()
                        .push(format!("web-reader for '{url}': {reason}")),
                });
            }
        });
        (
            std::sync::Arc::try_unwrap(reads).unwrap().into_inner().unwrap(),
            std::sync::Arc::try_unwrap(notes).unwrap().into_inner().unwrap(),
        )
}

fn finish_look(
    idea: &ReportIdea,
    raw_hits: Vec<RawHit>,
    gather_notes: Vec<String>,
    zai: Option<&ZaiClient>,
    agent: &str,
    client: &mut dyn ModelClient,
    grok: &dyn WebSearch,
) -> (Result<WebFindings, String>, Vec<String>) {
    if raw_hits.is_empty() {
        return (grok.look(idea), gather_notes);
    }
    let urls = urls_to_read(&raw_hits);
    let (reads, read_notes) = read_urls_with_zai(zai, &urls);
    let (mut merged, merge_notes) = merge_hits(raw_hits);
    let mut notes = gather_notes;
    notes.extend(merge_notes);
    notes.extend(read_notes);
    apply_reads(&mut merged, &reads);
    match classify_hits(idea, &merged, agent, client) {
        ClassifyOutcome::Ok {
            findings,
            notes: drop_notes,
        } => {
            notes.extend(drop_notes);
            (Ok(copy_excerpts(findings, &merged)), notes)
        }
        ClassifyOutcome::AllFindsDropped { notes: drop_notes } => {
            notes.extend(drop_notes);
            match grok.look(idea) {
                Ok(findings) => (Ok(findings), notes),
                Err(reason) => (Err(reason), notes),
            }
        }
        ClassifyOutcome::Failed(reason) => {
            notes.push(format!("classification failed: {reason}"));
            match grok.look(idea) {
                Ok(findings) => (Ok(findings), notes),
                Err(grok_reason) => (Err(grok_reason), notes),
            }
        }
    }
}

fn apply_reads(merged: &mut [MergedHit], reads: &[PageRead]) {
    let tuples: Vec<(String, String, String)> = reads
        .iter()
        .map(|read| (read.title.clone(), read.url.clone(), read.excerpt.clone()))
        .collect();
    attach_excerpts(merged, &tuples);
}

fn copy_excerpts(findings: WebFindings, merged: &[MergedHit]) -> WebFindings {
    let excerpt = |url: &str| -> String {
        merged
            .iter()
            .find(|hit| hit.url.eq_ignore_ascii_case(url))
            .map(|hit| hit.excerpt.clone())
            .unwrap_or_default()
    };
    WebFindings {
        public_projects: findings
            .public_projects
            .into_iter()
            .map(|mut project| {
                project.excerpt = excerpt(&project.url);
                project
            })
            .collect(),
        product_names: findings
            .product_names
            .into_iter()
            .map(|mut name| {
                name.excerpt = excerpt(&name.url);
                name
            })
            .collect(),
        covered_premises: findings
            .covered_premises
            .into_iter()
            .map(|mut premise| {
                premise.excerpt = excerpt(&premise.url);
                premise
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::product_owner::idea_queries::QueryKind;
    use crate::ideas::product_owner::web_hits::SearchIndex;
    use crate::ideas::product_owner::{IdeaKind, ReportIdea};
    use std::collections::HashMap;

    struct FakeClient {
        body: String,
    }

    impl ModelClient for FakeClient {
        fn complete(&mut self, _agent: &str, _system: &str, _user: &str) -> Result<String, String> {
            Ok(self.body.clone())
        }
    }

    struct FakeGrok {
        called: std::cell::Cell<bool>,
    }

    impl WebSearch for FakeGrok {
        fn look(&self, _idea: &ReportIdea) -> Result<WebFindings, String> {
            self.called.set(true);
            Err("grok should not run".into())
        }
    }

    fn idea() -> ReportIdea {
        ReportIdea {
            name: "Shelf".into(),
            kind: IdeaKind::SingleArticle,
            section: "### 1. Shelf (Single-article Idea)\n\nPitch: A shelf.\n- Solution: A catalog.\n".into(),
        }
    }

    #[test]
    fn classification_on_gathered_hits_does_not_call_grok() {
        use super::super::brave_place::stand_ins::StandInBrave;
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc;

        let report = idea();
        let queries = super::super::idea_queries::build_queries(&report);
        let brave = StandInBrave {
            responses: HashMap::from([(
                queries[0].text.clone(),
                vec![RawHit {
                    title: "Regal".into(),
                    url: "https://regal.example".into(),
                    snippet: "snippet".into(),
                    query_kind: QueryKind::IdeaName,
                    index: SearchIndex::Brave,
                    rank: 0,
                }],
            )]),
            errors: HashMap::new(),
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let clients = super::super::brave_place::BravePlaceClients {
            brave: Some(&brave as &dyn super::super::brave_api::BraveSearch),
            exa: None,
            tavily: None,
            firecrawl: None,
        };
        let (raw_hits, gather_notes) =
            super::super::brave_place::gather_paired_hits(clients, None, &queries);
        let grok = FakeGrok {
            called: std::cell::Cell::new(false),
        };
        let mut client = FakeClient {
            body: r#"{"public_projects":[{"name":"Regal","url":"https://regal.example","note":"x"}],"product_name_in_use":[],"covered_premises":[]}"#.into(),
        };
        let (result, _) = finish_look(
            &report,
            raw_hits,
            gather_notes,
            None,
            "zai",
            &mut client,
            &grok,
        );
        assert!(result.is_ok());
        assert!(!grok.called.get());
    }

    struct RecordingGrok {
        called: std::cell::Cell<bool>,
    }

    impl WebSearch for RecordingGrok {
        fn look(&self, _idea: &ReportIdea) -> Result<WebFindings, String> {
            self.called.set(true);
            Ok(WebFindings {
                public_projects: Vec::new(),
                product_names: Vec::new(),
                covered_premises: Vec::new(),
            })
        }
    }

    #[test]
    fn no_hits_falls_back_to_grok() {
        let grok = RecordingGrok {
            called: std::cell::Cell::new(false),
        };
        let mut client = FakeClient {
            body: String::new(),
        };
        let (result, _) = finish_look(&idea(), Vec::new(), Vec::new(), None, "zai", &mut client, &grok);
        assert!(result.is_ok());
        assert!(grok.called.get());
    }

    #[test]
    fn dropped_classification_notes_reach_the_standing_and_grok_runs() {
        let grok = RecordingGrok {
            called: std::cell::Cell::new(false),
        };
        let mut client = FakeClient {
            body: r#"{"public_projects":[{"name":"X","url":"https://other.example","note":""}],"product_name_in_use":[],"covered_premises":[]}"#.into(),
        };
        let hits = vec![RawHit {
            title: "Regal".into(),
            url: "https://regal.example".into(),
            snippet: "snippet".into(),
            query_kind: QueryKind::IdeaName,
            index: SearchIndex::Brave,
            rank: 0,
        }];
        let (result, notes) = finish_look(&idea(), hits, Vec::new(), None, "zai", &mut client, &grok);
        assert!(result.is_ok());
        assert!(grok.called.get());
        assert!(
            notes.iter().any(|note| note.contains("https://other.example")),
            "{notes:?}"
        );
    }
}