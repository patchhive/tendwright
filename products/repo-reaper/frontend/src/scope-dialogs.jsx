// Change what a run may do, and look at it once more before a mission starts.
import { useState } from "react";
import { Play } from "lucide-react";
import { Dialog, Facts, RunField } from "@patchhivehq/ui";
import { scopeFields, scopeProblem, toRequest, whereLabel } from "./scope.js";

export function ScopeFields({ dry, scope, setScope }) {
  return scopeFields(scope, dry).map((field) => <RunField field={field} form={scope} key={field.key} setForm={setScope} />);
}

export function ScopeDialog({ dry, onClose, onSave, scope }) {
  const [draft, setDraft] = useState(scope);
  const problem = scopeProblem(draft);
  return (
    <Dialog onClose={onClose} title={dry ? "Dry Stalk scope" : "Mission scope"}>
      <form onSubmit={(event) => { event.preventDefault(); if (!problem) onSave(draft); }}>
        <div className="comb-form"><ScopeFields dry={dry} scope={draft} setScope={setDraft} /></div>
        {problem ? <p className="comb-fine reaper-problem" role="status">{problem}</p> : null}
        <div className="comb-actions"><button className="comb-button" data-main disabled={Boolean(problem)} type="submit">Use this scope</button><button className="comb-button" onClick={onClose} type="button">Cancel</button></div>
      </form>
    </Dialog>
  );
}

export function LaunchDialog({ blocked, budget, onClose, onEdit, onLaunch, problems, scope }) {
  const request = toRequest(scope);
  const direct = request.target_selection_mode === "direct";
  return (
    <Dialog onClose={onClose} title="Launch this mission?">
      <Facts facts={[
        ["Where", whereLabel(scope)],
        direct ? null : ["Search", request.search_query || `${request.language}, at least ${request.min_stars} stars`],
        ["Language", request.language],
        ["Issue labels", request.labels.join(", ")],
        direct ? null : ["Repositories at most", request.max_repos],
        ["Issues at most", request.max_issues],
        ["Minimum fixability", `${request.min_fixability_score} / 100`],
        ["Fixes at the same time", request.concurrency],
        ["Retries", request.retry_count],
        ["AI budget", budget ? `$${budget.toFixed(2)}` : "No limit"],
      ]} />
      <div className="comb-notice" data-tone="warn">This mission may write to GitHub. It can fork, push a branch and open pull requests on its own, but only where the repository lists, the tests, the review, existing pull requests and the pull request limit allow it.{budget ? "" : " It has no AI budget, so nothing caps what it spends."}</div>
      {problems.length ? <ul className="comb-evidence">{problems.map((problem) => <li key={problem.text}>{problem.text}</li>)}</ul> : null}
      <div className="comb-actions"><button className="comb-button" data-main disabled={blocked} onClick={onLaunch} type="button"><Play aria-hidden="true" size={15} />Launch mission</button><button className="comb-button" onClick={onEdit} type="button">Edit scope</button></div>
    </Dialog>
  );
}
