import { ExternalLinkIcon } from "../components/icons";
import { StoryItem } from "../components/StoryItem";

type Item = { storyId: string | null; title: string | null; summary?: string; commentary?: string | null; url: string | null; read?: boolean; favorite?: boolean; feedback?: string | null };
export type ReaderDigestsModel = {
  title: string;
  fontFamily: string;
  editions: { id: string; streamName: string; streamSlug: string; windowEnd: number; dateLabel: string; items: Item[] }[];
  imported: { id: string; title: string | null; sourceName: string; publishedAt: number | null; dateLabel?: string; entries: Item[] }[];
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
  const entries: { timestamp: number; title: string; stream?: string; dateLabel?: string; items: Item[] }[] = [];
  for (const edition of page.editions) if (edition.items.length) entries.push({ timestamp: edition.windowEnd, title: edition.streamName, stream: edition.streamSlug, dateLabel: edition.dateLabel, items: edition.items });
  for (const digest of page.imported) if (digest.entries.length) entries.push({ timestamp: digest.publishedAt ?? 0, title: digest.title || digest.sourceName, dateLabel: digest.dateLabel, items: digest.entries });
  entries.sort((a, b) => b.timestamp - a.timestamp);
  return <main class={`reader reader-digests reading-font-${page.fontFamily === "serif" ? "serif" : "sans"}`}>
    <header class="reader-header">
      <div class="reader-brand">
        <a class="reader-wordmark" href="/reader">Rill</a>
        <a class="reader-full" href={`/digests${streamQuery}${page.unread ? (streamQuery ? "&unread=true" : "?unread=true") : ""}`} aria-label="Open full Rill" title="Full Rill"><ExternalLinkIcon /></a>
      </div>
      <nav aria-label="Reader"><a href={`/reader/stream/${page.activeStream}`}>Feed</a><a href={digestUrl} aria-current="page">Digests</a></nav>
    </header>
    <h1>Digests</h1>
    <nav aria-label="Digest streams">{page.streams.map((stream) => <a href={stream.slug === "all" ? "/reader/digests" : `/reader/digests?stream=${encodeURIComponent(stream.slug)}`} aria-current={page.activeStream === stream.slug ? "page" : undefined}>{stream.name}</a>)}</nav>
    <nav aria-label="Digest view"><a href={digestUrl} aria-current={!page.unread ? "page" : undefined}>All</a><a href={unreadUrl} aria-current={page.unread ? "page" : undefined}>Unread</a></nav>
    <section class="digest-editions" aria-label="Editions">
      {entries.length === 0 ? <p>No digests yet.</p> : entries.map((entry) => <section class="digest-feed-entry"><details open>
        <summary><div class="digest-heading"><h2>{entry.stream ? <svg class="stream-dot" data-stream-slot={String(page.streams.findIndex((stream) => stream.slug === entry.stream) % 5)} viewBox="0 0 8 8" aria-hidden="true"><circle cx="4" cy="4" r="4" fill={streamColors[entry.stream] ?? "currentColor"} /></svg> : null}{entry.title}</h2>
          <p class="digest-meta">{entry.dateLabel ? `${entry.dateLabel} · ` : ""}{entry.items.length} {entry.items.length === 1 ? "story" : "stories"}</p></div></summary>
        <ol class="digest-articles">{entry.items.map((item) => <li>{StoryItem({ nested: true, story: {
          id: item.storyId, title: item.title || item.url || "Untitled article", canonicalUrl: item.url,
          summary: item.commentary || item.summary, read: item.read, favorite: item.favorite, feedback: item.feedback,
        }, reader: { csrfToken: props.csrfToken, returnTo: page.unread ? unreadUrl : digestUrl } })}</li>)}</ol>
      </details></section>)}
    </section>
  </main>;
}
