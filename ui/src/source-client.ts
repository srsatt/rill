interface SourceView {
  id: string; kind: string; name: string; visibility: string; audience: string; enabled: boolean;
  editable: boolean; processingPrompt: string; summaryEnabled: boolean;
  lastSuccessAt: number | null; consecutiveFailures: number; lastErrorMessage: string | null;
}

interface TelegramBindingView { bound: boolean; telegramUserId: number | null; botUsername: string | null; }
interface TelegramBindingChallengeView { deepLink: string; expiresAt: number; botUsername: string; }
interface QuickAddSourceResponse { id: string; kind: string; name: string; url: string; }
interface CatalogFeed { name: string; label: string; section: string; }
interface CatalogResult { added: string[]; existing: string[]; failed: string[]; }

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
  const dialog = document.getElementById("source-dialog");
  const output = document.getElementById(dialog instanceof HTMLDialogElement && dialog.open ? "source-dialog-error" : "sources-error");
  if (!(output instanceof HTMLParagraphElement)) return;
  output.textContent = message;
  output.hidden = !message;
}

async function jsonMutation(path: string, body: unknown, message: string): Promise<Response | null> {
  const response = await api(path, {
    method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body),
  });
  if (!response.ok) { report(message); return null; }
  report("");
  return response;
}

function sourceHealth(source: SourceView): string {
  return source.lastErrorMessage ? `${source.consecutiveFailures} failures · ${source.lastErrorMessage}`
    : source.lastSuccessAt ? `${source.kind === "push" ? "Last received" : "Last success"} ${new Date(source.lastSuccessAt * 1000).toLocaleString()}` : source.kind === "push" ? "No items received yet" : "Never fetched";
}

function sourceDetail(source: SourceView, reload: () => Promise<void>): HTMLElement {
  const detail = node("article"); detail.className = "settings-preview source-detail";
  const heading = node("div"); heading.className = "settings-preview-heading";
  heading.append(node("strong", source.name), node("span", source.kind));
  if (!source.editable) detail.append(heading);
  detail.append(node("p", `${sourceHealth(source)} · ${source.visibility} · ${source.enabled ? "Enabled" : "Disabled"}`));
  if (source.kind === "push" && source.editable) {
    const label = node("label", "POST URL"); label.className = "source-post-url";
    const url = node("input"); url.readOnly = true; url.value = new URL(`/api/v1/sources/push/${source.id}`, window.location.origin).href;
    label.append(url); detail.append(label);
  }
  const poll = node("button", "Fetch now"); poll.type = "button";
  poll.className = "secondary-action";
  poll.addEventListener("click", async () => {
    if (await jsonMutation(`/api/v1/sources/${source.id}/poll`, {}, "Source could not be queued.")) await reload();
  });
  const toggle = node("button", source.enabled ? "Disable" : "Enable"); toggle.type = "button";
  toggle.className = "secondary-action";
  toggle.addEventListener("click", async () => {
    if (await jsonMutation(`/api/v1/sources/${source.id}/enabled`, { enabled: !source.enabled }, "Source state could not be changed.")) await reload();
  });
  const remove = node("button", "Remove"); remove.type = "button";
  remove.className = "secondary-action source-remove-action";
  remove.addEventListener("click", async () => {
    if (source.editable && !window.confirm(`Remove ${source.name}? Articles found only through this source may also be deleted.`)) return;
    const response = await api(`/api/v1/sources/${source.id}`, { method: "DELETE" });
    if (response.ok) await reload(); else report("Source could not be removed.");
  });
  for (const [button, label, path] of [
    [poll, "Fetch now", "M20 7v5h-5 M4 17v-5h5 M5 9a7 7 0 0 1 12-2l3 5 M4 12l3 5a7 7 0 0 0 12-2"],
    [toggle, source.enabled ? "Disable" : "Enable", "M12 2v10 M6.3 5.3a8 8 0 1 0 11.4 0"],
    [remove, "Remove", "M4 7h16 M10 3h4 M6 7l1 13h10l1-13 M10 11v5 M14 11v5"],
  ] as const) {
    button.textContent = ""; button.setAttribute("aria-label", label); button.title = label; button.classList.add("source-icon-action");
    const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg"); icon.setAttribute("viewBox", "0 0 24 24"); icon.setAttribute("aria-hidden", "true"); icon.setAttribute("fill", "none"); icon.setAttribute("stroke", "currentColor"); icon.setAttribute("stroke-width", "1.8"); icon.setAttribute("stroke-linecap", "round"); icon.setAttribute("stroke-linejoin", "round");
    const shape = document.createElementNS("http://www.w3.org/2000/svg", "path"); shape.setAttribute("d", path); icon.append(shape); button.append(icon);
  }
  const actions = node("div"); actions.className = "settings-detail-actions";
  if (source.editable || source.audience === "subscribers") {
    if (source.kind !== "push") actions.append(poll);
    actions.append(toggle);
  }
  actions.append(remove); detail.append(actions);
  if (source.editable) {
    const nameForm = node("form"); nameForm.className = "admin-form";
    const nameLabel = node("label", "Name"); const name = node("input"); name.value = source.name; name.required = true; name.maxLength = 200; nameLabel.append(name);
    const saveName = node("button", "Save name"); saveName.type = "submit"; nameForm.append(nameLabel, saveName);
    nameForm.addEventListener("submit", async (event) => { event.preventDefault(); saveName.disabled = true; try { if (await jsonMutation(`/api/v1/sources/${source.id}/name`, { name: name.value }, "Source name could not be saved.")) await reload(); } finally { saveName.disabled = false; } });
    detail.insertBefore(nameForm, detail.firstChild);
    const settings = node("details"); settings.className = "source-settings";
    settings.append(node("summary", "Source settings"));
    const summaryForm = node("form");
    const summaryLabel = node("label"); summaryLabel.className = "checkbox-label";
    const summaryEnabled = node("input"); summaryEnabled.type = "checkbox";
    summaryEnabled.name = "summaryEnabled"; summaryEnabled.checked = source.summaryEnabled;
    summaryLabel.append(summaryEnabled, document.createTextNode(" Generate AI summaries"));
    const summarySave = node("button", "Save summary setting"); summarySave.type = "submit";
    const summaryStatus = node("span"); summaryStatus.role = "status";
    summaryForm.append(summaryLabel, summarySave, summaryStatus);
    summaryForm.addEventListener("submit", async (event) => {
      event.preventDefault(); summarySave.disabled = true;
      const response = await jsonMutation(`/api/v1/sources/${source.id}/summary-enabled`,
        { enabled: summaryEnabled.checked }, "Summary setting could not be saved.");
      summarySave.disabled = false;
      summaryStatus.textContent = response ? "Saved." : "";
    });
    const field = node("div"); field.className = "source-processing-field";
    const label = node("label", "Processing instructions");
    label.htmlFor = `source-processing-${source.id}`;
    const prompt = node("textarea");
    prompt.id = label.htmlFor;
    prompt.value = source.processingPrompt;
    prompt.maxLength = 4000;
    prompt.rows = 3;
    prompt.placeholder = "Example: focus on technical details; remove product launches.";
    field.append(label, prompt, node("small", "Applied to filtering, summaries, and tags during AI processing."));
    const save = node("button", "Save instructions"); save.type = "button";
    const status = node("span"); status.className = "source-processing-status"; status.role = "status";
    save.addEventListener("click", async () => {
      save.disabled = true;
      const response = await jsonMutation(
        `/api/v1/sources/${source.id}/processing-prompt`,
        { prompt: prompt.value },
        "Source instructions could not be saved.",
      );
      save.disabled = false;
      status.textContent = response ? "Saved. Existing items queued for reprocessing." : "";
    });
    settings.append(summaryForm, field, save, status);
    detail.insertBefore(settings, actions);
  }
  return detail;
}

async function renderTelegramBinding(container: HTMLDivElement): Promise<void> {
  const response = await api("/api/v1/telegram/binding");
  if (!response.ok) {
    container.replaceChildren(node("p", "Telegram bot binding is unavailable."));
    return;
  }
  const binding = await response.json() as TelegramBindingView;
  if (binding.bound) {
    const status = node("p", `Connected to Telegram${binding.telegramUserId ? ` as ${binding.telegramUserId}` : ""}.`);
    const disconnect = node("button", "Disconnect Telegram");
    disconnect.type = "button";
    disconnect.className = "danger-action";
    disconnect.addEventListener("click", async () => {
      const result = await api("/api/v1/telegram/binding", { method: "DELETE" });
      if (result.ok) await renderTelegramBinding(container); else report("Telegram could not be disconnected.");
    });
    container.replaceChildren(status, disconnect);
    return;
  }
  if (!binding.botUsername) {
    const message = node("p", "A Telegram bot must be configured by an administrator before binding.");
    container.replaceChildren(message);
    return;
  }
  const connect = node("button", `Connect with @${binding.botUsername}`);
  connect.type = "button";
  connect.className = "secondary-action";
  connect.addEventListener("click", async () => {
    const challengeResponse = await api("/api/v1/telegram/binding", { method: "POST" });
    if (!challengeResponse.ok) { report("Telegram binding link could not be created."); return; }
    const challenge = await challengeResponse.json() as TelegramBindingChallengeView;
    const link = node("a", `Open @${challenge.botUsername} in Telegram`);
    link.href = challenge.deepLink;
    link.target = "_blank";
    link.rel = "noopener noreferrer";
    link.className = "primary-action";
    const expiry = node("p", `This link expires at ${new Date(challenge.expiresAt * 1000).toLocaleTimeString()}.`);
    container.replaceChildren(link, expiry);
  });
  container.replaceChildren(connect);
}

export function activateSources(): void {
  const methodPicker = document.getElementById("source-method-picker");
  const methodSelect = document.getElementById("source-method-select");
  if (methodPicker && methodSelect instanceof HTMLSelectElement) {
    const methods = document.querySelectorAll<HTMLDetailsElement>("[data-source-method]");
    const showMethod = () => methods.forEach((method) => { const selected = method.dataset.sourceMethod === methodSelect.value; method.hidden = !selected; method.open = selected; });
    methodPicker.hidden = false;
    methodSelect.addEventListener("change", showMethod);
    showMethod();
  }
  const quickAddForm = document.getElementById("source-quick-add");
  const dialog = document.getElementById("source-dialog");
  const wizard = document.getElementById("source-wizard");
  const quickAddResult = document.getElementById("quick-add-result");
  const sourceList = document.getElementById("source-manager-list");
  const sourceDetailHost = document.getElementById("source-manager-detail");
  const rssForm = document.getElementById("rss-create");
  const opmlForm = document.getElementById("opml-import");
  const emailForm = document.getElementById("email-create");
  const pushForm = document.getElementById("push-create");
  const pushResult = document.getElementById("push-result");
  const telegramSourceForm = document.getElementById("telegram-source-create");
  const telegramBinding = document.getElementById("telegram-binding");
  const catalogForm = document.getElementById("feed-catalog");
  const catalogList = document.getElementById("feed-catalog-list");
  const catalogStatus = document.getElementById("feed-catalog-status");
  if (!(quickAddForm instanceof HTMLFormElement) || !(quickAddResult instanceof HTMLParagraphElement)
    || !(dialog instanceof HTMLDialogElement) || !(wizard instanceof HTMLElement) || !(methodSelect instanceof HTMLSelectElement)
    || !(sourceList instanceof HTMLDivElement) || !(sourceDetailHost instanceof HTMLDivElement) || !(rssForm instanceof HTMLFormElement)
    || !(opmlForm instanceof HTMLFormElement)) return;

  document.getElementById("source-dialog-close")?.addEventListener("click", () => dialog.close());
  const openSource = (source: SourceView) => { const heading = document.getElementById("source-dialog-heading"); if (heading) heading.textContent = "Edit source"; wizard.hidden = true; sourceDetailHost.hidden = false; sourceDetailHost.replaceChildren(sourceDetail(source, reload)); if (!dialog.open) dialog.showModal(); };

  let selectedSource = "";

  const reload = async () => {
    const restoreFocus = sourceList.contains(document.activeElement) || sourceDetailHost.contains(document.activeElement);
    const sourcesResponse = await api("/api/v1/sources");
    if (!sourcesResponse.ok) { report("Sources could not be loaded."); return; }
    const sources = await sourcesResponse.json() as SourceView[];
    const rows = sources.map((source) => {
      const row = node("button"); row.type = "button"; row.className = "settings-list-row source-row";
      row.setAttribute("aria-pressed", "false");
      row.append(node("strong", source.name), node("span", `${source.kind} · ${sourceHealth(source)}`));
      row.addEventListener("click", () => {
        selectedSource = source.id;
        rows.forEach((item) => item.setAttribute("aria-pressed", String(item === row)));
        openSource(source);
      });
      return row;
    });
    sourceList.replaceChildren(...(rows.length ? rows : [node("p", "No sources configured.")]));
    const selectedIndex = Math.max(0, sources.findIndex((source) => source.id === selectedSource));
    if (sources[selectedIndex] && rows[selectedIndex]) {
      rows[selectedIndex].setAttribute("aria-pressed", "true");
      if (dialog.open && !sourceDetailHost.hidden) sourceDetailHost.replaceChildren(sourceDetail(sources[selectedIndex], reload));
      if (restoreFocus && !dialog.open) rows[selectedIndex].focus();
    } else {
      if (dialog.open && !sourceDetailHost.hidden) dialog.close();
      selectedSource = ""; sourceDetailHost.replaceChildren(node("p", "Choose a source to inspect."));
      if (restoreFocus) document.getElementById("quick-source-input")?.focus();
    }
    if (telegramBinding instanceof HTMLDivElement) await renderTelegramBinding(telegramBinding);
  };

  if (catalogForm instanceof HTMLFormElement && catalogList && catalogStatus) {
    void (async () => {
      const response = await api("/api/v1/sources/catalog");
      if (!response.ok) { catalogList.textContent = "Feed catalog is unavailable."; return; }
      const feeds = await response.json() as CatalogFeed[];
      const groups = new Map<string, HTMLFieldSetElement>();
      for (const feed of feeds) {
        let group = groups.get(feed.section);
        if (!group) {
          group = node("fieldset");
          group.append(node("legend", feed.section));
          groups.set(feed.section, group);
        }
        const label = node("label"); label.className = "checkbox-label";
        const input = node("input"); input.type = "checkbox"; input.name = "feed"; input.value = feed.name;
        label.append(input, document.createTextNode(` ${feed.label}`));
        group.append(label);
      }
      catalogList.replaceChildren(...groups.values());
    })().catch(() => { catalogList.textContent = "Feed catalog is unavailable."; });
    catalogForm.addEventListener("submit", async (event) => {
      event.preventDefault();
      const names = new FormData(catalogForm).getAll("feed").map(String);
      if (!names.length) { catalogStatus.textContent = "Choose at least one feed."; return; }
      const button = catalogForm.querySelector<HTMLButtonElement>("button[type=submit]");
      if (button) button.disabled = true;
      try {
        const response = await api("/api/v1/sources/catalog", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ names }) });
        if (!response.ok) { catalogStatus.textContent = "Feeds could not be added."; return; }
        const result = await response.json() as CatalogResult;
        catalogStatus.textContent = `Added ${result.added.length}; already followed ${result.existing.length}.${result.failed.length ? ` Failed: ${result.failed.join(", ")}.` : ""}`;
        if (!result.failed.length) catalogForm.reset();
        await reload();
      } catch { catalogStatus.textContent = "Feeds could not be added."; }
      finally { if (button) button.disabled = false; }
    });
  }

  if (pushForm instanceof HTMLFormElement && pushResult) pushForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(pushForm);
    const submit = pushForm.querySelector<HTMLButtonElement>("button[type=submit]");
    if (submit) submit.disabled = true;
    try {
      const response = await jsonMutation("/api/v1/sources/push", { name: data.get("name"), processingPrompt: data.get("processingPrompt") }, "Push source could not be created.");
      if (!response) { if (submit) submit.disabled = false; return; }
      const source = await response.json() as { url: string; token: string };
      const message = node("p", "Save this token now. It will not be shown again.");
      const urlLabel = node("label", "POST URL");
      const url = node("input"); url.value = new URL(source.url, window.location.origin).href; url.readOnly = true;
      urlLabel.append(url);
      const tokenLabel = node("label", "Token");
      const token = node("input"); token.value = source.token; token.readOnly = true;
      tokenLabel.append(token);
      pushResult.replaceChildren(message, urlLabel, tokenLabel);
      void reload().catch(() => report("Source list could not be refreshed."));
    } catch { report("Push source could not be created."); if (submit) submit.disabled = false; }
  });

  rssForm.addEventListener("submit", async (event) => {
    event.preventDefault(); const data = new FormData(rssForm);
    if (await jsonMutation("/api/v1/sources/rss", { name: data.get("name"), url: data.get("url"), shared: data.get("shared") === "on", pollIntervalSeconds: 900 }, "Feed could not be added.")) { rssForm.reset(); dialog.close(); await reload(); }
  });

  for (const example of document.querySelectorAll<HTMLButtonElement>("[data-quick-source]")) {
    example.addEventListener("click", () => {
      const input = quickAddForm.elements.namedItem("input");
      if (input instanceof HTMLInputElement) {
        input.value = example.dataset.quickSource ?? "";
        input.focus();
      }
    });
  }

  quickAddForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(quickAddForm);
    wizard.hidden = false; sourceDetailHost.hidden = true; quickAddResult.textContent = ""; const dialogError = document.getElementById("source-dialog-error"); if (dialogError) dialogError.hidden = true;
    const heading = document.getElementById("source-dialog-heading"); if (heading) heading.textContent = "Add source";
    methodSelect.value = ""; methodSelect.dispatchEvent(new Event("change"));
    if (!dialog.open) dialog.showModal();
    const input = String(data.get("input") ?? "").trim();
    if (!input) return;
    const submit = quickAddForm.querySelector<HTMLButtonElement>("button[type='submit']");
    if (submit) { submit.disabled = true; submit.textContent = "Finding source…"; }
    let response: Response;
    try { response = await api("/api/v1/sources/quick-add", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ input, preview: true }) }); }
    catch { quickAddResult.textContent = "Source could not be found. Try again."; return; }
    finally { if (submit) { submit.disabled = false; submit.textContent = "Add source"; } }
    if (!response.ok) {
      const body = await response.json().catch(() => null) as { error?: string } | null;
      quickAddResult.textContent = body?.error ?? "Rill could not recognize that source.";
      quickAddResult.dataset.state = "error";
      return;
    }
    const source = await response.json() as QuickAddSourceResponse;
    methodSelect.value = source.kind; methodSelect.dispatchEvent(new Event("change"));
    if (source.kind === "rss") { const name = rssForm.elements.namedItem("name"), url = rssForm.elements.namedItem("url"); if (name instanceof HTMLInputElement) name.value = source.name; if (url instanceof HTMLInputElement) url.value = source.url; }
    if (source.kind === "telegram" && telegramSourceForm instanceof HTMLFormElement) { const username = telegramSourceForm.elements.namedItem("username"); if (username instanceof HTMLInputElement) username.value = source.name; }
    quickAddResult.textContent = "Review the source details before adding.";
  });

  opmlForm.addEventListener("submit", async (event) => {
    event.preventDefault(); const input = opmlForm.elements.namedItem("opml");
    if (!(input instanceof HTMLInputElement) || !input.files?.[0]) return;
    const response = await api("/api/v1/sources/rss/opml", { method: "POST", headers: { "content-type": "text/xml" }, body: await input.files[0].text() });
    if (response.ok) { opmlForm.reset(); await reload(); } else report("OPML import failed.");
  });

  if (emailForm instanceof HTMLFormElement) emailForm.addEventListener("submit", async (event) => {
    event.preventDefault(); const data = new FormData(emailForm);
    const folders = String(data.get("folders") ?? "INBOX").split(",").map((value) => value.trim()).filter(Boolean);
    if (await jsonMutation("/api/v1/sources/email", { name: data.get("name"), host: data.get("host"), port: Number(data.get("port")), username: data.get("username"), password: data.get("password"), folders, mailbox: folders[0] ?? "INBOX", markAsRead: data.get("markAsRead") === "on", pollIntervalSeconds: 900 }, "Mailbox could not be added.")) { emailForm.reset(); await reload(); }
  });

  if (telegramSourceForm instanceof HTMLFormElement) telegramSourceForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    const data = new FormData(telegramSourceForm);
    const rawUsername = String(data.get("username") ?? "").trim();
    const username = rawUsername.startsWith("@") ? rawUsername.slice(1) : rawUsername;
    if (await jsonMutation("/api/v1/sources/telegram", { username }, "Telegram source could not be added.")) {
      telegramSourceForm.reset();
      dialog.close();
      await reload();
    }
  });
  void reload();
}
