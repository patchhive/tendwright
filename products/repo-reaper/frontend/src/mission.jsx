// Mission control and Dry Stalk: one run, from its scope to its evidence. Both show the same
// things, but only a mission may write, so a dry run never looks like one.
import { useEffect, useState } from "react";
import { Crosshair, Play, SlidersHorizontal, Square } from "lucide-react";
import { CopyButton, Facts, Hero, Panel, PanelHead, RelatedWork, State } from "@patchhivehq/ui";
import { Log } from "./log.jsx";
import { Pipeline } from "./pipeline.jsx";
import { Queue } from "./queue.jsx";
import { evidenceMarkdown } from "./reports.js";
import { budgetOf, scopeProblem, toRequest, whereLabel } from "./scope.js";
import { LaunchDialog, ScopeDialog } from "./scope-dialogs.jsx";
import { NextPanel, RunningPanel } from "./scope-panels.jsx";
import { ScoutReport } from "./scout-report.jsx";
import { NO_RUN, fromSaved, issueKey, subjectsOf } from "./stream.js";
import { Summary } from "./summary.jsx";
import { ROLES, phaseLabel, plural, when } from "./words.js";

/** The run to show: the live one, the one that was opened, or else the newest saved one. */
function useShownRun({ dry, missions, opened, reaper, runs }) {
  const { call, setError } = reaper;
  const live = missions.current(dry);
  const newest = runs.find((run) => run.dry_run === dry && run.status !== "running")?.id || "";
  const isOpened = Boolean(opened && opened.dry_run === dry && !live.running);
  const liveCounts = live.running || (live.phase === "error" && !live.runId) || (live.done && live.runId === newest);
  const wanted = isOpened || liveCounts ? "" : newest;
  const [saved, setSaved] = useState(null);
  useEffect(() => {
    if (!wanted) return undefined;
    let over = false;
    call(`history/${encodeURIComponent(wanted)}`).then((run) => { if (!over) setSaved(run); }).catch((failure) => { if (!over) setError(failure.message); });
    return () => { over = true; };
  }, [call, setError, wanted]);
  if (isOpened) return { isOpened, run: fromSaved(opened) };
  if (liveCounts) return { run: live };
  return { run: wanted && saved?.id === wanted ? fromSaved(saved) : NO_RUN };
}

/** How many more calls GitHub answers in this hour. Asking does not count as one. */
function useGitHubCalls(call, running) {
  const [calls, setCalls] = useState(null);
  useEffect(() => {
    let over = false;
    const look = () => {
      if (document.hidden) return;
      call("github/rate-limit").then((answer) => { if (!over) setCalls(answer.remaining >= 0 ? answer : null); }).catch(() => { if (!over) setCalls(null); });
    };
    look();
    const timer = window.setInterval(look, running ? 30_000 : 120_000);
    return () => { over = true; window.clearInterval(timer); };
  }, [call, running]);
  return calls;
}

function blockers({ agents, busy, dry, health, run, scope }) {
  const list = [];
  const has = (role) => agents?.some((agent) => agent.role === role);
  const missing = agents ? ROLES.filter((role) => !has(role.id) && (!dry || role.id === "scout")) : [];
  if (missing.length) list.push({ text: `The squad has no ${missing.map((role) => role.name).join(", ")}.`, go: "squad", action: "Open Squad" });
  const problem = scopeProblem(scope);
  if (problem) list.push({ text: problem, edit: true, action: "Edit scope" });
  if (health && !health.github_ready) list.push({ text: "GitHub access is not verified.", go: "checks", action: "Open Checks" });
  if (busy && !run.running) list.push({ text: "Another run is going on. RepoReaper does one at a time.", go: dry ? "mission" : "dry", action: "Show it" });
  return list;
}

export default function Mission({ dry, editing, go, icon, missions, onDryCopy, onEdit, onScope, openRun, opened, reaper, runs, scope }) {
  const { agents, config, health, setError } = reaper;
  const { isOpened, run } = useShownRun({ dry, missions, opened, reaper, runs });
  const [launching, setLaunching] = useState(false);
  const [pickedKey, setPickedKey] = useState("");
  const picked = run.issues.find((issue) => issueKey(issue) === pickedKey);
  const calls = useGitHubCalls(reaper.call, run.running);
  const problems = blockers({ agents, busy: missions.busy, dry, health, run, scope });
  // GitHub that is not verified is a warning. The server checks for itself and decides.
  const blocked = !agents || missions.busy || problems.some((problem) => problem.go !== "checks");
  const ready = run.issues.filter((issue) => ["eligible", "queued", "fixed"].includes(issue.status)).length;
  const budget = budgetOf(scope, config?.COST_BUDGET_USD);
  const where = run.running ? run.where || "Starting" : whereLabel(scope);

  function start() {
    setLaunching(false);
    openRun("");
    missions.start(dry, toRequest(scope, dry), { budget, where: whereLabel(scope) });
  }

  const counts = run.issues.length ? `${plural(run.issues.length, "issue")}${dry ? `, ${ready} ready` : `, ${run.issues.filter((issue) => issue.status === "fixed").length} fixed`}` : "";
  return (
    <>
      <Hero
        actions={run.running
          ? <button className="comb-button" data-danger disabled={run.stopping || !run.runId} onClick={() => missions.stop(dry, run.runId)} type="button"><Square aria-hidden="true" size={14} />{run.stopping ? "Stopping…" : dry ? "Stop Dry Stalk" : "Stop mission"}</button>
          : <>
            {dry
              ? <button className="comb-button reaper-dry-run" disabled={blocked} onClick={start} type="button"><Crosshair aria-hidden="true" size={15} />Run Dry Stalk</button>
              : <button className="comb-button" data-main onClick={() => setLaunching(true)} type="button"><Play aria-hidden="true" size={15} />Review launch</button>}
            {dry ? null : <button className="comb-button" onClick={onDryCopy} type="button"><Crosshair aria-hidden="true" size={15} />Dry Stalk</button>}
            <button className="comb-button" onClick={() => onEdit(true)} type="button"><SlidersHorizontal aria-hidden="true" size={15} />Edit scope</button>
          </>}
        icon={dry ? Crosshair : icon}
        label={<>RepoReaper / {dry ? "Dry Stalk" : "Mission"} <State tone={run.running ? "run" : "neutral"}>{run.stopping ? "Stopping" : run.running ? phaseLabel(run.phase) : dry ? "Nothing is written" : "Ready to plan"}</State></>}
        title={where}
      >
        <span aria-live="polite">{run.stopping
          ? "The run ends after the step it is in. A pull request that is being opened still opens, and is recorded."
          : run.running
            ? [`${phaseLabel(run.phase)}.`, counts && `${counts}.`].filter(Boolean).join(" ")
            : dry ? `${scope.language} / ${scope.labels}. Finds and scores issues. It never changes a repository.` : `${scope.language} / ${scope.labels}. Finds issues, fixes them, and opens pull requests within this scope.`}</span>
      </Hero>

      {problems.length && !run.running ? <div className="comb-notice reaper-blockers" data-tone="warn" role="status">{problems.map((problem) => <p key={problem.text}><span>{problem.text}</span><button className="comb-button" data-small onClick={() => (problem.edit ? onEdit(true) : go(problem.go))} type="button">{problem.action}</button></p>)}</div> : null}
      {isOpened ? <div className="comb-notice reaper-error" data-tone="neutral" role="status"><span>This is a saved run from {when(run.saved.started_at)}.</span><button className="comb-button" data-small onClick={() => openRun("")} type="button">Show the newest</button></div> : null}

      <Pipeline agents={agents} dry={dry} run={run} />
      {run.done || (run.saved && !run.running) ? <><Summary dry={dry} run={run} /><RelatedWork about={subjectsOf(run.issues)} product="repo-reaper" /></> : null}

      <div className="comb-split reaper-board">
        <div className="comb-stack">
          <Queue dry={dry} onPick={(issue) => setPickedKey(issue && issueKey(issue) !== pickedKey ? issueKey(issue) : "")} picked={picked} run={run} title={run.saved && !run.running ? `${dry ? "Issues" : "Attempts"} of the newest run` : "Candidate queue"} note={run.saved && !run.running ? `${run.where}, ${when(run.saved.started_at)}` : ""} opened={isOpened} />
          {run.report ? <Panel><PanelHead note={run.where} title="Scout report" /><ScoutReport report={run.report} /></Panel> : null}
          <Log onShowAll={() => setPickedKey("")} picked={picked} run={run} />
        </div>
        <div className="comb-stack">
          {run.running ? <RunningPanel dry={dry} run={run} /> : null}
          <NextPanel budget={budget} dry={dry} onEdit={() => onEdit(true)} running={run.running} scope={scope} />
          <Panel>
            <PanelHead title="GitHub"><State tone={dry ? "good" : health?.github_ready ? "warn" : "neutral"}>{dry ? "Writes off" : health?.github_ready ? "Writes on launch" : "Not verified"}</State></PanelHead>
            <p className="comb-fine">{dry ? "A dry run reads issues and has the Scout score them. It makes no branch, no comment and no pull request." : "A mission may fork, push a branch and open a pull request, but only after every check passes: repository lists, existing pull requests, tests, review and the pull request limit."}</p>
            <Facts facts={[["Calls left this hour", calls ? `${calls.remaining} of ${calls.limit}` : null], calls?.reset_at ? ["Full again", resetTime(calls.reset_at)] : null]} />
            <div className="comb-actions reaper-after"><CopyButton content={run.issues.length || run.lines.length ? evidenceMarkdown(run, dry) : ""} label="Copy evidence" onError={setError} />{run.runId && !run.running ? <button className="comb-button" data-small onClick={() => openRun(run.runId, "history")} type="button">Open in History</button> : null}</div>
          </Panel>
        </div>
      </div>

      {editing ? <ScopeDialog dry={dry} onClose={() => onEdit(false)} onSave={(next) => { onScope(next); onEdit(false); }} scope={scope} /> : null}
      {launching ? <LaunchDialog blocked={blocked} budget={budget} onClose={() => setLaunching(false)} onEdit={() => { setLaunching(false); onEdit(true); }} onLaunch={start} problems={problems} scope={scope} /> : null}
    </>
  );
}

function resetTime(value) {
  const date = new Date(typeof value === "number" || /^\d+$/.test(value) ? Number(value) * 1000 : value);
  return Number.isNaN(date.getTime()) ? null : date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}
