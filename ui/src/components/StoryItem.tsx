import type { StreamLink } from "../../generated/render-contract";
import { BookmarkIcon, TelegramIcon, ThumbsDownIcon, ThumbsUpIcon } from "./icons";

export type StoryItemModel = {
  id: string | null;
  title: string;
  streamSlug?: string | null;
  summary?: string | null;
  summaryHtml?: string;
  source?: string;
  canonicalUrl?: string | null;
  curator?: string | null;
  publishedAt?: string;
  readingMinutes?: number;
  coverageCount?: number;
  tags?: string[];
  sourceIds?: string[];
  read?: boolean;
  favorite?: boolean;
  feedback?: string | null;
};

export function StoryItem(props: { story: StoryItemModel; streams?: StreamLink[]; reader?: { csrfToken: string; returnTo: string }; nested?: boolean }) {
  const story = props.story;
  const reader = props.reader;
  const streams = props.streams ?? [];
  const slot = streams.findIndex(stream => stream.slug === (story.streamSlug ?? "all"));
  const stream = streams[slot];
  const prefix = reader ? "/reader/story/" : "/story/";
  const url = story.canonicalUrl && /^https?:\/\//i.test(story.canonicalUrl) ? story.canonicalUrl : null;
  const href = story.id ? prefix + story.id : url;
  const source = story.source && story.source !== "Unknown publisher"
    ? story.source : url?.match(/^https?:\/\/([^/:?#]+)/i)?.[1];
  const channel = url && url.startsWith("https://t.me/") ? url.slice(13).split("/")[0] : "";
  const title = href ? <a href={href}>{story.title}</a> : story.title;
  const readLabel = story.read ? "Mark unread" : "Mark read";
  const favorite = story.favorite ?? false;
  return <article class="story-row" data-story-id={story.id ?? undefined} data-published-at={story.publishedAt ?? ""} data-topics={(story.tags ?? []).join(",")} data-source-ids={(story.sourceIds ?? []).join(",")} data-read={story.read === undefined ? undefined : String(story.read)} data-favorite={String(favorite)}>
    <div class="story-card-content">
      <div class="story-copy">
        {props.nested ? <h3 class="story-title">{title}</h3> : <h2 class="story-title">{title}</h2>}
        {story.summaryHtml ? <div class="summary reader-story-summary" innerHTML={story.summaryHtml} /> :
          story.summary && story.summary !== "No summary available." ? <p class="summary reader-story-summary">{story.summary}</p> : null}
      </div>
      {!reader && story.id ? <button type="button" class="deck-preview" aria-expanded="false">Read full story</button> : null}
      <div class="story-footer">
        <div class="story-source-line">
          {stream ? <span class="story-stream" data-stream-color={stream.slug}>
            <span class="stream-dot" data-stream-slot={String(slot % 5)} aria-hidden="true" />{stream.name}
          </span> : null}
          {channel && url ? <a class="story-source-link reader-telegram-link" href={url} target="_blank" rel="noopener noreferrer"><TelegramIcon />{`@${channel}`}</a> : source ? url ? <a class="story-source-link" href={url} target="_blank" rel="noopener noreferrer">{source}</a> : <span>{source}</span> : null}
          {story.curator ? <span>via {story.curator}</span> : null}
          {story.publishedAt ? <time class="story-date" datetime={story.publishedAt}>{story.publishedAt.slice(0, 10)}</time> : null}
          {story.readingMinutes ? <span>{story.readingMinutes} min read</span> : null}
          {(story.coverageCount ?? 0) > 1 ? <span>{story.coverageCount} sources</span> : null}
        </div>
        {story.id && reader ? <div class="story-actions">
          <form class="feedback" aria-label="Story feedback" method="post" action={`${prefix}${story.id}/feedback`}>
            <input type="hidden" name="csrf_token" value={reader.csrfToken} />
            <input type="hidden" name="return_to" value={reader.returnTo} />
            <button name="feedback" value="like" aria-label="Like" title="Like" aria-pressed={story.feedback === "like"}><ThumbsUpIcon /></button>
            <button name="feedback" value="dislike" aria-label="Dislike" title="Dislike" aria-pressed={story.feedback === "dislike"}><ThumbsDownIcon /></button>
            <button name="feedback" value="favorite" aria-label="Favorite" title="Favorite" aria-pressed={favorite}><BookmarkIcon /></button>
          </form>
          <form class="story-read-control" method="post" action={`${prefix}${story.id}/read`}>
            <input type="hidden" name="csrf_token" value={reader.csrfToken} />
            <input type="hidden" name="read" value={String(!story.read)} />
            <input type="hidden" name="return_to" value={reader.returnTo} />
            <button class="read-dot" aria-label={readLabel} title={readLabel} aria-pressed={story.read ? "false" : "true"}><span aria-hidden="true" /></button>
          </form>
        </div> : story.id ? <div class="story-actions">
          <div class="story-feedback-enhancement" data-story-feedback-enhancement data-story-id={story.id} data-favorite={String(favorite)} data-feedback={story.feedback ?? ""} />
          <span class="story-read-control" data-story-read-toggle data-read={String(story.read ?? false)} />
        </div> : null}
      </div>
    </div>
  </article>;
}
