//! Reading the current Idea report: the published headings under the Ideas
//! heading, each with the section as the report writes it, and the names
//! under Dropped Ideas.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdeaKind {
    SingleArticle,
    Combination,
}

impl IdeaKind {
    pub fn label(&self) -> &'static str {
        match self {
            IdeaKind::SingleArticle => "Single-article Idea",
            IdeaKind::Combination => "Combination",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportIdea {
    pub name: String,
    pub kind: IdeaKind,
    /// The Idea as written in the report: the heading line and every line
    /// of its section, up to the next heading.
    pub section: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedReport {
    pub ideas: Vec<ReportIdea>,
    pub dropped_names: Vec<String>,
}

const IDEAS_HEADING: &str = "Ideas";
const DROPPED_HEADING: &str = "Dropped Ideas";
const SINGLE_LABEL: &str = " (Single-article Idea)";
const COMBINATION_LABEL: &str = " (Combination)";

pub fn parse_report(text: &str) -> ParsedReport {
    let mut report = ParsedReport::default();
    let mut section = Section::Other;
    let mut current: Option<usize> = None;
    let mut current_lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            finish_current(&mut current, &mut current_lines, &mut report);
            section = match heading.trim() {
                IDEAS_HEADING => Section::Ideas,
                DROPPED_HEADING => Section::Dropped,
                _ => Section::Other,
            };
            continue;
        }
        if line.starts_with("### ") {
            finish_current(&mut current, &mut current_lines, &mut report);
            if section == Section::Ideas {
                if let Some((name, kind)) = parse_idea_heading(line) {
                    current = Some(report.ideas.len());
                    report.ideas.push(ReportIdea {
                        name,
                        kind,
                        section: String::new(),
                    });
                    current_lines.push(line.to_string());
                }
            }
            continue;
        }
        match section {
            Section::Ideas => {
                if current.is_some() {
                    current_lines.push(line.to_string());
                }
            }
            Section::Dropped => {
                if let Some(name) = parse_dropped_name(line) {
                    report.dropped_names.push(name);
                }
            }
            Section::Other => {}
        }
    }
    finish_current(&mut current, &mut current_lines, &mut report);
    report
}

#[derive(PartialEq)]
enum Section {
    Ideas,
    Dropped,
    Other,
}

fn finish_current(
    current: &mut Option<usize>,
    lines: &mut Vec<String>,
    report: &mut ParsedReport,
) -> Option<usize> {
    let index = current.take()?;
    if let Some(idea) = report.ideas.get_mut(index) {
        idea.section = trim_section(lines);
    }
    lines.clear();
    Some(index)
}

fn trim_section(lines: &[String]) -> String {
    let joined = lines.join("\n");
    joined.trim_end().to_string()
}

fn parse_idea_heading(line: &str) -> Option<(String, IdeaKind)> {
    let rest = line.strip_prefix("### ")?;
    let rest = strip_heading_number(rest)?;
    if let Some(name) = rest.strip_suffix(SINGLE_LABEL) {
        return Some((name.trim().to_string(), IdeaKind::SingleArticle));
    }
    if let Some(name) = rest.strip_suffix(COMBINATION_LABEL) {
        return Some((name.trim().to_string(), IdeaKind::Combination));
    }
    None
}

fn strip_heading_number(rest: &str) -> Option<&str> {
    let dot = rest.find(". ")?;
    let (digits, tail) = rest.split_at(dot);
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some(&tail[2..])
}

fn parse_dropped_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix("- ")?;
    let colon = rest.find(": ")?;
    let name = &rest[..colon];
    if name.trim().is_empty() {
        return None;
    }
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = "\
# Idea Report
Agent: Grok

## Articles read
- Alpha (`a.md`)
- Beta (`b.md`)

## Ideas
### 1. Shelf (Single-article Idea)

Pitch: A shelf.
Rating: 4/5 — direct

Articles:
- Alpha (`a.md`)

### 2. Pair Tool (Combination)

Pitch: A pair tool.

## Dropped Ideas
- Gone: name already in the Idea history
- Skip: duplicates the Idea 'Shelf' in this run

## Rejected building blocks
- In Shelf: rejected building block 'X'
";

    #[test]
    fn published_headings_and_dropped_names_are_read() {
        let report = parse_report(REPORT);
        assert_eq!(report.ideas.len(), 2);
        assert_eq!(report.ideas[0].name, "Shelf");
        assert_eq!(report.ideas[0].kind, IdeaKind::SingleArticle);
        assert!(report.ideas[0].section.starts_with("### 1. Shelf (Single-article Idea)"));
        assert!(report.ideas[0].section.contains("Pitch: A shelf."));
        assert!(report.ideas[0].section.contains("- Alpha (`a.md`)"));
        assert!(!report.ideas[0].section.contains("Pair Tool"));
        assert_eq!(report.ideas[1].name, "Pair Tool");
        assert_eq!(report.ideas[1].kind, IdeaKind::Combination);
        assert!(report.ideas[1].section.contains("### 2. Pair Tool (Combination)"));
        assert_eq!(
            report.dropped_names,
            vec!["Gone".to_string(), "Skip".to_string()]
        );
    }

    #[test]
    fn a_name_with_parentheses_and_a_long_number_keep_their_shape() {
        let report = parse_report(
            "## Ideas\n### 12. Order Flow Guardian (2) (Combination)\n\nPitch: x\n\n## Dropped Ideas\n- X: reason\n",
        );
        assert_eq!(report.ideas[0].name, "Order Flow Guardian (2)");
        assert_eq!(report.ideas[0].kind, IdeaKind::Combination);
    }

    #[test]
    fn a_report_without_published_ideas_reads_nothing() {
        let report = parse_report("# Idea Report\nAgent: z.ai\n\nNo Articles were found.\n");
        assert!(report.ideas.is_empty());
        assert!(report.dropped_names.is_empty());
        let empty_window = parse_report(
            "# Idea Report\nAgent: z.ai\n\nNo Article was published on or after 01.01.2026.\n\n## Articles outside the window (not sent to the Agent)\n- Old (`old.md`) — publication date unknown\n",
        );
        assert!(empty_window.ideas.is_empty());
    }

    #[test]
    fn plain_subheadings_under_ideas_are_not_idea_headings() {
        let report = parse_report("## Ideas\n### Not an idea\n\n## Dropped Ideas\n- a: b\n");
        assert!(report.ideas.is_empty());
    }
}
