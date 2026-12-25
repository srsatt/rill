import { api, node } from "./forms";

interface Sample { id: string; title: string; text: string; url: string | null }

export function promptPreview(sourceId: string, prompt: HTMLTextAreaElement, types: HTMLFieldSetElement, cardTypes: () => string[]) {
  const panel = node("section");
  panel.className = "prompt-preview";
  const label = node("label", "Raw item");
  const select = node("select");
  label.append(select);
  const raw = node("pre");
  const run = node("button", "Try prompt");
  run.type = "button";
  run.className = "primary-action";
  run.disabled = true;
  const result = node("div");
  result.role = "status";
  const hint = node("small", "Sends this item and your draft instructions and card choices to your summary model. Nothing is saved.");
  panel.append(node("h3", "Playground"), label, raw, hint, run, result);
  const request = (body: object) => api(`/api/v1/sources/${sourceId}/preview`, {
    method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body),
  });
  let samples: Sample[] = [];
  let version = 0;
  const invalidate = () => { version++; result.replaceChildren(); };
  const display = () => {
    invalidate();
    const item = samples[select.selectedIndex];
    raw.textContent = item?.text || item?.url || item?.title || "";
  };
  prompt.addEventListener("input", invalidate);
  types.addEventListener("change", invalidate);
  select.addEventListener("change", display);
  const load = async () => {
    if (select.disabled) return;
    select.disabled = true;
    run.disabled = true;
    result.textContent = "Loading recent items…";
    try {
      const response = await request({});
      if (!response.ok) throw new Error();
      samples = await response.json() as Sample[];
      if (!samples.length) {
        result.textContent = "This source hasn’t received any items yet.";
        return;
      }
      select.replaceChildren(...samples.map(item => new Option(item.title || item.url || "Untitled", item.id)));
      display();
      select.disabled = run.disabled = false;
    } catch { select.disabled = false; result.textContent = "Could not load items. Reopen the AI tab to retry."; }
  };
  run.addEventListener("click", async () => {
    const selected = cardTypes();
    if (!selected.length) { result.textContent = "Choose at least one card type."; return; }
    const current = version;
    run.disabled = true;
    result.textContent = "Trying instructions…";
    try {
      const response = await request({ itemId: select.value, prompt: prompt.value, cardTypes: selected });
      const data = await response.json();
      if (current !== version) return;
      if (!response.ok) {
        result.textContent = data.error || "Could not run the prompt. Try again.";
        return;
      }
      result.replaceChildren(node("strong", data.include ? "Included" : "Filtered out"),
        node("p", data.summary), node("small", data.tags.join(" · ")));
      if (data.presentation) result.append(node("pre", JSON.stringify(data.presentation, null, 2)));
    } catch {
      if (current === version) result.textContent = "Could not run the prompt. Try again.";
    } finally { run.disabled = false; }
  });
  return { panel, load: () => { if (!samples.length) void load(); } };
}
