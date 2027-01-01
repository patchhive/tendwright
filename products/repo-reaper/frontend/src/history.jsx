// What RepoReaper has done: its runs, the patches it rejected, and how each agent did.
import { useState } from "react";
import { ArrowLeft } from "lucide-react";
import { CopyButton, EmptyNote, Facts, ListControls, MoreList, OutsideLink, Panel, PanelHead, PanelTabs, RelatedWork, Row, State, historyUnknown, inRepository, useSavedDashboardViews } from "@patchhivehq/ui";
import { runMarkdown } from "./reports.js";
import { ScoutReport } from "./scout-report.jsx";
import { fromSaved, liveIssue, savedLessons, subjectsOf, withQueueScores } from "./stream.js";
import { Lessons } from "./summary.jsx";
import { attemptStatus, money, phaseLabel, plural, reasonLabel, roleName, statusLabel, statusTone, when } from "./words.js";

const ORDER = [{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "cost", label: "Highest cost" }, { value: "attempts", label: "Most issues" }];
const KINDS = [{ value: "all", label: "All" }, { value: "write", label: "Missions" }, { value: "dry", label: "Dry Stalk" }];
const time = (value) => new Date(value || 0).getTime();

export function selectRuns(runs, { mode, query, sort, status }) {
  const wanted = query.trim().toLowerCase();
  const text = (run) => [run.id, statusLabel(run.status), run.target_repo, ...(run.attempts || []).flatMap((attempt) => [attempt.repo, attempt.issue_title, `#${attempt.issue_number}`, attempt.error_msg])].join(" ").toLowerCase();
  return runs
    .filter((run) => (mode === "all" || (mode === "dry") === run.dry_run) && (status === "all" || run.status === status) && (!wanted || text(run).includes(wanted)))
    .sort((left, right) => {
      if (sort === "oldest") return time(left.started_at) - time(right.started_at);
      if (sort === "cost") return right.total_cost_usd - left.total_cost_usd;
      if (sort === "attempts") return right.total_attempted - left.total_attempted;
      return time(right.started_at) - time(left.started_at);
    });
}

const outcome = (run) => (run.dry_run ? `${plural(run.total_attempted, "issue")} scored` : `${run.total_fixed} of ${run.total_attempted} fixed`);

export default function History({ go, openRun, opened, reaper, repository, runs }) {
  const [list, setList] = useState("runs");
  const unknown = historyUnknown(reaper.historyRead);
  if (opened) return <Dossier go={go} onClose={() => openRun("")} reaper={reaper} run={opened} />;
  const rejected = reaper.rejected?.filter((patch) => inRepository(patch.repo, repository));
  return (
    <Panel>
      <div className="reaper-tabs">
        <PanelTabs active={list} label="What to look at" onChange={setList} tabs={[{ id: "runs", label: "Runs", count: unknown ? null : runs.length }, { id: "rejected", label: "Rejected patches", count: rejected?.length ?? null }, { id: "agents", label: "Agent outcomes" }]} />
        <button className="comb-button" data-small disabled={reaper.loading} onClick={reaper.refresh} type="button">{reaper.loading ? "Refreshing…" : "Refresh"}</button>
      </div>
      {list === "runs" ? <Runs openRun={openRun} repository={repository} runs={runs} unknown={unknown} /> : null}
      {list === "rejected" ? <Rejected openRun={openRun} patches={rejected} /> : null}
      {list === "agents" ? <Agents outcomes={reaper.leaderboard} /> : null}
    </Panel>
  );
}

function Runs({ openRun, repository, runs, unknown }) {
  const views = useSavedDashboardViews({ storageKey: "repo-reaper.history", defaultView: { query: "", mode: "all", status: "all", sort: "newest" } });
  const { view } = views;
  const shown = selectRuns(runs, view);
  const statuses = [...new Set([...runs.map((run) => run.status), ...(view.status === "all" ? [] : [view.status])])];
  return (
    <>
      <ListControls
        filters={[{ key: "mode", label: "Kind", value: view.mode, options: KINDS }, { key: "status", label: "Status", value: view.status, options: [{ value: "all", label: "All" }, ...statuses.map((status) => ({ value: status, label: statusLabel(status) }))] }]}
        onQuery={(value) => views.updateView("query", value)}
        onReset={views.resetView}
        query={view.query}
        searchLabel="Search the runs"
        sortOptions={ORDER}
        views={views}
      />
      <MoreList
        empty={unknown ? "The saved runs could not be read." : runs.length ? "No run matches this view." : repository ? `No run has to do with ${repository} yet.` : "RepoReaper has not run yet."}
        first={10}
        items={shown}
        noun="runs"
        renderItem={(run) => <Row detail={`${run.dry_run ? "Dry Stalk" : "Mission"}, ${when(run.started_at)}, ${outcome(run)}, ${run.status === "running" ? "cost not known yet" : money(run.total_cost_usd)}`} end={<State tone={statusTone(run.status)}>{statusLabel(run.status)}</State>} key={run.id} onClick={() => openRun(run.id)} title={run.target_repo || "Autonomous discovery"} />}
        resetKey={JSON.stringify(view)}
      />
    </>
  );
}

function Rejected({ openRun, patches }) {
  return <MoreList empty={patches ? "No rejected patch is saved." : "The rejected patches could not be read."} items={patches || []} noun="patches" renderItem={(patch) => <Row detail={<>{patch.repo} #{patch.issue_number}, {when(patch.created_at)}<br />{patch.smith_feedback || reasonLabel(patch.reason)}</>} end={<State tone="warn">{patch.confidence}% confident</State>} key={patch.id} onClick={() => openRun(patch.run_id)} title={patch.issue_title} />} />;
}

function Agents({ outcomes }) {
  return <MoreList empty={outcomes ? "How each agent does appears here after the first mission." : "The outcomes could not be read."} first={10} items={outcomes || []} noun="agents" renderItem={(agent) => <Row detail={<>{roleName(agent.role)}, {agent.provider} / {agent.model}<br />{agent.total_fixed} fixed, {agent.total_skipped} skipped, {plural(agent.total_errors, "error")}, {money(agent.total_cost_usd)}</>} end={<State tone={agent.total_errors ? "warn" : "good"}>{agent.fix_rate}% fixed</State>} key={`${agent.agent_name}-${agent.role}-${agent.provider}-${agent.model}`} title={agent.agent_name} />} />;
}

function Dossier({ go, onClose, reaper, run }) {
  const issues = run.dry_stalk?.issues || [];
  const ended = run.status !== "running";
  const report = withQueueScores(run.dry_stalk?.report, issues.map(liveIssue));
  const lessons = savedLessons(run);
  return (
    <>
      <Panel>
        <PanelHead note={`${run.dry_run ? "Dry Stalk, nothing written" : "Mission"}, run ${run.id}`} title={run.target_repo || "Autonomous discovery"}><State tone={statusTone(run.status)}>{statusLabel(run.status)}</State></PanelHead>
        <Facts facts={[
          ...(run.dry_run ? [["Issues scored", run.total_attempted], ["Ready", issues.filter((issue) => issue.status === "eligible").length]] : [["Fixed", run.total_fixed], ["Attempted", run.total_attempted]]),
          ["Cost", ended ? money(run.total_cost_usd) : "Not known yet"],
          ["Started", when(run.started_at)],
          ["Finished", run.finished_at ? when(run.finished_at) : "Not yet"],
        ]} />
        <div className="comb-actions reaper-after">
          <button className="comb-button" data-small onClick={onClose} type="button"><ArrowLeft aria-hidden="true" size={14} />All runs</button>
          <button className="comb-button" data-small onClick={() => go(run.dry_run ? "dry" : "mission")} type="button">Show in {run.dry_run ? "Dry Stalk" : "Mission control"}</button>
          <CopyButton content={runMarkdown(run)} label="Copy as Markdown" onError={reaper.setError} />
        </div>
      </Panel>
      {report ? <Panel><PanelHead title="Scout report" /><ScoutReport report={report} /></Panel> : null}
      {lessons.length ? <Panel><PanelHead note="From patches that were rejected" title="FailGuard lessons" /><Lessons lessons={lessons} /></Panel> : null}
      {ended ? <RelatedWork about={subjectsOf(fromSaved(run).issues)} product="repo-reaper" /> : null}
      <div className="comb-split reaper-board">
        {run.dry_run
          ? <Panel><PanelHead note="What the Scout found and how it scored" title="Issues" /><MoreList empty="This run found no issue." items={issues} noun="issues" renderItem={(issue) => <Row detail={<>{issue.repo} #{issue.number}<br />{issue.eligibility_reason || issue.fixability_reason}</>} end={<State tone={statusTone(issue.status)}>{issue.fixability_score == null ? "No score" : `${issue.fixability_score} / 100`}</State>} href={issue.url} key={issue.id} rel="noreferrer" target="_blank" title={issue.title} />} /></Panel>
          : <Panel><PanelHead title="Attempts" /><MoreList empty={ended ? "This run tried to fix nothing." : "No attempt has started yet."} items={run.attempts || []} noun="attempts" renderItem={(attempt) => <Attempt attempt={attempt} key={attempt.id} />} /></Panel>}
        <Timeline events={run.events || []} key={run.id} />
      </div>
    </>
  );
}

function Attempt({ attempt }) {
  const agents = [attempt.reaper_agent, attempt.smith_agent, attempt.gatekeeper_agent].filter(Boolean).join(", ");
  const facts = [`${attempt.confidence}% confident`, money(attempt.cost_usd), attempt.duration_seconds ? `${Math.round(attempt.duration_seconds)} s` : ""].filter(Boolean).join(", ");
  return (
    <article className="reaper-attempt">
      <div><h3>{attempt.issue_title || `Issue #${attempt.issue_number}`}</h3><State tone={statusTone(attemptStatus(attempt))}>{statusLabel(attemptStatus(attempt))}</State></div>
      <p className="comb-fine">{attempt.repo} #{attempt.issue_number}. {facts}. {agents}</p>
      <p>{[reasonLabel(attempt.skip_reason), attempt.error_msg].filter(Boolean).join(" ") || (attempt.pr_url ? "A pull request was opened." : "No reason was saved.")}</p>
      <div className="comb-actions"><OutsideLink href={attempt.issue_url}>Issue</OutsideLink><OutsideLink href={attempt.pr_url}>Pull request #{attempt.pr_number}</OutsideLink></div>
      {attempt.patch_diff ? <details><summary>The patch</summary><pre className="comb-pre">{attempt.patch_diff}</pre></details> : null}
    </article>
  );
}

function Timeline({ events }) {
  const [step, setStep] = useState("all");
  const steps = [...new Set(events.map((event) => event.phase).filter(Boolean))];
  const shown = events.filter((event) => step === "all" || event.phase === step);
  return (
    <Panel>
      <PanelHead note="Every saved step, in order" title="Timeline">
        {steps.length > 1 ? <label className="comb-choice"><span>Step</span><select onChange={(event) => setStep(event.target.value)} value={step}><option value="all">All</option>{steps.map((each) => <option key={each} value={each}>{phaseLabel(each)}</option>)}</select></label> : null}
      </PanelHead>
      {shown.length ? <ol className="reaper-timeline">{shown.map((event, index) => <li data-tone={event.level === "error" ? "bad" : event.level === "warn" ? "warn" : undefined} key={event.id || index}><b>{event.message}</b><small>{[phaseLabel(event.phase), event.actor, new Date(event.created_at).toLocaleTimeString()].filter(Boolean).join(" · ")}</small></li>)}</ol> : <EmptyNote>This run has no saved steps.</EmptyNote>}
    </Panel>
  );
}
