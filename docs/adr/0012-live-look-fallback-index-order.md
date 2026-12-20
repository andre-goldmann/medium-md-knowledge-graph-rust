# 0012: The live look uses a fallback index order after Brave quota or credits

## Status

Accepted.

## Context

ADR-0011 records that the program gathers Brave and z.ai web-search hits before classification and Grok web search. Brave subscription quotas and credits can exhaust during a pass while z.ai and classification still succeed. Additional search indexes were added so a pass can finish without dropping later Idea queries, without moving z.ai into a fallback chain, and without calling Grok when gathered hits still classify.

## Decision

1. **Brave first** — Each product-owner pass still tries Brave Web Search for every brave-place query until Brave reports quota or credits exhausted, or Brave is missing or unusable as already described in ADR-0011.

2. **Fallback index** — When Brave (or the current brave-place index) has exhausted quota or credits, the failed query and all later queries in that pass use the next fallback index: Exa, then Tavily, then Firecrawl. Hits already gathered stay. Each fallback returns search hits only (titles, URLs, snippets); Firecrawl does not scrape pages in this path.

3. **z.ai unchanged** — z.ai web-search still runs in parallel with brave-place query *N* and is not part of the fallback chain.

4. **Burst rate limits** — A burst rate limit (HTTP 429 that is not quota exhaustion) retries the same index once with backoff, same as ADR-0011. Fallback does not run for burst limits.

5. **Keys** — Missing or unusable keys for a fallback index are notes; the pass tries the next fallback index. A missing or unusable Brave key stays a note only; the pass does not substitute Exa for a missing Brave key.

6. **Grok last** — Grok CLI web search still runs only when classification cannot run on gathered hits, as in ADR-0011.

7. **Secrets** — API keys live under the Markdowner state directory (`MARKDOWNER_STATE`): `brave.env`, `zai-standard.env`, `exa.env`, `tavily.env`, and `firecrawl.env`. They are never committed or passed on the command line.

## Consequences

- A pass can complete brave-place search after Brave quota is spent when fallback keys are configured.
- Extra indexes stay idle until quota or credits force fallback, keeping cost and latency predictable when Brave still works.
- Documentation and the README describe the same order and note behaviour.

## Related

- ADR-0011 — live look gathers web evidence before the standing (unchanged).

## Not chosen

- **Parallel brave-place queries** — Would make quota spikes harder to reason about and complicate pairing with z.ai.
- **z.ai as fallback for Brave** — z.ai stays paired per query; mixing roles would change classification inputs unpredictably.
- **Firecrawl scrape for excerpts** — Page excerpts still come from z.ai web-reader on URLs chosen from merged hits.