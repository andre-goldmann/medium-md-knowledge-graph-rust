use chrono::{DateTime, Utc};
use mailparse::{parse_mail, MailHeaderMap};

use super::links::extract_links;
use super::state::Secret;

/// Gmail rejects a multi-item FETCH list that is not parenthesized.
/// `BODY.PEEK[]` reads the message without marking it read.
const FETCH_QUERY: &str = "(BODY.PEEK[] INTERNALDATE)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailAccount {
    One,
    Two,
}

impl MailAccount {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::One => "mail account one",
            Self::Two => "mail account two",
        }
    }
}

#[derive(Clone)]
pub(crate) struct ArrivalMail {
    pub account: MailAccount,
    pub subject: String,
    pub date_label: Option<String>,
    pub links: Vec<String>,
    pub received: DateTime<Utc>,
}

pub(crate) trait MailReader {
    fn fetch(
        &mut self,
        account: MailAccount,
        secret: &Secret,
        since: Option<DateTime<Utc>>,
    ) -> Result<Vec<ArrivalMail>, String>;
}

pub(crate) struct LiveMailReader {
    pub fixture_one: Option<std::path::PathBuf>,
    pub fixture_two: Option<std::path::PathBuf>,
}

impl MailReader for LiveMailReader {
    fn fetch(
        &mut self,
        account: MailAccount,
        secret: &Secret,
        since: Option<DateTime<Utc>>,
    ) -> Result<Vec<ArrivalMail>, String> {
        let fixture = match account {
            MailAccount::One => self.fixture_one.as_deref(),
            MailAccount::Two => self.fixture_two.as_deref(),
        };
        fetch_medium_mail(secret, since, fixture, account)
    }
}

pub(crate) fn fetch_medium_mail(
    secret: &Secret,
    since: Option<DateTime<Utc>>,
    fixture: Option<&std::path::Path>,
    account: MailAccount,
) -> Result<Vec<ArrivalMail>, String> {
    if let Some(fixture) = fixture {
        let raw = std::fs::read(fixture).map_err(|err| err.to_string())?;
        return Ok(vec![parse_arrival(&raw, Utc::now(), account)?]);
    }

    let client = imap::ClientBuilder::new("imap.gmail.com", 993)
        .connect()
        .map_err(|err| format!("Gmail IMAP sign-in failed: {err}"))?;
    let mut session = client
        .login(&secret.address, &secret.app_password)
        .map_err(|(err, _)| format!("Gmail IMAP sign-in failed: {err}"))?;

    let mut mail = Vec::new();
    for mailbox in medium_mailboxes(&mut session)? {
        session
            .select(&mailbox)
            .map_err(|err| format!("Gmail folder '{mailbox}' could not be opened: {err}"))?;
        let query = match since {
            Some(since) => format!(
                "FROM \"noreply@medium.com\" SINCE {}",
                since.format("%d-%b-%Y")
            ),
            None => "FROM \"noreply@medium.com\"".to_string(),
        };
        let ids = session
            .search(query)
            .map_err(|err| format!("Gmail search failed: {err}"))?;
        if ids.is_empty() {
            continue;
        }
        let set = ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let fetches = session
            .fetch(set, FETCH_QUERY)
            .map_err(|err| format!("Gmail fetch failed: {err}"))?;
        for fetch in fetches.iter() {
            let Some(raw) = fetch.body() else {
                continue;
            };
            let received = fetch
                .internal_date()
                .map(|stamp| stamp.with_timezone(&Utc))
                .unwrap_or_else(Utc::now);
            if since.is_some_and(|since| received < since) {
                continue;
            }
            let parsed = parse_arrival(raw, received, account)?;
            if !parsed.links.is_empty() {
                mail.push(parsed);
            }
        }
    }
    let _ = session.logout();
    mail.sort_by_key(|item| item.received);
    mail.dedup_by(|left, right| left.subject == right.subject && left.received == right.received);
    Ok(mail)
}

fn medium_mailboxes<T: std::io::Read + std::io::Write>(
    session: &mut imap::Session<T>,
) -> Result<Vec<String>, String> {
    let names = session
        .list(Some(""), Some("*"))
        .map_err(|err| format!("Gmail folder list failed: {err}"))?;
    let mut all = None;
    let mut junk = None;
    for name in names.iter() {
        for attribute in name.attributes() {
            match attribute {
                imap_proto::NameAttribute::All => all = Some(name.name().to_string()),
                imap_proto::NameAttribute::Junk => junk = Some(name.name().to_string()),
                _ => {}
            }
        }
    }
    let Some(all) = all else {
        return Err("Gmail All Mail folder was not found. Nothing new was written.".into());
    };
    let mut mailboxes = vec![all];
    if let Some(junk) = junk {
        mailboxes.push(junk);
    }
    Ok(mailboxes)
}

pub(crate) fn parse_arrival(
    raw: &[u8],
    received: DateTime<Utc>,
    account: MailAccount,
) -> Result<ArrivalMail, String> {
    let parsed = parse_mail(raw).map_err(|err| err.to_string())?;
    let from = parsed
        .headers
        .get_first_value("From")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !from.contains("noreply@medium.com") {
        return Ok(ArrivalMail {
            account,
            subject: String::new(),
            date_label: None,
            links: Vec::new(),
            received,
        });
    }
    let subject = parsed
        .headers
        .get_first_value("Subject")
        .unwrap_or_default();
    let date_label = parsed
        .headers
        .get_first_value("Date")
        .and_then(|value| format_mail_date(&value));
    let body = collect_text(&parsed);
    Ok(ArrivalMail {
        account,
        subject,
        date_label,
        links: extract_links(&body),
        received,
    })
}

fn collect_text(parsed: &mailparse::ParsedMail) -> String {
    let mut out = String::new();
    if parsed.subparts.is_empty() {
        if let Ok(text) = parsed.get_body() {
            out.push_str(&text);
        }
    } else {
        for part in &parsed.subparts {
            out.push_str(&collect_text(part));
            out.push('\n');
        }
    }
    out
}

fn format_mail_date(value: &str) -> Option<String> {
    let stamp = DateTime::parse_from_rfc2822(value).ok()?;
    let formatted = stamp.format("%a, %-d %b %Y %H:%M:%S %z").to_string();
    if stamp.offset().local_minus_utc() == 0 {
        Some(format!("{formatted} (UTC)"))
    } else {
        Some(formatted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_query_is_parenthesized_and_does_not_mark_read() {
        assert_eq!(FETCH_QUERY, "(BODY.PEEK[] INTERNALDATE)");
    }

    #[test]
    fn reads_subject_and_links_from_medium_mail() {
        let raw = b"From: Medium Daily Digest <noreply@medium.com>\r\n\
Subject: Digest title\r\n\
Date: Fri, 18 Dec 2026 06:20:00 +0000\r\n\
Content-Type: text/html\r\n\
\r\n\
<a href=\"https://medium.com/@writer/hello-world-aaaaaaaaaaaa\">Hello</a>\r\n";
        let mail = parse_arrival(raw, Utc::now(), MailAccount::One).unwrap();
        assert_eq!(mail.subject, "Digest title");
        assert_eq!(
            mail.date_label.as_deref(),
            Some("Fri, 18 Dec 2026 06:20:00 +0000 (UTC)")
        );
        assert_eq!(
            mail.links,
            vec!["https://medium.com/@writer/hello-world-aaaaaaaaaaaa"]
        );
    }
}
