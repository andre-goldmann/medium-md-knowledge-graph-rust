//! Heading-aware chunks. A block that would overflow the token budget flushes
//! the current chunk and may keep the previous piece as overlap.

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
        for piece in split_oversized(&texts, effective, count_tokens) {
            let tokens = count_tokens(&piece);
            if !current.is_empty() && current_tokens + tokens > effective {
                chunks.push(make_chunk(&heading_path, &current, chunks.len(), count_tokens));
                let last_tokens = count_tokens(current.last().unwrap());
                if last_tokens <= overlap_tokens && last_tokens + tokens <= effective {
                    let last = current.last().unwrap().clone();
                    current = vec![last];
                    current_tokens = last_tokens;
                } else {
                    current.clear();
                    current_tokens = 0;
                }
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

fn split_oversized(
    texts: &[String],
    budget: usize,
    count_tokens: &mut dyn FnMut(&str) -> usize,
) -> Vec<String> {
    let mut pieces = Vec::new();
    for text in texts {
        if count_tokens(text) <= budget {
            pieces.push(text.clone());
            continue;
        }
        let mut current: Vec<String> = Vec::new();
        let mut current_tokens = 0usize;
        for part in split_sentences(text) {
            let tokens = count_tokens(&part);
            if !current.is_empty() && current_tokens + tokens > budget {
                pieces.push(current.join(" "));
                current.clear();
                current_tokens = 0;
            }
            current_tokens += tokens;
            current.push(part);
        }
        if !current.is_empty() {
            pieces.push(current.join(" "));
        }
    }
    pieces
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
    let text = parts.join("\n\n");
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
