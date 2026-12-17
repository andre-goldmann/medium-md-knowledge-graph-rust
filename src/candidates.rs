//! Regex noun-phrase Candidates.
//!
//! spaCy is not part of this rewrite. Candidates are the deterministic
//! phrases the Python pipeline already extracts when no parser is loaded:
//! up to four words, with stop words trimmed from either end. A Candidate
//! is not a Concept and never qualifies a Combination.

use std::collections::BTreeSet;

use regex::Regex;

const MIN_CANDIDATE_CHARS: usize = 5;
const MAX_PHRASE_WORDS: usize = 4;

/// A compact English stop list covering the edges the phrase trimmer sees.
/// The full scikit-learn list can replace this without changing the shape.
const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "of", "to", "in", "on", "for", "with", "from", "by", "as", "at",
    "is", "are", "was", "were", "be", "been", "being", "this", "that", "these", "those", "it",
    "its", "we", "our", "you", "your", "they", "their", "i", "my", "not", "but", "if", "into",
    "over", "about", "than", "then", "so", "just", "also", "can", "will", "how", "what", "when",
    "where", "who", "which", "one", "all", "any", "some", "more", "most", "other", "such", "no",
    "nor",
];

fn stop_set() -> BTreeSet<&'static str> {
    STOP_WORDS.iter().copied().collect()
}

pub fn noun_phrases(text: &str) -> Vec<String> {
    let pattern = Regex::new(r"[A-Za-z][A-Za-z\-']*(?:[ \t]+[A-Za-z][A-Za-z\-']*){0,3}")
        .expect("phrase pattern");
    let word = Regex::new(r"[A-Za-z][A-Za-z\-']*").expect("word pattern");
    let stops = stop_set();
    let mut phrases = Vec::new();
    for hit in pattern.find_iter(text) {
        let words: Vec<&str> = word
            .find_iter(hit.as_str())
            .map(|item| item.as_str())
            .collect();
        let words = trim_stop_edges(&words, &stops);
        if words.is_empty() || words.len() > MAX_PHRASE_WORDS {
            continue;
        }
        let phrase = words.join(" ");
        if phrase.replace(' ', "").chars().count() < MIN_CANDIDATE_CHARS {
            continue;
        }
        phrases.push(phrase);
    }
    phrases
}

fn is_stop(word: &str, stops: &BTreeSet<&str>) -> bool {
    let lower = word.to_ascii_lowercase();
    stops.contains(lower.as_str())
}

fn trim_stop_edges<'a>(words: &[&'a str], stops: &BTreeSet<&str>) -> Vec<&'a str> {
    let mut start = 0;
    let mut end = words.len();
    while start < end && is_stop(words[start], stops) {
        start += 1;
    }
    while end > start && is_stop(words[end - 1], stops) {
        end -= 1;
    }
    words[start..end].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_drop_stop_words_at_the_edges() {
        let phrases = noun_phrases("The token budget of the local model stays small.");
        assert!(phrases.iter().any(|phrase| phrase == "token budget"));
        assert!(phrases.iter().all(|phrase| !phrase.starts_with("The ")));
    }
}
