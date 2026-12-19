//! Admit new Articles from `noreply@medium.com` mail into the Article library.

mod article;
mod browser;
mod links;
mod mail;
mod state;

use std::collections::HashSet;
use std::io::{self, IsTerminal};
use std::path::Path;

use chrono::{DateTime, Local, TimeZone, Utc};

use article::{article_filename, render_article, Arrival};
use browser::{Browser, PageOutcome, PlaywrightBrowser};
use links::{post_id_from_url, should_open};
use mail::fetch_medium_mail;
use state::{Lock, Paths, RunLog};

pub fn run() -> Result<u8, String> {
    let paths = Paths::from_env();
    let interactive = io::stdin().is_terminal();
    let mut browser = PlaywrightBrowser::new(paths.profile.clone(), interactive);
    run_with(&paths, &mut browser, interactive)
}

pub(crate) fn run_with(
    paths: &Paths,
    browser: &mut dyn Browser,
    interactive: bool,
) -> Result<u8, String> {
    std::fs::create_dir_all(&paths.state).map_err(|err| err.to_string())?;
    std::fs::create_dir_all(&paths.logs).map_err(|err| err.to_string())?;
    let started = Local::now();
    let mut log = RunLog::create(&paths.logs, started, interactive)?;
    let _lock = match Lock::acquire(&paths.lock) {
        Ok(lock) => lock,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };

    let since = match state::read_since(&paths.last_success) {
        Ok(since) => since,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };

    let secret = match state::read_secret(&paths.secret) {
        Ok(secret) => secret,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };

    let mail = match fetch_medium_mail(&secret, since, paths.mail_fixture.as_deref()) {
        Ok(mail) => mail,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };

    if mail.is_empty() {
        log.line("No new Medium mail.")?;
        state::write_last_success(&paths.last_success, started)?;
        return Ok(0);
    }

    let mut known = library_ids(&paths.library)?;
    let mut failed = false;
    let mut opened_browser = false;

    for item in &mail {
        for url in &item.links {
            if !should_open(url) {
                continue;
            }
            if let Some(id) = post_id_from_url(url) {
                if known.contains(&id) {
                    log.line(&format!("Already admitted: {id}"))?;
                    continue;
                }
            }
            if !opened_browser {
                if let Err(message) = browser.ensure_ready() {
                    log.line(&message)?;
                    return Ok(1);
                }
                if let Err(message) = browser.ensure_signed_in() {
                    log.line(&message)?;
                    return Ok(1);
                }
                opened_browser = true;
            }
            match browser.open_article(url) {
                Ok(PageOutcome::NotArticle) => {
                    log.line(&format!("Not a Medium Article: {url}"))?;
                }
                Ok(PageOutcome::Preview) => {
                    log.line(&format!("Preview skipped: {url}"))?;
                }
                Ok(PageOutcome::Untitled) => {
                    log.line(&format!("Untitled, not admitted: {url}"))?;
                }
                Ok(PageOutcome::Article(page)) => {
                    if known.contains(&page.post_id) {
                        log.line(&format!("Already admitted: {}", page.post_id))?;
                        continue;
                    }
                    let name = article_filename(&page.title, &page.post_id);
                    let body = render_article(
                        &page,
                        &Arrival {
                            subject: item.subject.clone(),
                            date: item.date_label.clone(),
                        },
                    );
                    let path = paths.library.join(&name);
                    if path.exists() {
                        log.line(&format!("Already admitted: {}", page.post_id))?;
                        known.insert(page.post_id);
                        continue;
                    }
                    std::fs::write(&path, body).map_err(|err| err.to_string())?;
                    known.insert(page.post_id.clone());
                    log.line(&format!("Admitted: {} ({name})", page.title))?;
                }
                Err(message) => {
                    failed = true;
                    log.line(&format!("Failed: {url}"))?;
                    log.line(&message)?;
                }
            }
        }
    }

    if failed {
        Ok(1)
    } else {
        state::write_last_success(&paths.last_success, started)?;
        Ok(0)
    }
}

fn library_ids(library: &Path) -> Result<HashSet<String>, String> {
    let mut ids = HashSet::new();
    let entries = std::fs::read_dir(library).map_err(|err| {
        format!(
            "Article library is not readable at '{}': {err}",
            library.display()
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|err| err.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(id) = links::post_id_from_filename(&name) {
            ids.insert(id);
        }
    }
    Ok(ids)
}

pub(crate) fn first_day() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdowner::browser::{ArticlePage, PageOutcome};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct FakeBrowser {
        pages: Vec<(String, PageOutcome)>,
    }

    impl Browser for FakeBrowser {
        fn ensure_ready(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn ensure_signed_in(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn open_article(&mut self, url: &str) -> Result<PageOutcome, String> {
            self.pages
                .iter()
                .find(|(seen, _)| seen == url)
                .map(|(_, outcome)| outcome.clone())
                .ok_or_else(|| format!("no fake page for {url}"))
        }
    }

    fn temp_paths() -> Paths {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("markdowner-test-{stamp}"));
        let library = root.join("library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(root.join("logs")).unwrap();
        Paths {
            state: root.clone(),
            secret: root.join("gmail.env"),
            last_success: root.join("last-success"),
            lock: root.join("markdowner.lock"),
            logs: root.join("logs"),
            library,
            profile: root.join("profile"),
            mail_fixture: None,
        }
    }

    #[test]
    fn missing_secret_writes_no_article() {
        let paths = temp_paths();
        let mut browser = FakeBrowser { pages: vec![] };
        let code = run_with(&paths, &mut browser, false).unwrap();
        assert_eq!(code, 1);
        assert!(std::fs::read_dir(&paths.library).unwrap().next().is_none());
        assert!(!paths.last_success.exists());
    }

    #[test]
    fn known_id_is_left_unchanged() {
        let mut paths = temp_paths();
        std::fs::write(
            &paths.secret,
            "GMAIL_ADDRESS=a@example.com\nGMAIL_APP_PASSWORD=secret\n",
        )
        .unwrap();
        let existing = paths.library.join("kept-ebd1861a3bff.md");
        std::fs::write(&existing, "stored\n").unwrap();
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/kept.eml"),
        );
        let mut browser = FakeBrowser { pages: vec![] };
        let code = run_with(&paths, &mut browser, false).unwrap();
        assert_eq!(code, 0);
        assert_eq!(std::fs::read_to_string(existing).unwrap(), "stored\n");
    }

    #[test]
    fn new_article_is_written_once() {
        let mut paths = temp_paths();
        std::fs::write(
            &paths.secret,
            "GMAIL_ADDRESS=a@example.com\nGMAIL_APP_PASSWORD=secret\n",
        )
        .unwrap();
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/one.eml"),
        );
        let mut browser = FakeBrowser {
            pages: vec![(
                "https://medium.com/@writer/hello-world-aaaaaaaaaaaa".into(),
                PageOutcome::Article(ArticlePage {
                    title: "Hello World".into(),
                    author: Some("Writer".into()),
                    published: Some("Dec 13, 2026".into()),
                    canonical_url: "https://medium.com/@writer/hello-world-aaaaaaaaaaaa".into(),
                    reading_time: Some("3 min read".into()),
                    post_id: "aaaaaaaaaaaa".into(),
                    body: "Body text.".into(),
                }),
            )],
        };
        let code = run_with(&paths, &mut browser, false).unwrap();
        assert_eq!(code, 0);
        let written = paths.library.join("hello-world-aaaaaaaaaaaa.md");
        let text = std::fs::read_to_string(written).unwrap();
        assert!(text.contains("# Hello World"));
        assert!(text.contains("**Medium-Post-ID:** aaaaaaaaaaaa"));
        assert!(text.contains("**Quelle (E-Mail):**"));
        assert!(paths.last_success.exists());
    }

    #[test]
    fn digest_assets_and_policy_pages_are_not_opened() {
        let mut paths = temp_paths();
        std::fs::write(
            &paths.secret,
            "GMAIL_ADDRESS=a@example.com\nGMAIL_APP_PASSWORD=secret\n",
        )
        .unwrap();
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/digest.eml"),
        );
        let mut browser = FakeBrowser {
            pages: vec![(
                "https://medium.com/@writer/hello-world-aaaaaaaaaaaa".into(),
                PageOutcome::Article(ArticlePage {
                    title: "Hello World".into(),
                    author: Some("Writer".into()),
                    published: Some("Dec 13, 2026".into()),
                    canonical_url: "https://medium.com/@writer/hello-world-aaaaaaaaaaaa".into(),
                    reading_time: Some("3 min read".into()),
                    post_id: "aaaaaaaaaaaa".into(),
                    body: "Body text.".into(),
                }),
            )],
        };
        let code = run_with(&paths, &mut browser, false).unwrap();
        assert_eq!(code, 0);
        assert!(paths.library.join("hello-world-aaaaaaaaaaaa.md").exists());
        assert!(!paths
            .library
            .join("medium-privacy-policy-f03bf92035c9.md")
            .exists());
    }
}
