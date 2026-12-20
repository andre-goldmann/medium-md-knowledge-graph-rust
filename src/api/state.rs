use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::api::TokenPair;
use crate::ideas::product_owner::LiveLook;
use crate::ideas::ModelClient;
use crate::settings::Settings;

pub type RebuildFn = Arc<dyn Fn(&Settings) -> Result<(), String> + Send + Sync>;

pub struct ApiState {
    pub settings: Settings,
    pub tokens: TokenPair,
    pub graph_rebuilding: Mutex<bool>,
    pub graph_rebuild_error: Mutex<Option<String>>,
    pub ideas_client: Mutex<Option<Box<dyn ModelClient>>>,
    pub live_look: Mutex<Option<Box<dyn LiveLook>>>,
    rebuild: Mutex<Option<RebuildFn>>,
    rebuild_pending: AtomicUsize,
    rebuild_worker: AtomicBool,
}

impl ApiState {
    pub fn new(settings: Settings, tokens: TokenPair) -> Self {
        Self {
            settings,
            tokens,
            graph_rebuilding: Mutex::new(false),
            graph_rebuild_error: Mutex::new(None),
            ideas_client: Mutex::new(None),
            live_look: Mutex::new(None),
            rebuild: Mutex::new(None),
            rebuild_pending: AtomicUsize::new(0),
            rebuild_worker: AtomicBool::new(false),
        }
    }

    pub fn set_rebuild(&self, rebuild: RebuildFn) {
        if let Ok(mut slot) = self.rebuild.lock() {
            *slot = Some(rebuild);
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

    pub fn request_graph_rebuild(self: &Arc<Self>) {
        self.snapshot_last_graph();
        self.rebuild_pending.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut flag) = self.graph_rebuilding.lock() {
            *flag = true;
        }
        if self
            .rebuild_worker
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let state = Arc::clone(self);
            std::thread::spawn(move || run_rebuild_worker(state));
        }
    }
}

fn run_rebuild_worker(state: Arc<ApiState>) {
    loop {
        let pending = state.rebuild_pending.swap(0, Ordering::SeqCst);
        if pending == 0 {
            state.rebuild_worker.store(false, Ordering::SeqCst);
            if state.rebuild_pending.load(Ordering::SeqCst) > 0
                && state
                    .rebuild_worker
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                continue;
            }
            if state.rebuild_pending.load(Ordering::SeqCst) == 0 {
                if let Ok(mut flag) = state.graph_rebuilding.lock() {
                    *flag = false;
                }
            }
            return;
        }
        let result = run_one_rebuild(&state);
        if let Ok(mut slot) = state.graph_rebuild_error.lock() {
            *slot = result.err();
        }
    }
}

fn run_one_rebuild(state: &ApiState) -> Result<(), String> {
    if let Ok(slot) = state.rebuild.lock() {
        if let Some(rebuild) = slot.as_ref() {
            return rebuild(&state.settings);
        }
    }
    let settings = state.settings.clone();
    let mut encoder = crate::embed::MiniLm::load(&settings.embeddings)?;
    crate::pipeline::run_pipeline(&settings, false, &mut encoder).map(|_| ())
}
