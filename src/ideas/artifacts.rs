//! File layout of one ideas run. All five files live in the configured output directory.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub const REPORT_NAME: &str = "idea-report.md";
pub const IDEAS_NAME: &str = "ideas.json";
pub const HISTORY_NAME: &str = "idea-history.json";
pub const BRIEFS_NAME: &str = "article-briefs.json";
pub const RUN_STATE_NAME: &str = "idea-run-state.json";

pub fn report_path(output_dir: &Path) -> PathBuf {
    output_dir.join(REPORT_NAME)
}

pub fn ideas_path(output_dir: &Path) -> PathBuf {
    output_dir.join(IDEAS_NAME)
}

pub fn history_path(output_dir: &Path) -> PathBuf {
    output_dir.join(HISTORY_NAME)
}

pub fn briefs_path(output_dir: &Path) -> PathBuf {
    output_dir.join(BRIEFS_NAME)
}

pub fn run_state_path(output_dir: &Path) -> PathBuf {
    output_dir.join(RUN_STATE_NAME)
}

pub fn write_json(path: &Path, payload: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(payload).map_err(|err| err.to_string())?;
    fs::write(path, format!("{text}\n"))
        .map_err(|err| format!("failed to write '{}': {err}", path.display()))
}

pub fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}
