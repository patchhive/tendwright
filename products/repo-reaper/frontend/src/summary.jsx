// How a run ended: what came out of it, what it cost, and what FailGuard learned on the way.
import { OutsideLink, Panel, PanelHead, State } from "@patchhivehq/ui";
import { productAddress } from "@patchhivehq/ui/suite-products";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { Settings, settingsList } from "./scope-panels.jsx";
import { money, reasonLines, statusLabel, statusTone, when } from "./words.js";

const REVIEW = { open: ["Needs your review", "warn"], dismissed: ["Dismissed before", "neutral"], promoted: ["Already a guardrail", "good"] };

/** Where RepoMemory shows a lesson. A product that runs alone has no RepoMemory to open. */
export function lessonAddress(lesson) {
  const id = lesson.candidate_id ? `&candidate=${encodeURIComponent(lesson.candidate_id)}` : "";
  return `${productAddress("repo-memory")}?tab=failguard${id}`;
}

export function Lessons({ lessons }) {
  return (
    <ul className="reaper-lessons">
      {lessons.map((lesson, index) => {
        const [word, tone] = REVIEW[lesson.status] || ["Recorded", "neutral"];
        return (
          <li key={`${lesson.candidate_id}-${index}`}>
            <div><b>{lesson.title || "Lesson without a title"}</b><State tone={tone}>{word}</State></div>
            {lesson.lesson ? <p>{lesson.lesson}</p> : null}
            <p className="comb-fine">From {lesson.issue?.repo} #{lesson.issue?.number}. {lesson.message}</p>
            {IN_TENDWRIGHT ? <a className="comb-button" data-small href={lessonAddress(lesson)}>Inspect in RepoMemory</a> : null}
          </li>
        );
      })}
    </ul>
  );
}

export function Summary({ dry, run }) {
  const end = run.done || run.saved || {};
  const attempted = end.total_attempted ?? run.issues.length;
  const pulls = run.issues.filter((issue) => issue.prUrl);
  const ready = run.issues.filter((issue) => issue.status === "eligible").length;
  const numbers = dry
    ? [["Issues scored", attempted], ["Ready to fix", ready]]
    : [["Fixed", `${end.total_fixed ?? 0} of ${attempted}`], ["Pull requests", pulls.length], ["Lessons", run.lessons.length]];
  return (
    <Panel>
      <PanelHead note={[run.where, run.saved ? when(run.saved.finished_at || run.saved.started_at) : "", run.runId && `run ${run.runId}`].filter(Boolean).join(", ")} title={dry ? "Dry Stalk summary" : "Mission summary"}><State tone={statusTone(run.phase)}>{statusLabel(run.phase)}</State></PanelHead>
      <dl className="reaper-numbers">{[...numbers, ["Cost", money(run.cost)]].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
      {run.phase === "no_candidates" ? <p className="comb-fine">The search finished, and no issue matched the scope. Read what the Scout did before you widen it.</p> : null}
      {reasonLines(end.reason).map((line) => <p className="comb-fine" key={line}>{line}</p>)}
      {pulls.length ? <div className="comb-actions reaper-after">{pulls.map((issue) => <OutsideLink href={issue.prUrl} key={issue.prUrl}>{issue.repo} pull request #{issue.prNumber}</OutsideLink>)}</div> : null}
      {run.lessons.length ? <div className="reaper-learned"><h3>FailGuard lessons from this mission</h3><Lessons lessons={run.lessons} /></div> : null}
      {run.settings ? <details className="reaper-after"><summary>The settings that this run had</summary><Settings list={[...settingsList({ dry, request: run.settings, where: run.where }), ["AI budget", run.budget ? `$${run.budget.toFixed(2)}` : "No limit"]]} /></details> : null}
    </Panel>
  );
}
