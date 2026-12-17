---
status: accepted
---

# Multi-word Concepts match a trailing singular

The vocabulary matcher accepts one trailing `s` removed from the last word of a multi-word Concept, so **AI Agents** matches `AI Agent`. The optional plural suffix still applies after that. Single-word names that end in `s` stay exact, and a bare `agent` is not that Concept. The matcher used to only append a suffix, which never recovers the singular of a name that is already plural. The graph and the Concept filter both use these mentions.

## Considered options

- A general stemmer. It would also fold single-word names such as **Kubernetes** and **Microservices**, and it would invent stems such as `Analysi`.
- An alias `AI agent` on that one Concept. The next plural name would miss the same way.
- Folding only inside the Concept filter. The graph and the filter would then disagree about which Articles mention the Concept.

## Consequences

- Mention matching changes for the whole graph. Related-article reports and the Concept filter follow the new mentions once the pipeline has been run again.
- In the current vocabulary the only name this changes is **AI Agents**.
- A later multi-word Concept whose last word ends in `s` for another reason folds the same way.
