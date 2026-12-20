//! API keys for the live look's web indexes live in the Markdowner state
//! directory, like Gmail secrets. They are never read from committed settings
//! or the command line.

use std::path::{Path, PathBuf};

pub fn state_dir() -> PathBuf {
    std::env::var_os("MARKDOWNER_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/mnt/c/Users/andre/.medium-md"))
}

fn read_key(path: &Path, var: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, value)) = line.split_once('=') {
            if name.trim() == var {
                let value = value.trim().trim_matches('"').trim_matches('\'').trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

pub fn brave_api_key() -> Option<String> {
    read_key(&state_dir().join("brave.env"), "BRAVE_API_KEY")
}

pub fn exa_api_key() -> Option<String> {
    read_key(&state_dir().join("exa.env"), "EXA_API_KEY")
}

pub fn tavily_api_key() -> Option<String> {
    read_key(&state_dir().join("tavily.env"), "TAVILY_API_KEY")
}

pub fn firecrawl_api_key() -> Option<String> {
    read_key(&state_dir().join("firecrawl.env"), "FIRECRAWL_API_KEY")
}

/// The Standard z.ai API key for web-search and web-reader. It is not the
/// Coding Plan key `pi` uses for Agent completions.
pub fn zai_standard_api_key() -> Option<String> {
    read_key(&state_dir().join("zai-standard.env"), "ZAI_API_KEY")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_secret_file_reads_the_named_variable() {
        let dir = std::env::temp_dir().join(format!(
            "po-secrets-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("brave.env"), "BRAVE_API_KEY=test-brave\n").unwrap();
        assert_eq!(read_key(&dir.join("brave.env"), "BRAVE_API_KEY"), Some("test-brave".into()));
        assert_eq!(read_key(&dir.join("brave.env"), "MISSING"), None);
        fs::write(
            dir.join("zai-standard.env"),
            "ZAI_API_KEY_CODING_PLAN=plan\nZAI_API_KEY=standard\n",
        )
        .unwrap();
        assert_eq!(
            read_key(&dir.join("zai-standard.env"), "ZAI_API_KEY"),
            Some("standard".into())
        );
        let _ = fs::remove_dir_all(&dir);
    }
}