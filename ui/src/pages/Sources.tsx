import type { SourcesPageModel } from "../../generated/render-contract";
import { ModernShell } from "../components/ModernShell";
import { card, cardContent, cardHeader } from "../server/solid-ui";

export function SourcePanel(props: { page: Pick<SourcesPageModel, "emailAvailable" | "telegramAvailable"> }) {
  return <>
      <p id="sources-error" role="alert" class="error" hidden></p>

      <section aria-labelledby="quick-add-heading" class="quick-add-section">
        {card(<>
          {cardHeader(<><h2 id="quick-add-heading">Paste a source link</h2><p class="section-description">Website, RSS/Atom URL, Telegram channel link, or @channel.</p></>, "p-0 pb-5")}
          {cardContent(<>
            <form id="source-quick-add" class="quick-add-form">
              <label class="sr-only" for="quick-source-input">Source link</label>
              <input id="quick-source-input" name="input" placeholder="https://example.com/feed" autocomplete="url" />
              <button type="submit" class="primary-action">Add source</button>
            </form>
          </>, "p-0")}
        </>, "quick-add-card")}
      </section>

      <dialog id="source-dialog" aria-labelledby="source-dialog-heading"><header><h2 id="source-dialog-heading">Add source</h2><button type="button" class="ghost" id="source-dialog-close" aria-label="Close">×</button></header>
      <p id="source-dialog-error" role="alert" class="error" hidden></p>
      <p id="quick-add-result" class="quick-add-result" role="status" aria-live="polite"></p>
      <section aria-labelledby="source-dialog-heading" class="manual-sources" id="source-wizard">
        <label id="source-method-picker" hidden>Source type
          <select id="source-method-select"><option value="">Choose a source type</option><option value="catalog">Feed catalog</option><option value="rss">RSS and Atom</option><option value="push">Push API</option><option value="email">Email newsletters</option><option value="telegram">Telegram channels</option></select>
        </label>
        <details class="source-method" data-source-method="catalog">
          <summary><span>Feed catalog<small>Choose from curated blogs and feeds</small></span></summary>
          <form id="feed-catalog" class="admin-form" aria-labelledby="feed-catalog-heading">
            <h3 id="feed-catalog-heading">Choose feeds</h3>
            <p class="field-help">Select the feeds you want to follow. Original title and age filters are not applied.</p>
            <div id="feed-catalog-list"><p>Loading feeds…</p></div>
            <button type="submit" class="primary-action">Add selected feeds</button>
            <p id="feed-catalog-status" role="status"></p>
          </form>
        </details>
        <details class="source-method" data-source-method="rss">
          <summary><span>RSS and Atom<small>Feed URL or OPML</small></span></summary>
          <div class="source-method-body form-columns">
          <form id="rss-create" class="admin-form">
            <label>Name <input name="name" required /></label>
            <label>Feed URL <input name="url" type="url" autocomplete="url" required /></label>
            <label class="checkbox-label"><input name="shared" type="checkbox" /> Share with all users</label>
            <button type="submit" class="primary-action">Add feed</button>
          </form>
          <div><form id="opml-import" class="admin-form">
            <label>Import OPML <input name="opml" type="file" accept=".opml,.xml,text/xml" required /></label>
            <button type="submit" class="secondary-action">Import feeds</button>
          </form><p class="mt-3 text-sm"><a href="/api/v1/sources/rss/opml">Export current feeds as OPML</a></p></div>
          </div>
        </details>
        <details class="source-method" data-source-method="push">
          <summary><span>Push API<small>Send articles and digests</small></span></summary>
          <div class="source-method-body">
            <form id="push-create" class="admin-form">
              <label for="push-name">Name</label>
              <input id="push-name" name="name" maxlength="200" required />
              <label for="push-prompt">Processing instructions (optional)</label>
              <textarea id="push-prompt" name="processingPrompt" maxlength="4000" rows="3"></textarea>
              <button type="submit" class="primary-action">Create push source</button>
            </form>
            <div id="push-result" role="status" aria-live="polite"></div>
          </div>
        </details>
        <details class="source-method" data-source-method="email">
          <summary><span>Email newsletters<small>IMAP mailbox</small></span></summary>
          <div class="source-method-body">{props.page.emailAvailable ? (
          <>
            <form id="email-connect" class="admin-form" hidden>
              <h3>Connect a mailbox</h3>
              <p class="field-help">Save one login for all the newsletters in this mailbox.</p>
              <label>IMAP host <input name="host" placeholder="imap.example.com" required /></label>
              <label>Port <input name="port" type="number" value="993" min="1" max="65535" required /></label>
              <label>Username <input name="username" autocomplete="username" required /></label>
              <label>Password <input name="password" type="password" autocomplete="current-password" required /></label>
              <button type="submit" class="primary-action">Save connection</button>
              <button type="button" class="ghost" id="email-cancel" hidden>Use saved connection</button>
            </form>
            <form id="email-create" class="admin-form" hidden>
              <label>Mailbox <select name="connectionId" required /></label>
              <div class="form-actions">
                <button type="button" class="ghost" id="email-add">Connect another mailbox</button>
                <button type="button" class="ghost" id="email-remove" hidden>Remove connection</button>
              </div>
              <label>Source name <input name="name" placeholder="Weekly technology news" required /></label>
              <label>Folders or Gmail labels <input name="folders" value="INBOX" required /></label>
              <small>Separate folders with commas. A message in any of them must match all filters below.</small>
              <label>Sender address (optional) <input name="sender" type="email" placeholder="weekly@example.com" /></label>
              <label>IMAP keyword (optional) <input name="tag" placeholder="Newsletters" maxlength="128" /></label>
              <label class="checkbox-label"><input name="markAsRead" type="checkbox" /> Mark matching mail seen</label>
              <button type="submit" class="primary-action">Add email source</button>
            </form>
          </>
          ) : <p>Configure RILL_MASTER_KEY to enable encrypted credentials.</p>}</div>
        </details>
        <details class="source-method" data-source-method="telegram">
          <summary><span>Telegram channels<small>Public channel or bot binding</small></span></summary>
          <div class="source-method-body form-columns telegram-settings">
            <form id="telegram-source-create" class="admin-form">
              <label>Channel username <input name="username" placeholder="channelname" pattern="@?[A-Za-z][A-Za-z0-9_]{4,31}" aria-describedby="telegram-username-help" required /></label>
              <p id="telegram-username-help" class="field-help">Use the public username from the channel link. The leading @ is optional. Public-channel subscriptions do not require the Rill bot.</p>
              <button class="primary-action">Add Telegram source</button>
            </form>
            <section aria-labelledby="telegram-binding-heading">
              <h3 id="telegram-binding-heading">Bot binding</h3>
              <p class="field-help">Create a ten-minute link, then open it in Telegram to connect your account.</p>
              <div id="telegram-binding" class="loading-region" aria-live="polite"><p>Loading binding…</p></div>
            </section>
          </div>
        </details>
      </section>
      <div id="source-manager-detail" class="settings-detail" hidden></div>
      </dialog>

      <section aria-labelledby="configured-sources-heading" class="configured-sources settings-collection">
        <header class="settings-collection-header"><div><h2 id="configured-sources-heading">Configured sources</h2><p>Health, polling, and access for every connected source.</p></div></header>
        <div class="settings-browser">
          <div id="source-manager-list" class="settings-list loading-region" role="group" aria-label="Sources" aria-live="polite"><p>Loading sources…</p></div>
        </div>
      </section>


    </>;
}

export function Sources(props: { page: SourcesPageModel }) {
  return ModernShell({ username: props.page.username, streams: props.page.streams, activeHref: "/settings/readers", children: <><header class="page-header source-page-header"><h1>Sources</h1></header>{SourcePanel({ page: props.page })}</> });
}
