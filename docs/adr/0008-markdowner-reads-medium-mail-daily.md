---
status: accepted
---

# Markdowner reads Medium mail daily

Markdowner admits Articles from mail sent by `noreply@medium.com` in the Gmail account. `knowledge markdowner` reads that mail over IMAP, opens each article link in Playwright Chromium inside WSL, and writes a new Markdown Article to the Article library. The run repeats every day at 10:00 Europe/Berlin. A chat session, a pasted arrival email, and a link list are no longer how an Article is admitted.

## Considered options

- Keeping Markdowner as a session that receives a pasted email. The mail already sits in Gmail, and a paste leaves the mailbox unread.
- Driving the Gmail website with the account password. IMAP with an app password reads the mail, and the password stays out of the browser.
- Driving Windows Chrome. WSL already has Playwright Chromium, and the command runs in WSL.
- Admitting from a link list in the same command. The job is Medium mail. Articles already stored from `medium_links.txt` stay as they are.

## Consequences

- The Gmail app password lives in `C:\Users\andre\.medium-md\gmail.env`, outside the repository.
- An arrival-email Article still keeps a relative publication day as printed (ADR-0001).
- ADR-0007 still describes Articles already admitted from a link list. This command writes no new link-list Article.
- The graph reading stays a later step. The run does not copy Articles into `articles/` and does not start `knowledge run`.
- ADR-0009 extends the mail read to two mail accounts. Every Article link still opens with the opening account.
