//! Stored readings so a later run can skip an unchanged Article.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::{json, Value};

use super::artifacts;
use super::model::BuildingBlock;
use super::prompts;

#[derive(Clone, Debug)]
pub struct ArticleBrief {
    pub path: String,
    pub content_hash: String,
    pub language: String,
    pub title: String,
    pub paraphrase: String,
    pub problem: String,
    pub approach: String,
    pub mentioned_projects: Vec<BuildingBlock>,
}

impl ArticleBrief {
    fn usable_for(&self, content_hash: &str, language: &str) -> bool {
        self.content_hash == content_hash
            && self.language == language
            && !self.paraphrase.trim().is_empty()
    }

    fn to_payload(&self) -> Value {
        json!({
            "paraphrase": self.paraphrase,
            "problem": self.problem,
            "approach": self.approach,
            "mentioned_projects": self.mentioned_projects,
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "paraphrase": self.paraphrase,
            "problem": self.problem,
            "approach": self.approach,
            "mentioned_projects": self.mentioned_projects,
            "path": self.path,
            "content_hash": self.content_hash,
            "language": self.language,
            "title": self.title,
        })
    }
}

pub struct ArticlePayload {
    pub entries: Vec<Value>,
    pub texts: BTreeMap<String, String>,
    pub full_text_paths: BTreeSet<String>,
}

pub fn prepare_article_payload(
    output_dir: &Path,
    articles_dir: &Path,
    article_hashes: &BTreeMap<String, String>,
    titles: &BTreeMap<String, String>,
    changed_paths: &BTreeSet<String>,
    language: &str,
    eligible_paths: Option<&BTreeSet<String>>,
) -> Result<ArticlePayload, String> {
    let stored = load_briefs(output_dir);
    let full_text_paths = full_text_paths(changed_paths, article_hashes, &stored, language);
    let mut texts = BTreeMap::new();
    for path in article_hashes.keys() {
        let file = articles_dir.join(path);
        let text = fs::read_to_string(&file)
            .map_err(|err| format!("failed to read '{}': {err}", file.display()))?;
        texts.insert(path.clone(), text);
    }
    let mut entries = Vec::new();
    for path in article_hashes.keys() {
        let eligible = eligible_paths.map(|paths| paths.contains(path)).unwrap_or(true);
        let title = titles.get(path).map(String::as_str).unwrap_or("");
        if full_text_paths.contains(path) {
            entries.push(prompts::article_full_entry(
                path,
                title,
                eligible,
                &texts[path],
            ));
        } else {
            entries.push(prompts::article_brief_entry(
                path,
                title,
                eligible,
                stored[path].to_payload(),
            ));
        }
    }
    Ok(ArticlePayload {
        entries,
        texts,
        full_text_paths,
    })
}

pub fn commit_briefs(
    output_dir: &Path,
    raw_briefs: Option<&Value>,
    full_text_paths: &BTreeSet<String>,
    article_hashes: &BTreeMap<String, String>,
    titles: &BTreeMap<String, String>,
    language: &str,
    graph_article_paths: &BTreeSet<String>,
) -> Result<(), String> {
    let mut stored = load_briefs(output_dir);
    let fresh = parse_briefs(
        raw_briefs,
        full_text_paths,
        article_hashes,
        titles,
        language,
    );
    for (path, brief) in fresh {
        stored.insert(path, brief);
    }
    stored.retain(|path, _| graph_article_paths.contains(path));
    let payload = json!({
        "briefs": stored.iter().map(|(path, brief)| (path.clone(), brief.to_json())).collect::<serde_json::Map<String, Value>>(),
    });
    artifacts::write_json(&artifacts::briefs_path(output_dir), &payload)
}

fn load_briefs(output_dir: &Path) -> BTreeMap<String, ArticleBrief> {
    let Some(payload) = artifacts::read_json(&artifacts::briefs_path(output_dir)) else {
        return BTreeMap::new();
    };
    let Some(briefs) = payload.get("briefs").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut result = BTreeMap::new();
    for (path, raw) in briefs {
        let Some(raw) = raw.as_object() else {
            continue;
        };
        if raw.get("path").and_then(Value::as_str).unwrap_or(path).is_empty() {
            continue;
        }
        let brief = ArticleBrief {
            path: raw
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or(path)
                .to_string(),
            content_hash: raw
                .get("content_hash")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            language: raw
                .get("language")
                .and_then(Value::as_str)
                .unwrap_or("en")
                .to_string(),
            title: raw.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
            paraphrase: raw
                .get("paraphrase")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            problem: raw.get("problem").and_then(Value::as_str).unwrap_or("").to_string(),
            approach: raw.get("approach").and_then(Value::as_str).unwrap_or("").to_string(),
            mentioned_projects: raw
                .get("mentioned_projects")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(BuildingBlock::from_value).collect())
                .unwrap_or_default(),
        };
        if brief.paraphrase.trim().is_empty() {
            continue;
        }
        result.insert(brief.path.clone(), brief);
    }
    result
}

fn full_text_paths(
    changed_paths: &BTreeSet<String>,
    article_hashes: &BTreeMap<String, String>,
    stored: &BTreeMap<String, ArticleBrief>,
    language: &str,
) -> BTreeSet<String> {
    let mut full = changed_paths.clone();
    for (path, content_hash) in article_hashes {
        match stored.get(path) {
            Some(brief) if brief.usable_for(content_hash, language) => {}
            _ => {
                full.insert(path.clone());
            }
        }
    }
    full
}

fn parse_briefs(
    raw_briefs: Option<&Value>,
    full_text_paths: &BTreeSet<String>,
    article_hashes: &BTreeMap<String, String>,
    titles: &BTreeMap<String, String>,
    language: &str,
) -> BTreeMap<String, ArticleBrief> {
    let Some(Value::Array(items)) = raw_briefs else {
        return BTreeMap::new();
    };
    let mut result = BTreeMap::new();
    for raw in items {
        let Some(raw) = raw.as_object() else {
            continue;
        };
        let Some(path) = raw.get("path").and_then(Value::as_str) else {
            continue;
        };
        if !full_text_paths.contains(path) {
            continue;
        }
        let paraphrase = raw
            .get("paraphrase")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if paraphrase.trim().is_empty() {
            continue;
        }
        result.insert(
            path.to_string(),
            ArticleBrief {
                path: path.to_string(),
                content_hash: article_hashes.get(path).cloned().unwrap_or_default(),
                language: language.to_string(),
                title: titles.get(path).cloned().unwrap_or_default(),
                paraphrase,
                problem: raw.get("problem").and_then(Value::as_str).unwrap_or("").to_string(),
                approach: raw.get("approach").and_then(Value::as_str).unwrap_or("").to_string(),
                mentioned_projects: raw
                    .get("mentioned_projects")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(BuildingBlock::from_value).collect())
                    .unwrap_or_default(),
            },
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn scratch(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("kg-briefs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn hashes() -> BTreeMap<String, String> {
        BTreeMap::from([("notes.md".into(), "hash-1".into())])
    }

    fn titles() -> BTreeMap<String, String> {
        BTreeMap::from([("notes.md".into(), "Notes".into())])
    }

    #[test]
    fn a_blank_paraphrase_is_not_used_in_place_of_the_article() {
        let root = scratch("blank");
        let articles = root.join("articles");
        let output = root.join("out");
        fs::create_dir_all(&articles).unwrap();
        fs::create_dir_all(&output).unwrap();
        fs::write(articles.join("notes.md"), "# Notes\n\nFull article text.\n").unwrap();
        fs::write(
            artifacts::briefs_path(&output),
            r#"{"briefs":{"notes.md":{"path":"notes.md","content_hash":"hash-1","language":"en","title":"Notes","paraphrase":"","problem":"Lost","approach":"Link","mentioned_projects":[]}}}"#,
        )
        .unwrap();
        let payload = prepare_article_payload(
            &output,
            &articles,
            &hashes(),
            &titles(),
            &BTreeSet::new(),
            "en",
            None,
        )
        .unwrap();
        assert!(payload.full_text_paths.contains("notes.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_returned_blank_paraphrase_is_not_kept() {
        let root = scratch("returned-blank");
        let output = root.join("out");
        fs::create_dir_all(&output).unwrap();
        let raw = serde_json::json!([{
            "path": "notes.md",
            "paraphrase": "  ",
            "problem": "Lost",
            "approach": "Link",
            "mentioned_projects": []
        }]);
        commit_briefs(
            &output,
            Some(&raw),
            &BTreeSet::from(["notes.md".into()]),
            &hashes(),
            &titles(),
            "en",
            &BTreeSet::from(["notes.md".into()]),
        )
        .unwrap();
        let stored = load_briefs(&output);
        assert!(!stored.contains_key("notes.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_brief_with_a_paraphrase_is_reused() {
        let root = scratch("kept");
        let articles = root.join("articles");
        let output = root.join("out");
        fs::create_dir_all(&articles).unwrap();
        fs::create_dir_all(&output).unwrap();
        fs::write(articles.join("notes.md"), "# Notes\n\nFull article text.\n").unwrap();
        fs::write(
            artifacts::briefs_path(&output),
            r#"{"briefs":{"notes.md":{"path":"notes.md","content_hash":"hash-1","language":"en","title":"Notes","paraphrase":"A note about a tool.","problem":"Lost","approach":"Link","mentioned_projects":[]}}}"#,
        )
        .unwrap();
        let payload = prepare_article_payload(
            &output,
            &articles,
            &hashes(),
            &titles(),
            &BTreeSet::new(),
            "en",
            None,
        )
        .unwrap();
        assert!(!payload.full_text_paths.contains("notes.md"));
        let _ = fs::remove_dir_all(&root);
    }
}
