import { activateSettingsTabs } from "./shared/tabs";
import { promptPreview } from "./shared/prompt-preview";
import { api, node } from "./shared/forms";
import { digestSettings } from "./shared/digest-settings";
interface SourceView {
  id: string; kind: string; name: string; visibility: string; audience: string; enabled: boolean;
  cardTypes: string[];
  emailFilters?: { folders: string[]; sender?: string; tag?: string };
  showImages: boolean; editable: boolean; deliveryMode: string; processingPrompt: string; summaryEnabled: boolean;
  lastSuccessAt: number | null; consecutiveFailures: number; lastErrorMessage: string | null;
}

interface TelegramBindingView { bound: boolean; telegramUserId: number | null; botUsername: string | null; }
interface TelegramBindingChallengeView { deepLink: string; expiresAt: number; botUsername: string; }
interface QuickAddSourceResponse { id: string; kind: string; name: string; url: string; }
interface CatalogFeed { name: string; label: string; section: string; }
interface CatalogResult { added: string[]; existing: string[]; failed: string[]; }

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
  }).catch(() => null);
  if (!response?.ok) { report(message); return null; }
  report("");
  return response;
}

function sourceHealth(source: SourceView): string {
  return source.lastErrorMessage ? `${source.consecutiveFailures} failures · ${source.lastErrorMessage}`
    : source.lastSuccessAt ? `${source.kind === "push" ? "Last received" : "Last success"} ${new Date(source.lastSuccessAt * 1000).toLocaleString()}` : source.kind === "push" ? "No items received yet" : "Never fetched";
}

function deliveryPicker(mode: string) {
  const label = node("label", "Delivery");
  const select = node("select");
  select.name = "deliveryMode";
  for (const [value, text] of [["auto", "Automatic"], ["feed", "Feed only"], ["digest", "Digest and feed"]]) {
    const option = node("option", text);
    option.value = value;
    option.defaultSelected = value === mode;
    select.append(option);
  }
  const help = node("small");
  const explain = () => {
    help.textContent = select.value === "auto"
      ? "Batch pushes and email roundups appear in Digests. Single pushes and ordinary emails go to Feed."
      : select.value === "feed" ? "Stories appear only in Feed unless you schedule a digest."
      : "Each delivery creates an edition in Digests. Its stories also appear in Feed.";
  };
  select.setAttribute("aria-label", "Delivery");
  select.addEventListener("change", explain);
  explain();
  label.append(select, help);
  return { label, select, explain };
}

function sourceDetail(source: SourceView, reload: () => Promise<void>): HTMLElement {
  const editor = node("article");
  editor.className = "source-editor";
  const tabs = node("div");
  tabs.className = "settings-tabs";
  tabs.role = "tablist";
  tabs.setAttribute("aria-label", "Source options");
  editor.append(tabs);
  const addTab = (title: string, panel: HTMLElement) => {
    const tab = node("button", title);
    tab.type = "button";
    tab.id = "source-tab-" + title;
    tab.role = "tab";
    tab.dataset.settingsTab = title;
    panel.id = "source-panel-" + title;
    panel.dataset.settingsPanel = title;
    panel.role = "tabpanel";
    panel.setAttribute("aria-labelledby", tab.id);
    tab.setAttribute("aria-controls", panel.id);
    panel.hidden = title !== "General";
    tab.setAttribute("aria-selected", String(!panel.hidden));
    tab.tabIndex = panel.hidden ? -1 : 0;
    tabs.append(tab);
    editor.append(panel);
    return tab;
  };
  const detail = node("section"); detail.className = "source-detail";
  addTab("General", detail);
  const heading = node("div"); heading.className = "settings-preview-heading";
  heading.append(node("strong", source.name), node("span", source.kind));
  if (!source.editable) detail.append(heading);
  detail.append(node("p", `${sourceHealth(source)} · ${source.visibility} · ${source.enabled ? "Enabled" : "Disabled"}`));
  if (source.emailFilters) {
    const { folders, sender, tag } = source.emailFilters;
    detail.append(node("p", [folders.join(", "), sender && "From " + sender, tag && "Keyword “" + tag + "”"].filter(Boolean).join(" · ")));
  }
  if (source.kind === "push" && source.editable) {
    const label = node("label", "POST URL"); label.className = "source-post-url";
    const url = node("input"); url.readOnly = true; url.value = new URL(`/api/v1/sources/push/${source.id}`, window.location.origin).href;
    label.append(url); detail.append(label);
  }
  if (source.editable && (source.kind === "email" || source.kind === "push")) {
    const { label, select, explain } = deliveryPicker(source.deliveryMode);
    const status = node("span");
    status.role = "status";
    select.addEventListener("change", async () => {
      select.disabled = true;
      status.textContent = "";
      try {
        const response = await api(`/api/v1/sources/${source.id}/delivery`, {
          method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify({ deliveryMode: select.value }),
        });
        if (!response.ok) throw new Error();
        source.deliveryMode = select.value;
        status.textContent = "Saved.";
      } catch {
        select.value = source.deliveryMode;
        explain();
        status.textContent = "Could not save delivery. Try again.";
      } finally { select.disabled = false; }
    });
    detail.append(label, status);
  }
  const images = node("input");
  images.type = "checkbox";
  images.checked = source.showImages;
  const imageLabel = node("label");
  imageLabel.className = "checkbox-label";
  imageLabel.append(images, " Show images in articles");
  const imageStatus = node("small");
  imageStatus.role = "status";
  images.addEventListener("change", async () => {
    images.disabled = true;
    const saved = await jsonMutation(`/api/v1/sources/${source.id}/images`, { enabled: images.checked }, "Could not save your image preference.");
    if (saved) source.showImages = images.checked;
    else images.checked = source.showImages;
    imageStatus.textContent = saved ? "Saved." : "";
    images.disabled = false;
  });
  detail.append(imageLabel, node("small", "Image hosts can see your IP address when you read an article."), imageStatus);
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
    const nameForm = node("form"); nameForm.className = "source-name-form";
    const nameLabel = node("label"); const name = node("input"); name.setAttribute("aria-label", "Source name"); name.value = source.name; name.required = true; name.maxLength = 200; nameLabel.append(name);
    const saveName = node("button", "Save name");
    saveName.type = "submit";
    saveName.hidden = true;
    name.addEventListener("input", () => { saveName.hidden = name.value.trim() === source.name; });
    nameForm.append(nameLabel, saveName);
    nameForm.addEventListener("submit", async event => {
      event.preventDefault();
      if (saveName.disabled || saveName.hidden) return;
      const value = name.value.trim();
      saveName.disabled = true;
      if (await jsonMutation(`/api/v1/sources/${source.id}/name`, { name: value }, "Source name could not be saved.")) {
        source.name = value;
        const row = document.querySelector(`.source-row[data-source="${CSS.escape(source.id)}"] strong`);
        if (row) row.textContent = value;
        saveName.hidden = value === name.value.trim();
        if (nameForm.contains(document.activeElement)) name.focus();
      }
      saveName.disabled = false;
    });
    editor.prepend(nameForm);
    const settings = node("section"); settings.className = "source-settings";
    const ai = addTab("AI", settings);
    const summaryForm = node("form");
    const summaryLabel = node("label"); summaryLabel.className = "checkbox-label";
    const summaryEnabled = node("input"); summaryEnabled.type = "checkbox";
    summaryEnabled.name = "summaryEnabled"; summaryEnabled.checked = source.summaryEnabled;
    summaryLabel.append(summaryEnabled, document.createTextNode(" Generate AI summaries"));
    const types = node("fieldset");
    types.className = "source-card-types";
    types.append(node("legend", "Card types"));
    for (const [kind, title] of Object.entries({
      entity: "Entity", text: "Plain text", markdown: "Markdown", bilingual: "Bilingual", image: "Image and text",
    })) {
      const label = node("label", title);
      label.className = "checkbox-label";
      const choice = node("input");
      choice.type = "checkbox";
      choice.value = kind;
      choice.checked = source.cardTypes.includes(kind);
      label.prepend(choice);
      types.append(label);
    }
    const cardTypes = () => Array.from(types.querySelectorAll<HTMLInputElement>("input:checked"), input => input.value);
    const hint = node("small", "AI chooses one of these layouts for each story. For bilingual cards, specify a translation language below. Images still require permission in General.");
    const summarySave = node("button", "Save summary settings"); summarySave.type = "submit"; summarySave.hidden = true;
    summaryForm.addEventListener("change", () => {
      const selected = cardTypes();
      summarySave.hidden = summaryEnabled.checked === source.summaryEnabled &&
        selected.length === source.cardTypes.length && selected.every(kind => source.cardTypes.includes(kind));
      summarySave.disabled = !selected.length;
      summaryStatus.textContent = selected.length ? "" : "Choose at least one card type.";
    });
    const summaryStatus = node("span"); summaryStatus.role = "status";
    summaryForm.append(summaryLabel, types, hint, summarySave, summaryStatus);
    summaryForm.addEventListener("submit", async (event) => {
      event.preventDefault();
      const selected = cardTypes();
      if (!selected.length) return;
      summarySave.disabled = summaryEnabled.disabled = types.disabled = true;
      const response = await jsonMutation(`/api/v1/sources/${source.id}/summary-enabled`,
        { enabled: summaryEnabled.checked, cardTypes: selected }, "Summary setting could not be saved.");
      if (response) { source.cardTypes = selected; source.summaryEnabled = summaryEnabled.checked; summarySave.hidden = true; summaryEnabled.focus(); }
      summarySave.disabled = summaryEnabled.disabled = types.disabled = false;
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
    prompt.placeholder = "Focus on technical details and skip product announcements.";
    field.append(label, prompt, node("small", "Applied to filtering, summaries, and tags during AI processing."));
    const save = node("button", "Save instructions"); save.type = "button"; save.className = "secondary-action";
    const status = node("span"); status.className = "source-processing-status"; status.role = "status";
    save.addEventListener("click", async () => {
      save.disabled = true;
      const draft = prompt.value;
      const response = await jsonMutation(
        `/api/v1/sources/${source.id}/processing-prompt`,
        { prompt: draft },
        "Source instructions could not be saved.",
      );
      save.disabled = false;
      if (response) source.processingPrompt = draft.trim();
      status.textContent = response ? "Saved. Existing items queued for reprocessing." : "";
    });
    const preview = promptPreview(source.id, prompt, types, cardTypes);
    ai.addEventListener("click", preview.load);
    ai.addEventListener("focus", () => { if (!settings.hidden) preview.load(); });
    settings.append(summaryForm, field, save, status, preview.panel);
  }
  if (source.enabled) addTab("Digest", digestSettings({ sourceId: source.id }));
  if (tabs.children.length < 2) tabs.hidden = true;
  activateSettingsTabs(editor);
  return editor;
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
  for (const form of [emailForm, pushForm]) {
    const submit = form?.querySelector("button[type=submit]");
    if (submit && !form?.querySelector("[name=deliveryMode]")) submit.before(deliveryPicker("auto").label);
  }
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
  const openSource = (source: SourceView) => { const heading = document.getElementById("source-dialog-heading"); if (heading) heading.textContent = "Edit source"; report(""); dialog.classList.toggle("editing-source", source.editable); wizard.hidden = true; sourceDetailHost.hidden = false; sourceDetailHost.replaceChildren(sourceDetail(source, reload)); if (!dialog.open) dialog.showModal(); };

  let selectedSource = "";

  const reload = async () => {
    const restoreFocus = sourceList.contains(document.activeElement) || sourceDetailHost.contains(document.activeElement);
    const sourcesResponse = await api("/api/v1/sources");
    if (!sourcesResponse.ok) { report("Sources could not be loaded."); return; }
    const sources = await sourcesResponse.json() as SourceView[];
    const rows = sources.map((source) => {
      const row = node("button"); row.type = "button"; row.className = "settings-list-row source-row";
      row.dataset.source = source.id;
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
      const response = await jsonMutation("/api/v1/sources/push", { name: data.get("name"), deliveryMode: data.get("deliveryMode"), processingPrompt: data.get("processingPrompt") }, "Push source could not be created.");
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
    dialog.classList.remove("editing-source");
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

  const connect = document.querySelector<HTMLFormElement>("#email-connect");
  if (emailForm instanceof HTMLFormElement && connect) {
    const mailbox = emailForm.querySelector("select")!;
    const cancel = connect.querySelector<HTMLButtonElement>("#email-cancel")!;
    const remove = emailForm.querySelector<HTMLButtonElement>("#email-remove")!;
    const showConnection = (adding: boolean) => {
      connect.hidden = !adding;
      emailForm.hidden = adding;
      cancel.hidden = !mailbox.options.length;
      if (!adding) connect.reset();
    };
    const updateRemove = () => { remove.hidden = mailbox.selectedOptions[0]?.dataset.used !== "false"; };
    const loadConnections = async (id = mailbox.value) => {
      const response = await api("/api/v1/email-connections").catch(() => null);
      if (!response?.ok) { report("Could not load email connections."); return; }
      const accounts: { id: string; username: string; host: string; port: number; sources: number }[] = await response.json();
      mailbox.replaceChildren(...accounts.map(account => {
        const option = new Option(account.username + " · " + account.host + ":" + account.port, account.id);
        option.dataset.used = String(account.sources > 0);
        return option;
      }));
      if (accounts.some(account => account.id === id)) mailbox.value = id;
      updateRemove();
      showConnection(!accounts.length);
    };
    methodSelect.addEventListener("change", () => { if (methodSelect.value === "email") void loadConnections(); });
    mailbox.addEventListener("change", updateRemove);
    dialog.addEventListener("close", () => connect.reset());
    emailForm.querySelector("#email-add")!.addEventListener("click", () => showConnection(true));
    cancel.addEventListener("click", () => showConnection(false));
    remove.addEventListener("click", async () => {
      if (!mailbox.value || !confirm("Remove this unused connection and its saved password?")) return;
      const response = await api("/api/v1/email-connections/" + mailbox.value, {method: "DELETE"});
      if (!response.ok) report("Cannot remove a connection used by a source.");
      await loadConnections();
    });
    connect.addEventListener("submit", async event => {
      event.preventDefault();
      const data = new FormData(connect);
      const submit = connect.querySelector<HTMLButtonElement>("button[type=submit]")!;
      submit.disabled = true;
      const response = await jsonMutation("/api/v1/email-connections", {
        host: data.get("host"), port: Number(data.get("port")), username: data.get("username"), password: data.get("password"),
      }, "Could not save this IMAP connection.");
      submit.disabled = false;
      if (response) {
        connect.reset();
        await loadConnections((await response.json()).id);
        emailForm.querySelector<HTMLInputElement>("input[name=name]")?.focus();
      }
    });
    emailForm.addEventListener("submit", async event => {
      event.preventDefault();
      const data = new FormData(emailForm);
      const folders = String(data.get("folders")).split(",").map(value => value.trim());
      const submit = emailForm.querySelector<HTMLButtonElement>("button[type=submit]")!;
      submit.disabled = true;
      const response = await jsonMutation("/api/v1/sources/email", {
        connectionId: mailbox.value, name: data.get("name"), deliveryMode: data.get("deliveryMode"),
        sender: data.get("sender"), tag: data.get("tag"), folders, markAsRead: data.has("markAsRead"),
      }, "Check the selected mailbox, folders, sender and IMAP keyword.");
      submit.disabled = false;
      if (response) { emailForm.reset(); dialog.close(); await reload(); }
    });
  }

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
