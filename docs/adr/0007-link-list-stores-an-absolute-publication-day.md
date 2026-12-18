---
status: accepted
---

# A link list stores an absolute publication day

An ideas run counts a relative publication date back from the arrival email, and that day stays fixed (ADR-0001). A link list has no arrival email. Markdowner counts "N days ago" back once from the calendar day of the pass and stores that absolute day. The ideas run then reads the stored day. The pass does not invent an arrival email, and it does not leave the relative wording for the run to resolve.

## Considered options

- Inventing an arrival email so ADR-0001 can count back. The Article would be stored as a digest it did not arrive in.
- Leaving "N days ago" printed with no email day. The Article would have no publication date and stay out of every ideas run.
- Counting back from the day `knowledge ideas` runs. The same Article would cross the cutoff overnight.

## Consequences

- ADR-0001 still applies to an arrival-email Article whose publication date is left as printed.
- A link-list Article's publication date does not move after the pass.
- An Article with no publication day is still admitted, and it stays out of the ideas window.
