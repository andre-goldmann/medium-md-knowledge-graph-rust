//! The human-readable account of one ideas run.

use super::model::{FilterHit, Idea, PairEvidence};

pub struct ReportData<'a> {
    pub agent: &'a str,
    pub articles: Vec<(String, String)>,
    pub published: &'a [Idea],
    pub dropped: &'a [(String, String)],
    pub rejected_blocks: &'a [(String, String)],
    pub removed_articles: &'a [String],
    pub filter_hits: &'a [FilterHit],
    pub excluded_articles: Vec<(String, String)>,
    pub outside_articles: Vec<(String, String, String)>,
    pub max_ideas: i64,
    pub over_cap: usize,
}

const OUTSIDE_WINDOW_HEADER: &str = "## Articles outside the window (not sent to the Agent)";

pub fn render_no_articles_report(agent_label: &str) -> String {
    format!("# Idea Report\nAgent: {agent_label}\n\nNo Articles were found.\n")
}

pub fn render_empty_window_report(
    agent_label: &str,
    cutoff: &str,
    outside_articles: &[(String, String, String)],
) -> String {
    let mut lines = vec![
        "# Idea Report".to_string(),
        format!("Agent: {agent_label}"),
        String::new(),
        format!(
            "No Article was published on or after {cutoff}: no Ideas were proposed and no Agent was asked."
        ),
        String::new(),
        OUTSIDE_WINDOW_HEADER.to_string(),
    ];
    for (path, title, reason) in outside_articles {
        let display = if title.is_empty() { path } else { title };
        lines.push(format!("- {display} (`{path}`) — {reason}"));
    }
    format!("{}\n", lines.join("\n"))
}

pub fn render_report(data: &ReportData) -> String {
    let mut lines = vec!["# Idea Report".to_string()];
    if !data.agent.is_empty() {
        lines.push(format!("Agent: {}", data.agent));
    }
    lines.push(String::new());
    if data.articles.is_empty() {
        lines.push("No Articles were found.".to_string());
        return format!("{}\n", lines.join("\n"));
    }
    let published_count = data.published.len();
    let idea_word = if published_count == 1 { "Idea" } else { "Ideas" };
    lines.push(format!(
        "{} Article(s) read; {} {idea_word} of at most {} proposed; {} dropped.",
        data.articles.len(),
        published_count,
        data.max_ideas,
        data.dropped.len()
    ));
    if data.over_cap > 0 {
        lines.push(format!(
            "{} Idea(s) with lower ratings were cut by the cap of {} and were not published.",
            data.over_cap, data.max_ideas
        ));
    }
    lines.push(String::new());
    lines.push("## Articles read".to_string());
    for (path, title) in &data.articles {
        let display = if title.is_empty() { path } else { title };
        lines.push(format!("- {display} (`{path}`)"));
    }
    lines.push(String::new());
    if !data.outside_articles.is_empty() {
        lines.push(OUTSIDE_WINDOW_HEADER.to_string());
        for (path, title, reason) in &data.outside_articles {
            let display = if title.is_empty() { path } else { title };
            lines.push(format!("- {display} (`{path}`) — {reason}"));
        }
        lines.push(String::new());
    }
    if !data.removed_articles.is_empty() {
        lines.push("## Articles removed since the previous idea run".to_string());
        for path in data.removed_articles {
            lines.push(format!("- `{path}`"));
        }
        lines.push(String::new());
    }
    if !data.filter_hits.is_empty() {
        lines.push("## Concept filter".to_string());
        for hit in data.filter_hits {
            lines.push(match hit.kind.as_str() {
                "exact" => format!("- '{}' matched the concept {} (exact hit)", hit.word, hit.concept),
                "close_variant" => format!(
                    "- '{}' matched the concept {} via alias (close variant)",
                    hit.word, hit.concept
                ),
                _ => format!(
                    "- '{}' matched no concept name or alias (selects nothing)",
                    hit.word
                ),
            });
        }
        lines.push(String::new());
    }
    if !data.excluded_articles.is_empty() {
        lines.push("## Articles outside the filter (ground no Idea)".to_string());
        for (path, title) in &data.excluded_articles {
            let display = if title.is_empty() { path } else { title };
            lines.push(format!("- {display} (`{path}`)"));
        }
        lines.push(String::new());
    }
    lines.push("## Ideas".to_string());
    if data.published.is_empty() {
        lines.push("_No Ideas were published from this run._".to_string());
        lines.push(String::new());
    }
    for (index, idea) in data.published.iter().enumerate() {
        lines.extend(render_idea(index + 1, idea, &data.articles));
        lines.push(String::new());
    }
    if !data.dropped.is_empty() {
        lines.push("## Dropped Ideas".to_string());
        for (name, reason) in data.dropped {
            lines.push(format!("- {name}: {reason}"));
        }
        lines.push(String::new());
    }
    if !data.rejected_blocks.is_empty() {
        lines.push("## Rejected building blocks".to_string());
        for (idea_name, reason) in data.rejected_blocks {
            lines.push(format!("- In {idea_name}: {reason}"));
        }
        lines.push(String::new());
    }
    format!("{}\n", lines.join("\n").trim_end_matches('\n'))
}

fn render_idea(index: usize, idea: &Idea, articles: &[(String, String)]) -> Vec<String> {
    let kind = if idea.is_combination() {
        "Combination"
    } else {
        "Single-article Idea"
    };
    let mut lines = vec![format!("### {index}. {} ({kind})", idea.name), String::new()];
    if !idea.pitch.is_empty() {
        lines.push(format!("Pitch: {}", idea.pitch));
    }
    if !idea.problem.is_empty() {
        lines.push(format!("Problem: {}", idea.problem));
    }
    let rationale = if idea.rating_rationale.is_empty() {
        "(no rationale)"
    } else {
        idea.rating_rationale.as_str()
    };
    lines.push(format!("Rating: {}/5 — {rationale}", idea.rating));
    lines.push(String::new());
    lines.push("Articles:".to_string());
    for path in &idea.articles {
        let title = articles
            .iter()
            .find(|(stored, _)| stored == path)
            .map(|(_, title)| title.as_str())
            .unwrap_or(path);
        let display = if title.is_empty() { path } else { title };
        lines.push(format!("- {display} (`{path}`)"));
    }
    if !idea.building_blocks.is_empty() {
        lines.push(String::new());
        lines.push("Building blocks (Mentioned projects):".to_string());
        for block in &idea.building_blocks {
            if block.url.is_empty() {
                lines.push(format!("- {}", block.name));
            } else {
                lines.push(format!("- {} ({})", block.name, block.url));
            }
        }
    }
    if !idea.pair_evidence.is_empty() {
        lines.push(String::new());
        lines.push("Combination evidence:".to_string());
        for item in &idea.pair_evidence {
            lines.push(format!("- {}", render_evidence(item)));
        }
    }
    if !idea.builds_on.is_empty() {
        lines.push(String::new());
        lines.push(format!("Builds on the earlier Idea '{}'.", idea.builds_on));
    }
    lines.push(String::new());
    lines.push("Proposal (the model's proposal, not claims the articles made):".to_string());
    for (label, value) in [
        ("Solution", idea.solution.as_str()),
        ("Target group", idea.target_group.as_str()),
        ("Monetization", idea.monetization.as_str()),
        ("MVP scope", idea.mvp_scope.as_str()),
        ("Effort", idea.effort.as_str()),
    ] {
        if !value.is_empty() {
            lines.push(format!("- {label}: {value}"));
        }
    }
    if idea.platform_fit.is_empty() {
        lines.push("- Platform fit: none".to_string());
    } else {
        lines.push(format!("- Platform fit: {}", idea.platform_fit));
    }
    lines
}

fn render_evidence(item: &PairEvidence) -> String {
    let pair = format!("`{}` + `{}`", item.article_a, item.article_b);
    match item.kind.as_str() {
        "shared_concept" => format!(
            "{pair} — shared concept: {}",
            item.concept.as_deref().unwrap_or("None")
        ),
        "explicit_link" => format!(
            "{pair} — explicit link: links to `{}`",
            item.link_target.as_deref().unwrap_or("")
        ),
        _ => {
            let score = item
                .score
                .map(|score| format!(" (score {score})"))
                .unwrap_or_default();
            let source = item.source_section.as_deref().unwrap_or("None");
            let target = item.target_section.as_deref().unwrap_or("None");
            format!("{pair} — semantic similarity: '{source}' / '{target}'{score}")
        }
    }
}
