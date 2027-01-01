// The run that goes on. Whoever started it, the server tells it from its start to every page
// that asks: to this one, to one that was reloaded, and to one that opens later.
import { useCallback, useEffect, useRef, useState } from "react";
import { API } from "./config.js";
import { NO_RUN, applyEvent, readEvents } from "./stream.js";

const LOOK_MS = 10_000;
const modeOf = (dry) => (dry ? "dry" : "mission");

export function useMissions(reaper) {
  const { call, fetcher, health, readHealth, refresh, setError } = reaper;
  const [live, setLive] = useState({ mission: NO_RUN, dry: NO_RUN });
  const streams = useRef(new Set());
  useEffect(() => {
    const open = streams.current;
    return () => { open.forEach((stream) => stream.abort()); open.clear(); };
  }, []);

  const change = useCallback((mode, next) => setLive((current) => ({ ...current, [mode]: next(current[mode]) })), []);

  /** Show a run from what the server tells about it, until it ends. */
  const listen = useCallback(async (mode, path, request, first) => {
    const stream = new AbortController();
    streams.current.add(stream);
    change(mode, () => ({ ...NO_RUN, phase: "starting", running: true, ...first }));
    try {
      const response = await fetcher(`${API}/${path}`, { ...request, signal: stream.signal });
      if (!response.ok || !response.body) {
        const answer = await response.json().catch(() => ({}));
        throw new Error(answer.error || answer.message || `The server answered ${response.status}.`);
      }
      const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
      for (let text = ""; ;) {
        const { done, value } = await reader.read();
        if (done) break;
        const { events, rest } = readEvents(text + value);
        text = rest;
        const failure = events.find(([name]) => name === "error")?.[1];
        if (failure) setError(failure.msg || failure.error || "The run did not start.");
        change(mode, (run) => events.reduce((next, [name, data]) => applyEvent(next, name, data), run));
      }
    } catch (failure) {
      if (stream.signal.aborted) return;
      setError(failure.message);
    }
    // Read first. If only the connection ended, the run is then followed again.
    await refresh();
    streams.current.delete(stream);
    if (!stream.signal.aborted) change(mode, (run) => ({ ...run, running: false, stopping: false }));
  }, [change, fetcher, refresh, setError]);

  function start(dry, request, about) {
    setError("");
    return listen(modeOf(dry), dry ? "dry-run" : "run", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(request) }, about);
  }

  const active = health?.active_run || null;
  const shown = [live.mission, live.dry].some((run) => run.running || (run.done && run.runId === active?.run_id));
  const missed = active && !shown ? active.run_id : "";
  const missedDry = Boolean(active?.dry_run);
  useEffect(() => {
    if (!missed || streams.current.size) return;
    const mode = modeOf(missedDry);
    listen(mode, `runs/${encodeURIComponent(missed)}/live`, {}, { runId: missed });
    // The events do not say where the run looks.
    call(`history/${encodeURIComponent(missed)}`).then((saved) => change(mode, (run) => (run.runId === missed ? { ...run, where: saved.target_repo || "Autonomous discovery" } : run))).catch(() => {});
  }, [call, change, listen, missed, missedDry]);

  useEffect(() => {
    const timer = window.setInterval(() => { if (!document.hidden) readHealth().catch(() => {}); }, LOOK_MS);
    return () => window.clearInterval(timer);
  }, [readHealth]);

  async function stop(dry, runId) {
    setError("");
    try {
      await call(`runs/${encodeURIComponent(runId)}/stop`, { method: "POST" });
      await readHealth();
    } catch (failure) {
      setError(failure.message);
    }
  }

  function current(dry) {
    const run = live[modeOf(dry)];
    return run.running ? { ...run, stopping: Boolean(active?.stopping && active.run_id === run.runId) } : run;
  }

  return { busy: live.mission.running || live.dry.running, current, start, stop };
}
