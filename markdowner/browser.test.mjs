import assert from "node:assert/strict";
import test from "node:test";
import {
  extractArticleBody,
  isPreviewPage,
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
  <div>Become a member to read the rest of this story.</div>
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
      articleText: "Member-only story A preview Only the opening paragraph is visible. Become a member to read the rest of this story.",
      articleHtml: previewCutShort,
    }),
    true,
  );
});

test("an admitted body keeps the ending and follow note and drops the membership pitch", () => {
  const body = extractArticleBody(shortFullMemberOnly);
  assert.match(body, /It still runs through the ending/);
  assert.match(body, /Follow me for more on this topic/);
  assert.doesNotMatch(body, /Get unlimited access/);
  assert.doesNotMatch(body, /Become a member/);
});
