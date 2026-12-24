import type { DigestsPageModel } from "../../generated/render-contract";
import { ReadingControls } from "../components/ReadingControls";
import { ModernShell } from "../components/ModernShell";

export function Digests(props: { page: DigestsPageModel }) {
  const settings = props.page.title === "Digest settings";
  return ModernShell({ username: props.page.username, fontFamily: props.page.fontFamily, activeHref: settings ? "/settings/readers" : "/digests", streams: props.page.streams, activeStream: props.page.activeStream, digestStreams: !settings, children: <>
    {settings ? <header class="page-header digest-header">
      <div>{settings ? <a class="digest-back" href="/settings/readers">← Settings</a> : null}<h1>{props.page.title}</h1></div>
      {settings ? <a class="secondary-action" href="/digests">View digests</a> : null}
    </header> : <header class="page-header feed-page-header digest-toolbar">
      <h1 class="sr-only">Digests</h1>
      {ReadingControls({ digest: true, filtered: false,
        search: <input id="digest-query" aria-label="Search digests" type="search" placeholder="Search digests" />,
        filters: <>
          <select id="digest-topic" aria-label="Digest topic">
            {props.page.streams.map(stream => <option value={stream.slug}>{stream.slug === "all" ? "All topics" : stream.name}</option>)}
          </select>
          <label class="checkbox-label"><input id="digest-headlines" type="checkbox" /> Headlines only</label>
          <a href="/settings/digests">Schedules</a>
        </>,
      })}
    </header>}
    <p id="digest-error" role="alert" class="error" hidden></p>
    {settings ? <div class="digest-settings">
      <section aria-labelledby="digest-schedule-heading">
        <h2 id="digest-schedule-heading">Digest schedules</h2>
        <p>To schedule a digest for one source, choose it in <a href="/sources">Sources</a>.</p>
        <div id="digest-schedules" aria-live="polite"><p>Loading schedules…</p></div>
      </section>
      <section aria-labelledby="digest-form-heading">
        <h2 id="digest-form-heading">Schedule a topic digest</h2>
        <label for="digest-stream">Topic</label>
        <select id="digest-stream" name="streamSlug"></select>
        <div id="digest-schedule-form"></div>
      </section>
    </div> : <div class="digest-reading">
      <section aria-label="Digests"><div id="digest-editions" aria-live="polite"><p>Loading digests…</p></div></section>
    </div>}
  </> });
}
