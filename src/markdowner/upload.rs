//! Upload newly admitted Article files to the backend with the upload token.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
pub struct UploadConfig {
    pub origin: String,
    pub token: String,
}

impl UploadConfig {
    pub fn from_markdowner_state(state_dir: &Path) -> Result<Self, String> {
        let origin_path = state_dir.join("upload-origin.txt");
        let token_path = state_dir.join("upload-token.txt");
        let origin = fs::read_to_string(&origin_path).map_err(|err| {
            format!(
                "upload origin missing at '{}': {err}",
                origin_path.display()
            )
        })?;
        let token = fs::read_to_string(&token_path).map_err(|err| {
            format!(
                "upload token missing at '{}': {err}",
                token_path.display()
            )
        })?;
        Ok(Self {
            origin: origin.trim().trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
        })
    }
}

#[derive(Serialize)]
struct UploadBody<'a> {
    path: &'a str,
    markdown: String,
}

#[derive(Deserialize)]
struct UploadResponse {
    path: String,
}

pub fn upload_article_files(
    config: &UploadConfig,
    library: &Path,
    relative_paths: &[String],
) -> Result<Vec<String>, String> {
    let mut uploaded = Vec::new();
    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .build(),
    );
    for rel in relative_paths {
        let full = library.join(rel);
        let markdown = fs::read_to_string(&full)
            .map_err(|err| format!("failed to read '{}': {err}", full.display()))?;
        let url = format!("{}/articles/upload", config.origin);
        let response = agent
            .post(&url)
            .header("Authorization", &format!("Bearer {}", config.token))
            .header("Content-Type", "application/json")
            .send_json(UploadBody {
                path: rel,
                markdown,
            })
            .map_err(|err| format!("upload request failed for '{rel}': {err}"))?;
        let status = response.status().as_u16();
        if status == 409 {
            continue;
        }
        if status == 401 {
            return Err("upload token rejected (401)".to_string());
        }
        if !response.status().is_success() {
            return Err(format!("upload of '{rel}' failed with status {status}"));
        }
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|err| format!("upload response for '{rel}': {err}"))?;
        let body: UploadResponse = serde_json::from_str(&text)
            .map_err(|err| format!("upload response for '{rel}': {err}"))?;
        uploaded.push(body.path);
    }
    Ok(uploaded)
}

/// Upload Article paths from the admitting-PC library using Markdowner state secrets.
/// An empty path list uploads the files named in `last-admitted.json`. An empty
/// admit skips upload.
pub fn upload_from_markdowner(relative_paths: &[String]) -> Result<Vec<String>, String> {
    let paths = super::state::Paths::from_env();
    let owned;
    let relative_paths = if relative_paths.is_empty() {
        owned = super::state::read_last_admitted(&paths.state)?;
        owned.as_slice()
    } else {
        relative_paths
    };
    if relative_paths.is_empty() {
        return Ok(Vec::new());
    }
    let config = UploadConfig::from_markdowner_state(&paths.state)?;
    let uploaded = upload_article_files(&config, &paths.library, relative_paths)?;
    super::state::write_last_admitted(&paths.state, &[])?;
    Ok(uploaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_admitted_round_trip() {
        let root = std::env::temp_dir().join(format!("md-admit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        crate::markdowner::state::write_last_admitted(
            &root,
            &["hello-aaaaaaaaaaaa.md".into()],
        )
        .unwrap();
        let names = crate::markdowner::state::read_last_admitted(&root).unwrap();
        assert_eq!(names, vec!["hello-aaaaaaaaaaaa.md"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn upload_config_reads_state_directory() {
        let root = std::env::temp_dir().join(format!("md-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("upload-origin.txt"), "https://example.test\n").unwrap();
        fs::write(root.join("upload-token.txt"), "secret\n").unwrap();
        let config = UploadConfig::from_markdowner_state(&root).unwrap();
        assert_eq!(config.origin, "https://example.test");
        assert_eq!(config.token, "secret");
        let _ = fs::remove_dir_all(&root);
    }
}