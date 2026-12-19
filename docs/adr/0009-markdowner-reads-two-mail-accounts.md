---
status: accepted
---

# Markdowner reads two mail accounts and opens with one Medium session

Markdowner reads Medium mail from two mail accounts and opens every Article link with the opening account. Each mail account is a Gmail inbox of its own Medium account. The opening account is the first Google identity, and that Medium session holds the membership. One daily `knowledge markdowner` run still admits into the one Article library (ADR-0008).

## Considered options

- Signing Medium in as each mail account's Medium account. Membership lives on the opening account, and a second Medium session would split the Chromium profile.
- Reading only the second mail account. The first mail account still receives Medium mail.
- Recording the mail account on the saved Article. The Article keeps the arrival email subject and date only.
- Giving the second mail account the same 1 January 2026 first-run window as the first. That inbox has never been read, and the first full read takes every `noreply@medium.com` message.

## Consequences

- The first mail account stays in `C:\Users\andre\.medium-md\gmail.env` with watermark `last-success`. The second mail account uses `gmail-2.env` with watermark `last-success-2`. A missing secret stops the run.
- The first mail account continues from its watermark. After the second mail account's first full read succeeds, later runs use `last-success-2`.
- Arrival emails from both mail accounts are merged and sorted by received time before any page is opened. The same Medium post id is admitted once, from the earlier email.
- If IMAP fails for one mail account, the other still admits. That failed mail account keeps its watermark. A watermark advances only when every link from that mail account was tried and none failed.
- Chromium stays signed in as the opening account. A page that session cannot read is skipped.
