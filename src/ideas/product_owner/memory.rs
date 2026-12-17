//! The analyzed-idea memory: each analyzed Idea's name and its one current
//! standing, which a person may edit by hand and the next pass trusts.

use std::path::Path;

use serde_json::{json, Value};

use super::artifacts;
use crate::ideas::artifacts::{read_json, write_json};

#[derive(Clone, Debug, PartialEq)]
pub struct AnalyzedIdea {
    pub name: String,
    pub standing: String,
}

pub fn load(output_dir: &Path) -> Vec<AnalyzedIdea> {
    let Some(payload) = read_json(&artifacts::analyzed_path(output_dir)) else {
        return Vec::new();
    };
    let Some(items) = payload.get("ideas").and_then(Value::as_array) else {
        return Vec::new();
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
        });
    }
    entries
}

pub fn store(output_dir: &Path, ideas: &[AnalyzedIdea]) -> Result<(), String> {
    let payload = json!({
        "ideas": ideas
            .iter()
            .map(|entry| json!({ "name": entry.name, "standing": entry.standing }))
            .collect::<Vec<_>>(),
    });
    write_json(&artifacts::analyzed_path(output_dir), &payload)
}

/// One analyzed Idea has one entry. A pass on an Idea whose name is already
/// remembered replaces that pair's standing; a pass on a different Idea
/// appends its own entry.
pub fn upsert(ideas: &mut Vec<AnalyzedIdea>, name: &str, standing: &str) {
    if let Some(entry) = ideas
        .iter_mut()
        .find(|entry| super::names_match(&entry.name, name))
    {
        entry.standing = standing.to_string();
    } else {
        ideas.push(AnalyzedIdea {
            name: name.to_string(),
            standing: standing.to_string(),
        });
    }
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
        upsert(&mut ideas, "Shelf", "standing one");
        upsert(&mut ideas, "Pair Tool", "standing two");
        upsert(&mut ideas, "shelf", "standing three");
        upsert(&mut ideas, "Überraschung", "standing four");
        upsert(&mut ideas, "überraschung", "standing five");
        assert_eq!(ideas.len(), 3);
        assert_eq!(ideas[0].name, "Shelf");
        assert_eq!(ideas[0].standing, "standing three");
        assert_eq!(ideas[2].name, "Überraschung");
        assert_eq!(ideas[2].standing, "standing five");
        assert!(ideas.iter().any(|entry| entry.name.eq_ignore_ascii_case("SHELF")));
        store(&root, &ideas).unwrap();
        let loaded = load(&root);
        assert_eq!(loaded, ideas);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_or_unusable_file_reads_as_no_analyzed_ideas() {
        let root = scratch("missing");
        assert!(load(&root).is_empty());
        fs::write(root.join("analyzed-ideas.json"), "not json").unwrap();
        assert!(load(&root).is_empty());
        fs::write(
            root.join("analyzed-ideas.json"),
            "{\"ideas\": [{\"name\": \"\"}, {\"standing\": \"s\"}]}",
        )
        .unwrap();
        assert!(load(&root).is_empty());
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
                },
                AnalyzedIdea {
                    name: "Removed".into(),
                    standing: "gone".into(),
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
        let loaded = load(&root);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Kept");
        assert_eq!(loaded[0].standing, "hand-edited standing");
        assert!(!loaded.iter().any(|entry| entry.name.eq_ignore_ascii_case("Removed")));
        let _ = fs::remove_dir_all(&root);
    }
}
