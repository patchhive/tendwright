// The fields of a lesson, and a try-out on changes that were reviewed before.
import { useState } from "react";
import { MoreList, RunField, readJson } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { plural } from "../memory.js";
import { changeEffect, guardNote, notReplayed, ownFailure, toLines } from "./lessons.js";

const area = (key, label, rows = 3, help, placeholder) => ({ key, label, rows, help, placeholder, type: "textarea" });
const LESSON = [
  { key: "title", label: "Title" }, area("outcome", "What went wrong"), area("lesson", "The lesson"), area("prevention", "How to prevent it", 3, "Agents are told this, word for word."),
  area("affected_paths", "Files it is about, one on each line", 3, "The lesson applies only to changes of these files."), area("evidence", "Evidence, one on each line", 2),
];
const GUARD = [
  { key: "guard_path", label: "Test file", placeholder: "backend/tests/webhook.rs" }, { key: "guard_check", label: "GitHub check that runs it", placeholder: "The name that GitHub shows" },
  area("guard_text", "The whole test, copied from the file", 5, "", "With the lines right above it, such as #[test]"),
];
const WHOLE = { key: "whole_repo", label: "No files are named. Apply this lesson to every change in the repository", type: "checkbox" };
const STANDING = [{ key: "disposition", label: "How strict", type: "select", options: [{ value: "policy", label: "A rule" }, { value: "signal", label: "A hint" }] }, { key: "pinned", label: "Pin it, so that it always comes first", type: "checkbox" }];

export function Fields({ fields, form, setForm }) {
  return <div className="comb-form">{fields.map((field) => <RunField field={field} form={form} key={field.key} setForm={setForm} />)}</div>;
}

export function GuardFields({ form, setForm }) {
  return (
    <fieldset className="guard-fields">
      <legend>The test that guards it, if there is one</legend>
      <p className="comb-fine">{IN_TENDWRIGHT ? "TrustGate lets a change through while this test stays as it is, and MergeKeeper waits until its check has passed. Without a test, every change to these files gets a warning or is blocked." : "A change may pass while this test stays as it is and its check has passed. Without a test, the lesson applies to every change of these files."}</p>
      <Fields fields={GUARD} form={form} setForm={setForm} />
    </fieldset>
  );
}

/** A lesson without files needs a clear yes, because it then holds for everything. */
export const canSave = (form) => Boolean(form.title.trim() && form.outcome.trim() && form.lesson.trim() && form.prevention.trim() && (toLines(form.affected_paths).length || form.whole_repo));

export function LessonFields({ form, setForm }) {
  return (
    <>
      <Fields fields={[...LESSON, ...(toLines(form.affected_paths).length ? [] : [WHOLE])]} form={form} setForm={setForm} />
      <GuardFields form={form} setForm={setForm} />
      <Fields fields={STANDING} form={form} setForm={setForm} />
    </>
  );
}

const day = (value) => new Date(value).toLocaleDateString();

function Replay({ result }) {
  const { affected, changes, guarded, safe_affected: hit, safe_changes: safe } = result;
  const effect = guarded ? "no longer be within the rules" : result.severity === "block" ? "be blocked" : "get a warning";
  const note = guarded && guardNote(result);
  return (
    <>
      <div className="replay" role="img" aria-label={`${affected.length} of ${changes} changes`}>{Array.from({ length: Math.min(changes, 120) }, (_, index) => <i data-hit={index < affected.length || undefined} key={index} />)}</div>
      <h4>{guarded ? `${affected.length} of ${plural(changes, "change")} touched the test's file` : `It applies to ${affected.length} of ${plural(changes, "change")}`}</h4>
      <p>{hit ? safe === 1 ? `The one that was within the rules would ${effect}.` : `${hit === safe ? "All" : `${hit} of the`} ${safe} that were within the rules would ${effect}.` : safe === 1 ? `The one that was within the rules ${result.unsure ? "is not known to" : "would not"} change.` : safe ? `None of the ${safe} that were within the rules ${result.unsure ? "is known to" : "would"} change.` : "None of these changes was within the rules before."} {ownFailure(result)}</p>
      {note ? <p>{note}</p> : null}
      <p className="comb-fine">Reviewed {day(result.oldest)} to {day(result.newest)}.{result.older_left_out ? " Older reviews were left out." : ""}{result.unreadable ? ` ${result.unreadable} saved reviews could not be read.` : ""} {guarded ? "This looks for the test in the saved diffs. It does not run it." : "This compares files only. It cannot tell if a change already followed the lesson."}</p>
      {affected.length ? <MoreList first={4} items={affected} noun="changes" renderItem={(change) => <div className="replayed" key={change.review_id}><div>{change.url.startsWith("https://") ? <a href={change.url} rel="noreferrer" target="_blank">{change.title}</a> : <b>{change.title}</b>}<small>{[day(change.reviewed_at), change.reported && "reported this failure", change.matched_paths.join(", ")].filter(Boolean).join(", ")}</small></div><span>{changeEffect(change)}</span></div>} /> : null}
    </>
  );
}

/** Shows which reviewed changes a lesson would have applied to. Saves nothing. */
export function Simulation({ apiBase, fetcher, lesson }) {
  const [run, setRun] = useState(null);
  const [busy, setBusy] = useState(false);
  const body = JSON.stringify(lesson);
  const current = run?.body === body ? run.result : null;
  async function simulate() {
    setBusy(true);
    try {
      setRun({ body, result: await readJson(await fetcher(`${apiBase}/failguard/simulate`, { method: "POST", headers: { "Content-Type": "application/json" }, body })) });
    } catch (error) {
      setRun({ body, result: { status: "failed", message: error.message } });
    } finally { setBusy(false); }
  }
  return (
    <section className="simulation">
      <div><div><h3>Try it on earlier changes</h3><p className="comb-fine">{run && !current ? "You changed the lesson after the last try. Run it again." : "See which reviewed changes it would have applied to. Nothing is saved."}</p></div><button className="comb-button" data-small disabled={busy || !lesson.repo} onClick={simulate} type="button">{busy ? "Simulating…" : "Simulate"}</button></div>
      <div aria-live="polite">{!current ? null : current.status === "replayed" ? <Replay result={current} /> : <p>{notReplayed(current, IN_TENDWRIGHT)}</p>}</div>
    </section>
  );
}

