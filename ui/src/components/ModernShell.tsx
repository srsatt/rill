import { Icon } from "./icons";
import type { JSX } from "solid-js";
import type { StreamLink } from "../../generated/render-contract";

interface ModernShellProps {
  username?: string;
  activeHref: string;
  streams?: StreamLink[];
  activeStream?: string;
  unread?: boolean;
  digestStreams?: boolean;
  fontFamily?: string;
  children: JSX.Element;
  detail?: JSX.Element;
}

const primaryLinks = [
  { href: "/digests", label: "Digests", icon: "digests" },
  { href: "/stream/all", label: "Feed", icon: "feed" },
  { href: "/search", label: "Search", icon: "search" },
  { href: "/favorites", label: "Favorites", icon: "bookmark" },
  { href: "/history", label: "History", icon: "history" },
  { href: "/reader", label: "Reader mode", icon: "reader" },
] as const;

const accountLinks = [
  { href: "/settings/readers", label: "Settings" },
  { href: "/admin", label: "Administration" },
];

export function ModernShell(props: ModernShellProps) {
  const streams = () => props.streams ?? [];
  const username = () => props.username || "Account";
  const mobileData = () => JSON.stringify(streams());
  const sidebarLinks: JSX.Element[] = [];
  const mobileLinks: JSX.Element[] = [];
  const streamQuery = props.activeStream && props.activeStream !== "all" ? `?stream=${encodeURIComponent(props.activeStream)}` : "";
  const readerHref = props.digestStreams ? `/reader/digests${streamQuery}`
    : props.activeStream && (props.activeStream !== "all" || props.unread)
      ? `/reader/stream/${props.activeStream}${props.unread ? "?unread=true" : ""}` : "/reader";
  for (const link of primaryLinks) {
    const href = link.href === "/reader" ? readerHref : link.href;
    sidebarLinks.push(<li><a href={href} data-reader-link={link.href === "/reader" ? "" : undefined} aria-current={props.activeHref === link.href || (link.href === "/stream/all" && props.activeHref.startsWith("/stream/")) ? "page" : undefined}>{Icon({ name: link.icon })}{link.label}</a></li>);
    mobileLinks.push(<a href={href}>{link.label}</a>);
  }
  for (const link of accountLinks) mobileLinks.push(<a href={link.href}>{link.label}</a>);
  return (
    <div class={`modern-app reading-font-${props.fontFamily === "serif" ? "serif" : "sans"}${props.detail ? " has-detail" : ""}`}>
      <a class="skip-link" href="#main-content">Skip to main content</a>
      <aside class="app-sidebar" aria-label="Rill navigation">
        <div class="sidebar-brand">
          <a class="wordmark" href="/digests">Rill</a>
        </div>
        <div class="sidebar-scroll">
        <nav class="sidebar-nav" aria-label="Main navigation">
          <ul>
            {sidebarLinks}
          </ul>
        </nav>
        {streams().length > 0 && (
          <section class="stream-nav" aria-labelledby="streams-heading">
            <h2 id="streams-heading">Streams</h2>
            <nav aria-label="Streams">
              <ul id="sidebar-stream-links">{streamLinks(streams(), props.activeStream, props.digestStreams)}</ul>
            </nav>
          </section>
        )}
        </div>
        <div class="sidebar-account">
          <div data-account-enhancement data-username={username()} />
          <div class="account-fallback" data-enhancement-fallback>
            <span class="account-avatar" aria-hidden="true">{username().slice(0, 1).toUpperCase()}</span>
            <strong>{username()}</strong>
          </div>
        </div>
      </aside>

      <header class="mobile-header">
        <a class="wordmark" href="/digests">Rill</a>
        {props.activeStream && props.activeStream !== "all" && !props.digestStreams
          ? <span class="mobile-stream">{streams().find((stream) => stream.slug === props.activeStream)?.name}</span> : null}
        <div
          data-mobile-nav-enhancement
          data-username={username()}
          data-streams={mobileData()}
          data-active-stream={props.activeStream ?? ""}
          data-active-href={props.activeHref}
          data-digest-streams={String(props.digestStreams ?? false)}
          data-reader-href={readerHref}
        />
        <details class="mobile-nav-fallback" data-enhancement-fallback>
          <summary>Menu</summary>
          <nav aria-label="Mobile navigation">
            {mobileLinks}
          </nav>
        </details>
      </header>

      <main id="main-content" class="app-main" tabindex="-1">
        {props.children}
      </main>
      {props.detail && <aside class="app-detail" aria-label="Context and provenance">{props.detail}</aside>}
    </div>
  );
}

export function streamLinks(streams: StreamLink[], activeStream?: string, digest = false) {
  return streams.map((stream, index) => {
    const href = digest ? "/digests" : `/stream/${stream.slug}`;
    return <li><a data-stream-color={stream.slug} href={href} aria-current={stream.slug === activeStream ? "page" : undefined}>
      <span aria-hidden="true" class="stream-dot" data-stream-slot={String(index % 5)} />
      {stream.name}
    </a></li>;
  });
}

export { accountLinks, primaryLinks };
