//! Heading-aware chunks. A block that would overflow the token budget flushes
//! the current chunk and may keep the previous piece as overlap. A paragraph
//! longer than that budget splits on sentences, then on characters, and a
//! sentence that is still too long is packed by words.

use crate::parse::ProseBlock;
use crate::settings::ChunkingSettings;

#[derive(Clone, Debug)]
pub struct Chunk {
    pub position: usize,
    pub heading_path: String,
    pub text: String,
    pub token_count: usize,
}

pub fn chunk_prose(
    blocks: &[ProseBlock],
    settings: &ChunkingSettings,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<Chunk> {
    let budget = settings.target_tokens.max(1) as usize;
    let max_tokens = settings.max_tokens.max(1) as usize;
    let min_tokens = settings.min_tokens.max(0) as usize;
    let overlap_tokens = settings.overlap_tokens.max(0) as usize;
    let target_tokens = budget;
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for block in blocks {
        if block.kind == "heading" {
            if !groups.iter().any(|(path, _)| path == &block.heading_path) {
                groups.push((block.heading_path.clone(), Vec::new()));
            }
            continue;
        }
        if block.kind != "prose" {
            continue;
        }
        if let Some((_, items)) = groups.iter_mut().find(|(path, _)| path == &block.heading_path) {
            items.push(block.text.clone());
        } else {
            groups.push((block.heading_path.clone(), vec![block.text.clone()]));
        }
    }
    let mut chunks = Vec::new();
    for (heading_path, texts) in groups {
        let heading_tokens = if heading_path.is_empty() {
            0
        } else {
            count_tokens(&heading_path)
        };
        let effective = 10.max(budget.min(max_tokens.saturating_sub(heading_tokens)));
        let mut current: Vec<String> = Vec::new();
        let mut current_tokens = 0usize;
        for piece in split_oversized(
            &texts,
            effective,
            target_tokens,
            overlap_tokens,
            count_tokens,
        ) {
            let tokens = count_tokens(&piece);
            if !current.is_empty() && current_tokens + tokens > effective {
                chunks.push(make_chunk(&heading_path, &current, chunks.len(), count_tokens));
                let kept = kept_overlap(&current, tokens, effective, overlap_tokens, count_tokens);
                current_tokens = kept.1;
                current = kept.0;
            }
            current_tokens += tokens;
            current.push(piece);
        }
        if !current.is_empty() {
            chunks.push(make_chunk(&heading_path, &current, chunks.len(), count_tokens));
        }
    }
    let mut kept: Vec<Chunk> = chunks
        .into_iter()
        .filter(|chunk| chunk.token_count >= min_tokens)
        .collect();
    for (index, chunk) in kept.iter_mut().enumerate() {
        chunk.position = index;
    }
    kept
}

const SEPARATORS: &[&str] = &["\n\n", "\n", ". ", " ", ""];

fn split_oversized(
    texts: &[String],
    budget: usize,
    target_tokens: usize,
    overlap_tokens: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let mut pieces = Vec::new();
    for text in texts {
        if count_tokens(text) <= budget {
            pieces.push(text.clone());
            continue;
        }
        pieces.extend(sentence_groups(
            text,
            budget,
            target_tokens,
            overlap_tokens,
            count_tokens,
        ));
    }
    pieces
}

fn sentence_groups(
    text: &str,
    budget: usize,
    target_tokens: usize,
    overlap_tokens: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let mut groups = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut current_tokens = 0usize;
    for sentence in split_sentences(text) {
        for piece in split_to_budget(&sentence, budget, target_tokens, count_tokens) {
            let tokens = count_tokens(&piece);
            if !current.is_empty() && current_tokens + tokens > budget {
                groups.push(current.join(" "));
                let kept = kept_overlap(&current, tokens, budget, overlap_tokens, count_tokens);
                current_tokens = kept.1;
                current = kept.0;
            }
            current.push(piece);
            current_tokens += tokens;
        }
    }
    if !current.is_empty() {
        groups.push(current.join(" "));
    }
    groups
}

fn kept_overlap(
    current: &[String],
    next_tokens: usize,
    budget: usize,
    overlap_tokens: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> (Vec<String>, usize) {
    let Some(last) = current.last() else {
        return (Vec::new(), 0);
    };
    let last_tokens = count_tokens(last);
    if last_tokens > overlap_tokens || last_tokens + next_tokens > budget {
        return (Vec::new(), 0);
    }
    (vec![last.clone()], last_tokens)
}

fn split_to_budget(
    text: &str,
    budget: usize,
    target_tokens: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if count_tokens(text) <= budget {
        return vec![text.to_string()];
    }
    let chunk_size = 1.max(target_tokens.min(budget));
    let mut fitted = Vec::new();
    for piece in recursive_split(text, chunk_size, count_tokens) {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        if count_tokens(piece) <= budget {
            fitted.push(piece.to_string());
        } else {
            fitted.extend(split_words(piece, budget, count_tokens));
        }
    }
    if fitted.is_empty() {
        vec![text.to_string()]
    } else {
        fitted
    }
}

fn split_words(
    text: &str,
    budget: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut groups = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for word in words {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            let mut joined = current.join(" ");
            joined.push(' ');
            joined.push_str(word);
            joined
        };
        if !current.is_empty() && count_tokens(&candidate) > budget {
            groups.push(current.join(" "));
            current = vec![word];
        } else {
            current.push(word);
        }
    }
    if !current.is_empty() {
        groups.push(current.join(" "));
    }
    groups
}

fn recursive_split(
    text: &str,
    chunk_size: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    split_with_separators(text, SEPARATORS, chunk_size, count_tokens)
}

fn split_with_separators(
    text: &str,
    separators: &[&str],
    chunk_size: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let (separator, rest) = choose_separator(text, separators);
    let mut final_chunks = Vec::new();
    let mut good = Vec::new();
    for split in split_keep(text, separator) {
        if count_tokens(&split) < chunk_size {
            good.push(split);
            continue;
        }
        if !good.is_empty() {
            final_chunks.extend(merge_splits(&good, chunk_size, count_tokens));
            good.clear();
        }
        if rest.is_empty() {
            final_chunks.push(split);
        } else {
            final_chunks.extend(split_with_separators(&split, rest, chunk_size, count_tokens));
        }
    }
    if !good.is_empty() {
        final_chunks.extend(merge_splits(&good, chunk_size, count_tokens));
    }
    final_chunks
}

fn choose_separator<'a>(text: &str, separators: &'a [&str]) -> (&'a str, &'a [&'a str]) {
    for (index, separator) in separators.iter().enumerate() {
        if separator.is_empty() || text.contains(separator) {
            return (*separator, &separators[index + 1..]);
        }
    }
    ("", &[])
}

fn split_keep(text: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        return text.chars().map(|ch| ch.to_string()).collect();
    }
    let mut raw = Vec::new();
    let mut rest = text;
    loop {
        if let Some(index) = rest.find(separator) {
            raw.push(rest[..index].to_string());
            raw.push(separator.to_string());
            rest = &rest[index + separator.len()..];
        } else {
            raw.push(rest.to_string());
            break;
        }
    }
    if raw.is_empty() {
        return Vec::new();
    }
    let mut paired = Vec::new();
    let mut index = 1;
    while index + 1 < raw.len() {
        paired.push(format!("{}{}", raw[index], raw[index + 1]));
        index += 2;
    }
    if raw.len() % 2 == 0 {
        paired.push(raw[raw.len() - 1].clone());
    }
    let mut splits = vec![raw[0].clone()];
    splits.extend(paired);
    splits.into_iter().filter(|part| !part.is_empty()).collect()
}

fn merge_splits(
    splits: &[String],
    chunk_size: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let mut docs = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut total = 0usize;
    for split in splits {
        let len = count_tokens(split);
        if !current.is_empty() && total + len > chunk_size {
            docs.push(current.concat());
            current.clear();
            total = 0;
        }
        current.push(split.clone());
        total += len;
    }
    if !current.is_empty() {
        docs.push(current.concat());
    }
    docs
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut start = 0;
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if matches!(chars[index], '.' | '!' | '?') {
            let mut end = index + 1;
            while end < chars.len() && chars[end].is_whitespace() {
                end += 1;
            }
            if end > index + 1 || end == chars.len() {
                let sentence: String = chars[start..end].iter().collect();
                let sentence = sentence.trim().to_string();
                if !sentence.is_empty() {
                    sentences.push(sentence);
                }
                start = end;
                index = end;
                continue;
            }
        }
        index += 1;
    }
    if start < chars.len() {
        let sentence: String = chars[start..].iter().collect();
        let sentence = sentence.trim().to_string();
        if !sentence.is_empty() {
            sentences.push(sentence);
        }
    }
    if sentences.is_empty() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            sentences.push(trimmed.to_string());
        }
    }
    sentences
}

fn make_chunk(
    heading_path: &str,
    parts: &[String],
    position: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Chunk {
    let text = parts.join(" ");
    Chunk {
        position,
        heading_path: heading_path.to_string(),
        token_count: count_tokens(&text),
        text,
    }
}

pub fn whitespace_tokens(text: &str) -> usize {
    text.split_whitespace().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(target: i64, overlap: i64, max_tokens: i64, min_tokens: i64) -> ChunkingSettings {
        ChunkingSettings {
            target_tokens: target,
            overlap_tokens: overlap,
            max_tokens,
            min_tokens,
        }
    }

    fn section(heading: &str, text: &str) -> Vec<ProseBlock> {
        vec![
            ProseBlock {
                heading_path: heading.to_string(),
                text: heading.to_string(),
                raw_line: String::new(),
                kind: "heading".to_string(),
            },
            ProseBlock {
                heading_path: heading.to_string(),
                text: text.to_string(),
                raw_line: String::new(),
                kind: "prose".to_string(),
            },
        ]
    }

    #[test]
    fn an_oversized_sentence_stays_within_the_token_budget() {
        let sentence = (0..600)
            .map(|index| format!("token{index}"))
            .collect::<Vec<_>>()
            .join(" ")
            + ".";
        let chunking = settings(190, 30, 256, 20);
        let chunks = chunk_prose(&section("Big", &sentence), &chunking, &mut whitespace_tokens);
        assert!(!chunks.is_empty());
        for chunk in &chunks {
            assert!(chunk.token_count + 1 <= chunking.max_tokens as usize);
        }
    }

    #[test]
    fn sentence_groups_keep_a_short_overlap() {
        let sentences = (0..30)
            .map(|index| format!("Sentence number {index} ends here."))
            .collect::<Vec<_>>()
            .join(" ");
        let chunking = settings(40, 10, 60, 20);
        let chunks = chunk_prose(&section("Big", &sentences), &chunking, &mut whitespace_tokens);
        assert!(chunks.len() >= 2);
        let tail: std::collections::BTreeSet<_> = chunks[0]
            .text
            .split_whitespace()
            .rev()
            .take(chunking.overlap_tokens as usize)
            .collect();
        let head: std::collections::BTreeSet<_> = chunks[1]
            .text
            .split_whitespace()
            .take(chunking.overlap_tokens as usize + 8)
            .collect();
        assert!(tail.intersection(&head).count() >= 3);
        for chunk in &chunks {
            assert!(chunk.token_count <= chunking.max_tokens as usize);
        }
    }

    #[test]
    fn overlap_does_not_push_a_chunk_past_the_budget() {
        let first = (0..15)
            .map(|index| format!("one{index}"))
            .collect::<Vec<_>>()
            .join(" ")
            + ".";
        let second = (0..15)
            .map(|index| format!("two{index}"))
            .collect::<Vec<_>>()
            .join(" ")
            + ".";
        let third = (0..40)
            .map(|index| format!("three{index}"))
            .collect::<Vec<_>>()
            .join(" ")
            + ".";
        let chunking = settings(50, 20, 55, 5);
        let chunks = chunk_prose(
            &section("Big", &format!("{first} {second} {third}")),
            &chunking,
            &mut whitespace_tokens,
        );
        assert!(!chunks.is_empty());
        for chunk in &chunks {
            assert!(chunk.token_count + 1 <= chunking.max_tokens as usize);
        }
    }
}
