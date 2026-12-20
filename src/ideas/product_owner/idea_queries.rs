//! The three web queries one product-owner pass builds from the Idea report
//! section.

use super::report::ReportIdea;

pub const MAX_QUERY_CHARS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryKind {
    IdeaName,
    PitchSolution,
    Premises,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdeaQuery {
    pub kind: QueryKind,
    pub text: String,
}

pub fn build_queries(idea: &ReportIdea) -> [IdeaQuery; 3] {
    let name = idea.name.trim();
    let pitch = labeled_line(&idea.section, "Pitch:");
    let solution = labeled_bullet(&idea.section, "Solution");
    let mvp = labeled_bullet(&idea.section, "MVP scope");
    let mentioned = mentioned_project_names(&idea.section);

    let idea_name = trim_query(if name.is_empty() { "idea" } else { name });
    let pitch_solution = trim_query(&query_from_optional_parts(
        name,
        &[pitch.as_deref(), solution.as_deref()],
    ));
    let premises = trim_query(&query_from_optional_parts(
        name,
        &[
            solution.as_deref(),
            mvp.as_deref(),
            if mentioned.is_empty() {
                None
            } else {
                Some(mentioned.as_str())
            },
        ],
    ));

    [
        IdeaQuery {
            kind: QueryKind::IdeaName,
            text: idea_name,
        },
        IdeaQuery {
            kind: QueryKind::PitchSolution,
            text: pitch_solution,
        },
        IdeaQuery {
            kind: QueryKind::Premises,
            text: premises,
        },
    ]
}

fn query_from_optional_parts(name: &str, parts: &[Option<&str>]) -> String {
    let mut filled = Vec::new();
    for part in parts {
        filled.push(part.unwrap_or(name).trim());
    }
    if filled.iter().all(|part| *part == name) {
        return name.to_string();
    }
    join_parts(&filled)
}

fn join_parts(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn trim_query(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_QUERY_CHARS {
        return collapsed;
    }
    collapsed.chars().take(MAX_QUERY_CHARS).collect()
}

fn labeled_line(section: &str, prefix: &str) -> Option<String> {
    for line in section.lines() {
        if let Some(rest) = line.strip_prefix(prefix) {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn labeled_bullet(section: &str, label: &str) -> Option<String> {
    let needle = format!("- {label}:");
    for line in section.lines() {
        if let Some(rest) = line.strip_prefix(&needle) {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn mentioned_project_names(section: &str) -> String {
    let mut names = Vec::new();
    let mut in_blocks = false;
    for line in section.lines() {
        if line.starts_with("Building blocks (Mentioned projects):") {
            in_blocks = true;
            continue;
        }
        if in_blocks {
            if line.starts_with("### ")
                || line.starts_with("## ")
                || (line.is_empty() && !names.is_empty())
            {
                if !line.starts_with("- ") && !line.is_empty() {
                    break;
                }
            }
            if let Some(rest) = line.strip_prefix("- ") {
                let name = rest.split('(').next().unwrap_or(rest).trim();
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            } else if !line.trim().is_empty() && !line.starts_with('-') {
                break;
            }
        }
    }
    names.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::product_owner::{IdeaKind, ReportIdea};

    fn idea(section: &str) -> ReportIdea {
        ReportIdea {
            name: "Shelf".into(),
            kind: IdeaKind::SingleArticle,
            section: section.into(),
        }
    }

    #[test]
    fn queries_use_labeled_lines_and_fall_back_to_the_name() {
        let section = "\
### 1. Shelf (Single-article Idea)

Pitch: A home library catalog.
Proposal (the model's proposal, not claims the articles made):
- Solution: A web app from barcodes.
- MVP scope: Scan and list books.

Building blocks (Mentioned projects):
- ZXing (https://zxing.example)
- OpenLibrary
";
        let queries = build_queries(&idea(section));
        assert_eq!(queries[0].text, "Shelf");
        assert!(queries[1].text.contains("home library"));
        assert!(queries[1].text.contains("web app"));
        assert!(queries[2].text.contains("web app"));
        assert!(queries[2].text.contains("Scan and list"));
        assert!(queries[2].text.contains("ZXing"));
    }

    #[test]
    fn missing_labels_fall_back_to_the_idea_name() {
        let queries = build_queries(&idea("### 1. Shelf (Single-article Idea)\n"));
        assert_eq!(queries[0].text, "Shelf");
        assert_eq!(queries[1].text, "Shelf");
        assert_eq!(queries[2].text, "Shelf");
    }

    #[test]
    fn long_queries_are_trimmed() {
        let long = "x".repeat(MAX_QUERY_CHARS + 50);
        let section = format!("### 1. Shelf (Single-article Idea)\n\nPitch: {long}\n");
        let queries = build_queries(&idea(&section));
        assert_eq!(queries[1].text.chars().count(), MAX_QUERY_CHARS);
    }
}