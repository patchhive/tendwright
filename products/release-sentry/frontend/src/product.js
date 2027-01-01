import { Rocket } from "lucide-react";
import { choices } from "@patchhivehq/ui";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { decisionOf, findingTone, headline, stationOf } from "./launch.js";
import { Workspace } from "./workspace.jsx";

export const config = {
  productKey: "release-sentry",
  name: "ReleaseSentry",
  subtitle: "release gate",
  icon: Rocket,
  workspaceLabel: "Release gate",
  queueLabel: "Every station",
  description: "Asks tags, changelog, workflows and blockers if a release can go, and gives one answer.",
  runLabel: "Check release",
  runningLabel: "Checking…",
  actionPath: "/check/github/release",
  formTitle: "Choose a release",
  sourceHelp: "ReleaseSentry needs a GitHub token that can read the repository, its releases, issues and Actions. It never publishes anything.",
  searchPlaceholder: "Search check, status, blocker, evidence…",
  emptyLabel: "No station matches this view.",
  defaultForm: {
    repo: "",
    branch: "",
    target_version: "",
    target_tag: "",
    changelog_path: "CHANGELOG.md",
    workflow_run_limit: "20",
    blocker_labels: "release-blocker, blocker, critical, regression",
  },
  fields: [
    { key: "repo", label: "Repository", placeholder: "owner/repository", primary: true },
    { key: "branch", label: "Branch", placeholder: "default branch" },
    { key: "target_version", label: "Target version", placeholder: "1.4.0" },
    { key: "target_tag", label: "Target tag", placeholder: "v1.4.0" },
    { key: "changelog_path", label: "Changelog path", placeholder: "CHANGELOG.md" },
    { key: "workflow_run_limit", label: "Workflow runs", type: "number", min: 5, max: 100 },
    { key: "blocker_labels", label: "Blocker labels", placeholder: "release-blocker, blocker, critical" },
  ],
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before checking a release.";
    const limit = Number(form.workflow_run_limit);
    if (!Number.isInteger(limit) || limit < 5 || limit > 100) return "Workflow runs must be a whole number from 5 through 100.";
    return "";
  },
  serialize: (form) => ({
    repo: form.repo.trim(),
    branch: form.branch.trim(),
    target_version: form.target_version.trim(),
    target_tag: form.target_tag.trim(),
    changelog_path: form.changelog_path.trim(),
    workflow_run_limit: Number(form.workflow_run_limit),
    blocker_labels: String(form.blocker_labels || "").split(",").map((item) => item.trim()).filter(Boolean),
  }),
  formFromResult: (result) => ({
    repo: result.repo || "",
    branch: result.branch || "",
    target_version: result.target_version || "",
    target_tag: result.target_tag || "",
  }),
  items: (result) => result?.checks || [],
  mapItem: (item) => ({
    id: item.key || item.label,
    title: item.label || "Release check",
    meta: stationOf(item.status).word,
    summary: item.detail,
    evidence: item.evidence || [],
    links: item.links || [],
    status: stationOf(item.status).word,
    answer: item.status,
    tone: findingTone(stationOf(item.status).tone),
  }),
  dashboard: {
    defaultView: { status: "all", evidence: "all", sort: "status" },
    initialCount: 6,
    itemLabel: "checks",
    filters: (_items, view) => [
      { key: "status", label: "Status", value: view.status, options: [{ value: "all", label: "All" }, { value: "block", label: "No go" }, { value: "warn", label: "Look" }, { value: "pass", label: "Go" }] },
      { key: "evidence", label: "Evidence", value: view.evidence, options: [{ value: "all", label: "All" }, { value: "with", label: "With evidence" }, { value: "without", label: "Without evidence" }, { value: "links", label: "With links" }] },
    ],
    filterItem: (item, view) => {
      if (view.status !== "all" && item.answer !== view.status) return false;
      if (view.evidence === "with" && !item.evidence?.length) return false;
      if (view.evidence === "without" && item.evidence?.length) return false;
      if (view.evidence === "links" && !item.links?.length) return false;
      return true;
    },
    sortItems: (left, right, sort) => {
      if (sort === "title-asc") return left.title.localeCompare(right.title);
      if (sort === "title-desc") return right.title.localeCompare(left.title);
      if (sort === "evidence-desc") return (right.evidence?.length || 0) - (left.evidence?.length || 0) || left.title.localeCompare(right.title);
      const priority = { block: 0, warn: 1, pass: 2 };
      return (priority[left.answer] ?? 3) - (priority[right.answer] ?? 3) || left.title.localeCompare(right.title);
    },
    sortOptions: [
      { value: "status", label: "Status priority" },
      { value: "evidence-desc", label: "Most evidence" },
      { value: "title-asc", label: "Title · A to Z" },
      { value: "title-desc", label: "Title · Z to A" },
    ],
  },
  targetSubtitle: (result) => result?.target_tag || result?.target_version || result?.branch || "Release",
  historyTitle: (entry) => `${entry.repo} · ${entry.target_tag || entry.target_version || entry.branch || "release"}`,
  historySummary: (entry) => entry.summary,
  historyMeta: (entry) => `${entry.branch || "default branch"} · ${entry.score || 0}/100 · ${entry.metrics?.passed || 0} go`,
  historyIdentity: (entry) => `check ${String(entry.id || "unknown").slice(0, 8)}`,
  historyBadges: (entry) => [
    { label: decisionOf(entry.decision).word, tone: findingTone(decisionOf(entry.decision).tone) },
    { label: `${entry.metrics?.blocked || 0} no go`, tone: entry.metrics?.blocked ? "hot" : "neutral" },
    { label: `${entry.metrics?.warned || 0} to look at`, tone: entry.metrics?.warned ? "warn" : "neutral" },
  ],
  historySearchText: (entry) => `${entry.metrics?.workflow_failures || 0} failures ${entry.metrics?.release_blockers || 0} blockers`,
  historyDashboard: {
    defaultView: { decision: "all", repo: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, target, branch, decision…",
    filters: (entries, view) => [
      { key: "decision", label: "Decision", value: view.decision, options: choices(entries.map((entry) => entry.decision), (decision) => decisionOf(decision).word) },
      { key: "repo", label: "Repository", value: view.repo, options: choices(entries.map((entry) => entry.repo)) },
    ],
    filterEntry: (entry, view) => (view.decision === "all" || entry.decision === view.decision) && (view.repo === "all" || entry.repo === view.repo),
    sortEntries: (left, right, sort) => {
      if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
      if (sort === "repo") return left.repo.localeCompare(right.repo) || String(left.target_tag || left.target_version || left.branch).localeCompare(String(right.target_tag || right.target_version || right.branch));
      if (sort === "score") return (right.score || 0) - (left.score || 0) || new Date(right.created_at) - new Date(left.created_at);
      if (sort === "decision") {
        const priority = { hold: 0, watch: 1, ready: 2 };
        return (priority[left.decision] ?? 3) - (priority[right.decision] ?? 3) || new Date(right.created_at) - new Date(left.created_at);
      }
      return new Date(right.created_at) - new Date(left.created_at);
    },
    sortOptions: [
      { value: "newest", label: "Newest first" },
      { value: "oldest", label: "Oldest first" },
      { value: "decision", label: "Decision priority" },
      { value: "score", label: "Highest score" },
      { value: "repo", label: "Repository" },
    ],
  },
  headline: (app) => headline(app.result),
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
