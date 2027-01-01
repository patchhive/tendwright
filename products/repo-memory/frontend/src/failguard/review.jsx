// The queue of candidates, and the desk where one becomes a lesson or is dismissed.
import { useState } from "react";
import { Dialog, Facts, ListControls, MoreList, Panel, PanelHead, RelatedWork, RunField, State, choices, plainText, pullOf, useSavedDashboardViews } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { plural } from "../memory.js";
import { Fields, LessonFields, Simulation, canSave } from "./form.jsx";
import { CANDIDATE_STATES, EMPTY_CANDIDATE, EMPTY_LESSON, candidateState, lessonBody, lessonScope, proposalKind, proposalText, reviewFrom, sourceChoices, sourceLabel, sourceOf, toLines, weightNote } from "./lessons.js";

const ORDERS = [{ value: "newest", label: "Newest first" }, { value: "confidence", label: "Highest weight" }, { value: "repo", label: "Repository" }];
const area = (key, label) => ({ key, label, type: "textarea", rows: 3 });

/** The AI's reading of a failure. It is a proposal, and it says so. */
function Proposal({ busy, candidate, onRetry }) {
  const { interpretation } = candidate;
  const kind = proposalKind(interpretation);
  return (
    <section className="proposal">
      <h3>The AI's proposal{kind ? <small>{kind}</small> : null}</h3>
      <p>{plainText(proposalText(interpretation))}</p>
      {interpretation?.status === "observed" ? <p className="comb-fine">{interpretation.provider} {interpretation.model} calls itself {interpretation.confidence}% sure. Only you can promote or dismiss.</p> : null}
      {candidate.status === "open" ? <button className="comb-button" data-small disabled={busy} onClick={onRetry} type="button">{interpretation?.status === "observed" ? "Ask the AI again" : "Ask the AI"}</button> : null}
    </section>
  );
}

function Report({ candidate }) {
  return (
    <>
      <p className="candidate-outcome">{plainText(candidate.outcome)}</p>
      <Facts facts={[["Repository", candidate.repo], ["Reported by", sourceLabel(candidate.source_type)], ["Seen", plural(candidate.occurrence_count || 1, "time")], ["Weight", `${Math.round(candidate.confidence || 0)} of 100`]]} />
      <p className="comb-fine comb-after">{weightNote(candidate)}</p>
      {/^https:\/\//.test(candidate.source_ref) ? <p className="comb-fine comb-after"><a href={candidate.source_ref} rel="noreferrer" target="_blank">{candidate.source_ref}</a></p> : candidate.source_ref ? <p className="comb-fine comb-after comb-path">{candidate.source_ref}</p> : null}
      {candidate.recurrence_of ? <p className="comb-notice" data-tone="warn">This came back after a lesson about it was promoted.</p> : null}
    </>
  );
}

function Desk({ apiBase, busy, candidate, fetcher, onClose, post }) {
  const [form, setForm] = useState(() => reviewFrom(candidate));
  const [reason, setReason] = useState({ reason: "" });
  const at = `candidates/${encodeURIComponent(candidate.id)}`;
  const state = candidateState(candidate);
  const head = <PanelHead note={candidate.repo} title={plainText(candidate.title)}><State tone={state.tone}>{state.label}</State><button className="comb-button" data-small onClick={onClose} type="button">Close</button></PanelHead>;
  if (candidate.status !== "open") {
    return (
      <Panel>
        {head}
        <Report candidate={candidate} />
        {candidate.resolution_note ? <p className="comb-notice">{candidate.status === "dismissed" ? "Reason: " : ""}{plainText(candidate.resolution_note)}</p> : null}
        <Proposal busy={busy} candidate={candidate} />
        {candidate.status === "dismissed" ? <div className="comb-actions comb-after"><button className="comb-button" data-main disabled={busy} onClick={() => post(`${at}/reopen`)} type="button">Reopen</button></div> : <p className="comb-fine comb-after">It is a lesson now. Its guardrail is under Guardrails.</p>}
      </Panel>
    );
  }
  async function retry() {
    const data = await post(`${at}/interpret`);
    if (data?.candidate) setForm(reviewFrom(data.candidate));
  }
  return (
    <Panel>
      {head}
      <Report candidate={candidate} />
      <Proposal busy={busy} candidate={candidate} onRetry={retry} />
      {/^trust-?gate/.test(candidate.source_type) ? <p className="comb-notice">TrustGate found this with a rule of its own and will find it again. Promote it only if the lesson adds something to that rule.</p> : null}
      <h3 className="desk-title">Write the lesson</h3>
      <LessonFields form={form} setForm={setForm} />
      <Simulation apiBase={apiBase} fetcher={fetcher} lesson={lessonScope(candidate.repo, candidate.id, form)} />
      <div className="decide">
        <button className="comb-button" data-main disabled={busy || !canSave(form)} onClick={() => post(`${at}/promote`, lessonBody(form), { leave: "guardrails" })} type="button">Promote to a guardrail</button>
        <RunField field={{ key: "reason", label: "Reason (optional)" }} form={reason} setForm={setReason} />
        <button className="comb-button" data-danger disabled={busy} onClick={() => post(`${at}/dismiss`, reason)} type="button">Dismiss</button>
      </div>
    </Panel>
  );
}

function Suggest({ busy, candidates, onClose, post, repo }) {
  const [form, setForm] = useState({ ...EMPTY_CANDIDATE, repo });
  const fields = [
    { key: "repo", label: "Repository", placeholder: "owner/repository" }, { key: "title", label: "What failed?" }, { key: "source_type", label: "Where it comes from", type: "select", options: sourceChoices(IN_TENDWRIGHT, candidates) },
    { key: "source_ref", label: "Link or number", placeholder: "Address of the pull request or run" }, area("outcome", "What went wrong"), area("lesson", "The lesson, if you know it"), area("prevention", "How to prevent it, if you know it"), area("affected_paths", "Files it is about, one on each line"), area("evidence", "Evidence, one on each line"),
  ];
  const save = async (event) => { event.preventDefault(); if (await post("candidates", { ...form, affected_paths: toLines(form.affected_paths), evidence: toLines(form.evidence) })) onClose(); };
  return <Dialog onClose={onClose} title="Report a failure"><p>It waits in the queue until someone reviews it. Nothing changes before that.</p><form onSubmit={save}><Fields fields={fields} form={form} setForm={setForm} /><button className="comb-button" data-main disabled={busy || !form.repo.trim() || !form.title.trim() || !form.outcome.trim()} type="submit">Add it to the queue</button></form></Dialog>;
}

function Capture({ apiBase, busy, fetcher, onClose, post, repo }) {
  const [form, setForm] = useState({ ...EMPTY_LESSON, repo });
  const save = async (event) => { event.preventDefault(); if (await post("lessons", lessonBody(form), { leave: "guardrails" })) onClose(); };
  return <Dialog onClose={onClose} title="Write a lesson yourself"><p>This skips the queue and makes a guardrail at once. Use it for a lesson that is already agreed.</p><form onSubmit={save}><Fields fields={[{ key: "repo", label: "Repository", placeholder: "owner/repository" }]} form={form} setForm={setForm} /><LessonFields form={form} setForm={setForm} /><Simulation apiBase={apiBase} fetcher={fetcher} lesson={lessonScope(form.repo.trim(), "", form)} /><button className="comb-button" data-main disabled={busy || !form.repo.trim() || !canSave(form)} type="submit">Save it as a guardrail</button></form></Dialog>;
}

export function Review({ apiBase, busy, candidates, chosen, fetcher, missing, onChoose, post, repo }) {
  const [query, setQuery] = useState("");
  const [window, setWindow] = useState("");
  const views = useSavedDashboardViews({ storageKey: "repo-memory.v3.failguard", defaultView: { status: "open", source: "all", sort: "newest" } });
  const { view } = views;
  const needle = query.trim().toLowerCase();
  const visible = candidates
    .filter((item) => (view.status === "all" || item.status === view.status) && (view.source === "all" || sourceOf(item) === view.source) && (!needle || [item.repo, item.title, item.outcome, item.lesson, item.source_ref].join(" ").toLowerCase().includes(needle)))
    .sort((left, right) => (view.sort === "confidence" ? (right.confidence || 0) - (left.confidence || 0) : view.sort === "repo" ? left.repo.localeCompare(right.repo) : new Date(right.updated_at) - new Date(left.updated_at)));
  const filters = [
    { key: "status", label: "State", value: view.status, options: [{ value: "all", label: "All" }, ...Object.entries(CANDIDATE_STATES).map(([value, item]) => ({ value, label: item.label }))] },
    { key: "source", label: "Reported by", value: view.source, options: choices(candidates.map(sourceOf), sourceLabel) },
  ];
  return (
    <>
      {missing ? <p className="comb-notice" data-tone="warn" role="status">The candidate in this link is not here any more. It may have been removed, or it belongs to another RepoMemory.</p> : null}
      <div className="review-desk" data-open={chosen ? "" : undefined}>
        <Panel>
          <PanelHead note={`${visible.length} of ${plural(candidates.length, "candidate")} shown`} title="Failures to review"><div className="comb-actions"><button className="comb-button" data-small onClick={() => setWindow("suggest")} type="button">Report a failure</button><button className="comb-button" data-small onClick={() => setWindow("capture")} type="button">Write a lesson</button></div></PanelHead>
          <ListControls filters={filters} onQuery={setQuery} onReset={() => { views.resetView(); setQuery(""); }} query={query} searchLabel="Search repository, failure, lesson…" sortOptions={ORDERS} views={views} />
          <MoreList empty={view.status === "open" && !needle ? "Nothing is awaiting review." : "No candidate matches this view."} first={8} items={visible} noun="candidates" renderItem={(item) => {
            const state = candidateState(item);
            return <button aria-pressed={item.id === chosen?.id} className="candidate" key={item.id} onClick={() => onChoose(item.id)} type="button"><span><b>{plainText(item.title)}</b><small>{[sourceLabel(item.source_type), item.repo, (item.occurrence_count || 1) > 1 && `seen ${item.occurrence_count} times`].filter(Boolean).join(", ")}</small></span><State tone={state.tone}>{state.label}</State></button>;
          }} resetKey={`${query}|${JSON.stringify(view)}`} />
        </Panel>
        {chosen ? <Desk apiBase={apiBase} busy={busy} candidate={chosen} fetcher={fetcher} key={`${chosen.id}-${chosen.status}`} onClose={() => onChoose("")} post={post} /> : null}
      </div>
      {chosen ? <RelatedWork about={pullOf(chosen.source_ref)} product="repo-memory" /> : null}
      {window === "suggest" ? <Suggest busy={busy} candidates={candidates} onClose={() => setWindow("")} post={post} repo={repo} /> : null}
      {window === "capture" ? <Capture apiBase={apiBase} busy={busy} fetcher={fetcher} onClose={() => setWindow("")} post={post} repo={repo} /> : null}
    </>
  );
}
