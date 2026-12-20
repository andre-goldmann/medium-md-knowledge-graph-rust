//! Gather Brave and z.ai hits, read top pages, classify them, and fall back
//! to Grok web search when needed.

use std::sync::{Arc, Mutex};

use super::brave_api::{BraveClient, BraveSearch};
use super::idea_queries::{build_queries, IdeaQuery};
use super::markdowner_secrets::{brave_api_key, zai_standard_api_key};
use super::report::ReportIdea;
use super::web_classifier::{classify_hits, ClassifyOutcome};
use super::web_hits::{
    attach_excerpts, merge_hits, urls_to_read, MergedHit, RawHit,
};
use super::web_search::{GrokSearch, WebFindings, WebSearch};
use super::zai_api::{PageRead, ZaiClient, ZaiWebReader, ZaiWebSearch};
use crate::ideas::client::ModelClient;

pub struct IndexedWebLook {
    brave: Option<BraveClient>,
    zai: Option<ZaiClient>,
    grok: GrokSearch,
}

impl IndexedWebLook {
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        Self {
            brave: BraveClient::from_key(brave_api_key()),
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
        if raw_hits.is_empty() {
            return (self.grok.look(idea), gather_notes);
        }
        let urls = urls_to_read(&raw_hits);
        let (reads, read_notes) = self.read_urls(&urls);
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
            ClassifyOutcome::AllFindsDropped | ClassifyOutcome::Failed(_) => {
                match self.grok.look(idea) {
                    Ok(findings) => (Ok(findings), notes),
                    Err(reason) => (Err(reason), notes),
                }
            }
        }
    }

    fn gather_hits(&self, queries: &[IdeaQuery; 3]) -> (Vec<RawHit>, Vec<String>) {
        let notes = Arc::new(Mutex::new(Vec::new()));
        let hits = Arc::new(Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for query in queries {
                if let Some(brave) = &self.brave {
                    let notes = Arc::clone(&notes);
                    let hits = Arc::clone(&hits);
                    let text = query.text.clone();
                    let kind = query.kind;
                    scope.spawn(move || match brave.search(&text, kind) {
                        Ok(batch) => hits.lock().unwrap().extend(batch),
                        Err(reason) => notes
                            .lock()
                            .unwrap()
                            .push(format!("Brave query '{}': {reason}", text)),
                    });
                }
                if let Some(zai) = &self.zai {
                    let notes = Arc::clone(&notes);
                    let hits = Arc::clone(&hits);
                    let text = query.text.clone();
                    let kind = query.kind;
                    scope.spawn(move || match zai.search(&text, kind) {
                        Ok(batch) => hits.lock().unwrap().extend(batch),
                        Err(reason) => notes
                            .lock()
                            .unwrap()
                            .push(format!("z.ai query '{}': {reason}", text)),
                    });
                }
            }
        });
        if self.brave.is_none() {
            notes
                .lock()
                .unwrap()
                .push("Brave Web Search: no API key in the Markdowner secrets directory".into());
        }
        if self.zai.is_none() {
            notes
                .lock()
                .unwrap()
                .push("z.ai web-search: no Standard API key in the Markdowner secrets directory".into());
        }
        (
            Arc::try_unwrap(hits).unwrap().into_inner().unwrap(),
            Arc::try_unwrap(notes).unwrap().into_inner().unwrap(),
        )
    }

    fn read_urls(&self, urls: &[String]) -> (Vec<PageRead>, Vec<String>) {
        let Some(zai) = &self.zai else {
            return (Vec::new(), Vec::new());
        };
        let reads = Arc::new(Mutex::new(Vec::new()));
        let notes = Arc::new(Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for url in urls {
                let reads = Arc::clone(&reads);
                let notes = Arc::clone(&notes);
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
            Arc::try_unwrap(reads).unwrap().into_inner().unwrap(),
            Arc::try_unwrap(notes).unwrap().into_inner().unwrap(),
        )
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
mod stand_ins {
    use super::*;
    use super::super::web_hits::SearchIndex;
    use std::collections::HashMap;

    pub struct StandInBrave {
        pub responses: HashMap<String, Vec<RawHit>>,
        pub fail: bool,
    }

    impl BraveSearch for StandInBrave {
        fn search(&self, query: &str, query_kind: super::super::idea_queries::QueryKind) -> Result<Vec<RawHit>, String> {
            if self.fail {
                return Err("brave stand-in failed".into());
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

    pub struct StandInZai {
        pub search_responses: HashMap<String, Vec<RawHit>>,
        pub read_responses: HashMap<String, PageRead>,
        pub fail_search: bool,
    }

    impl ZaiWebSearch for StandInZai {
        fn search(&self, query: &str, query_kind: super::super::idea_queries::QueryKind) -> Result<Vec<RawHit>, String> {
            if self.fail_search {
                return Err("zai stand-in failed".into());
            }
            let mut hits = self
                .search_responses
                .get(query)
                .cloned()
                .unwrap_or_default();
            for (rank, hit) in hits.iter_mut().enumerate() {
                hit.query_kind = query_kind;
                hit.index = SearchIndex::Zai;
                hit.rank = rank;
            }
            Ok(hits)
        }
    }

    impl ZaiWebReader for StandInZai {
        fn read(&self, url: &str) -> Result<PageRead, String> {
            self.read_responses
                .get(url)
                .cloned()
                .ok_or_else(|| format!("read failed for {url}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stand_ins::{StandInBrave, StandInZai};
    use super::*;
    use crate::ideas::product_owner::{IdeaKind, ReportIdea};
    use crate::ideas::product_owner::idea_queries::QueryKind;
    use crate::ideas::product_owner::web_hits::SearchIndex;
    use std::collections::HashMap;

    struct FakeClient {
        body: String,
    }

    impl ModelClient for FakeClient {
        fn complete(&mut self, _agent: &str, _system: &str, _user: &str) -> Result<String, String> {
            Ok(self.body.clone())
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
    fn merged_hits_classify_and_attach_excerpts_on_web_finds() {
        let queries = build_queries(&idea());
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
            fail: false,
        };
        let zai = StandInZai {
            search_responses: HashMap::new(),
            read_responses: HashMap::from([(
                "https://regal.example".into(),
                PageRead {
                    title: "Regal".into(),
                    url: "https://regal.example".into(),
                    excerpt: "page text about libraries".into(),
                },
            )]),
            fail_search: false,
        };
        let hits = brave.search(&queries[0].text, queries[0].kind).unwrap();
        let (mut merged, _) = merge_hits(hits);
        let read = zai.read("https://regal.example").unwrap();
        apply_reads(&mut merged, &[read]);
        let mut client = FakeClient {
            body: r#"{"public_projects":[{"name":"Regal","url":"https://regal.example","note":"x"}],"product_name_in_use":[],"covered_premises":[]}"#.into(),
        };
        let outcome = classify_hits(&idea(), &merged, "zai", &mut client);
        let ClassifyOutcome::Ok { findings, .. } = outcome else {
            panic!("expected Ok classification");
        };
        let with_excerpt = copy_excerpts(findings, &merged);
        assert!(with_excerpt.public_projects[0].excerpt.contains("libraries"));
    }
}