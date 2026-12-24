import { api, node } from "./forms";
interface DigestSchedule { id: string; streamSlug: string; sourceId?: string; cron: string; timezone: string; topN: number; enabled: boolean; nextRunAt: number; }

const times = [["0 8 * * *", "Daily at 08:00"], ["0 8,18 * * *", "Daily at 08:00 and 18:00"], ["0 8,12,16,20 * * *", "Every four hours from 08:00 to 20:00"], ["0 8 * * 1-5", "Weekdays at 08:00"], ["0 8 * * 1", "Mondays at 08:00"], ["", "Custom"]];

export function scheduleLabel(cron: string) {
  return times.find(([value]) => value === cron)?.[1] ?? cron;
}

export function digestSettings(target: { sourceId: string; streamSlug?: never } | { streamSlug: string; sourceId?: never }, onSave?: () => void) {
  const digest = node("section"); digest.className = "stream-digest-settings";
  const heading = node("h3", "Digest");
  const digestForm = node("form"); digestForm.className = "admin-form";
  digestForm.setAttribute("aria-label", target.sourceId ? "Source digest" : "Stream digest");
  const enabledLabel = node("label"); enabledLabel.className = "checkbox-label";
  const enabled = node("input"); enabled.type = "checkbox"; enabled.name = "enabled";
  enabled.disabled = true;
  enabledLabel.append(enabled, document.createTextNode(target.sourceId ? " Enable digest for this source" : " Enable digest for this stream"));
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
  const presets = node("select");
  const presetLabel = node("label", "Schedule");
  presetLabel.append(presets);
  for (const [value, text] of times) {
    const option = node("option", text); option.value = value; presets.append(option);
  }
  const reflectSchedule = () => {
    presets.value = cron.value;
    if (presets.selectedIndex < 0) presets.value = "";
  };
  reflectSchedule();
  presets.addEventListener("change", () => {
    if (presets.value) {
      cron.value = presets.value;
      description.value = interpretation.textContent = "";
      advanced.open = false;
      showNextRun();
    } else { advanced.open = true; cron.focus(); }
  });
  fields.append(presetLabel, descriptionLabel, interpret, interpretation, advanced);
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
  cron.addEventListener("input", () => { manualScheduleEdited = true; reflectSchedule(); showNextRun(); }); timezone.addEventListener("input", showNextRun);
  description.addEventListener("input", () => { manualScheduleEdited = false; interpretation.textContent = ""; });
  interpret.addEventListener("click", async () => {
    interpret.disabled = true; interpretation.textContent = "";
    const requestedDescription = description.value.trim(); const requestedTimezone = timezone.value;
    try {
      const response = await api("/api/v1/digest-schedules/interpret", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ description: requestedDescription, timezone: requestedTimezone }) });
      if (!response.ok) throw new Error("request failed");
      if (description.value.trim() !== requestedDescription || timezone.value !== requestedTimezone) { interpretation.textContent = "Schedule changed. Interpret it again."; return; }
      const result = await response.json() as { cron: string; nextRunAt: number }; cron.value = result.cron; reflectSchedule(); showNextRun();
      interpretedDescription = requestedDescription; manualScheduleEdited = false;
      const next = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short", timeZone: timezone.value }).format(new Date(result.nextRunAt * 1000));
      interpretation.textContent = `Next scheduled: ${next} (${timezone.value})`; advanced.open = true;
    } catch { interpretation.textContent = "Could not interpret the schedule. Enter it manually."; advanced.open = true; cron.focus(); }
    finally { interpret.disabled = false; }
  });
  digestForm.append(enabledLabel, fields, nextRun, saveDigest, status); digest.append(heading, digestForm);
  saveDigest.disabled = true;
  void api("/api/v1/digest-schedules").then(async (response) => {
    if (!response.ok) throw new Error("request failed");
    schedule = ((await response.json()) as DigestSchedule[]).find((item) => target.sourceId ? item.sourceId === target.sourceId : item.streamSlug === target.streamSlug && !item.sourceId);
    if (schedule) { enabled.checked = schedule.enabled; cron.value = schedule.cron; reflectSchedule(); timezone.value = schedule.timezone; limitMode.value = schedule.topN === 0 ? "all" : "limited"; if (schedule.topN !== 0) limit.value = String(schedule.topN); }
    syncFields(); enabled.disabled = false; saveDigest.disabled = false;
  }).catch(() => { status.textContent = "Digest settings could not be loaded."; });
  digestForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (enabled.checked && description.value.trim() && description.value.trim() !== interpretedDescription && !manualScheduleEdited) { interpretation.textContent = "Interpret the schedule or enter it manually before saving."; description.focus(); return; }
    saveDigest.disabled = true;
    try {
      const response = enabled.checked
        ? await api("/api/v1/digest-schedules", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ ...target, cron: cron.value, timezone: timezone.value, topN: limitMode.value === "all" ? 0 : Number(limit.value) }) })
        : schedule?.enabled ? await api(`/api/v1/digest-schedules/${encodeURIComponent(schedule.id)}`, { method: "DELETE" }) : null;
      if (response && !response.ok) throw new Error("request failed");
      if (enabled.checked && response) schedule = await response.json() as DigestSchedule;
      else if (schedule) schedule.enabled = false;
      showNextRun();
      status.textContent = "Saved.";
      onSave?.();
    } catch { status.textContent = "Digest settings could not be saved. Check the schedule and time zone."; }
    finally { saveDigest.disabled = false; }
  });
  return digest;
}
