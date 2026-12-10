import { render } from "solid-js/web";
import { streamLinks } from "./components/ModernShell";
import { activateStreamColors } from "./enhancements/modern";

interface ActionView {
  id: string;
  name: string;
  enabled: boolean;
  event: string;
  config: { url: string; method: string; bodyTemplate?: unknown };
  hasHeaders: boolean;
}

interface StreamFilter {
  includeTopics?: string[];
  excludeTopics?: string[];
}

interface StreamView {
  name: string;
  slug: string;
  icon: string | null;
  semanticDescription: string | null;
  rankingInstruction: string | null;
  filter: StreamFilter;
}

interface DigestSchedule { id: string; streamSlug: string; cron: string; timezone: string; topN: number; enabled: boolean; nextRunAt: number; }

interface UserPreferences {
  aiFreeMode: boolean;
  streamMembershipMode: "multiple" | "exclusive";
  fontFamily: "sans" | "serif";
  processingPrompt: string;
  summaryLanguage: string;
}

let draggedStreamSlug = "";

function csrfToken(): string {
  return document.cookie.split(";").map((part) => part.trim().split("="))
    .find(([name]) => name === "rill_csrf")?.[1] ?? "";
}

async function api(path: string, init?: RequestInit): Promise<Response> {
  const headers = new Headers(init?.headers);
  if (init?.method && init.method !== "GET") headers.set("x-csrf-token", csrfToken());
  return fetch(path, { ...init, headers, credentials: "same-origin" });
}

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (text !== undefined) element.textContent = text;
  return element;
}

function report(message: string): void {
  const output = document.getElementById("settings-error");
  if (!(output instanceof HTMLParagraphElement)) return;
  output.textContent = message;
  output.hidden = !message;
}

function commaValues(value: FormDataEntryValue | null): string[] {
  return String(value ?? "").split(",").map((item) => item.trim().toLocaleLowerCase()).filter(Boolean);
}

function slugify(value: FormDataEntryValue | null): string {
  return String(value ?? "stream").toLocaleLowerCase().normalize("NFKD")
    .replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64) || "stream";
}

async function jsonMutation(path: string, body: unknown, message: string): Promise<boolean> {
  const response = await api(path, {
    method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body),
  });
  if (!response.ok) report(message);
  return response.ok;
}

function collectionRow(title: string, subtitle: string, select: () => void): HTMLButtonElement {
  const row = node("button");
  row.type = "button";
  row.className = "settings-list-row";
  row.setAttribute("aria-pressed", "false");
  row.append(node("strong", title), node("span", subtitle));
  row.addEventListener("click", select);
  return row;
}

function selectRow(list: HTMLElement, row: HTMLElement): void {
  list.querySelectorAll<HTMLElement>(".settings-list-row").forEach((item) => item.setAttribute("aria-pressed", String(item === row)));
}

function actionDetail(action: ActionView, reload: () => Promise<void>): HTMLElement {
  const detail = node("article");
  detail.className = "settings-preview";
  detail.append(
    node("h3", action.name),
    node("p", `${action.config.method} ${action.config.url}`),
    node("p", `Runs on Favorite · ${action.config.bodyTemplate ? "custom JSON body" : "default event body"} · private headers: ${action.hasHeaders ? "encrypted" : "none"}`),
  );
  const toggle = node("button", action.enabled ? "Pause" : "Enable");
  toggle.type = "button";
  toggle.addEventListener("click", async () => {
    const response = await api(`/api/v1/actions/${action.id}/enabled`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ enabled: !action.enabled }),
    });
    if (response.ok) await reload(); else report("Favorite action could not be updated.");
  });
  const remove = node("button", "Remove");
  remove.type = "button";
  remove.addEventListener("click", async () => {
    const response = await api(`/api/v1/actions/${action.id}`, { method: "DELETE" });
    if (response.ok) await reload(); else report("Favorite action could not be removed.");
  });
  detail.append(toggle, remove);
  return detail;
}

function streamDetail(stream: StreamView, reload: () => Promise<void>): HTMLElement {
  const detail = node("article");
  detail.className = "settings-preview";
  const title = node("div");
  title.className = "settings-preview-heading";
  const link = node("a", stream.name);
  link.href = `/stream/${stream.slug}`;
  title.append(link, node("span", stream.slug === "all" ? "Built-in" : "Custom"));
  detail.append(
    title,
    node("p", stream.semanticDescription || (stream.slug === "all" ? "Every story in one complete view." : "A broad reading lane.")),
    node("p", stream.rankingInstruction ? `Ranking: ${stream.rankingInstruction}` : "Default ranking"),
  );
  const colorLabel = node("label", "Stream color"); colorLabel.className = "stream-color-label";
  const color = node("input"); color.type = "color"; color.value = "#4f46e5"; color.disabled = true; colorLabel.append(color);
  const colorStatus = node("span"); colorStatus.role = "status"; colorLabel.append(colorStatus); detail.append(colorLabel);
  void api("/api/v1/stream-colors").then(async (response) => { if (!response.ok) throw new Error("request failed"); const colors = await response.json() as Record<string, string>; if (colors[stream.slug]) color.value = colors[stream.slug]; color.disabled = false; }).catch(() => { colorStatus.textContent = "Color could not be loaded."; });
  color.addEventListener("change", async () => {
    color.disabled = true;
    try { const response = await api(`/api/v1/streams/${encodeURIComponent(stream.slug)}/color`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ color: color.value }) }); if (!response.ok) throw new Error("request failed"); colorStatus.textContent = "Saved."; }
    catch { colorStatus.textContent = "Color could not be saved."; }
    finally { color.disabled = false; }
  });
  if (stream.slug === "all") return detail;

  const form = node("form");
  form.className = "admin-form compact";
  const field = (labelText: string, name: string, value: string, multiline = false) => {
    const label = node("label", labelText);
    const input = multiline ? node("textarea") : node("input");
    input.name = name;
    input.value = value;
    label.append(input);
    return label;
  };
  form.append(
    field("Name", "name", stream.name),
    field("What belongs here?", "semanticDescription", stream.semanticDescription ?? "", true),
    field("What ranks higher?", "rankingInstruction", stream.rankingInstruction ?? "", true),
    field("Include topics", "includeTopics", (stream.filter.includeTopics ?? []).join(", ")),
    field("Exclude topics", "excludeTopics", (stream.filter.excludeTopics ?? []).join(", ")),
  );
  const actions = node("div");
  actions.className = "settings-detail-actions";
  const save = node("button", "Save");
  save.className = "primary-action";
  const remove = node("button", "Delete");
  remove.type = "button";
  remove.className = "danger-action";
  actions.append(save, remove);
  form.append(actions);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(form);
    if (await jsonMutation(`/api/v1/streams/${stream.slug}`, {
      name: data.get("name"), icon: stream.icon,
      semanticDescription: data.get("semanticDescription") || null,
      rankingInstruction: data.get("rankingInstruction") || null,
      filter: { ...stream.filter, includeTopics: commaValues(data.get("includeTopics")), excludeTopics: commaValues(data.get("excludeTopics")) },
    }, "Stream could not be updated.")) await reload();
  });
  remove.addEventListener("click", async () => {
    const response = await api(`/api/v1/streams/${stream.slug}`, { method: "DELETE" });
    if (response.ok) await reload(); else report("Stream could not be deleted.");
  });
  detail.append(form);
  const digest = node("section"); digest.className = "stream-digest-settings";
  const heading = node("h3", "Digest");
  const digestForm = node("form"); digestForm.className = "admin-form";
  const enabledLabel = node("label"); enabledLabel.className = "checkbox-label";
  const enabled = node("input"); enabled.type = "checkbox"; enabled.name = "enabled";
  enabled.disabled = true;
  enabledLabel.append(enabled, document.createTextNode(" Enable digest for this stream"));
  const fields = node("div"); fields.className = "admin-form";
  const cron = node("input"); cron.name = "cron"; cron.value = "0 8,18 * * *"; cron.required = true;
  const timezone = node("input"); timezone.name = "timezone"; timezone.value = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"; timezone.required = true;
  const descriptionLabel = node("label", "Describe the schedule");
  const description = node("input"); description.placeholder = "Every morning at 8"; description.maxLength = 500; descriptionLabel.append(description);
  const interpret = node("button", "Interpret schedule"); interpret.type = "button"; interpret.className = "secondary-action";
  const interpretation = node("p"); interpretation.role = "status";
  const advanced = node("details"); advanced.className = "advanced-options"; advanced.append(node("summary", "Manual schedule"));
  const cronLabel = node("label", "Schedule (minute hour day month weekday)"); cronLabel.append(cron); advanced.append(cronLabel);
  const limit = node("input"); limit.type = "number"; limit.name = "topN"; limit.min = "1"; limit.max = "50"; limit.value = "5"; limit.required = true;
  const limitMode = node("select");
  for (const [value, text] of [["limited", "Choose a limit"], ["all", "All available items"]]) { const option = node("option", text); option.value = value; limitMode.append(option); }
  const limitLabel = node("label", "Maximum articles"); limitLabel.append(limit);
  fields.append(descriptionLabel, interpret, interpretation, advanced);
  for (const [text, control] of [["Time zone", timezone], ["Articles per digest", limitMode]] as const) {
    const label = node("label", text); label.append(control); fields.append(label);
  }
  fields.append(limitLabel);
  const saveDigest = node("button", "Save digest settings"); saveDigest.type = "submit"; saveDigest.className = "primary-action";
  const status = node("p"); status.role = "status";
  const nextRun = node("p"); nextRun.className = "field-help"; nextRun.hidden = true;
  let schedule: DigestSchedule | undefined;
  let interpretedDescription = "";
  let manualScheduleEdited = false;
  const showNextRun = () => {
    nextRun.hidden = !schedule?.enabled || !enabled.checked || cron.value !== schedule.cron || timezone.value !== schedule.timezone;
    if (!nextRun.hidden && schedule) {
      try {
        const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short", timeZone: schedule.timezone }).format(new Date(schedule.nextRunAt * 1000));
        nextRun.textContent = `Next scheduled: ${date} (${schedule.timezone})`;
      } catch { nextRun.hidden = true; }
    }
  };
  const syncFields = () => { fields.hidden = !enabled.checked; limitLabel.hidden = limitMode.value === "all"; cron.disabled = timezone.disabled = limitMode.disabled = !enabled.checked; limit.disabled = !enabled.checked || limitMode.value === "all"; showNextRun(); };
  syncFields();
  enabled.addEventListener("change", syncFields);
  limitMode.addEventListener("change", syncFields);
  cron.addEventListener("input", () => { manualScheduleEdited = true; showNextRun(); }); timezone.addEventListener("input", showNextRun);
  description.addEventListener("input", () => { manualScheduleEdited = false; interpretation.textContent = ""; });
  interpret.addEventListener("click", async () => {
    interpret.disabled = true; interpretation.textContent = "";
    const requestedDescription = description.value.trim(); const requestedTimezone = timezone.value;
    try {
      const response = await api("/api/v1/digest-schedules/interpret", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ description: requestedDescription, timezone: requestedTimezone }) });
      if (!response.ok) throw new Error("request failed");
      if (description.value.trim() !== requestedDescription || timezone.value !== requestedTimezone) { interpretation.textContent = "Schedule changed. Interpret it again."; return; }
      const result = await response.json() as { cron: string; nextRunAt: number }; cron.value = result.cron; showNextRun();
      interpretedDescription = requestedDescription; manualScheduleEdited = false;
      const next = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short", timeZone: timezone.value }).format(new Date(result.nextRunAt * 1000));
      interpretation.textContent = `Next scheduled: ${next} (${timezone.value})`; advanced.open = true;
    } catch { interpretation.textContent = "Could not interpret the schedule. Enter it manually."; advanced.open = true; cron.focus(); }
    finally { interpret.disabled = false; }
  });
  digestForm.append(enabledLabel, fields, nextRun, saveDigest, status); digest.append(heading, digestForm); detail.append(digest);
  saveDigest.disabled = true;
  void api("/api/v1/digest-schedules").then(async (response) => {
    if (!response.ok) throw new Error("request failed");
    schedule = ((await response.json()) as DigestSchedule[]).find((item) => item.streamSlug === stream.slug);
    if (schedule) { enabled.checked = schedule.enabled; cron.value = schedule.cron; timezone.value = schedule.timezone; limitMode.value = schedule.topN === 0 ? "all" : "limited"; if (schedule.topN !== 0) limit.value = String(schedule.topN); }
    syncFields(); enabled.disabled = false; saveDigest.disabled = false;
  }).catch(() => { status.textContent = "Digest settings could not be loaded."; });
  digestForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (enabled.checked && description.value.trim() && description.value.trim() !== interpretedDescription && !manualScheduleEdited) { interpretation.textContent = "Interpret the schedule or enter it manually before saving."; description.focus(); return; }
    saveDigest.disabled = true;
    try {
      const response = enabled.checked
        ? await api("/api/v1/digest-schedules", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ streamSlug: stream.slug, cron: cron.value, timezone: timezone.value, topN: limitMode.value === "all" ? 0 : Number(limit.value) }) })
        : schedule?.enabled ? await api(`/api/v1/digest-schedules/${encodeURIComponent(schedule.id)}`, { method: "DELETE" }) : null;
      if (response && !response.ok) throw new Error("request failed");
      if (enabled.checked && response) schedule = await response.json() as DigestSchedule;
      else if (schedule) schedule.enabled = false;
      showNextRun();
      status.textContent = "Saved.";
    } catch { status.textContent = "Digest settings could not be saved. Check the schedule and time zone."; }
    finally { saveDigest.disabled = false; }
  });
  return detail;
}

function streamRow(
  stream: StreamView,
  index: number,
  streams: StreamView[],
  select: (row: HTMLElement) => void,
  reload: () => Promise<void>,
): HTMLElement {
  const wrapper = node("div");
  wrapper.className = "settings-list-entry";
  wrapper.dataset.streamSlug = stream.slug;
  const row = collectionRow(stream.name, stream.semanticDescription || (stream.slug === "all" ? "Every story" : "Reading lane"), () => select(row));
  wrapper.append(row);
  if (stream.slug === "all") return wrapper;

  const move = async (destination: number) => {
    if (destination < 1 || destination >= streams.length || destination === index) return;
    const slugs = streams.map((item) => item.slug);
    const [moved] = slugs.splice(index, 1);
    slugs.splice(destination, 0, moved);
    if (await jsonMutation("/api/v1/streams/reorder", { slugs }, "Stream order could not be changed.")) await reload();
  };
  const handle = node("span", "⋮⋮");
  handle.className = "stream-drag-handle";
  handle.draggable = true;
  handle.setAttribute("aria-hidden", "true");
  handle.addEventListener("dragstart", (event) => {
    draggedStreamSlug = stream.slug;
    event.dataTransfer?.setData("text/plain", stream.slug);
    wrapper.classList.add("is-dragging");
  });
  handle.addEventListener("dragend", () => { wrapper.classList.remove("is-dragging"); draggedStreamSlug = ""; });
  wrapper.addEventListener("dragover", (event) => event.preventDefault());
  wrapper.addEventListener("drop", (event) => {
    event.preventDefault();
    const source = event.dataTransfer?.getData("text/plain") || draggedStreamSlug;
    const sourceIndex = streams.findIndex((item) => item.slug === source);
    const destination = Math.max(1, index);
    if (sourceIndex < 1 || sourceIndex === destination) return;
    const slugs = streams.map((item) => item.slug);
    const [moved] = slugs.splice(sourceIndex, 1);
    slugs.splice(destination, 0, moved);
    void jsonMutation("/api/v1/streams/reorder", { slugs }, "Stream order could not be changed.").then((ok) => { if (ok) return reload(); });
  });
  const controls = node("div");
  controls.className = "stream-order-controls";
  for (const [label, destination, symbol] of [["Move up", index - 1, "↑"], ["Move down", index + 1, "↓"]] as const) {
    const button = node("button", symbol);
    button.type = "button";
    button.setAttribute("aria-label", `${label} ${stream.name}`);
    button.disabled = destination < 1 || destination >= streams.length;
    button.addEventListener("click", () => void move(destination));
    controls.append(button);
  }
  wrapper.prepend(handle);
  wrapper.append(controls);
  return wrapper;
}

function activatePreferences(): void {
  const form = document.getElementById("user-preferences");
  const status = document.getElementById("preferences-status");
  if (!(form instanceof HTMLFormElement) || !(status instanceof HTMLParagraphElement)) return;
  const aiFree = form.elements.namedItem("aiFreeMode");
  const membership = form.elements.namedItem("streamMembershipMode");
  const fontFamily = form.elements.namedItem("fontFamily");
  const processingPrompt = form.elements.namedItem("processingPrompt");
  const summaryLanguage = form.elements.namedItem("summaryLanguage");
  if (!(aiFree instanceof HTMLInputElement) || !(membership instanceof HTMLSelectElement) || !(fontFamily instanceof HTMLSelectElement) || !(processingPrompt instanceof HTMLTextAreaElement) || !(summaryLanguage instanceof HTMLInputElement)) return;
  void api("/api/v1/preferences").then(async (response) => {
    if (!response.ok) throw new Error();
    const preferences = await response.json() as UserPreferences;
    aiFree.checked = preferences.aiFreeMode;
    membership.value = preferences.streamMembershipMode;
    fontFamily.value = preferences.fontFamily;
    processingPrompt.value = preferences.processingPrompt;
    summaryLanguage.value = preferences.summaryLanguage;
  }).catch(() => report("Preferences could not be loaded."));
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    status.textContent = "Saving…";
    if (await jsonMutation("/api/v1/preferences", {
      aiFreeMode: aiFree.checked,
      streamMembershipMode: membership.value,
      fontFamily: fontFamily.value,
      processingPrompt: processingPrompt.value,
      summaryLanguage: summaryLanguage.value,
    }, "Preferences could not be saved.")) {
      status.textContent = "Saved.";
      document.querySelector(".modern-app")?.classList.toggle("reading-font-serif", fontFamily.value === "serif");
      document.querySelector(".modern-app")?.classList.toggle("reading-font-sans", fontFamily.value !== "serif");
    }
    else status.textContent = "";
  });
}

function activateStreams(): void {
  const form = document.getElementById("stream-create");
  const list = document.getElementById("stream-list");
  const detail = document.getElementById("stream-detail");
  const create = document.getElementById("stream-create-detail");
  const add = document.getElementById("add-stream");
  if (!(form instanceof HTMLFormElement) || !(list instanceof HTMLDivElement) || !detail || !create || !(add instanceof HTMLButtonElement)) return;
  const sidebar = document.getElementById("sidebar-stream-links");
  const mobile = document.querySelector<HTMLElement>("[data-mobile-nav-enhancement]");
  let disposeLinks: (() => void) | undefined;
  let selected = "all";
  const showCreate = () => {
    selected = "";
    list.querySelectorAll<HTMLElement>(".settings-list-row").forEach((item) => item.setAttribute("aria-pressed", "false"));
    detail.replaceChildren(create);
  };
  add.addEventListener("click", showCreate);
  const reload = async () => {
    const response = await api("/api/v1/streams");
    if (!response.ok) { report("Streams could not be loaded."); return; }
    const streams = await response.json() as StreamView[];
    const links = streams.map(({ name, slug }) => ({ name, slug }));
    const encodedLinks = JSON.stringify(links);
    if (mobile && mobile.dataset.streams !== encodedLinks) {
      mobile.dataset.streams = encodedLinks;
      if (sidebar) {
        disposeLinks?.();
        sidebar.replaceChildren();
        disposeLinks = render(() => streamLinks(links), sidebar);
        activateStreamColors(sidebar);
      }
    }
    let selectedRow: HTMLElement | undefined;
    const rows = streams.map((stream, index) => streamRow(stream, index, streams, (row) => {
      selected = stream.slug;
      selectRow(list, row);
      detail.replaceChildren(streamDetail(stream, reload));
    }, reload));
    list.replaceChildren(...rows);
    const selectedIndex = Math.max(0, streams.findIndex((stream) => stream.slug === selected));
    const stream = streams[selectedIndex];
    selectedRow = rows[selectedIndex]?.querySelector<HTMLElement>(".settings-list-row") ?? undefined;
    if (stream && selectedRow) {
      selectRow(list, selectedRow);
      detail.replaceChildren(streamDetail(stream, reload));
      selected = stream.slug;
    } else {
      showCreate();
    }
  };
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(form);
    if (await jsonMutation("/api/v1/streams", {
      name: data.get("name"), slug: slugify(data.get("name")),
      semanticDescription: data.get("semanticDescription") || null,
      rankingInstruction: data.get("rankingInstruction") || null,
      filter: { includeTopics: commaValues(data.get("includeTopics")), excludeTopics: commaValues(data.get("excludeTopics")) },
    }, "Stream could not be created.")) { selected = slugify(data.get("name")); form.reset(); await reload(); }
  });
  void reload();
}

function activateSettingsTabs(): void {
  const tabs = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-settings-tab]"));
  const panels = Array.from(document.querySelectorAll<HTMLElement>("[data-settings-panel]"));
  if (tabs.length === 0 || tabs.length !== panels.length) return;

  const select = (tab: HTMLButtonElement, focus: boolean) => {
    const value = tab.dataset.settingsTab;
    for (const item of tabs) {
      const selected = item === tab;
      item.setAttribute("aria-selected", String(selected));
      item.tabIndex = selected ? 0 : -1;
    }
    for (const panel of panels) panel.hidden = panel.dataset.settingsPanel !== value;
    if (focus) tab.focus();
  };

  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => select(tab, false));
    tab.addEventListener("keydown", (event) => {
      const target = event.key === "Home" ? 0
        : event.key === "End" ? tabs.length - 1
          : event.key === "ArrowRight" ? (index + 1) % tabs.length
            : event.key === "ArrowLeft" ? (index - 1 + tabs.length) % tabs.length
              : -1;
      if (target < 0) return;
      event.preventDefault();
      select(tabs[target], true);
    });
  });
}

function activateDeviceBrowser(): void {
  const panel = document.getElementById("settings-panel-devices");
  if (!panel) return;
  const selectors = Array.from(panel.querySelectorAll<HTMLElement>("[data-settings-select]"));
  const details = Array.from(panel.querySelectorAll<HTMLElement>("[data-settings-detail]"));
  const select = (selector: HTMLElement) => {
    const target = selector.dataset.settingsSelect;
    selectors.forEach((item) => {
      if (item.hasAttribute("aria-pressed")) item.setAttribute("aria-pressed", String(item === selector));
    });
    details.forEach((detail) => { detail.hidden = detail.dataset.settingsDetail !== target; });
  };
  selectors.forEach((selector) => selector.addEventListener("click", () => select(selector)));
  const visible = details.find((detail) => !detail.hidden);
  const initial = selectors.find((selector) => selector.dataset.settingsSelect === visible?.dataset.settingsDetail)
    ?? selectors.find((selector) => selector.hasAttribute("aria-pressed"));
  if (initial) select(initial);
}

interface ApiTokenView {
  id: string;
  name: string;
  scope: "read" | "setup";
  expiresAt: number;
  revokedAt: number | null;
}

function activateApiTokens(): void {
  const form = document.querySelector<HTMLFormElement>("#api-token-create");
  const submit = form?.querySelector<HTMLButtonElement>("button[type=submit]");
  const result = document.getElementById("api-token-result");
  const secret = document.querySelector<HTMLInputElement>("#api-token-secret");
  const list = document.getElementById("api-token-list");
  const status = document.getElementById("api-token-status");
  const error = document.getElementById("api-token-error");
  if (!form || !submit || !result || !secret || !list || !status || !error) return;

  const problem = (message: string) => {
    error.textContent = message;
    error.hidden = !message;
  };
  const clearSecret = () => {
    secret.value = "";
    result.hidden = true;
  };
  let request = 0;
  let loaded = false;
  const refresh = async (revoked?: string) => {
    const current = ++request;
    try {
      const response = await api("/api/v1/api-tokens");
      if (!response.ok) throw new Error();
      const tokens: ApiTokenView[] = await response.json();
      if (current !== request) return;
      loaded = true;
      const rows = tokens.map((token) => {
        const row = node("li");
        const expires = new Date(token.expiresAt * 1000);
        const ended = token.revokedAt !== null || expires.getTime() <= Date.now();
        const access = token.scope === "setup" ? "Read and configure" : "Read only";
        const detail = token.revokedAt !== null ? "Revoked"
          : `${ended ? "Expired" : "Expires"} ${expires.toLocaleDateString()}`;
        const text = node("div");
        text.append(node("strong", token.name), node("p", `${access} · ${detail}`));
        row.append(text);
        if (!ended) {
          const revoke = node("button", "Revoke");
          revoke.className = "danger-action";
          revoke.setAttribute("aria-label", `Revoke ${token.name}`);
          revoke.addEventListener("click", async () => {
            if (!window.confirm(`Revoke “${token.name}”? Clients using it will lose access.`)) return;
            revoke.disabled = true;
            problem("");
            try {
              const response = await api(`/api/v1/api-tokens/${encodeURIComponent(token.id)}`, { method: "DELETE" });
              if (!response.ok) throw new Error();
              clearSecret();
              status.textContent = `Revoked ${token.name}.`;
              await refresh(token.id);
            } catch {
              problem("Token could not be revoked. Try again.");
              revoke.disabled = false;
            }
          });
          row.append(revoke);
        }
        if (token.id === revoked) row.tabIndex = -1;
        return row;
      });
      list.replaceChildren(...rows);
      if (revoked) list.querySelector<HTMLElement>('[tabindex="-1"]')?.focus();
    } catch {
      if (current === request) problem("API tokens could not be loaded.");
    }
  };

  document.getElementById("settings-tab-api")?.addEventListener("click", () => { if (!loaded) void refresh(); });
  document.getElementById("settings-tab-api")?.addEventListener("focus", () => { if (!loaded) void refresh(); });
  document.getElementById("api-token-dismiss")?.addEventListener("click", () => { clearSecret(); submit.focus(); });
  document.getElementById("api-token-copy")?.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(secret.value);
      status.textContent = "Token copied.";
    } catch {
      secret.focus();
      secret.select();
      status.textContent = "Copy the selected token.";
    }
  });
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    submit.disabled = true;
    problem("");
    status.textContent = "";
    const data = new FormData(form);
    try {
      const response = await api("/api/v1/api-tokens", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          name: data.get("name"),
          scope: data.get("scope"),
          expiresInDays: Number(data.get("expiresInDays")),
        }),
      });
      if (!response.ok) throw new Error();
      const created: { token: string } = await response.json();
      secret.value = created.token;
      result.hidden = false;
      status.textContent = "Token created.";
      form.reset();
      secret.focus();
      secret.select();
      await refresh();
    } catch {
      problem("Token could not be created. Check its name and try again.");
    } finally {
      submit.disabled = false;
    }
  });
}

export function activateUserSettings(): void {
  activateSettingsTabs();
  activateApiTokens();
  activateDeviceBrowser();
  activatePreferences();
  activateStreams();
  const form = document.getElementById("favorite-action-create");
  const list = document.getElementById("favorite-action-list");
  const detail = document.getElementById("favorite-action-detail");
  const create = document.getElementById("favorite-action-create-detail");
  const add = document.getElementById("add-favorite-action");
  if (!(form instanceof HTMLFormElement) || !(list instanceof HTMLDivElement) || !detail || !create || !(add instanceof HTMLButtonElement)) return;
  let selectedAction = "";
  const showCreate = () => {
    selectedAction = "";
    list.querySelectorAll<HTMLElement>(".settings-list-row").forEach((item) => item.setAttribute("aria-pressed", "false"));
    detail.replaceChildren(create);
  };
  add.addEventListener("click", showCreate);

  const reload = async () => {
    const response = await api("/api/v1/actions");
    if (!response.ok) {
      report("Favorite actions could not be loaded.");
      return;
    }
    const actions = await response.json() as ActionView[];
    const rows = actions.map((action) => collectionRow(action.name, `${action.config.method} ${action.config.url}`, () => {
      selectedAction = action.id;
      selectRow(list, rows[actions.indexOf(action)]);
      detail.replaceChildren(actionDetail(action, reload));
    }));
    list.replaceChildren(...(rows.length ? rows : [node("p", "No actions yet.")]));
    const selectedIndex = Math.max(0, actions.findIndex((action) => action.id === selectedAction));
    if (actions[selectedIndex] && rows[selectedIndex]) {
      selectedAction = actions[selectedIndex].id;
      selectRow(list, rows[selectedIndex]);
      detail.replaceChildren(actionDetail(actions[selectedIndex], reload));
    } else {
      showCreate();
    }
    report("");
  };

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(form);
    let headers: Record<string, string>;
    let bodyTemplate: unknown = null;
    try {
      const parsed = JSON.parse(String(data.get("headers") || "{}")) as unknown;
      if (!parsed || Array.isArray(parsed) || typeof parsed !== "object"
        || Object.values(parsed).some((value) => typeof value !== "string")) throw new Error();
      headers = parsed as Record<string, string>;
    } catch {
      report("Private headers must be a JSON object.");
      return;
    }
    const rawTemplate = String(data.get("body_template") || "").trim();
    if (rawTemplate) {
      try {
        bodyTemplate = JSON.parse(rawTemplate) as unknown;
      } catch {
        report("Body template must be valid JSON.");
        return;
      }
    }
    const headerName = String(data.get("header_name") || "").trim();
    const headerValue = String(data.get("header_value") || "");
    if (Boolean(headerName) !== Boolean(headerValue)) { report("Private header name and value are both required."); return; }
    if (headerName) headers[headerName] = headerValue;
    const response = await api("/api/v1/actions", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        name: data.get("name"),
        url: data.get("url"),
        method: data.get("method"),
        timeoutSeconds: 15,
        maximumResponseBytes: 65_536,
        maximumAttempts: 5,
        bodyTemplate,
        headers,
        enabled: true,
      }),
    });
    if (!response.ok) {
      report("Favorite action could not be created.");
      return;
    }
    selectedAction = String((await response.clone().json().catch(() => ({ id: "" })))?.id ?? "");
    form.reset();
    await reload();
  });

  void reload();
}
