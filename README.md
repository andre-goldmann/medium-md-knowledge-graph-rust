# Medium Markdown Knowledge Graph (Rust)

Offline-first knowledge graph for Medium articles saved as Markdown. This repository is the Rust port of [medium-md-knowledge-graph](https://github.com/andre-goldmann/medium-md-knowledge-graph).

The Python checkout stays the source of Article files until `knowledge verify` passes the connection-validity benchmark on a graph this pipeline built. Nothing in that checkout is modified from here.

## What this slice does

- Vocabulary matching, including a trailing singular on a multi-word Concept (`AI Agents` matches `AI Agent`; `Kubernetes` stays whole). See `docs/adr/0002-multi-word-concepts-match-a-trailing-singular.md`.
- The ideas publication-date window (`--after`, default 1 January 2026), including a relative day counted back from the arrival email. A link-list Article stores an absolute day instead. See `docs/adr/0001-ideas-runs-start-at-a-publication-date.md` and `docs/adr/0007-link-list-stores-an-absolute-publication-day.md`.
- Combination evidence: a shared Concept in at most half the run, an explicit link, or semantic similarity at the graph threshold. A Generic concept and a Concept that selected the run do not count.
- Relationship synthesis: `SHARES_CONCEPT`, `SEMANTICALLY_SIMILAR`, `LINKS_TO`, and tiered `RELATED_TO`.
- `knowledge run` builds that graph from `articles/`. `--force` reprocesses unchanged Articles. `knowledge export` rewrites `concepts/`, `export/related/`, and the Obsidian vault in `vault/` from the database.
- `knowledge report <article>` prints one related-article report. The article argument is an id, a stored path, a unique file stem, or an exact title.
- `knowledge search <query>` runs the FTS index over articles, chunks, and concepts and prints JSON. `--limit` is the maximum hits per category (default 10).
- `knowledge eval --pairs <file>` scores labeled pairs on stored `RELATED_TO` edges: precision, recall, and evidence quality. The default file is `fixtures/evals/labeled-pairs.yaml`.
- `knowledge verify --pairs <file>` scores a connection-validity benchmark against a SQLite graph. The read is read-only. The default file is `fixtures/evals/connection-validity.pairs.jsonl`.
- `knowledge ideas` proposes product Ideas from a current graph. `--agent` is `zai` or `grok` and is required. `--after` keeps Articles published on or after that day (default 1 January 2026). `--concept` is repeatable and restricts the Articles that ground Ideas. `--force` asks the Agent again when nothing is stale. The run refuses when the graph is missing or stale and writes `local-medium-out/`. Each Idea carries a rating from 1 to 5. The run ranks Ideas by that rating and keeps the highest-rated Ideas up to `ideas.max_ideas`. See `docs/adr/0010-ideas-carry-a-rating-used-to-rank-and-cap-a-run.md`.
- `knowledge product-owner` turns one published Idea into a German project description and backlog. Run `knowledge ideas` first: the pass needs the current Idea report. `--agent` is `zai` or `grok` and is required; `--idea` names one heading under that report's Ideas heading — a Single-article Idea or a Combination — matched case-insensitively against exactly one published heading. The pass asks that Agent to classify the live look, then asks that Agent to write the pair to `local-medium-out/analyzed/<slug>/project-description.md` (problem, approach, standing) and `local-medium-out/analyzed/<slug>/backlog.md` (3 epics, 18 stories, stories 1–11 the MVP, each story „Als … möchte ich …, damit …“ with acceptance criteria). It refuses an unknown Agent, a missing Idea report, a dropped name, or a name that is not a published heading (including a name that exists only in Idea history), writes nothing, and does not ask the Agent; it never creates a repository.
- Each written-up Idea is remembered in `local-medium-out/analyzed-ideas.json` by name and standing. A later pass on the same Idea replaces only that pair and updates its one standing; a pass on a different Idea leaves the earlier pair in place. The Agent is shown the analyzed ideas by name and standing only, never another Idea's documents, and cites an overlap when it finds one. The memory can be edited by hand: a reworded standing is what the next pass shows the Agent, and a removed name stays absent while that Idea's pair remains on disk.
- Before the Agent is asked, the live look gathers four parts and hands every find, miss, and note to the writing Agent as evidence: own repositories for the GitHub owner named with `--owner` (default `andre-goldmann`; the own account's private repositories count when the credential can see them, another owner's public repositories carry the note that private own repositories were not checked), public projects (GitHub repository search plus web findings), taken names (GitHub repository names, product names from the web look, and domains probed with `host` at ten endings), and covered premises (from the web look). The web part builds three queries from the Idea report section. For each query it searches brave-place indexes (Brave Web Search first; when Brave has exhausted quota or credits, or a fallback key is missing or unusable, the fallback index order is Exa, then Tavily, then Firecrawl) one query at a time while z.ai web-search REST runs in parallel for the same query (ten hits per index per query, twenty-second timeout, one retry on burst rate limit or temporary unavailability). Hits merge URL-deduped, up to five pages are read with z.ai web-reader for five-hundred-character excerpts, and the named Agent classifies once with tools off into public projects, taken names, and covered premises. Grok CLI web search runs only when there are no hits to classify or classification fails. API keys live in the Markdowner state directory (`MARKDOWNER_STATE`, default `C:\Users\andre\.medium-md`): `brave.env`, `zai-standard.env`, `exa.env`, `tavily.env`, and `firecrawl.env` (Standard z.ai key—not the Coding Plan key `pi` uses). Missing keys are notes, not failures of the whole pass. `gh` must be installed and signed in for the GitHub parts; the Grok CLI is needed only for web fallback. A failed part is named in the standing while the parts that succeeded still count and both artifacts are still written. A miss is recorded as not found, a sub-lookup that fails becomes a note, and the standing cites only evidence the look gathered — it never calls the Idea new. See `docs/adr/0011-live-look-gathers-web-evidence-before-standing.md`, `docs/adr/0012-live-look-fallback-index-order.md`, and `docs/product-owner-agent.md`.
- `knowledge markdowner` admits new Articles from `noreply@medium.com` mail in two mail accounts. It reads each inbox over IMAP, opens every Medium Article link with the opening account in Playwright Chromium, and writes Markdown to `C:\Users\andre\workspace\medium`. Images, stylesheets, and other non-article URLs stay closed. The first mail account's app password stays in `C:\Users\andre\.medium-md\gmail.env`; the second uses `gmail-2.env`. A Medium post id already in the library stays unchanged. The run does not copy Articles into `articles/` and does not start `knowledge run`. See `markdowner-agent.md`, `docs/adr/0008-markdowner-reads-medium-mail-daily.md`, and `docs/adr/0009-markdowner-reads-two-mail-accounts.md`.
- `knowledge serve` starts the headless HTTP API for the phone and the upload token. `--bind` defaults to `127.0.0.1:8787`. Tokens come from `KNOWLEDGE_PHONE_TOKEN` and `KNOWLEDGE_UPLOAD_TOKEN`. See `docs/saas-idea-generator.md` and `docs/adr/0013-serve-upload-token-and-library-home.md`.
- `knowledge upload-articles` sends newly admitted Articles from the Article library to that API. With no paths it uploads the names in `last-admitted.json`. An empty admit skips upload. The origin and token live in `upload-origin.txt` and `upload-token.txt` in the Markdowner state directory.
- `paths.library_home` names the canonical Article library. When it is set, Articles sit at that root and generated outputs use named subfolders there.
- Every command accepts `--config` / `-c` (default `config/settings.yaml`). `knowledge markdowner` and `knowledge upload-articles` do not read that file.
- Path search walks `LINKS_TO`, `RELATED_TO`, `SHARES_CONCEPT`, and `SEMANTICALLY_SIMILAR`. It stops at `traversal.max_hops` and drops a Generic concept shortcut: a Concept that appears in more than half of the Articles. `SEMANTICALLY_SIMILAR` stays. Agent tools in `agent` read that graph only when `features.phase4_agent_tools` is true.

## Admit an Article

Create `C:\Users\andre\.medium-md\gmail.env` and `C:\Users\andre\.medium-md\gmail-2.env`, each with `GMAIL_ADDRESS` and a Gmail app password in `GMAIL_APP_PASSWORD`. A missing secret stops the run. From WSL, in this repository, install the browser helper once:

```bash
npm install --prefix markdowner
```

That install also downloads the Playwright Chromium the run uses.

Then start the first run in a terminal:

```bash
cargo run -- markdowner
```

If Chromium asks for the Medium sign-in, finish Sign in with Google as the opening account in that window. Later runs reuse `/home/soulsaver/.medium-md/chrome-profile` and do not sign Medium in as the second mail account. After that first sign-in, Windows Task Scheduler can start the same command every day at 10:00 Europe/Berlin. The first run against mail account two reads every Medium email in that inbox; later runs use `last-success-2`.

The first mail account continues from `last-success`. A missing `last-success-2` means the second mail account's first full read. If IMAP fails for one mail account, the other mail account still admits, and the failed mail account keeps its watermark.

The Article library is `C:\Users\andre\workspace\medium` (`/mnt/c/Users/andre/workspace/medium` from WSL). The file name is the slugified title, a hyphen, the Medium post id, and `.md`. A run only adds an Article whose id is absent. It leaves this reading's `articles/`, the vault, transcripts, and evaluation files unchanged.

A preview, a page with no title, a link that is not a Medium Article, and a page the opening account cannot read are skipped. A preview is a page whose body a membership wall cuts short. Images, stylesheets, profile pages, and Medium policy pages are not opened. The log lines are English: `Admitted: …`, `Already admitted: <id>`, `Preview skipped: <url>`, `Not a Medium Article: <url>`, `Untitled, not admitted: <url>`, `Failed: <url>`, `Medium sign-in failed. Nothing new was written.`, and `No new Medium mail.`.

`knowledge run` embeds each chunk with in-process MiniLM (`sentence-transformers/all-MiniLM-L6-v2`). The first run downloads the weights into the Hugging Face cache. Chunk lengths are that model's WordPiece counts, without padding. An oversized sentence is split by `julienne`'s recursive character splitter on the same separators the Python pipeline gives LangChain (`\n\n`, `\n`, `. `, space, then characters). Candidates are English noun chunks from `en_core_web_sm` 3.8.0, run in-process by `spacy-rs`, and are ranked with the same smoothed TF-IDF score. Named entities use the same labels as the Python extractor. The first run unpacks that model into `models/`. See `docs/adr/0003-in-process-minilm-and-regex-candidates.md` and `docs/adr/0004-spacy-rs-noun-chunks-and-ner.md`.

## Layout

| Path | Role |
| --- | --- |
| `config/` | Settings and the controlled vocabulary |
| `fixtures/evals/` | The committed connection-validity benchmark, outside `articles/` |
| `fixtures/synthetic/` | Small labeled pairs for the verifier test |
| `src/` | The library and the `knowledge` binary |
| `markdowner-agent.md` | The `knowledge markdowner` contract for admitting an Article |
| `markdowner/` | The Playwright helper that opens Medium pages |
| `docs/product-owner-agent.md` | The product owner pass in German, for a session that carries out that role |
| `docs/saas-idea-generator.md` | The phone client and the headless backend |
| `saas-idea-generator/` | The Dioxus client that pulls the canonical library |

`articles/`, `data/`, `vault/`, and `local-medium-out/` are gitignored. Article files are copied in only after verify passes.

## Check

```bash
cargo test
node --test markdowner/browser.test.mjs
cargo run -- run
cargo run -- run --force
cargo run -- export
cargo run -- report <article>
cargo run -- search <query> --limit 10
cargo run -- eval --pairs fixtures/evals/labeled-pairs.yaml
cargo run -- verify --pairs fixtures/synthetic/connection-validity.pairs.jsonl
cargo run -- ideas --agent grok --after 01.01.2026 --concept kafka
cargo run -- -c config/settings.yaml ideas --agent zai --force
cargo run -- product-owner --agent grok --idea "Microservice Impact Map"
cargo run -- product-owner --agent zai --idea "Order Flow Guardian" --owner octocat
cargo run -- markdowner
cargo run -- upload-articles
cargo run -- serve
```

`verify` needs a database at the path in `config/settings.yaml` (`data/knowledge.db`). Without one it stops and asks for `knowledge run`.

This machine has Rust and no gcc. `.cargo/config.toml` points the linker and the C compiler at `tools/zig-cc-gnu`, which calls Zig at `$HOME/.local/zig` (Zig 0.17.1). Install gcc and delete that config file to use the system compiler instead.
