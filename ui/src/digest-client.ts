interface Stream { slug: string; name: string; }
interface Schedule { id: string; sourceId?: string; streamSlug: string; streamName: string; cron: string; timezone: string; topN: number; enabled: boolean; nextRunAt: number; }
import { enableDigestSwipes, mobileFeed } from "./enhancements/swipe";
import { closePreview } from "./enhancements/deck";
import { api, node } from "./shared/forms";
import { digestSettings, scheduleLabel } from "./shared/digest-settings";
import { render } from "solid-js/web";
import { StoryItem } from "./components/StoryItem";
import { activateStoryFeedback, activateStreamColors } from "./enhancements/modern";

interface DigestItem { storyId: string | null; title: string | null; summary?: string; summaryHtml?: string; commentary?: string | null; url: string | null; read: boolean; favorite: boolean; feedback?: string | null; }
interface Edition { id: string; streamSlug: string; streamName: string; windowEnd: number; rankingMethod: string; read: boolean; items: DigestItem[]; }
interface ImportedDigest { id: string; title: string | null; sourceName: string; publishedAt: number | null; read: boolean; entries: DigestItem[]; }

async function get<T>(path: string): Promise<T> {
  const response = await fetch(path, { credentials: "same-origin" });
  if (!response.ok) throw new Error("request failed");
  return response.json() as Promise<T>;
}

function articleList(items: DigestItem[]): HTMLOListElement {
  const list = node("ol"); list.className = "digest-articles";
  for (const item of items) {
    const row = node("li");
    render(() => StoryItem({ nested: true, story: {
      id: item.storyId, title: item.title || item.url || "Untitled article",
      canonicalUrl: item.url, summary: item.commentary || item.summary, summaryHtml: item.summaryHtml,
      read: item.read, favorite: item.favorite, feedback: item.feedback,
    } }), row);
    list.append(row);
  }
  return list;
}

function digestHeader(title: string, timestamp: number | null, stream?: string): HTMLElement {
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
  const date = timestamp ? new Date(timestamp * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) : "";
  const metadata = node("p", date ? `${date} · ` : "");
  metadata.className = "digest-meta";
  titleGroup.append(metadata);
  heading.append(titleGroup);
  return heading;
}

function showError(message: string): void {
  const error = document.getElementById("digest-error");
  if (error) { error.textContent = message; error.hidden = !message; }
}

function activateDigestReading(editions: HTMLElement): void {
  const query = document.querySelector<HTMLInputElement>("#digest-query")!;
  const [all, unfinishedButton] = document.querySelectorAll<HTMLButtonElement>(".digest-toolbar .feed-view-filter button");
  const topic = document.querySelector<HTMLSelectElement>("#digest-topic")!;
  const url = new URL(location.href);
  const preference = (key: string, value?: string) => {
    try {
      if (value !== undefined) localStorage.setItem(key, value);
      return localStorage.getItem(key);
    } catch { return null; }
  };
  const initial = url.searchParams.get("stream") ?? preference("rill-digest-topic");
  const headlines = document.querySelector<HTMLInputElement>("#digest-headlines")!;
  headlines.checked = preference("rill-digest-headlines") === "true";
  editions.classList.toggle("compact-stories", headlines.checked);
  headlines.addEventListener("change", () => {
    preference("rill-digest-headlines", String(headlines.checked));
    editions.classList.toggle("compact-stories", headlines.checked);
  });
  if (initial && Array.from(topic.options).some(option => option.value === initial)) topic.value = initial;
  let unfinished = url.searchParams.has("unread") ? url.searchParams.get("unread") === "true" : preference("rill-digest-view") === "unfinished";
  if (url.searchParams.has("stream") || url.searchParams.has("unread")) {
    preference("rill-digest-topic", topic.value);
    preference("rill-digest-view", unfinished ? "unfinished" : "all");
    url.searchParams.delete("stream");
    url.searchParams.delete("unread");
    history.replaceState(history.state, "", url);
  }

  const empty = node("p");
  empty.role = "status";
  const closeActions = enableDigestSwipes(editions);
  let closeDeck: (() => void) | undefined;
  mobileFeed.addEventListener("change", () => closeDeck?.());
  const filter = () => {
    closeActions();
    closeDeck?.();
    const text = query.value.trim().toLocaleLowerCase();
    all.setAttribute("aria-pressed", String(!unfinished));
    unfinishedButton.setAttribute("aria-pressed", String(unfinished));
    for (const entry of editions.querySelectorAll<HTMLElement>("[data-digest-entry]")) {
      entry.hidden = (unfinished && entry.dataset.finished === "true") || (text !== "" &&
        !Array.from(entry.querySelectorAll(".digest-heading, .story-copy, .story-source-line"))
          .some(el => el.textContent?.toLocaleLowerCase().includes(text)));
      if (text && !entry.hidden) entry.querySelector("details")!.open = true;
    }
    empty.hidden = !!editions.querySelector("[data-digest-entry]:not([hidden])");
    empty.textContent = text ? "No digests match your search." : unfinished ? "No unfinished digests." : "No digests yet.";
  };
  function readerLink() {
    const target = new URL("/reader/digests", location.origin);
    if (topic.value !== "all") target.searchParams.set("stream", topic.value);
    if (unfinished) target.searchParams.set("unread", "true");
    document.querySelectorAll<HTMLAnchorElement>("[data-reader-link]").forEach(link => { link.href = target.href; });
    const mobile = document.querySelector<HTMLElement>("[data-mobile-nav-enhancement]");
    if (mobile) mobile.dataset.readerHref = target.pathname + target.search;
  }

  function edition(kind: "topic" | "source", id: string, title: string, timestamp: number | null,
                   stories: DigestItem[], record: Edition | ImportedDigest, stream?: string, partial = false) {
    let finished = record.read;
    const entry = node("article");
    entry.className = "digest-feed-entry";
    entry.dataset.digestEntry = id;
    const group = node("details");
    const header = digestHeader(title, timestamp, stream);
    const metadata = header.querySelector(".digest-meta")!;
    const source = "sourceName" in record && record.sourceName !== title ? record.sourceName + " · " : "";
    const prefix = source + metadata.textContent;
    const count = `${stories.length} ${stories.length === 1 ? "story" : "stories"}`;
    const actions = node("div");
    actions.className = "edition-actions";
    const finish = node("button");
    finish.type = "button";
    const more = node("a", stream && stream !== "all" ? "More in " + title : "Browse feed");
    more.href = "/stream/" + encodeURIComponent(stream || "all");
    const toggle = node("button", "Open as deck");
    toggle.type = "button";
    toggle.className = "digest-deck-toggle";
    actions.append(finish, toggle, more);
    const swipeActions = node("div");
    swipeActions.className = "digest-swipe-actions";
    const mark = node("button");
    const deck = node("button", "Open as deck");
    mark.type = deck.type = "button";
    swipeActions.append(mark, deck);
    const reflect = () => {
      entry.dataset.finished = String(finished);
      metadata.textContent = prefix + count + (finished ? " · Finished" : "");
      mark.textContent = finished ? "Mark unread" : "Mark read";
      finish.textContent = finished ? "Reopen digest" : "Finish digest";
    };
    reflect();
    const saveProgress = async (next?: HTMLButtonElement) => {
      if (finish.disabled) return;
      mark.disabled = finish.disabled = true;
      showError("");
      try {
        const response = await api(`/api/v1/digests/${kind}/${encodeURIComponent(id)}/finish`, {
          method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ finished: !finished }),
        });
        if (!response.ok) throw new Error();
        record.read = finished = !finished;
        reflect();
        if (!entry.isConnected) return;
        const advance = next && list.hasAttribute("data-deck") && !next.closest("[hidden]");
        filter();
        group.open = !finished;
        if (advance) {
          next.click();
          return;
        }
        if (entry.hidden) {
          (editions.querySelector<HTMLElement>("[data-digest-entry]:not([hidden]) summary") ?? unfinishedButton).focus();
        } else header.focus();
      } catch { showError("Could not save your place. Try again."); }
      finally { mark.disabled = finish.disabled = false; }
    };
    finish.addEventListener("click", () => void saveProgress());
    mark.addEventListener("click", () => void saveProgress());
    deck.addEventListener("click", () => toggle.click());
    group.append(header);
    if (partial) group.append(node("p", "Some articles were still processing when this edition was created."));
    const list = articleList(stories);
    const position = node("span");
    position.role = "status";
    const step = node("button");
    step.type = "button";
    step.className = "digest-deck-step";
    step.hidden = true;
    const hint = node("small");
    group.append(list, step, hint, actions);

    const cards = Array.from(list.querySelectorAll<HTMLElement>(".story-row"));
    let index = 0;
    let next: HTMLButtonElement | undefined;
    function showCard() {
      closePreview(list);
      for (const [i, card] of cards.entries()) card.toggleAttribute("data-current", i === index);
      position.textContent = index < cards.length ? `${index + 1} of ${cards.length}` : "End of digest";
      const last = index >= cards.length - 1;
      step.hidden = last && !next;
      step.textContent = last ? "Next unread digest" : "Next story";
      hint.textContent = last && next && !finished ? "Marks this digest finished." : "";
      const focus = cards[index]?.querySelector<HTMLElement>(".story-title a") ?? (step.hidden ? finish : step);
      focus.focus({ preventScroll: true });
      entry.scrollIntoView({ block: "start" });
    }
    function advance() {
      if (!list.hasAttribute("data-deck") || index >= cards.length) return;
      index++;
      showCard();
    }
    list.addEventListener("rill:advance", advance);
    step.addEventListener("click", () => {
      if (cards[index]?.dataset.saving) return;
      if (index < cards.length - 1) advance();
      else if (next && finished) next.click();
      else if (next) void saveProgress(next);
    });
    toggle.addEventListener("click", () => {
      const wasOpen = list.hasAttribute("data-deck");
      closeDeck?.();
      if (wasOpen || !mobileFeed.matches) return;
      const visible = Array.from(editions.querySelectorAll<HTMLElement>("[data-digest-entry]:not([hidden])"));
      const offset = visible.indexOf(entry);
      const unread = [...visible.slice(offset + 1), ...visible.slice(0, offset)].find(el => el.dataset.finished === "false");
      next = unread?.querySelector<HTMLButtonElement>(".digest-deck-toggle") ?? undefined;
      group.open = true;
      activateStoryFeedback(list);
      list.setAttribute("data-deck", "");
      metadata.replaceChildren(prefix, position);
      deck.textContent = toggle.textContent = "Back to list";
      closeDeck = () => {
        closePreview(list);
        list.removeAttribute("data-deck");
        cards[index]?.removeAttribute("data-current");
        position.textContent = hint.textContent = "";
        step.hidden = true;
        reflect();
        deck.textContent = toggle.textContent = "Open as deck";
        closeDeck = undefined;
      };
      index = 0;
      showCard();
    });
    group.addEventListener("toggle", () => {
      if (group.open) activateStoryFeedback(list);
      else if (list.hasAttribute("data-deck")) closeDeck?.();
    });
    entry.append(swipeActions, group);
    return { entry, group, timestamp: timestamp ?? 0, finished, kind };
  }


  async function load() {
    closeActions();
    closeDeck?.();
    const active = topic.value;
    for (const link of document.querySelectorAll<HTMLAnchorElement>("a[data-stream-color]")) {
      if (link.dataset.streamColor === active) link.setAttribute("aria-current", "page");
      else link.removeAttribute("aria-current");
    }
    readerLink();
    editions.replaceChildren(node("p", "Loading digests…"));
    try {
      const [recent, received, ids] = await Promise.all([get<Edition[]>("/api/v1/digests"), get<ImportedDigest[]>("/api/v1/digests/imported"), active === "all" ? null : get<string[]>(`/api/v1/streams/${encodeURIComponent(active)}/story-ids`)]);
      if (active !== topic.value) return;
      const matches = ids && new Set(ids);
      const items = [];
      for (const e of recent) {
        if (!e.items.length || (active !== "all" && e.streamSlug !== active)) continue;
        items.push(edition("topic", e.id, e.streamName, e.windowEnd, e.items, e, e.streamSlug, e.rankingMethod.endsWith("_partial")));
      }
      for (const d of received) {
        const stories = matches ? d.entries.filter(item => item.storyId && matches.has(item.storyId)) : d.entries;
        if (!stories.length) continue;
        items.push(edition("source", d.id, d.title || d.sourceName, d.publishedAt, stories, d));
      }
      items.sort((a, b) => b.timestamp - a.timestamp);
      const first = items.find(item => !item.finished);
      if (first) first.group.open = true;
      if (active !== "all") {
        const latestTopic = items.find(item => item.kind === "topic" && !item.finished);
        if (latestTopic) latestTopic.group.open = true;
      }
      editions.replaceChildren(...items.map(item => item.entry), empty);
      for (const { group } of items) if (group.open) activateStoryFeedback(group);
      activateStreamColors(editions);
      filter();
    } catch {
      if (active === topic.value) editions.replaceChildren(node("p", "Digests could not be loaded. Refresh to try again."));
    }
  }
  query.addEventListener("input", filter);
  [all, unfinishedButton].forEach(button => button.addEventListener("click", () => {
    unfinished = button === unfinishedButton;
    preference("rill-digest-view", unfinished ? "unfinished" : "all");
    filter();
    readerLink();
  }));
  document.addEventListener("click", event => {
    const link = (event.target as Element).closest<HTMLAnchorElement>("a[data-stream-color]");
    if (!link || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    link.closest("dialog")?.close();
    topic.value = link.dataset.streamColor ?? "all";
    topic.dispatchEvent(new Event("change"));
  });
  topic.addEventListener("change", () => { preference("rill-digest-topic", topic.value); void load(); });
  void load();
}

function activateDigestSettings(): void {
  const editor = document.getElementById("digest-schedule-form")!;
  const stream = document.querySelector<HTMLSelectElement>("#digest-stream")!;
  const schedules = document.getElementById("digest-schedules")!;
  const edit = () => {
    if (stream.value) editor.replaceChildren(digestSettings({ streamSlug: stream.value }, refresh));
  };
  async function load() {
    const saved = await get<Schedule[]>("/api/v1/digest-schedules");
    const rows = saved.map((schedule) => {
      const row = node("div"); row.className = "digest-schedule-row";
      const text = node("div"); text.append(node("h3", schedule.streamName), node("p", `${scheduleLabel(schedule.cron)} · ${schedule.timezone} · ${schedule.topN || "All"} articles${schedule.enabled ? "" : " · Paused"}`));
      const button = node("button", `${schedule.enabled ? "Pause" : "Resume"} ${schedule.streamName}`); button.type = "button"; button.className = "secondary-action";
      button.addEventListener("click", async () => {
        button.disabled = true;
        try {
          const response = schedule.enabled
            ? await api(`/api/v1/digest-schedules/${encodeURIComponent(schedule.id)}`, { method: "DELETE" })
            : await api("/api/v1/digest-schedules", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ ...(schedule.sourceId ? { sourceId: schedule.sourceId } : { streamSlug: schedule.streamSlug }), cron: schedule.cron, timezone: schedule.timezone, topN: schedule.topN }) });
          if (!response.ok) throw new Error("request failed");
          showError(""); await load();
          if (!schedule.sourceId && stream.value === schedule.streamSlug) edit();
        } catch { showError("Schedule could not be updated. Try again."); button.disabled = false; }
      });
      row.append(text, button); return row;
    });
    schedules.replaceChildren(...(rows.length ? rows : [node("p", "No schedules yet.")]));
  };
  function refresh() {
    void load().catch(() => showError("Schedules could not be loaded. Refresh to try again."));
  }
  stream.addEventListener("change", edit);
  void get<Stream[]>("/api/v1/streams").then(available => {
    for (const item of available) {
      if (item.slug !== "all") stream.add(new Option(item.name, item.slug));
    }
    if (stream.options.length) edit();
    else editor.textContent = "Create a topic stream in Settings first.";
  }).catch(() => showError("Topics could not be loaded. Refresh to try again."));
  refresh();
}

export function activateDigests(): void {
  if (document.getElementById("digest-schedule-form")) activateDigestSettings();
  const editions = document.getElementById("digest-editions");
  if (editions) activateDigestReading(editions);
}
