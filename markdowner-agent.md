# Markdowner

A session in this repo carries out Markdowner. Markdowner admits a new Article into the Article library. Markdowner is not an Agent. This pass adds no command to the reading and introduces no program.

The reply is German and addresses Walle.

## Article library

The Article library is `C:\Users\andre\workspace\medium`. From WSL that directory is `/mnt/c/Users/andre/workspace/medium`.

An Article is one top-level Markdown file in that directory. Its Medium post id is the 12 hex characters before `.md` in the file name. Compare ids in lowercase.

A pass only adds a file whose Medium post id is absent. An id that is already there stays as stored, including when the stored body is a preview. The pass deletes nothing.

The pass stops at the Article library. It does not copy an Article into this reading.

YouTube lists, transcripts, faithfulness files, connection-validity pairs, and the vault stay as they are.

## One pass

Walle hands one input: one Article URL, a pasted arrival email, or a link list. The pass admits every new Article in that input. A Medium post id that appears twice is admitted once.

The reply reports each link as admitted, already admitted, or preview skipped, and names the Article or the Medium post id.

The arrival email, the link list, a single URL, and a preview each have a pass below. Those passes use the file name, the metadata, and the reply in this document.

## File name

The file name is the slugified title, a hyphen, the lowercase Medium post id, and `.md`.

1. Remove apostrophes and quotation marks so the letters on either side join (`It's` becomes `Its`, `You're` becomes `Youre`).
2. Turn every run of characters that are not ASCII letters or digits into one hyphen.
3. Lowercase the result and trim hyphens from both ends.
4. Append `-` and the 12-character Medium post id.
5. While the name plus `.md` is longer than 116 characters, drop the last character of the slug and trim a trailing hyphen again. 116 is the longest name already in the library.

`10 MCP Servers That Give AI Some Seriously Unexpected Abilities` with id `ebd1861a3bff` is `10-mcp-servers-that-give-ai-some-seriously-unexpected-abilities-ebd1861a3bff.md`.

The name is lowercase ASCII. The characters dropped in step 2 are the ones Windows rejects in a file name.

## Metadata

The file is the title as an H1, a blank line, the metadata lines that apply, a blank line, then the Article body.

Write the metadata lines in this order. Omit a line whose value is missing. A missing author, reading time, or publication date is omitted.

- `**Autor:**` the author the page shows
- `**Veröffentlicht:**` the publication date, under the rule for this input
- `**Original-URL:**` the canonical URL of the page the link reached
- `**Lesezeit:**` the reading time the page shows, in the page's own words (`7 min read`)
- `**Medium-Post-ID:**` the lowercase Medium post id
- one source line, `**Quelle (E-Mail):**` or `**Quelle:**`, under the rule for this input

`Original-URL` and `Medium-Post-ID` are always present on an admitted Article. An arrival email and a link list each write their own source line. An admitted Article has one of those lines.

The body keeps the Article's own wording. Images stay remote Markdown links. A closing follow note that Medium shows after the ending is part of the body.

## Reply

Address Walle. One line per link, in the order of the input.

- Admitted: `Zugelassen: <title> (<file name>)`
- Already admitted: `Bereits zugelassen: <medium post id>`
- Preview skipped: `Vorschau übersprungen: <url>`

The pass is done when every link has a line and the library has a new file only for each Article this pass admitted.
