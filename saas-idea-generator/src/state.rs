use serde::{Deserialize, Serialize};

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
    pub idea_report: String,
    pub analyzed_json: String,
    pub graph_rebuilding: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflineArticle {
    pub path: String,
    pub title: String,
    pub body: String,
}

impl Default for OfflineArticle {
    fn default() -> Self {
        Self {
            path: String::new(),
            title: String::new(),
            body: String::new(),
        }
    }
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
    pub offline: OfflineCopy,
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            origin: String::new(),
            token: String::new(),
            last_pull: None,
            offline: OfflineCopy::default(),
        }
    }
}

impl SyncState {
    fn store_path() -> std::path::PathBuf {
        std::env::var_os("SAAS_IDEA_GENERATOR_STATE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join("saas-idea-generator-state.json")
            })
    }

    pub fn persist(&self) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::store_path(), text);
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