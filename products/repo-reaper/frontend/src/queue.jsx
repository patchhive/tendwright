// The issues of a run, with their scores and what happened to them.
import { useState } from "react";
import { ChevronRight } from "lucide-react";
import { Dialog, EmptyNote, Facts, ListControls, MoreList, OutsideLink, Panel, PanelHead, State, useSavedDashboardViews } from "@patchhivehq/ui";
import { money, reasonLabel, statusLabel, statusTone } from "./words.js";

const ORDER = [{ value: "score", label: "Highest score" }, { value: "status", label: "Status" }, { value: "repo", label: "Repository" }];

export function selectIssues(issues, { query, sort, status }) {
  const wanted = query.trim().toLowerCase();
  return issues
    .filter((issue) => (status === "all" || issue.status === status) && (!wanted || [issue.title, issue.repo, `#${issue.number}`, issue.reason, issue.feedback, statusLabel(issue.status)].join(" ").toLowerCase().includes(wanted)))
    .sort((left, right) => {
      if (sort === "repo") return String(left.repo).localeCompare(String(right.repo));
      if (sort === "status") return statusLabel(left.status).localeCompare(statusLabel(right.status));
      return (right.score ?? -1) - (left.score ?? -1);
    });
}

function Score({ value }) {
  if (value == null) return <span className="reaper-score">No score</span>;
  const tone = value >= 80 ? "good" : value >= 50 ? "warn" : "bad";
  return <span className="reaper-score" data-tone={tone}><b>{value}</b><i aria-hidden="true"><i style={{ width: `${Math.min(100, Math.max(0, value))}%` }} /></i></span>;
}

export function Queue({ dry, note, opened, run, title }) {
  const views = useSavedDashboardViews({ storageKey: `repo-reaper.${dry ? "dry" : "mission"}.queue`, defaultView: { query: "", status: "all", sort: "score" } });
  const [openId, setOpenId] = useState(null);
  const { view } = views;
  const shown = selectIssues(run.issues, view);
  const chosen = run.issues.find((issue) => issue.id === openId);
  const statuses = [...new Set([...run.issues.map((issue) => issue.status), ...(view.status === "all" ? [] : [view.status])])];
  const heading = opened ? (dry ? "Issues of this run" : "Attempts of this run") : title;
  const empty = run.issues.length
    ? <><span>The search or the filter hides {run.issues.length === 1 ? "the issue" : `all ${run.issues.length} issues`}.</span><button className="comb-button" data-small onClick={views.resetView} type="button">Show all</button></>
    : run.running ? "No issue has been chosen yet." : run.runId ? "This run has no issues." : "Issues appear here when a run has found them.";
  return (
    <Panel>
      <PanelHead note={note || (run.issues.length ? `${shown.length} of ${run.issues.length} shown` : "")} title={heading} />
      <ListControls
        filters={[{ key: "status", label: "Status", value: view.status, options: [{ value: "all", label: "All" }, ...statuses.map((status) => ({ value: status, label: statusLabel(status) }))] }]}
        onQuery={(value) => views.updateView("query", value)}
        onReset={views.resetView}
        query={view.query}
        searchLabel="Search issues"
        sortOptions={ORDER}
        views={views}
      />
      {shown.length ? (
        <MoreList
          first={8}
          items={shown}
          more={40}
          noun="issues"
          renderItem={(issue) => (
            <button className="comb-row reaper-issue" key={issue.id} onClick={() => setOpenId(issue.id)} type="button">
              <span className="comb-row-text"><b>{issue.title}</b><small>{issue.repo} #{issue.number}{issue.prNumber ? `, pull request #${issue.prNumber}` : issue.reason ? `. ${reasonLabel(issue.reason)}` : ""}</small></span>
              <Score value={issue.score} />
              <State tone={statusTone(issue.status)}>{statusLabel(issue.status)}</State>
              <ChevronRight aria-hidden="true" size={16} />
            </button>
          )}
          resetKey={`${run.runId}|${JSON.stringify(view)}`}
        />
      ) : <EmptyNote>{empty}</EmptyNote>}
      {chosen ? <IssueDialog issue={chosen} onClose={() => setOpenId(null)} run={run} /> : null}
    </Panel>
  );
}

function IssueDialog({ issue, onClose, run }) {
  const attempt = run.saved?.attempts?.find((each) => each.id === issue.id);
  return (
    <Dialog onClose={onClose} title={issue.title}>
      <State tone={statusTone(issue.status)}>{statusLabel(issue.status)}{issue.draft ? ", as a draft" : ""}</State>
      {issue.reason ? <p>{reasonLabel(issue.reason)}</p> : null}
      {issue.why && issue.why !== issue.reason ? <p>The Scout: {issue.why}</p> : null}
      {issue.feedback && issue.feedback !== issue.reason ? <p>{issue.feedback}</p> : null}
      <Facts facts={[["Repository", issue.repo], ["Issue", `#${issue.number}`], issue.score == null ? null : ["Fixability", `${issue.score} / 100`], issue.confidence ? ["Review confidence", `${issue.confidence}%`] : null, attempt ? ["Cost", money(attempt.cost_usd)] : null]} />
      <div className="comb-actions"><OutsideLink href={issue.url}>Open the issue</OutsideLink>{issue.prUrl ? <OutsideLink href={issue.prUrl}>Open pull request #{issue.prNumber}</OutsideLink> : null}</div>
      {attempt?.patch_diff ? <details><summary>The patch</summary><pre className="comb-pre">{attempt.patch_diff}</pre></details> : null}
    </Dialog>
  );
}
