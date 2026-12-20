use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppScreen {
    Articles,
    Ideas,
    ProductOwner,
    Analyzed,
    Sync,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OfflineCopy {
    pub articles: Vec<OfflineArticle>,
    pub article_hashes: BTreeMap<String, String>,
    pub related_reports: BTreeMap<String, String>,
    pub idea_report: String,
    pub idea_report_sha256: String,
    pub analyzed: Vec<AnalyzedCopy>,
    pub analyzed_sha256: String,
    pub graph_sha256: String,
    pub graph_rebuilding: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflineArticle {
    pub path: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnalyzedCopy {
    pub name: String,
    pub standing: String,
    pub project_description: String,
    pub backlog: String,
}

impl OfflineCopy {
    pub fn articles_filtered(&self, query: &str) -> Vec<OfflineArticle> {
        let q = query.trim().to_lowercase();
        self.articles
            .iter()
            .filter(|article| {
                q.is_empty()
                    || article.title.to_lowercase().contains(&q)
                    || article.body.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncState {
    pub origin: String,
    pub token: String,
    pub last_pull: Option<String>,
    pub last_error: String,
    pub waiting: bool,
    pub offline: OfflineCopy,
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            origin: String::new(),
            token: String::new(),
            last_pull: None,
            last_error: String::new(),
            waiting: false,
            offline: OfflineCopy::default(),
        }
    }
}

impl SyncState {
    fn store_path() -> std::path::PathBuf {
        if let Some(path) = std::env::var_os("SAAS_IDEA_GENERATOR_STATE") {
            return std::path::PathBuf::from(path);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return std::path::PathBuf::from(home)
                .join(".saas-idea-generator")
                .join("state.json");
        }
        std::env::temp_dir().join("saas-idea-generator-state.json")
    }

    pub fn persist(&self) {
        let path = Self::store_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn load() -> Self {
        let path = Self::store_path();
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(state) = serde_json::from_str(&text) {
                return state;
            }
        }
        Self::default()
    }
}
