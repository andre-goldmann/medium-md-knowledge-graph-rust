use std::path::PathBuf;
use std::sync::Mutex;

use crate::api::TokenPair;
use crate::ideas::product_owner::LiveLook;
use crate::ideas::ModelClient;
use crate::settings::Settings;

pub struct ApiState {
    pub settings: Settings,
    pub tokens: TokenPair,
    pub graph_rebuilding: Mutex<bool>,
    pub ideas_client: Mutex<Option<Box<dyn ModelClient>>>,
    pub live_look: Mutex<Option<Box<dyn LiveLook>>>,
}

impl ApiState {
    pub fn new(settings: Settings, tokens: TokenPair) -> Self {
        Self {
            settings,
            tokens,
            graph_rebuilding: Mutex::new(false),
            ideas_client: Mutex::new(None),
            live_look: Mutex::new(None),
        }
    }

    pub fn articles_root(&self) -> &PathBuf {
        &self.settings.paths.articles_dir
    }

    pub fn last_graph_path(&self) -> PathBuf {
        let db = &self.settings.paths.database_path;
        let mut last = db.clone();
        last.set_extension("db.last");
        last
    }

    pub fn graph_read_path(&self) -> PathBuf {
        let rebuilding = self
            .graph_rebuilding
            .lock()
            .map(|flag| *flag)
            .unwrap_or(false);
        let last = self.last_graph_path();
        if rebuilding && last.exists() {
            last
        } else {
            self.settings.paths.database_path.clone()
        }
    }

    pub fn snapshot_last_graph(&self) {
        let db = &self.settings.paths.database_path;
        if db.exists() {
            let _ = std::fs::copy(db, self.last_graph_path());
        }
    }
}
