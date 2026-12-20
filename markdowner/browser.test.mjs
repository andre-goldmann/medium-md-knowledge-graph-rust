import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  classifyStoryPage,
  extractArticleBody,
  htmlToMarkdown,
  isPreviewPage,
  looksSignedOut,
} from "./browser.mjs";

const shortFullMemberOnly = `
<article>
  <p>Member-only story</p>
  <h1>A short full Article</h1>
  <p>This member-only Article is short, and the membership wall did not cut it.</p>
  <p>It still runs through the ending.</p>
  <p>Follow me for more on this topic.</p>
  <div>Get unlimited access. Become a member.</div>
</article>
`;

const previewCutShort = `
<article>
  <p>Member-only story</p>
  <h1>A preview</h1>
  <p>Only the opening paragraph is visible.</p>
  <div data-testid="paywall">This story is for members.</div>
</article>
`;

test("a short full member-only Article is not a preview", () => {
  assert.equal(
    isPreviewPage({
      articleText: "Member-only story A short full Article This member-only Article is short, and the membership wall did not cut it. It still runs through the ending. Follow me for more on this topic. Get unlimited access. Become a member.",
      articleHtml: shortFullMemberOnly,
    }),
    false,
  );
});

test("a page whose body a membership wall cuts short is a preview", () => {
  assert.equal(
    isPreviewPage({
      articleText: "Member-only story A preview Only the opening paragraph is visible. This story is for members.",
      articleHtml: previewCutShort,
      pageHtml: previewCutShort,
    }),
    true,
  );
});

test("a full Article that quotes a membership-wall phrase is not a preview", () => {
  const articleHtml = `
<article>
  <h1>Quoting the wall</h1>
  <p>The banner said become a member to read the rest of this story, and then the Article continued.</p>
  <p>It still runs through the ending.</p>
</article>
`;
  assert.equal(
    isPreviewPage({
      articleText:
        "Quoting the wall The banner said become a member to read the rest of this story, and then the Article continued. It still runs through the ending.",
      articleHtml,
      pageHtml: articleHtml,
    }),
    false,
  );
});

test("an admitted body keeps the ending and follow note and drops the membership pitch", () => {
  const body = extractArticleBody(shortFullMemberOnly);
  assert.match(body, /It still runs through the ending/);
  assert.match(body, /Follow me for more on this topic/);
  assert.doesNotMatch(body, /Get unlimited access/);
  assert.doesNotMatch(body, /Become a member/);
});

const signedOutMemberOnly = readFileSync(
  new URL("./fixtures/signed-out-member-only.html", import.meta.url),
  "utf8",
);

test("a signed-out story page with anonymous chrome cannot be read", () => {
  assert.equal(looksSignedOut({ pageHtml: signedOutMemberOnly, articleHtml: signedOutMemberOnly }), true);
  assert.equal(
    classifyStoryPage({
      finalUrl: "https://medium.com/@optimzationking2/we-used-uuids-as-primary-keys-and-broke-our-indexes-e01ceabc658e",
      title: "We Used UUIDs as Primary Keys — And Broke Our Indexes",
      pageHtml: signedOutMemberOnly,
      articleText: "Member-only story We Used UUIDs as Primary Keys What we uncovered was embarrassing.",
      articleHtml: signedOutMemberOnly,
      hasArticleElement: true,
    }).kind,
    "signed_out",
  );
});

test("a signed-in full member-only Article is readable", () => {
  const pageHtml = `<article>${shortFullMemberOnly}</article>`;
  assert.equal(looksSignedOut({ pageHtml, articleHtml: shortFullMemberOnly }), false);
  assert.equal(
    classifyStoryPage({
      finalUrl: "https://medium.com/@writer/a-short-full-article-aaaaaaaaaaaa",
      title: "A short full Article",
      pageHtml,
      articleText:
        "Member-only story A short full Article This member-only Article is short, and the membership wall did not cut it. It still runs through the ending. Follow me for more on this topic. Get unlimited access. Become a member.",
      articleHtml: shortFullMemberOnly,
      hasArticleElement: true,
    }).kind,
    "article",
  );
});

test("a signed-in member-only wall is a preview even without the three cut phrases", () => {
  const articleHtml = `
<article>
  <p>Member-only story</p>
  <h1>A preview behind the wall</h1>
  <p>Only the opening paragraph is visible.</p>
  <div data-testid="paywall">This story is for members.</div>
</article>
`;
  assert.equal(
    classifyStoryPage({
      finalUrl: "https://medium.com/@writer/a-preview-behind-the-wall-bbbbbbbbbbbb",
      title: "A preview behind the wall",
      pageHtml: articleHtml,
      articleText: "Member-only story A preview behind the wall Only the opening paragraph is visible. This story is for members.",
      articleHtml,
      hasArticleElement: true,
    }).kind,
    "preview",
  );
});

test("a page without an article element is not a Medium Article", () => {
  assert.equal(
    classifyStoryPage({
      finalUrl: "https://medium.com/@writer/not-an-article-cccccccccccc",
      title: "Somewhere on Medium",
      pageHtml: "<html><body><h1>Somewhere on Medium</h1><p>No article element.</p></body></html>",
      articleText: "",
      articleHtml: "",
      hasArticleElement: false,
    }).kind,
    "not_article",
  );
});

test("code in an admitted body keeps less-than and greater-than", () => {
  const markdown = htmlToMarkdown("<p>Use <code>if a &lt; b &amp;&amp; c &gt; d</code> in the check.</p>");
  assert.match(markdown, /if a < b && c > d/);
});

test("a linked membership pitch is dropped and the Article's own Become a member line stays", () => {
  const html = `
<article>
  <h1>A short full Article</h1>
  <p>Become a member of the planning group and the weekly notes stay free.</p>
  <p>It still runs through the ending.</p>
  <p><a href="https://medium.com/membership">Become a member</a></p>
</article>
`;
  const body = extractArticleBody(html);
  assert.match(body, /Become a member of the planning group/);
  assert.match(body, /It still runs through the ending/);
  assert.doesNotMatch(body, /\[Become a member\]/);
});
