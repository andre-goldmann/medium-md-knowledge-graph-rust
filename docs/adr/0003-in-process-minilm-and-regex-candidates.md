---
status: accepted
---

# MiniLM runs in-process and candidates are regex phrases

The Rust graph keeps the Python relationship rules, including chunk cosine similarity from `sentence-transformers/all-MiniLM-L6-v2`. Those vectors are computed inside the Rust process. Noun-phrase Candidates no longer come from spaCy. They come from the same deterministic regex phrase fallback the Python pipeline already uses when no parser is loaded. The connection-validity suite stays the gate for whether the graph is faithful.

Calling the Python package for embeddings would leave the rewrite depending on the tree it is meant to replace. A different embedding model would move the calibrated thresholds. A stemmer or a statistical tagger would change which phrases become Candidates and which single-word names stay exact.

The first ported slice is the pure graph logic and `knowledge verify` against a database this pipeline already wrote. The in-process encoder is the embedding stage of `knowledge run`, not a second model.
