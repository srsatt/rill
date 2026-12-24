import { hydrate } from "solid-js/web";
import { ModernFeed } from "./pages/ModernFeed";
import { Story } from "./pages/Story";
import { Library } from "./pages/Library";
import { readHydrationState } from "./shared/hydration";
import { initializeTheme } from "./theme";
import type { AdminPageModel, DigestsPageModel, FeedPageModel, LibraryPageModel, ReaderSettingsPageModel, SourcesPageModel, StoryPageModel } from "../generated/render-contract";
import "highlight.js/styles/github-dark.css";
import "./app.css";
import { highlightCard } from "./enhancements/content-card";

initializeTheme();

if (document.querySelector('meta[name="rill-agentation"][content="enabled"]')) {
  void import("./agentation-dev").then(({ mountAgentation }) => mountAgentation());
}

const root = document.getElementById("rill-root");
if (!(root instanceof HTMLElement)) {
  throw new Error("missing Rill root");
}
const page = readHydrationState<AdminPageModel | DigestsPageModel | FeedPageModel | LibraryPageModel | ReaderSettingsPageModel | SourcesPageModel | StoryPageModel>();
const renderId = root.dataset.renderId;
if (!renderId) {
  throw new Error("missing render ID");
}
const activateEnhancements = () => {
  void import("./enhancements/modern").then((module) => module.activateModernEnhancements());
};
if (window.location.pathname === "/admin") {
  void Promise.all([import("./pages/Admin"), import("./admin-client")]).then(([pageModule, clientModule]) => {
    hydrate(() => <pageModule.Admin page={page as AdminPageModel} />, root, { renderId });
    activateEnhancements();
    clientModule.activateAdmin();
  });
} else if (window.location.pathname === "/digests" || window.location.pathname === "/settings/digests") {
  void Promise.all([import("./pages/Digests"), import("./digest-client")]).then(([pageModule, clientModule]) => {
    hydrate(() => <pageModule.Digests page={page as DigestsPageModel} />, root, { renderId });
    activateEnhancements();
    clientModule.activateDigests();
  });
} else if (window.location.pathname === "/sources") {
  void Promise.all([import("./pages/Sources"), import("./source-client")]).then(([pageModule, clientModule]) => {
    hydrate(() => <pageModule.Sources page={page as SourcesPageModel} />, root, { renderId });
    activateEnhancements();
    clientModule.activateSources();
  });
} else if (window.location.pathname.startsWith("/settings/readers")) {
  void Promise.all([import("./pages/ReaderSettings"), import("./settings-client"), import("./source-client")]).then(([pageModule, clientModule, sourceModule]) => {
    hydrate(() => <pageModule.ReaderSettings page={page as ReaderSettingsPageModel} csrfToken={csrfToken()} />, root, { renderId });
    activateEnhancements();
    clientModule.activateUserSettings();
    sourceModule.activateSources();
  });
} else {
  hydrate(
    () => window.location.pathname.startsWith("/story/")
      ? <Story page={page as StoryPageModel} />
      : ["/search", "/favorites", "/history"].includes(window.location.pathname)
        ? <Library page={page as LibraryPageModel} />
        : <ModernFeed page={page as FeedPageModel} />,
    root,
    { renderId },
  );
  activateEnhancements();
  void highlightCard(document);
}

function csrfToken(): string {
  return document.cookie
    .split(";")
    .map((part) => part.trim().split("="))
    .find(([name]) => name === "rill_csrf")?.[1] ?? "";
}
