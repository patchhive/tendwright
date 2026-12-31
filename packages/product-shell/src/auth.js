import { useEffect, useMemo, useState } from "react";
import {
  IN_TENDWRIGHT,
  leaveIfSignedOut,
  readSession,
  signIn,
  signOut,
  tendwrightFetch,
} from "@patchhivehq/ui/tendwright";

const apiFetcherCache = new Map();

async function fetchInTendwright(url, options) {
  const response = await tendwrightFetch(url, options);
  if (response.status === 401) leaveIfSignedOut();
  return response;
}

export function createApiFetcher(apiKey) {
  if (IN_TENDWRIGHT) return fetchInTendwright;
  const cacheKey = apiKey || "";
  if (!apiFetcherCache.has(cacheKey)) {
    apiFetcherCache.set(cacheKey, (url, opts = {}) =>
      fetch(url, {
        ...opts,
        headers: {
          ...(opts.headers || {}),
          ...(apiKey ? { "X-API-Key": apiKey } : {}),
        },
      }),
    );
  }
  return apiFetcherCache.get(cacheKey);
}

export function useApiFetcher(apiKey) {
  return useMemo(() => createApiFetcher(apiKey), [apiKey]);
}

function sessionStore() {
  if (typeof window === "undefined") return null;
  try {
    return window.sessionStorage;
  } catch {
    return null;
  }
}

function readStoredKey(storageKey) {
  return sessionStore()?.getItem(storageKey) || "";
}

function writeStoredKey(storageKey, value) {
  sessionStore()?.setItem(storageKey, value);
}

function clearStoredKey(storageKey) {
  sessionStore()?.removeItem(storageKey);
}

/** In Tendwright the front page signs people in, and every product shares that session. */
function useTendwrightAuth({ storageKey }) {
  const [checked, setChecked] = useState(false);
  const [authError, setAuthError] = useState("");

  useEffect(() => {
    // An earlier version kept this product's own key here.
    clearStoredKey(storageKey);
    readSession().then(
      ({ state }) => (state === "signed-in" ? setChecked(true) : leaveIfSignedOut()),
      ({ waitSeconds }) => {
        setAuthError(waitSeconds
          ? `Tendwright had too many requests in the last minute. Try again in ${waitSeconds} seconds.`
          : "Tendwright does not answer. Check that it is running, then try again.");
        setChecked(true);
      },
    );
  }, [storageKey]);

  const authenticate = async (key) => {
    await signIn(key);
    setAuthError("");
  };
  const logout = async () => {
    await signOut().catch(() => {});
    window.location.assign("/");
  };
  return {
    apiKey: "",
    authenticate,
    checked,
    needsAuth: Boolean(authError),
    login: authenticate,
    logout,
    authError,
    bootstrapRequired: false,
    setupCodeRequired: false,
    generateKey: () => Promise.reject(new Error("Tendwright's front page makes the key.")),
  };
}

/** Whether someone is signed in, for every product page. */
export const useApiKeyAuth = IN_TENDWRIGHT ? useTendwrightAuth : useProductKeyAuth;

function useProductKeyAuth({ apiBase, storageKey }) {
  const [apiKey, setApiKey] = useState(() => readStoredKey(storageKey));
  const [checked, setChecked] = useState(false);
  const [needsAuth, setNeedsAuth] = useState(false);
  const [authError, setAuthError] = useState("");
  const [bootstrapRequired, setBootstrapRequired] = useState(false);
  const [setupCodeRequired, setSetupCodeRequired] = useState(false);

  useEffect(() => {
    setChecked(false);
    setAuthError("");
    fetch(`${apiBase}/auth/status`)
      .then((res) => res.json())
      .then((data) => {
        if (!data.auth_enabled && !data.bootstrap_required) {
          setApiKey("");
          setNeedsAuth(false);
          setBootstrapRequired(false);
          setChecked(true);
          return;
        }

        if (data.bootstrap_required) {
          clearStoredKey(storageKey);
          setApiKey("");
          setNeedsAuth(true);
          setBootstrapRequired(true);
          setSetupCodeRequired(Boolean(data.setup_code_required));
          setChecked(true);
          return;
        }

        setBootstrapRequired(false);
        const stored = readStoredKey(storageKey);
        if (!stored) {
          setApiKey("");
          setNeedsAuth(true);
          setChecked(true);
          return;
        }

        fetch(`${apiBase}/auth/login`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ api_key: stored }),
        })
          .then((res) => {
            if (res.ok) {
              setApiKey(stored);
              setNeedsAuth(false);
              setAuthError("");
            } else {
              setApiKey("");
              setNeedsAuth(true);
              setAuthError("The backend rejected the stored API key. It remains saved so a corrected backend restart can verify it again.");
            }
            setChecked(true);
          })
          .catch(() => {
            setApiKey("");
            setNeedsAuth(true);
            setAuthError("Cannot verify the stored API key with the backend.");
            setChecked(true);
          });
      })
      .catch(() => {
        setApiKey("");
        setNeedsAuth(true);
        setBootstrapRequired(false);
        setAuthError("Cannot reach the backend.");
        setChecked(true);
      });
  }, [apiBase, storageKey]);

  const login = (key) => {
    writeStoredKey(storageKey, key);
    setApiKey(key);
    setNeedsAuth(false);
    setBootstrapRequired(false);
    setAuthError("");
  };

  const authenticate = async (key) => {
    const normalizedKey = key.trim();
    const res = await fetch(`${apiBase}/auth/login`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ api_key: normalizedKey }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new Error(data.error || data.message || "Invalid API key.");
    }
    login(normalizedKey);
    return data;
  };

  const logout = () => {
    clearStoredKey(storageKey);
    setApiKey("");
    setNeedsAuth(true);
    setAuthError("");
  };

  const generateKey = async ({ autoLogin = true, setupCode = "" } = {}) => {
    const res = await fetch(`${apiBase}/auth/generate-key`, {
      method: "POST",
      headers: setupCode ? { "X-PatchHive-Setup-Code": setupCode.trim() } : {},
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || !data.api_key) {
      throw new Error(data.error || "Could not generate an API key.");
    }
    if (autoLogin) {
      login(data.api_key);
    }
    return data.api_key;
  };

  return {
    apiKey,
    authenticate,
    checked,
    needsAuth,
    login,
    logout,
    authError,
    bootstrapRequired,
    setupCodeRequired,
    generateKey,
  };
}

async function fetchRuntimeJson(fetcher, url) {
  const res = await fetcher(url);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(data.error || data.message || `Request failed: ${res.status}`);
  }
  return data;
}

export function useProductRuntime({ apiBase, fetcher, ready }) {
  const [runtime, setRuntime] = useState({
    authStatus: null,
    capabilities: null,
    checks: [],
    error: "",
    health: null,
    latestRun: null,
    loading: false,
    runs: [],
  });

  const refresh = useMemo(() => async () => {
    if (!ready || !fetcher) {
      return;
    }

    setRuntime((current) => ({ ...current, error: "", loading: true }));
    const [health, checks, authStatus, capabilities, runs] = await Promise.allSettled([
      fetchRuntimeJson(fetcher, `${apiBase}/health`),
      fetchRuntimeJson(fetcher, `${apiBase}/startup/checks`),
      fetchRuntimeJson(fetcher, `${apiBase}/auth/status`),
      fetchRuntimeJson(fetcher, `${apiBase}/capabilities`),
      fetchRuntimeJson(fetcher, `${apiBase}/runs`),
    ]);

    const nextRuns = runs.status === "fulfilled" ? runs.value.runs || [] : [];
    setRuntime({
      authStatus: authStatus.status === "fulfilled" ? authStatus.value : null,
      capabilities: capabilities.status === "fulfilled" ? capabilities.value : null,
      checks: checks.status === "fulfilled" ? checks.value.checks || [] : [],
      error: health.status === "rejected" ? health.reason?.message || "Could not reach product backend." : "",
      health: health.status === "fulfilled" ? health.value : null,
      latestRun: nextRuns[0] || null,
      loading: false,
      runs: nextRuns,
    });
  }, [apiBase, fetcher, ready]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  return {
    ...runtime,
    refresh,
  };
}
