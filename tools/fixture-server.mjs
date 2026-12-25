import assert from "node:assert/strict";
import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";

const port = Number(process.env.RILL_FIXTURE_PORT ?? "3011");
const localize = (source) => Buffer.from(source.replaceAll("127.0.0.1:3011", `127.0.0.1:${port}`));
const feed = localize(await readFile(new URL("../fixtures/rss/feed.xml", import.meta.url), "utf8"));
const largeFeed = localize(await readFile(new URL("../fixtures/rss/large-roundup.xml", import.meta.url), "utf8"));
const visualAuditFeed = Buffer.from(`<?xml version="1.0" encoding="UTF-8"?><rss version="2.0"><channel><title>Rill visual audit</title><link>http://127.0.0.1:${port}/</link><description>Deterministic visual audit stories</description>${Array.from({ length: 30 }, (_, index) => {
  const number = index + 1;
  const title = number === 1
    ? "A deliberately long story title that verifies wrapping across narrow cards without clipping controls, metadata, summaries, or source names"
    : `Visual audit story ${String(number).padStart(2, "0")} with distinct deterministic content`;
  return `<item><guid>visual-audit-${number}</guid><title>${title}</title><link>http://127.0.0.1:${port}/article/visual-audit-${number}</link><comments>http://127.0.0.1:${port}/discussion/visual-audit-${number}</comments><description>Story ${number} carries distinct deterministic content for pagination, ranking, wrapping, and responsive layout checks. The summary remains long enough to exercise several lines without relying on public services.</description><pubDate>Tue, ${String(number).padStart(2, "0")} Jul 2026 12:00:00 GMT</pubDate></item>`;
}).join("")}</channel></rss>`);
assert.equal((visualAuditFeed.toString().match(/<item>/g) ?? []).length, 30);
const actionRequests = [];

function json(response, value) {
  const body = Buffer.from(JSON.stringify(value));
  response.writeHead(200, { "content-type": "application/json", "content-length": body.length });
  response.end(body);
}

createServer(async (request, response) => {
  if (request.url === "/decision-rss.xml") {
    const body = Buffer.from(`<?xml version="1.0"?><rss version="2.0"><channel><title>Public software news</title><link>http://127.0.0.1:${port}/</link><description>Public software news</description><item><guid>decision-article</guid><title>Germany adopts open document formats</title><link>http://127.0.0.1:${port}/article/decision-article</link><description>Germany approved a new public software procurement rule and will migrate office software to open document formats.</description></item><item><guid>decision-product</guid><title>Company launches a new laptop</title><link>http://127.0.0.1:${port}/article/decision-product</link><description>A company announced its new laptop, including its features and starting price.</description></item></channel></rss>`);
    response.writeHead(200, { "content-type": "application/rss+xml", "content-length": body.length });
    response.end(body);
    return;
  }
  if (request.url === "/article/decision-article") {
    const body = Buffer.from('<html><head><title>Germany adopts open document formats</title></head><body><article><h1>Germany adopts open document formats</h1><p>Germany approved a new public software procurement rule. Government agencies will migrate office software to open document formats, beginning with a pilot program in October.</p><p>The policy sets common standards for exchanging documents between agencies and their suppliers.</p></article></body></html>');
    response.writeHead(200, { "content-type": "text/html", "content-length": body.length });
    response.end(body);
    return;
  }
  if (request.url === "/article/decision-product") {
    const body = Buffer.from('<html><head><title>Company launches a new laptop</title></head><body><article><h1>Company launches a new laptop</h1><p>A company announced a brand new laptop today. It highlighted the processor, the starting price, and the date when customers can place orders.</p><p>The device will be available in two colors and supports external displays.</p></article></body></html>');
    response.writeHead(200, { "content-type": "text/html", "content-length": body.length });
    response.end(body);
    return;
  }
  if (request.url === "/rss.xml") {
    response.writeHead(200, { "content-type": "application/rss+xml", "content-length": feed.length, etag: '"rill-fixture-1"' });
    response.end(feed);
    return;
  }
  if (request.url === "/large-rss.xml") {
    response.writeHead(200, { "content-type": "application/rss+xml", "content-length": largeFeed.length, etag: '"rill-large-fixture-1"' });
    response.end(largeFeed);
    return;
  }
  if (request.url === "/visual-audit-rss.xml") {
    response.writeHead(200, { "content-type": "application/rss+xml", "content-length": visualAuditFeed.length, etag: '"rill-visual-audit-1"' });
    response.end(visualAuditFeed);
    return;
  }
  if (request.url?.startsWith("/article/")) {
    const title = request.url.split("/").at(-1)?.replaceAll("-", " ") ?? "fixture article";
    const body = Buffer.from(`<html><head><title>${title}</title></head><body><article><h1>${title}</h1><p>This deterministic fixture article contains enough concrete text for extraction, summaries, embeddings, clustering, and browser tests.</p><p>It never requires public network access or credentials.</p></article></body></html>`);
    response.writeHead(200, { "content-type": "text/html; charset=utf-8", "content-length": body.length });
    response.end(body);
    return;
  }
  if (request.url === "/v1/embeddings") {
    let raw = "";
    for await (const chunk of request) raw += chunk;
    const input = JSON.parse(raw || "{}").input ?? [];
    json(response, { data: input.map((value, index) => ({ index, embedding: [...createHash("sha256").update(String(value)).digest()].map(byte => (byte - 127.5) / 127.5) })) });
    return;
  }
  if (request.url === "/v1/chat/completions") {
    let raw = "";
    for await (const chunk of request) raw += chunk;
    const messages = JSON.parse(raw || "{}").messages ?? [];
    const prompt = messages.at(-1)?.content ?? "";
    let content = `Fixture summary ${createHash("sha256").update(prompt).digest("hex").slice(0, 8)} reports a concrete change with deterministic implementation detail.`;
    if (prompt.startsWith("Summarize this article")) {
      const system = messages[0]?.content ?? "";
      const presentation = system.includes("#/$defs/text") && !system.includes("#/$defs/markdown")
        ? { version: 1, card: { kind: "text", text: prompt.split("\nText:\n").at(-1) } }
        : null;
      content = JSON.stringify({ include: true, summary: content, tags: ["technology"], presentation });
    }
    if (prompt.startsWith("Stream: ")) {
      const candidates = JSON.parse(prompt.split("\nCandidates JSON:\n").at(-1));
      content = JSON.stringify({ requestId: "fixture-chat-rank", ranked: candidates.reverse().map((candidate) => ({ storyId: candidate.storyId, score: 0.9 })) });
    }
    if (prompt.startsWith("Classify a possible link collection.")) {
      const allowedUrls = prompt.split("\nAllowed URLs: ").at(-1)?.split("\n").filter(Boolean) ?? [];
      content = JSON.stringify({
        isCollection: allowedUrls.length > 1,
        confidence: allowedUrls.length > 1 ? 0.99 : 0.1,
        entries: allowedUrls.map((url, index) => ({
          url,
          titleHint: `Fixture link ${index + 1}`,
          commentary: `Fixture commentary ${index + 1}`,
          authorHint: null,
          confidence: 0.99
        }))
      });
    }
    json(response, { choices: [{ message: { content } }] });
    return;
  }
  if (request.url === "/rank") {
    let raw = "";
    for await (const chunk of request) raw += chunk;
    const input = JSON.parse(raw || "{}");
    json(response, { requestId: "fixture-rank", ranked: (input.candidates ?? []).map((candidate, index) => ({ storyId: candidate.storyId, score: 1 - index / 100, features: { fixture: 1 } })) });
    return;
  }
  if (request.url === "/action/requests") {
    if (request.method === "DELETE") actionRequests.length = 0;
    json(response, actionRequests);
    return;
  }
  if (request.url === "/action") {
    let raw = "";
    for await (const chunk of request) raw += chunk;
    actionRequests.push({ method: request.method, headers: request.headers, body: JSON.parse(raw || "null") });
    json(response, { accepted: true });
    return;
  }
  if (request.url === "/feedback") {
    json(response, { accepted: true });
    return;
  }
  if (["/health", "/v1/models"].includes(request.url ?? "")) {
    json(response, { ready: true, data: [] });
    return;
  }
  response.writeHead(404).end();
}).listen(port, "127.0.0.1", () => {
  process.stdout.write(`Rill fixture server listening on http://127.0.0.1:${port}\n`);
});
