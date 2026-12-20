//! Admit new Articles from `noreply@medium.com` mail into the Article library.

mod article;
mod browser;
mod links;
mod mail;
pub(crate) mod state;
pub mod upload;

use std::collections::HashSet;
use std::io::{self, IsTerminal};
use std::path::Path;

use chrono::{DateTime, Local, TimeZone, Utc};

use article::{article_filename, render_article, Arrival};
use browser::{Browser, PageOutcome, PlaywrightBrowser};
use links::{post_id_from_url, should_open};
use mail::{ArrivalMail, LiveMailReader, MailAccount, MailReader};
use state::{Lock, Paths, RunLog};

/// Medium post id from an Article Markdown filename.
pub fn medium_post_id_from_filename(name: &str) -> Option<String> {
    links::post_id_from_filename(name)
}

pub fn run() -> Result<u8, String> {
    let paths = Paths::from_env();
    let interactive = io::stdin().is_terminal();
    let mut browser = PlaywrightBrowser::new(paths.profile.clone(), interactive);
    let mut mail = LiveMailReader {
        fixture_one: paths.mail_fixture.clone(),
        fixture_two: paths.mail_fixture_two.clone(),
    };
    run_with(&paths, &mut browser, &mut mail, interactive)
}

pub(crate) fn run_with(
    paths: &Paths,
    browser: &mut dyn Browser,
    mail: &mut dyn MailReader,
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

    let since_one = match state::read_since(&paths.last_success) {
        Ok(since) => since,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };
    let since_two = match state::read_since_two(&paths.last_success_two) {
        Ok(since) => since,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };

    let secret_one = match state::read_secret(&paths.secret) {
        Ok(secret) => secret,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };
    let secret_two = match state::read_secret(&paths.secret_two) {
        Ok(secret) => secret,
        Err(message) => {
            log.line(&message)?;
            return Ok(1);
        }
    };

    let (mail_one, failed_one_imap) =
        read_account(mail, MailAccount::One, &secret_one, Some(since_one), &mut log)?;
    let (mail_two, failed_two_imap) =
        read_account(mail, MailAccount::Two, &secret_two, since_two, &mut log)?;

    if failed_one_imap && failed_two_imap {
        return Ok(1);
    }

    let mut arrivals = Vec::new();
    arrivals.extend(mail_one);
    arrivals.extend(mail_two);
    arrivals.sort_by_key(|item| item.received);

    if arrivals.is_empty() && !failed_one_imap && !failed_two_imap {
        log.line("No new Medium mail.")?;
        if !failed_one_imap {
            state::write_last_success(&paths.last_success, started)?;
        }
        if !failed_two_imap {
            state::write_last_success(&paths.last_success_two, started)?;
        }
        state::write_last_admitted(&paths.state, &[])?;
        return Ok(0);
    }

    let mut known = library_ids(&paths.library)?;
    let mut admitted = Vec::new();
    let mut failed_one_open = false;
    let mut failed_two_open = false;
    let mut opened_browser = false;

    for item in &arrivals {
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
                Ok(PageOutcome::SignedOut) => {
                    log.line("Medium sign-in failed. Nothing new was written.")?;
                    return Ok(1);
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
                    admitted.push(name.clone());
                    log.line(&format!("Admitted: {} ({name})", page.title))?;
                }
                Err(message) => {
                    match item.account {
                        MailAccount::One => failed_one_open = true,
                        MailAccount::Two => failed_two_open = true,
                    }
                    log.line(&format!("Failed: {url}"))?;
                    log.line(&message)?;
                }
            }
        }
    }

    if !failed_one_imap && !failed_one_open {
        state::write_last_success(&paths.last_success, started)?;
    }
    if !failed_two_imap && !failed_two_open {
        state::write_last_success(&paths.last_success_two, started)?;
    }
    state::write_last_admitted(&paths.state, &admitted)?;

    if failed_one_imap || failed_two_imap || failed_one_open || failed_two_open {
        Ok(1)
    } else {
        Ok(0)
    }
}

fn read_account(
    mail: &mut dyn MailReader,
    account: MailAccount,
    secret: &state::Secret,
    since: Option<DateTime<Utc>>,
    log: &mut RunLog,
) -> Result<(Vec<ArrivalMail>, bool), String> {
    match mail.fetch(account, secret, since) {
        Ok(items) => Ok((items, false)),
        Err(message) => {
            log.line(&format!("{}: {message}", account.label()))?;
            Ok((Vec::new(), true))
        }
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
    use crate::markdowner::mail::MailAccount;
    use crate::markdowner::state::Secret;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct FakeBrowser {
        pages: Vec<(String, PageOutcome)>,
        opened: Vec<String>,
        signed_in: usize,
    }

    impl FakeBrowser {
        fn new(pages: Vec<(String, PageOutcome)>) -> Self {
            Self {
                pages,
                opened: Vec::new(),
                signed_in: 0,
            }
        }
    }

    impl Browser for FakeBrowser {
        fn ensure_ready(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn ensure_signed_in(&mut self) -> Result<(), String> {
            self.signed_in += 1;
            Ok(())
        }
        fn open_article(&mut self, url: &str) -> Result<PageOutcome, String> {
            self.opened.push(url.to_string());
            self.pages
                .iter()
                .find(|(seen, _)| seen == url)
                .map(|(_, outcome)| outcome.clone())
                .ok_or_else(|| format!("no fake page for {url}"))
        }
    }

    struct FakeMail {
        one: Result<Vec<ArrivalMail>, String>,
        two: Result<Vec<ArrivalMail>, String>,
        seen_since: HashMap<u8, Option<DateTime<Utc>>>,
    }

    impl FakeMail {
        fn empty() -> Self {
            Self {
                one: Ok(Vec::new()),
                two: Ok(Vec::new()),
                seen_since: HashMap::new(),
            }
        }

        fn observed_since(&self, account: MailAccount) -> Option<Option<DateTime<Utc>>> {
            let key = match account {
                MailAccount::One => 1,
                MailAccount::Two => 2,
            };
            self.seen_since.get(&key).copied()
        }
    }

    impl MailReader for FakeMail {
        fn fetch(
            &mut self,
            account: MailAccount,
            _secret: &Secret,
            since: Option<DateTime<Utc>>,
        ) -> Result<Vec<ArrivalMail>, String> {
            let key = match account {
                MailAccount::One => 1,
                MailAccount::Two => 2,
            };
            self.seen_since.insert(key, since);
            match account {
                MailAccount::One => self.one.clone(),
                MailAccount::Two => self.two.clone(),
            }
        }
    }

    fn arrival(
        account: MailAccount,
        subject: &str,
        received: DateTime<Utc>,
        url: &str,
    ) -> ArrivalMail {
        ArrivalMail {
            account,
            subject: subject.into(),
            date_label: Some("Fri, 18 Dec 2026 06:20:00 +0000 (UTC)".into()),
            links: vec![url.into()],
            received,
        }
    }

    fn page(title: &str, post_id: &str, url: &str) -> (String, PageOutcome) {
        (
            url.into(),
            PageOutcome::Article(ArticlePage {
                title: title.into(),
                author: Some("Writer".into()),
                published: Some("Dec 13, 2026".into()),
                canonical_url: url.into(),
                reading_time: Some("3 min read".into()),
                post_id: post_id.into(),
                body: "Body text.".into(),
            }),
        )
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
            secret_two: root.join("gmail-2.env"),
            last_success: root.join("last-success"),
            last_success_two: root.join("last-success-2"),
            lock: root.join("markdowner.lock"),
            logs: root.join("logs"),
            library,
            profile: root.join("profile"),
            mail_fixture: None,
            mail_fixture_two: None,
        }
    }

    fn write_secrets(paths: &Paths) {
        std::fs::write(
            &paths.secret,
            "GMAIL_ADDRESS=a@example.com\nGMAIL_APP_PASSWORD=secret\n",
        )
        .unwrap();
        std::fs::write(
            &paths.secret_two,
            "GMAIL_ADDRESS=b@example.com\nGMAIL_APP_PASSWORD=secret\n",
        )
        .unwrap();
    }

    fn fixture_arrivals(path: &Path, account: MailAccount) -> Vec<ArrivalMail> {
        let raw = std::fs::read(path).unwrap();
        let parsed = crate::markdowner::mail::parse_arrival(&raw, Utc::now(), account).unwrap();
        if parsed.links.is_empty() {
            Vec::new()
        } else {
            vec![parsed]
        }
    }

    fn fixture_mail(paths: &Paths) -> FakeMail {
        let one = paths
            .mail_fixture
            .as_deref()
            .map(|path| fixture_arrivals(path, MailAccount::One))
            .unwrap_or_default();
        let two = paths
            .mail_fixture_two
            .as_deref()
            .map(|path| fixture_arrivals(path, MailAccount::Two))
            .unwrap_or_default();
        FakeMail {
            one: Ok(one),
            two: Ok(two),
            seen_since: HashMap::new(),
        }
    }

    fn latest_log(paths: &Paths) -> String {
        let log = std::fs::read_dir(&paths.logs)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::read_to_string(log).unwrap()
    }

    #[test]
    fn missing_secret_writes_no_article() {
        let paths = temp_paths();
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = fixture_mail(&paths);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        assert!(std::fs::read_dir(&paths.library).unwrap().next().is_none());
        assert!(!paths.last_success.exists());
        assert!(!paths.last_success_two.exists());
    }

    #[test]
    fn missing_second_secret_writes_no_article() {
        let paths = temp_paths();
        std::fs::write(
            &paths.secret,
            "GMAIL_ADDRESS=a@example.com\nGMAIL_APP_PASSWORD=secret\n",
        )
        .unwrap();
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = fixture_mail(&paths);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        assert!(std::fs::read_dir(&paths.library).unwrap().next().is_none());
        assert!(!paths.last_success.exists());
    }

    #[test]
    fn known_id_is_left_unchanged() {
        let mut paths = temp_paths();
        write_secrets(&paths);
        let existing = paths.library.join("kept-ebd1861a3bff.md");
        std::fs::write(&existing, "stored\n").unwrap();
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/kept.eml"),
        );
        paths.mail_fixture_two = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/kept.eml"),
        );
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = fixture_mail(&paths);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        assert_eq!(std::fs::read_to_string(existing).unwrap(), "stored\n");
    }

    #[test]
    fn new_article_is_written_once() {
        let mut paths = temp_paths();
        write_secrets(&paths);
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/one.eml"),
        );
        paths.mail_fixture_two = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/empty.eml"),
        );
        let mut browser = FakeBrowser::new(vec![page(
            "Hello World",
            "aaaaaaaaaaaa",
            "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
        )]);
        let mut mail = fixture_mail(&paths);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        let written = paths.library.join("hello-world-aaaaaaaaaaaa.md");
        let text = std::fs::read_to_string(written).unwrap();
        assert!(text.contains("# Hello World"));
        assert!(text.contains("**Medium-Post-ID:** aaaaaaaaaaaa"));
        assert!(text.contains("**Quelle (E-Mail):**"));
        assert!(paths.last_success.exists());
        assert!(paths.last_success_two.exists());
    }

    #[test]
    fn arrival_email_assets_and_policy_pages_are_not_opened() {
        let mut paths = temp_paths();
        write_secrets(&paths);
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/arrival.eml"),
        );
        paths.mail_fixture_two = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/empty.eml"),
        );
        let mut browser = FakeBrowser::new(vec![page(
            "Hello World",
            "aaaaaaaaaaaa",
            "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
        )]);
        let mut mail = fixture_mail(&paths);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        assert!(paths.library.join("hello-world-aaaaaaaaaaaa.md").exists());
        assert!(!paths
            .library
            .join("medium-privacy-policy-f03bf92035c9.md")
            .exists());
    }

    #[test]
    fn first_full_read_of_mail_account_two_uses_no_start_day() {
        let paths = temp_paths();
        write_secrets(&paths);
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = FakeMail::empty();
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        assert_eq!(mail.observed_since(MailAccount::Two), Some(None));
        assert!(mail.observed_since(MailAccount::One).unwrap().is_some());
    }

    #[test]
    fn later_mail_account_two_run_uses_its_watermark() {
        let paths = temp_paths();
        write_secrets(&paths);
        std::fs::write(&paths.last_success_two, "2026-12-01T00:00:00+00:00").unwrap();
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = FakeMail::empty();
        run_with(&paths, &mut browser, &mut mail, false).unwrap();
        let since = mail.observed_since(MailAccount::Two).unwrap().unwrap();
        assert_eq!(since.to_rfc3339(), "2026-12-01T00:00:00+00:00");
    }

    #[test]
    fn the_same_post_id_is_admitted_once_from_the_earlier_email() {
        let paths = temp_paths();
        write_secrets(&paths);
        let earlier = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let later = Utc.with_ymd_and_hms(2026, 12, 11, 8, 0, 0).unwrap();
        let url = "https://medium.com/@writer/hello-world-aaaaaaaaaaaa";
        let mut mail = FakeMail {
            one: Ok(vec![arrival(MailAccount::One, "Later arrival email", later, url)]),
            two: Ok(vec![arrival(MailAccount::Two, "Earlier arrival email", earlier, url)]),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![page("Hello World", "aaaaaaaaaaaa", url)]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        let text = std::fs::read_to_string(paths.library.join("hello-world-aaaaaaaaaaaa.md")).unwrap();
        assert!(text.contains("Earlier arrival email"), "{text}");
        assert!(!text.contains("Later arrival email"), "{text}");
        assert_eq!(browser.opened.len(), 1);
        assert_eq!(browser.signed_in, 1);
    }

    #[test]
    fn same_subject_and_time_in_two_mail_accounts_are_both_kept() {
        let paths = temp_paths();
        write_secrets(&paths);
        let stamp = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let mut mail = FakeMail {
            one: Ok(vec![arrival(
                MailAccount::One,
                "Arrival email title",
                stamp,
                "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
            )]),
            two: Ok(vec![arrival(
                MailAccount::Two,
                "Arrival email title",
                stamp,
                "https://medium.com/@writer/other-bbbbbbbbbbbb",
            )]),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![
            page(
                "Hello World",
                "aaaaaaaaaaaa",
                "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
            ),
            page(
                "Other",
                "bbbbbbbbbbbb",
                "https://medium.com/@writer/other-bbbbbbbbbbbb",
            ),
        ]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        assert!(paths.library.join("hello-world-aaaaaaaaaaaa.md").exists());
        assert!(paths.library.join("other-bbbbbbbbbbbb.md").exists());
    }

    #[test]
    fn imap_failure_on_one_mail_account_still_admits_from_the_other() {
        let paths = temp_paths();
        write_secrets(&paths);
        let stamp = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let mut mail = FakeMail {
            one: Err("Gmail IMAP sign-in failed".into()),
            two: Ok(vec![arrival(
                MailAccount::Two,
                "Second arrival email",
                stamp,
                "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
            )]),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![page(
            "Hello World",
            "aaaaaaaaaaaa",
            "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
        )]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        assert!(paths.library.join("hello-world-aaaaaaaaaaaa.md").exists());
        assert!(!paths.last_success.exists());
        assert!(paths.last_success_two.exists());
    }

    #[test]
    fn a_signed_out_page_writes_no_article() {
        let mut paths = temp_paths();
        write_secrets(&paths);
        paths.mail_fixture = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/one.eml"),
        );
        paths.mail_fixture_two = Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/markdowner/empty.eml"),
        );
        let url = "https://medium.com/@writer/hello-world-aaaaaaaaaaaa";
        let mut browser = FakeBrowser::new(vec![(url.into(), PageOutcome::SignedOut)]);
        let mut mail = fixture_mail(&paths);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        assert!(std::fs::read_dir(&paths.library).unwrap().next().is_none());
        assert!(!paths.last_success.exists());
        assert!(!paths.last_success_two.exists());
        let log = std::fs::read_dir(&paths.logs)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let text = std::fs::read_to_string(log).unwrap();
        assert!(
            text.contains("Medium sign-in failed. Nothing new was written."),
            "{text}"
        );
    }

    #[test]
    fn a_failed_open_leaves_that_mail_account_watermark_unwritten() {
        let paths = temp_paths();
        write_secrets(&paths);
        let stamp = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let mut mail = FakeMail {
            one: Ok(Vec::new()),
            two: Ok(vec![arrival(
                MailAccount::Two,
                "Second arrival email",
                stamp,
                "https://medium.com/@writer/hello-world-aaaaaaaaaaaa",
            )]),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        assert!(paths.last_success.exists());
        assert!(!paths.last_success_two.exists());
    }

    #[test]
    fn mail_account_two_skip_rules_write_no_article() {
        let paths = temp_paths();
        write_secrets(&paths);
        let stamp = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let preview = "https://medium.com/@writer/preview-aaaaaaaaaaaa";
        let untitled = "https://medium.com/@writer/untitled-bbbbbbbbbbbb";
        let other = "https://medium.com/@writer/not-article-cccccccccccc";
        let mut mail = FakeMail {
            one: Ok(Vec::new()),
            two: Ok(vec![
                arrival(MailAccount::Two, "Preview arrival", stamp, preview),
                arrival(MailAccount::Two, "Untitled arrival", stamp, untitled),
                arrival(MailAccount::Two, "Other arrival", stamp, other),
            ]),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![
            (preview.into(), PageOutcome::Preview),
            (untitled.into(), PageOutcome::Untitled),
            (other.into(), PageOutcome::NotArticle),
        ]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        assert!(std::fs::read_dir(&paths.library).unwrap().next().is_none());
        let text = latest_log(&paths);
        assert!(text.contains(&format!("Preview skipped: {preview}")), "{text}");
        assert!(
            text.contains(&format!("Untitled, not admitted: {untitled}")),
            "{text}"
        );
        assert!(
            text.contains(&format!("Not a Medium Article: {other}")),
            "{text}"
        );
        assert!(paths.last_success_two.exists());
    }

    #[test]
    fn no_new_medium_mail_is_logged_only_when_both_mail_accounts_are_empty() {
        let paths = temp_paths();
        write_secrets(&paths);
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = FakeMail::empty();
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 0);
        let text = latest_log(&paths);
        assert!(text.contains("No new Medium mail."), "{text}");
    }

    #[test]
    fn mailbox_failure_names_the_mail_account() {
        let paths = temp_paths();
        write_secrets(&paths);
        let mut mail = FakeMail {
            one: Err("Gmail IMAP sign-in failed".into()),
            two: Ok(Vec::new()),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        let text = latest_log(&paths);
        assert!(
            text.contains("mail account one: Gmail IMAP sign-in failed"),
            "{text}"
        );
        assert!(!paths.last_success.exists());
        assert!(paths.last_success_two.exists());
    }

    #[test]
    fn an_unreadable_watermark_stops_the_run() {
        let paths = temp_paths();
        write_secrets(&paths);
        std::fs::write(&paths.last_success, "not-a-watermark").unwrap();
        let mut browser = FakeBrowser::new(vec![]);
        let mut mail = FakeMail::empty();
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        let text = latest_log(&paths);
        assert!(
            text.contains("last-success is unreadable. Nothing new was written."),
            "{text}"
        );
        assert_eq!(
            std::fs::read_to_string(&paths.last_success).unwrap(),
            "not-a-watermark"
        );
    }

    #[test]
    fn a_failed_open_keeps_the_first_mail_account_watermark() {
        let paths = temp_paths();
        write_secrets(&paths);
        std::fs::write(&paths.last_success, "2026-12-01T00:00:00+00:00").unwrap();
        let stamp = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let url = "https://medium.com/@writer/hello-world-aaaaaaaaaaaa";
        let mut mail = FakeMail {
            one: Ok(vec![arrival(
                MailAccount::One,
                "First arrival email",
                stamp,
                url,
            )]),
            two: Ok(Vec::new()),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![]);
        let code = run_with(&paths, &mut browser, &mut mail, false).unwrap();
        assert_eq!(code, 1);
        assert_eq!(
            std::fs::read_to_string(&paths.last_success).unwrap(),
            "2026-12-01T00:00:00+00:00"
        );
    }

    #[test]
    fn the_next_run_after_mail_account_two_failure_reads_that_inbox_in_full() {
        let paths = temp_paths();
        write_secrets(&paths);
        let stamp = Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap();
        let url = "https://medium.com/@writer/hello-world-aaaaaaaaaaaa";
        let mut first_mail = FakeMail {
            one: Ok(Vec::new()),
            two: Ok(vec![arrival(
                MailAccount::Two,
                "Second arrival email",
                stamp,
                url,
            )]),
            seen_since: HashMap::new(),
        };
        let mut failing_browser = FakeBrowser::new(vec![]);
        let first = run_with(&paths, &mut failing_browser, &mut first_mail, false).unwrap();
        assert_eq!(first, 1);
        assert!(!paths.last_success_two.exists());

        let mut second_mail = FakeMail {
            one: Ok(Vec::new()),
            two: Ok(vec![arrival(
                MailAccount::Two,
                "Second arrival email",
                stamp,
                url,
            )]),
            seen_since: HashMap::new(),
        };
        let mut browser = FakeBrowser::new(vec![page("Hello World", "aaaaaaaaaaaa", url)]);
        let second = run_with(&paths, &mut browser, &mut second_mail, false).unwrap();
        assert_eq!(second, 0);
        assert_eq!(second_mail.observed_since(MailAccount::Two), Some(None));
        assert!(paths.library.join("hello-world-aaaaaaaaaaaa.md").exists());
        assert_eq!(browser.opened.len(), 1);

        let mut third_mail = FakeMail {
            one: Ok(Vec::new()),
            two: Ok(vec![arrival(
                MailAccount::Two,
                "Second arrival email",
                stamp,
                url,
            )]),
            seen_since: HashMap::new(),
        };
        let mut idle_browser = FakeBrowser::new(vec![]);
        let third = run_with(&paths, &mut idle_browser, &mut third_mail, false).unwrap();
        assert_eq!(third, 0);
        assert!(idle_browser.opened.is_empty());
    }
}
