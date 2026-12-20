use std::path::PathBuf;
use std::sync::Mutex;

use crate::api::TokenPair;
use crate::settings::Settings;

pub struct ApiState {
    pub settings: Settings,
    pub tokens: TokenPair,
    pub graph_rebuilding: Mutex<bool>,
}

impl ApiState {
    pub fn new(settings: Settings, tokens: TokenPair) -> Self {
        Self {
            settings,
            tokens,
            graph_rebuilding: Mutex::new(false),
        }
    }

    pub fn articles_root(&self) -> &PathBuf {
        &self.settings.paths.articles_dir
    }
}