import type { FeedPageModel } from "../../generated/render-contract";
import { ModernShell } from "../components/ModernShell";
import { SlidersHorizontalIcon } from "../components/icons";
import { StoryItem } from "../components/StoryItem";
import { card, cardContent } from "../server/solid-ui";

export function ModernFeed(props: { page: FeedPageModel }) {
  const pageHref = () => `/stream/${props.page.activeStream}`;
  return ModernShell({
      username: props.page.username,
      activeHref: pageHref(),
      streams: props.page.streams,
      activeStream: props.page.activeStream,
      unread: props.page.unread,
      fontFamily: props.page.fontFamily,
      children: <>
      <header class="page-header feed-page-header">
        <h1 class="sr-only">{props.page.title}</h1>
        <div class="feed-toolbar-enhancement" data-feed-toolbar-enhancement />
        <details class="feed-filters feed-toolbar-fallback" data-enhancement-fallback>
          <summary aria-label="Filters" title="Filters"><SlidersHorizontalIcon /><span>Filters</span></summary>
          <div class="feed-filter-panel">
            <nav class="feed-view-filter" aria-label="Story view"><a href={pageHref()} aria-current={!props.page.unread ? "page" : undefined}>All</a><a href={`${pageHref()}?unread=true`} aria-current={props.page.unread ? "page" : undefined}>Unread</a></nav>
            <a href="/search">Search stories</a>
            <span aria-disabled="true">All topics</span>
            <span aria-disabled="true">All sources</span>
            <span aria-disabled="true">Ranked</span>
            <span aria-disabled="true">Compact</span>
          </div>
        </details>
      </header>
      <section class="story-list" aria-label="Stories" data-story-list data-ranking-stream={props.page.activeStream} data-ranking-mode={props.page.rankingPending ? "local" : "ranked"} data-ranking-pending={props.page.rankingPending && props.page.page === 1 ? "true" : "false"}>
        {props.page.stories.length === 0 && !props.page.unread ? (
          card(cardContent(<><h2>Give Rill one good source</h2><p>Paste a website, RSS feed, or Telegram channel.</p><a class="primary-action" href="/sources">Add your first source</a></>), "empty-state")
        ) : null}
        {props.page.stories.map((story) => StoryItem({ story }))}
      </section>
      {props.page.unread ? <p role="status" data-unread-empty hidden={props.page.stories.length > 0}>No unread stories.</p> : null}
      {props.page.nextPage ? <div class="infinite-feed-sentinel" data-infinite-feed data-stream={props.page.activeStream} data-offset={props.page.stories.length} role="status">Loading more stories…</div> : null}
      </>,
    });
}
