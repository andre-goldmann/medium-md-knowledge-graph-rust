import readline from "node:readline";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright";

let context = null;
let page = null;
let interactive = false;

const PREVIEW_CUT =
  /become a member to read(?: the rest(?: of this story)?)?|this story is for members only|get unlimited access to this story/i;
const SIGNED_OUT_CHROME = /\/m\/signin(?:[/?#"']|$)/i;
const PAYWALL_MARKUP =
  /data-testid=["']paywall["']|class=["'][^"']*paywall|meteredContent|membership-wall/i;

function reply(payload) {
  process.stdout.write(`${JSON.stringify(payload)}\n`);
}

function postIdFromUrl(url) {
  try {
    const parsed = new URL(url);
    const segment = parsed.pathname.split("/").filter(Boolean).pop() || "";
    const tail = segment.includes("-") ? segment.slice(segment.lastIndexOf("-") + 1) : segment;
    if (/^[0-9a-fA-F]{12}$/.test(tail)) return tail.toLowerCase();
    if (/^[0-9a-fA-F]{12}$/.test(segment)) return segment.toLowerCase();
  } catch {
    return null;
  }
  return null;
}

async function dismissPrivacyBanner() {
  const reject = page.getByRole("button", { name: /reject all/i });
  if ((await reject.count()) > 0) {
    await reject.first().click();
    await page.waitForTimeout(1000);
  }
}

async function mediumLooksSignedIn() {
  if (!page.url().includes("medium.com")) return false;
  const signIn = page.getByRole("link", { name: /^sign in$/i });
  const button = page.getByRole("button", { name: /^sign in$/i });
  const visible = (await signIn.count()) > 0 || (await button.count()) > 0;
  return !visible;
}

async function signedIn() {
  await page.goto("https://medium.com/", { waitUntil: "domcontentloaded", timeout: 60000 });
  await dismissPrivacyBanner();
  return mediumLooksSignedIn();
}

async function clickGoogleSignIn() {
  const googleLink = page.getByRole("link", { name: /sign in with google/i });
  const googleButton = page.getByRole("button", { name: /sign in with google/i });
  if ((await googleLink.count()) > 0) {
    await googleLink.first().click();
    return true;
  }
  if ((await googleButton.count()) > 0) {
    await googleButton.first().click();
    return true;
  }
  return false;
}

async function ensureSignedIn() {
  if (await signedIn()) return;
  await page.goto("https://medium.com/m/signin", { waitUntil: "domcontentloaded", timeout: 60000 });
  await dismissPrivacyBanner();
  await clickGoogleSignIn();
  if (!interactive) {
    throw new Error("Medium sign-in failed. Nothing new was written.");
  }
  console.error("Finish Sign in with Google in the Chromium window.");
  const deadline = Date.now() + 10 * 60 * 1000;
  while (Date.now() < deadline) {
    if (await mediumLooksSignedIn()) return;
    await page.waitForTimeout(2000);
  }
  throw new Error("Medium sign-in failed. Nothing new was written.");
}

export function htmlToMarkdown(html) {
  return html
    .replace(/<script[\s\S]*?<\/script>/gi, "")
    .replace(/<style[\s\S]*?<\/style>/gi, "")
    .replace(/<h2[^>]*>([\s\S]*?)<\/h2>/gi, "\n## $1\n")
    .replace(/<h3[^>]*>([\s\S]*?)<\/h3>/gi, "\n### $1\n")
    .replace(/<img[^>]*src="([^"]+)"[^>]*>/gi, "\n![Image]($1)\n")
    .replace(/<a[^>]*href="([^"]+)"[^>]*>([\s\S]*?)<\/a>/gi, "[$2]($1)")
    .replace(/<li[^>]*>([\s\S]*?)<\/li>/gi, "- $1\n")
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<\/p>/gi, "\n\n")
    .replace(/<[^>]+>/g, "")
    .replace(/&nbsp;/g, " ")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export function looksSignedOut({ pageHtml = "", articleHtml = "" } = {}) {
  return SIGNED_OUT_CHROME.test(`${pageHtml}\n${articleHtml}`);
}

export function isPreviewPage({ articleText, articleHtml, pageHtml } = {}) {
  const article = `${articleHtml || ""}`;
  const page = `${pageHtml || ""}`;
  if (PAYWALL_MARKUP.test(`${article}\n${page}`)) return true;
  const chrome = page && article ? page.split(article).join("\n") : page;
  if (PREVIEW_CUT.test(chrome)) return true;
  if (!article && PREVIEW_CUT.test(`${articleText || ""}\n${page}`)) return true;
  return false;
}

function isMembershipPitchLine(line) {
  const trimmed = line.trim();
  if (!trimmed) return false;
  if (
    /^\[(?:Become a member|Get unlimited access|Upgrade to (?:read|continue)|Sign up to (?:read|continue)|Already a member\??)[^\]]*\]\([^)]+\)$/i.test(
      trimmed,
    )
  ) {
    return true;
  }
  return /^(?:Get unlimited access\.?\s*)?(?:Become a member\.?)?$|^(?:Upgrade to (?:read|continue)|Sign up to (?:read|continue)|Already a member\??)\.?$/i.test(
    trimmed,
  ) && /member|unlimited access|upgrade to|sign up to/i.test(trimmed);
}

export function extractArticleBody(html) {
  const markdown = htmlToMarkdown(html);
  return markdown
    .split("\n")
    .filter((line) => !isMembershipPitchLine(line))
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export function classifyStoryPage({
  finalUrl,
  title,
  pageHtml = "",
  articleText = "",
  articleHtml = "",
  hasArticleElement = false,
} = {}) {
  let host = "";
  try {
    host = new URL(finalUrl).hostname;
  } catch {
    return { kind: "not_article" };
  }
  if (!host.endsWith("medium.com") || !postIdFromUrl(finalUrl)) {
    return { kind: "not_article" };
  }
  if (looksSignedOut({ pageHtml, articleHtml })) {
    return { kind: "signed_out" };
  }
  if (!title) {
    return { kind: "untitled" };
  }
  if (!hasArticleElement) {
    return { kind: "not_article" };
  }
  if (isPreviewPage({ articleText, articleHtml, pageHtml })) {
    return { kind: "preview" };
  }
  return { kind: "article" };
}

async function openArticle(url) {
  await page.goto(url, { waitUntil: "domcontentloaded", timeout: 60000 });
  await page.waitForTimeout(1500);
  const finalUrl = page.url();
  const host = new URL(finalUrl).hostname;
  if (!host.endsWith("medium.com")) {
    return { ok: true, kind: "not_article" };
  }
  const postId = postIdFromUrl(finalUrl);
  if (!postId) {
    return { ok: true, kind: "not_article" };
  }
  const title = (await page.locator("h1").first().textContent().catch(() => ""))?.trim() || "";
  const snapshot = await page.evaluate(() => {
    const article = document.querySelector("article");
    return {
      pageHtml: document.documentElement ? document.documentElement.outerHTML : "",
      articleText: article ? article.innerText : "",
      articleHtml: article ? article.innerHTML : "",
      hasArticleElement: Boolean(article),
    };
  });
  const classified = classifyStoryPage({
    finalUrl,
    title,
    pageHtml: snapshot.pageHtml,
    articleText: snapshot.articleText,
    articleHtml: snapshot.articleHtml,
    hasArticleElement: snapshot.hasArticleElement,
  });
  if (classified.kind !== "article") {
    return { ok: true, kind: classified.kind };
  }
  const extracted = await page.evaluate(() => {
    const article = document.querySelector("article");
    const author =
      document.querySelector('meta[name="author"]')?.getAttribute("content") ||
      document.querySelector('a[data-testid="authorName"]')?.textContent ||
      "";
    const time = document.querySelector("time")?.textContent?.trim() || "";
    const reading = [...document.querySelectorAll("span, div")]
      .map((node) => node.textContent?.trim() || "")
      .find((text) => /^\d+\s+min read$/i.test(text)) || "";
    const canonical =
      document.querySelector('link[rel="canonical"]')?.getAttribute("href") || location.href;
    return {
      author: author.trim(),
      published: time,
      reading,
      canonical,
      html: article ? article.innerHTML : "",
    };
  });
  return {
    ok: true,
    kind: "article",
    title,
    author: extracted.author || null,
    published: extracted.published || null,
    reading_time: extracted.reading || null,
    canonical_url: extracted.canonical,
    post_id: postId,
    body: extractArticleBody(extracted.html),
  };
}

async function handle(message) {
  if (message.cmd === "start") {
    interactive = Boolean(message.interactive);
    context = await chromium.launchPersistentContext(message.profile, {
      executablePath: message.executable,
      headless: false,
      args: ["--disable-blink-features=AutomationControlled"],
    });
    page = context.pages()[0] || (await context.newPage());
    return { ok: true };
  }
  if (message.cmd === "signin") {
    await ensureSignedIn();
    return { ok: true };
  }
  if (message.cmd === "open") {
    return await openArticle(message.url);
  }
  if (message.cmd === "stop") {
    if (context) await context.close();
    return { ok: true };
  }
  return { ok: false, error: "Unknown helper command." };
}

async function main() {
  const lines = readline.createInterface({ input: process.stdin });
  for await (const line of lines) {
    if (!line.trim()) continue;
    try {
      const message = JSON.parse(line);
      reply(await handle(message));
      if (message.cmd === "stop") break;
    } catch (error) {
      reply({ ok: false, error: error instanceof Error ? error.message : String(error) });
    }
  }
}

const isDirect =
  process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href;
if (isDirect) {
  await main();
}
