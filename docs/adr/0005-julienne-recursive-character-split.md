---
status: accepted
---

# Oversized sentences are split by julienne

The Python chunker packs prose up to the token budget, then splits a sentence that is still too long with LangChain's `RecursiveCharacterTextSplitter`. The separators are a blank line, a newline, `". "`, a space, and finally characters. The length function is the MiniLM WordPiece count with special tokens off, and the inner split has no overlap.

The Rust chunker uses `julienne`'s port of that splitter for the same cut, with the same separators and the same token count. Heading groups and the 30-token overlap stay in this crate, as they do in the Python chunker. The published `tokenizer.json` pads and truncates every encode to 128 tokens; the counter used for chunk length disables both, so a short line is not stored as a full chunk.

A hand-rolled recursive split was rejected because its merge did not follow LangChain's split-and-merge, and the padded token count kept every line in its own chunk.

## Considered options

- A hand-rolled recursive split. Its merge did not follow LangChain's split-and-merge.
- The published tokenizer's padded 128-token count. A short line would be stored as a full chunk.
- Overlap on the inner julienne split. The Python chunker keeps that inner split at zero overlap.

## Consequences

- An oversized sentence is split on a blank line, a newline, `". "`, a space, and finally characters.
- Chunk length is the MiniLM WordPiece count with padding and truncation off.
- Heading groups and the 30-token overlap stay outside that inner split.
