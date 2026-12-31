import { useState } from "react";
import { History } from "lucide-react";
import { ProgressiveList, V3_TEXT } from "@patchhivehq/ui";

const VERDICTS = { safe: "safe", warn: "warned", block: "blocked" };
const verdict = (value) => VERDICTS[value] || value;
const day = (value) => new Date(value).toLocaleDateString();
const changes = (count) => `${count} ${count === 1 ? "change" : "changes"}`;

function unavailable(result) {
  if (result.status === "trust_gate_not_connected") return "TrustGate is not connected, so there are no earlier changes to try this lesson on. Set PATCHHIVE_TRUST_GATE_URL to connect it.";
  if (result.status === "nothing_to_replay") return `TrustGate has no ${result.unreadable ? "readable " : ""}reviews for this repository yet. That does not mean the lesson has no effect.`;
  return result.message;
}

function ownFailure(result) {
  if (result.guarded && result.reported && !result.reported_caught) return "The failure it came from is among them. Only running the test can tell whether it would have been caught.";
  if (!result.reported) return "The change this failure came from is not among them.";
  if (result.reported_caught === result.reported) return "It would have caught the failure it came from.";
  return result.reported_caught ? `It would have caught this failure ${result.reported_caught} of ${result.reported} times.` : "It would not have caught the failure it came from. Check the affected paths.";
}

function changeEffect(change) {
  if (!change.after) return `Was ${verdict(change.before)}, unclear now`;
  return change.before === change.after ? `Already ${verdict(change.before)}` : `Was ${verdict(change.before)}, would be ${verdict(change.after)}`;
}

function guardNote(result) {
  const kept = result.guard_kept ? `${changes(result.guard_kept)} touched its files and kept the test, so the lesson lets ${result.guard_kept === 1 ? "it" : "them"} through.` : "";
  const unsure = result.unsure ? `${changes(result.unsure)} touched the test's file, and the saved diff does not show whether the test changed. TrustGate reads the file itself on a pull request.` : "";
  return [kept, unsure].filter(Boolean).join(" ");
}

function Replay({ result }) {
  const safeAffected = result.safe_affected;
  const effect = result.guarded ? "no longer be safe" : result.severity === "block" ? "be blocked" : "get a warning";
  return <div className="mt-4">
    <div className={`font-display text-[20px] ${V3_TEXT.strong}`}>{result.guarded ? `${result.affected.length} of ${changes(result.changes)} touched the test's file` : `Applies to ${result.affected.length} of ${changes(result.changes)}`}</div>
    <p className={`mt-2 text-[12px] leading-relaxed ${V3_TEXT.body}`}>{safeAffected ? `${safeAffected === result.safe_changes ? "All" : `${safeAffected} of the`} ${result.safe_changes} that TrustGate called safe would ${effect}.` : result.safe_changes ? `None of the ${result.safe_changes} that TrustGate called safe ${result.unsure ? "is known to" : "would"} change.` : "TrustGate called none of these changes safe."} {ownFailure(result)}</p>
    {result.guarded && guardNote(result) ? <p className={`mt-2 text-[12px] leading-relaxed ${V3_TEXT.body}`}>{guardNote(result)}</p> : null}
    <p className={`mt-2 text-[11px] leading-relaxed ${V3_TEXT.mute}`}>Reviewed {day(result.oldest)} to {day(result.newest)}.{result.older_left_out ? " Older reviews were left out." : ""}{result.unreadable ? ` ${result.unreadable} saved reviews could not be read.` : ""} {result.guarded ? "This looks for the test in the saved diffs. It does not run it." : "This compares files only. It cannot tell whether a change already followed the lesson."}</p>
    {result.affected.length ? <div className="mt-4"><ProgressiveList initialCount={5} itemLabel="changes" items={result.affected} renderItem={(change) => <article className="border-t border-current/10 py-3 text-[12px]" key={change.review_id}><div className="flex flex-col gap-1 sm:flex-row sm:justify-between sm:gap-4"><span className={`min-w-0 break-words ${V3_TEXT.strong}`}>{change.url.startsWith("https://") ? <a className="underline" href={change.url} rel="noreferrer" target="_blank">{change.title}</a> : change.title}{change.reported ? " · reported this failure" : ""}</span><span className={`shrink-0 ${V3_TEXT.body}`}>{changeEffect(change)}</span></div><div className={`mt-1 break-words text-[11px] ${V3_TEXT.mute}`}>{day(change.reviewed_at)}{change.matched_paths.length ? ` · ${change.matched_paths.join(", ")}` : ""}</div></article>} /></div> : null}
  </div>;
}

/** Shows which reviewed changes a lesson would have applied to. Saves nothing. */
export default function LessonSimulation({ apiBase, fetcher, lesson }) {
  const [run, setRun] = useState(null);
  const [busy, setBusy] = useState(false);
  const body = JSON.stringify(lesson);
  const current = run?.body === body ? run : null;

  async function simulate() {
    setBusy(true);
    try {
      const response = await fetcher(`${apiBase}/failguard/simulate`, { method: "POST", headers: { "Content-Type": "application/json" }, body });
      const data = await response.json().catch(() => ({}));
      setRun({ body, result: response.ok ? data : { status: "failed", message: data.error || "The simulation could not run." } });
    } catch (error) {
      setRun({ body, result: { status: "failed", message: error.message || "The simulation could not run." } });
    } finally { setBusy(false); }
  }

  return <div className="surface-inset mt-5 rounded-xl p-4">
    <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between"><div><div className={`text-[9px] uppercase tracking-[0.18em] ${V3_TEXT.mute}`}>Try it on earlier changes</div><p className={`mt-1 text-[12px] ${V3_TEXT.body}`}>{run && !current ? "The lesson has changed since the last simulation. Run it again." : "See which changes TrustGate already reviewed this lesson would have applied to. Nothing is saved."}</p></div><button className={`surface-inset inline-flex h-10 shrink-0 items-center justify-center gap-2 rounded-xl px-4 text-[11px] disabled:opacity-50 ${V3_TEXT.body}`} disabled={busy || !lesson.repo} onClick={simulate} type="button"><History size={12} /> {busy ? "Simulating" : "Simulate"}</button></div>
    <div aria-live="polite">{current ? current.result.status === "replayed" ? <Replay result={current.result} /> : <p className={`mt-4 text-[12px] leading-relaxed ${V3_TEXT.strong}`}>{unavailable(current.result)}</p> : null}</div>
  </div>;
}
