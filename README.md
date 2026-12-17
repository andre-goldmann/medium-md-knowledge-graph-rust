# Medium Markdown Knowledge Graph (Rust)

Offline-first knowledge graph for Medium articles saved as Markdown. This repository is the Rust port of [medium-md-knowledge-graph](https://github.com/andre-goldmann/medium-md-knowledge-graph).

The Python checkout stays the source of Article files until `knowledge verify` passes the connection-validity benchmark on a graph this pipeline built. Nothing in that checkout is modified from here.

## What this slice does

- Vocabulary matching, including a trailing singular on a multi-word Concept (`AI Agents` matches `AI Agent`; `Kubernetes` stays whole). See `docs/adr/0002-multi-word-concepts-match-a-trailing-singular.md`.
- The ideas publication-date window (`--after`, default 1 January 2026), including a relative day counted back from the arrival email. See `docs/adr/0001-ideas-runs-start-at-a-publication-date.md`.
- Combination evidence: a shared Concept in at most half the run, an explicit link, or semantic similarity at the graph threshold. A Generic concept and a Concept that selected the run do not count.
- Relationship synthesis: `SHARES_CONCEPT`, `SEMANTICALLY_SIMILAR`, `LINKS_TO`, and tiered `RELATED_TO`.
- `knowledge run` builds that graph from `articles/`. `knowledge export` rewrites `concepts/`, `export/related/`, and the Obsidian vault in `vault/` from the database.
- `knowledge verify` scores `fixtures/evals/connection-validity.pairs.jsonl` against a SQLite graph. The read is read-only.

`report`, `search`, `eval`, and `ideas` keep their command names. Their stages are still open. MiniLM is a zero vector in this build, so similarity edges stay empty until a C++ toolchain can link the model. Candidates are regex phrases, not spaCy. See `docs/adr/0003-in-process-minilm-and-regex-candidates.md`.

## Layout

| Path | Role |
| --- | --- |
| `config/` | Settings and the controlled vocabulary |
| `fixtures/evals/` | The committed connection-validity benchmark, outside `articles/` |
| `fixtures/synthetic/` | Small labeled pairs for the verifier test |
| `src/` | The library and the `knowledge` binary |

`articles/`, `data/`, `vault/`, and `local-medium-out/` are gitignored. Article files are copied in only after verify passes.

## Check

```bash
cargo test
cargo run -- run
cargo run -- export
cargo run -- verify --pairs fixtures/synthetic/connection-validity.pairs.jsonl
```

`verify` needs a database at the path in `config/settings.yaml` (`data/knowledge.db`). Without one it stops and asks for `knowledge run`.

This machine has Rust and no gcc. `.cargo/config.toml` points the linker and the C compiler at `tools/zig-cc-gnu`, which calls Zig at `$HOME/.local/zig` (Zig 0.17.1). Install gcc and delete that config file to use the system compiler instead.
