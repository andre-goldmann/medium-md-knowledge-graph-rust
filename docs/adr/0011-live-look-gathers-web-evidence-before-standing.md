# 0011: The live look gathers web evidence before the standing

## Status

Accepted.

## Context

The product owner pass needs public projects, taken names, and covered premises from the web. Grok CLI web search alone tied every `--agent zai` pass to Grok for the web part. The standing must cite only evidence the program gathered, with source URLs.

## Decision

The program gathers web evidence in this order:

1. **Queries** — Three queries per Idea from the Idea report section: the Idea name; Pitch plus Solution; Solution plus MVP scope plus Mentioned-project names. Missing labels fall back to the Idea name. Each query is trimmed to Brave’s query length limit.

2. **Indexes** — Each query runs on Brave Web Search and on z.ai web-search REST in parallel, ten hits each, twenty-second timeout, one retry on rate limit or temporary unavailability. Hits merge URL-deduped; duplicate URLs keep one hit and note both indexes.

3. **Web-reader** — The Standard z.ai REST API reads at most five URLs chosen by query priority and Brave/z.ai rank interleave. Each successful read stores a five-hundred-character text excerpt. A failed read is a note; the snippet remains.

4. **Classification** — The named Agent (`--agent zai` or `--agent grok`) classifies merged hits with tools off into public projects, product names in use, and covered premises. Classified finds whose URL was not gathered are dropped and noted. The classifier does not see `gh` results or domain probes.

5. **Grok fallback** — Grok CLI web search runs only when neither index yields hits to classify, or classification fails. That path is unchanged and does not run web-reader.

6. **Keys** — The Brave API key lives in `brave.env`; the Standard z.ai key lives in `zai-standard.env`, both under the Markdowner state directory (`MARKDOWNER_STATE`, default `C:\Users\andre\.medium-md`). Missing keys are notes; they are never committed or passed on the command line. The Standard key is not the Coding Plan key `pi` uses for Agent completions.

7. **Failure** — A failed web look is named in the standing; succeeded parts still count; both artifacts are still written. The standing does not call the Idea new.

## Consequences

- A z.ai product-owner pass can complete the web look without the Grok CLI when Brave or z.ai search and classification succeed.
- The writing Agent receives classified findings with page excerpts in the live-look payload and still cites only that evidence.
- z.ai Coding Plan MCP (web-search, web-reader, zread) and zread are not used; REST uses the Standard key instead.

## Not chosen

- **Coding Plan MCP through `pi`** — Quota is for supported coding tools; this CLI is not one of them; keys are separate from Standard REST.
- **zread** — Indexes public GitHub knowledge docs, not general web evidence for public projects, taken product names, or arbitrary domains.
- **Letting the writing Agent search** — The standing would no longer cite only evidence the program gathered.