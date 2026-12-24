import { ExternalLinkIcon } from "../components/icons";
import { StoryItem } from "../components/StoryItem";

type Item = { storyId: string | null; title: string | null; summary?: string; summaryHtml?: string; commentary?: string | null; url: string | null; read?: boolean; favorite?: boolean; feedback?: string | null };
export type ReaderDigestsModel = {
  title: string;
  fontFamily: string;
  entries: { id: string; finished: boolean; lastPart: boolean; title: string; stream: string | null; dateLabel: string; items: Item[]; total: number; continued: boolean }[];
  page: number;
  pages: number;
  unread: boolean;
  streams: { name: string; slug: string }[];
  activeStream: string;
  streamColors: Record<string, string>;
};

export function ReaderDigests(props: { page: ReaderDigestsModel; csrfToken: string }) {
  const page = props.page;
  const streamColors = page.streamColors ?? {};
  const streamQuery = page.activeStream === "all" ? "" : `?stream=${encodeURIComponent(page.activeStream)}`;
  const digestUrl = `/reader/digests${streamQuery}`;
  const unreadUrl = `${digestUrl}${streamQuery ? "&" : "?"}unread=true`;
  const current = page.unread ? unreadUrl : digestUrl;
  const pageHref = (number: number) => number === 1 ? current : `${current}${current.includes("?") ? "&" : "?"}page=${number}`;
  return <main class={`reader reader-digests reading-font-${page.fontFamily === "serif" ? "serif" : "sans"}`}>
    <header class="reader-header">
      <div class="reader-brand">
        <a class="reader-wordmark" href="/reader">Rill</a>
        <a class="reader-full" href={`/digests${streamQuery}`} aria-label="Open full Rill" title="Full Rill"><ExternalLinkIcon /></a>
      </div>
      <nav aria-label="Reader"><a href={`/reader/stream/${page.activeStream}${page.unread ? "?unread=true" : ""}`}>Feed</a><a href={current} aria-current="page">Digests</a></nav>
    </header>
    <h1>Digests</h1>
    <nav aria-label="Digest streams">{page.streams.map((stream) => <a href={stream.slug === "all" ? `/reader/digests${page.unread ? "?unread=true" : ""}` : `/reader/digests?stream=${encodeURIComponent(stream.slug)}${page.unread ? "&unread=true" : ""}`} aria-current={page.activeStream === stream.slug ? "page" : undefined}>{stream.name}</a>)}</nav>
    <nav aria-label="Digest view"><a href={digestUrl} aria-current={!page.unread ? "page" : undefined}>All</a><a href={unreadUrl} aria-current={page.unread ? "page" : undefined}>Unfinished</a></nav>
    <section class="digest-editions" aria-label="Editions">
      {page.entries.length === 0 ? <p>{page.unread ? "No unfinished digests." : "No digests yet."}</p> : page.entries.map((entry) => <section class="digest-feed-entry"><details open={!entry.finished}>
        <summary><div class="digest-heading"><h2>{entry.stream ? <svg class="stream-dot" data-stream-slot={String(page.streams.findIndex((stream) => stream.slug === entry.stream) % 5)} viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="4" fill={streamColors[entry.stream] ?? "currentColor"} /></svg> : null}{entry.title}</h2>
          <p class="digest-meta">{entry.dateLabel ? `${entry.dateLabel} · ` : ""}{entry.total} {entry.total === 1 ? "story" : "stories"}{entry.continued ? " · Continued" : ""}{entry.finished ? " · Finished" : ""}</p></div></summary>
        <ol class="digest-articles">{entry.items.map((item) => <li>{StoryItem({ nested: true, story: {
          id: item.storyId, title: item.title || item.url || "Untitled article", canonicalUrl: item.url,
          summary: item.commentary || item.summary, summaryHtml: item.summaryHtml, read: item.read, favorite: item.favorite, feedback: item.feedback,
        }, reader: { csrfToken: props.csrfToken, returnTo: pageHref(page.page) } })}</li>)}</ol>
        {entry.lastPart ? <form class="edition-actions" method="post" action={`/reader/digests/${entry.stream ? "topic" : "source"}/${entry.id}/finish`}>
          <input type="hidden" name="csrf_token" value={props.csrfToken} />
          <input type="hidden" name="return_to" value={pageHref(page.page)} />
          <button name="read" value={String(!entry.finished)}>{entry.finished ? "Reopen digest" : "Finish digest"}</button>
        </form> : null}
      </details></section>)}
    </section>
    {page.pages > 1 ? <nav class="reader-pagination" aria-label="Digest pages">
      {page.page > 1 ? <a href={pageHref(page.page - 1)}>Newer</a> : null}
      <span>{page.page} of {page.pages}</span>
      {page.page < page.pages ? <a href={pageHref(page.page + 1)}>Older</a> : null}
    </nav> : null}
  </main>;
}
