import { useEffect, useState } from "react";
import { ProgressiveList, V3_TEXT } from "@patchhivehq/ui";

const STATES = {
  matched: "No result yet",
  compliant: "Already followed it",
  intervention: "Needs a fix",
  corrected: "Fixed",
  abandoned: "Dropped",
  overridden: "Let through anyway",
  false_positive: "Lesson did not belong",
  missed: "Missed by the lesson",
};
const DECISIONS = Object.keys(STATES).filter((state) => state !== "missed");
const SOURCES = { person: "decided by a person", recheck: "from a later commit", pull_request: "from the pull request", report: "from a reported failure", check: "from the lesson's test" };
const RESULTS = { merged: "Merged", closed_unmerged: "Closed without merging" };
const plural = (count, one, many) => `${count} ${count === 1 ? one : many}`;

/** Changes a lesson matched. Misses are counted apart, because there was no match. */
export function matchedChanges(counts = {}) {
  return Object.entries(counts).reduce((total, [state, count]) => state === "missed" ? total : total + count, 0);
}

export function outcomeSummary(counts = {}) {
  const matched = matchedChanges(counts);
  const known = matched - (counts.matched || 0);
  if (!matched) return "No matched changes recorded yet.";
  return `${plural(matched, "change", "changes")} matched. ${known ? `${known} ${known === 1 ? "has" : "have"} a known result.` : "None has a known result yet."}`;
}

function Outcome({ outcome, onDecide }) {
  const [state, setState] = useState(outcome.state);
  const [note, setNote] = useState(outcome.note);
  const [saving, setSaving] = useState(false);
  const unchanged = state === outcome.state && note === outcome.note;
  const facts = [RESULTS[outcome.change_result], outcome.state !== "missed" && !outcome.still_matches ? "The latest commit no longer touches the lesson's files" : null, outcome.matched_paths.join(", ")].filter(Boolean);

  async function save() {
    setSaving(true);
    try { await onDecide(outcome.id, state, note); } finally { setSaving(false); }
  }

  return <article className="surface-inset rounded-xl p-4">
    <div className="flex flex-col gap-1 sm:flex-row sm:justify-between sm:gap-4"><div className={`min-w-0 break-words text-[13px] ${V3_TEXT.strong}`}>{outcome.change_ref.startsWith("https://") ? <a className="underline" href={outcome.change_ref} rel="noreferrer" target="_blank">{outcome.change_title || outcome.change_ref}</a> : outcome.change_title || "Pasted diff"}</div><div className={`shrink-0 text-[12px] ${V3_TEXT.strong}`}>{STATES[outcome.state] || outcome.state}</div></div>
    <div className={`mt-1 break-words text-[11px] ${V3_TEXT.mute}`}>{outcome.repo} · {outcome.lesson || "Removed lesson"}{SOURCES[outcome.decided_by] ? ` · ${SOURCES[outcome.decided_by]}` : ""}</div>
    {facts.length ? <div className={`mt-1 break-words text-[11px] ${V3_TEXT.mute}`}>{facts.join(" · ")}</div> : null}
    {outcome.state === "missed" ? <p className={`mt-2 text-[11px] ${V3_TEXT.body}`}>This failure came back in a change the lesson did not match. Check the lesson's affected paths.</p> : <div className="mt-3 flex flex-col gap-2 sm:flex-row">
      <select aria-label="Result" className={`surface-inset h-10 rounded-xl bg-transparent px-3 text-[12px] ${V3_TEXT.strong}`} onChange={(event) => setState(event.target.value)} value={state}>{DECISIONS.map((value) => <option key={value} value={value}>{STATES[value]}</option>)}</select>
      <input aria-label="Reason" className={`surface-inset h-10 min-w-0 shrink-0 rounded-xl sm:flex-1 bg-transparent px-3 text-[12px] ${V3_TEXT.strong}`} maxLength={500} onChange={(event) => setNote(event.target.value)} placeholder="Reason, optional" value={note} />
      <button className={`surface-inset h-10 rounded-xl px-4 text-[11px] disabled:opacity-40 ${V3_TEXT.body}`} disabled={saving || unchanged} onClick={save} type="button">{saving ? "Saving" : "Save result"}</button>
    </div>}
  </article>;
}

/** What happened to the changes that lessons matched. */
export default function OutcomePanel({ apiBase, fetcher, onChange, onError, version }) {
  const [data, setData] = useState(null);
  const [failed, setFailed] = useState(false);

  async function load() {
    try {
      const response = await fetcher(`${apiBase}/failguard/outcomes`);
      const body = await response.json().catch(() => ({}));
      if (!response.ok) throw new Error(body.error || "Could not load FailGuard results.");
      setData(body); setFailed(false);
    } catch (error) { setFailed(true); onError(error.message || "Could not load FailGuard results."); }
  }
  useEffect(() => { load(); }, [apiBase, fetcher, version]);

  async function decide(id, state, note) {
    try {
      const response = await fetcher(`${apiBase}/failguard/outcomes/${encodeURIComponent(id)}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ state, note }) });
      const body = await response.json().catch(() => ({}));
      if (!response.ok) throw new Error(body.error || "Could not save the result.");
      await load(); onChange();
    } catch (error) { onError(error.message || "Could not save the result."); }
  }

  const counts = data?.counts || {};
  const total = matchedChanges(counts) + (counts.missed || 0);
  const known = Object.keys(STATES).filter((state) => !["matched", "missed"].includes(state) && counts[state]);
  return <section className="surface p-5 sm:p-6"><div className={`text-[10px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>Results</div>
    <div className={`mt-1 font-display text-[24px] ${V3_TEXT.strong}`}>{data ? outcomeSummary(counts) : failed ? "Results could not be loaded." : "Loading results."}</div>
    {known.length ? <div className={`mt-3 text-[12px] ${V3_TEXT.body}`}>{known.map((state) => `${STATES[state]}: ${counts[state]}`).join(" · ")}</div> : null}
    {counts.missed ? <div className={`mt-2 text-[12px] ${V3_TEXT.body}`}>{plural(counts.missed, "repeated failure was", "repeated failures were")} missed by a lesson.</div> : null}
    <p className={`mt-2 text-[11px] leading-relaxed ${V3_TEXT.mute}`}>A match without a result does not count as a success. Matches from before results were recorded are not included.</p>
    {data?.outcomes.length ? <div className="mt-5"><ProgressiveList initialCount={5} itemLabel="changes" items={data.outcomes} renderItem={(outcome) => <Outcome key={`${outcome.id}-${outcome.updated_at}`} onDecide={decide} outcome={outcome} />} />{total > data.outcomes.length ? <p className={`mt-3 text-[11px] ${V3_TEXT.mute}`}>Showing the {data.outcomes.length} most recent of {total}.</p> : null}</div> : null}
  </section>;
}
