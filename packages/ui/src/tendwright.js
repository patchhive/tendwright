// What a page needs to know when it is part of Tendwright instead of a product that runs
// alone. The server keeps the session in a cookie that no script can read, so a page never
// holds the key.

/** Set when the page is built for Tendwright. A product's own build leaves it out. */
export const IN_TENDWRIGHT = import.meta.env?.VITE_TENDWRIGHT === "true";

/** The server ignores the session cookie without this. Another site cannot send it. */
export const SESSION_HEADERS = { "X-Tendwright-Session": "1" };

/** Fetch from Tendwright as the person who is signed in. */
export function tendwrightFetch(url, options = {}) {
  const headers = new Headers(options.headers);
  for (const name in SESSION_HEADERS) headers.set(name, SESSION_HEADERS[name]);
  if (options.body && !headers.has("Content-Type")) headers.set("Content-Type", "application/json");
  return fetch(url, { ...options, headers });
}

/** Fetch JSON, and fail with the server's own words when it refuses. */
export async function tendwrightJson(url, options) {
  const response = await tendwrightFetch(url, options);
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = new Error(data.message || data.error || `The server answered ${response.status}.`);
    // Only a server that limits requests says how long to wait, and it is running.
    error.waitSeconds = response.status === 429 ? Number(data.retry_after_seconds) || 60 : 0;
    throw error;
  }
  return data;
}

/**
 * Who may use this page now: `signed-in`, `signed-out`, or `new` when nobody has made
 * Tendwright's key yet. Fails when the server does not answer.
 */
export async function readSession() {
  const status = await tendwrightJson("/api/auth/status");
  if (status.signed_in) return { state: "signed-in" };
  if (!status.bootstrap_required) return { state: "signed-out" };
  return { state: "new", setupCodeRequired: Boolean(status.setup_code_required) };
}

export function signIn(key) {
  return tendwrightJson("/api/auth/login", { method: "POST", body: JSON.stringify({ api_key: key.trim() }) });
}

/** Make Tendwright's first key. It is shown once, and this browser is signed in with it. */
export async function createKey(setupCode = "") {
  const headers = setupCode.trim() ? { "X-PatchHive-Setup-Code": setupCode.trim() } : {};
  const { api_key: key } = await tendwrightJson("/api/auth/generate-key", { method: "POST", headers });
  return key;
}

export function signOut() {
  return tendwrightFetch("/api/auth/logout", { method: "POST" });
}

/** The front page, which signs people in and then returns them to where they were. */
export function signInAddress({ pathname, search, hash }) {
  const page = `${pathname}${search}${hash}`;
  return page === "/" ? "/" : `/?next=${encodeURIComponent(page)}`;
}

/** Where `next` points, if it is a page of this server. */
export function pageAfterSignIn(search, origin) {
  const next = new URLSearchParams(search).get("next");
  if (!next) return null;
  try {
    const url = new URL(next, origin);
    return url.origin === origin && url.pathname !== "/" ? `${url.pathname}${url.search}${url.hash}` : null;
  } catch {
    return null;
  }
}

let leaving = false;

/** Go and sign in, but only if the server agrees that nobody is signed in. */
export async function leaveIfSignedOut() {
  if (leaving) return;
  const { state } = await readSession().catch(() => ({ state: "unknown" }));
  if (leaving || state === "signed-in" || state === "unknown") return;
  leaving = true;
  window.location.assign(signInAddress(window.location));
}
