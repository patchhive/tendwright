import { Bug } from "lucide-react";
import { choices, countLabel } from "@patchhivehq/ui";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { TRENDS, headline, keyOf, links, statusOf } from "./heat.js";
import { Workspace } from "./workspace.jsx";

const value = (input) => (input === null || input === undefined || input === "" ? "Unknown" : String(input));
const statusRank = (status) => ({ quarantine: 3, suspect: 2, watch: 2 })[status] || 1;

export const config = {
  productKey: "flake-sting",
  name: "FlakeSting",
  subtitle: "CI trust",
  icon: Bug,
  workspaceLabel: "Instability",
  queueLabel: "Every flaky signal",
  description: "Reads the history of GitHub Actions and finds the tests that fail and pass on the same code.",
  runLabel: "Run scan",
  runningLabel: "Scanning…",
  actionPath: "/scan/github/actions",
  formTitle: "Choose a repository",
  sourceHelp: "FlakeSting needs a GitHub token that can read repositories and Actions. It never changes a workflow.",
  searchPlaceholder: "Search workflow, job, step, runner hint…",
  emptyLabel: "No flaky signals match this view.",
  defaultForm: { repo: "", branch: "", workflow_name: "", lookback_runs: "25" },
  fields: [
    { key: "repo", label: "Repository", placeholder: "owner/repository", primary: true },
    { key: "branch", label: "Branch", placeholder: "All branches when blank", help: "Optional exact branch filter." },
    { key: "workflow_name", label: "Workflow", placeholder: "All workflows when blank", help: "Optional case-insensitive workflow-name match." },
    { key: "lookback_runs", label: "Lookback runs", type: "number", min: 5, max: 40, help: "Reads the newest 5 to 40 runs. The workflow filter is applied to those." },
  ],
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before scanning Actions history.";
    const lookback = Number(form.lookback_runs);
    if (!Number.isInteger(lookback) || lookback < 5 || lookback > 40) return "Lookback runs must be a whole number from 5 through 40.";
    return "";
  },
  serialize: (form) => ({ repo: form.repo.trim(), branch: form.branch.trim(), workflow_name: form.workflow_name.trim(), lookback_runs: Number(form.lookback_runs) }),
  formFromResult: (result) => ({ repo: result.repo || "", branch: result.branch || "", workflow_name: result.workflow_name || "" }),
  items: (result) => result?.signals || [],
  mapItem: (item) => ({
    id: item.key || `${item.workflow_name}-${item.job_name}-${item.step_name}`,
    title: item.step_name || item.job_name || item.workflow_name || "Workflow signal",
    meta: [item.workflow_name, item.job_name, item.kind].filter(Boolean).join(" · "),
    summary: item.summary || item.evidence?.[0],
    evidence: item.evidence || [],
    links: links(item),
    tags: item.environment_hints || [],
    facts: [
      { label: "Workflow", value: value(item.workflow_name) }, { label: "Job", value: value(item.job_name) }, { label: "Step", value: value(item.step_name) }, { label: "Kind", value: value(item.kind) }, { label: "Failures", value: item.failure_count || 0 }, { label: "Passes", value: item.success_count || 0 }, { label: "Rerun hits", value: item.rerun_hits || 0 },
    ],
    source: "GitHub Actions",
    score: item.score || 0,
    status: statusOf(item).label,
    signalKey: keyOf(item),
    signalStatus: item.status || "signal",
    kind: item.kind || "unknown",
    workflow: item.workflow_name || "unknown",
    failureCount: item.failure_count || 0,
    successCount: item.success_count || 0,
    rerunHits: item.rerun_hits || 0,
    tone: { bad: "hot", warn: "warn" }[statusOf(item).tone] || "ok",
  }),
  dashboard: {
    defaultView: { status: "all", kind: "all", workflow: "all", sort: "risk" },
    initialCount: 6,
    itemLabel: "signals",
    filters: (items, view) => [
      { key: "status", label: "Status", value: view.status, options: [{ value: "all", label: "All" }, { value: "quarantine", label: "Quarantine" }, { value: "suspect", label: "Suspect" }] },
      { key: "kind", label: "Kind", value: view.kind, options: choices(items.map((item) => item.kind)) },
      { key: "workflow", label: "Workflow", value: view.workflow, options: choices(items.map((item) => item.workflow)) },
    ],
    filterItem: (item, view) => (view.status === "all" || item.signalStatus === view.status) && (view.kind === "all" || item.kind === view.kind) && (view.workflow === "all" || item.workflow === view.workflow),
    sortItems: (left, right, sort) => {
      if (sort === "failures") return right.failureCount - left.failureCount || right.score - left.score;
      if (sort === "reruns") return right.rerunHits - left.rerunHits || right.score - left.score;
      if (sort === "workflow") return left.workflow.localeCompare(right.workflow) || left.title.localeCompare(right.title);
      return statusRank(right.signalStatus) - statusRank(left.signalStatus) || right.score - left.score || right.failureCount - left.failureCount || right.rerunHits - left.rerunHits;
    },
    sortOptions: [{ value: "risk", label: "Risk first" }, { value: "failures", label: "Most failures" }, { value: "reruns", label: "Most reruns" }, { value: "workflow", label: "Workflow" }],
  },
  targetSubtitle: (result) => result ? `${result.branch || "all branches"} · ${result.workflow_name || "all workflows"}` : "Actions history",
  historyTitle: (entry) => `${entry.repo} · ${entry.workflow_name || entry.branch || "Actions"}`,
  historySummary: (entry) => entry.summary,
  historyMeta: (entry) => `${countLabel(entry.flaky_signals, "signal")} · ${countLabel(entry.quarantine_candidates, "quarantine candidate")} · ${entry.trend?.status || "baseline"}`,
  historyIdentity: (entry) => `scan ${String(entry.id || "unknown").slice(0, 8)}`,
  historySearchText: (entry) => `${entry.workflow_name || "all workflows"} ${entry.trend?.status || "baseline"} ${entry.flaky_signals || 0} signals ${entry.quarantine_candidates || 0} quarantine`,
  historyBadges: (entry) => [{ label: TRENDS[entry.trend?.status || "baseline"]?.label || entry.trend.status, tone: TRENDS[entry.trend?.status]?.tone || "neutral" }, { label: countLabel(entry.flaky_signals, "signal"), tone: entry.flaky_signals ? "warn" : "neutral" }, { label: countLabel(entry.quarantine_candidates, "quarantine candidate"), tone: entry.quarantine_candidates ? "hot" : "neutral" }],
  historyDashboard: {
    defaultView: { trend: "all", repo: "all", workflow: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, workflow, summary, trend…",
    filters: (items, view) => [
      { key: "trend", label: "Trend", value: view.trend, options: [{ value: "all", label: "All" }, { value: "rising", label: "Rising" }, { value: "improving", label: "Improving" }, { value: "shifted", label: "Shifted" }, { value: "steady", label: "Steady" }, { value: "baseline", label: "First scan" }] },
      { key: "repo", label: "Repository", value: view.repo, options: choices(items.map((entry) => entry.repo)) },
      { key: "workflow", label: "Workflow", value: view.workflow, options: choices(items.map((entry) => entry.workflow_name || "all workflows")) },
    ],
    filterEntry: (entry, view) => (view.trend === "all" || (entry.trend?.status || "baseline") === view.trend) && (view.repo === "all" || entry.repo === view.repo) && (view.workflow === "all" || (entry.workflow_name || "all workflows") === view.workflow),
    sortEntries: (left, right, sort) => {
      if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
      if (sort === "pressure") return (right.flaky_signals || 0) - (left.flaky_signals || 0) || (right.quarantine_candidates || 0) - (left.quarantine_candidates || 0) || new Date(right.created_at) - new Date(left.created_at);
      if (sort === "quarantine") return (right.quarantine_candidates || 0) - (left.quarantine_candidates || 0) || (right.flaky_signals || 0) - (left.flaky_signals || 0);
      if (sort === "repo") return left.repo.localeCompare(right.repo) || new Date(right.created_at) - new Date(left.created_at);
      return new Date(right.created_at) - new Date(left.created_at);
    },
    sortOptions: [{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "pressure", label: "Highest pressure" }, { value: "quarantine", label: "Most quarantine" }, { value: "repo", label: "Repository" }],
  },
  headline: (app) => headline(app.result),
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
