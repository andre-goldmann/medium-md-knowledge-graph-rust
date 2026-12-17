//! File layout of one product owner pass. The pair lives in its own
//! directory under `analyzed/`, one directory per Idea, so a later pass on
//! one Idea replaces only that pair. The analyzed-idea memory sits beside
//! the Idea report the pass reads.

use std::path::{Path, PathBuf};

pub const ANALYZED_NAME: &str = "analyzed-ideas.json";
pub const PAIR_DIR_NAME: &str = "analyzed";
pub const DESCRIPTION_NAME: &str = "project-description.md";
pub const BACKLOG_NAME: &str = "backlog.md";

pub fn analyzed_path(output_dir: &Path) -> PathBuf {
    output_dir.join(ANALYZED_NAME)
}

pub fn pair_dir(output_dir: &Path, idea_name: &str) -> PathBuf {
    output_dir.join(PAIR_DIR_NAME).join(slug(idea_name))
}

pub fn description_path(pair_dir: &Path) -> PathBuf {
    pair_dir.join(DESCRIPTION_NAME)
}

pub fn backlog_path(pair_dir: &Path) -> PathBuf {
    pair_dir.join(BACKLOG_NAME)
}

/// One stable directory name per Idea name, case-insensitive on purpose:
/// a second pass naming the Idea with different casing replaces the same pair.
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in name.chars().flat_map(|ch| ch.to_lowercase()) {
        if ch.is_alphanumeric() {
            slug.push(ch);
            pending_dash = false;
        } else if !slug.is_empty() && !pending_dash {
            slug.push('-');
            pending_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "idea".to_string()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slug_is_lowercase_and_stable_across_casing_and_punctuation() {
        assert_eq!(slug("Microservice Impact Map"), "microservice-impact-map");
        assert_eq!(slug("microservice impact map"), "microservice-impact-map");
        assert_eq!(slug("Order Flow Guardian (2)"), "order-flow-guardian-2");
        assert_eq!(slug("  --Überraschung--  "), "überraschung");
        assert_eq!(slug("///"), "idea");
    }

    #[test]
    fn the_pair_dir_is_one_directory_per_idea() {
        let output = Path::new("out");
        assert_eq!(
            pair_dir(output, "Shelf"),
            Path::new("out").join("analyzed").join("shelf")
        );
        assert_eq!(description_path(&pair_dir(output, "Shelf")), Path::new("out/analyzed/shelf/project-description.md"));
        assert_eq!(backlog_path(&pair_dir(output, "Shelf")), Path::new("out/analyzed/shelf/backlog.md"));
        assert_eq!(analyzed_path(output), Path::new("out/analyzed-ideas.json"));
    }
}
