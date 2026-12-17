//! Candidate ranking for noun phrases.
//!
//! `knowledge run` passes English noun chunks from `spacy-rs`. The regex
//! helper remains for tests and for a pipeline with no parser: up to four
//! words, with stop words trimmed from either end. The stop list is
//! scikit-learn's English list. Accepted phrases occur at least twice,
//! contain no digit, and are not already in the vocabulary. They are ordered
//! by the smoothed TF-IDF mean used by `TfidfVectorizer` (natural log,
//! L2-normalized rows), then by name. A Candidate is not a Concept and never
//! qualifies a Combination.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::vocab;

const MIN_CANDIDATE_CHARS: usize = 5;
const MAX_PHRASE_WORDS: usize = 4;
const MIN_FREQUENCY: i64 = 2;

const STOP_WORDS: &[&str] = &[
    "a",
    "about",
    "above",
    "across",
    "after",
    "afterwards",
    "again",
    "against",
    "all",
    "almost",
    "alone",
    "along",
    "already",
    "also",
    "although",
    "always",
    "am",
    "among",
    "amongst",
    "amoungst",
    "amount",
    "an",
    "and",
    "another",
    "any",
    "anyhow",
    "anyone",
    "anything",
    "anyway",
    "anywhere",
    "are",
    "around",
    "as",
    "at",
    "back",
    "be",
    "became",
    "because",
    "become",
    "becomes",
    "becoming",
    "been",
    "before",
    "beforehand",
    "behind",
    "being",
    "below",
    "beside",
    "besides",
    "between",
    "beyond",
    "bill",
    "both",
    "bottom",
    "but",
    "by",
    "call",
    "can",
    "cannot",
    "cant",
    "co",
    "con",
    "could",
    "couldnt",
    "cry",
    "de",
    "describe",
    "detail",
    "do",
    "done",
    "down",
    "due",
    "during",
    "each",
    "eg",
    "eight",
    "either",
    "eleven",
    "else",
    "elsewhere",
    "empty",
    "enough",
    "etc",
    "even",
    "ever",
    "every",
    "everyone",
    "everything",
    "everywhere",
    "except",
    "few",
    "fifteen",
    "fifty",
    "fill",
    "find",
    "fire",
    "first",
    "five",
    "for",
    "former",
    "formerly",
    "forty",
    "found",
    "four",
    "from",
    "front",
    "full",
    "further",
    "get",
    "give",
    "go",
    "had",
    "has",
    "hasnt",
    "have",
    "he",
    "hence",
    "her",
    "here",
    "hereafter",
    "hereby",
    "herein",
    "hereupon",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "however",
    "hundred",
    "i",
    "ie",
    "if",
    "in",
    "inc",
    "indeed",
    "interest",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "keep",
    "last",
    "latter",
    "latterly",
    "least",
    "less",
    "ltd",
    "made",
    "many",
    "may",
    "me",
    "meanwhile",
    "might",
    "mill",
    "mine",
    "more",
    "moreover",
    "most",
    "mostly",
    "move",
    "much",
    "must",
    "my",
    "myself",
    "name",
    "namely",
    "neither",
    "never",
    "nevertheless",
    "next",
    "nine",
    "no",
    "nobody",
    "none",
    "noone",
    "nor",
    "not",
    "nothing",
    "now",
    "nowhere",
    "of",
    "off",
    "often",
    "on",
    "once",
    "one",
    "only",
    "onto",
    "or",
    "other",
    "others",
    "otherwise",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "part",
    "per",
    "perhaps",
    "please",
    "put",
    "rather",
    "re",
    "same",
    "see",
    "seem",
    "seemed",
    "seeming",
    "seems",
    "serious",
    "several",
    "she",
    "should",
    "show",
    "side",
    "since",
    "sincere",
    "six",
    "sixty",
    "so",
    "some",
    "somehow",
    "someone",
    "something",
    "sometime",
    "sometimes",
    "somewhere",
    "still",
    "such",
    "system",
    "take",
    "ten",
    "than",
    "that",
    "the",
    "their",
    "them",
    "themselves",
    "then",
    "thence",
    "there",
    "thereafter",
    "thereby",
    "therefore",
    "therein",
    "thereupon",
    "these",
    "they",
    "thick",
    "thin",
    "third",
    "this",
    "those",
    "though",
    "three",
    "through",
    "throughout",
    "thru",
    "thus",
    "to",
    "together",
    "too",
    "top",
    "toward",
    "towards",
    "twelve",
    "twenty",
    "two",
    "un",
    "under",
    "until",
    "up",
    "upon",
    "us",
    "very",
    "via",
    "was",
    "we",
    "well",
    "were",
    "what",
    "whatever",
    "when",
    "whence",
    "whenever",
    "where",
    "whereafter",
    "whereas",
    "whereby",
    "wherein",
    "whereupon",
    "wherever",
    "whether",
    "which",
    "while",
    "whither",
    "who",
    "whoever",
    "whole",
    "whom",
    "whose",
    "why",
    "will",
    "with",
    "within",
    "without",
    "would",
    "yet",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves"
];

pub struct CandidateHit {
    pub name: String,
    pub frequency: i64,
    pub score: f64,
    pub counts: Vec<(usize, i64)>,
}

pub fn extract_candidate_mentions(
    texts: &[String],
    phrases_per_text: &[Vec<String>],
    alias_index: &BTreeMap<String, String>,
    max_candidates: usize,
) -> Vec<CandidateHit> {
    let mut per_text = Vec::with_capacity(texts.len());
    for index in 0..texts.len() {
        let mut counts: BTreeMap<String, i64> = BTreeMap::new();
        for phrase in phrases_per_text.get(index).map(Vec::as_slice).unwrap_or(&[]) {
            let name = vocab::normalize_label(phrase);
            if name.is_empty() {
                continue;
            }
            *counts.entry(name).or_insert(0) += 1;
        }
        per_text.push(counts);
    }
    let mut totals: BTreeMap<String, i64> = BTreeMap::new();
    for counts in &per_text {
        for (name, count) in counts {
            if alias_index.contains_key(name) {
                continue;
            }
            *totals.entry(name.clone()).or_insert(0) += count;
        }
    }
    totals.retain(|name, count| *count >= MIN_FREQUENCY && !name.chars().any(|ch| ch.is_digit(10)));
    if totals.is_empty() || max_candidates == 0 {
        return Vec::new();
    }
    let Some(means) = tfidf_means(texts) else {
        return Vec::new();
    };
    let mut ranked: Vec<(String, i64, f64)> = totals
        .into_iter()
        .map(|(name, frequency)| {
            let score = name
                .split_whitespace()
                .filter_map(|word| means.get(word).copied())
                .sum();
            (name, frequency, score)
        })
        .collect();
    ranked.sort_by(|left, right| {
        right
            .2
            .partial_cmp(&left.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(left.0.cmp(&right.0))
    });
    ranked.truncate(max_candidates);
    ranked
        .into_iter()
        .map(|(name, frequency, score)| {
            let counts = per_text
                .iter()
                .enumerate()
                .filter_map(|(index, counts)| counts.get(&name).copied().map(|count| (index, count)))
                .collect();
            CandidateHit {
                name,
                frequency,
                score,
                counts,
            }
        })
        .collect()
}

pub(crate) fn strip_markdown(text: &str) -> String {
    let fence = Regex::new(r"(?s)```.*?```").expect("fence");
    let image = Regex::new(r"!\[([^\]]*)\]\([^)]*\)").expect("image");
    let wiki = Regex::new(r"\[\[([^\[\]|#]*)(?:#[^\[\]|]*)?(?:\|([^\[\]]*))?\]\]").expect("wiki");
    let link = Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("link");
    let reference = Regex::new(r"\[([^\]]+)\]\[[^\]]*\]").expect("reference");
    let autolink = Regex::new(r"<https?://[^>]+>").expect("autolink");
    let code = Regex::new(r"`([^`]*)`").expect("code");
    let html = Regex::new(r"</?[a-zA-Z][^>]*>").expect("html");
    let list_marker = Regex::new(r"(?m)^\s*(?:[-*+]|\d+[.)])\s+").expect("list");
    let quote = Regex::new(r"(?m)^\s*>\s?").expect("quote");
    let mut text = fence.replace_all(text, " ").into_owned();
    text = image.replace_all(&text, "$1").into_owned();
    text = wiki
        .replace_all(&text, |caps: &regex::Captures| {
            caps.get(2)
                .map(|item| item.as_str().trim().to_string())
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| " ".to_string())
        })
        .into_owned();
    text = link.replace_all(&text, "$1").into_owned();
    text = reference.replace_all(&text, "$1").into_owned();
    text = autolink.replace_all(&text, " ").into_owned();
    text = code.replace_all(&text, "$1").into_owned();
    text = strip_emphasis(&text);
    text = html.replace_all(&text, " ").into_owned();
    text = list_marker.replace_all(&text, "").into_owned();
    text = quote.replace_all(&text, "").into_owned();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_emphasis(text: &str) -> String {
    let pattern = FancyRegex::new(r"(\*\*\*|\*\*|\*|___|__|_|~~)(.+?)\1").expect("emphasis");
    let mut text = text.to_string();
    while let Some(caps) = pattern.captures(&text).ok().flatten() {
        let whole = caps.get(0).expect("whole emphasis");
        let inner = caps.get(2).expect("emphasis text").as_str().to_string();
        let range = whole.range();
        text.replace_range(range, &inner);
    }
    text
}

pub fn noun_phrases(text: &str) -> Vec<String> {
    let pattern = phrase_pattern();
    let word = word_pattern();
    let stops = stop_set();
    let mut phrases = Vec::new();
    for hit in pattern.find_iter(text) {
        let words: Vec<&str> = word.find_iter(hit.as_str()).map(|item| item.as_str()).collect();
        let words = trim_stop_edges(&words, stops);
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

fn phrase_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"[A-Za-z][A-Za-z\-']*(?:[ \t]+[A-Za-z][A-Za-z\-']*){0,3}").expect("phrase pattern")
    })
}

fn word_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"[A-Za-z][A-Za-z\-']*").expect("word pattern"))
}

fn token_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\b\w{2,}\b").expect("token pattern"))
}

fn stop_set() -> &'static BTreeSet<&'static str> {
    static SET: OnceLock<BTreeSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| STOP_WORDS.iter().copied().collect())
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

fn content_tokens(text: &str) -> Vec<String> {
    let lowered = text.to_lowercase();
    let stops = stop_set();
    token_pattern()
        .find_iter(&lowered)
        .map(|item| item.as_str().to_string())
        .filter(|token| !stops.contains(token.as_str()))
        .collect()
}

fn tfidf_means(texts: &[String]) -> Option<BTreeMap<String, f64>> {
    let docs: Vec<Vec<String>> = texts.iter().map(|text| content_tokens(text)).collect();
    let mut vocab: BTreeMap<String, usize> = BTreeMap::new();
    for doc in &docs {
        for token in doc {
            if !vocab.contains_key(token) {
                let next = vocab.len();
                vocab.insert(token.clone(), next);
            }
        }
    }
    if vocab.is_empty() {
        return None;
    }
    let mut document_frequency = vec![0usize; vocab.len()];
    let mut rows = Vec::with_capacity(docs.len());
    for doc in &docs {
        let mut local: BTreeMap<usize, f64> = BTreeMap::new();
        for token in doc {
            *local.entry(vocab[token]).or_insert(0.0) += 1.0;
        }
        for index in local.keys() {
            document_frequency[*index] += 1;
        }
        rows.push(local);
    }
    let documents = docs.len() as f64;
    let idf: Vec<f64> = document_frequency
        .iter()
        .map(|frequency| ((documents + 1.0) / (*frequency as f64 + 1.0)).ln() + 1.0)
        .collect();
    let mut sums = vec![0.0; vocab.len()];
    for row in &rows {
        let mut squared = 0.0;
        for (index, count) in row {
            let weighted = count * idf[*index];
            squared += weighted * weighted;
        }
        let norm = squared.sqrt();
        if norm == 0.0 {
            continue;
        }
        for (index, count) in row {
            sums[*index] += count * idf[*index] / norm;
        }
    }
    Some(
        vocab
            .into_iter()
            .map(|(term, index)| (term, sums[index] / documents))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrases_of(texts: &[String]) -> Vec<Vec<String>> {
        texts.iter().map(|text| noun_phrases(text)).collect()
    }

    fn aliases() -> BTreeMap<String, String> {
        let mut index = BTreeMap::new();
        index.insert("kafka".to_string(), "Apache Kafka".to_string());
        index
    }

    #[test]
    fn phrases_drop_stop_words_at_the_edges() {
        let phrases = noun_phrases("The token budget of the local model stays small.");
        assert!(phrases.iter().any(|phrase| phrase == "token budget"));
        assert!(phrases.iter().all(|phrase| !phrase.starts_with("The ")));
    }

    #[test]
    fn known_vocabulary_is_not_a_candidate_and_a_repeated_phrase_is_kept() {
        let texts = vec![
            "Kafka handles the event flow.".to_string(),
            "Kafka handles the event flow.".to_string(),
            "The release pipeline ships nightly snapshots.".to_string(),
            "A release pipeline ships nightly snapshots today.".to_string(),
        ];
        let hits = extract_candidate_mentions(&texts, &phrases_of(&texts), &aliases(), 10);
        let names: Vec<_> = hits.iter().map(|hit| hit.name.as_str()).collect();
        assert!(!names.contains(&"kafka"), "{names:?}");
        let release = hits
            .iter()
            .find(|hit| hit.name == "release pipeline ships")
            .unwrap_or_else(|| panic!("{names:?}"));
        assert_eq!(release.frequency, 2);
    }

    #[test]
    fn the_cap_limits_how_many_candidates_are_kept() {
        let line = "alpha beta gamma delta epsilon zeta eta theta".to_string();
        let texts = vec![line.clone(), line];
        let hits = extract_candidate_mentions(&texts, &phrases_of(&texts), &BTreeMap::new(), 2);
        assert!(hits.len() <= 2);
    }

    #[test]
    fn each_chunk_keeps_its_own_count() {
        let texts = vec![
            "The release pipeline ships nightly snapshots.".to_string(),
            "A release pipeline ships nightly snapshots today.".to_string(),
        ];
        let hits = extract_candidate_mentions(&texts, &phrases_of(&texts), &BTreeMap::new(), 10);
        let release = hits.iter().find(|hit| hit.name == "release pipeline ships").unwrap();
        assert_eq!(release.counts, vec![(0, 1), (1, 1)]);
    }

    #[test]
    fn two_identical_documents_score_the_square_root_of_two() {
        let texts = vec!["quarkword zonktopus".to_string(), "quarkword zonktopus".to_string()];
        let hits = extract_candidate_mentions(&texts, &phrases_of(&texts), &BTreeMap::new(), 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "quarkword zonktopus");
        assert!((hits[0].score - std::f64::consts::SQRT_2).abs() < 1e-9);
    }

    #[test]
    fn a_wiki_link_keeps_its_label_and_drops_the_slug() {
        let cleaned = strip_markdown("See [[angular-frontend-patterns|Angular patterns]] and [[bare-slug]].");
        assert!(cleaned.contains("Angular patterns"));
        assert!(!cleaned.contains("bare-slug"));
        assert!(!cleaned.contains("angular-frontend-patterns"));
    }
}
