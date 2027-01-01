// One work item from its finding to its outcome.
import { useCallback } from "react";
import { Facts, OutsideLink, State } from "@patchhivehq/ui";

import { aiCost, attemptCost, cameBack, collapse, entryLabel, fetchWorkHistory, type Attempt, type Decision } from "@/lib/work-history";
import { ReadNote, age, count, nameOf, useRead, when, words } from "./parts";

const TONES: Record<string, string> = { fixed: "good", succeeded: "good", recorded: "good", blocked: "warn", skipped: "warn", running: "run", error: "bad", failed: "bad" };

function DecisionLine({ decision: { kind, message, metadata, status } }: { decision: Decision }) {
  const review = metadata?.review_id;
  return (
    <li>
      <State tone={TONES[status] ?? "neutral"}>{kind.startsWith("failguard") ? "FailGuard" : kind.startsWith("trust_gate") || kind.startsWith("review") ? "release review" : "policy"}</State>
      <p>{message}</p>
      {review ? <p className="comb-fine">TrustGate said {metadata?.recommendation ?? "nothing"}, risk {metadata?.risk_score ?? "unknown"}. <a className="link" href={`/apps/trust-gate/?run=${encodeURIComponent(review)}`}>Open the review</a></p> : null}
      {metadata?.lessons?.length ? <p>{count(metadata.lessons.length, "FailGuard lesson")} matched: {metadata.lessons.join("; ")}</p> : null}
      {metadata?.candidate_id ? <a className="link" href={`/apps/repo-memory/?tab=failguard&candidate=${encodeURIComponent(metadata.candidate_id)}`}>Open the lesson</a> : null}
    </li>
  );
}

function Try({ attempt, product, run }: { attempt: Attempt; product: string; run: string }) {
  const reason = attempt.error_msg || (attempt.skip_reason ? words(attempt.skip_reason) : "");
  return (
    <li>
      <b>{nameOf(product)}, {when(attempt.started_at)}</b> <State tone={TONES[attempt.status] ?? "neutral"}>{words(attempt.status)}</State>
      {attempt.issue_number ? <p>Issue #{attempt.issue_number}{attempt.issue_title ? `, ${attempt.issue_title}` : ""}</p> : null}
      {reason ? <p>{reason}</p> : null}
      <p className="comb-fine">AI cost {attemptCost(attempt.cost_usd)}{attempt.confidence ? `, review confidence ${attempt.confidence}%` : ""}. <a className="link" href={`/apps/${product}/?run=${encodeURIComponent(run)}`}>Open the run</a></p>
      {attempt.decisions.length ? <ul className="comb-evidence">{attempt.decisions.map((decision, index) => <DecisionLine decision={decision} key={index} />)}</ul> : null}
    </li>
  );
}

export function WorkHistory({ id }: { id: string }) {
  const read = useRead(useCallback((signal: AbortSignal) => fetchWorkHistory(id, signal), [id]), 15_000);
  const data = read.data;
  if (!data) return <ReadNote of="The history" read={read} />;
  const entries = collapse(data.entries);
  const back = cameBack(data.entries);
  const tries = data.runs.flatMap((run) => run.attempts.map((attempt) => ({ attempt, run })));
  const unread = data.runs.filter((run) => run.problem);
  return (
    <>
      <ReadNote of="The history" read={read} />
      <Facts facts={[["AI cost", aiCost(data.ai)], ["Came back after its outcome", back === null ? "No outcome yet" : back ? "Yes, it was reported again" : "Not reported again so far"], ["Reverted later", "Not checked"]]} />
      <h3>Attempts</h3>
      {tries.length ? <ul className="comb-evidence">{tries.map(({ attempt, run }) => <Try attempt={attempt} key={attempt.id} product={run.product} run={run.run_id} />)}</ul> : unread.length ? null : <p className="comb-fine">No product has recorded an attempt at it.</p>}
      {unread.map((run) => <p className="comb-notice" data-tone="warn" key={run.run_id}>{nameOf(run.product)} could not say what run {run.run_id} did. {run.problem}</p>)}
      {data.runs_left_out ? <p className="comb-fine">{count(data.runs_left_out, "earlier run")} not shown.</p> : null}
      <h3>Timeline</h3>
      {data.older_left_out ? <p className="comb-fine">Older steps exist and are not shown.</p> : null}
      <ol className="comb-evidence">{entries.map((entry, index) => (
        <li key={index}>
          <b>{entryLabel(entry.kind)}{entry.times > 1 ? `, ${entry.times} times` : ""}</b>
          <p className="comb-fine"><time dateTime={entry.at} title={when(entry.at)}>{age(entry.at)}</time>{entry.product ? `, ${nameOf(entry.product)}` : ""}</p>
          {entry.detail && !entry.kind.startsWith("approval_") ? <p>{entry.kind === "review" || entry.kind === "comment" ? `@${entry.detail}` : words(entry.detail)}</p> : null}
          {entry.url ? <OutsideLink href={entry.url}>Open on GitHub</OutsideLink> : null}
        </li>
      ))}</ol>
    </>
  );
}
