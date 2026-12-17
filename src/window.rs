//! The publication-date window of an ideas run.
//!
//! An Article is inside when its publication day falls on or after `--after`
//! (day.month.year; the named day is included). A relative day is counted
//! back from the calendar day written in the stored arrival email, never from
//! the clock of the run. An Article with no publication date stays out.

use std::collections::BTreeSet;

use regex::Regex;

use crate::dates::{self, Day};

/// The day an omitted `--after` means: 1 January 2026.
pub fn default_after() -> Day {
    Day {
        year: 2026,
        month: 1,
        day: 1,
    }
}

pub const UNKNOWN_DATE_REASON: &str = "publication date unknown";

pub fn before_day_reason(cutoff: Day) -> String {
    format!("published before {}", dates::format_flag(cutoff))
}

pub fn parse_after_flag(value: &str) -> Result<Day, String> {
    let text = value.trim();
    let shape = Regex::new(r"^\d{1,2}\.\d{1,2}\.\d{4}$").expect("flag shape");
    if !shape.is_match(text) {
        return Err(format!(
            "Invalid --after value '{value}': expected a day written day.month.year, for example 01.02.2026. No Ideas were written."
        ));
    }
    let mut parts = text.split('.');
    let day: u32 = parts.next().unwrap().parse().unwrap();
    let month: u32 = parts.next().unwrap().parse().unwrap();
    let year: i32 = parts.next().unwrap().parse().unwrap();
    Day::new(year, month, day).ok_or_else(|| {
        format!(
            "Invalid --after value '{value}': expected a real day written day.month.year, for example 01.02.2026. No Ideas were written."
        )
    })
}

/// The calendar day an Article was published, or `None` when it has none.
///
/// `published_at` and `email_digest_subject` are the values the graph stored.
pub fn resolve_publication_day(published_at: &str, email_digest_subject: &str) -> Option<Day> {
    let value = published_at.trim();
    if value.is_empty() {
        return None;
    }
    if let Some(days) = relative_days(value) {
        let email_day = arrival_email_day(email_digest_subject)?;
        return Some(dates::subtract_days(email_day, days));
    }
    let normalized = dates::normalize_medium_date(value);
    parse_iso_day(&normalized)
}

fn relative_days(value: &str) -> Option<u32> {
    let pattern = Regex::new(r"(?i)^(\d+)\s+days?\s+ago$").expect("relative day");
    let caps = pattern.captures(value)?;
    caps.get(1)?.as_str().parse().ok()
}

fn arrival_email_day(email_digest_subject: &str) -> Option<Day> {
    let text = email_digest_subject.trim();
    if text.is_empty() {
        return None;
    }
    let pattern = Regex::new(
        r"(?i)\b(\d{1,2})\s+(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*\s+(\d{4})",
    )
    .expect("email day");
    let caps = pattern.captures(text)?;
    let day: u32 = caps.get(1)?.as_str().parse().ok()?;
    let month_name = caps.get(2)?.as_str();
    let year: i32 = caps.get(3)?.as_str().parse().ok()?;
    let month = match &month_name[..3].to_ascii_lowercase()[..] {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    Day::new(year, month, day)
}

fn parse_iso_day(value: &str) -> Option<Day> {
    let mut parts = value.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Day::new(year, month, day)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub included_paths: BTreeSet<String>,
    pub excluded: Vec<(String, String)>,
}

impl Window {
    pub fn is_empty(&self) -> bool {
        self.included_paths.is_empty()
    }
}

/// `entries` maps each Article path to the stored `(publication date, arrival email)` pair.
pub fn resolve_window(entries: &[(String, String, String)], cutoff: Day) -> Window {
    let mut rows = entries.to_vec();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let before = before_day_reason(cutoff);
    let mut included = BTreeSet::new();
    let mut excluded = Vec::new();
    for (path, published_at, email) in rows {
        match resolve_publication_day(&published_at, &email) {
            None => excluded.push((path, UNKNOWN_DATE_REASON.to_string())),
            Some(day) if day_before(day, cutoff) => excluded.push((path, before.clone())),
            Some(_) => {
                included.insert(path);
            }
        }
    }
    Window {
        included_paths: included,
        excluded,
    }
}

fn day_before(day: Day, cutoff: Day) -> bool {
    (day.year, day.month, day.day) < (cutoff.year, cutoff.month, cutoff.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMAIL_14_DEC: &str = "Digest (Mon, 14 Dec 2026 05:10:00 +0000 (UTC))";

    #[test]
    fn default_day_keeps_2026_and_drops_earlier_and_unknown() {
        let entries = vec![
            ("early.md".into(), "2025-12-31".into(), "".into()),
            ("edge.md".into(), "2026-01-01".into(), "".into()),
            ("late.md".into(), "2026-02-10".into(), "".into()),
            ("unknown.md".into(), "unbekannt".into(), "".into()),
        ];
        let window = resolve_window(&entries, default_after());
        assert_eq!(
            window.included_paths.iter().cloned().collect::<Vec<_>>(),
            vec!["edge.md".to_string(), "late.md".to_string()]
        );
        assert_eq!(
            window.excluded,
            vec![
                ("early.md".into(), "published before 01.01.2026".into()),
                ("unknown.md".into(), "publication date unknown".into()),
            ]
        );
    }

    #[test]
    fn absolute_dates_compare_as_the_same_calendar_day() {
        let entries = vec![
            ("us.md".into(), "Dec 7, 2026".into(), "".into()),
            ("dot.md".into(), "07.12.2026".into(), "".into()),
            ("iso.md".into(), "2026-12-07".into(), "".into()),
            ("before.md".into(), "2026-12-06".into(), "".into()),
        ];
        let cutoff = parse_after_flag("07.12.2026").unwrap();
        let window = resolve_window(&entries, cutoff);
        assert_eq!(
            window.included_paths.iter().cloned().collect::<Vec<_>>(),
            vec![
                "dot.md".to_string(),
                "iso.md".to_string(),
                "us.md".to_string()
            ]
        );
        assert_eq!(
            window.excluded,
            vec![("before.md".into(), "published before 07.12.2026".into())]
        );
    }

    #[test]
    fn relative_days_are_counted_back_from_the_arrival_email() {
        let entries = vec![
            ("three.md".into(), "3 days ago".into(), EMAIL_14_DEC.into()),
            ("five.md".into(), "5 days ago".into(), EMAIL_14_DEC.into()),
        ];
        let window = resolve_window(&entries, parse_after_flag("11.12.2026").unwrap());
        assert_eq!(
            window.included_paths.iter().cloned().collect::<Vec<_>>(),
            vec!["three.md".to_string()]
        );
        assert_eq!(
            window.excluded,
            vec![("five.md".into(), "published before 11.12.2026".into())]
        );

        let one = resolve_window(
            &[("one.md".into(), "1 day ago".into(), EMAIL_14_DEC.into())],
            parse_after_flag("13.12.2026").unwrap(),
        );
        assert!(one.included_paths.contains("one.md"));
        let next = resolve_window(
            &[("one.md".into(), "1 day ago".into(), EMAIL_14_DEC.into())],
            parse_after_flag("14.12.2026").unwrap(),
        );
        assert!(next.included_paths.is_empty());
        assert_eq!(next.excluded[0].1, "published before 14.12.2026");
    }

    #[test]
    fn relative_day_without_email_and_invalid_flags() {
        let window = resolve_window(
            &[
                ("no-email.md".into(), "2 days ago".into(), "".into()),
                ("late.md".into(), "2026-02-10".into(), "".into()),
            ],
            default_after(),
        );
        assert!(window.included_paths.contains("late.md"));
        assert_eq!(window.excluded[0].1, UNKNOWN_DATE_REASON);

        for value in ["32.13.2026", "2026-01-01", "tomorrow", ""] {
            let err = parse_after_flag(value).unwrap_err();
            assert!(err.contains("--after"), "{err}");
            assert!(err.contains("No Ideas were written"), "{err}");
        }
    }
}
