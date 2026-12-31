import { GitPullRequest } from "lucide-react";
import { countLabel } from "@patchhivehq/ui";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { Workspace } from "./workspace.jsx";

export const config = {
  productKey: "merge-keeper",
  name: "MergeKeeper",
  subtitle: "merge readiness",
  icon: GitPullRequest,
  workspaceLabel: "Readiness",
  queueLabel: "What stands in the way",
  description: "Checks reviews, threads, CI and evidence, then gives one clear answer: ready, hold or blocked.",
  runLabel: "Assess PR",
  runningLabel: "Assessing…",
  actionPath: "/assess/github/pr",
  formTitle: "Choose a pull request",
  sourceHelp: "MergeKeeper needs a GitHub token that can read pull requests and Actions. Publishing stays off unless you turn it on for a run.",
  searchPlaceholder: "Search blocker, warning, evidence…",
  emptyLabel: "No blockers or warnings in this decision.",
  defaultForm: { repo: "", pr_number: "", publish_report: false, require_approval: true },
  fields: [
    { key: "repo", label: "Repository", placeholder: "owner/repository", icon: "github", primary: true },
    { key: "pr_number", label: "Pull request number", placeholder: "123", type: "number", min: 1 },
    { key: "require_approval", label: "Require active approval", type: "checkbox" },
    { key: "publish_report", label: "Publish readiness report", type: "checkbox" },
  ],
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before assessing.";
    if (!Number.isInteger(Number(form.pr_number)) || Number(form.pr_number) <= 0) return "Enter a pull request number greater than zero.";
    return "";
  },
  serialize: (form) => ({ repo: form.repo.trim(), pr_number: Number(form.pr_number), publish_report: Boolean(form.publish_report), require_approval: form.require_approval !== false }),
  formFromResult: (result) => ({ repo: result.repo, pr_number: result.pr_number ? String(result.pr_number) : "", require_approval: result.approval_required !== false }),
  items: (result) => [...(result?.blockers || []).map((item) => ({ ...item, _tone: "hot" })), ...(result?.warnings || []).map((item) => ({ ...item, _tone: "warn" }))],
  mapItem: (item) => ({ id: item.key || item.label, title: item.label || "Readiness signal", meta: item.severity || "merge evidence", summary: item.detail, evidence: item.evidence || [], score: item._tone === "hot" ? "!" : "?", severity: item.severity || "signal", status: item._tone === "hot" ? "blocker" : "warning", tone: item._tone }),
  dashboard: {
    defaultView: { decision: "all", evidence: "all", sort: "priority" },
    initialCount: 6,
    itemLabel: "signals",
    filters: (_items, view) => [
      { key: "decision", label: "Decision", value: view.decision, options: [{ value: "all", label: "All" }, { value: "blocker", label: "Blockers" }, { value: "warning", label: "Warnings" }] },
      { key: "evidence", label: "Evidence", value: view.evidence, options: [{ value: "all", label: "All" }, { value: "with", label: "With evidence" }, { value: "without", label: "Without evidence" }] },
    ],
    filterItem: (item, view) => {
      if (view.decision !== "all" && item.status !== view.decision) return false;
      if (view.evidence === "with" && !item.evidence?.length) return false;
      if (view.evidence === "without" && item.evidence?.length) return false;
      return true;
    },
    sortItems: (left, right, sort) => {
      if (sort === "title-asc") return left.title.localeCompare(right.title);
      if (sort === "title-desc") return right.title.localeCompare(left.title);
      if (sort === "evidence-desc") return (right.evidence?.length || 0) - (left.evidence?.length || 0) || left.title.localeCompare(right.title);
      const priority = { blocker: 0, warning: 1 };
      return (priority[left.status] ?? 2) - (priority[right.status] ?? 2) || left.title.localeCompare(right.title);
    },
    sortOptions: [
      { value: "priority", label: "Decision priority" },
      { value: "evidence-desc", label: "Most evidence" },
      { value: "title-asc", label: "Title · A to Z" },
      { value: "title-desc", label: "Title · Z to A" },
    ],
  },
  targetSubtitle: (result) => result?.pr_number ? `Pull request #${result.pr_number} · ${result.readiness || "pending"}` : "Pull request readiness",
  historyTitle: (entry) => `${entry.repo} · PR #${entry.pr_number}`,
  historySummary: (entry) => entry.summary || entry.pr_title,
  historyMeta: (entry) => `${countLabel(entry.blockers_count, "blocker")} · ${countLabel(entry.warnings_count, "hold")} · ${countLabel(entry.approvals_count, "approval")} · ${entry.failing_checks_count || 0} failing`,
  historyIdentity: (entry) => `run ${String(entry.id || "unknown").slice(0, 8)}`,
  historyBadges: (entry) => [
    { label: entry.readiness || "saved", tone: entry.readiness === "blocked" ? "hot" : entry.readiness === "hold" ? "warn" : entry.readiness === "ready" ? "ok" : "neutral" },
    { label: countLabel(entry.blockers_count, "block"), tone: entry.blockers_count ? "hot" : "neutral" },
    { label: countLabel(entry.warnings_count, "hold"), tone: entry.warnings_count ? "warn" : "neutral" },
  ],
  historyDashboard: {
    defaultView: { decision: "all", repo: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, PR, decision…",
    filters: (entries, view) => [
      { key: "decision", label: "Decision", value: view.decision, options: [{ value: "all", label: "All" }, ...[...new Set(entries.map((entry) => entry.readiness).filter(Boolean))].sort().map((decision) => ({ value: decision, label: decision }))] },
      { key: "repo", label: "Repository", value: view.repo, options: [{ value: "all", label: "All" }, ...[...new Set(entries.map((entry) => entry.repo).filter(Boolean))].sort().map((repo) => ({ value: repo, label: repo }))] },
    ],
    filterEntry: (entry, view) => (view.decision === "all" || entry.readiness === view.decision) && (view.repo === "all" || entry.repo === view.repo),
    sortEntries: (left, right, sort) => {
      if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
      if (sort === "repo") return left.repo.localeCompare(right.repo) || Number(left.pr_number) - Number(right.pr_number);
      if (sort === "decision") {
        const priority = { blocked: 0, hold: 1, ready: 2 };
        return (priority[left.readiness] ?? 3) - (priority[right.readiness] ?? 3) || new Date(right.created_at) - new Date(left.created_at);
      }
      return new Date(right.created_at) - new Date(left.created_at);
    },
    sortOptions: [
      { value: "newest", label: "Newest first" },
      { value: "oldest", label: "Oldest first" },
      { value: "decision", label: "Decision priority" },
      { value: "repo", label: "Repository" },
    ],
  },
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
