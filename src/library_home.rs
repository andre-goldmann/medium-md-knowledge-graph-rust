//! Canonical Article library home: Articles as root Markdown, generated data in subfolders.

use std::path::{Component, Path, PathBuf};

use crate::settings::{PathsSettings, Settings};

/// Subfolder names under a library home that never hold Article Markdown.
pub const GENERATED_DIR_NAMES: &[&str] = &[
    "data",
    "vault",
    "concepts",
    "local-medium-out",
    "models",
    "export",
    "analyzed",
    "evals",
];

/// After loading settings, expand relative generated paths under `library_home`.
pub fn finalize_library_home(settings: &mut Settings) {
    let Some(home) = settings.paths.library_home.clone() else {
        return;
    };
    let home = lexical_absolute(&home);
    settings.paths.library_home = Some(home.clone());
    settings.paths.root_article_scan = true;

    if is_default_articles_dir(&settings.paths.articles_dir) {
        settings.paths.articles_dir = home.clone();
    } else {
        join_if_relative(&mut settings.paths.articles_dir, &home);
    }

    join_if_relative(&mut settings.paths.concepts_dir, &home);
    join_if_relative(&mut settings.paths.vault_dir, &home);
    join_if_relative(&mut settings.paths.database_path, &home);
    join_if_relative(&mut settings.paths.embeddings_path, &home);
    join_if_relative(&mut settings.ideas.output_dir, &home);
}

fn is_default_articles_dir(path: &Path) -> bool {
    path == Path::new("articles")
}

fn join_if_relative(slot: &mut PathBuf, home: &Path) {
    if slot.is_relative() {
        *slot = home.join(slot.as_path());
    }
}

/// True when `path` is the library home root or a named generated subfolder under it.
pub fn is_allowed_generated_location(
    path: &Path,
    library_home: &Path,
    articles_root: &Path,
) -> bool {
    let path = lexical_absolute(path);
    let home = lexical_absolute(library_home);
    let articles = lexical_absolute(articles_root);
    if path == articles {
        return false;
    }
    if path == home {
        return false;
    }
    if !path.starts_with(&home) {
        return true;
    }
    if !path.starts_with(&articles) {
        return true;
    }
    let Ok(suffix) = path.strip_prefix(&articles) else {
        return false;
    };
    let first = suffix
        .components()
        .find(|c| !matches!(c, Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().into_owned());
    match first {
        Some(name) => GENERATED_DIR_NAMES.iter().any(|dir| *dir == name),
        None => false,
    }
}

pub fn lexical_absolute(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// List Article Markdown paths for the configured library.
pub fn scan_article_paths(paths: &PathsSettings) -> Result<Vec<PathBuf>, String> {
    if paths.root_article_scan {
        crate::pipeline::scan_root_articles(&paths.articles_dir)
    } else {
        crate::pipeline::scan_articles(&paths.articles_dir, &paths.exclude_dirs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn root_scan_ignores_generated_subfolders() {
        let root = std::env::temp_dir().join(format!("lib-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data")).unwrap();
        fs::create_dir_all(root.join("vault")).unwrap();
        fs::write(root.join("one-aaaaaaaaaaaa.md"), "# One").unwrap();
        fs::write(root.join("vault/note.md"), "# Note").unwrap();
        fs::write(
            root.join("data").join("nested-bbbbbbbbbbbb.md"),
            "# Nested",
        )
        .unwrap();
        let files = crate::pipeline::scan_root_articles(&root).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("one-aaaaaaaaaaaa.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn generated_subfolders_under_library_home_are_allowed() {
        let home = PathBuf::from("/tmp/library-home");
        let ideas = home.join("local-medium-out");
        assert!(is_allowed_generated_location(&ideas, &home, &home));
        assert!(!is_allowed_generated_location(&home, &home, &home));
    }

    #[test]
    fn finalize_expands_relative_paths_under_library_home() {
        let mut settings = Settings::default();
        settings.paths.library_home = Some(PathBuf::from("/canonical/lib"));
        settings.paths.database_path = PathBuf::from("data/knowledge.db");
        settings.ideas.output_dir = PathBuf::from("local-medium-out");
        finalize_library_home(&mut settings);
        assert!(settings.paths.root_article_scan);
        assert_eq!(
            settings.paths.articles_dir,
            PathBuf::from("/canonical/lib")
        );
        assert_eq!(
            settings.paths.database_path,
            PathBuf::from("/canonical/lib/data/knowledge.db")
        );
        assert_eq!(
            settings.ideas.output_dir,
            PathBuf::from("/canonical/lib/local-medium-out")
        );
    }
}