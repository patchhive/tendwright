// A run as the page knows it: from the live stream, or from what the server saved about it.
import { attemptStatus, plural, phaseLabel } from "./words.js";

/** The browser keeps this many live lines. The server keeps all of them with the run. */
export const LINE_LIMIT = 2000;

export const NO_RUN = { agents: {}, budget: 0, cost: null, done: null, dropped: 0, issues: [], lessons: [], lines: [], phase: "idle", report: null, runId: "", running: false, settings: null, stopping: false, where: "" };

/** The server says the time of a line in UTC, without the day. */
function localTime(utc) {
  const [hours, minutes, seconds] = String(utc || "").split(":").map(Number);
  return Number.isInteger(seconds) ? new Date(new Date().setUTCHours(hours, minutes, seconds)).toLocaleTimeString() : "";
}

/** The line says which issue it is about in another place. */
const withoutNumber = (text) => String(text || "").replace(/^\[#\d+\] /, "");

function addLine(run, { agent, issue, msg, role, ts, type }) {
  const lines = [...run.lines, { agent: agent || "RepoReaper", role, issue: issue ? String(issue.id) : "", text: withoutNumber(msg), at: localTime(ts), tone: type }];
  const extra = Math.max(0, lines.length - LINE_LIMIT);
  return { ...run, lines: lines.slice(extra), dropped: run.dropped + extra };
}

function changeIssue(run, id, change) {
  return { ...run, issues: run.issues.map((issue) => (String(issue.id) === String(id) ? { ...issue, ...change } : issue)) };
}

/** An issue of the live stream, in the same words as a saved attempt. */
export function liveIssue({ eligibility_reason: reason, fixability_reason: why, fixability_score: score, ...issue }) {
  return { id: issue.id, repo: issue.repo, number: issue.number, title: issue.title, url: issue.url, status: issue.status || "queued", score, why, reason: reason || why };
}

/** The run after one event of the stream. */
export function applyEvent(run, name, data) {
  switch (name) {
    case "run_started": return { ...run, runId: data.run_id, settings: data.settings || null, budget: data.settings?.cost_budget_usd ?? run.budget, where: run.where || whereOf(data.settings) };
    case "phase": return { ...run, phase: data.phase };
    case "issues": return { ...run, issues: (data.issues || []).map(liveIssue) };
    case "issue_assign": return changeIssue(run, data.id, { status: "assigned" });
    case "issue_confidence": return changeIssue(run, data.id, { confidence: data.confidence });
    case "issue_result": {
      const change = { status: attemptStatus({ skip_reason: data.reason, status: data.status }) };
      if (data.reason) change.reason = data.reason;
      if (data.feedback) change.feedback = data.feedback;
      if (data.confidence !== undefined) change.confidence = data.confidence;
      if (data.pr) Object.assign(change, { prUrl: data.pr.url, prNumber: data.pr.number, draft: data.pr.draft, reason: "" });
      // Nobody works on an issue that has its result.
      const agents = Object.fromEntries(Object.entries(run.agents).filter(([, work]) => !work.issue || String(work.issue.id) !== String(data.id)));
      return { ...changeIssue(run, data.id, change), agents };
    }
    // One agent can work on several issues at the same time.
    case "agent_status": return { ...run, agents: { ...run.agents, [`${data.agent_id}|${data.issue?.id ?? ""}`]: data } };
    case "failguard_lesson": return { ...run, lessons: [...run.lessons, data] };
    case "agent_log":
    case "log": return addLine(run, data);
    case "cost_update": return { ...run, cost: data.run_cost };
    case "dry_run_report": return { ...run, report: withQueueScores(data.report, run.issues) };
    case "error": return { ...addLine(run, { ...data, type: "error" }), phase: "error" };
    case "done": return { ...run, done: data, phase: data.status, cost: data.cost ?? run.cost, runId: data.run_id || run.runId, agents: {}, running: false, stopping: false };
    default: return run;
  }
}

/** Split what has arrived into whole events, and the rest that is still coming. */
export function readEvents(text) {
  const blocks = text.split("\n\n");
  const rest = blocks.pop();
  const events = [];
  for (const block of blocks) {
    const field = (name) => block.split("\n").find((line) => line.startsWith(name))?.slice(name.length).trim();
    const [name, data] = [field("event:"), field("data:")];
    if (name && data) events.push([name, JSON.parse(data)]);
  }
  return { events, rest };
}

function savedIssue(attempt) {
  return {
    id: attempt.id, repo: attempt.repo, number: attempt.issue_number, title: attempt.issue_title, url: attempt.issue_url,
    status: attemptStatus(attempt),
    reason: attempt.error_msg || attempt.skip_reason, confidence: attempt.confidence, prUrl: attempt.pr_url, prNumber: attempt.pr_number,
  };
}

const LESSON = "failguard.candidate";

/** What FailGuard learned from the patches that a saved run had rejected. */
export function savedLessons(saved) {
  return (saved.events || []).filter((event) => event.source === LESSON).map((event) => event.artifact?.metadata).filter(Boolean);
}

/** Where a run looks, from what it was started with. */
function whereOf(settings) {
  const named = settings?.target_selection_mode === "discovery" ? "" : settings?.target_repo || settings?.repo;
  return named || "Autonomous discovery";
}

/** A saved run. Of a mission, only the issues that it worked on are saved. */
export function fromSaved(saved) {
  const issues = saved.dry_run ? (saved.dry_stalk?.issues || []).map(liveIssue) : (saved.attempts || []).map(savedIssue);
  return {
    ...NO_RUN,
    cost: saved.total_cost_usd,
    issues,
    lessons: savedLessons(saved),
    budget: saved.settings?.cost_budget_usd || 0,
    settings: saved.settings || null,
    lines: (saved.events || []).map((event) => ({ agent: event.actor || "RepoReaper", issue: event.raw?.attempt_id || "", text: withoutNumber(event.message), at: new Date(event.created_at).toLocaleTimeString(), tone: event.level })),
    phase: saved.status,
    report: withQueueScores(saved.dry_stalk?.report, issues),
    runId: saved.id,
    saved,
    where: saved.target_repo || "Autonomous discovery",
  };
}

/** What an agent does now: one task for each issue that it works on. */
export function tasksOf(run, agent) {
  return run.running ? Object.values(run.agents).filter((work) => work.agent_id === agent.id && work.status === "working") : [];
}

/** What the agents in a role do now, and on which issues. */
export function workOf(run, agents, role) {
  const team = agents.filter((agent) => agent.role === role);
  const working = team.flatMap((agent) => tasksOf(run, agent).map(({ issue, task }) => ({ name: agent.name, issue, task })));
  return { team, working, numbers: [...new Set(working.filter((work) => work.issue).map((work) => `#${work.issue.number}`))] };
}

const count = (run, status) => run.issues.filter((issue) => issue.status === status).length;

/** What goes on, in a few words, for the top of every section. */
export function progressLabel(run, dry) {
  if (run.stopping) return "stopping";
  const [working, fixed] = [count(run, "assigned"), count(run, "fixed")];
  const begun = run.issues.some((issue) => !["eligible", "held", "queued"].includes(issue.status));
  if (!dry && begun) return `${working} working · ${fixed} fixed`;
  return dry && run.issues.length ? `${plural(run.issues.length, "issue")} scored` : phaseLabel(run.phase).toLowerCase();
}

/** An issue keeps this name when its run is saved, where its id changes. */
export const issueKey = (issue) => `${String(issue.repo).toLowerCase()}#${issue.number}`;

/** The report with the scores of the queue. Earlier versions saved what the AI wrote, which
 *  was a second opinion that nothing acted on. */
export function withQueueScores(report, issues) {
  if (!report) return null;
  const settle = (candidate) => {
    const issue = issues.find((each) => String(each.repo).toLowerCase() === String(candidate.repo).toLowerCase() && (candidate.number ? each.number === candidate.number : each.title === candidate.title));
    return { ...candidate, number: candidate.number ?? issue?.number, title: candidate.title || issue?.title, score: issue?.score ?? null, call: candidate.call === "attempt" && issue?.status === "held" ? "held" : candidate.call };
  };
  return { ...report, top_candidate: report.top_candidate ? settle(report.top_candidate) : undefined, candidates: (report.candidates || []).map(settle) };
}

/** Everything that the run says about one issue, in order: its score, then each step. */
export function journeyOf(run, issue) {
  const scored = issue.score == null ? [] : [{ agent: "Scout", issue: String(issue.id), text: `Scored ${issue.score} out of 100.${issue.why ? ` ${issue.why}` : ""}`, at: "" }];
  const call = run.report?.candidates?.find((candidate) => issueKey(candidate) === issueKey(issue));
  const advice = call ? [{ agent: "Scout", issue: String(issue.id), text: `In the Scout report: ${call.call}.${call.reason ? ` ${call.reason}` : ""}`, at: "" }] : [];
  return [...scored, ...run.lines.filter((line) => line.issue === String(issue.id)), ...advice];
}

/**
 * What a run was about, for the links to other products: its pull requests, or the repository
 * when it opened none and worked in only one.
 */
export function subjectsOf(issues) {
  const pulls = issues.filter((issue) => issue.prNumber).map((issue) => ({ repo: issue.repo, number: issue.prNumber }));
  const repos = [...new Set(issues.map((issue) => issue.repo))];
  return pulls.length ? pulls : repos.length === 1 ? [{ repo: repos[0] }] : [];
}
