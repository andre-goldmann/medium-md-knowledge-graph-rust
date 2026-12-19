---
status: accepted
---

# MiniLM runs in-process

Candidate discovery in the paragraph below is superseded by ADR 0004. The embedding decision stands.

The Rust graph keeps the Python relationship rules, including chunk cosine similarity from `sentence-transformers/all-MiniLM-L6-v2`. Those vectors are computed inside the Rust process. The connection-validity suite stays the gate for whether the graph is faithful.

Calling the Python package for embeddings would leave the rewrite depending on the tree it is meant to replace. A different embedding model would move the calibrated thresholds.

The first ported slice is the pure graph logic and `knowledge verify` against a database this pipeline already wrote. The in-process encoder is the embedding stage of `knowledge run`, not a second model.

## Considered options

- Calling the Python `sentence-transformers` package. The rewrite would still depend on the tree it is meant to replace.
- A different embedding model. The calibrated similarity thresholds would move.
- Computing vectors outside the Rust process. `knowledge run` would then need a second runtime for the embedding stage.

## Consequences

- `knowledge run` loads `sentence-transformers/all-MiniLM-L6-v2` inside the Rust process.
- The first run downloads those weights into the Hugging Face cache.
- ADR-0004 replaced regex candidate discovery for `knowledge run`. The in-process MiniLM decision stands.
