//! Deterministic vocabulary matching over cleaned prose.
//!
//! Every approved Concept is a tolerant surface-form regex. Hyphen and space
//! are interchangeable. A multi-word form whose last word ends in `s` also
//! matches that word with one `s` removed, so `AI Agents` matches `AI Agent`
//! (ADR 0002). A one-word form such as `Kubernetes` stays whole. Matching is
//! longest-first and non-overlapping, and a match never starts or ends inside
//! a word, a hyphenated compound, a URL path, or a file path.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use fancy_regex::Regex;
use serde::Deserialize;

const WORD_START: &str = r"(?<![\w\-/.])";
const WORD_END: &str = r"(?![\w]|-(?=\w))";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConceptSpec {
    pub name: String,
    pub category: String,
    pub aliases: Vec<String>,
    pub case_sensitive: bool,
}

#[derive(Clone, Debug)]
pub struct ConceptMatcher {
    pub concept: String,
    pub pattern_text: String,
    pub pattern: Regex,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConceptMention {
    pub start: usize,
    pub end: usize,
    pub concept: String,
    pub surface: String,
}

/// The regex body Python's `form_regex` compiles, without the ignore-case flag.
pub fn form_regex(form: &str) -> String {
    let mut parts: Vec<String> = form
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    let mut trailing = String::new();
    if parts.len() > 1 {
        if let Some(last) = parts.last_mut() {
            let chars: Vec<char> = last.chars().collect();
            if chars.len() > 1 {
                let end = *chars.last().unwrap();
                if end == 's' || end == 'S' {
                    trailing.push(end);
                    last.pop();
                }
            }
        }
    }
    let body = parts
        .iter()
        .map(|part| regex::escape(part))
        .collect::<Vec<_>>()
        .join(r"[\s\-]?");
    let ends_with_letter = form.chars().last().is_some_and(|c| c.is_ascii_alphabetic());
    let suffix = if ends_with_letter {
        let plural = if trailing.is_empty() {
            "(?:s|es)?".to_string()
        } else {
            format!("(?:{}|es)?", regex::escape(&trailing))
        };
        format!("{plural}(?:['’]s)?")
    } else {
        "(?:['’]s)?".to_string()
    };
    format!("{WORD_START}{body}{suffix}{WORD_END}")
}

pub fn build_matchers(vocabulary: &[ConceptSpec]) -> Result<Vec<ConceptMatcher>, String> {
    let mut matchers = Vec::new();
    for spec in vocabulary {
        let mut surfaces = vec![spec
            .name
            .split(" (")
            .next()
            .unwrap_or(&spec.name)
            .to_string()];
        surfaces.extend(spec.aliases.iter().cloned());
        let mut seen = BTreeSet::new();
        for form in surfaces {
            let form = form.trim().to_string();
            if form.is_empty() || !seen.insert(form.to_lowercase()) {
                continue;
            }
            let pattern_text = form_regex(&form);
            let compiled = if spec.case_sensitive {
                pattern_text.clone()
            } else {
                format!("(?i){pattern_text}")
            };
            let pattern = Regex::new(&compiled).map_err(|err| {
                format!("concept '{}': failed to compile '{form}': {err}", spec.name)
            })?;
            matchers.push(ConceptMatcher {
                concept: spec.name.clone(),
                pattern_text,
                pattern,
            });
        }
    }
    // Python sorts by `(-len(pattern.pattern), concept)` and the sort is stable.
    // The ignore-case flag is not part of `pattern.pattern`.
    let mut indexed: Vec<(usize, ConceptMatcher)> = matchers.into_iter().enumerate().collect();
    indexed.sort_by(|a, b| {
        b.1.pattern_text
            .len()
            .cmp(&a.1.pattern_text.len())
            .then_with(|| a.1.concept.cmp(&b.1.concept))
            .then_with(|| a.0.cmp(&b.0))
    });
    Ok(indexed.into_iter().map(|(_, matcher)| matcher).collect())
}

pub fn find_mentions(
    text: &str,
    matchers: &[ConceptMatcher],
) -> Result<Vec<ConceptMention>, String> {
    let mut occupied: Vec<(usize, usize)> = Vec::new();
    let mut mentions = Vec::new();
    for matcher in matchers {
        let mut pos = 0;
        while pos <= text.len() {
            let found = matcher
                .pattern
                .find_from_pos(text, pos)
                .map_err(|err| format!("match '{}': {err}", matcher.concept))?;
            let Some(hit) = found else {
                break;
            };
            let span = (hit.start(), hit.end());
            let overlaps = occupied
                .iter()
                .any(|&(start, end)| start < span.1 && span.0 < end);
            if !overlaps {
                occupied.push(span);
                mentions.push(ConceptMention {
                    start: span.0,
                    end: span.1,
                    concept: matcher.concept.clone(),
                    surface: hit.as_str().to_string(),
                });
            }
            pos = if span.1 == span.0 { span.1 + 1 } else { span.1 };
            if pos > text.len() {
                break;
            }
        }
    }
    mentions.sort_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)));
    Ok(mentions)
}

/// Canonical names mentioned in `text`, using the merged vocabulary.
pub fn mentioned_concepts(
    text: &str,
    vocabulary: &[ConceptSpec],
) -> Result<BTreeSet<String>, String> {
    let matchers = build_matchers(vocabulary)?;
    let mentions = find_mentions(text, &matchers)?;
    Ok(mentions
        .into_iter()
        .map(|mention| mention.concept)
        .collect())
}

/// Map every normalized name and alias to the canonical name.
///
/// A typed filter such as `AI Agent` does not hit the Concept `AI Agents`:
/// the trailing singular is a text match, not an extra name or alias.
pub fn build_alias_index(vocabulary: &[ConceptSpec]) -> std::collections::BTreeMap<String, String> {
    let mut index = std::collections::BTreeMap::new();
    for spec in vocabulary {
        index.insert(normalize_label(&spec.name), spec.name.clone());
        for alias in &spec.aliases {
            index.insert(normalize_label(alias), spec.name.clone());
        }
    }
    index
}

pub fn normalize_label(text: &str) -> String {
    let mut lowered = text.trim().to_lowercase();
    lowered = lowered.replace(['-', '_'], " ");
    lowered.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn resolve_name_or_alias(word: &str, vocabulary: &[ConceptSpec]) -> Option<String> {
    build_alias_index(vocabulary)
        .get(&normalize_label(word))
        .cloned()
}

#[derive(Debug, Deserialize)]
struct VocabFile {
    #[serde(default)]
    concepts: Vec<VocabEntry>,
}

#[derive(Debug, Deserialize)]
struct VocabEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    cs: bool,
    #[serde(default)]
    case_sensitive: bool,
}

fn load_vocabulary(path: &Path) -> Result<Vec<ConceptSpec>, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read vocabulary '{}': {err}", path.display()))?;
    let file: VocabFile = serde_yaml::from_str(&text)
        .map_err(|err| format!("failed to parse vocabulary '{}': {err}", path.display()))?;
    Ok(file
        .concepts
        .into_iter()
        .filter_map(|entry| {
            let name = entry.name.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let aliases = entry
                .aliases
                .into_iter()
                .map(|alias| alias.trim().to_string())
                .filter(|alias| !alias.is_empty())
                .collect();
            Some(ConceptSpec {
                name,
                category: {
                    let category = entry.category.trim();
                    if category.is_empty() {
                        "concept".to_string()
                    } else {
                        category.to_string()
                    }
                },
                aliases,
                case_sensitive: entry.cs || entry.case_sensitive,
            })
        })
        .collect())
}

/// Approved vocabulary first. It wins on a name clash with the corpus list.
pub fn load_merged_vocabulary(
    approved_path: &Path,
    corpus_path: Option<&Path>,
) -> Result<Vec<ConceptSpec>, String> {
    let mut merged: Vec<ConceptSpec> = Vec::new();
    let mut seen = BTreeSet::new();
    for spec in load_vocabulary(approved_path)? {
        seen.insert(spec.name.to_lowercase());
        merged.push(spec);
    }
    if let Some(path) = corpus_path {
        if path.exists() {
            for spec in load_vocabulary(path)? {
                if seen.insert(spec.name.to_lowercase()) {
                    merged.push(spec);
                }
            }
        }
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, aliases: &[&str], case_sensitive: bool) -> ConceptSpec {
        ConceptSpec {
            name: name.to_string(),
            category: "technology".into(),
            aliases: aliases.iter().map(|alias| (*alias).to_string()).collect(),
            case_sensitive,
        }
    }

    #[test]
    fn form_regex_matches_python() {
        assert_eq!(
            form_regex("AI Agents"),
            r"(?<![\w\-/.])AI[\s\-]?Agent(?:s|es)?(?:['’]s)?(?![\w]|-(?=\w))"
        );
        assert_eq!(
            form_regex("Kubernetes"),
            r"(?<![\w\-/.])Kubernetes(?:s|es)?(?:['’]s)?(?![\w]|-(?=\w))"
        );
        assert_eq!(
            form_regex("Claude Opus 5.5"),
            r"(?<![\w\-/.])Claude[\s\-]?Opus[\s\-]?5\.5(?:['’]s)?(?![\w]|-(?=\w))"
        );
        assert_eq!(
            form_regex("Microservices"),
            r"(?<![\w\-/.])Microservices(?:s|es)?(?:['’]s)?(?![\w]|-(?=\w))"
        );
    }

    #[test]
    fn trailing_singular_of_a_multi_word_concept() {
        let vocab = vec![
            spec("AI Agents", &[], false),
            spec("Kubernetes", &[], false),
            spec("AI", &[], false),
        ];
        let hits = |text: &str| mentioned_concepts(text, &vocab).unwrap();

        assert!(hits("A Personal AI Agent keeps the notes.").contains("AI Agents"));
        assert!(hits("Teams ship AI-Agents for support.").contains("AI Agents"));
        assert!(hits("The AI Agent's memory stays local.").contains("AI Agents"));
        assert!(hits("AI agents share one history.").contains("AI Agents"));
        assert!(!hits("We asked an agent once and stopped.").contains("AI Agents"));
        assert!(!hits("Kubernetes runs the cluster.").contains("AI Agents"));
        assert!(!hits("Kubernete is not a platform.").contains("Kubernetes"));
        assert!(hits("Kubernetes runs the cluster.").contains("Kubernetes"));
        assert!(!hits("The XAI Agents club meets on Fridays.").contains("AI Agents"));
        assert!(
            !hits("See https://example.com/ai-agents/docs and open notes/ai-agents.md later.")
                .contains("AI Agents")
        );
        assert!(!hits("angular-frontend-patterns").contains("AI"));
    }

    #[test]
    fn typed_singular_is_not_a_name_or_alias() {
        let vocab = vec![
            spec("AI Agents", &[], false),
            spec("Kubernetes", &["K8s"], false),
        ];
        assert_eq!(
            resolve_name_or_alias("AI agents", &vocab).as_deref(),
            Some("AI Agents")
        );
        assert_eq!(resolve_name_or_alias("AI Agent", &vocab), None);
        assert_eq!(
            resolve_name_or_alias("k8s", &vocab).as_deref(),
            Some("Kubernetes")
        );
    }

    #[test]
    fn case_sensitive_concept_keeps_its_spelling() {
        let vocab = vec![spec("Cargo", &[], true)];
        let hits =
            mentioned_concepts("Cargo builds the crate. The cargo hold is full.", &vocab).unwrap();
        assert_eq!(
            hits.iter().cloned().collect::<Vec<_>>(),
            vec!["Cargo".to_string()]
        );
    }
}
