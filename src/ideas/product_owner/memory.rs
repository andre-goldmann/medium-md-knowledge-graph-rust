//! The analyzed-idea memory: each analyzed Idea's name and its one current
//! standing, which a person may edit by hand and the next pass trusts.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use super::artifacts;
use crate::ideas::artifacts::write_json;

#[derive(Clone, Debug, PartialEq)]
pub struct AnalyzedIdea {
    pub name: String,
    pub standing: String,
    /// Directory name under `analyzed/`, stable across passes for this Idea.
    pub artifact_dir: Option<String>,
}

pub fn load(output_dir: &Path) -> Result<Vec<AnalyzedIdea>, String> {
    let path = artifacts::analyzed_path(output_dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|_| unusable_memory())?;
    let payload: Value = serde_json::from_str(&text).map_err(|_| unusable_memory())?;
    let Some(items) = payload.get("ideas").and_then(Value::as_array) else {
        return Err(unusable_memory());
    };
    let mut entries = Vec::new();
    for raw in items {
        let Some(map) = raw.as_object() else {
            continue;
        };
        let Some(name) = map.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        entries.push(AnalyzedIdea {
            name: name.to_string(),
            standing: map
                .get("standing")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            artifact_dir: map
                .get("artifact_dir")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string),
        });
    }
    Ok(entries)
}

fn unusable_memory() -> String {
    "The analyzed-idea memory exists and cannot be trusted.".to_string()
}

pub fn store(output_dir: &Path, ideas: &[AnalyzedIdea]) -> Result<(), String> {
    let payload = json!({
        "ideas": ideas
            .iter()
            .map(|entry| {
                let mut map = json!({ "name": entry.name, "standing": entry.standing });
                if let Some(ref dir) = entry.artifact_dir {
                    map["artifact_dir"] = json!(dir);
                }
                map
            })
            .collect::<Vec<_>>(),
    });
    write_json(&artifacts::analyzed_path(output_dir), &payload)
}

/// One analyzed Idea has one entry. A pass on an Idea whose name is already
/// remembered replaces that pair's standing; a pass on a different Idea
/// appends its own entry.
pub fn upsert(
    ideas: &mut Vec<AnalyzedIdea>,
    name: &str,
    standing: &str,
    artifact_dir: Option<String>,
) {
    if let Some(entry) = ideas
        .iter_mut()
        .find(|entry| super::names_match(&entry.name, name))
    {
        entry.standing = standing.to_string();
        if artifact_dir.is_some() {
            entry.artifact_dir = artifact_dir;
        }
    } else {
        ideas.push(AnalyzedIdea {
            name: name.to_string(),
            standing: standing.to_string(),
            artifact_dir,
        });
    }
}

/// Serializes product-owner passes that share one ideas output directory.
pub fn with_output_lock<T>(
    output_dir: &Path,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    fs::create_dir_all(output_dir)
        .map_err(|err| format!("failed to create '{}': {err}", output_dir.display()))?;
    let lock_path = output_dir.join(".analyzed-ideas.lock");
    let mut acquired = None;
    for _ in 0..600 {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut lock) => {
                write!(lock, "{}", std::process::id()).map_err(|err| {
                    format!("failed to lock analyzed-idea memory: {err}")
                })?;
                acquired = Some(LockGuard { path: lock_path.clone() });
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if lock_is_stale(&lock_path) {
                    let stale = lock_path.with_extension("stale");
                    if fs::rename(&lock_path, &stale).is_ok() {
                        let _ = fs::remove_file(&stale);
                    }
                    continue;
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(err) => {
                return Err(format!("failed to lock analyzed-idea memory: {err}"));
            }
        }
    }
    let Some(_guard) = acquired else {
        return Err("the analyzed-idea memory is locked by another pass".to_string());
    };
    work()
}

struct LockGuard {
    path: PathBuf,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let pid = fs::read_to_string(&self.path).unwrap_or_default();
        if pid.trim() == std::process::id().to_string() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn lock_is_stale(path: &Path) -> bool {
    let pid = fs::read_to_string(path).unwrap_or_default();
    let pid = pid.trim();
    if pid.is_empty() {
        return false;
    }
    !Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("kg-pass-memory-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn entries_round_trip_and_upsert_keeps_one_standing_per_name() {
        let root = scratch("round");
        let mut ideas = Vec::new();
        upsert(&mut ideas, "Shelf", "standing one", Some("shelf".into()));
        upsert(&mut ideas, "Pair Tool", "standing two", None);
        upsert(&mut ideas, "shelf", "standing three", None);
        upsert(&mut ideas, "Überraschung", "standing four", None);
        upsert(&mut ideas, "überraschung", "standing five", None);
        assert_eq!(ideas.len(), 3);
        assert_eq!(ideas[0].name, "Shelf");
        assert_eq!(ideas[0].standing, "standing three");
        assert_eq!(ideas[2].name, "Überraschung");
        assert_eq!(ideas[2].standing, "standing five");
        assert!(ideas.iter().any(|entry| entry.name.eq_ignore_ascii_case("SHELF")));
        store(&root, &ideas).unwrap();
        let loaded = load(&root).unwrap();
        assert_eq!(loaded, ideas);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_file_reads_as_no_analyzed_ideas() {
        let root = scratch("missing");
        assert!(load(&root).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unusable_file_is_not_read_as_empty() {
        let root = scratch("unusable");
        fs::write(root.join("analyzed-ideas.json"), "not json").unwrap();
        let error = load(&root).unwrap_err();
        assert!(error.contains("analyzed-idea memory"), "{error}");
        assert_eq!(
            fs::read_to_string(root.join("analyzed-ideas.json")).unwrap(),
            "not json"
        );
        fs::write(
            root.join("analyzed-ideas.json"),
            "{\"ideas\": [{\"name\": \"\"}, {\"standing\": \"s\"}]}",
        )
        .unwrap();
        assert!(load(&root).is_ok());
        fs::write(root.join("analyzed-ideas.json"), "{\"standings\": []}").unwrap();
        assert!(load(&root).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stale_lock_does_not_block_the_next_pass() {
        let root = scratch("stale-lock");
        fs::write(root.join(".analyzed-ideas.lock"), "999999").unwrap();
        let ran = with_output_lock(&root, || Ok(7)).unwrap();
        assert_eq!(ran, 7);
        assert!(!root.join(".analyzed-ideas.lock").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_pass_releases_the_lock() {
        let root = scratch("failed-lock");
        let error = with_output_lock(&root, || Err::<(), _>("pass failed".into())).unwrap_err();
        assert_eq!(error, "pass failed");
        assert!(!root.join(".analyzed-ideas.lock").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_removed_by_hand_is_absent_and_the_rest_is_trusted() {
        let root = scratch("hand");
        store(
            &root,
            &[
                AnalyzedIdea {
                    name: "Kept".into(),
                    standing: "kept standing".into(),
                    artifact_dir: None,
                },
                AnalyzedIdea {
                    name: "Removed".into(),
                    standing: "gone".into(),
                    artifact_dir: None,
                },
            ],
        )
        .unwrap();
        // A hand edit removes one name and rewords one standing.
        fs::write(
            root.join("analyzed-ideas.json"),
            "{\"ideas\":[{\"name\":\"Kept\",\"standing\":\"hand-edited standing\"}]}",
        )
        .unwrap();
        let loaded = load(&root).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Kept");
        assert_eq!(loaded[0].standing, "hand-edited standing");
        assert!(!loaded.iter().any(|entry| entry.name.eq_ignore_ascii_case("Removed")));
        let _ = fs::remove_dir_all(&root);
    }
}
