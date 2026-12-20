use super::browser::ArticlePage;

pub(crate) struct Arrival {
    pub subject: String,
    pub date: Option<String>,
}

pub(crate) fn article_filename(title: &str, post_id: &str) -> String {
    let mut slug = String::new();
    let mut chars = title.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' || ch == '"' || ch == '’' || ch == '‘' || ch == '“' || ch == '”' {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
        let _ = chars.peek();
    }
    let mut slug = slug.trim_matches('-').to_string();
    let suffix = format!("-{post_id}.md");
    while slug.len() + suffix.len() > 116 && !slug.is_empty() {
        slug.pop();
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    format!("{slug}{suffix}")
}

pub(crate) fn render_article(page: &ArticlePage, arrival: &Arrival) -> String {
    let mut out = format!("# {}\n\n", page.title);
    if let Some(author) = page.author.as_deref().filter(|value| !value.is_empty()) {
        out.push_str(&format!("- **Autor:** {author}\n"));
    }
    if let Some(published) = page.published.as_deref().filter(|value| !value.is_empty()) {
        out.push_str(&format!("- **Veröffentlicht:** {published}\n"));
    }
    out.push_str(&format!("- **Original-URL:** {}\n", page.canonical_url));
    if let Some(reading) = page.reading_time.as_deref().filter(|value| !value.is_empty()) {
        out.push_str(&format!("- **Lesezeit:** {reading}\n"));
    }
    out.push_str(&format!("- **Medium-Post-ID:** {}\n", page.post_id));
    let arrival_label = match arrival.date.as_deref().filter(|value| !value.is_empty()) {
        Some(date) if arrival.subject.ends_with(&format!("({date})")) => arrival.subject.clone(),
        Some(date) => format!("{} ({date})", arrival.subject),
        None => arrival.subject.clone(),
    };
    out.push_str(&format!("- **Quelle (E-Mail):** {arrival_label}\n\n"));
    out.push_str(page.body.trim());
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_joins_letters_around_an_apostrophe() {
        assert_eq!(
            article_filename("It's Ready", "ebd1861a3bff"),
            "its-ready-ebd1861a3bff.md"
        );
    }
}
