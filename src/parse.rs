//! Stage 1: frontmatter, Medium metadata bullets, and cleaned prose.
//!
//! Code fences, promo lines, and boilerplate sections stay out of the prose
//! the matcher and the chunker see. Internal links are resolved against the
//! article paths in the corpus.

use std::collections::BTreeSet;

use regex::Regex;
use serde_yaml::Value;

use crate::dates;

#[derive(Clone, Debug, Default)]
pub struct Frontmatter {
    pub title: String,
    pub author: String,
    pub source_url: String,
    pub published_at: String,
    pub tags: Vec<String>,
    pub reading_time: String,
    pub post_id: String,
    pub email_digest_subject: String,
}

#[derive(Clone, Debug)]
pub struct ProseBlock {
    pub heading_path: String,
    pub text: String,
    pub raw_line: String,
    pub kind: String,
}

#[derive(Clone, Debug)]
pub struct LinkRef {
    pub link_type: String,
    pub target: String,
    pub label: String,
    pub source_heading_path: String,
    pub target_article_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ParsedArticle {
    pub rel_path: String,
    pub frontmatter: Frontmatter,
    pub title: String,
    /// Article body after frontmatter and the Medium metadata block are removed.
    pub body: String,
    pub raw_text: String,
    pub prose_blocks: Vec<ProseBlock>,
    pub links: Vec<LinkRef>,
}

const EXTERNAL_PREFIXES: &[&str] = &["http://", "https://", "mailto://", "mailto:"];

pub fn parse_article(rel_path: &str, text: &str) -> ParsedArticle {
    let (mut frontmatter, mut body) = parse_frontmatter(text);
    let (meta_frontmatter, cleaned, _meta) = parse_medium_metadata(&body, rel_path, frontmatter);
    frontmatter = meta_frontmatter;
    body = cleaned;
    let title = if frontmatter.title.is_empty() {
        h1_title(&body).unwrap_or_else(|| default_title(rel_path))
    } else {
        frontmatter.title.clone()
    };
    let lines: Vec<&str> = body.split('\n').collect();
    let prose_blocks = extract_prose_blocks(&lines);
    let links = extract_links(&body, &frontmatter.tags);
    ParsedArticle {
        rel_path: rel_path.to_string(),
        frontmatter,
        title,
        body,
        raw_text: text.to_string(),
        prose_blocks,
        links,
    }
}

pub fn resolve_links(article: &ParsedArticle, article_paths: &[String]) -> Vec<LinkRef> {
    let mut resolved = Vec::new();
    let mut seen = BTreeSet::new();
    for link in &article.links {
        let key = format!("{}|{}|{}", link.link_type, link.target, link.label);
        if !seen.insert(key) {
            continue;
        }
        let mut link = link.clone();
        if link.link_type == "markdown_link" || link.link_type == "wiki_link" {
            link.target_article_path =
                resolve_internal_target(&link.target, article_paths, Some(&article.rel_path));
        }
        resolved.push(link);
    }
    resolved
}

fn parse_frontmatter(text: &str) -> (Frontmatter, String) {
    let pattern = Regex::new(r"(?s)\A---\s*\n(.*?)\n---\s*(?:\n|$)").expect("frontmatter");
    let Some(caps) = pattern.captures(text) else {
        return (Frontmatter::default(), text.to_string());
    };
    let yaml_text = caps.get(1).map(|item| item.as_str()).unwrap_or("");
    let body = text[caps.get(0).unwrap().end()..].to_string();
    let Ok(value) = serde_yaml::from_str::<Value>(yaml_text) else {
        return (Frontmatter::default(), body);
    };
    let Some(map) = value.as_mapping() else {
        return (Frontmatter::default(), body);
    };
    let mut frontmatter = Frontmatter {
        title: yaml_string(map, "title"),
        author: yaml_string(map, "author"),
        source_url: yaml_string(map, "source_url"),
        published_at: yaml_string(map, "published_at"),
        tags: yaml_tags(map),
        reading_time: yaml_string(map, "reading_time"),
        post_id: yaml_string(map, "post_id"),
        email_digest_subject: yaml_string(map, "email_digest_subject"),
    };
    if frontmatter.published_at.is_empty() {
        frontmatter.published_at = yaml_string(map, "date");
    }
    if !frontmatter.published_at.is_empty() {
        let normalized = dates::normalize_medium_date(&frontmatter.published_at);
        if normalized != frontmatter.published_at.trim() || normalized.contains('-') {
            // Keep absolute days as ISO. Relative days pass through unchanged.
            if dates::normalize_medium_date(&frontmatter.published_at).chars().next().is_some_and(|c| c.is_ascii_digit())
                && dates::normalize_medium_date(&frontmatter.published_at).contains('-')
            {
                frontmatter.published_at = normalized;
            }
        }
    }
    (frontmatter, body)
}

fn yaml_string(map: &serde_yaml::Mapping, key: &str) -> String {
    map.get(Value::String(key.to_string()))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn yaml_tags(map: &serde_yaml::Mapping) -> Vec<String> {
    let Some(value) = map.get(Value::String("tags".into())) else {
        return Vec::new();
    };
    match value {
        Value::String(text) => text
            .split(',')
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty())
            .collect(),
        Value::Sequence(items) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::trim))
            .filter(|tag| !tag.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_medium_metadata(body: &str, rel_path: &str, frontmatter: Frontmatter) -> (Frontmatter, String, bool) {
    let lines: Vec<&str> = body.split('\n').collect();
    let meta_re = Regex::new(r"^- \*\*(?P<key>[^*]+?):\*\*\s*(?P<value>.*)$").expect("meta");
    let mut index = 0;
    if lines.first().is_some_and(|line| line.trim_start().starts_with("# ")) {
        index = 1;
    }
    while index < lines.len() && lines[index].trim().is_empty() {
        index += 1;
    }
    let mut meta = Vec::new();
    let mut meta_indices = BTreeSet::new();
    while index < lines.len() {
        let Some(caps) = meta_re.captures(lines[index]) else {
            break;
        };
        let key = caps.name("key").unwrap().as_str().trim().to_lowercase();
        let value = caps.name("value").unwrap().as_str().trim().to_string();
        meta.push((key, value));
        meta_indices.insert(index);
        index += 1;
    }
    if meta.is_empty() {
        return (frontmatter, body.to_string(), false);
    }
    let body_lines: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(pos, _)| !meta_indices.contains(pos))
        .map(|(_, line)| *line)
        .collect();
    let mut mapped = std::collections::BTreeMap::new();
    for (key, value) in meta {
        let field = match key.as_str() {
            "autor" | "author" => "author",
            "veröffentlicht" | "published" => "published_at",
            "original-url" | "original url" | "url" => "source_url",
            "lesezeit" | "reading time" => "reading_time",
            "medium-post-id" | "medium post id" => "post_id",
            "quelle (e-mail)" | "source (email)" => "email_digest_subject",
            _ => continue,
        };
        mapped.insert(field, value);
    }
    let mut next = frontmatter;
    if next.author.is_empty() {
        next.author = mapped.get("author").cloned().unwrap_or_default();
    }
    if next.source_url.is_empty() {
        next.source_url = mapped.get("source_url").cloned().unwrap_or_default();
    }
    if next.published_at.is_empty() {
        next.published_at = dates::normalize_medium_date(mapped.get("published_at").map(String::as_str).unwrap_or(""));
    }
    if next.reading_time.is_empty() {
        next.reading_time = mapped.get("reading_time").cloned().unwrap_or_default();
    }
    if next.email_digest_subject.is_empty() {
        next.email_digest_subject = mapped.get("email_digest_subject").cloned().unwrap_or_default();
    }
    if next.post_id.is_empty() {
        next.post_id = mapped.get("post_id").cloned().unwrap_or_else(|| post_id_from_filename(rel_path));
    }
    (next, body_lines.join("\n"), true)
}

fn post_id_from_filename(rel_path: &str) -> String {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let pattern = Regex::new(r"-([0-9a-fA-F]{12})\.md$").expect("post id");
    pattern
        .captures(name)
        .and_then(|caps| caps.get(1))
        .map(|item| item.as_str().to_string())
        .unwrap_or_default()
}

fn h1_title(body: &str) -> Option<String> {
    for line in body.split('\n') {
        let stripped = line.trim();
        if stripped.starts_with("# ") {
            return Some(stripped[2..].trim().to_string());
        }
        if !stripped.is_empty() {
            break;
        }
    }
    None
}

fn default_title(rel_path: &str) -> String {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    name.strip_suffix(".md")
        .or_else(|| name.strip_suffix(".MD"))
        .unwrap_or(name)
        .to_string()
}

fn clean_inline(text: &str) -> String {
    let image = Regex::new(r"!\[[^\]]*\]\([^)]*\)").expect("image");
    let wiki = Regex::new(r"\[\[([^\[\]|#]*)(?:#[^\[\]|]*)?(?:\|([^\[\]]*))?\]\]").expect("wiki");
    let link = Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("link");
    let url = Regex::new(r"https?://\S+").expect("url");
    let emphasis = Regex::new(r"[*_]{1,3}").expect("emphasis");
    let marker = Regex::new(r"^\s*(>|[-*+]|\d+\.)\s+").expect("marker");
    let mut text = image.replace_all(text, " ").into_owned();
    text = wiki
        .replace_all(&text, |caps: &regex::Captures| {
            let label = caps.get(2).map(|item| item.as_str().trim()).unwrap_or("");
            if label.is_empty() { " ".to_string() } else { label.to_string() }
        })
        .into_owned();
    text = link.replace_all(&text, "$1").into_owned();
    text = url.replace_all(&text, " ").into_owned();
    text = emphasis.replace_all(&text, "").into_owned();
    text = text.replace('`', "");
    text = marker.replace_all(&text, "").into_owned();
    text = text.replace('|', " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_prose_blocks(lines: &[&str]) -> Vec<ProseBlock> {
    let fence = Regex::new(r"^(```|~~~)").expect("fence");
    let heading = Regex::new(r"^(#{1,6})\s+(.*)$").expect("heading");
    let list_item = Regex::new(r"^\s*([-*+]|\d+\.)\s").expect("list");
    let list_cont = Regex::new(r"^\s+([-*+]|\d+\.)\s").expect("list cont");
    let table = Regex::new(r"^\|?\s*:?-{3,}").expect("table");
    let ascii = Regex::new(r"^[\s|v^<>\-=+*/\\]+$").expect("ascii");
    let letters = Regex::new(r"[A-Za-z]{2,}").expect("letters");
    let boiler = Regex::new(
        r"(?i)(want to master claude code|want more like this|keep building your ai setup|before we start|^sources$|^reference$|^references$)",
    )
    .expect("boiler");
    let promo = Regex::new(
        r"(?i)(\bclaps?\b|👏|\bfollow\s+(me|\*\*)|found this useful\?|share your favorite tools in the comments|follow me on|\bsupport\s+(?:me|this\s+(?:work|blog|newsletter|channel|project))\b|\bplease\s+subscribe\b|\bdon['’]t\s+forget\s+to\s+subscribe\b|\bsubscribe\s+to\s+(?:(?:get|receive|join)\b|my\b|our\b|this\b)|\bsubscribe\s+to\s+(?:the\s+)?(?:newsletter|blog|feed|mailing\s+list|e-?mails?|updates|posts|publication|substack)\b|\bsubscribe\s+for\s+(?:more|updates|future|weekly|regular|new|exclusive)\b|\bsubscribe\s+(?:now|today|below|here)\b|^\s*(?:[-*+]\s*)?\**\s*subscribe(?:\s+me)?\s*\**\s*[.!]*\s*$)",
    )
    .expect("promo");
    let first_is_h1 = lines.first().is_some_and(|line| line.trim_start().starts_with("# "));
    let mut in_fence = false;
    let mut heads: Vec<(usize, String)> = Vec::new();
    let mut boiler_level: Option<usize> = None;
    let mut prev_blank = true;
    let mut in_list = false;
    let mut out = Vec::new();
    for (line_no, line) in lines.iter().enumerate() {
        if line_no == 0 && first_is_h1 {
            prev_blank = line.trim().is_empty();
            continue;
        }
        if fence.is_match(line.trim_start()) {
            in_fence = !in_fence;
            prev_blank = false;
            continue;
        }
        if in_fence {
            continue;
        }
        if line.trim().is_empty() {
            prev_blank = true;
            continue;
        }
        if (line.starts_with("    ") || line.starts_with('\t'))
            && !list_cont.is_match(line)
            && (prev_blank || out.last().is_some_and(|block: &ProseBlock| block.kind == "code"))
            && !in_list
        {
            out.push(ProseBlock {
                heading_path: String::new(),
                text: String::new(),
                raw_line: (*line).to_string(),
                kind: "code".into(),
            });
            prev_blank = false;
            continue;
        }
        prev_blank = false;
        if let Some(caps) = heading.captures(line) {
            let level = caps.get(1).unwrap().as_str().len();
            let text = clean_inline(caps.get(2).unwrap().as_str());
            if boiler_level.is_some_and(|current| level <= current) {
                boiler_level = None;
            }
            heads.retain(|(existing, _)| *existing < level);
            heads.push((level, text.clone()));
            if boiler.is_match(text.trim_matches(|c: char| matches!(c, ' ' | '*' | '🚀'))) {
                boiler_level = Some(level);
            }
            in_list = false;
            if boiler_level.is_none() {
                out.push(ProseBlock {
                    heading_path: heads.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(" > "),
                    text,
                    raw_line: (*line).to_string(),
                    kind: "heading".into(),
                });
            }
            continue;
        }
        in_list = list_item.is_match(line) || (in_list && line.starts_with("  "));
        if boiler_level.is_some() {
            continue;
        }
        let stripped = line.trim();
        if stripped.starts_with("![")
            || stripped.starts_with("[**")
            || (stripped.starts_with('*') && stripped.contains("medium.com"))
        {
            continue;
        }
        if table.is_match(stripped) || promo.is_match(stripped) || ascii.is_match(stripped) {
            continue;
        }
        let text = clean_inline(stripped);
        if letters.find_iter(&text).count() < 2 {
            continue;
        }
        out.push(ProseBlock {
            heading_path: heads.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(" > "),
            text,
            raw_line: (*line).to_string(),
            kind: "prose".into(),
        });
    }
    out.into_iter().filter(|block| block.kind != "code").collect()
}

fn extract_links(body: &str, tags: &[String]) -> Vec<LinkRef> {
    let fence = Regex::new(r"^(```|~~~)").expect("fence");
    let heading = Regex::new(r"^(#{1,6})\s+(.*)$").expect("heading");
    let markdown = Regex::new(r"\[([^\]]*)\]\(([^)]+)\)").expect("markdown link");
    let wiki = Regex::new(r"\[\[([^\[\]|#]+)(?:#[^\[\]|]*)?(?:\|([^\[\]]*))?\]\]").expect("wiki link");
    let mut links = Vec::new();
    let mut in_fence = false;
    let mut heading_path = String::new();
    for line in body.split('\n') {
        if fence.is_match(line.trim_start()) {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(caps) = heading.captures(line) {
            heading_path = clean_inline(caps.get(2).unwrap().as_str());
            continue;
        }
        for caps in markdown.captures_iter(line) {
            let target = caps.get(2).unwrap().as_str().trim().to_string();
            let label = caps.get(1).unwrap().as_str().trim().to_string();
            let link_type = if is_external(&target) { "external_url" } else { "markdown_link" };
            links.push(LinkRef {
                link_type: link_type.into(),
                target,
                label,
                source_heading_path: heading_path.clone(),
                target_article_path: None,
            });
        }
        for caps in wiki.captures_iter(line) {
            let target = caps.get(1).unwrap().as_str().trim().to_string();
            let label = caps
                .get(2)
                .map(|item| item.as_str().trim().to_string())
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| target.clone());
            links.push(LinkRef {
                link_type: "wiki_link".into(),
                target,
                label,
                source_heading_path: heading_path.clone(),
                target_article_path: None,
            });
        }
    }
    for tag in tags {
        links.push(LinkRef {
            link_type: "frontmatter_tag".into(),
            target: tag.clone(),
            label: tag.clone(),
            source_heading_path: String::new(),
            target_article_path: None,
        });
    }
    links
}

fn is_external(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    EXTERNAL_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
}

pub fn resolve_internal_target(raw_target: &str, article_paths: &[String], source_path: Option<&str>) -> Option<String> {
    if raw_target.is_empty() || is_external(raw_target) || raw_target.starts_with('#') {
        return None;
    }
    let mut target = percent_decode(raw_target.split('#').next().unwrap_or("").trim());
    if target.is_empty() {
        return None;
    }
    if let Some(source) = source_path {
        if !target.starts_with('/') && !target.to_ascii_lowercase().contains("://") {
            if let Some(parent) = source.rsplit_once('/').map(|(dir, _)| dir) {
                if !parent.is_empty() && parent != "." {
                    target = norm_path(&format!("{parent}/{target}"));
                }
            }
        }
    }
    let normalized = norm_path(&target);
    let mut candidates = vec![normalized.clone()];
    if !normalized.to_ascii_lowercase().ends_with(".md") {
        candidates.push(format!("{normalized}.md"));
    }
    for candidate in &candidates {
        if let Some(found) = article_paths.iter().find(|path| path.eq_ignore_ascii_case(candidate)) {
            return Some(found.clone());
        }
    }
    let mut stem = normalized.rsplit('/').next().unwrap_or(&normalized).to_string();
    if stem.to_ascii_lowercase().ends_with(".md") {
        stem.truncate(stem.len() - 3);
    }
    let matches: Vec<&String> = article_paths
        .iter()
        .filter(|path| {
            let base = path.rsplit('/').next().unwrap_or(path);
            let base = base.strip_suffix(".md").unwrap_or(base);
            base.eq_ignore_ascii_case(&stem)
        })
        .collect();
    if matches.len() == 1 {
        return Some(matches[0].clone());
    }
    None
}

fn norm_path(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    parts.join("/")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""), 16) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medium_metadata_and_a_trailing_singular_live_in_prose() {
        let text = "\
# Personal agent

- **Autor:** Ada
- **Veröffentlicht:** Dec 7, 2026
- **Quelle (E-Mail):** Digest (Mon, 14 Dec 2026 05:10:00 +0000 (UTC))

A Personal AI Agent keeps the notes.
";
        let parsed = parse_article("personal-ai-agent.md", text);
        assert_eq!(parsed.frontmatter.author, "Ada");
        assert_eq!(parsed.frontmatter.published_at, "2026-12-07");
        assert!(parsed.frontmatter.email_digest_subject.contains("14 Dec 2026"));
        assert!(parsed.prose_blocks.iter().any(|block| block.text.contains("Personal AI Agent")));
        assert!(!parsed.prose_blocks.iter().any(|block| block.text.contains("Veröffentlicht")));
    }
}
