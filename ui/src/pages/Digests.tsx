import type { DigestsPageModel } from "../../generated/render-contract";
import { ModernShell } from "../components/ModernShell";
import { SearchIcon, SlidersHorizontalIcon } from "../components/icons";

export function Digests(props: { page: DigestsPageModel }) {
  const settings = props.page.title === "Digest settings";
  return ModernShell({ username: props.page.username, fontFamily: props.page.fontFamily, activeHref: settings ? "/settings/readers" : "/digests", streams: props.page.streams, activeStream: props.page.activeStream, digestStreams: !settings, children: <>
    {settings ? <header class="page-header digest-header">
      <div>{settings ? <a class="digest-back" href="/settings/readers">← Settings</a> : null}<h1>{props.page.title}</h1></div>
      {settings ? <a class="secondary-action" href="/digests">View digests</a> : null}
    </header> : <header class="page-header feed-page-header"><h1 class="sr-only">Digests</h1><div class="feed-controls digest-controls">
      <details name="digest-panel" class="feed-search-toggle"><summary aria-label="Search" title="Search"><SearchIcon /></summary><div class="feed-filter-panel"><label><span class="sr-only">Search digests</span><input id="digest-query" type="search" placeholder="Search digests" /></label></div></details>
      <details name="digest-panel" class="feed-filters"><summary aria-label="Filters" title="Filters"><SlidersHorizontalIcon /></summary><div class="feed-filter-panel"><label>View <select id="digest-view"><option value="all">All</option><option value="unread">Unread</option></select></label></div></details>
    </div></header>}
    <p id="digest-error" role="alert" class="error" hidden></p>
    {settings ? <div class="digest-settings">
      <section aria-labelledby="digest-schedule-heading">
        <h2 id="digest-schedule-heading">Topic schedules</h2>
        <div id="digest-schedules" aria-live="polite"><p>Loading schedules…</p></div>
      </section>
      <section aria-labelledby="digest-form-heading">
        <h2 id="digest-form-heading">Add or update a schedule</h2>
        <form id="digest-schedule-form" class="admin-form" aria-labelledby="digest-form-heading">
          <label for="digest-stream">Topic</label><select id="digest-stream" name="streamSlug" required></select>
          <label for="digest-cron">Schedule (minute hour day month weekday)</label><input id="digest-cron" name="cron" value="0 8,18 * * *" required />
          <label for="digest-timezone">Time zone</label><input id="digest-timezone" name="timezone" value="UTC" required />
          <label for="digest-limit">Articles per edition</label><input id="digest-limit" name="topN" type="number" min="1" max="50" value="5" required />
          <button type="submit" class="primary-action">Save schedule</button><p id="digest-status" role="status"></p>
        </form>
      </section>
    </div> : <div class="digest-reading">
      <section aria-label="Digests"><div id="digest-editions" aria-live="polite"><p>Loading digests…</p></div></section>
    </div>}
  </> });
}
