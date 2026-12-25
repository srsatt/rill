# Sources and collection expansion

## Built-in sources

RSS/Atom sources can be created through the API or `rill sources add-rss`.
Conditional ETag/Last-Modified requests, stable entry IDs, bounded responses,
and OPML parsing are native Rust.

Connect a mailbox once, then add [email sources](api.md#email) for different
folders, sender addresses or IMAP keywords. Rill stores one encrypted password
per connection. Each source keeps its own folder UID cursors, delivery mode and
AI settings. Rill uses IMAP over TLS, bounds RFC822 size, parses text and HTML
MIME, and retains List-Unsubscribe metadata.

Telegram needs no user-client credentials. Add a public channel username from
Sources, or ask an admin to configure the teloxide bot and bind it through the
one-time deep link. A bound user may forward a public channel post or send an
`@username` to subscribe. Rill fetches `https://t.me/s/<username>`, parses a
bounded page history with recent-edit overlap, and stores one shared source per
channel. Only subscribed users can see that source. Private/protected channels
and deletion detection are intentionally unsupported.

## Collection pipeline

Every connector returns `RawSourceItem`. Rill first decides whether its content
looks like a curated collection. Structured repeated cards and multiple
meaningful links raise confidence; unsubscribe, social, navigation, tracking,
and repeated links are excluded. Fan-out is globally bounded.

An accepted parent creates one normalized `collection_expansion` and ordered
`collection_entries`. Each child becomes its own raw item carrying parent ID,
curator, title hint, and per-link commentary. Reprocessing uses stable identity
and does not duplicate children. Every child independently enters extraction,
summary, embedding, deduplication, clustering, stream matching, and ranking.

Direct and roundup-discovered URLs can converge on one Document/Story, but
`document_curators` remains many-to-many. Collection commentary is stored
separately from model summary text. Feedback attaches to a Story, so explicitly
rating one child does not rate its siblings.

Source and parser health is stored in SQLite. Poll failures retain the prior
cursor, retry through durable jobs, and eventually become dead-letter jobs for
inspection.

Deterministic integration inputs live under `fixtures/rss`, `fixtures/email`,
and `fixtures/telegram`. `node tools/fixture-server.mjs` serves both a normal
feed and a 25-link maximum-fan-out roundup plus article/model/Action endpoints.
