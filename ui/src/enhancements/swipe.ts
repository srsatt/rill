export const mobileFeed = window.matchMedia("(max-width: 768px)");

export function enableSwipe(row: HTMLElement, choose: (action: "like" | "dislike") => Promise<void>) {
  const card = row.querySelector<HTMLElement>(".story-card-content")!;
  let start: PointerEvent | undefined;
  let dragging = false;
  const reset = () => {
    start = undefined;
    dragging = false;
    delete row.dataset.swipe;
    card.style.removeProperty("transform");
  };
  row.addEventListener("pointerdown", event => {
    if (!event.isPrimary) { reset(); return; }
    if (!row.closest("[data-story-list][data-unread=false], [data-deck]") || !mobileFeed.matches || event.pointerType !== "touch" || row.dataset.saving ||
        (event.target as Element).closest("button, input, summary, pre, table, .article-body")) return;
    start = event;
  });
  row.addEventListener("pointermove", event => {
    if (!start || event.pointerId !== start.pointerId) return;
    const dx = event.clientX - start.clientX;
    const dy = event.clientY - start.clientY;
    if (!dragging) {
      if (Math.abs(dy) > Math.abs(dx)) { reset(); return; }
      if (Math.abs(dx) < 10) return;
      row.setPointerCapture(event.pointerId);
      dragging = true;
    }
    row.dataset.swipe = dx < 0 ? "Dislike" : "Like";
    const tilt = row.closest("[data-deck]") && !matchMedia("(prefers-reduced-motion: reduce)").matches
      ? Math.max(-9, Math.min(9, dx / 20)) : 0;
    card.style.transform = `translateX(${dx}px) rotate(${tilt}deg)`;
  });
  row.addEventListener("pointercancel", reset);
  row.addEventListener("lostpointercapture", event => {
    // Taking capture from the headline also bubbles a loss event from the link.
    if (event.target === row && start?.pointerId === event.pointerId) reset();
  });
  row.addEventListener("pointerup", event => {
    if (!start || event.pointerId !== start.pointerId) return;
    const dx = event.clientX - start.clientX;
    const commit = dragging && mobileFeed.matches && Math.abs(dx) >= row.clientWidth * .28;
    start = undefined;
    if (commit) void choose(dx < 0 ? "dislike" : "like").finally(reset);
    else reset();
  });
}
export function enableDigestSwipes(editions: HTMLElement) {
  let open: HTMLElement | null = null;
  let start: PointerEvent | undefined;
  let dragging = false;

  function close() {
    open?.removeAttribute("data-revealed");
    open = null;
  }
  document.addEventListener("pointerdown", event => {
    if (!open?.contains(event.target as Node) || !(event.target as Element).closest("summary, .digest-swipe-actions")) close();
  }, true);
  document.addEventListener("keydown", event => {
    if (event.key === "Escape" && open) {
      open.querySelector("summary")?.focus();
      close();
    }
  });
  mobileFeed.addEventListener("change", close);

  editions.addEventListener("pointerdown", event => {
    dragging = false;
    if (!mobileFeed.matches || !event.isPrimary || event.button !== 0) return;
    if (!(event.target as Element).closest("summary, .digest-swipe-actions")) return;
    start = event;
  });
  editions.addEventListener("pointermove", event => {
    if (!start || start.pointerId !== event.pointerId) return;
    const dx = event.clientX - start.clientX;
    if (!dragging) {
      if (Math.abs(event.clientY - start.clientY) > Math.abs(dx)) { start = undefined; return; }
      if (Math.abs(dx) < 8) return;
      editions.setPointerCapture(event.pointerId);
      dragging = true;
    }
    const entry = (start.target as Element).closest<HTMLElement>("[data-digest-entry]")!;
    const actions = entry.querySelector<HTMLElement>(".digest-swipe-actions")!;
    const width = actions.offsetWidth;
    const offset = Math.min(0, Math.max(-width, dx - (open === entry ? width : 0)));
    entry.setAttribute("data-dragging", "");
    entry.style.setProperty("--digest-drag", offset + "px");
    actions.style.height = entry.querySelector("summary")!.offsetHeight + "px";
  });
  function release(event: PointerEvent) {
    if (!start || start.pointerId !== event.pointerId) return;
    const entry = (start.target as Element).closest<HTMLElement>("[data-digest-entry]")!;
    const distance = start.clientX - event.clientX;
    start = undefined;
    if (!dragging) return;
    entry.removeAttribute("data-dragging");
    entry.style.removeProperty("--digest-drag");
    if (event.type !== "pointerup") return;
    if (distance > 32) {
      open = entry;
      entry.setAttribute("data-revealed", "");
    } else if (distance < -24) close();
  }
  editions.addEventListener("pointerup", release);
  editions.addEventListener("pointercancel", release);
  editions.addEventListener("click", event => {
    if (dragging && event.detail) {
      event.preventDefault();
      event.stopPropagation();
      dragging = false;
    } else if (open) {
      if ((event.target as Element).closest("summary")) event.preventDefault();
      close();
    }
  }, true);
  return close;
}
