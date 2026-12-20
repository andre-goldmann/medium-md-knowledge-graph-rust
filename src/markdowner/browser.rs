use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub(crate) struct ArticlePage {
    pub title: String,
    pub author: Option<String>,
    pub published: Option<String>,
    pub canonical_url: String,
    pub reading_time: Option<String>,
    pub post_id: String,
    pub body: String,
}

#[derive(Clone)]
pub(crate) enum PageOutcome {
    Article(ArticlePage),
    Preview,
    Untitled,
    NotArticle,
    SignedOut,
}

pub(crate) trait Browser {
    fn ensure_ready(&mut self) -> Result<(), String>;
    fn ensure_signed_in(&mut self) -> Result<(), String>;
    fn open_article(&mut self, url: &str) -> Result<PageOutcome, String>;
}

pub(crate) struct PlaywrightBrowser {
    profile: PathBuf,
    interactive: bool,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
}

impl PlaywrightBrowser {
    pub fn new(profile: PathBuf, interactive: bool) -> Self {
        Self {
            profile,
            interactive,
            child: None,
            stdin: None,
            stdout: None,
        }
    }

    fn request(&mut self, payload: &impl Serialize) -> Result<HelperReply, String> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| "Playwright Chromium is not running.".to_string())?;
        let stdout = self
            .stdout
            .as_mut()
            .ok_or_else(|| "Playwright Chromium is not running.".to_string())?;
        serde_json::to_writer(&mut *stdin, payload).map_err(|err| err.to_string())?;
        stdin.write_all(b"\n").map_err(|err| err.to_string())?;
        stdin.flush().map_err(|err| err.to_string())?;
        let mut line = String::new();
        stdout
            .read_line(&mut line)
            .map_err(|err| err.to_string())?;
        if line.trim().is_empty() {
            return Err("Playwright Chromium closed before it answered.".into());
        }
        serde_json::from_str(&line).map_err(|err| err.to_string())
    }
}

impl Browser for PlaywrightBrowser {
    fn ensure_ready(&mut self) -> Result<(), String> {
        let executable = find_chromium().ok_or_else(|| {
            "Playwright Chromium is missing. Nothing new was written.".to_string()
        })?;
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("markdowner/browser.mjs");
        if !script.exists() {
            return Err("Playwright helper is missing. Nothing new was written.".into());
        }
        let helper_modules = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("markdowner/node_modules");
        if !helper_modules.exists() {
            return Err(
                "Playwright helper is not installed. Run npm install --prefix markdowner.".into(),
            );
        }
        std::fs::create_dir_all(&self.profile).map_err(|err| err.to_string())?;
        let mut child = Command::new("node")
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| format!("Playwright Chromium could not start: {err}"))?;
        let stdin = child.stdin.take().ok_or("Playwright helper has no stdin.")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("Playwright helper has no stdout.")?;
        self.stdin = Some(stdin);
        self.stdout = Some(BufReader::new(stdout));
        self.child = Some(child);
        let reply = self.request(&HelperRequest::Start {
            executable: executable.display().to_string(),
            profile: self.profile.display().to_string(),
            interactive: self.interactive,
        })?;
        if reply.ok {
            Ok(())
        } else {
            Err(reply
                .error
                .unwrap_or_else(|| "Playwright Chromium could not start.".into()))
        }
    }

    fn ensure_signed_in(&mut self) -> Result<(), String> {
        let reply = self.request(&HelperRequest::SignIn)?;
        if reply.ok {
            Ok(())
        } else {
            Err(reply.error.unwrap_or_else(|| {
                "Medium sign-in failed. Nothing new was written.".into()
            }))
        }
    }

    fn open_article(&mut self, url: &str) -> Result<PageOutcome, String> {
        let reply = self.request(&HelperRequest::Open {
            url: url.to_string(),
        })?;
        if !reply.ok {
            return Err(reply
                .error
                .unwrap_or_else(|| format!("Failed to open {url}")));
        }
        match reply.kind.as_deref() {
            Some("article") => Ok(PageOutcome::Article(ArticlePage {
                title: reply.title.unwrap_or_default(),
                author: reply.author,
                published: reply.published,
                canonical_url: reply.canonical_url.unwrap_or_else(|| url.to_string()),
                reading_time: reply.reading_time,
                post_id: reply.post_id.unwrap_or_default(),
                body: reply.body.unwrap_or_default(),
            })),
            Some("preview") => Ok(PageOutcome::Preview),
            Some("untitled") => Ok(PageOutcome::Untitled),
            Some("not_article") => Ok(PageOutcome::NotArticle),
            Some("signed_out") => Ok(PageOutcome::SignedOut),
            _ => Err(format!("Playwright helper returned no page kind for {url}")),
        }
    }
}

impl Drop for PlaywrightBrowser {
    fn drop(&mut self) {
        if self.stdin.is_some() {
            let _ = self.request(&HelperRequest::Stop);
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "cmd")]
enum HelperRequest {
    #[serde(rename = "start")]
    Start {
        executable: String,
        profile: String,
        interactive: bool,
    },
    #[serde(rename = "signin")]
    SignIn,
    #[serde(rename = "open")]
    Open { url: String },
    #[serde(rename = "stop")]
    Stop,
}

#[derive(Deserialize)]
struct HelperReply {
    ok: bool,
    error: Option<String>,
    kind: Option<String>,
    title: Option<String>,
    author: Option<String>,
    published: Option<String>,
    canonical_url: Option<String>,
    reading_time: Option<String>,
    post_id: Option<String>,
    body: Option<String>,
}

fn find_chromium() -> Option<PathBuf> {
    let root = dirs_playwright();
    let mut found = Vec::new();
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("chromium-") {
            continue;
        }
        for candidate in [
            entry.path().join("chrome-linux64/chrome"),
            entry.path().join("chrome-linux/chrome"),
        ] {
            if candidate.is_file() {
                found.push(candidate);
            }
        }
    }
    found.sort();
    found.pop()
}

fn dirs_playwright() -> PathBuf {
    std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_else(|| "/home/soulsaver".into());
            PathBuf::from(home).join(".cache/ms-playwright")
        })
}
