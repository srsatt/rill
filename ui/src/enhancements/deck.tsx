import { createSignal, onCleanup, onMount } from "solid-js";
import { mobileFeed } from "./swipe";
import { highlightCard } from "./content-card";

export function DeckSwitch(props: { refresh: () => void }) {
  const list = document.querySelector<HTMLElement>("[data-story-list]")!;
  const [deck, setDeck] = createSignal(false);
  const apply = () => {
    list.toggleAttribute("data-deck", mobileFeed.matches && deck());
    props.refresh();
  };
  const change = (enabled: boolean) => {
    setDeck(enabled);
    try { localStorage.setItem("rill-feed-layout", enabled ? "deck" : "list"); } catch {}
    apply();
  };
  onMount(() => {
    try { setDeck(localStorage.getItem("rill-feed-layout") === "deck"); } catch {}
    mobileFeed.addEventListener("change", apply);
    apply();
  });
  onCleanup(() => mobileFeed.removeEventListener("change", apply));
  return (
    <div class="deck-switch" role="group" aria-label="Feed layout">
      <button type="button" aria-pressed={!deck()} onClick={() => change(false)}>List</button>
      <button type="button" aria-pressed={deck()} onClick={() => change(true)}>Deck</button>
    </div>
  );
}

export function enablePreview(row: HTMLElement) {
  const button = row.querySelector<HTMLButtonElement>(".deck-preview");
  const link = row.querySelector<HTMLAnchorElement>(".story-title a");
  if (!button || !link || link.origin !== location.origin) return;
  let request: AbortController | undefined;
  const body = document.createElement("div");
  body.setAttribute("aria-live", "polite");
  button.addEventListener("click", async () => {
    button.setAttribute("aria-expanded", String(!request));
    if (request) {
      request.abort();
      request = undefined;
      body.remove();
      button.textContent = "Read full story";
      return;
    }
    button.textContent = "Show summary";
    body.textContent = "Loading story…";
    button.after(body);
    if (row.getBoundingClientRect().top < 0) row.scrollIntoView();
    request = new AbortController();
    const { signal } = request;
    try {
      const response = await fetch(link.href, { signal, mode: "same-origin" });
      if (!response.ok) throw new Error();
      const article = new DOMParser().parseFromString(await response.text(), "text/html").querySelector(".story-document .article-body");
      if (!article) throw new Error();
      if (!signal.aborted) {
        body.replaceChildren(article);
        void highlightCard(article);
      }
    } catch {
      if (signal.aborted) return;
      const open = document.createElement("a");
      open.href = link.href;
      open.textContent = "Open story";
      body.replaceChildren("Preview unavailable. ", open);
    }
  });
}

export function closePreview(root: HTMLElement) {
  root.querySelector<HTMLButtonElement>('.deck-preview[aria-expanded="true"]')?.click();
}

export function updateDeck(list: HTMLElement, rows: HTMLElement[]) {
  const enabled = list.hasAttribute("data-deck");
  const queue = rows.filter(row => !row.hidden && !row.dataset.swiped);
  const current = queue.find(row => row.hasAttribute("data-current")) ?? queue[0];
  for (const row of rows) {
    if (row.hasAttribute("data-current") && (!enabled || row !== current)) closePreview(row);
    row.toggleAttribute("data-current", row === current);
  }
  const sentinel = document.querySelector<HTMLElement>("[data-infinite-feed]");
  if (sentinel) sentinel.hidden = enabled && queue.length > 2;
  const empty = document.querySelector<HTMLElement>(".swipe-end");
  if (empty) empty.toggleAttribute("data-empty", enabled && !current && !sentinel);
}
