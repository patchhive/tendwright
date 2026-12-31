// Single fetch wrapper for the control plane.
//
// Every protected suite route requires a signed-in operator, and attaching that at each
// call site is how one gets forgotten.
//
// Inside Tendwright the browser's session does it and no page holds the key. When this
// page and the server are at two addresses, the key stays in memory and goes to
// VITE_API_URL and nowhere else.

import { IN_TENDWRIGHT, leaveIfSignedOut, tendwrightFetch } from "@patchhivehq/ui/tendwright";

import { API, API_KEY_STORAGE } from "@/config";

let apiKey = "";

function clearLegacyStoredKey(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(API_KEY_STORAGE);
  } catch {
    // Storage can be unavailable by browser policy. The active key is memory-only.
  }
  try {
    window.sessionStorage.removeItem(API_KEY_STORAGE);
  } catch {
    // Best-effort cleanup of the short-lived storage used by earlier builds.
  }
}

export function readApiKey(): string {
  clearLegacyStoredKey();
  return apiKey;
}

export function storeApiKey(value: string): void {
  clearLegacyStoredKey();
  apiKey = value.trim();
}

export function clearApiKey(): void {
  apiKey = "";
  clearLegacyStoredKey();
}

/** Fetch a control-plane path as the signed-in operator. */
export async function apiFetch(path: string, init: RequestInit = {}): Promise<Response> {
  if (IN_TENDWRIGHT) {
    const response = await tendwrightFetch(`${API}${path}`, init);
    if (response.status === 401) leaveIfSignedOut();
    return response;
  }
  const headers = new Headers(init.headers);
  const key = readApiKey();
  if (key) headers.set("X-API-Key", key);
  if (init.body && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  return fetch(`${API}${path}`, { ...init, headers });
}

/** Fetch and parse JSON, throwing with the server's message when it fails. */
export async function apiJson<T>(path: string, init: RequestInit = {}): Promise<T> {
  const response = await apiFetch(path, init);
  if (!response.ok) {
    const payload = (await response.json().catch(() => null)) as { message?: string } | null;
    throw new Error(payload?.message ?? `HTTP ${response.status} from ${path}`);
  }
  return (await response.json()) as T;
}
