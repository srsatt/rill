import type { JSX } from "solid-js";
import { SearchIcon, SlidersHorizontalIcon } from "./icons";

export function ReadingControls(props: {
  digest?: boolean;
  filtered: boolean;
  change?: (value: boolean) => void;
  search: JSX.Element;
  filters: JSX.Element;
  layout?: JSX.Element;
}) {
  return <div class="feed-controls">
    <div class="feed-view-filter" role="group" aria-label={props.digest ? "Digest progress" : "Story view"}>
      <button type="button" aria-pressed={!props.filtered} onClick={() => props.change?.(false)}>All</button>
      <button type="button" aria-pressed={props.filtered} onClick={() => props.change?.(true)}>{props.digest ? "Unfinished" : "Unread"}</button>
    </div>
    {props.layout}
    <details name="feed-panel" class="feed-search-toggle">
      <summary aria-label="Search" title="Search"><SearchIcon /></summary>
      <div class="feed-filter-panel">{props.search}</div>
    </details>
    <details name="feed-panel" class="feed-filters">
      <summary aria-label="Filters" title="Filters"><SlidersHorizontalIcon /></summary>
      <div class="feed-filter-panel" aria-label={props.digest ? "Digest filters" : "Story filters"}>{props.filters}</div>
    </details>
  </div>;
}
