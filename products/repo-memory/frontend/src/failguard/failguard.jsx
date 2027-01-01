// FailGuard: a failure goes in, a person decides, and a lesson stands guard.
import { useCallback, useEffect, useState } from "react";
import { Panel, PanelHead, readJson } from "@patchhivehq/ui";
import { Guardrails } from "./guardrails.jsx";
import { failures, knownResults, matchedChanges, ofRepository } from "./lessons.js";
import { Failures, Results } from "./results.jsx";
import { Review } from "./review.jsx";

const fromAddress = (name) => new URLSearchParams(window.location.search).get(name) || "";
/** Keeps what is open in the address, so that a link to it works. */
function toAddress(name, value) {
  const url = new URL(window.location.href);
  if (value) url.searchParams.set(name, value);
  else url.searchParams.delete(name);
  window.history.replaceState({}, "", url);
}

/** The way of a failure, with what waits at each stop. Each stop opens its view. */
function Loop({ onView, stops, view }) {
  return (
    <nav aria-label="FailGuard" className="loop">
      {stops.map((stop) => <button aria-current={stop.id === view ? "true" : undefined} key={stop.id} onClick={() => onView(stop.id)} type="button"><small>{stop.label}</small><b>{stop.count}</b><span>{stop.note}</span></button>)}
    </nav>
  );
}

export function FailGuard({ apiBase, app, fetcher }) {
  const { refresh, setError } = app;
  const [link] = useState(() => fromAddress("candidate"));
  const [focus] = useState(() => fromAddress("guardrail"));
  const [chosen, setChosen] = useState(link);
  const [view, setView] = useState(focus && !link ? "guardrails" : "review");
  const [data, setData] = useState(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  const load = useCallback(async () => {
    const read = (path) => fetcher(`${apiBase}/failguard/${path}`).then(readJson);
    try {
      const [candidates, guardrails, matches, outcomes] = await Promise.all([
        read("candidates?status=all"), read("guardrails?status=all"),
        // The page still works without these two, and says which is missing.
        read("matches?limit=200").catch(() => null), read("outcomes").catch(() => null),
      ]);
      setData({ candidates: candidates.candidates || [], guardrails: guardrails.guardrails || [], matches: matches?.matches || null, outcomes });
      setFailed(false);
    } catch (error) { setFailed(true); setError(error.message); }
  }, [apiBase, fetcher, setError]);
  useEffect(() => { load(); }, [load]);
  useEffect(() => () => { toAddress("candidate", ""); toAddress("guardrail", ""); }, []);

  function choose(id) {
    setChosen(id);
    toAddress("candidate", id);
    if (id) setView("review");
  }

  /** Sends a decision. Gives the answer, or null when it did not work. */
  async function post(path, body, { leave } = {}) {
    setBusy(true);
    setMessage("");
    setError("");
    try {
      const answer = await readJson(await fetcher(`${apiBase}/failguard/${path}`, { method: "POST", ...(body ? { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) } : {}) }));
      await load();
      refresh(false);
      setMessage(answer.message || "Saved.");
      if (leave) { choose(""); setView(leave); }
      return answer;
    } catch (error) {
      setError(error.message);
      return null;
    } finally { setBusy(false); }
  }

  if (!data) return <Panel><PanelHead title="FailGuard" /><p className="comb-empty" role="status">{failed ? "FailGuard could not be read." : "Loading…"}</p></Panel>;
  const repo = app.repository;
  const candidates = ofRepository(data.candidates, repo);
  const guardrails = ofRepository(data.guardrails, repo);
  // A link opens its candidate whatever repository is chosen above.
  const picked = data.candidates.find((candidate) => candidate.id === chosen);
  const open = candidates.filter((candidate) => candidate.status === "open").length;
  const active = guardrails.filter((rail) => rail.status === "active").length;
  const counts = data.outcomes?.counts;
  const stops = [
    { id: "failures", label: "Failures", count: failures(candidates).length, note: "reported" },
    { id: "review", label: "Review", count: open, note: open === 1 ? "awaiting review" : "awaiting review" },
    { id: "guardrails", label: "Guardrails", count: active, note: `active, ${guardrails.length - active} retired` },
    { id: "results", label: "Results", count: counts ? matchedChanges(counts) : "?", note: counts ? `matched, ${knownResults(counts)} with a known result` : "could not be read" },
  ];
  return (
    <>
      <Loop onView={setView} stops={stops} view={view} />
      <div aria-live="polite">{message ? <p className="comb-notice" data-tone="good">{message}</p> : null}</div>
      {view === "failures" ? <Failures candidates={candidates} onChoose={choose} /> : null}
      {view === "review" ? <Review apiBase={apiBase} busy={busy} candidates={candidates} chosen={picked} fetcher={fetcher} missing={Boolean(chosen) && !picked} onChoose={choose} post={post} repo={repo || app.form.repo || ""} /> : null}
      {view === "guardrails" ? <Guardrails busy={busy} focus={focus} guardrails={guardrails} matches={data.matches} post={post} /> : null}
      {view === "results" ? <Results busy={busy} candidates={candidates} data={data.outcomes && { ...data.outcomes, outcomes: ofRepository(data.outcomes.outcomes || [], repo) }} post={post} repo={repo} /> : null}
      <p className="comb-fine comb-after">A failure changes nothing until a person promotes it. The AI may suggest words, but it cannot promote, dismiss or make a lesson wider. “Matched” means that a change touched a lesson's files. It does not mean that a failure was prevented.</p>
    </>
  );
}
