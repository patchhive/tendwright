// A run as the page knows it: from the live stream, or from what the server saved about it.
import { attemptStatus } from "./words.js";

/** The browser keeps this many live lines. The server keeps all of them with the run. */
export const LINE_LIMIT = 300;

export const NO_RUN = { agents: {}, budget: 0, cost: null, done: null, dropped: 0, issues: [], lines: [], phase: "idle", report: null, runId: "", running: false, stopping: false, where: "" };

/** The server says the time of a line in UTC, without the day. */
function localTime(utc) {
  const [hours, minutes, seconds] = String(utc || "").split(":").map(Number);
  return Number.isInteger(seconds) ? new Date(new Date().setUTCHours(hours, minutes, seconds)).toLocaleTimeString() : "";
}

function addLine(run, { agent, msg, role, ts, type }) {
  const lines = [...run.lines, { agent: agent || "RepoReaper", role, text: msg || "", at: localTime(ts), tone: type }];
  const extra = Math.max(0, lines.length - LINE_LIMIT);
  return { ...run, lines: lines.slice(extra), dropped: run.dropped + extra };
}

function changeIssue(run, id, change) {
  return { ...run, issues: run.issues.map((issue) => (String(issue.id) === String(id) ? { ...issue, ...change } : issue)) };
}

/** An issue of the live stream, in the same words as a saved attempt. */
function liveIssue({ eligibility_reason: reason, fixability_reason: why, fixability_score: score, ...issue }) {
  return { id: issue.id, repo: issue.repo, number: issue.number, title: issue.title, url: issue.url, status: issue.status || "queued", score, why, reason: reason || why };
}

/** The run after one event of the stream. */
export function applyEvent(run, name, data) {
  switch (name) {
    case "run_started": return { ...run, runId: data.run_id };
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
      return changeIssue(run, data.id, change);
    }
    case "agent_status": return { ...run, agents: { ...run.agents, [data.agent_id]: data } };
    case "agent_log":
    case "log": return addLine(run, data);
    case "cost_update": return { ...run, cost: data.run_cost };
    case "dry_run_report": return { ...run, report: data.report };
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

/** A saved run. Of a mission, only the issues that it worked on are saved. */
export function fromSaved(saved) {
  return {
    ...NO_RUN,
    cost: saved.total_cost_usd,
    issues: saved.dry_run ? (saved.dry_stalk?.issues || []).map(liveIssue) : (saved.attempts || []).map(savedIssue),
    lines: (saved.events || []).map((event) => ({ agent: event.actor || "RepoReaper", text: event.message, at: new Date(event.created_at).toLocaleTimeString(), tone: event.level })),
    phase: saved.status,
    report: saved.dry_stalk?.report || null,
    runId: saved.id,
    saved,
    where: saved.target_repo || "Autonomous discovery",
  };
}

/** What the agents in a role do now. */
export function workOf(run, agents, role) {
  const team = agents.filter((agent) => agent.role === role);
  const working = team.filter((agent) => run.running && run.agents[agent.id]?.status === "working");
  return { team, working: working.map((agent) => ({ name: agent.name, task: run.agents[agent.id].task })) };
}
