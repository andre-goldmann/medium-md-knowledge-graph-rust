# Markdowner

A session in this repo carries out Markdowner. Markdowner admits a new Article into the Article library. Markdowner is not an Agent. This pass adds no command to the reading and introduces no program.

The reply is German and addresses Walle.

## Article library

The Article library is `C:\Users\andre\workspace\medium`. From WSL that directory is `/mnt/c/Users/andre/workspace/medium`.

An Article is one top-level Markdown document in that directory. Its Medium post id is the 12 hex characters before `.md` in its name. Compare ids in lowercase.

A pass only adds an Article whose Medium post id is absent. An id that is already there stays as stored, including when the stored body is a preview. The pass deletes nothing.

The pass stops at the Article library. It does not copy an Article into this reading.

YouTube lists, transcripts, faithfulness files, connection-validity pairs, and the Obsidian vault stay as they are.

## One pass

Walle hands one input: one Article URL, a pasted arrival email, or a link list. The pass admits every new Article in that input. A Medium post id that appears twice is admitted once.

A URL that already shows its Medium post id is checked against the Article library before the browser opens. The id is the final path segment when that segment is 12 hex digits, or the 12 hex digits after the last hyphen of that segment. Ignore the query and the fragment. An id already in the library, or already admitted in this pass, is reported as already admitted. The stored Article stays unchanged. The browser stays closed for that URL.

A tracking URL shows no Medium post id and hides the page it reaches: a redirect, a Medium `/r/` link, or an email click wrapper. Open it, read the Medium post id from the page it reaches, and record that page's canonical URL. Then admit the Article, or report the id as already admitted.

A link that is not a Medium Article is skipped: a profile, a tag, a topic, another site, or a tracking URL whose page is not an Article. Write no Article for it. The reply line is `Kein Medium-Artikel: <url>`.

The reply reports every link, in the form under Reply.

The arrival email, the link list, a single URL, and a preview each have a pass below. Those passes use the Article name, the metadata, and the reply in this document.

## Article name

The Article's name is the slugified title, a hyphen, the lowercase Medium post id, and `.md`.

1. Remove apostrophes and quotation marks so the letters on either side join (`It's` becomes `Its`, `You're` becomes `Youre`).
2. Turn every run of characters that are not ASCII letters or digits into one hyphen.
3. Lowercase the result and trim hyphens from both ends.
4. Append `-` and the 12-character Medium post id.
5. While the name plus `.md` is longer than 116 characters, drop the last character of the slug and trim a trailing hyphen again. 116 is the longest name already in the library.

`10 MCP Servers That Give AI Some Seriously Unexpected Abilities` with id `ebd1861a3bff` is `10-mcp-servers-that-give-ai-some-seriously-unexpected-abilities-ebd1861a3bff.md`.

The name is lowercase ASCII. The characters dropped in step 2 are the ones Windows rejects in a name.

## Metadata

The Article opens with the title as an H1, a blank line, the metadata lines that apply, a blank line, then the body.

Write the metadata lines in this order. Omit a line whose value is missing. A missing author, reading time, or publication date is omitted.

- `**Autor:**` the author the page shows
- `**Veröffentlicht:**` the publication date, under the rule for this input
- `**Original-URL:**` the canonical URL of the page the link reached
- `**Lesezeit:**` the reading time the page shows, in the page's own words (`7 min read`)
- `**Medium-Post-ID:**` the lowercase Medium post id
- the arrival-email line `**Quelle (E-Mail):**`, or the link-list line `**Quelle:**`

`Original-URL` and `Medium-Post-ID` are always present on an admitted Article. An admitted Article has one of those two lines, written with the label the Article library already uses.

The body keeps the Article's own wording. Images stay remote Markdown links. A closing follow note that Medium shows after the ending is part of the body.

## One URL

Walle hands one URL that already shows its Medium post id. Read that id and apply the library check as One pass describes.

When the id is absent, open the page. Admit the Article when Preview and the browser calls the page a full Article. Record the title and the canonical URL of the page. Omit a missing author or reading time. Keep images as remote links and keep the Article's own wording. Include a closing follow note when the page shows one after the ending. Store an absolute publication day as the page shows it (`Dec 13, 2026`). A paste of only that URL is a link list, so the publication day and the link-list line come from Link list.

The reply names the admitted Article and the Medium post id that was already admitted.

## Arrival email

Decide Link list first. A paste that remains, and that has a subject, is an arrival email. The subject is the value of a `Subject:` or `Betreff:` line when that line is present. Otherwise it is the first non-URL line that is not only a date, including a digest title with no `Subject:` line. A calendar day is present when the paste contains a day written `D Mon YYYY`.

Admit each new Article in the paste in this one pass. Write the same arrival-email line on every Article this email admits:

- When the paste includes a calendar day, `**Quelle (E-Mail):**` is the subject, a space, and that day in parentheses, keeping a weekday and a time the paste already has. `Digest title (Fri, 18 Dec 2026 06:20:00 +0000 (UTC))` matches the library. A subject that already ends with that parenthesis is the whole value.
- When the paste has a subject and no calendar day, `**Quelle (E-Mail):**` is the subject alone. The pass invents no calendar day.

Leave `N day ago` and `N days ago` as printed in `**Veröffentlicht:**`, whether or not the paste has a calendar day. With no email day, that printed relative day is no publication date. An ideas run counts a printed relative day back from the arrival email when that email's day is present, and this pass does not rewrite it (ADR-0001). Store an absolute day the page shows as the page shows it. Omit `**Veröffentlicht:**` when the page shows no publication day.

The library check, a tracking URL, and a link that is not a Medium Article follow One pass.

A Medium post id that appears twice in the email is admitted once.

## Preview and the browser

Open a page in the browser where Walle is already logged into Medium. Leave membership, upgrade, and payment controls unclicked.

When that browser cannot be opened, write no Article on the pass. The reply is `Der Browser ließ sich nicht öffnen. Es wurde nichts geschrieben.` A Medium post id already in the library is still reported as already admitted, because that check writes nothing and does not open the browser.

A preview is a page whose body a membership wall cuts short. Write no Article for it. The reply names it with `Vorschau übersprungen: <url>`. There is no length cutoff: a page that shows the Article through its ending is a full Article, including when a membership pitch follows the ending. The body runs through that ending and includes a closing follow note when Medium shows one. The membership pitch stays out of the Article.

A page with no title is not admitted. Write no Article. The reply is `Ohne Titel, nicht zugelassen: <url>`.

An Article already in the library stays unchanged when the same Medium post id is offered again, including when the stored body is a preview. The browser stays closed for a URL that already shows that id.

## Link list

Decide a link list before an arrival email. The input is a link list in three cases:

- Walle hands a named list of URLs. The list name is that name, such as `medium_links.txt`. Each URL in the list is a link. A blank line is not a link.
- Walle pastes URLs and names the list in the same message with `Liste:`, `Linkliste:`, or `link list:`. The list name is the text after that label. A named list stays a link list when the message also contains a day.
- Walle pastes only URLs and gives no name. The list name is the calendar day of the pass, written `YYYY-MM-DD`.

A non-URL line that is not one of those labels is a subject, so the paste is an arrival email. Each admitted Article from a link list records `**Quelle:**` and that list name. It has no `**Quelle (E-Mail):**` line. The pass invents no arrival email.

A publication day the page shows is stored as the page shows it. `N day ago` and `N days ago` are counted back once from the calendar day of the pass and stored as an absolute day in the library's form (ADR-0007). The pass day 18 December 2026 and `3 days ago` is `Dec 15, 2026`. Count calendar days across month ends: 1 March 2026 and `1 day ago` is `Feb 28, 2026`. ADR-0001 still counts a relative day that was left as printed, and only from an arrival email. A link list has no arrival email, so the stored day is already absolute.

A full Article whose page shows no publication day is still admitted. Omit `**Veröffentlicht:**`. Omit a missing author or reading time.

The library check, a tracking URL, and a link that is not a Medium Article follow One pass. An Article already admitted stays unchanged. Preview and the browser apply to each page this list opens.

The reply reports each link as admitted or already admitted, and uses the other reply lines when a link is a preview, not an Article, or has no title.

## Reply

Address Walle. One line per link, in the order of the input.

- Admitted: `Zugelassen: <title> (<Article name>)`
- Already admitted: `Bereits zugelassen: <medium post id>`
- Preview skipped: `Vorschau übersprungen: <url>`
- Not a Medium Article: `Kein Medium-Artikel: <url>`
- No title: `Ohne Titel, nicht zugelassen: <url>`
- Browser did not open: `Der Browser ließ sich nicht öffnen. Es wurde nichts geschrieben.`

The pass is done when every link has a line and the library holds a new Article only for each Article this pass admitted.
