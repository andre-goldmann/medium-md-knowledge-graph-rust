# Markdowner

`knowledge markdowner` admits new Articles into the Article library from Medium mail. Markdowner is not an Agent. The command runs in WSL from this repository.

## What a run reads

Markdowner reads two mail accounts. Each mail account is a Gmail inbox of its own Medium account. The opening account is the first Google identity, and that Medium session holds the membership. Every Article link opens with the opening account. Chromium stays signed in as the opening account. Medium is not signed in as the second mail account.

The first mail account is named in `C:\Users\andre\.medium-md\gmail.env`. The second mail account is named in `C:\Users\andre\.medium-md\gmail-2.env`. Both files use the same keys:

```
GMAIL_ADDRESS=
GMAIL_APP_PASSWORD=
```

A missing or incomplete secret for either mail account stops the run. Nothing new is written.

The run reads mail from `noreply@medium.com` over IMAP, in every folder except Trash. It signs into mail account one, logs out, then signs into mail account two. Gmail is left unchanged.

A missing `last-success` file means the first mail account's first run: mail from 1 January 2026. A later run of that mail account reads mail from the start time stored in `C:\Users\andre\.medium-md\last-success`. A missing `last-success-2` means the second mail account's first full read: every `noreply@medium.com` message in that inbox, with no start day. After that first full read succeeds, later runs use `C:\Users\andre\.medium-md\last-success-2`. An unreadable watermark stops the run.

Arrival emails from both mail accounts are merged and sorted by received time before any page is opened. The same Medium post id is admitted once, from the earlier email.

If IMAP fails for one mail account, the other mail account still admits. The failed mail account keeps its watermark. Mailbox-level failure lines name the mail account.

## What a run writes

The Article library is `C:\Users\andre\workspace\medium`. From WSL that directory is `/mnt/c/Users/andre/workspace/medium`.

The run opens each Medium Article link in Playwright Chromium, with the profile `/home/soulsaver/.medium-md/chrome-profile`. An Article link is a `medium.com` URL whose last path segment ends in the 12-character Medium post id. Images, stylesheets, profile pages, publication homes, tracking URLs, and Medium policy pages stay closed. A Medium post id already in the library is left unchanged, and the browser stays closed for a URL that already shows that id. The same id in two emails is admitted once, from the earlier email.

A saved Article is Markdown in the library's existing shape. `**Quelle (E-Mail):**` is the email subject and the email date. `N days ago` stays as printed. The body runs through the Article's ending and includes a closing follow note when the page shows one. A membership pitch stays out.

The run writes only the Article library. It does not copy Articles into `articles/` and does not start `knowledge run`.

## What a run skips

A preview, a page with no title, a link that is not a Medium Article, and a page the opening account cannot read are skipped. A preview is a page whose body a membership wall cuts short. There is no length cutoff. Images, stylesheets, profile pages, publication homes, tracking URLs, and Medium policy pages are not opened. Membership, upgrade, and payment controls stay unclicked.

If Medium is signed out, a hand start in a terminal waits for Sign in with Google in the Chromium window. A run that cannot sign in writes no new Article. The Gmail app password is the IMAP credential only.

## Log

Each run appends English lines to `C:\Users\andre\.medium-md\logs\` and, on a hand start, prints the same lines:

- `Admitted: …`
- `Already admitted: <id>`
- `Preview skipped: <url>`
- `Not a Medium Article: <url>`
- `Untitled, not admitted: <url>`
- `Failed: <url>`
- `Medium sign-in failed. Nothing new was written.`
- `No new Medium mail.`

`No new Medium mail.` is written only when both mail accounts were read and both had no new Medium mail. A watermark advances only when that mail account's IMAP read succeeded and every link from that mail account was tried and none failed, including a successful read with no new Medium mail.

## Schedule

The first run is a hand start, so the Chromium profile can finish the Medium sign-in as the opening account. After that, Windows Task Scheduler starts the same command every day at 10:00 Europe/Berlin, while the Windows user is signed in. A missed run starts at the next sign-in. Both mail accounts are covered by that one daily run.

Setup installs the Playwright Chromium used by the run. The daily command does not download a browser.
