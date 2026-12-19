---
status: accepted
---

# Candidates come from spacy-rs, not from the regex fallback

The Python pipeline keeps spaCy. The Rust pipeline now runs the same `en_core_web_sm` 3.8.0 weights through `spacy-rs`, which is a pure-Rust port of that model: no Python process and no ONNX runtime. Noun-phrase Candidates are the model's English noun chunks, ranked with the same smoothed TF-IDF score. Named entities use the same accepted labels as the Python extractor, and the controlled vocabulary is an EntityRuler placed before the statistical recognizer.

The regex phrase fallback remains available for tests that do not load the model. It is no longer what `knowledge run` stores. ADR 0003 still holds for in-process MiniLM embeddings. A stemmer or a different tagger was rejected because those phrases would not be the phrases the Python graph already stores.

## Considered options

- Keeping the regex phrase fallback as what `knowledge run` stores. Those phrases would not be the Python extractor's noun chunks.
- A stemmer or a different tagger. The stored phrases would not match the Python graph.
- Running spaCy in a Python process. The rewrite would keep a Python runtime for Candidate discovery.

## Consequences

- `knowledge run` loads `en_core_web_sm` 3.8.0 through `spacy-rs`. The first run unpacks that model into `models/`.
- The regex phrase fallback stays available for tests that do not load the model.
- After each run, a Candidate with no remaining mention is deleted. A Concept page for that Candidate then disappears.
