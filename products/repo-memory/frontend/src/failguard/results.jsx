import { useState } from "react";
import { EmptyNote, MoreList, Panel, PanelHead, State, plainText } from "@patchhivehq/ui";
import { plural } from "../memory.js";
import { CHANGE_RESULTS, DECIDED_BY, DECISIONS, STATES, candidateState, failures, matchedChanges, outcomeSummary, reviewWeeks } from "./lessons.js";

const day = (value) => new Date(value).toLocaleDateString(undefined, { month: "short", day: "numeric" });

/** Every kind of failure on one line of time, from the first report to the last. */
export function Failures({ candidates, onChoose }) {
  const list = failures(candidates);
  const start = Math.min(...list.map((item) => item.first));
  const span = Math.max(...list.map((item) => item.last)) - start;
  const at = (time) => (span ? ((time - start) / span) * 100 : 50);
  return (
    <Panel>
      <PanelHead note="Reports of the same problem count as one failure. The bar goes from the first report to the last." title="What keeps going wrong" />
      {list.length ? <><div className="failures">
        <MoreList first={12} items={list} noun="failures" renderItem={(item) => (
          <button data-tone={candidateState(item.candidate).tone} key={item.key} onClick={() => onChoose(item.candidate.id)} type="button">
            <span><b>{plainText(item.candidate.title)}</b><small>{candidateState(item.candidate).label}{item.returned ? ", came back after a lesson" : ""}</small></span>
            <i aria-hidden="true"><u style={{ left: `${at(item.first)}%`, right: `${100 - at(item.last)}%` }} /></i>
            <em>{item.count}{item.uncertain ? "?" : ""}<small>{day(item.first) === day(item.last) ? day(item.first) : `${day(item.first)} to ${day(item.last)}`}</small></em>
          </button>
        )} />
      </div>
      {list.some((item) => item.uncertain) ? <p className="comb-fine comb-after">A number with “?” was counted before December 31, 2026 and may be too high.</p> : null}</> : <EmptyNote>No failure was reported.</EmptyNote>}
    </Panel>
  );
}

function Outcome({ busy, outcome, post }) {
  const [form, setForm] = useState({ state: outcome.state, note: outcome.note });
  const state = STATES[outcome.state] || { label: outcome.state, tone: "neutral" };
  const missed = outcome.state === "missed";
  const title = outcome.change_title || outcome.change_ref || "A pasted diff";
  const facts = [CHANGE_RESULTS[outcome.change_result], !missed && !outcome.still_matches && "The latest commit no longer touches the lesson's files", outcome.matched_paths.join(", ")].filter(Boolean);
  return (
    <article className="outcome">
      <header><div>{outcome.change_ref.startsWith("https://") ? <a href={outcome.change_ref} rel="noreferrer" target="_blank">{title}</a> : <b>{title}</b>}<small>{[outcome.repo, outcome.lesson || "a removed lesson", DECIDED_BY[outcome.decided_by]].filter(Boolean).join(", ")}</small></div><State tone={state.tone}>{state.label}</State></header>
      {facts.length ? <p className="comb-fine">{facts.join(". ")}</p> : null}
      {missed ? <p>This failure came back in a change that the lesson did not match. Check the lesson's files.</p> : (
        <form className="comb-inline" onSubmit={(event) => { event.preventDefault(); post(`outcomes/${encodeURIComponent(outcome.id)}`, form); }}>
          <select aria-label="Result" className="comb-input" onChange={(event) => setForm({ ...form, state: event.target.value })} value={form.state}>{DECISIONS.map((item) => <option key={item.value} value={item.value}>{item.label}</option>)}</select>
          <input aria-label="Reason" className="comb-input" maxLength={500} onChange={(event) => setForm({ ...form, note: event.target.value })} placeholder="Reason, if you like" value={form.note} />
          <button className="comb-button" disabled={busy || (form.state === outcome.state && form.note === outcome.note)} type="submit">Save</button>
        </form>
      )}
    </article>
  );
}

function Weeks({ candidates }) {
  const weeks = reviewWeeks(candidates);
  const most = Math.max(1, ...weeks.map((week) => week.promoted + week.dismissed));
  return (
    <Panel>
      <PanelHead note="Work that was done. It does not show that lessons help" title="Reviews by week" />
      {weeks.length ? weeks.map((week) => <div className="week" key={week.week}><span>{day(week.week)}</span><i aria-hidden="true"><u data-tone="good" style={{ width: `${(week.promoted / most) * 100}%` }} /><u data-tone="neutral" style={{ width: `${(week.dismissed / most) * 100}%` }} /></i><small>{week.promoted} promoted, {week.dismissed} dismissed</small></div>) : <EmptyNote>Nothing was reviewed yet.</EmptyNote>}
    </Panel>
  );
}

export function Results({ busy, candidates, data, post, repo }) {
  if (!data) return <Panel><PanelHead title="What came of it" /><EmptyNote>The results could not be read.</EmptyNote></Panel>;
  const { counts = {}, outcomes = [] } = data;
  const matched = matchedChanges(counts);
  const states = Object.entries(STATES).filter(([state]) => state !== "missed" && counts[state]);
  const total = matched + (counts.missed || 0);
  return (
    <div className="comb-split">
      <Panel>
        <PanelHead note={`A match without a result does not count as a success.${repo ? ` The totals are for every repository, not only ${repo}.` : ""}`} title={outcomeSummary(counts)} />
        {matched ? <div className="tally" role="img" aria-label={states.map(([state, item]) => `${item.label}: ${counts[state]}`).join(", ")}>{states.map(([state, item]) => <i data-state={state} data-tone={item.tone} key={state} style={{ flexGrow: counts[state] }} />)}</div> : null}
        {states.length ? <p className="tally-key">{states.map(([state, item]) => <State key={state} tone={item.tone}>{item.label}: {counts[state]}</State>)}</p> : null}
        {counts.missed ? <p className="comb-notice" data-tone="bad">{plural(counts.missed, "failure")} came back without a match. The real number can be higher.</p> : null}
        <MoreList empty="No change has matched a lesson since results are recorded." first={6} items={outcomes} noun="changes" renderItem={(outcome) => <Outcome busy={busy} key={`${outcome.id}-${outcome.updated_at}`} outcome={outcome} post={post} />} />
        {total > outcomes.length ? <p className="comb-fine comb-after">These are the newest {outcomes.length}{repo ? ` for ${repo}` : ""}, of {total} in all.</p> : null}
      </Panel>
      <Weeks candidates={candidates} />
    </div>
  );
}
