---
status: accepted
---

# The phone reads a served canonical library

The phone needs Articles, graph reads, Idea reports, and analyzed Ideas without holding the admitting machine's files. Markdowner still writes the Article library on the admitting machine. A headless `knowledge serve` process opens that canonical library in place.

## Considered options

- Copying the library onto the phone as the source of truth. The graph and Idea artifacts would then drift from the admitting machine.
- Letting Markdowner upload as part of the admit run. ADR-0008 keeps Markdowner unaware of the graph and of any later upload.
- One shared token for the phone and the upload step. A leaked phone token could then write Articles.

## Decision

`knowledge serve` listens on localhost and answers the phone with the phone token. The upload step uses a different upload token and may only add Articles. `paths.library_home` names the canonical library; Articles sit at that root, and generated outputs use named subfolders. After a successful upload the server rebuilds the graph.

## Consequences

- Tokens live in `KNOWLEDGE_PHONE_TOKEN` and `KNOWLEDGE_UPLOAD_TOKEN`, outside the repository and the Article library.
- The upload origin and token live in the Markdowner state directory as `upload-origin.txt` and `upload-token.txt`.
- ADR-0008 still holds: Markdowner does not start `knowledge run`. The rebuild after upload is the serve process, not Markdowner.
