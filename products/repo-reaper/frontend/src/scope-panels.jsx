// Two sets of settings that must never be mixed up: what the run that is going on was started
// with, which nobody can change, and what the next one will get.
import { PanelHead, State } from "@patchhivehq/ui";
import { toRequest, whereLabel } from "./scope.js";
import { money } from "./words.js";

const limit = (budget) => (budget ? `$${budget.toFixed(2)}` : "No limit");

/** The settings of a request, as they are sent to the server and saved with a run. */
export function settingsList({ dry, request, where }) {
  const list = [["Where", where]];
  const add = (label, value, after = "") => { if (value !== undefined && value !== null) list.push([label, `${value}${after}`]); };
  if (request.target_issue) add("Only issue", `#${request.target_issue}`);
  else add("Issue limit", request.max_issues);
  if (where === "Autonomous discovery") add("Repository limit", request.max_repos);
  if (request.labels && !request.target_issue) add("Issue labels", request.labels.join(", "));
  add("Minimum fixability", request.min_fixability_score, " / 100");
  if (!dry) {
    add("Concurrent fixes", request.concurrency);
    add("Retries", request.retry_count);
  }
  return list;
}

export function Settings({ list }) {
  return <dl className="reaper-scope">{list.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>;
}

export function RunningPanel({ dry, run }) {
  return (
    <section className="comb-panel reaper-now">
      <PanelHead note="Locked until it ends." title={dry ? "This Dry Stalk" : "This mission"}><State tone="run">Running</State></PanelHead>
      {run.settings ? <Settings list={settingsList({ dry, request: run.settings, where: run.where })} /> : <p className="comb-fine">The server has not confirmed the settings yet.</p>}
      <div className="reaper-spend">
        <span>Spent so far</span><b>{run.cost === null ? "No cost yet" : money(run.cost)} / {limit(run.budget)}</b>
        {run.budget ? <progress aria-label="Spent of this run's budget" max={run.budget} value={Math.min(run.budget, run.cost || 0)} /> : null}
      </div>
    </section>
  );
}

export function NextPanel({ budget, dry, onEdit, running, scope }) {
  const name = dry ? "Dry Stalk" : "mission";
  return (
    <section className="comb-panel reaper-next" data-waiting={running || undefined}>
      <PanelHead note={running ? "Not used by this run." : "What the next launch will use."} title={`Next ${name}`}><button className="comb-button" data-small onClick={onEdit} type="button">Edit</button></PanelHead>
      <Settings list={[...settingsList({ dry, request: toRequest(scope, dry), where: whereLabel(scope) }), ["AI budget", limit(budget)]]} />
    </section>
  );
}
