pub(crate) fn post_id_from_url(url: &str) -> Option<String> {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let without_query = without_fragment.split('?').next().unwrap_or(without_fragment);
    let segment = without_query.trim_end_matches('/').rsplit('/').next()?;
    let candidate = segment.rsplit('-').next().unwrap_or(segment);
    if candidate.len() == 12 && candidate.chars().all(|ch| ch.is_ascii_hexdigit()) {
        Some(candidate.to_ascii_lowercase())
    } else if segment.len() == 12 && segment.chars().all(|ch| ch.is_ascii_hexdigit()) {
        Some(segment.to_ascii_lowercase())
    } else {
        None
    }
}

pub(crate) fn post_id_from_filename(name: &str) -> Option<String> {
    let stem = name.strip_suffix(".md")?;
    let id = stem.rsplit('-').next()?;
    if id.len() == 12 && id.chars().all(|ch| ch.is_ascii_hexdigit()) {
        Some(id.to_ascii_lowercase())
    } else {
        None
    }
}

pub(crate) fn should_open(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    if is_asset_url(&lower) {
        return false;
    }
    let Some(host) = url_host(&lower) else {
        return false;
    };
    if is_skipped_medium_host(&host) {
        return false;
    }
    if host != "medium.com" && !host.ends_with(".medium.com") {
        return false;
    }
    let path = url_path(&lower);
    if path.starts_with("/me/")
        || path.starts_with("/_/")
        || path.contains("unsubscribe")
        || path.contains("email-settings")
    {
        return false;
    }
    post_id_from_url(url).is_some()
}

fn url_host(url: &str) -> Option<String> {
    let without_scheme = url.split("://").nth(1)?;
    let hostport = without_scheme.split(['/', '?', '#']).next()?;
    let host = hostport.rsplit('@').next()?.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn url_path(url: &str) -> &str {
    let Some(without_scheme) = url.split("://").nth(1) else {
        return "/";
    };
    let path = without_scheme
        .find('/')
        .map(|index| &without_scheme[index..])
        .unwrap_or("/");
    path.split(['?', '#']).next().unwrap_or(path)
}

fn is_asset_url(url: &str) -> bool {
    let path = url_path(url);
    const EXTENSIONS: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".svg", ".css", ".js", ".ico", ".woff",
        ".woff2", ".ttf", ".map",
    ];
    EXTENSIONS.iter().any(|extension| path.ends_with(extension))
}

fn is_skipped_medium_host(host: &str) -> bool {
    host == "miro.medium.com"
        || host == "glyph.medium.com"
        || host == "policy.medium.com"
        || host == "help.medium.com"
        || host.starts_with("cdn-images")
}

pub(crate) fn extract_links(body: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("http") {
        let slice = &rest[start..];
        if !(slice.starts_with("http://") || slice.starts_with("https://")) {
            rest = &slice[4..];
            continue;
        }
        let end = slice
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | ')' | ']'))
            .unwrap_or(slice.len());
        let mut url = slice[..end].trim_end_matches(['.', ',', ';']).to_string();
        url = url.replace("&amp;", "&");
        if !links.iter().any(|seen| seen == &url) {
            links.push(url);
        }
        rest = &slice[end..];
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_post_id_after_the_last_hyphen() {
        assert_eq!(
            post_id_from_url(
                "https://medium.com/@iarhamali2005/10-mcp-servers-that-give-ai-some-seriously-unexpected-abilities-ebd1861a3bff?source=email"
            )
            .as_deref(),
            Some("ebd1861a3bff")
        );
    }

    #[test]
    fn extracts_unique_links() {
        let links = extract_links(
            r#"<a href="https://medium.com/@a/one-aaaaaaaaaaaa">one</a> https://medium.com/@a/one-aaaaaaaaaaaa"#,
        );
        assert_eq!(links, vec!["https://medium.com/@a/one-aaaaaaaaaaaa"]);
    }

    #[test]
    fn opens_only_medium_article_links() {
        assert!(should_open(
            "https://medium.com/@writer/hello-world-aaaaaaaaaaaa?source=email"
        ));
        assert!(should_open(
            "https://medium.com/data-science-collective/a-story-1e0baf06b929?source=email"
        ));
        assert!(!should_open("https://miro.medium.com/fit/c/320/214/1*eAhpdCvND-6ws1jWYwXuRg.jpeg"));
        assert!(!should_open("https://miro.medium.com/proxy/1*oDGnEKkdZpEHIUYOqDRkrA.png"));
        assert!(!should_open("https://glyph.medium.com/css/unbound.css"));
        assert!(!should_open("https://medium.com/@GaoDalie_AI?source=email"));
        assert!(!should_open("https://medium.com/data-science-collective?source=email"));
        assert!(!should_open(
            "https://policy.medium.com/medium-privacy-policy-f03bf92035c9"
        ));
        assert!(!should_open(
            "https://policy.medium.com/medium-terms-of-service-9db0094a1e0f"
        ));
        assert!(!should_open(
            "https://medium.com/_/stat?event=email.opened&emailId=41d73e6d-a828-47ac-9339-9a9ac8f44cd7"
        ));
    }
}
