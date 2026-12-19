# Markdowner

`knowledge markdowner` admits new Articles into the Article library from Medium mail. Markdowner is not an Agent. The command runs in WSL from this repository.

## What a run reads

The Gmail account is named in `C:\Users\andre\.medium-md\gmail.env`:

```
GMAIL_ADDRESS=
GMAIL_APP_PASSWORD=
```

The run reads mail from `noreply@medium.com` over IMAP, in every folder except Trash. It leaves Gmail unchanged.

A missing `last-success` file means the first run: mail from 1 January 2026. A later run reads mail from the start time stored in `C:\Users\andre\.medium-md\last-success`. An unreadable `last-success` stops the run.

## What a run writes

The Article library is `C:\Users\andre\workspace\medium`. From WSL that directory is `/mnt/c/Users/andre/workspace/medium`.

The run opens each Medium Article link in Playwright Chromium, with the profile `/home/soulsaver/.medium-md/chrome-profile`. An Article link is a `medium.com` URL whose last path segment ends in the 12-character Medium post id. Images, stylesheets, profile pages, publication homes, tracking URLs, and Medium policy pages stay closed. A Medium post id already in the library is left unchanged, and the browser stays closed for a URL that already shows that id. The same id in two emails is admitted once, from the earlier email.

A saved Article is Markdown in the library's existing shape. `**Quelle (E-Mail):**` is the email subject and the email date. `N days ago` stays as printed. The body runs through the Article's ending and includes a closing follow note when the page shows one. A membership pitch stays out.

The run writes only the Article library. It does not copy Articles into `articles/` and does not start `knowledge run`.

## What a run skips

A preview, a page with no title, and a link that is not a Medium Article are skipped. Images, stylesheets, profile pages, publication homes, tracking URLs, and Medium policy pages are not opened. Membership, upgrade, and payment controls stay unclicked.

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

`last-success` advances only when every link was tried and none failed, including a run with no new Medium mail.

## Schedule

The first run is a hand start, so the Chromium profile can finish the Medium sign-in. After that, Windows Task Scheduler starts the same command every day at 10:00 Europe/Berlin, while the Windows user is signed in. A missed run starts at the next sign-in.

Setup installs the Playwright Chromium used by the run. The daily command does not download a browser.
