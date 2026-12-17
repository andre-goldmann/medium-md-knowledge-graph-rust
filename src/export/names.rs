//! Collision-safe filenames for concept pages, reports, and vault notes.

use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ArticleExportNames {
    pub vault_wiki_targets: Vec<(i64, String)>,
    pub source_wiki_targets: Vec<(i64, String)>,
    pub report_basenames: Vec<(i64, String)>,
}

pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in text.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "untitled".to_string()
    } else {
        slug
    }
}

pub fn article_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

pub fn source_wiki_target(path: &str) -> String {
    let without = path.strip_suffix(".md").unwrap_or(path);
    format!("articles/{without}")
}

pub fn colliding_article_stems<'a>(paths: impl Iterator<Item = &'a str>) -> HashSet<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for path in paths {
        let key = article_stem(path).to_lowercase();
        if let Some(entry) = counts.iter_mut().find(|(stem, _)| stem == &key) {
            entry.1 += 1;
        } else {
            counts.push((key, 1));
        }
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(stem, _)| stem)
        .collect()
}

pub fn allocate_unique_slug(base: &str, used: &mut HashSet<String>, case_insensitive: bool) -> String {
    let key = |value: &str| {
        if case_insensitive {
            value.to_lowercase()
        } else {
            value.to_string()
        }
    };
    let mut name = base.to_string();
    let mut suffix = 2;
    while used.contains(&key(&name)) {
        name = format!("{base}-{suffix}");
        suffix += 1;
    }
    used.insert(key(&name));
    name
}

pub fn article_path_export_maps(articles: &[(i64, String)]) -> ArticleExportNames {
    let colliding = colliding_article_stems(articles.iter().map(|(_, path)| path.as_str()));
    let mut used = HashSet::new();
    let mut names = ArticleExportNames {
        vault_wiki_targets: Vec::new(),
        source_wiki_targets: Vec::new(),
        report_basenames: Vec::new(),
    };
    for (id, path) in articles {
        let stem_key = article_stem(path).to_lowercase();
        let base = if colliding.contains(&stem_key) {
            let disambiguator = path.strip_suffix(".md").unwrap_or(path);
            names
                .vault_wiki_targets
                .push((*id, format!("articles/{disambiguator}")));
            slugify(disambiguator)
        } else {
            let stem = article_stem(path);
            names
                .vault_wiki_targets
                .push((*id, format!("articles/{stem}")));
            stem
        };
        names
            .source_wiki_targets
            .push((*id, source_wiki_target(path)));
        names.report_basenames.push((
            *id,
            allocate_unique_slug(&base, &mut used, true),
        ));
    }
    names
}

pub fn concept_filename_map(concepts: &[(i64, String)]) -> Vec<(i64, String)> {
    let mut used = HashSet::new();
    concepts
        .iter()
        .map(|(id, name)| (*id, allocate_unique_slug(&slugify(name), &mut used, false)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_folds_punctuation_and_keeps_a_fallback() {
        assert_eq!(slugify("Apache Kafka"), "apache-kafka");
        assert_eq!(slugify("  AI Agents  "), "ai-agents");
        assert_eq!(slugify("---"), "untitled");
    }

    #[test]
    fn colliding_stems_keep_their_folders_and_unique_stems_flatten() {
        let articles = vec![
            (1, "guides/post.md".to_string()),
            (2, "notes/post.md".to_string()),
            (3, "unique.md".to_string()),
        ];
        let names = article_path_export_maps(&articles);
        assert_eq!(
            lookup(&names.vault_wiki_targets, 1),
            "articles/guides/post"
        );
        assert_eq!(lookup(&names.vault_wiki_targets, 2), "articles/notes/post");
        assert_eq!(lookup(&names.vault_wiki_targets, 3), "articles/unique");
        assert_eq!(
            lookup(&names.source_wiki_targets, 3),
            "articles/unique"
        );
        assert_eq!(lookup(&names.report_basenames, 1), "guides-post");
        assert_eq!(lookup(&names.report_basenames, 3), "unique");
    }

    fn lookup(pairs: &[(i64, String)], id: i64) -> &str {
        pairs
            .iter()
            .find(|(item_id, _)| *item_id == id)
            .map(|(_, value)| value.as_str())
            .unwrap()
    }
}
