const key = "rill-unread";

export function saveUnread(value: boolean) {
  try { localStorage.setItem(key, String(value)); } catch { /* Storage can be blocked. */ }
  // Mirror the preference so the server can render the correct first page.
  document.cookie = `${key}=${value}; Path=/; Max-Age=31536000; SameSite=Lax`;
}

export function readUnread() {
  const url = new URL(location.href);
  if (url.searchParams.has("unread")) {
    const value = url.searchParams.get("unread") === "true";
    saveUnread(value);
    url.searchParams.delete("unread");
    history.replaceState(history.state, "", url);
    return value;
  }
  try {
    const stored = localStorage.getItem(key);
    if (stored !== null) return stored === "true";
  } catch { /* Use the server preference. */ }
  return document.cookie.split("; ").includes(`${key}=true`);
}
