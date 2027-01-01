import { Scale, ShieldCheck } from "lucide-react";
import { choices, countLabel } from "@patchhivehq/ui";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { Policy } from "./policy.jsx";
import { headline, tidy, verdictOf } from "./review.js";
import { Workspace } from "./workspace.jsx";

const decisionLabel = (decision) => verdictOf({ recommendation: decision }).label;
const decisionTone = (decision) => ({ block: "hot", warn: "warn", safe: "ok" })[decision] || "neutral";

export const config = {
  productKey: "trust-gate",
  name: "TrustGate",
  subtitle: "diff policy",
  icon: ShieldCheck,
  workspaceLabel: "Risk review",
  queueLabel: "Every finding",
  description: "Holds a pull request or a pasted diff against the rules of its repository, and opens or closes the gate.",
  runLabel: "Review diff",
  runningLabel: "Reviewing…",
  actionPath: (form) => form.source_mode === "manual" ? "/review" : "/review/github/pr",
  formTitle: "Choose a diff source",
  sourceHelp: "A pasted diff needs no token. A pull request needs a GitHub token that can read it. Publishing stays off unless you turn it on for a run.",
  searchPlaceholder: "Search finding, severity, rule, evidence…",
  emptyLabel: "Nothing in this diff breaks a rule.",
  defaultForm: { source_mode: "github", repo: "", pr_number: "", ai_source: "Codex", publish_status: false, diff: "" },
  fields: (_health, form) => [
    { key: "source_mode", label: "Diff source", type: "select", options: [{ value: "github", label: "GitHub pull request" }, { value: "manual", label: "Pasted unified diff" }] },
    { key: "repo", label: "Repository", placeholder: "owner/repository", primary: true },
    ...(form.source_mode === "manual" ? [
      { key: "ai_source", label: "AI source", placeholder: "Codex, Copilot, human…" },
      { key: "diff", label: "Unified diff", placeholder: "diff --git a/src/file.rs b/src/file.rs…", type: "textarea", rows: 14 },
    ] : [
      { key: "pr_number", label: "Pull request number", placeholder: "123", type: "number", min: 1 },
      { key: "ai_source", label: "AI source", placeholder: "Codex, Copilot, human…" },
      { key: "publish_status", label: "Publish TrustGate report", help: "Publishes a GitHub status signal and maintained PR comment for this run.", type: "checkbox" },
    ]),
  ],
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before reviewing.";
    if (form.source_mode === "manual" && !form.diff?.trim()) return "Paste a unified diff before running TrustGate.";
    if (form.source_mode !== "manual" && (!Number.isInteger(Number(form.pr_number)) || Number(form.pr_number) <= 0)) return "Enter a pull request number greater than zero.";
    return "";
  },
  serialize: (form) => form.source_mode === "manual"
    ? { repo: form.repo.trim(), diff: form.diff, ai_source: form.ai_source.trim() }
    : { repo: form.repo.trim(), pr_number: Number(form.pr_number), ai_source: form.ai_source.trim(), publish_status: Boolean(form.publish_status) },
  formFromResult: (result) => ({ source_mode: result.source_kind === "github_pr" ? "github" : "manual", repo: result.repo || "", pr_number: result.github?.pr_number ? String(result.github.pr_number) : "", ai_source: result.ai_source || "", diff: result.source_kind === "manual" ? result.diff || "" : "" }),
  historyItems: (payload) => payload?.reviews || [],
  items: (result) => result?.findings || [],
  mapItem: (item) => ({ id: item.key || item.label, title: item.label || "Policy finding", meta: item.severity || "finding", summary: item.detail, evidence: item.evidence || [], facts: [{ label: "Severity", value: item.severity }, { label: "Evidence", value: item.evidence?.length || 0 }], source: "TrustGate policy", score: item.severity === "block" ? 100 : item.severity === "warn" ? 65 : 25, status: item.severity || "finding", severity: item.severity || "unknown", tone: decisionTone(item.severity) }),
  dashboard: {
    defaultView: { severity: "all", evidence: "all", sort: "severity" }, initialCount: 6, itemLabel: "findings",
    filters: (_items, view) => [{ key: "severity", label: "Severity", value: view.severity, options: [{ value: "all", label: "All" }, { value: "block", label: "Blocked" }, { value: "warn", label: "Warnings" }, { value: "info", label: "Info" }] }, { key: "evidence", label: "Evidence", value: view.evidence, options: [{ value: "all", label: "All" }, { value: "with", label: "With evidence" }, { value: "without", label: "Without evidence" }] }],
    filterItem: (item, view) => (view.severity === "all" || item.severity === view.severity) && (view.evidence === "all" || (view.evidence === "with" ? item.evidence?.length : !item.evidence?.length)),
    sortItems: (left, right, sort) => { if (sort === "title") return left.title.localeCompare(right.title); if (sort === "evidence") return (right.evidence?.length || 0) - (left.evidence?.length || 0); const rank = { block: 0, warn: 1, info: 2 }; return (rank[left.severity] ?? 3) - (rank[right.severity] ?? 3) || left.title.localeCompare(right.title); },
    sortOptions: [{ value: "severity", label: "Severity first" }, { value: "evidence", label: "Most evidence" }, { value: "title", label: "Title · A to Z" }],
  },
  targetSubtitle: (result) => result?.github?.pr_number ? `Pull request #${result.github.pr_number} · ${decisionLabel(result.recommendation)}` : result ? `${result.source_kind} · ${decisionLabel(result.recommendation)}` : "Diff policy review",
  historyTitle: (entry) => `${entry.repo}${entry.pr_number ? ` · PR #${entry.pr_number}` : " · pasted diff"}`,
  historySummary: (entry) => tidy(entry.summary),
  historyMeta: (entry) => `${entry.source_kind || "manual"} · ${entry.risk_score || 0}/100 · ${countLabel(entry.files_changed, "file")}`,
  historyIdentity: (entry) => `review ${String(entry.id || "unknown").slice(0, 8)}`,
  historyBadges: (entry) => [{ label: decisionLabel(entry.recommendation), tone: decisionTone(entry.recommendation) }, { label: `${entry.risk_score || 0} risk`, tone: entry.risk_score >= 70 ? "hot" : entry.risk_score >= 35 ? "warn" : "neutral" }],
  historySearchText: (entry) => `${entry.ai_source || ""} ${entry.source_kind || ""} ${entry.files_changed || 0} files`,
  historyDashboard: {
    defaultView: { recommendation: "all", source: "all", repo: "all", sort: "newest" }, initialCount: 6, searchPlaceholder: "Search repository, PR, decision, source…",
    filters: (entries, view) => [{ key: "recommendation", label: "Decision", value: view.recommendation, options: choices(entries.map((entry) => entry.recommendation), (item) => decisionLabel(item)) }, { key: "source", label: "Source", value: view.source, options: [{ value: "all", label: "All" }, { value: "manual", label: "Pasted diff" }, { value: "github_pr", label: "GitHub PR" }] }, { key: "repo", label: "Repository", value: view.repo, options: choices(entries.map((entry) => entry.repo)) }],
    filterEntry: (entry, view) => (view.recommendation === "all" || entry.recommendation === view.recommendation) && (view.source === "all" || entry.source_kind === view.source) && (view.repo === "all" || entry.repo === view.repo),
    sortEntries: (left, right, sort) => { if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at); if (sort === "risk") return (right.risk_score || 0) - (left.risk_score || 0); if (sort === "repo") return left.repo.localeCompare(right.repo); if (sort === "decision") { const rank = { block: 0, warn: 1, safe: 2 }; return (rank[left.recommendation] ?? 3) - (rank[right.recommendation] ?? 3); } return new Date(right.created_at) - new Date(left.created_at); },
    sortOptions: [{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "decision", label: "Decision priority" }, { value: "risk", label: "Highest risk" }, { value: "repo", label: "Repository" }],
  },
  headline: (app) => headline(app.result),
  extraTabs: [{ id: "policy", label: "Policy", icon: Scale, Section: Policy }],
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
