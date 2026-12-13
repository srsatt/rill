import { createSignal, onCleanup, onMount } from "solid-js";
import { render } from "solid-js/web";
import type { StoryCardModel, StreamLink } from "../../generated/render-contract";
import { accountLinks, primaryLinks } from "../components/ModernShell";
import { BookmarkCheckIcon, BookmarkIcon, EyeIcon, EyeOffIcon, SearchIcon, SlidersHorizontalIcon, ThumbsDownIcon, ThumbsUpIcon } from "../components/icons";
import { StoryItem } from "../components/StoryItem";
import { currentTheme, setTheme, type Theme } from "../theme";

const [theme, setActiveTheme] = createSignal<Theme>(currentTheme());
const [compact, setCompact] = createSignal(readCompact());

function readCompact(): boolean {
  try { return localStorage.getItem("rill-compact") === "true"; } catch { return false; }
}

function chooseCompact(value: boolean): void {
  setCompact(value);
  try { localStorage.setItem("rill-compact", String(value)); } catch { /* Storage can be unavailable in private browsing. */ }
  document.querySelector<HTMLElement>("[data-story-list]")?.classList.toggle("compact-stories", value);
}

function chooseTheme(value: string): void {
  if (value !== "light" && value !== "dark") return;
  setActiveTheme(value);
  setTheme(value);
}

function csrfToken(): string {
  return document.cookie.split(";").map((part) => part.trim().split("="))
    .find(([name]) => name === "rill_csrf")?.[1] ?? "";
}

async function mutate(path: string, body: unknown): Promise<boolean> {
  const csrf = csrfToken();
  if (!csrf) return false;
  const response = await fetch(path, {
    method: "POST",
    credentials: "same-origin",
    keepalive: true,
    headers: { "content-type": "application/json", "x-csrf-token": csrf },
    body: JSON.stringify(body),
  });
  return response.ok;
}

function finishMount(host: HTMLElement): void {
  const fallback = host.nextElementSibling;
  if (fallback instanceof HTMLElement && fallback.hasAttribute("data-enhancement-fallback")) fallback.hidden = true;
  host.dataset.enhanced = "true";
}

function parseStreams(value: string | undefined): StreamLink[] {
  if (!value) return [];
  try {
    const parsed = JSON.parse(value) as unknown;
    return Array.isArray(parsed) ? parsed.filter((stream): stream is StreamLink => (
      typeof stream === "object" && stream !== null && typeof (stream as StreamLink).name === "string" && typeof (stream as StreamLink).slug === "string"
    )) : [];
  } catch {
    return [];
  }
}

function ThemeAndDensity() {
  return <div class="theme-picker" aria-label="Display">
    <label class="display-toggle"><span>Dark theme</span><input type="checkbox" role="switch" checked={theme() === "dark"} onChange={(event) => chooseTheme(event.currentTarget.checked ? "dark" : "light")} /></label>
    <label class="display-toggle"><span>Compact view</span><input type="checkbox" role="switch" checked={compact()} onChange={(event) => chooseCompact(event.currentTarget.checked)} /></label>
  </div>;
}

function MobileNavigation(props: { username: string; host: HTMLElement; activeStream: string; activeHref: string; digestStreams: boolean }) {
  let dialog!: HTMLDialogElement;
  const [streams, setStreams] = createSignal(parseStreams(props.host.dataset.streams));
  const [readerHref, setReaderHref] = createSignal(props.host.dataset.readerHref ?? "/reader");
  const open = () => {
    setStreams(parseStreams(props.host.dataset.streams));
    setReaderHref(props.host.dataset.readerHref ?? "/reader");
    dialog.showModal();
    activateStreamColors(dialog);
  };
  return <>
    <button class="secondary-action" type="button" onClick={open}>Menu</button>
    <dialog ref={dialog} class="mobile-sheet" aria-labelledby="mobile-nav-title">
      <header><h2 id="mobile-nav-title">Rill navigation</h2><button type="button" class="ghost" aria-label="Close" onClick={() => dialog.close()}>×</button></header>
      <nav class="sheet-nav" aria-label="Main navigation">{primaryLinks.map(({ href, label }) => <a href={href === "/reader" ? readerHref() : href} data-reader-link={href === "/reader" ? "" : undefined} aria-current={props.activeHref === href ? "page" : undefined}>{label}</a>)}</nav>
      {streams().length ? <nav class="sheet-nav" aria-label="Streams"><h3>Streams</h3>{streams().map((stream, index) => <a data-stream-color={stream.slug} href={props.digestStreams ? (stream.slug === "all" ? "/digests" : `/digests?stream=${encodeURIComponent(stream.slug)}`) : `/stream/${stream.slug}`} aria-current={stream.slug === props.activeStream ? "page" : undefined}><span class="stream-dot" data-stream-slot={String(index % 5)} aria-hidden="true" />{stream.name}</a>)}</nav> : null}
      <p class="sheet-account">Signed in as <strong>{props.username}</strong></p>
      <nav class="sheet-nav" aria-label="Account">{accountLinks.map(({ href, label }) => <a href={href}>{label}</a>)}</nav>
      {ThemeAndDensity()}
    </dialog>
  </>;
}

function AccountMenu(props: { username: string }) {
  let menu!: HTMLDetailsElement;
  onMount(() => {
    const dismiss = (event: PointerEvent) => { if (!menu.contains(event.target as Node)) menu.open = false; };
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape" && menu.open) { menu.open = false; menu.querySelector<HTMLElement>("summary")?.focus(); } };
    document.addEventListener("pointerdown", dismiss); document.addEventListener("keydown", escape);
    onCleanup(() => { document.removeEventListener("pointerdown", dismiss); document.removeEventListener("keydown", escape); });
  });
  return <details ref={menu} class="account-menu"><summary class="account-menu-trigger" aria-label={`Account menu for ${props.username}`}>
    <span class="account-avatar" aria-hidden="true">{props.username.slice(0, 1).toUpperCase()}</span><strong>{props.username}</strong>
  </summary><div class="account-menu-content"><nav aria-label="Account">{accountLinks.map(({ href, label }) => <a href={href}>{label}</a>)}</nav>{ThemeAndDensity()}</div></details>;
}

interface FeedSource { id: string; name: string; }

const unreadView = new URLSearchParams(window.location.search).get("unread") === "true";
let refreshFeedRows = (): void => {};

function FeedToolbar() {
  const topics = ["All topics", ...Array.from(new Set(
      Array.from(document.querySelectorAll<HTMLElement>("article.story-row[data-story-id]"))
      .flatMap((row) => (row.dataset.topics ?? "").split(",").filter(Boolean)),
  )).sort((left, right) => left.localeCompare(right))];
  const [query, setQuery] = createSignal("");
  const [topic, setTopic] = createSignal("All topics");
  const [sources, setSources] = createSignal<FeedSource[]>([]);
  const [sourceId, setSourceId] = createSignal("");
  const [sort, setSort] = createSignal("Ranked");

  const updateRows = () => {
    const list = document.querySelector<HTMLElement>("[data-story-list]");
    if (!list) return;
    const rows = Array.from(list.querySelectorAll<HTMLElement>("article.story-row[data-story-id]"));
    const normalizedQuery = query().trim().toLocaleLowerCase();
    for (const row of rows) {
      const matchesQuery = !normalizedQuery || (row.textContent ?? "").toLocaleLowerCase().includes(normalizedQuery);
      const matchesView = !unreadView || row.dataset.read !== "true";
      const matchesTopic = topic() === "All topics" || (row.dataset.topics ?? "").split(",").includes(topic());
      const matchesSource = !sourceId() || (row.dataset.sourceIds ?? "").split(",").includes(sourceId());
      row.hidden = !(matchesQuery && matchesView && matchesTopic && matchesSource);
    }
    const empty = document.querySelector<HTMLElement>("[data-unread-empty]");
    if (empty) empty.hidden = rows.some(row => row.dataset.read !== "true") || !!document.querySelector("[data-infinite-feed]");
    list.classList.toggle("compact-stories", compact());
    rows.sort((left, right) => {
      if (sort() === "Newest") return (right.dataset.publishedAt ?? "").localeCompare(left.dataset.publishedAt ?? "");
      return Number(left.dataset.rank ?? "0") - Number(right.dataset.rank ?? "0");
    });
    const items = rows.map((row) => row.parentElement === list ? row : row.closest<HTMLElement>(".infinite-feed-page")).filter((item): item is HTMLElement => item?.parentElement === list);
    const currentItems = Array.from(list.children).filter((item) => items.includes(item as HTMLElement));
    if (items.some((item, index) => currentItems[index] !== item)) for (const item of items) list.append(item);
  };
  refreshFeedRows = updateRows;
  onMount(() => {
    updateRows();
    void fetch("/api/v1/sources", { credentials: "same-origin" })
      .then(async (response) => response.ok ? response.json() as Promise<FeedSource[]> : [])
      .then(setSources);
  });

  const allUrl = new URL(window.location.href); allUrl.searchParams.delete("unread");
  const unreadUrl = new URL(allUrl); unreadUrl.searchParams.set("unread", "true");
  return <div class="feed-controls"><details name="feed-panel" class="feed-search-toggle">
    <summary aria-label="Search" title="Search"><SearchIcon /></summary>
    <div class="feed-filter-panel"><label><span class="sr-only">Filter loaded stories</span><input type="search" placeholder="Search stories" value={query()} onInput={(event) => { setQuery(event.currentTarget.value); updateRows(); }} /></label></div>
  </details><details name="feed-panel" class="feed-filters">
    <summary aria-label="Filters" title="Filters"><SlidersHorizontalIcon /></summary>
    <div class="feed-filter-panel" aria-label="Story filters">
      <nav class="feed-view-filter" aria-label="Story view"><a href={allUrl.href} aria-current={!unreadView ? "page" : undefined}>All</a><a href={unreadUrl.href} aria-current={unreadView ? "page" : undefined}>Unread</a></nav>
      <label class="feed-topic"><span class="sr-only">Topic</span><select value={topic()} onChange={(event) => { setTopic(event.currentTarget.value); updateRows(); }}>{topics.map((item) => <option value={item}>{item}</option>)}</select></label>
      <label class="feed-source"><span class="sr-only">Source</span><select value={sourceId()} onChange={(event) => { setSourceId(event.currentTarget.value); updateRows(); }}><option value="">All sources</option>{sources().map((source) => <option value={source.id}>{source.name}</option>)}</select></label>
      <label class="feed-order"><span class="sr-only">Story order</span><select value={sort()} onChange={(event) => { setSort(event.currentTarget.value); updateRows(); }}><option>Ranked</option><option>Newest</option></select></label>
    </div>
  </details></div>;

}

function StoryFeedback(props: { storyId: string; initialFavorite: boolean; initialFeedback: string }) {
  const [selected, setSelected] = createSignal(props.initialFeedback);
  const [favorite, setFavorite] = createSignal(props.initialFavorite);
  const [busy, setBusy] = createSignal(false);
  const choose = async (feedback: string) => {
    if (busy()) return;
    setBusy(true);
    if (await mutate(`/api/v1/stories/${props.storyId}/feedback`, { feedback })) {
      if (feedback === "favorite") { setFavorite(true); const row = document.querySelector<HTMLElement>(`[data-story-id="${CSS.escape(props.storyId)}"]`); if (row) row.dataset.favorite = "true"; } else setSelected(feedback);
    }
    setBusy(false);
  };
  return (
    <div class="feedback" aria-label="Story feedback">
       <button type="button" aria-label="Like" title="Like" aria-pressed={selected() === "like"} onClick={() => void choose("like")} disabled={busy()}><ThumbsUpIcon /></button>
       <button type="button" aria-label="Dislike" title="Dislike" aria-pressed={selected() === "dislike"} onClick={() => void choose("dislike")} disabled={busy()}><ThumbsDownIcon /></button>
       <button type="button" aria-label="Favorite" title="Favorite" aria-pressed={favorite()} onClick={() => void choose("favorite")} disabled={busy()}><BookmarkIcon /></button>
    </div>
  );
}

async function dismissReadStory(row: HTMLElement, list: HTMLElement) {
  if (window.matchMedia("(prefers-reduced-motion: no-preference)").matches && row.animate) {
    await row.animate([{ opacity: 1 }, { opacity: 0, transform: "translateY(-4px)" }], {
      duration: 160, easing: "ease-out",
    }).finished.catch(() => {});
  }
  if (row.contains(document.activeElement)) {
    const rows = Array.from(list.querySelectorAll<HTMLElement>(".story-row:not([hidden])"));
    const index = rows.indexOf(row);
    const neighbor = rows[index + 1] ?? rows[index - 1];
    (neighbor?.querySelector<HTMLElement>(".read-dot") ?? document.querySelector<HTMLElement>("[data-feed-toolbar-enhancement] summary"))?.focus();
  }
}

function StoryReadToggle(props: { storyId: string; initialRead: boolean; host: HTMLElement }) {
  const [read, setRead] = createSignal(props.initialRead);
  const [error, setError] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const toggle = async () => {
    if (busy()) return;
    setBusy(true);
    const next = !read();
    try {
      if (!await mutate(`/api/v1/stories/${props.storyId}/read-state`, { read: next })) throw new Error("request failed");
      setRead(next); setError(false);
      const row = props.host.closest<HTMLElement>("[data-story-id]");
      if (row) {
        const list = row.closest<HTMLElement>("[data-story-list]");
        if (next && unreadView && list) {
          row.setAttribute("aria-busy", "true");
          await dismissReadStory(row, list);
          row.removeAttribute("aria-busy");
        }
        row.dataset.read = String(next);
        row.dispatchEvent(new CustomEvent("rill:read-change", { bubbles: true }));
      }
      refreshFeedRows();
    } catch { setError(true); }
    finally { setBusy(false); }
  };
  onMount(() => {
    const row = props.host.closest<HTMLElement>(".story-row");
    if (!row) return;
    let timer: number | undefined;
    const markRead = () => { if (!read() && !busy()) void toggle(); };
    const enter = (event: PointerEvent) => { if (!unreadView && event.pointerType === "mouse") timer = window.setTimeout(markRead, 1000); };
    const leave = () => window.clearTimeout(timer);
    const click = (event: MouseEvent) => {
      const target = event.target as Element;
      if (target.closest('a, [aria-label="Favorite"]')) markRead();
    };
    row.addEventListener("pointerenter", enter); row.addEventListener("pointerleave", leave); row.addEventListener("click", click);
    onCleanup(() => { leave(); row.removeEventListener("pointerenter", enter); row.removeEventListener("pointerleave", leave); row.removeEventListener("click", click); });
  });
  return <><button type="button" class="read-dot" aria-label={read() ? "Mark unread" : "Mark read"} title={read() ? "Mark unread" : "Mark read"} aria-pressed={!read()} aria-busy={busy()} onClick={() => void toggle()}><span aria-hidden="true" /></button>{error() && <span role="alert" class="read-dot-error">Could not update read state.</span>}</>;
}

function StoryActions(props: { storyId: string; initialRead: boolean; initialFavorite: boolean; initialFeedback: string }) {
  const [read, setRead] = createSignal(props.initialRead);
  const [favorite, setFavorite] = createSignal(props.initialFavorite);
  const [feedback, setFeedback] = createSignal(props.initialFeedback);
  const [error, setError] = createSignal("");
  const setReadState = async () => {
    const next = !read();
    if (await mutate(`/api/v1/stories/${props.storyId}/read-state`, { read: next })) setRead(next);
    else setError("Read state could not be changed. Try again.");
  };
  const setStoryFeedback = async (value: string) => {
    if (await mutate(`/api/v1/stories/${props.storyId}/feedback`, { feedback: value })) {
      setFeedback(value);
      if (value === "favorite") setFavorite(true);
    } else setError("Feedback could not be saved. Try again.");
  };
  return (
    <div class="story-actions-client">
      {error() && <p role="alert" data-variant="error">{error()}</p>}
      <div class="feedback" aria-label="Story controls">
        <button type="button" class="outline" aria-label={read() ? "Mark unread" : "Mark read"} title={read() ? "Mark unread" : "Mark read"} onClick={() => void setReadState()}>{read() ? <EyeOffIcon /> : <EyeIcon />}</button>
        <button type="button" aria-label="Like" title="Like" aria-pressed={feedback() === "like"} onClick={() => void setStoryFeedback("like")}><ThumbsUpIcon /></button>
        <button type="button" aria-label="Dislike" title="Dislike" aria-pressed={feedback() === "dislike"} onClick={() => void setStoryFeedback("dislike")}><ThumbsDownIcon /></button>
        <button type="button" aria-label="Favorite" title="Favorite" aria-pressed={favorite()} onClick={() => void setStoryFeedback("favorite")}>{favorite() ? <BookmarkCheckIcon /> : <BookmarkIcon />}</button>
      </div>
    </div>
  );
}

interface StreamFeedResponse {
  stories: StoryCardModel[];
  hasMore: boolean;
  rankingPending: boolean;
}

function activateBackgroundRanking(): Promise<void> {
  const list = document.querySelector<HTMLElement>("[data-story-list][data-ranking-pending=true]");
  if (!list) return Promise.resolve();
  const initial = Array.from(list.querySelectorAll<HTMLElement>(":scope > [data-story-id]"));
  if (initial.length === 0) return Promise.resolve();
  return new Promise((resolve) => {
  let interrupted = false;
  let finished = false;
  const events = ["pointerdown", "keydown", "wheel", "touchstart"];
  const finish = () => {
    if (finished) return;
    finished = true;
    for (const name of events) window.removeEventListener(name, stop);
    resolve();
  };
  const stop = () => { interrupted = true; finish(); };
  for (const name of events) window.addEventListener(name, stop, { once: true, passive: true });
  const slug = encodeURIComponent(list.dataset.rankingStream ?? "all");
  const started = Date.now();
  const poll = () => {
    if (interrupted || !list.isConnected || Date.now() - started > 60_000) { finish(); return; }
    void fetch(`/api/v1/streams/${slug}/feed?limit=5${unreadView ? "&unread=true" : ""}`, { credentials: "same-origin" })
      .then(async (response) => {
        if (!response.ok) { finish(); return; }
        const page = await response.json() as StreamFeedResponse;
        if (interrupted || !list.isConnected) { finish(); return; }
        if (page.rankingPending) { window.setTimeout(poll, 1000); return; }
        const current = Array.from(list.querySelectorAll<HTMLElement>(":scope > [data-story-id]"));
        if (list.children.length !== initial.length || current.length !== initial.length || current.some((row, i) => row !== initial[i]) || page.stories.length !== initial.length) { finish(); return; }
        const byId = new Map(current.map((row) => [row.dataset.storyId, row]));
        const desired = page.stories.map((story) => story.id);
        if (desired.every((id, i) => current[i]?.dataset.storyId === id)) { list.dataset.rankingMode = "ranked"; finish(); return; }
        const nodes = page.stories.map((story, index) => {
          let row = byId.get(story.id);
          if (!row) {
            const host = document.createElement("div");
            host.className = "infinite-feed-page";
            render(() => <StoryItem story={story} />, host);
            activateStoryFeedback(host);
            row = host;
          }
          const item = row.matches("[data-story-id]") ? row : row.querySelector<HTMLElement>("[data-story-id]");
          if (item) item.dataset.rank = String(index);
          return row;
        });
        list.replaceChildren(...nodes);
        list.dataset.rankingMode = "ranked";
        refreshFeedRows();
        finish();
      })
      .catch(finish);
  };
  poll();
  });
}

export function activateStoryFeedback(root: ParentNode): void {
  root.querySelectorAll<HTMLElement>("[data-story-read-toggle]").forEach((host) => {
    if (host.dataset.enhanced === "true") return;
    render(() => <StoryReadToggle storyId={host.closest<HTMLElement>("[data-story-id]")?.dataset.storyId ?? ""} initialRead={host.dataset.read === "true"} host={host} />, host);
    host.dataset.enhanced = "true";
  });
  root.querySelectorAll<HTMLElement>("[data-story-feedback-enhancement]").forEach((host) => {
    if (host.dataset.enhanced === "true") return;
    render(() => <StoryFeedback storyId={host.dataset.storyId ?? ""} initialFavorite={host.dataset.favorite === "true"} initialFeedback={host.dataset.feedback ?? ""} />, host);
    finishMount(host);
  });
}

export function activateStreamColors(root: ParentNode = document): void {
  void fetch("/api/v1/stream-colors", { credentials: "same-origin" }).then(async (response): Promise<Record<string, string>> => response.ok ? response.json() as Promise<Record<string, string>> : {}).then((colors) => {
    root.querySelectorAll<HTMLElement>("[data-stream-color]").forEach((link) => {
      const color = colors[link.dataset.streamColor ?? ""];
      if (color && /^#[0-9a-f]{6}$/i.test(color)) link.querySelector<HTMLElement>(".stream-dot")?.style.setProperty("background-color", color);
    });
  }).catch(() => {});
}

function activateInfiniteFeed(): void {
  const sentinel = document.querySelector<HTMLElement>("[data-infinite-feed]");
  const list = document.querySelector<HTMLElement>("[data-story-list]");
  if (!sentinel || !list || !("IntersectionObserver" in window)) return;
  let offset = Number(sentinel.dataset.offset ?? "0");
  let busy = false;
  const observer = new IntersectionObserver((entries) => {
    if (busy || !entries.some((entry) => entry.isIntersecting)) return;
    busy = true;
    const slug = encodeURIComponent(sentinel.dataset.stream ?? "all");
    const local = list.dataset.rankingMode === "local" ? "&local=true" : "";
    const unread = unreadView ? "&unread=true" : "";
    const start = unreadView ? list.querySelectorAll('.story-row[data-read="false"]:not([aria-busy])').length : offset;
    void fetch(`/api/v1/streams/${slug}/feed?offset=${start}&limit=10${local}${unread}`, { credentials: "same-origin" })
      .then(async (response) => {
        if (!response.ok) throw new Error();
        const page = await response.json() as StreamFeedResponse;
        if (page.stories.length > 0) {
          const loaded = new Set(Array.from(list.querySelectorAll<HTMLElement>(".story-row"), row => row.dataset.storyId));
          page.stories.forEach((story, index) => {
            if (loaded.has(story.id)) return;
            const host = document.createElement("div");
            host.className = "infinite-feed-page";
            list.append(host);
            render(() => <StoryItem story={story} />, host);
            const row = host.querySelector<HTMLElement>("[data-story-id]");
            if (row) row.dataset.rank = String(offset + index);
            activateStoryFeedback(host);
          });
          offset += page.stories.length;
          refreshFeedRows();
        }
        if (!page.hasMore || page.stories.length === 0) {
          observer.disconnect();
          sentinel.remove();
          refreshFeedRows();
        }
      })
      .catch(() => { sentinel.textContent = "More stories could not be loaded."; observer.disconnect(); })
      .finally(() => { busy = false; });
  }, { rootMargin: "400px 0px" });
  observer.observe(sentinel);
}

export function activateModernEnhancements(): void {
  activateStreamColors();
  document.querySelectorAll<HTMLElement>("article.story-row[data-story-id]").forEach((row, rank) => { row.dataset.rank = String(rank); });

  document.querySelectorAll<HTMLElement>("[data-mobile-nav-enhancement]").forEach((host) => {
    render(() => <MobileNavigation username={host.dataset.username ?? "Account"} host={host} activeStream={host.dataset.activeStream ?? ""} activeHref={host.dataset.activeHref ?? ""} digestStreams={host.dataset.digestStreams === "true"} />, host);
    finishMount(host);
  });
  document.querySelectorAll<HTMLElement>("[data-account-enhancement]").forEach((host) => {
    render(() => <AccountMenu username={host.dataset.username ?? "Account"} />, host);
    finishMount(host);
  });
  document.querySelectorAll<HTMLElement>("[data-feed-toolbar-enhancement]").forEach((host) => {
    render(() => <FeedToolbar />, host);
    finishMount(host);
  });
  activateStoryFeedback(document);
  document.querySelectorAll<HTMLElement>("[data-story-actions-enhancement]").forEach((host) => {
    render(() => <StoryActions storyId={host.dataset.storyId ?? ""} initialRead={host.dataset.read === "true"} initialFavorite={host.dataset.favorite === "true"} initialFeedback={host.dataset.feedback ?? ""} />, host);
    finishMount(host);
  });
  void activateBackgroundRanking().finally(activateInfiniteFeed);
}
