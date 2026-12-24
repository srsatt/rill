import type { FeedPageModel } from "../../generated/render-contract";
import { ExternalLinkIcon } from "../components/icons";
import { StoryItem } from "../components/StoryItem";

export function ReaderFeed(props: { page: FeedPageModel; csrfToken: string }) {
  const filter = props.page.unread ? "?unread=true" : "";
  const pageQuery = props.page.unread ? "&unread=true" : "";
  return (
    <main class={`reader reading-font-${props.page.fontFamily === "serif" ? "serif" : "sans"}`}>
      <header class="reader-header">
      <div class="reader-brand">
        <a class="reader-wordmark" href="/reader">Rill</a>
        <a class="reader-full" href={`/stream/${props.page.activeStream}${filter}`} aria-label="Open full Rill" title="Full Rill"><ExternalLinkIcon /><span class="sr-only">Full Rill</span></a>
      </div>
      <nav aria-label="Streams">
        <a href={`/reader/digests${filter}`}>Digests</a>
        {props.page.streams.map((stream) => (
          <a href={`/reader/stream/${stream.slug}${filter}`} aria-current={stream.slug === props.page.activeStream ? "page" : undefined}>{stream.name}</a>
        ))}
      </nav>
      </header>
      <nav class="reader-view" aria-label="Story view">
        <a href={`/reader/stream/${props.page.activeStream}`} aria-label="Show every story" aria-current={!props.page.unread ? "page" : undefined}>All</a>
        <a href={`/reader/stream/${props.page.activeStream}?unread=true`} aria-current={props.page.unread ? "page" : undefined}>Unread</a>
      </nav>
      {props.page.stories.length === 0 ? <p>{props.page.unread ? "No unread stories." : "No stories yet."}</p> : null}
      <section class="story-list" aria-label="Stories">
        {props.page.stories.map((story) => StoryItem({ story, streams: props.page.streams, reader: { csrfToken: props.csrfToken, returnTo: `/reader/stream/${props.page.activeStream}?page=${props.page.page}${pageQuery}` } }))}
      </section>
      {props.page.previousPage || props.page.nextPage ? <nav class="reader-pagination" aria-label="Story pages">
        {props.page.previousPage ? <a href={`?page=${props.page.previousPage}${pageQuery}`}>Newer</a> : null}
        {props.page.nextPage ? <a href={`?page=${props.page.nextPage}${pageQuery}`}>Older</a> : null}
      </nav> : null}
    </main>
  );
}
