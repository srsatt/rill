import { expect, test } from "@playwright/test";

const fixtureUrl = `http://127.0.0.1:${process.env.RILL_E2E_FIXTURE_PORT ?? "3011"}`;

interface ProbeWindow extends Window {
  __rillRootReplaced?: boolean;
}

async function login(page: import("@playwright/test").Page) {
  await page.goto("/login");
  await page.getByLabel("Username or email").fill("admin");
  await page.getByLabel("Password").fill("rill-e2e-password");
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page).toHaveURL(/\/digests$/);
}

async function loginFreshReader(page: import("@playwright/test").Page) {
  await login(page);
  const csrf = await page.evaluate(() => document.cookie.split("; ").find((value) => value.startsWith("rill_csrf="))?.slice("rill_csrf=".length) ?? "");
  const username = `reader-${crypto.randomUUID()}`;
  const created = await page.request.post("/api/v1/admin/users", { headers: { origin: new URL(page.url()).origin, "x-csrf-token": csrf }, data: { username, password: "rill-reader-password", role: "user" } });
  expect(created.status()).toBe(201);
  await page.context().clearCookies();
  await page.goto("/login");
  await page.getByLabel("Username or email").fill(username);
  await page.getByLabel("Password").fill("rill-reader-password");
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page).toHaveURL(/\/digests$/);
}

test("LLM discovery links to the API documentation", async ({ request }) => {
  const index = await request.get("/llms.txt");
  expect(index.ok()).toBe(true);
  expect(index.headers()["content-type"]).toContain("text/plain");
  const indexText = await index.text();
  expect(indexText).toContain("[API guide](docs/api.md)");
  expect(indexText).toContain("[OpenAPI document](docs/openapi.yaml)");
  for (const route of ["GET /email-connections", "POST /email-connections", "DELETE /email-connections/{id}",
    "POST /sources/email", "POST /sources/{source_id}/summary-enabled", "POST /sources/{source_id}/preview",
    "GET /streams/{slug}/feed", "POST /stories/{story_id}/feedback"]) {
    expect(indexText).toContain(route);
  }
  const guide = await request.get("/docs/api.md");
  expect(guide.ok()).toBe(true);
  expect(guide.headers()["content-type"]).toContain("text/markdown");
  const guideText = await guide.text();
  expect(guideText).toContain("POST /api/v1/auth/login");
  const spec = await request.get("/docs/openapi.yaml");
  expect(spec.ok()).toBe(true);
  const yaml = await spec.text();
  for (const field of ["connectionId", "emailFilters", "cardTypes", "presentation", "unread", "markRead"]) {
    expect(indexText).toContain(field);
    expect(guideText).toContain(field);
    expect(yaml).toContain(field);
  }
});

test("device pairing code is single-use and token is revocable", async ({ page }) => {
  await login(page);
  const origin = new URL(page.url()).origin;
  const csrf = (await page.context().cookies()).find((cookie) => cookie.name === "rill_csrf")?.value;
  expect(csrf).toBeTruthy();
  const headers = { Origin: origin, "X-CSRF-Token": csrf! };
  const created = await page.request.post("/api/v1/reader/pairing-codes", { headers, data: { label: "Sticky test" } });
  expect(created.ok()).toBe(true);
  const { code } = await created.json() as { code: string };
  const paired = await page.request.post("/api/v1/device/pair", { data: { code } });
  expect(paired.ok()).toBe(true);
  const { token, deviceId } = await paired.json() as { token: string; deviceId: string };
  expect((await page.request.get("/api/v1/device/feed", { headers: { Authorization: `Bearer ${token}` } })).status()).toBe(200);
  await page.goto("/sources");
  const beforePreview = (await (await page.request.get("/api/v1/sources")).json()).length;
  await page.getByRole("textbox", { name: "Source link" }).fill(`${fixtureUrl}/rss.xml`);
  await page.getByRole("button", { name: "Add source" }).click();
  await expect(page.getByLabel("Source type")).toHaveValue("rss");
  expect((await (await page.request.get("/api/v1/sources")).json()).length).toBe(beforePreview);
  const form = page.locator("#rss-create");
  await form.getByLabel("Name").fill("Sticky fixture");
  await expect(form.getByLabel("Feed URL")).toHaveValue(`${fixtureUrl}/rss.xml`);
  await form.getByRole("button", { name: "Add feed" }).click();
  await page.locator(".source-row").filter({ hasText: "Sticky fixture" }).click();
  await page.locator("#source-manager-detail").getByRole("button", { name: "Fetch now" }).click();
  let storyId = "";
  await expect.poll(async () => {
    const response = await page.request.get("/api/v1/device/feed", { headers: { Authorization: `Bearer ${token}` } });
    const feed = await response.json() as { stories: Array<{ storyId: string; title: string }> };
    storyId = feed.stories.find((story) => story.title === "Germany changes public software procurement")?.storyId ?? "";
    return storyId;
  }, { timeout: 20_000 }).not.toBe("");
  const article = await page.request.get(`/api/v1/device/stories/${storyId}`, { headers: { Authorization: `Bearer ${token}` } });
  expect(article.status()).toBe(200);
  expect((await article.json()).storyId).toBe(storyId);
  expect((await page.request.get("/api/v1/device/feed", { headers: { Authorization: "Bearer invalid" } })).status()).toBe(401);
  expect((await page.request.post("/api/v1/device/pair", { data: { code } })).ok()).toBe(false);
  expect((await page.request.delete(`/api/v1/reader/devices/${deviceId}`, { headers })).status()).toBe(204);
  expect((await page.request.get("/api/v1/device/feed", { headers: { Authorization: `Bearer ${token}` } })).status()).toBe(401);
});

test("development login accepts localhost but rejects unrelated origins", async ({ request }) => {
  const form = { login: "admin", password: "rill-e2e-password" };
  const accepted = await request.post("/login", { form, headers: { Origin: "http://localhost:3000" }, maxRedirects: 0 });
  expect(accepted.status()).toBe(303);
  const rejected = await request.post("/login", { form, headers: { Origin: "http://untrusted.example" }, maxRedirects: 0 });
  expect(rejected.status()).toBe(403);
});

test("stored theme applies before page modules load", async ({ page }) => {
  await login(page);
  await page.addInitScript(() => localStorage.setItem("rill-theme", "dark"));
  await page.route("**/assets/*.js", (route) => route.abort());
  await page.goto("/stream/all", { waitUntil: "domcontentloaded" });
  await expect(page.locator("html")).toHaveClass(/dark/);
  await expect(page.locator("html")).toHaveCSS("color-scheme", "dark");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(24, 24, 27)");
});

test("light theme avoids a dark initial canvas", async ({ page }) => {
  await login(page);
  await page.evaluate(() => localStorage.setItem("rill-theme", "light"));
  await page.emulateMedia({ colorScheme: "dark" });
  await page.route("**/assets/*.js", (route) => route.abort());
  await page.goto("/stream/all", { waitUntil: "domcontentloaded" });
  await expect(page.locator("html")).toHaveCSS("color-scheme", "light");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
});

test("catalog lets a reader select feeds without duplicating them", async ({ page }) => {
  await login(page);
  await page.goto("/sources");
  await page.getByRole("button", { name: "Add source" }).click();
  await page.getByLabel("Source type").selectOption("catalog");
  const form = page.locator("#feed-catalog");
  const feed = form.getByLabel("Simon Willison");
  await expect(feed).toBeVisible();
  await feed.check();
  await form.getByRole("button", { name: "Add selected feeds" }).click();
  await expect(form.locator("[role=status]")).toContainText("Added 1; already followed 0");
  await expect(page.locator(".source-row").filter({ hasText: "Simon Willison" })).toHaveCount(1);
  await feed.check();
  await form.getByRole("button", { name: "Add selected feeds" }).click();
  await expect(form.locator("[role=status]")).toContainText("Added 0; already followed 1");
  await expect(page.locator(".source-row").filter({ hasText: "Simon Willison" })).toHaveCount(1);
  await page.locator("#source-dialog-close").click();
  await page.locator(".source-row").filter({ hasText: "Simon Willison" }).click();
  page.once("dialog", (dialog) => void dialog.dismiss());
  await page.locator("#source-manager-detail").getByRole("button", { name: "Remove" }).click();
  await expect(page.locator(".source-row").filter({ hasText: "Simon Willison" })).toHaveCount(1);
  page.once("dialog", (dialog) => void dialog.accept());
  await page.locator("#source-manager-detail").getByRole("button", { name: "Remove" }).click();
  await expect(page.locator(".source-row").filter({ hasText: "Simon Willison" })).toHaveCount(0);
});

test("reader language and source summary settings persist", async ({ page }) => {
  await login(page);
  await page.goto("/settings/readers");
  const language = page.getByLabel("Summary language");
  await language.fill("Russian");
  await page.getByRole("button", { name: "Save preferences" }).click();
  await expect(page.locator("#preferences-status")).toHaveText("Saved.");
  await page.reload();
  await expect(language).toHaveValue("Russian");

  await page.goto("/sources");
  await page.getByRole("button", { name: "Add source" }).click();
  await page.getByLabel("Source type").selectOption("catalog");
  const form = page.locator("#feed-catalog");
  await form.getByLabel("Karpathy").check();
  await form.getByRole("button", { name: "Add selected feeds" }).click();
  await expect(form.locator("[role=status]")).toContainText("Added 1");
  await page.locator("#source-dialog-close").click();
  await page.locator(".source-row").filter({ hasText: "Karpathy" }).click();
  await page.getByRole("tab", { name: "AI", exact: true }).click();
  await page.getByLabel("Bilingual", { exact: true }).uncheck();
  await page.getByLabel("Generate AI summaries").uncheck();
  await page.getByRole("button", { name: "Save summary setting" }).click();
  await expect(page.locator("#source-panel-AI [role=status]").first()).toHaveText("Saved.");
  await page.reload();
  await page.locator(".source-row").filter({ hasText: "Karpathy" }).click();
  await page.getByRole("tab", { name: "AI", exact: true }).click();
  await expect(page.getByLabel("Generate AI summaries")).not.toBeChecked();
  await expect(page.getByLabel("Bilingual", { exact: true })).not.toBeChecked();
  await expect(page.getByLabel("Markdown", { exact: true })).toBeChecked();
  await page.getByRole("tab", { name: "General" }).click();
  page.once("dialog", (dialog) => void dialog.accept());
  await page.locator("#source-manager-detail").getByRole("button", { name: "Remove" }).click();
});

test("one saved mailbox supplies two independent email sources", async ({ page }) => {
  await loginFreshReader(page);
  await page.goto("/sources");
  const connect = page.locator("#email-connect");
  const source = page.locator("#email-create");
  for (const name of ["Weekly science", "Daily news"]) {
    await page.getByRole("button", { name: "Add source" }).click();
    await page.getByLabel("Source type").selectOption("email");
    if (name === "Weekly science") {
      await expect(source).toBeHidden();
      await connect.locator("[name=host]").fill("127.0.0.1");
      await connect.locator("[name=port]").fill("1");
      await connect.locator("[name=username]").fill("reader@example.org");
      await connect.locator("[name=password]").fill("test-only-password");
      await connect.locator("button[type=submit]").click();
    }
    await expect(source).toBeVisible();
    await expect(connect).toBeHidden();
    await expect(source.locator("[name=connectionId] option")).toHaveCount(1);
    await source.locator("[name=name]").fill(name);
    await source.locator("[name=folders]").fill("INBOX, Reports");
    await source.locator("[name=sender]").fill("news@example.org");
    await source.locator("[name=tag]").fill(name.split(" ")[0]);
    await source.locator("button[type=submit]").click();
    await page.locator(".source-row").filter({ hasText: name }).click();
    await expect(page.locator("#source-panel-General")).toContainText("INBOX, Reports · From news@example.org · Keyword “" + name.split(" ")[0] + "”");
    await page.locator("#source-dialog-close").click();
  }
  const connections = await (await page.request.get("/api/v1/email-connections")).json();
  expect(connections).toEqual([{ id: expect.any(String), username: "reader@example.org", host: "127.0.0.1", port: 1, sources: 2 }]);
  const csrf = (await page.context().cookies()).find(cookie => cookie.name === "rill_csrf")!.value;
  const removal = await page.request.delete("/api/v1/email-connections/" + connections[0].id,
    { headers: { origin: new URL(page.url()).origin, "x-csrf-token": csrf } });
  expect(removal.status()).toBe(409);
});

test("authenticated Solid feed hydrates in place", async ({ page }) => {
  await loginFreshReader(page);
  const consoleErrors: string[] = [];
  const failedAssets: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("requestfailed", (request) => {
    if (request.url().includes("/static/")) failedAssets.push(request.url());
  });
  await page.addInitScript(() => {
    const probe = window as ProbeWindow;
    probe.__rillRootReplaced = false;
    let originalRoot: Element | null = null;
    new MutationObserver(() => {
      const currentRoot = document.getElementById("rill-root");
      if (!originalRoot && currentRoot) originalRoot = currentRoot;
      if (originalRoot && (currentRoot !== originalRoot || !originalRoot.isConnected)) {
        probe.__rillRootReplaced = true;
      }
    }).observe(document, { childList: true, subtree: true });
  });

  await page.goto("/stream/all", { waitUntil: "networkidle" });
  await expect(page.getByRole("heading", { name: "All", includeHidden: true })).toHaveClass(/sr-only/);
  await expect(page.getByRole("heading", { name: "Give Rill one good source" })).toBeVisible();
  const toolbar = page.locator("[data-feed-toolbar-enhancement][data-enhanced=true]");
  await expect(toolbar).toBeVisible();
  const filters = toolbar.locator("summary[aria-label='Filters']");
  await expect(filters).toBeVisible();
  await expect(filters).toHaveAttribute("aria-label", "Filters");
  await expect(filters).toHaveText("");
  await expect(toolbar.locator("summary[aria-label='Search']")).toBeVisible();
  const storyListTop = (await page.locator("[data-story-list]").boundingBox())?.y;
  await filters.click();
  await expect(page.getByRole("link", { name: "All", exact: true }).last()).toHaveAttribute("aria-current", "page");
  await expect(page.getByLabel("Filter loaded stories")).toBeHidden();
  await toolbar.locator("summary[aria-label='Search']").click();
  await expect(page.getByLabel("Filter loaded stories")).toBeVisible();
  expect((await page.locator("[data-story-list]").boundingBox())?.y).toBe(storyListTop);
  const tagAlignment = await page.evaluate(() => {
    const tags = document.createElement("div");
    tags.className = "story-tags";
    tags.innerHTML = '<a class="topic-link">layout</a>';
    document.querySelector("[data-story-list]")?.append(tags);
    const text = tags.querySelector("a")?.firstChild;
    if (!text) return Number.POSITIVE_INFINITY;
    const range = document.createRange();
    range.selectNode(text);
    const difference = Math.abs(range.getBoundingClientRect().x - tags.getBoundingClientRect().x);
    tags.remove();
    return difference;
  });
  expect(tagAlignment).toBeLessThan(1);
  const styles = await page.locator('link[rel="stylesheet"]').evaluateAll((links) => links.map((link) => (link as HTMLLinkElement).sheet !== null));
  expect(styles.length).toBeGreaterThanOrEqual(2);
  expect(styles.every(Boolean)).toBe(true);

  expect(await page.evaluate(() => (window as ProbeWindow).__rillRootReplaced)).toBe(false);
  expect(consoleErrors).toEqual([]);
  expect(failedAssets).toEqual([]);
});

test("modern shell reflows at 320px and exposes a keyboard-safe mobile sheet", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 760 });
  await login(page);
  await page.goto("/stream/all", { waitUntil: "networkidle" });
  await expect(page.locator("[data-mobile-nav-enhancement][data-enhanced=true]")).toBeVisible();

  const menu = page.getByRole("button", { name: "Menu" });
  await expect(menu).toBeVisible();
  const menuBox = await menu.boundingBox();
  expect(menuBox?.width).toBeGreaterThanOrEqual(44);
  expect(menuBox?.height).toBeGreaterThanOrEqual(44);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);

  await menu.click();
  await expect(page.getByRole("dialog", { name: "Rill navigation" })).toBeVisible();
  await expect(page.getByRole("dialog").getByRole("link", { name: "Settings" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(menu).toBeFocused();
  for (const route of ["/search", "/favorites", "/history", "/sources", "/digests", "/settings/digests", "/settings/readers", "/admin", "/reader"]) {
    await page.goto(route, { waitUntil: "networkidle" });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth), route).toBe(true);
  }
});

test("modern shell starts with a skip link and named navigation landmarks", async ({ page }) => {
  await login(page);
  await page.goto("/stream/all", { waitUntil: "networkidle" });
  await page.keyboard.press("Tab");
  const skipLink = page.getByRole("link", { name: "Skip to main content" });
  await expect(skipLink).toBeFocused();
  await expect(skipLink).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.locator("#main-content")).toBeFocused();
  await expect(page.getByRole("navigation", { name: "Main navigation" })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Streams" })).toBeVisible();
  const sidebarBox = await page.locator(".app-sidebar").boundingBox();
  const accountBox = await page.locator(".account-menu > summary").boundingBox();
  expect(sidebarBox).not.toBeNull();
  expect(accountBox).not.toBeNull();
  expect((accountBox?.x ?? 0) - (sidebarBox?.x ?? 0)).toBeLessThan(32);
});

test("account theme picker persists light and dark choices", async ({ page }) => {
  await login(page);
  await page.locator(".account-menu > summary").click();
  const menu = page.locator(".account-menu-content");
  for (const destination of ["Settings", "Administration"]) await expect(menu.getByRole("link", { name: destination, exact: true })).toBeVisible();
  await expect(menu.getByRole("link", { name: "Sources", exact: true })).toHaveCount(0);
  await expect(menu.getByRole("link", { name: "Reader mode", exact: true })).toHaveCount(0);
  await menu.getByRole("switch", { name: "Dark theme" }).check();
  await expect(page.locator("html")).toHaveClass(/dark/);

  await page.reload();
  await expect(page.locator("html")).toHaveClass(/dark/);
  await page.locator(".account-menu > summary").click();
  await menu.getByRole("switch", { name: "Dark theme" }).uncheck();
  await expect(page.locator("html")).not.toHaveClass(/dark/);
});

test("reader pairing and feed work with JavaScript disabled", async ({ browser, page }) => {
  await loginFreshReader(page);
  const consoleErrors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  await page.goto("/settings/readers", { waitUntil: "networkidle" });
  await page.getByRole("tab", { name: "Devices" }).click();
  await page.getByLabel("Device label").fill("Playwright reader");
  await page.getByRole("button", { name: "Create one-time code" }).click();
  const pairingText = await page.locator(".pairing-code strong").innerText();
  expect(consoleErrors).toEqual([]);

  const context = await browser.newContext({ javaScriptEnabled: false });
  const reader = await context.newPage();
  await reader.goto("/reader/pair");
  await reader.getByLabel("Pairing code").fill(pairingText);
  await reader.getByRole("button", { name: "Pair reader" }).click();

  await expect(reader).toHaveURL(/\/reader$/);
  await expect(reader.getByRole("link", { name: "All" })).toHaveAttribute("aria-current", "page");
  await expect(reader.getByText("No stories yet.")).toBeVisible();
  await reader.getByRole("link", { name: "Digests" }).click();
  await expect(reader.getByRole("heading", { name: "Digests", exact: true })).toBeVisible();
  await expect(reader.getByText("No digests yet.")).toBeVisible();
  await expect(reader.locator("script")).toHaveCount(0);
  await context.close();
});

test("single-article digest commentary appears in both readers", async ({ page }) => {
  await loginFreshReader(page);
  await page.goto("/sources");
  await page.getByRole("button", { name: "Add source" }).click();
  await page.getByLabel("Source type").selectOption("push");
  await page.locator("#push-create").getByLabel("Name").fill("Curated test");
  await page.getByRole("button", { name: "Create push source" }).click();
  const url = await page.locator("#push-result").getByLabel("POST URL").inputValue();
  const token = await page.locator("#push-result").getByLabel("Token").inputValue();
  await expect(page.getByText("Save this token now. It will not be shown again.")).toBeVisible();
  const submitted = await page.request.post(url, { headers: { authorization: `Bearer ${token}` }, data: {
    id: "one", title: "Daily picks", items: [{ url: "https://example.com/curated-test", title: "Unique curated story", commentary: "Why this matters", content: "## Reliable transactions\n\nAn article about **reliable** database transactions and how they work in practice." }],
  } });
  expect(submitted.status()).toBe(202);
  const single = await page.request.post(`${url}/items`, { headers: { authorization: `Bearer ${token}` }, data: {
    url: "https://example.com/single-test", title: "Unique single story", content: "An individual article with useful information about software engineering and databases.",
  } });
  expect(single.status()).toBe(202);
  const singleSearch = await page.request.get("/api/v1/search?q=Unique%20single%20story");
  const singleStories = (await singleSearch.json()).filter((story: { canonicalUrl: string }) => story.canonicalUrl === "https://example.com/single-test");
  expect(singleStories).toHaveLength(1);
  expect(singleStories[0].title).toBe("Unique single story");
  const search = await page.request.get("/api/v1/search?q=Unique%20curated%20story");
  const stories = (await search.json()).filter((story: { canonicalUrl: string }) => story.canonicalUrl === "https://example.com/curated-test");
  expect(stories).toHaveLength(1);
  expect(stories[0].title).toBe("Unique curated story");
  await page.goto(`/story/${stories[0].storyId}`);
  await expect(page.locator(".article-body h2")).toHaveText("Reliable transactions");
  await expect(page.locator(".article-body strong")).toHaveText("reliable");
  await expect(page.getByText("Via Curated test in Daily picks: Why this matters")).toBeVisible();
  await page.goto(`/reader/story/${stories[0].storyId}`);
  await expect(page.getByText("Via Curated test in Daily picks: Why this matters")).toBeVisible();
  await page.goto("/digests");
  const imported = page.locator("#digest-editions .digest-feed-entry").filter({ hasText: "Daily picks" });
  await expect(imported).toBeVisible();
  await expect(imported.getByText("Why this matters")).toBeVisible();
  await page.locator('.digest-toolbar summary[aria-label="Filters"]').click();
  await page.getByLabel("Headlines only").check();
  await expect(imported.getByText("Why this matters")).toBeHidden();
  await page.reload();
  await expect(page.getByLabel("Headlines only")).toBeChecked();
  await page.locator('.digest-toolbar summary[aria-label="Filters"]').click();
  await page.getByLabel("Headlines only").uncheck();
  await page.locator('.digest-toolbar summary[aria-label="Filters"]').click();
  await expect(imported.getByText("Why this matters")).toBeVisible();
  const disclosure = imported.locator("summary");
  await disclosure.press("Enter");
  await expect(imported.getByText("Why this matters")).toBeHidden();
  await disclosure.press("Enter");
  await expect(imported.getByText("Why this matters")).toBeVisible();
  await imported.getByRole("button", { name: "Finish digest" }).click();
  await expect(imported.locator("summary")).toContainText("Finished");
  await page.reload();
  await expect(imported.locator("summary")).toContainText("Finished");
  await imported.locator("summary").click();
  await imported.getByRole("button", { name: "Reopen digest" }).click();
  await expect(imported.locator("summary")).not.toContainText("Finished");
  await imported.getByRole("button", { name: "Mark read" }).press("Space");
  await imported.getByRole("button", { name: "Mark unread" }).press("Space");
  await imported.getByRole("button", { name: "Mark read" }).press("Space");
  const updatedFeed = await (await page.request.get("/api/v1/streams/all/feed?limit=100")).json();
  expect(updatedFeed.stories.find((story: { id: string }) => story.id === stories[0].storyId)?.read).toBe(true);
  await expect(page.locator("#digest-editions").getByText("Unique single story")).toHaveCount(0);
  await page.goto("/sources");
  await page.locator(".source-row").filter({ hasText: "Curated test" }).click();
  await page.getByLabel("Show images in articles").check();
  await expect(page.locator("#source-panel-General [role=status]").filter({hasText:"Saved."})).toBeVisible();
  await page.getByRole("tab", { name: "AI", exact: true }).click();
  await expect(page.getByLabel("Raw item")).toBeEnabled();
  await page.getByRole("textbox", { name: "Processing instructions", exact: true }).fill("Mention the main result.");
  await page.getByRole("button", { name: "Try prompt" }).click();
  await expect(page.locator(".prompt-preview [role=status]")).toContainText(/Included|Filtered out/);
  await page.getByLabel("Plain text", { exact: true }).uncheck();
  await expect(page.locator(".prompt-preview [role=status]")).toBeEmpty();
  const draft = page.waitForRequest(request => request.url().endsWith("/preview"));
  await page.getByRole("button", { name: "Try prompt" }).click();
  expect((await draft).postDataJSON().cardTypes).toEqual(["entity", "markdown", "bilingual", "image"]);
  await expect(page.locator(".prompt-preview [role=status]")).toContainText(/Included|Filtered out/);
  await expect(page.locator(".prompt-preview [role=status]")).not.toContainText('"kind": "text"');
  await page.locator("#source-dialog-close").click();
  await page.locator(".source-row").filter({ hasText: "Curated test" }).click();
  await expect(page.getByLabel("Show images in articles")).toBeChecked();
  await page.getByRole("tab", { name: "AI", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Processing instructions", exact: true })).toHaveValue("");
  await page.getByRole("tab", { name: "General" }).click();
  const delivery = page.locator("#source-manager-detail").getByRole("combobox", { name: "Delivery" });
  await delivery.selectOption("feed");
  await expect(page.locator("#source-manager-detail").getByText("Saved.", { exact: true })).toBeVisible();
  expect(await (await page.request.get("/api/v1/digests/imported")).json()).toHaveLength(0);
  await page.goto("/stream/all");
  await expect(page.getByRole("link", { name: "Unique curated story" })).toBeVisible();
  await page.goto("/sources");
  await page.locator(".source-row").filter({ hasText: "Curated test" }).click();
  await expect(page.getByLabel("Show images in articles")).toBeChecked();
  await expect(delivery).toHaveValue("feed");
  await delivery.selectOption("digest");
  await expect(page.locator("#source-manager-detail").getByText("Saved.", { exact: true })).toBeVisible();
  expect(await (await page.request.get("/api/v1/digests/imported")).json()).toHaveLength(2);
});

test("large Reader digests paginate and mobile swipes save feedback with read state", async ({ page }) => {
  await loginFreshReader(page);
  const manifest = await page.locator('link[rel="manifest"]').getAttribute("href");
  const app = await (await page.request.get(manifest!)).json();
  expect(app.display).toBe("standalone");
  expect(app.start_url).toBe("/digests");
  for (const icon of app.icons) expect((await page.request.get("/static/" + icon.src)).ok()).toBe(true);
  const csrf = (await page.context().cookies()).find(cookie => cookie.name === "rill_csrf")!.value;
  const headers = { origin: new URL(page.url()).origin, "x-csrf-token": csrf };
  const source = await page.request.post("/api/v1/sources/push", { headers, data: { name: "Weekly" } });
  const { url, token } = await source.json();
  const items = Array.from({ length: 22 }, (_, i) => ({
    url: `https://example.com/weekly/${i}`, title: `Weekly report ${i}`, content: `## Weekly story ${i}\n\n**Public transit** and the news.\n\n<script>bad()</script>`
  }));
  expect((await page.request.post(url, { headers: { authorization: `Bearer ${token}` }, data: { id: "weekly", title: "Weekly", items } })).status()).toBe(202);
  await page.goto("/reader/digests");
  await expect(page.locator(".story-row")).toHaveCount(20);
  await page.getByRole("link", { name: "Older" }).click();
  await expect(page.locator(".story-row")).toHaveCount(2);
  await page.getByRole("button", { name: "Finish digest" }).click();
  await expect(page).toHaveURL(/page=2/);
  await expect(page.locator(".digest-meta")).toContainText("Finished");
  await page.locator(".digest-feed-entry summary").click();
  await expect(page.getByRole("button", { name: "Mark read" })).toHaveCount(2);
  await page.locator(".story-row").first().hover();
  await page.getByRole("button", { name: "Mark read" }).first().click();
  await expect(page).toHaveURL(/page=2/);
  await expect(page.getByRole("link", { name: "Newer" })).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await expect(page).toHaveURL(/\/digests$/);
  await page.getByRole("button", { name: "Unfinished" }).click();
  await expect(page.getByText("No unfinished digests.")).toBeVisible();
  await expect(page.locator(".mobile-header > a")).toHaveText("Rill");
  await page.getByRole("button", { name: "Menu" }).click();
  await page.getByRole("dialog").getByRole("link", { name: "Feed", exact: true }).click();
  await expect(page.locator(".mobile-header > a")).toHaveText("Rill");
  await page.waitForLoadState("networkidle");
  await expect(page.locator("[data-story-list]")).toHaveAttribute("data-unread", "false");
  const client = await page.context().newCDPSession(page);
  await client.send("Emulation.setTouchEmulationEnabled", { enabled: true });
  const swipe = async (direction: number) => {
    const row = page.locator(".story-row:visible").first();
    const id = await row.getAttribute("data-story-id");
    const box = await row.boundingBox();
    const y = Math.round(box!.y + 22);
    for (const dx of [0, 40, 145]) {
      await client.send("Input.dispatchTouchEvent", { type: dx ? "touchMove" : "touchStart", touchPoints: [{ x: 195 + direction * dx, y }] });
    }
    await client.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    return page.locator(`.story-row[data-story-id="${id}"]`);
  };
  for (const direction of [-1, 1, -1, 1]) {
    if (direction === -1 && await page.locator(".story-row[data-swiped]").count()) {
      await page.getByRole("button", { name: "Deck", exact: true }).click();
      await expect(page.locator(".story-row:visible")).toHaveCount(1);
      const current = page.locator("[data-current]");
      const id = await current.getAttribute("data-story-id");
      await current.getByRole("button", { name: "Read full story" }).click();
      await expect(current.locator(".article-body h2")).toContainText("Weekly story");
      await expect(current.locator(".article-body strong")).toHaveText("Public transit");
      await expect(current.locator(".article-body script")).toHaveCount(0);
      await current.getByRole("button", { name: "Show summary" }).click();
      await expect(current.locator(".article-body")).toHaveCount(0);
      await expect(current).toHaveAttribute("data-story-id", id!);
    }
    const row = await swipe(direction);
    await expect(row).toBeHidden();
    const story = await (await page.request.get("/api/v1/stories/" + await row.getAttribute("data-story-id"))).json();
    expect(story.read).toBe(true);
    expect(story.explicitFeedback).toBe(direction < 0 ? "dislike" : "like");
  }
  await page.getByRole("button", { name: "Unread", exact: true }).click();
  await expect(page.locator("[data-story-list]")).toHaveAttribute("data-unread", "true");
  await expect(page.getByRole("button", { name: "Deck", exact: true })).toHaveAttribute("aria-pressed", "true");
  const unreadRated = await swipe(-1);
  await expect(unreadRated).toBeHidden();
  const saved = await (await page.request.get("/api/v1/stories/" + await unreadRated.getAttribute("data-story-id"))).json();
  expect(saved).toMatchObject({ read: true, explicitFeedback: "dislike" });
  await expect(page.locator("[data-current]:visible")).toHaveCount(1);
  await page.getByRole("button", { name: "List", exact: true }).click();
  const untouched = await swipe(1);
  await expect(untouched).toBeVisible();
  await expect(untouched).toHaveAttribute("data-read", "false");

  for (const id of ["Morning", "Evening"]) {
    const articles = [1, 2].map(n => ({
      url: `https://example.com/${id}/${n}`, title: `${id} story ${n}`, content: `## ${id}\n\n**Update** ${n}\n\n${"longword".repeat(20)}`,
    }));
    expect((await page.request.post(url, { headers: { authorization: `Bearer ${token}` }, data: { id, title: id, items: articles } })).status()).toBe(202);
  }
  await page.goto("/digests");
  const firstEdition = page.locator(".digest-feed-entry:visible").first();
  const header = firstEdition.locator("summary");
  const tray = firstEdition.locator(".digest-swipe-actions");
  await expect(tray).toBeHidden();
  await header.click();
  await expect(firstEdition.locator("details")).not.toHaveAttribute("open");
  const slideHeader = async (direction: number) => {
    const box = await header.boundingBox();
    for (const dx of [0, 20, 52]) {
      await client.send("Input.dispatchTouchEvent", { type: dx ? "touchMove" : "touchStart", touchPoints: [{ x: 110 + direction * dx, y: Math.round(box!.y + 22) }] });
    }
    await client.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  await slideHeader(-1);
  await expect(tray.getByRole("button", { name: "Mark read" })).toBeVisible();
  await expect(firstEdition).toHaveAttribute("data-finished", "false");
  await expect(firstEdition.locator("details")).not.toHaveAttribute("open");
  await slideHeader(1);
  await expect(tray).toBeHidden();
  await slideHeader(-1);
  await tray.getByRole("button", { name: "Open as deck" }).click();
  const deck = page.locator(".digest-articles[data-deck]");
  const edition = page.locator("[data-digest-entry]:has([data-deck])");
  const first = await edition.getAttribute("data-digest-entry");
  await expect(page.locator(".story-row:visible")).toHaveCount(1);
  await deck.getByRole("button", { name: "Read full story" }).click();
  await expect(deck.locator(".article-body strong")).toHaveText("Update");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await deck.getByRole("button", { name: "Show summary" }).click();
  const rated = await swipe(1);
  await expect(rated).toHaveAttribute("data-read", "true");
  await expect(rated).toBeHidden();
  await expect(edition).toHaveAttribute("data-finished", "false");
  await expect(edition.getByText("2 of 2")).toBeVisible();
  await edition.getByRole("button", { name: "Next unread digest" }).click();
  await expect(page.locator(`[data-digest-entry="${first}"]`)).toHaveAttribute("data-finished", "true");
  await expect(edition.getByText("1 of 2")).toBeVisible();
  await expect(page).toHaveURL(/\/digests$/);
  await edition.getByRole("button", { name: "Next story" }).click();
  await expect(edition.getByText("2 of 2")).toBeVisible();
  await expect(edition.getByRole("button", { name: "Next unread digest" })).toHaveCount(0);
  await edition.getByRole("button", { name: "Back to list" }).click();
  await expect(deck).toHaveCount(0);
  await expect(page.locator(".story-row:visible")).toHaveCount(2);
  await slideHeader(-1);
  await tray.getByRole("button", { name: "Mark read" }).click();
  await expect(page.getByText("No unfinished digests.")).toBeVisible();
});

test("personal API tokens read, configure, and revoke account access", async ({ page, request }) => {
  await loginFreshReader(page);
  await page.goto("/settings/readers");
  await page.getByRole("tab", { name: "API access" }).click();
  const form = page.getByRole("form", { name: "Create API token" });
  const secret = page.getByLabel("API token", { exact: true });
  const create = async (name: string, scope: "read" | "setup") => {
    await form.getByLabel("Name").fill(name);
    await form.getByLabel("Access").selectOption(scope);
    await form.getByRole("button", { name: "Create token" }).click();
    await expect(secret).toBeVisible();
    const token = await secret.inputValue();
    expect(token.startsWith("rill_api_")).toBe(true);
    await page.getByRole("button", { name: "Done" }).click();
    await expect(secret).toBeHidden();
    expect(await secret.inputValue() === "").toBe(true);
    return { authorization: `Bearer ${token}` };
  };
  const read = await create("Reading client", "read");
  const setup = await create("Setup agent", "setup");
  const stream = { name: "Agent topic", slug: "agent-topic", filter: {} };
  expect((await request.get("/api/v1/feed", { headers: read })).ok()).toBe(true);
  expect((await request.post("/api/v1/streams", { headers: read, data: stream })).status()).toBe(403);
  expect((await request.post("/api/v1/streams", { headers: setup, data: stream })).ok()).toBe(true);
  expect((await request.post("/api/v1/digest-schedules", {
    headers: setup, data: { streamSlug: stream.slug, cron: "0 8 * * *", timezone: "Europe/Berlin", topN: 0 },
  })).ok()).toBe(true);
  const schedules = await (await request.get("/api/v1/digest-schedules", { headers: read })).json();
  expect(schedules).toEqual([expect.objectContaining({ streamSlug: stream.slug, topN: 0 })]);
  const source = await request.post("/api/v1/sources/push", { headers: setup, data: { name: "Agent source" } });
  expect(source.status()).toBe(201);
  const { id, url, token } = await source.json();
  expect((await request.post(`/api/v1/sources/${id}/name`, {
    headers: setup, data: { name: "Agent source renamed" },
  })).ok()).toBe(true);
  const item = { url: "https://example.com/agent-test", title: "Agent setup story" };
  expect((await request.post(`${url}/items`, { headers: setup, data: item })).status()).toBe(401);
  expect((await request.get("/api/v1/streams", { headers: { authorization: `Bearer ${token}` } })).status()).toBe(401);
  expect((await request.get("/api/v1/api-tokens", { headers: setup })).status()).toBe(401);
  expect((await request.get("/api/v1/admin/users", { headers: setup })).status()).toBe(401);
  const listing = await page.request.get("/api/v1/api-tokens");
  expect(listing.headers()["cache-control"]).toContain("no-store");
  const tokens = await listing.json();
  expect(tokens).toEqual(expect.arrayContaining([
    expect.objectContaining({ name: "Setup agent", scope: "setup" }),
    expect.objectContaining({ name: "Reading client", scope: "read" }),
  ]));
  expect(tokens.every((entry: object) => !("token" in entry) && !("tokenHash" in entry))).toBe(true);
  await page.reload();
  await page.getByRole("tab", { name: "API access" }).click();
  await expect(secret).toBeHidden();
  page.once("dialog", async (dialog) => dialog.accept());
  await page.getByRole("button", { name: "Revoke Setup agent" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Revoked Setup agent." })).toBeVisible();
  expect((await request.get("/api/v1/streams", { headers: setup })).status()).toBe(401);
  expect((await request.get("/api/v1/streams", { headers: read })).ok()).toBe(true);
});

test("scheduled topic digest selects new stories and unread feed excludes read stories", async ({ page, browser }) => {
  test.setTimeout(150_000);
  await loginFreshReader(page);
  const origin = new URL(page.url()).origin;
  const csrf = await page.evaluate(() => document.cookie.split("; ").find((value) => value.startsWith("rill_csrf="))?.slice("rill_csrf=".length) ?? "");
  const headers = { origin, "x-csrf-token": csrf };
  const stream = await page.request.post("/api/v1/streams", { headers, data: { name: "My scheduled topic", slug: "my-scheduled-topic", filter: {} } });
  expect(stream.ok()).toBe(true);
  const current = await (await page.request.get("/api/v1/streams")).json();
  const slugs = ["all", "my-scheduled-topic", ...current.map((item: { slug: string }) => item.slug).filter((slug: string) => !["all", "my-scheduled-topic"].includes(slug))];
  expect((await page.request.post("/api/v1/streams/reorder", { headers, data: { slugs } })).ok()).toBe(true);
  expect((await page.request.post("/api/v1/streams", { headers, data: { name: "Excluded topic", slug: "excluded-topic", filter: { includeTopics: ["never-matching-topic"] } } })).ok()).toBe(true);
  await page.goto("/settings/readers");
  await page.getByRole("tab", { name: "Streams" }).click();
  await page.locator("#stream-list .settings-list-row").filter({ hasText: "My scheduled topic" }).click();
  await page.getByLabel("Enable digest for this stream").check();
  await page.getByLabel("Describe the schedule").fill("Every morning at 8");
  await page.getByRole("button", { name: "Save digest settings" }).click();
  await expect(page.getByText("Interpret the schedule or enter it manually before saving.")).toBeVisible();
  await page.getByText("Manual schedule", { exact: true }).click();
  await page.getByLabel("Schedule (minute hour day month weekday)").fill("* * * * *");
  await page.getByLabel("Time zone").fill("Europe/Berlin");
  await page.getByLabel("Maximum articles").fill("3");
  await page.getByRole("button", { name: "Save digest settings" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Saved." })).toBeVisible();
  const nextDigest = page.getByText(/^Next scheduled:/);
  await expect(nextDigest).toContainText("Europe/Berlin");
  await page.getByLabel("Time zone").fill("UTC");
  await expect(nextDigest).toBeHidden();
  await page.getByLabel("Time zone").fill("Europe/Berlin");
  await expect(nextDigest).toBeVisible();
  const source = await page.request.post("/api/v1/sources/push", { headers, data: { name: "Scheduled test" } });
  expect(source.ok()).toBe(true);
  const { url, token } = await source.json();
  const pushed = await page.request.post(`${url}/items`, { headers: { authorization: `Bearer ${token}` }, data: { url: "https://example.com/scheduled-test", title: "Scheduled topic story", content: "An individual article with useful information about software engineering and databases." } });
  expect(pushed.status()).toBe(202);
  await expect.poll(async () => {
    const response = await page.request.get("/api/v1/digests");
    const editions = await response.json();
    return editions.some((edition: { streamSlug: string; items: { title: string }[] }) => edition.streamSlug === "my-scheduled-topic" && edition.items.some((item) => item.title === "Scheduled topic story"));
  }, { timeout: 125_000, intervals: [2_000] }).toBe(true);
  await page.goto("/stream/all");
  await expect(page.locator(".story-row").filter({ hasText: "Scheduled topic story" }).locator(".story-stream")).toHaveText("My scheduled topic");
  await page.goto("/digests");
  await expect(page.getByRole("link", { name: "Scheduled topic story" })).toBeVisible();
  await page.setViewportSize({ width: 320, height: 720 });
  const mobileEdition = page.locator(".digest-feed-entry").filter({ hasText: "Scheduled topic story" });
  const mobileWidth = await mobileEdition.evaluate((entry) => ({
    edition: entry.getBoundingClientRect().width,
    article: entry.querySelector(".story-row")?.getBoundingClientRect().width ?? 0,
  }));
  expect(mobileWidth.article).toBeGreaterThanOrEqual(mobileWidth.edition - 2);
  await page.setViewportSize({ width: 1280, height: 720 });
  await expect(page.locator("#digest-schedule-form")).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Manage schedules" })).toHaveCount(0);
  const batch = await page.request.post(url, { headers: { authorization: `Bearer ${token}` }, data: { id: "reader-digest", title: "Reader source digest", items: [{ url: "https://example.com/reader-digest", title: "Reader source article", commentary: "A useful source note", content: "An article about science and discoveries." }] } });
  expect(batch.status()).toBe(202);
  await expect.poll(async () => (await (await page.request.get("/api/v1/digests/imported")).json()).some((digest: { title: string }) => digest.title === "Reader source digest"), { timeout: 30_000 }).toBe(true);
  await page.goto("/digests");
  await page.locator(".stream-nav").getByRole("link", { name: "My scheduled topic" }).click();
  await expect(page.getByRole("heading", { name: "Reader source digest" })).toBeVisible();
  await expect(page).toHaveURL(/\/digests$/);
  await expect(page.getByLabel("Digest topic")).toHaveValue("my-scheduled-topic");
  await expect(page.getByRole("link", { name: "Scheduled topic story" })).toBeVisible();
  await page.locator('.digest-toolbar summary[aria-label="Filters"]').click();
  await page.getByRole("link", { name: "Schedules" }).click();
  await page.locator("#digest-stream").selectOption("my-scheduled-topic");
  await expect(page.getByLabel("Enable digest for this stream")).toBeChecked();
  await expect(page.getByLabel("Maximum articles")).toHaveValue("3");
  await page.getByRole("combobox", { name: "Schedule", exact: true }).selectOption("0 8,12,16,20 * * *");
  await page.getByRole("button", { name: "Save digest settings" }).click();
  await expect(page.locator("#digest-schedules")).toContainText("Every four hours");
  await page.getByRole("link", { name: "View digests" }).click();
  await expect(page.getByLabel("Digest topic")).toHaveValue("my-scheduled-topic");
  await page.goto("/digests?stream=excluded-topic");
  await expect(page.locator("#digest-editions")).not.toContainText("Loading digests");
  await expect(page.getByRole("heading", { name: "Reader source digest" })).toHaveCount(0);
  await page.goto("/settings/readers");
  await page.getByRole("tab", { name: "Devices" }).click();
  await page.getByLabel("Device label").fill("Digest reader");
  await page.getByRole("button", { name: "Create one-time code" }).click();
  const pairingCode = await page.locator(".pairing-code strong").innerText();
  const context = await browser.newContext({ javaScriptEnabled: false });
  const reader = await context.newPage();
  await reader.goto("/reader/pair");
  await reader.getByLabel("Pairing code").fill(pairingCode);
  await reader.getByRole("button", { name: "Pair reader" }).click();
  await reader.getByRole("link", { name: "Digests" }).click();
  await reader.getByRole("navigation", { name: "Digest streams" }).getByRole("link", { name: "My scheduled topic" }).click();
  await expect(reader.getByRole("heading", { name: "My scheduled topic" })).toBeVisible();
  await expect(reader.getByRole("link", { name: "Scheduled topic story" })).toHaveAttribute("href", /\/reader\/story\//);
  await expect(reader.getByText("Reader source digest")).toBeVisible();
  await expect(reader.getByText("A useful source note")).toBeVisible();
  await reader.getByRole("navigation", { name: "Digest streams" }).getByRole("link", { name: "Excluded topic" }).click();
  await expect(reader.getByText("Reader source digest")).toHaveCount(0);
  await reader.getByRole("navigation", { name: "Digest streams" }).getByRole("link", { name: "My scheduled topic" }).click();
  const editionStory = reader.locator("article").filter({ hasText: "Scheduled topic story" });
  const readerRead = editionStory.getByRole("button", { name: "Mark read" });
  await readerRead.focus();
  await expect(readerRead).toBeFocused();
  await reader.keyboard.press("Space");
  await expect(reader.locator("article").filter({ hasText: "Scheduled topic story" }).getByRole("button", { name: "Mark unread" })).toBeAttached();
  await expect(reader.locator("script")).toHaveCount(0);
  await context.close();
  const search = await page.request.get("/api/v1/search?q=Scheduled%20topic%20story");
  const stories = (await search.json()).filter((story: { canonicalUrl: string }) => story.canonicalUrl === "https://example.com/scheduled-test");
  expect(stories).toHaveLength(1);
  expect(stories[0].title).toBe("Scheduled topic story");
  await page.goto(`/story/${stories[0].storyId}`);
  await expect(page.locator(".article-topics a").first()).toBeVisible();
  const savedEditions = await (await page.request.get("/api/v1/digests")).json();
  expect(savedEditions.some((edition: { streamSlug: string; items: { title: string; read: boolean }[] }) => edition.streamSlug === "my-scheduled-topic" && edition.items.some((item) => item.title === "Scheduled topic story" && item.read))).toBe(true);
  const unread = await page.request.get("/api/v1/streams/my-scheduled-topic/feed?unread=true");
  const unreadFeed = await unread.json();
  expect(unreadFeed.stories.some((story: { id: string }) => story.id === stories[0].storyId)).toBe(false);
  await page.goto("/stream/my-scheduled-topic");
  await expect(page.locator(".story-row .story-tags")).toHaveCount(0);
  await page.getByRole("button", { name: "Unread", exact: true }).click();
  await expect(page.getByRole("button", { name: "Unread", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(page).toHaveURL(/\/stream\/my-scheduled-topic$/);
  expect(await page.evaluate(() => localStorage.getItem("rill-unread"))).toBe("true");
  await page.reload();
  await expect(page.getByText("Scheduled topic story")).toHaveCount(0);
});

test("source, story feedback, and stream management use the real API", async ({ page }) => {
  await loginFreshReader(page);

  expect((await page.request.delete(`${fixtureUrl}/action/requests`)).ok()).toBe(true);
  await page.goto("/settings/readers", { waitUntil: "networkidle" });
  await expect(page.locator("#user-preferences")).toHaveCSS("row-gap", "20px");
  await expect(page.locator("#user-preferences .settings-field-group").first()).toHaveCSS("row-gap", "8px");
  for (const tab of ["Streams", "Actions", "Devices"]) {
    await page.getByRole("tab", { name: tab, exact: true }).click();
    await expect(page.locator(".settings-panel:not([hidden]) .settings-collection")).toHaveCSS("border-top-width", "0px");
  }
  await page.getByRole("tab", { name: "Actions" }).click();
  const actionForm = page.locator("#favorite-action-create");
  await actionForm.getByLabel("Name", { exact: true }).fill("Fixture favorite action");
  await actionForm.getByLabel("Destination URL").fill(`${fixtureUrl}/action`);
  await actionForm.locator("summary", { hasText: "Advanced request options" }).click();
  await actionForm.getByLabel("JSON body template").fill('{"url":"${story.url}","title":"${story.title}","eventId":"${eventId}"}');
  await actionForm.getByLabel("Private header name").fill("X-E2E-Token");
  await actionForm.getByLabel("Private header value").fill("private-test-value");
  await actionForm.getByRole("button", { name: "Add favorite action" }).click();
  await expect(page.getByRole("heading", { name: "Fixture favorite action" })).toBeVisible();

  await page.goto("/sources", { waitUntil: "networkidle" });
  const rssForm = page.locator("#rss-create");
  await expect(rssForm).toBeHidden();
  await page.getByRole("button", { name: "Add source" }).click();
  await page.getByLabel("Source type").selectOption("rss");
  await rssForm.getByLabel("Name").fill("Fixture RSS");
  await rssForm.getByLabel("Feed URL").fill(`${fixtureUrl}/rss.xml`);
  await rssForm.getByRole("button", { name: "Add feed" }).click();
  const source = page.locator(".source-row").filter({ hasText: "Fixture RSS" });
  await expect(source).toBeVisible();
  await source.click();
  const sourceDetail = page.locator("#source-manager-detail");
  await expect(page.locator(".configured-sources .settings-browser")).toHaveCSS("min-height", "0px");
  await expect(sourceDetail.getByRole("button", { name: "Remove" })).toHaveClass(/source-remove-action/);
  expect(await page.locator(".source-method").first().locator("summary").evaluate((element) => getComputedStyle(element, "::after").content)).not.toBe("none");
  await sourceDetail.getByRole("button", { name: "Fetch now" }).click();

  await expect.poll(async () => {
    await page.goto("/stream/all");
    return page.getByRole("link", { name: "Germany changes public software procurement" }).count();
  }, { timeout: 20_000 }).toBe(1);
  const storyTitle = page.getByRole("link", { name: "Germany changes public software procurement" });
  const storyCard = page.locator(".story-row").filter({ has: storyTitle });
  await expect(storyCard.locator(".story-source-link")).toHaveAttribute("href", `${fixtureUrl}/article/direct`);
  await storyCard.scrollIntoViewIfNeeded();
  const cardBeforeHover = await storyCard.boundingBox();
  expect(cardBeforeHover).not.toBeNull();
  await storyCard.hover();
  await page.waitForTimeout(250);
  const cardAfterHover = await storyCard.boundingBox();
  expect(cardAfterHover?.x).toBe(cardBeforeHover?.x);
  expect(cardAfterHover?.y).toBe(cardBeforeHover?.y);
  const readDot = storyCard.getByRole("button", { name: "Mark read" });
  await readDot.focus();
  await page.keyboard.press("Space");
  await expect(storyCard.getByRole("button", { name: "Mark unread" })).toHaveAttribute("aria-busy", "false");
  await expect(storyCard.getByRole("button", { name: "Mark unread" })).toBeFocused();
  await page.keyboard.press("Space");
  await expect(storyCard.getByRole("button", { name: "Mark read" })).toBeFocused();
  await page.mouse.move(0, 0);
  let release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  await page.route("**/read-state", async route => { await pending; await route.continue(); }, { times: 1 });
  await storyCard.hover();
  await expect(readDot).toHaveAttribute("aria-busy", "true");
  expect(await storyCard.boundingBox()).toEqual(cardBeforeHover);
  release();
  await expect(storyCard.getByRole("button", { name: "Mark unread" })).toBeVisible({ timeout: 5000 });
  await storyCard.getByRole("button", { name: "Mark unread" }).click();
  await expect(storyCard.getByRole("button", { name: "Mark read" })).toBeVisible();
  await storyTitle.click();
  await expect(page.getByRole("link", { name: "Open original" })).toHaveAttribute("href", `${fixtureUrl}/article/direct`);
  await expect(page.getByRole("link", { name: "Discussion" })).toHaveAttribute("href", `${fixtureUrl}/discussion/direct`);
  for (const feedback of ["Like", "Dislike", "Favorite"]) {
    const response = page.waitForResponse((candidate) =>
      candidate.url().includes("/feedback") && candidate.request().method() === "POST");
    await page.getByRole("button", { name: feedback, exact: true }).click();
    expect((await response).ok()).toBe(true);
  }
  await expect.poll(async () => {
    const response = await page.request.get(`${fixtureUrl}/action/requests`);
    return await response.json();
  }, { timeout: 20_000 }).toEqual([
    expect.objectContaining({
      method: "POST",
      headers: expect.objectContaining({ "idempotency-key": expect.any(String), "x-e2e-token": "private-test-value" }),
      body: expect.objectContaining({
        url: `${fixtureUrl}/article/direct`,
        title: "Germany changes public software procurement",
        eventId: expect.any(String),
      }),
    }),
  ]);

  await page.goto("/settings/readers", { waitUntil: "networkidle" });
  await page.getByRole("tab", { name: "Streams" }).click();
  await page.getByRole("button", { name: "Add stream" }).click();
  const streamForm = page.locator("#stream-create");
  await streamForm.getByLabel("Stream name").fill("Fixture stream");
  await streamForm.getByLabel("AI summary instructions").fill("Focus on benchmarks.");
  await streamForm.getByLabel("What belongs here?").fill("Systems implementation details");
  await streamForm.locator("summary", { hasText: "Advanced tag filters" }).click();
  await streamForm.getByLabel("Include topics").fill("rust, wasm");
  await streamForm.getByLabel("Exclude topics").fill("sponsored");
  await streamForm.getByRole("button", { name: "Create stream" }).click();
  await expect(page.locator(".stream-nav").getByRole("link", { name: "Fixture stream" })).toBeVisible();
  let stream = page.locator(".settings-list-entry").filter({ has: page.getByRole("button", { name: /Fixture stream/ }) });
  const technologyStream = page.locator(".settings-list-entry").filter({ has: page.getByRole("button", { name: /Technology/ }) });
  const transfer = await page.evaluateHandle(() => new DataTransfer());
  await stream.locator(".stream-drag-handle").dispatchEvent("dragstart", { dataTransfer: transfer });
  await technologyStream.dispatchEvent("drop", { dataTransfer: transfer });
  await expect(page.locator("#stream-list .settings-list-row").nth(0)).toContainText("All");
  await expect(page.locator("#stream-list .settings-list-row").nth(1)).toContainText("Fixture stream");
  await page.locator("#stream-list .settings-list-row").filter({ hasText: "Fixture stream" }).click();
  const streamDetail = page.locator("#stream-detail");
  await expect(streamDetail.getByLabel("AI summary instructions")).toHaveValue("Focus on benchmarks.");
  await expect(streamDetail.getByLabel("Include topics")).toHaveValue("rust, wasm");
  await expect(streamDetail.getByLabel("Exclude topics")).toHaveValue("sponsored");
  await streamDetail.getByLabel("Stream color").fill("#a12b34");
  await expect(streamDetail.getByRole("status").filter({ hasText: "Saved." })).toBeVisible();
  expect((await (await page.request.get("/api/v1/stream-colors")).json())["fixture-stream"]).toBe("#a12b34");
  await streamDetail.getByLabel("Name").fill("Fixture engineering");
  await streamDetail.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.locator(".stream-nav").getByRole("link", { name: "Fixture engineering" })).toBeVisible();
  await page.goto("/stream/all");
  await expect(page.locator('[data-stream-color="fixture-stream"] .stream-dot').first()).toHaveCSS("background-color", "rgb(161, 43, 52)");
  await page.goto("/settings/readers");
  await page.getByRole("tab", { name: "Streams" }).click();
  await page.locator("#stream-list .settings-list-row").filter({ hasText: "Fixture engineering" }).click();
  await streamDetail.getByRole("button", { name: "Delete" }).click();
  await expect(page.getByRole("link", { name: "Fixture engineering" })).toHaveCount(0);

  await page.getByRole("tab", { name: "Experience" }).click();
  await expect(page.getByLabel("Article instructions")).toHaveValue("");
  await page.getByLabel("AI-free mode").check();
  await expect(page.getByLabel("Stream assignment")).toHaveCount(0);
  await page.getByLabel("Typography").selectOption("serif");
  await page.getByRole("button", { name: "Save preferences" }).click();
  await expect(page.locator("#preferences-status")).toHaveText("Saved.");
  await expect(page.locator(".modern-app")).toHaveClass(/reading-font-serif/);
  await page.goto("/reader");
  await expect(page.locator(".reader")).toHaveClass(/reading-font-serif/);
  await page.goto("/stream/all");
  await expect(page.locator(".modern-app")).toHaveClass(/reading-font-serif/);
});

test("feed loads older stories without pagination and keeps compact actions inside cards", async ({ page }) => {
  test.setTimeout(60_000);
  await login(page);
  await page.goto("/sources", { waitUntil: "networkidle" });
  const rssForm = page.locator("#rss-create");
  await expect(rssForm).toBeHidden();
  await page.getByRole("button", { name: "Add source" }).click();
  await page.getByLabel("Source type").selectOption("rss");
  await rssForm.getByLabel("Name").fill("Visual audit RSS");
  await rssForm.getByLabel("Feed URL").fill(`${fixtureUrl}/visual-audit-rss.xml`);
  await rssForm.getByRole("button", { name: "Add feed" }).click();
  const source = page.locator(".source-row").filter({ hasText: "Visual audit RSS" });
  await source.click();
  await page.getByRole("tab", { name: "Digest", exact: true }).click();
  await page.getByLabel("Enable digest for this source").check();
  await page.getByRole("combobox", { name: "Schedule", exact: true }).selectOption("0 8 * * 1-5");
  await page.getByLabel("Maximum articles").fill("3");
  await page.getByRole("button", { name: "Save digest settings" }).click();
  await expect(page.locator("#source-manager-detail")).toContainText("Next scheduled");
  await page.locator("#source-dialog-close").click();
  await source.click();
  await page.getByRole("tab", { name: "Digest", exact: true }).click();
  await expect(page.getByLabel("Enable digest for this source")).toBeChecked();
  await expect(page.getByLabel("Maximum articles")).toHaveValue("3");
  await page.getByRole("tab", { name: "General" }).click();
  await page.locator("#source-manager-detail").getByRole("button", { name: "Fetch now" }).click();
  await page.locator("#source-dialog-close").click();
  await page.getByRole("button", { name: "Add source" }).click();
  await page.getByLabel("Source type").selectOption("rss");
  await rssForm.getByLabel("Name").fill("Idle source");
  await rssForm.getByLabel("Feed URL").fill(`${fixtureUrl}/idle.xml`);
  await rssForm.getByRole("button", { name: "Add feed" }).click();

  await expect.poll(async () => {
    const response = await page.request.get("/stream/all");
    return (await response.text()).match(/class="[^"]*story-row/g)?.length ?? 0;
  }, { timeout: 30_000 }).toBe(5);
  await expect.poll(async () => {
    const response = await page.request.get("/api/v1/streams/all/feed?offset=5&limit=10");
    const body = await response.json() as { stories: unknown[] };
    return body.stories.length;
  }, { timeout: 30_000 }).toBeGreaterThan(0);
  await page.goto("/stream/all");
  await expect(page.getByRole("navigation", { name: "Story pages" })).toHaveCount(0);
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  await expect.poll(() => page.locator(".story-row").count(), { timeout: 15_000 }).toBeGreaterThan(5);

  await expect(page.locator(".story-row").nth(5).locator(".story-stream")).toBeVisible();
  const card = page.locator('.story-row:not([data-favorite="true"])').first();
  const actions = card.locator(".story-feedback-enhancement");
  await expect(actions).toHaveCSS("opacity", "0");
  await page.locator("[data-feed-toolbar-enhancement] summary[aria-label='Filters']").click();
  const sourceFilter = page.getByLabel("Source");
  await expect(sourceFilter.getByRole("option", { name: "All sources" })).toHaveCount(1);
  await expect(sourceFilter.getByRole("option", { name: "Idle source" })).toHaveCount(1);
  await expect(sourceFilter.getByRole("option", { name: "Visual audit RSS" })).toHaveCount(1);
  await sourceFilter.selectOption({ label: "Idle source" });
  await expect(card).toBeHidden();
  await sourceFilter.selectOption({ label: "All sources" });
  await expect(card).toBeVisible();
  await page.locator("[data-feed-toolbar-enhancement] summary[aria-label='Filters']").click();
  await page.locator(".account-menu > summary").click();
  await page.getByRole("switch", { name: "Compact" }).check();
  await page.locator(".account-menu > summary").click();
  await card.hover();
  await expect(actions).toHaveCSS("opacity", "1");
  await card.locator("h2 a").evaluate((link) => { link.textContent = "A deliberately long story title that verifies wrapping across narrow cards without clipping controls, metadata, summaries, or source names"; });
  const longTitleBox = await card.locator("h2").boundingBox();
  const longActionsBox = await actions.boundingBox();
  expect(longTitleBox).not.toBeNull();
  expect(longActionsBox).not.toBeNull();
  expect(longTitleBox!.y + longTitleBox!.height).toBeLessThanOrEqual(longActionsBox!.y);
  const cardBox = await card.boundingBox();
  const actionBox = await card.getByRole("button", { name: "Favorite" }).boundingBox();
  expect(cardBox).not.toBeNull();
  expect(actionBox).not.toBeNull();
  expect((actionBox?.x ?? 0) + (actionBox?.width ?? 0)).toBeLessThanOrEqual((cardBox?.x ?? 0) + (cardBox?.width ?? 0));
  expect((actionBox?.y ?? 0) + (actionBox?.height ?? 0)).toBeLessThanOrEqual((cardBox?.y ?? 0) + (cardBox?.height ?? 0));
  await expect(card.getByText("1 source in this story")).toHaveCount(0);

  // Keep the initial page outside the prefetch margin.
  await page.evaluate(() => localStorage.removeItem("rill-compact"));
  await page.setViewportSize({ width: 360, height: 360 });
  await page.goto("/stream/all?unread=true");
  await expect(page).toHaveURL(/\/stream\/all$/);
  const unreadRows = page.locator(".story-row");
  const firstUnread = unreadRows.first();
  await firstUnread.hover();
  await page.waitForTimeout(1300);
  await expect(firstUnread).toHaveAttribute("data-read", "true");
  await expect(firstUnread).toBeVisible();
  const hovering = await page.request.get("/api/v1/stories/" + await firstUnread.getAttribute("data-story-id"));
  expect((await hovering.json()).read).toBe(true);
  await firstUnread.getByRole("button", { name: "Dismiss read story" }).press("Space");
  await expect(firstUnread).toBeHidden();
  await expect(unreadRows.nth(1).locator(".read-dot")).toBeFocused();
  await page.emulateMedia({ reducedMotion: "reduce" });
  // Moving focus after dismissing the second row can itself trigger prefetch.
  const loaded = await unreadRows.count();
  const more = page.waitForRequest(request => request.url().includes("/api/v1/streams/all/feed?offset="));
  await page.keyboard.press("Space");
  await expect(unreadRows.nth(1)).toBeHidden();
  await expect(unreadRows.nth(2).locator(".read-dot")).toBeFocused();
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  expect(new URL((await more).url()).searchParams.get("offset")).toBe(String(loaded - 2));
  await expect.poll(() => unreadRows.count()).toBeGreaterThan(loaded);

  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto("/reader/stream/all");
  for (const name of ["Like", "Dislike", "Favorite"]) {
    const action = page.getByRole("button", { name, exact: true }).first();
    await expect(action).toHaveCSS("border-top-width", "0px");
    const box = await action.boundingBox();
    expect(box?.width).toBeGreaterThanOrEqual(24);
    expect(box?.height).toBeGreaterThanOrEqual(24);
  }
  const telegramAlignment = await page.evaluate(() => {
    const meta = document.createElement("p");
    meta.className = "reader-story-meta";
    meta.innerHTML = '<a class="reader-telegram-link"><svg class="rill-icon" width="17" height="17"></svg>@genau</a> · 1 min';
    document.querySelector(".reader")?.append(meta);
    const channel = meta.querySelector("a")?.lastChild;
    const time = meta.lastChild;
    if (!channel || !time) return Number.POSITIVE_INFINITY;
    const center = (node: Node) => {
      const range = document.createRange();
      range.selectNode(node);
      const box = range.getBoundingClientRect();
      return box.y + box.height / 2;
    };
    return Math.abs(center(channel) - center(time));
  });
  expect(telegramAlignment).toBeLessThan(2);
  await page.setViewportSize({ width: 320, height: 720 });
  const readerSummary = page.locator(".reader-story-summary").first();
  await readerSummary.evaluate((summary) => {
    summary.textContent = `{"signatureCipher":"${"x".repeat(800)}"}`;
  });
  expect(await readerSummary.evaluate((summary) => summary.scrollWidth <= summary.clientWidth)).toBe(true);
});

test("account menu stays in the viewport and does not lock page scrolling", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 320 });
  await login(page);
  await page.goto("/sources", { waitUntil: "networkidle" });
  const before = await page.evaluate(() => {
    window.scrollTo(0, document.documentElement.scrollHeight);
    return window.scrollY;
  });
  await page.locator(".account-menu > summary").click();
  const menu = page.locator(".account-menu-content");
  await expect(menu).toBeVisible();
  const box = await menu.boundingBox();
  const trigger = await page.locator(".account-menu > summary").boundingBox();
  expect(box).not.toBeNull();
  expect(trigger).not.toBeNull();
  expect(Math.abs((box?.x ?? 0) - (trigger?.x ?? 0))).toBeLessThan(2);
  expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual(await page.evaluate(() => window.innerHeight));
  await page.mouse.wheel(0, -300);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeLessThan(before);
});

test("admin sections and model tasks use tabs", async ({ page }) => {
  await login(page);
  await page.goto("/admin", { waitUntil: "networkidle" });
  await page.getByRole("tab", { name: "Models", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Model providers" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Ranking" })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator('[data-model-panel="ranking"]').getByRole("heading", { name: "Ranking model" })).toBeVisible();
  await page.getByRole("tab", { name: "Summary & parsing" }).click();
  await expect(page.locator('[data-model-panel="text_parse"]').getByRole("heading", { name: "Summary and text parsing model" })).toBeVisible();
  await page.getByRole("tab", { name: "Embedding" }).click();
  const embeddingPanel = page.locator('[data-model-panel="embedding"]');
  await expect(embeddingPanel.getByRole("heading", { name: "Embedding model" })).toBeVisible();
  await expect(embeddingPanel.getByText(/Connection managed by deployment/)).toBeVisible();
  await expect(embeddingPanel.getByLabel("Base URL")).toHaveCount(0);
  await expect(embeddingPanel.getByLabel("Provider identifier")).toHaveCount(0);
  await expect(embeddingPanel.getByLabel("Model")).toBeEditable();
  const actions = embeddingPanel.locator(".model-form-actions");
  const buttons = actions.getByRole("button");
  await expect(buttons).toHaveCount(3);
  const tops = await buttons.evaluateAll((elements) => elements.map((element) => element.getBoundingClientRect().top));
  expect(Math.max(...tops) - Math.min(...tops)).toBeLessThan(2);
  const save = actions.getByRole("button", { name: "Save embedding model" });
  const reset = actions.getByRole("button", { name: "Reset embedding model" });
  expect(await save.evaluate((element) => getComputedStyle(element).backgroundColor))
    .not.toBe(await reset.evaluate((element) => getComputedStyle(element).backgroundColor));
});
