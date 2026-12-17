---
status: accepted
---

# MiniLM runs in-process

Candidate discovery in the paragraph below is superseded by ADR 0004. The embedding decision stands.

The Rust graph keeps the Python relationship rules, including chunk cosine similarity from `sentence-transformers/all-MiniLM-L6-v2`. Those vectors are computed inside the Rust process. The connection-validity suite stays the gate for whether the graph is faithful.

Calling the Python package for embeddings would leave the rewrite depending on the tree it is meant to replace. A different embedding model would move the calibrated thresholds.

The first ported slice is the pure graph logic and `knowledge verify` against a database this pipeline already wrote. The in-process encoder is the embedding stage of `knowledge run`, not a second model.
