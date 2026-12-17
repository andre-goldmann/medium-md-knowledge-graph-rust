//! Publication-date normalization shared by ingestion and the ideas window.
//!
//! Medium writes dates as `Jul 17, 2026`. The graph stores that day as
//! `YYYY-MM-DD`. A value that is not one of the accepted absolute forms is
//! returned unchanged, so a relative day such as `3 days ago` stays available
//! for the window to resolve from the arrival email.

/// Normalize a Medium publish date to `YYYY-MM-DD`, or return the trimmed
/// input when it is not an absolute day this parser knows.
pub fn normalize_medium_date(value: &str) -> String {
    let value = value.trim();
    if let Some(day) = parse_month_day_year(value)
        .or_else(|| parse_dotted(value))
        .or_else(|| parse_iso(value))
    {
        return format_iso(day);
    }
    value.to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Day {
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        if !(1..=12).contains(&month) {
            return None;
        }
        let max = days_in_month(year, month)?;
        if day < 1 || day > max {
            return None;
        }
        Some(Self { year, month, day })
    }
}

pub fn format_iso(day: Day) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}

pub fn format_flag(day: Day) -> String {
    format!("{:02}.{:02}.{:04}", day.day, day.month, day.year)
}

fn days_in_month(year: i32, month: u32) -> Option<u32> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn is_leap(year: i32) -> bool {
    let divisible = |n: i32| year % n == 0;
    divisible(4) && (!divisible(100) || divisible(400))
}

fn month_number(name: &str) -> Option<u32> {
    let key = name.get(..3)?.to_ascii_lowercase();
    Some(match key.as_str() {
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
    })
}

fn parse_u32(text: &str) -> Option<u32> {
    text.parse().ok()
}

fn parse_i32(text: &str) -> Option<i32> {
    text.parse().ok()
}

/// `Dec 7, 2026` and `December 07, 2026`.
fn parse_month_day_year(value: &str) -> Option<Day> {
    let (month_name, rest) = value.split_once(char::is_whitespace)?;
    let rest = rest.trim();
    let (day_text, year_text) = rest.split_once(',')?;
    let day = parse_u32(day_text.trim())?;
    let year = parse_i32(year_text.trim())?;
    if year_text.trim().len() != 4 {
        return None;
    }
    if !month_name.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Day::new(year, month_number(month_name)?, day)
}

/// `07.12.2026` and `7.12.2026`.
fn parse_dotted(value: &str) -> Option<Day> {
    let mut parts = value.split('.');
    let day = parse_u32(parts.next()?)?;
    let month = parse_u32(parts.next()?)?;
    let year_text = parts.next()?;
    if parts.next().is_some() || year_text.len() != 4 {
        return None;
    }
    Day::new(parse_i32(year_text)?, month, day)
}

/// `2026-12-07`. Unpadded month or day is accepted, matching `strptime`.
fn parse_iso(value: &str) -> Option<Day> {
    let mut parts = value.split('-');
    let year_text = parts.next()?;
    let month = parse_u32(parts.next()?)?;
    let day = parse_u32(parts.next()?)?;
    if parts.next().is_some() || year_text.len() != 4 {
        return None;
    }
    Day::new(parse_i32(year_text)?, month, day)
}

/// Subtract whole days. Used for `N days ago` counted back from an email day.
pub fn subtract_days(day: Day, days: u32) -> Day {
    let mut year = day.year;
    let mut month = day.month;
    let mut left = day.day as i32 - days as i32;
    while left < 1 {
        month -= 1;
        if month == 0 {
            month = 12;
            year -= 1;
        }
        left += days_in_month(year, month).expect("month is 1..=12") as i32;
    }
    Day {
        year,
        month,
        day: left as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medium_us_form_becomes_iso() {
        assert_eq!(normalize_medium_date("Dec 7, 2026"), "2026-12-07");
        assert_eq!(normalize_medium_date("December 7, 2026"), "2026-12-07");
        assert_eq!(normalize_medium_date("07.12.2026"), "2026-12-07");
        assert_eq!(normalize_medium_date("2026-12-07"), "2026-12-07");
    }

    #[test]
    fn relative_and_unknown_pass_through() {
        assert_eq!(normalize_medium_date("3 days ago"), "3 days ago");
        assert_eq!(normalize_medium_date("unbekannt"), "unbekannt");
        assert_eq!(normalize_medium_date("  Jul 17, 2026 "), "2026-07-17");
    }
}
