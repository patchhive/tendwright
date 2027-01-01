// What RepoReaper's server knows, and the way to ask it for something.
import { useCallback, useEffect, useRef, useState } from "react";
import { NO_HISTORY_READ, historyReadFailed, historyWasRead } from "@patchhivehq/ui";
import { API } from "./config.js";

// Each resource, and where its answer is. Null means that it was never read.
const RESOURCES = {
  health: ["health", (data) => data],
  checks: ["startup/checks", (data) => data.checks || []],
  history: ["history", (data) => data.history || []],
  agents: ["agents", (data) => data.agents || []],
  config: ["config", (data) => data],
  rejected: ["rejected", (data) => data.rejected || []],
  prs: ["pr-tracking", (data) => data.prs || []],
  leaderboard: ["leaderboard", (data) => data.leaderboard || []],
  watchMode: ["watch-mode", (data) => Boolean(data.watch_mode)],
  presets: ["presets", (data) => data.presets || []],
  cooldowns: ["cooldowns", (data) => data.cooldowns || {}],
};
const NOTHING = Object.fromEntries(Object.keys(RESOURCES).map((name) => [name, null]));

/** Read an answer. Some refusals come with status 200 and say so in the answer. */
export async function readAnswer(response) {
  const data = await response.json().catch(() => ({}));
  if (response.ok && data.ok !== false && data.saved !== false) return data;
  // An error can be a bare code, such as rate_limited. The message then says it in words.
  const words = /\s/.test(data.error || "") ? data.error : data.message || data.error;
  const error = new Error(words || (response.ok ? "The server could not save this." : `The server answered ${response.status}.`));
  error.status = response.status;
  throw error;
}

export function useReaper({ fetcher, onSignedOut }) {
  const [known, setKnown] = useState(NOTHING);
  const [historyRead, setHistoryRead] = useState(NO_HISTORY_READ);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const signedOut = useRef(onSignedOut);
  useEffect(() => { signedOut.current = onSignedOut; }, [onSignedOut]);

  const call = useCallback(async (path, { body, method = body ? "POST" : "GET" } = {}) => {
    const options = body ? { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) } : { method };
    return readAnswer(await fetcher(`${API}/${path}`, options));
  }, [fetcher]);

  const refresh = useCallback(async () => {
    setLoading(true);
    const loads = await Promise.allSettled(Object.entries(RESOURCES).map(async ([name, [path, pick]]) => {
      const response = await fetcher(`${API}/${path}`);
      const value = pick(await readAnswer(response));
      if (name === "history") setHistoryRead(historyWasRead(response));
      return [name, value];
    }));
    // What could not be read stays as it was. An empty list would say that there is nothing.
    setKnown((current) => ({ ...current, ...Object.fromEntries(loads.filter((load) => load.value).map((load) => load.value)) }));
    if (loads[Object.keys(RESOURCES).indexOf("history")].reason) setHistoryRead(historyReadFailed);
    const failures = loads.filter((load) => load.reason).map((load) => load.reason);
    if (failures.some((failure) => failure.status === 401)) signedOut.current();
    else if (failures.length) setError(failures[0].message);
    setLoading(false);
  }, [fetcher]);
  useEffect(() => { refresh(); }, [refresh]);

  const readHealth = useCallback(async () => {
    const health = await call("health");
    setKnown((current) => ({ ...current, health }));
    return health;
  }, [call]);

  /** Do something, then read everything again. Gives the answer, or nothing when it failed. */
  const act = useCallback(async (path, options) => {
    setError("");
    try {
      const answer = await call(path, options);
      await refresh();
      return answer;
    } catch (failure) {
      setError(failure.message);
      return null;
    }
  }, [call, refresh]);

  return { ...known, act, apiBase: API, call, error, fetcher, historyRead, loading, readHealth, refresh, setError };
}
