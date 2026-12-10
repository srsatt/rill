interface Stream { slug: string; name: string; }
interface Schedule { id: string; streamSlug: string; streamName: string; cron: string; timezone: string; topN: number; enabled: boolean; nextRunAt: number; }
import { render } from "solid-js/web";
import { StoryItem } from "./components/StoryItem";
import { activateStoryFeedback, activateStreamColors } from "./enhancements/modern";

interface DigestItem { storyId: string | null; title: string | null; summary?: string; commentary?: string | null; url: string | null; read: boolean; favorite: boolean; feedback?: string | null; }
interface Edition { id: string; streamSlug: string; streamName: string; windowEnd: number; rankingMethod: string; read: boolean; items: DigestItem[]; }
interface ImportedDigest { id: string; title: string | null; sourceName: string; publishedAt: number | null; read: boolean; entries: DigestItem[]; }

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (text !== undefined) element.textContent = text;
  return element;
}

function csrfToken(): string {
  return document.cookie.split(";").map((part) => part.trim().split("="))
    .find(([name]) => name === "rill_csrf")?.[1] ?? "";
}

async function get<T>(path: string): Promise<T> {
  const response = await fetch(path, { credentials: "same-origin" });
  if (!response.ok) throw new Error("request failed");
  return response.json() as Promise<T>;
}

function articleList(items: DigestItem[], onReadChange: () => void): HTMLOListElement {
  const list = node("ol"); list.className = "digest-articles";
  for (const item of items) {
    const row = node("li");
    render(() => StoryItem({ nested: true, story: {
      id: item.storyId, title: item.title || item.url || "Untitled article",
      canonicalUrl: item.url, summary: item.commentary || item.summary,
      read: item.read, favorite: item.favorite, feedback: item.feedback,
    } }), row);
    list.append(row);
  }
  list.addEventListener("rill:read-change", onReadChange);
  return list;
}

function digestHeader(title: string, timestamp: number | null, count: number, stream?: string): HTMLElement {
  const heading = node("summary");
  const titleGroup = node("div"); titleGroup.className = "digest-heading";
  const name = node("h2", title);
  if (stream) {
    name.dataset.streamColor = stream;
    const dot = node("span");
    dot.className = "stream-dot";
    dot.dataset.streamSlot = document.querySelector<HTMLElement>(`.stream-nav [data-stream-color="${CSS.escape(stream)}"] .stream-dot`)?.dataset.streamSlot ?? "";
    dot.setAttribute("aria-hidden", "true");
    name.prepend(dot);
  }
  titleGroup.append(name);
  const articles = `${count} ${count === 1 ? "story" : "stories"}`;
  const date = timestamp ? new Date(timestamp * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) : "";
  const metadata = node("p", date ? `${date} · ${articles}` : articles);
  metadata.className = "digest-meta";
  titleGroup.append(metadata);
  heading.append(titleGroup);
  return heading;
}

function showError(message: string): void {
  const error = document.getElementById("digest-error");
  if (error) { error.textContent = message; error.hidden = !message; }
}

function activateDigestReading(): void {
  const editions = document.getElementById("digest-editions");
  if (!editions) return;
  const query = document.getElementById("digest-query");
  const view = document.getElementById("digest-view");
  const params = new URLSearchParams(location.search);
  const activeStream = params.get("stream") || "all";
  if (view instanceof HTMLSelectElement && params.get("unread") === "true") view.value = "unread";
  const filter = () => {
    const text = query instanceof HTMLInputElement ? query.value.trim().toLocaleLowerCase() : "";
    const unread = view instanceof HTMLSelectElement && view.value === "unread";
    document.querySelectorAll<HTMLElement>("[data-digest-entry]").forEach((item) => {
      item.hidden = (unread && item.dataset.read === "true") || (activeStream !== "all" && item.dataset.stream !== activeStream) || !(item.textContent ?? "").toLocaleLowerCase().includes(text);
    });
  };
  const updateRead = (entry: HTMLElement) => { entry.dataset.read = String(Array.from(entry.querySelectorAll<HTMLElement>(".story-row")).every((row) => row.dataset.read === "true")); filter(); };
  query?.addEventListener("input", filter);
  const readerLink = () => {
    const target = new URL("/reader/digests", location.origin);
    if (activeStream !== "all") target.searchParams.set("stream", activeStream);
    if (view instanceof HTMLSelectElement && view.value === "unread") target.searchParams.set("unread", "true");
    document.querySelectorAll<HTMLAnchorElement>("[data-reader-link]").forEach((link) => { link.href = target.href; });
    const mobile = document.querySelector<HTMLElement>("[data-mobile-nav-enhancement]");
    if (mobile) mobile.dataset.readerHref = target.pathname + target.search;
  };
  view?.addEventListener("change", () => { filter(); readerLink(); });
  readerLink();
  void Promise.all([get<Edition[]>("/api/v1/digests"), get<ImportedDigest[]>("/api/v1/digests/imported"), activeStream === "all" ? Promise.resolve<string[] | null>(null) : get<string[]>(`/api/v1/streams/${encodeURIComponent(activeStream)}/story-ids`)]).then(([recent, received, matchingIds]) => {
    const items: { timestamp: number; entry: HTMLElement }[] = [];
    const matches = matchingIds === null ? null : new Set(matchingIds);
    for (const edition of recent) {
      if (!edition.items.length) continue;
      const entry = node("article"); entry.className = "digest-feed-entry"; entry.dataset.digestEntry = ""; entry.dataset.read = String(edition.items.every((item) => item.read)); entry.dataset.stream = edition.streamSlug;
      const group = node("details"); group.open = true;
      group.append(digestHeader(edition.streamName, edition.windowEnd, edition.items.length, edition.streamSlug));
      if (edition.rankingMethod.endsWith("_partial")) group.append(node("p", "Some articles were still processing when this edition was created."));
      group.append(articleList(edition.items, () => updateRead(entry))); entry.append(group); items.push({ timestamp: edition.windowEnd, entry });
    }
    for (const digest of received) {
      const entries = matches === null ? digest.entries : digest.entries.filter((item) => item.storyId !== null && matches.has(item.storyId));
      if (!entries.length) continue;
      const entry = node("article"); entry.className = "digest-feed-entry"; entry.dataset.digestEntry = ""; entry.dataset.read = String(entries.every((item) => item.read)); entry.dataset.stream = activeStream;
      const group = node("details"); group.open = true;
      group.append(digestHeader(digest.title || digest.sourceName, digest.publishedAt, entries.length, activeStream === "all" ? undefined : activeStream), articleList(entries, () => updateRead(entry)));
      entry.append(group);
      items.push({ timestamp: digest.publishedAt ?? 0, entry });
    }
    items.sort((a, b) => b.timestamp - a.timestamp);
    editions.replaceChildren(...(items.length ? items.map((item) => item.entry) : [node("p", "No digests yet.")]));
    activateStoryFeedback(editions);
    activateStreamColors(editions);
    filter();
  }).catch(() => { editions.replaceChildren(node("p", "Digests could not be loaded. Refresh to try again.")); });
}

function activateDigestSettings(): void {
  const form = document.getElementById("digest-schedule-form");
  const schedules = document.getElementById("digest-schedules");
  const status = document.getElementById("digest-status");
  if (!(form instanceof HTMLFormElement) || !schedules || !status) return;
  const stream = form.elements.namedItem("streamSlug"), cron = form.elements.namedItem("cron"), timezone = form.elements.namedItem("timezone"), topN = form.elements.namedItem("topN");
  if (!(stream instanceof HTMLSelectElement) || !(cron instanceof HTMLInputElement) || !(timezone instanceof HTMLInputElement) || !(topN instanceof HTMLInputElement)) return;
  timezone.value = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  let current: Schedule[] = [];
  const applySelection = () => {
    const schedule = current.find((item) => item.streamSlug === stream.value);
    if (schedule) { cron.value = schedule.cron; timezone.value = schedule.timezone; topN.value = String(schedule.topN); }
  };
  const load = async () => {
    const [available, saved] = await Promise.all([get<Stream[]>("/api/v1/streams"), get<Schedule[]>("/api/v1/digest-schedules")]);
    current = saved;
    const selection = stream.value;
    stream.replaceChildren(...available.filter((item) => item.slug !== "all").map((item) => { const option = node("option", item.name); option.value = item.slug; return option; }));
    if (available.some((item) => item.slug === selection)) stream.value = selection;
    if (!stream.options.length) { const option = node("option", "Create a topic stream first"); option.value = ""; stream.append(option); }
    if (!selection) applySelection();
    const rows = saved.map((schedule) => {
      const row = node("div"); row.className = "digest-schedule-row";
      const text = node("div"); text.append(node("h3", schedule.streamName), node("p", `${schedule.cron} · ${schedule.timezone} · ${schedule.topN} articles${schedule.enabled ? "" : " · Paused"}`));
      const button = node("button", `${schedule.enabled ? "Pause" : "Resume"} ${schedule.streamName}`); button.type = "button"; button.className = "secondary-action";
      button.addEventListener("click", async () => {
        button.disabled = true;
        try {
          const response = schedule.enabled
            ? await fetch(`/api/v1/digest-schedules/${encodeURIComponent(schedule.id)}`, { method: "DELETE", credentials: "same-origin", headers: { "x-csrf-token": csrfToken() } })
            : await fetch("/api/v1/digest-schedules", { method: "POST", credentials: "same-origin", headers: { "content-type": "application/json", "x-csrf-token": csrfToken() }, body: JSON.stringify({ streamSlug: schedule.streamSlug, cron: schedule.cron, timezone: schedule.timezone, topN: schedule.topN }) });
          if (!response.ok) throw new Error("request failed");
          showError(""); await load();
        } catch { showError("Schedule could not be updated. Try again."); button.disabled = false; }
      });
      row.append(text, button); return row;
    });
    schedules.replaceChildren(...(rows.length ? rows : [node("p", "No schedules yet.")]));
  };
  stream.addEventListener("change", applySelection);
  form.addEventListener("submit", async (event) => {
    event.preventDefault(); const submit = form.querySelector<HTMLButtonElement>("button[type=submit]"); if (submit) submit.disabled = true;
    try {
      const response = await fetch("/api/v1/digest-schedules", { method: "POST", credentials: "same-origin", headers: { "content-type": "application/json", "x-csrf-token": csrfToken() }, body: JSON.stringify({ streamSlug: stream.value, cron: cron.value, timezone: timezone.value, topN: Number(topN.value) }) });
      if (!response.ok) { showError("Schedule could not be saved. Check the cron expression and time zone."); return; }
      showError(""); status.textContent = "Schedule saved."; await load();
    } catch { showError("Schedule could not be saved. Try again."); }
    finally { if (submit) submit.disabled = false; }
  });
  void load().catch(() => showError("Schedules could not be loaded. Refresh to try again."));
}

export function activateDigests(): void {
  if (document.getElementById("digest-schedule-form")) activateDigestSettings();
  else activateDigestReading();
}
