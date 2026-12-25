# Rill v0.1.0-alpha.3 — draft release notes

## Database compatibility

**Databases created by v0.1.0-alpha.1 cannot be upgraded in place.** This
candidate starts a new migration history. Keep a verified backup and the
matching executable for the old database. Use a separate, empty database path
for this candidate. See the [restore instructions](deployment.md#restore).

Databases on the new baseline can apply migrations 5 and 6 in order.
For v0.1.0-alpha.2 databases already at migration 5, only migration 6 is
needed. It moves existing IMAP logins into reusable private connections
and preserves source IDs, schedules and polling cursors. All five card types
start enabled. Migration leaves existing stories intact and makes no model calls.

## New in alpha.3

- Connect a mailbox once and create separate sources by folder, sender or
  IMAP keyword. Each source tracks its own progress.
- Use Deck in both All and Unread on mobile. Swiping left dislikes a story
  and swiping right likes it. Both mark it read.
- Choose allowed card types in each source’s AI tab and preview the model’s
  JSON response before saving. Saving summary settings queues reprocessing.
- Keep the cached ETag when an RSS feed replies with an empty HTTP 304.
- Discover these interfaces through the updated [API index](../llms.txt),
  [API guide](api.md) and [OpenAPI document](openapi.yaml).

## Reading changes

- Start with imported or scheduled digests, then open a topic in Feed.
- Install Rill on mobile and swipe through a feed or a digest in Deck.
- Set writing instructions by source and topic. Images are opt-in per source.
- A configured summary model can return a project, plain text, Markdown,
  bilingual or image card. Rill validates it before storage and keeps the
  original article available. Reader works without JavaScript.

## Other changes

Rill is a self-hosted reader for RSS/Atom, public Telegram channels, email
newsletters, and capability-limited source plugins. It clusters related
articles, supports personalized streams and summaries, and provides a modern
interface and a JavaScript-free Reader.

This alpha adds an opt-in catalog of 73 feeds, an article extraction fallback,
and optional OpenAI Decisions classification. It improves automatic collection
detection for long prose articles and prioritizes story creation when link
expansion generates a backlog. Classification caches follow the text sent to
the model, and stale responses cannot overwrite newer article or processing
instructions.

The service remains a single Rust executable with SQLite. The renderer WASM,
static assets, configuration, and data directory are separate runtime files;
Docker is not required. External model endpoints and the local Ollama embedding
model are optional and configured separately.

## Earlier verification

The results below predate the new database baseline and card integration.
They describe an earlier candidate only.

- Rust workspace: 178 tests passed; workspace Clippy passed.
- Browser: 12 Playwright tests passed, including catalog selection and repeat
  import. The renderer compiled 255 of 255 statements statically.
- Live checks: a public catalog feed reached the browser. Two synthetic
  articles traveled through the configured Decisions gateway: the ordinary
  article appeared in the feed and the product announcement was filtered. A
  local `embeddinggemma:latest` call returned 768 dimensions.
- A version-18 synthetic database upgraded to migration 20. A backup restored
  to a separate database passed SQLite integrity and packaged `rill doctor`.
- A clean source snapshot with pinned dependencies built successfully. Local
  resource measurements are in [resource-measurements.md](resource-measurements.md).

## Alpha limitations

- Decisions filtering is disabled by default until the operator supplies a
  threshold calibrated for their instructions. A revised prompt had no false
  exclusions in a 64-article public holdout for one rule; broader use still
  needs representative validation.
- Private documents are not sent to Decisions unless explicitly enabled.
- The offline extractive provider cannot translate; per-reader summary language
  requires a configured AI summary provider. Source filtering may still call
  the model when AI summaries for a source are disabled.
- Catalog age limits, title filters, and per-poll limits are recorded but are
  not applied to imported feeds.
- The prose collection heuristic can misclassify long mixed newsletters. The
  extraction fallback may expose Markdown as text in Reader.
- Live IMAP, Telegram bot traffic, other model vendors, sustained production
  load, and target-host deployment require separate verification.

This is a draft. No remote tag or GitHub prerelease has been created from the
current worktree.
