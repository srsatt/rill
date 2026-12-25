# Rill HTTP API

Rill is a self-hosted reader. Its JSON API lives under `/api/v1` on the same
origin as the web interface. The routes below describe the current alpha;
check the server's `llms.txt` and this document for the deployed version.

## Reading modes

The app opens on Digests. Feed contains every visible story, including those in imported and scheduled editions. Each story belongs to the first matching topic stream in the reader’s order. Unmatched stories remain in All. Use `summaryPrompt` (up to 4,000 characters, empty to clear) when creating or updating a topic. It controls writing independently of `rankingInstruction`. Digest progress is separate from article read state.

Email and push source creation accept an optional `deliveryMode`. To change it later, send `POST /api/v1/sources/{source_id}/delivery` with `{"deliveryMode":"feed"}` using an owner or admin session with CSRF, or a setup token with equivalent access. The selection applies to existing and future editions without deleting articles.

| Mode | Behavior |
| --- | --- |
| `auto` (default) | Show batch pushes and detected email roundups in Digests. Single pushes and ordinary mail go to Feed. |
| `feed` | Keep all articles in Feed without showing an imported edition. |
| `digest` | Show each message or push as an edition, including one-story issues. Its stories also remain in Feed. |

Send `POST /api/v1/sources/{source_id}/preview` with `{}` to list up to 20 recent raw samples for a source you manage. Send `{"itemId":"…","prompt":"…"}` to test up to 4,000 characters of draft instructions on the selected sample. Only the test request sends the sample to the configured summary model. Optionally send `cardTypes` to try a draft selection. It returns the model’s summary, tags, inclusion decision and validated `presentation` (or `null`) without saving the draft or running the ingestion pipeline. A separate decision model can still affect final inclusion during ingestion.

Use `POST /api/v1/sources/{source_id}/images` with `{"enabled":true}` to allow HTTPS images in full articles for this reader. The permission defaults to off. Images load directly from their hosts, which can see the reader’s IP address. For an article shared by several accessible sources, enabling any of them permits images. Image cards also follow this permission in previews and full stories.

RSS and Telegram deliver stories to Feed. A scheduled topic digest can draw from all matching stories, including stories also found in original newsletters. A source schedule is an optional additional selection, independent of how the originals arrive.

Use `POST /api/v1/digests/{kind}/{digest_id}/finish` with `{"finished":true}` to finish an edition or `false` to reopen it. Use `topic` for scheduled editions and `source` for imports. This requires a browser session and CSRF. The edition's `read` flag records completion independently of each item's `read` flag. The older `/read` endpoint still marks all linked stories read.

## Push sources

Create a private source with `POST /api/v1/sources/push` using a browser session or a setup API token. The JSON body is `{"name":"My digest","processingPrompt":"Optional instructions"}`. The response contains `id`, a relative `url`, and a source-specific `token`. Save the token when the source is created; it is not shown again. Deleting the source revokes its token.

Send `POST` to the returned URL with `Authorization: Bearer <token>` and JSON:

```json
{
  "id": "weekly-2026-01",
  "title": "Weekly picks",
  "publishedAt": 1767225600,
  "metadata": {"author": "Editor"},
  "items": [
    {"url": "https://example.com/article", "title": "An article", "commentary": "Why I picked it", "content": "Full article text"}
  ]
}
```

To send one article, `POST` the item object to the returned URL with `/items` appended, using the same bearer token. Only `url` is required; `title`, `commentary`, and `content` are optional.

Only `items` and each item's `url` are required. `publishedAt` is Unix seconds; `metadata` may contain JSON. Content is plain text. When content is absent or empty, Rill fetches the URL through its normal extraction pipeline. A successful response is `202` with `{"accepted":1}`; background extraction and story processing can continue after that response. An identical request can be retried safely. A digest ID should identify one immutable digest; use a new ID for a revised digest. Without an ID, Rill derives one from the request. Batches are limited by the configured collection fan-out and the request body to 2 MiB. A disabled or deleted source cannot accept pushes.

## Scheduled digests

In Sources, open a source to schedule its own edition. In Settings → Streams, configure one schedule per stream with a five-field cron expression, an IANA time zone, and a limit of 1–50 articles per edition or all available articles. The first window starts when the schedule is created; subsequent windows run from the previous scheduled time to the next. Missed runs are processed after restart. Each edition keeps its selected articles and their order; a failing ranking provider falls back to local ranking. If candidate articles are still being processed, generation waits up to five minutes after the first attempt and labels an edition partial if processing is still pending.

`GET /api/v1/digest-schedules` lists schedules. `POST /api/v1/digest-schedules` creates or updates one using `{"streamSlug":"technology","cron":"0 8,18 * * *","timezone":"Europe/Berlin","topN":5}`. For a source edition, replace `streamSlug` with `sourceId` from the sources API. Supply exactly one of these fields. Each source has its own schedule and limit. Use `topN: 0` for all available articles. `DELETE /api/v1/digest-schedules/{id}` pauses it without deleting editions; saving it again resumes it. `GET /api/v1/digests` lists scheduled editions and `GET /api/v1/digests/imported` lists source collections.

The stream feed accepts `?unread=true` to filter before pagination. Reading an article and marking it read are separate actions. Mobile Feed offers List and Deck in both All and Unread. Layout is stored locally. In Deck, swipe left to dislike or right to like. Both actions send feedback with `markRead: true`. When paginating Unread, count only loaded stories that are still unread toward the next offset.

## Authentication and request safety

`POST /api/v1/auth/login` takes JSON `{"login":"...","password":"..."}`.
It returns the user, `csrfToken`, and `expiresAt`, and sets a browser session
cookie plus the `rill_csrf` cookie. The browser session cookie is
`__Host-rill_session` with secure cookies or `rill_session` in local HTTP
development. Keep the cookie and token secret. `GET /api/v1/auth/me` returns
the signed-in user; `POST /api/v1/auth/logout` revokes the session.

JSON mutations authenticated by a browser session require both an `Origin` matching a configured
trusted origin and `X-CSRF-Token` equal to the session's CSRF token. Send the
session cookie on subsequent requests. Reader-device sessions are distinct:
the `/reader` HTML routes accept them, while the browser JSON API generally
requires a browser session. The separate device API uses a paired reader
token as a bearer token.

Example, using a local test instance and a cookie jar:

```sh
curl -c cookies.txt -H 'Origin: http://127.0.0.1:3000' \
  -H 'Content-Type: application/json' \
  -d '{"login":"YOUR_USER","password":"YOUR_PASSWORD"}' \
  http://127.0.0.1:3000/api/v1/auth/login
```

For subsequent writes, use `-b cookies.txt`, the same trusted `Origin`, and
the returned CSRF value in `X-CSRF-Token`. Do not paste credentials or cookies
into prompts or logs. Most errors are JSON objects with an `error` field;
`401` indicates authentication failure, `403` indicates authorization,
origin, or CSRF failure, and `429` indicates rate limiting.

### Personal API tokens

Create a named token in Settings → API access and copy the secret when it is
shown. Choose an expiration and revoke individual tokens from the same tab.
Send the token in the `Authorization: Bearer` header over HTTPS. Bearer requests
on supported routes need neither a browser cookie nor CSRF headers.

| Access | Allowed operations |
| --- | --- |
| Read only (`read`) | Read accessible feeds, search results, stories, streams, sources, digests, and schedules. |
| Read and manage (`setup`) | Read the same data, list and manage email connections, preview source prompts, and manage sources, streams and digest schedules within the owning account's permissions. |

Administration, account preferences, feedback, read state, reader devices,
and token management require their existing session types. Publishing to a
push source requires that source's own token.

```sh
curl -H "Authorization: Bearer $RILL_API_TOKEN" "$RILL_URL/api/v1/streams"
```

The browser-only management endpoints are `GET /api/v1/api-tokens`,
`POST /api/v1/api-tokens` with `{"name":"Reader setup","scope":"setup","expiresInDays":30}`,
and `DELETE /api/v1/api-tokens/{id}`. Creation accepts 1–365 days and returns
`{details, token}`. Only creation returns the secret. The list returns metadata
including `id`, `name`, `scope`, `createdAt`, `expiresAt`, and `revokedAt`.

## Reading

| Method and path | Purpose |
| --- | --- |
| `GET /api/v1/feed` | Recent accessible items, up to 50. |
| `GET /api/v1/search?q=...&limit=...` | Search accessible content. |
| `GET /api/v1/streams` | List the reader's streams. |
| `GET /api/v1/streams/{slug}/feed?limit=25&offset=0` | Ranked feed; returns `stories`, `hasMore`, and `rankingPending`. The limit is capped at 50 and offset at 100. Ranking may finish in the background. |
| `GET /api/v1/stories/{story_id}` | Story detail and accessible variants. |
| `POST /api/v1/stories/{story_id}/feedback` | JSON `{"feedback":"like"}`, `"dislike"`, `"favorite"`, or `"none"`. Optional `"markRead":true` saves the read state in the same transaction. A favorite may trigger configured actions. |
| `POST /api/v1/stories/{story_id}/read-state` | JSON `{"read":true}` or `false`. |
| `POST /api/v1/stories/{story_id}/representative` | JSON `{"documentId":"..."}` selects an accessible variant. |

## Sources and preferences

| Method and path | Purpose |
| --- | --- |
| `GET /api/v1/sources` | List visible sources, health, `summaryEnabled`, `cardTypes`, `showImages` and `deliveryMode`. Email owners also see `emailFilters` with `folders`, `sender` and `tag`. |
| `POST /api/v1/sources/quick-add` | Add a detected source with JSON `{"input":"URL or @channel"}`. |
| `POST /api/v1/sources/rss` | Add RSS/Atom with JSON `name`, `url`, optional `shared`, and optional `pollIntervalSeconds`. |
| `GET /api/v1/sources/catalog` | List the optional feed catalog. |
| `POST /api/v1/sources/catalog` | Import selected catalog entries with JSON `{"names":["..."]}`. |
| `GET /api/v1/sources/rss/opml` | Export visible RSS subscriptions as OPML. |
| `POST /api/v1/sources/{source_id}/name` | Rename a source with JSON `{"name":"..."}`. |
| `POST /api/v1/sources/{source_id}/poll` | Queue a fetch. |
| `POST /api/v1/sources/{source_id}/enabled` | Set subscription/source state with JSON `{"enabled":true}` or `false`. |
| `POST /api/v1/sources/{source_id}/summary-enabled` | Send `{"enabled":true,"cardTypes":["entity","markdown"]}`. Omit `cardTypes` to keep the current selection. Filtering instructions can still use AI. |
| `POST /api/v1/sources/{source_id}/processing-prompt` | Set processing instructions with JSON `{"prompt":"..."}`. |
| `DELETE /api/v1/sources/{source_id}` | Remove the source or subscription. |
| `GET /api/v1/preferences` | Read the current reader's preferences. |
| `POST /api/v1/preferences` | Save `aiFreeMode`, `streamMembershipMode` (`exclusive`, with legacy `multiple` normalized to `exclusive`), `fontFamily` (`sans` or `serif`), `processingPrompt`, and `summaryLanguage`. An empty summary language keeps the source language. |
| `POST /api/v1/streams` | Create a stream with `name`, `slug`, optional `icon`, `filter`, `semanticDescription`, and `rankingInstruction`. |
| `POST /api/v1/streams/{slug}` | Update a stream with `name`, optional `icon`, `filter`, `semanticDescription`, and `rankingInstruction`. |
| `POST /api/v1/streams/reorder` | Set stream order with JSON `{"slugs":["..."]}`. |
| `DELETE /api/v1/streams/{slug}` | Delete a stream. |

`POST /api/v1/sources/telegram` accepts `{"username":"channelname"}`.

### Email

All connection endpoints, including the list, require the owner's browser session or a `setup` token. Use a secure credential store or the Rill UI to enter a mailbox password. Never paste passwords into an agent conversation.

1. Save a private connection with `POST /api/v1/email-connections` using `host`, `port` (default 993), `username` and `password`. Rill requires a master key for encrypted storage. The response contains the connection ID. Saving does not test the login.
2. Use `GET /api/v1/email-connections` to list your connections. Each result contains `id`, `host`, `port`, `username` and `sources` (the number of linked sources). Passwords are never returned.
3. Create each source via `POST /api/v1/sources/email`. For example, send `{"connectionId":"…","name":"Science weekly","folders":["INBOX","News"],"sender":"science@example.org","tag":"Weekly","deliveryMode":"digest"}`. The response contains the new source’s `id` and `visibilityScope`. Use that `id` for delivery, AI and schedule settings. The legacy combined request with credentials still works.
4. Remove a connection and its password with `DELETE /api/v1/email-connections/{id}` after removing its sources.

Folders match any listed mailbox (default INBOX). Use folder names for Gmail labels. A sender matches the exact From address, ignoring case. A tag matches one IMAP keyword. Both filters are optional and both must match when supplied. Each source polls independently and can match the same email. `markAsRead` defaults to false and marks matching mail seen on the server. `pollIntervalSeconds` defaults to 900 with a minimum of 60. Deleting a source preserves its connection. Deleting a connection while it still has sources returns `409`.

### Story cards

Use `POST /api/v1/sources/{source_id}/preview` with a sample ID, draft `prompt` and optional `cardTypes`. For example, a successful preview with `["text"]` can return the following JSON.

```json
{
  "include": true,
  "summary": "The library now supports offline search.",
  "tags": ["technology", "search", "offline"],
  "presentation": {
    "version": 1,
    "card": {"kind": "text", "text": "The library now supports offline search."}
  }
}
```

A preview leaves the source unchanged. Save the selected types with `POST /api/v1/sources/{source_id}/summary-enabled` and instructions with `POST /api/v1/sources/{source_id}/processing-prompt`. The client supplies the allowed types. The model supplies the card.

Each source allows a nonempty selection of `entity`, `text`, `markdown`, `bilingual` and `image`. All five start enabled. Saving the summary settings queues existing documents for reprocessing. The model chooses one allowed type for each story in the JSON `presentation` field. Shared documents use the intersection of enabled source choices. Missing, invalid or incompatible cards fall back to the summary and original. Image cards require an available image and reader permission to display it.

## Administration and devices

`/api/v1/admin/*` routes require an admin account. They cover users, sessions,
audit events, jobs, model settings and the Telegram bot. Model slots are
`embedding`, `ranking`, and `text_parse`; `text_parse` supplies summaries and
collection parsing. `GET /api/v1/admin/models` lists their current state.
`PUT` or `DELETE /api/v1/admin/settings/models/{slot}` updates or resets a
slot, and `POST .../{slot}/test` checks it.

`POST /api/v1/reader/pairing-codes` creates a short-lived reader pairing code
for JSON `{"label":"..."}`. Pairing is completed through the `/reader/pair`
HTML form; `GET /api/v1/reader/devices` lists paired devices and `DELETE
/api/v1/reader/devices/{device_id}` revokes one. Reader HTML is available at
`/reader`, `/reader/stream/{slug}`, and `/reader/story/{story_id}`.

A native reader can instead exchange the code once using `POST
/api/v1/device/pair` with JSON `{"code":"..."}`. The response contains
`deviceId`, `token`, and `expiresAt`; keep the token secret and use HTTPS.
Send it as `Authorization: Bearer <token>` to `GET /api/v1/device/feed` and
`GET /api/v1/device/stories/{story_id}`. These endpoints are scoped to the
paired reader, and revoking the device invalidates its token. The feed returns
up to 30 stories and `rankingPending`; a story response includes `storyId`,
`title`, `summary`, `bodyText`, and `nextOffset`. Pass `?offset=N` to retrieve
the next chunk; offsets count Unicode characters and `nextOffset` is null at
the end.

The existing [OpenAPI document](openapi.yaml) provides additional request
schemas but may not yet list all newer alpha routes. The implementation is
authoritative when they differ.
