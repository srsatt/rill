# Feed catalog

The Hackernews Summarizator feed catalog is copied from
[`internal/source/feed/feeds.json`](https://github.com/siriusfreak/hackernews-summarizator/blob/06b4b2e4ac117b3a353bae05f9dde659e1c3166c/internal/source/feed/feeds.json)
at commit `06b4b2e4ac117b3a353bae05f9dde659e1c3166c`. Its upstream MIT
license is included in `LICENSE.hackernews-summarizator`.

`hackernews-summarizator.json` preserves the original feed settings.
`hackernews-summarizator.opml` contains the feed URLs and labels grouped by
section. It can be imported from the Sources page. OPML import currently uses
Rill's default polling interval and does not apply the original age, per-poll,
or title filters; the section grouping is not retained as a Rill category.
Importing is an explicit user action and may register all feeds in the file.
