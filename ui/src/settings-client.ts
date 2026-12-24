import { activateSettingsTabs } from "./shared/tabs";
import { api, node } from "./shared/forms";
import { digestSettings } from "./shared/digest-settings";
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
  summaryPrompt: string | null;
  filter: StreamFilter;
}

interface UserPreferences {
  aiFreeMode: boolean;
  streamMembershipMode: "exclusive";
  fontFamily: "sans" | "serif";
  processingPrompt: string;
  summaryLanguage: string;
}

let draggedStreamSlug = "";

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
  const color = node("input"); color.type = "color"; const marker = document.querySelector<HTMLElement>(`#sidebar-stream-links [data-stream-color="${CSS.escape(stream.slug)}"] .stream-dot`);
  color.value = marker && getComputedStyle(marker).getPropertyValue("--stream-marker").trim() || "#71717a"; color.disabled = true; colorLabel.append(color);
  const colorStatus = node("span"); colorStatus.role = "status"; colorLabel.append(colorStatus); detail.append(colorLabel);
  void api("/api/v1/stream-colors").then(async (response) => { if (!response.ok) throw new Error("request failed"); const colors = await response.json() as Record<string, string>; if (colors[stream.slug]) color.value = colors[stream.slug]; color.disabled = false; }).catch(() => { colorStatus.textContent = "Color could not be loaded."; });
  color.addEventListener("change", async () => {
    color.disabled = true;
    try { const response = await api(`/api/v1/streams/${encodeURIComponent(stream.slug)}/color`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ color: color.value }) }); if (!response.ok) throw new Error("request failed"); colorStatus.textContent = "Saved."; activateStreamColors(); }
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
    if (name === "summaryPrompt") {
      input.maxLength = 4000;
      input.placeholder = "Explain unfamiliar terms. Include benchmark results when available.";
    }
    input.value = value;
    label.append(input);
    return label;
  };
  form.append(
    field("Name", "name", stream.name),
    field("What belongs here?", "semanticDescription", stream.semanticDescription ?? "", true),
    field("AI summary instructions", "summaryPrompt", stream.summaryPrompt ?? "", true),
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
      summaryPrompt: String(data.get("summaryPrompt") ?? "").trim(),
      rankingInstruction: data.get("rankingInstruction") || null,
      filter: { ...stream.filter, includeTopics: commaValues(data.get("includeTopics")), excludeTopics: commaValues(data.get("excludeTopics")) },
    }, "Stream could not be updated.")) await reload();
  });
  remove.addEventListener("click", async () => {
    const response = await api(`/api/v1/streams/${stream.slug}`, { method: "DELETE" });
    if (response.ok) await reload(); else report("Stream could not be deleted.");
  });
  detail.append(form);
  detail.append(digestSettings({ streamSlug: stream.slug }));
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
  const fontFamily = form.elements.namedItem("fontFamily");
  const processingPrompt = form.elements.namedItem("processingPrompt");
  const summaryLanguage = form.elements.namedItem("summaryLanguage");
  if (!(aiFree instanceof HTMLInputElement) || !(fontFamily instanceof HTMLSelectElement) || !(processingPrompt instanceof HTMLTextAreaElement) || !(summaryLanguage instanceof HTMLInputElement)) return;
  void api("/api/v1/preferences").then(async (response) => {
    if (!response.ok) throw new Error();
    const preferences = await response.json() as UserPreferences;
    aiFree.checked = preferences.aiFreeMode;
    fontFamily.value = preferences.fontFamily;
    processingPrompt.value = preferences.processingPrompt;
    summaryLanguage.value = preferences.summaryLanguage;
  }).catch(() => report("Preferences could not be loaded."));
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    status.textContent = "Saving…";
    if (await jsonMutation("/api/v1/preferences", {
      aiFreeMode: aiFree.checked,
      streamMembershipMode: "exclusive",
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
      summaryPrompt: String(data.get("summaryPrompt") ?? "").trim(),
      rankingInstruction: data.get("rankingInstruction") || null,
      filter: { includeTopics: commaValues(data.get("includeTopics")), excludeTopics: commaValues(data.get("excludeTopics")) },
    }, "Stream could not be created.")) { selected = slugify(data.get("name")); form.reset(); await reload(); }
  });
  void reload();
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
