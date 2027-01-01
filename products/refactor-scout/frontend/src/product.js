import { Compass, SlidersHorizontal } from "lucide-react";
import { choices, countLabel } from "@patchhivehq/ui";
import { Controls } from "./controls.jsx";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { headline, kindLabel, lineRange, strengthOf } from "./terrain.js";
import { Workspace } from "./workspace.jsx";

const value = (input) => (input === null || input === undefined || input === "" ? "Unknown" : String(input));
const safetyRank = (safety) => ({ high: 2, medium: 1 })[safety] || 0;
const startedBy = (scan) => [scan.trigger_type === "schedule" ? `by the schedule ${scan.schedule_name || ""}`.trim() : "by hand", scan.target_selection_mode === "discovery" ? "found by a search" : ""].filter(Boolean).join(", ");

export const config = {
  productKey: "refactor-scout",
  name: "RefactorScout",
  subtitle: "code cleanup map",
  icon: Compass,
  workspaceLabel: "Refactor map",
  queueLabel: "Every finding",
  description: "Reads a folder or a public repository and draws a map of what could be cleaner. It never changes code.",
  runLabel: "Scan repo",
  runningLabel: "Scanning…",
  actionPath: "/scan/local",
  formTitle: "Choose a repository to inspect",
  sourceHelp: "Name a folder on this computer or a public repository. RefactorScout reads the source files and changes nothing.",
  searchPlaceholder: "Search title, path, kind, language, evidence…",
  emptyLabel: "No findings match this view.",
  defaultForm: { repo_path: "", max_files: "250" },
  requiresRepo: false,
  fields: [
    { key: "repo_path", label: "Folder or GitHub repository", placeholder: "/home/you/code/project or owner/repository", primary: true, help: "A folder must be inside an allowed one. A GitHub repository is copied for the scan and deleted after it." },
    { key: "max_files", label: "Most files to read", type: "number", min: 25, max: 1500, help: "From 25 to 1500 source files." },
  ],
  validate: (form) => {
    if (!form.repo_path?.trim()) return "Enter an allowed local repository path or a public owner/repository target.";
    const maxFiles = Number(form.max_files);
    if (!Number.isInteger(maxFiles) || maxFiles < 25 || maxFiles > 1500) return "Maximum source files must be a whole number from 25 through 1500.";
    return "";
  },
  canRun: (form) => Boolean(form.repo_path?.trim()),
  serialize: (form) => ({ repo_path: form.repo_path.trim(), max_files: Number(form.max_files) }),
  formFromResult: (result) => ({ repo_path: result.repo_path || "" }),
  items: (result) => result?.opportunities || [],
  queueTotal: (result, items) => result?.metrics?.opportunities ?? items.length,
  mapItem: (item) => ({
    id: item.id || `${item.kind}-${item.path}-${item.line_start}`,
    title: item.title || "Finding",
    meta: [item.path, item.language, kindLabel(item.kind)].filter(Boolean).join(" · "),
    summary: item.summary || item.suggestion,
    evidence: [item.suggestion ? `What to do: ${item.suggestion}` : "", ...(item.evidence || [])].filter(Boolean),
    tags: [kindLabel(item.kind), item.language, item.effort && `${item.effort} effort`].filter(Boolean),
    facts: [
      { label: "Evidence strength", value: strengthOf(item).label },
      { label: "Effort", value: value(item.effort) },
      { label: "Kind", value: kindLabel(item.kind) },
      { label: "Language", value: value(item.language) },
      { label: "Location", value: value(item.path) },
      { label: "Lines", value: lineRange(item) },
    ],
    source: "RefactorScout",
    score: item.score || 0,
    status: strengthOf(item).label,
    safety: item.safety || "unknown",
    kind: item.kind || "unknown",
    language: item.language || "unknown",
    effort: item.effort || "unknown",
    path: item.path || "",
    tone: { good: "ok", warn: "warn" }[strengthOf(item).tone] || "neutral",
  }),
  dashboard: {
    defaultView: { safety: "all", kind: "all", language: "all", sort: "priority" },
    initialCount: 6,
    itemLabel: "findings",
    filters: (items, view) => [
      { key: "safety", label: "Evidence", value: view.safety, options: [{ value: "all", label: "All" }, { value: "high", label: "High confidence" }, { value: "medium", label: "Review candidate" }] },
      { key: "kind", label: "Kind", value: view.kind, options: choices(items.map((item) => item.kind), kindLabel) },
      { key: "language", label: "Language", value: view.language, options: choices(items.map((item) => item.language)) },
    ],
    filterItem: (item, view) => (view.safety === "all" || item.safety === view.safety) && (view.kind === "all" || item.kind === view.kind) && (view.language === "all" || item.language === view.language),
    sortItems: (left, right, sort) => {
      if (sort === "score") return right.score - left.score || safetyRank(right.safety) - safetyRank(left.safety);
      if (sort === "path") return left.path.localeCompare(right.path) || right.score - left.score;
      if (sort === "safety") return safetyRank(right.safety) - safetyRank(left.safety) || right.score - left.score;
      if (sort === "effort") return left.effort.localeCompare(right.effort) || right.score - left.score;
      return safetyRank(right.safety) - safetyRank(left.safety) || right.score - left.score || left.path.localeCompare(right.path);
    },
    sortOptions: [{ value: "priority", label: "Review priority" }, { value: "score", label: "Highest score" }, { value: "safety", label: "Strongest evidence" }, { value: "path", label: "Path" }, { value: "effort", label: "Effort" }],
  },
  targetLabel: (result, form, overview) => result?.repo_name || result?.repo_path || form.repo_path || overview.last_repo || "No repository chosen",
  targetSubtitle: (result) => {
    if (!result) return "Folder or public repository";
    const total = Number(result.metrics?.opportunities || 0);
    const retained = Number(result.metrics?.returned_opportunities || result.opportunities?.length || 0);
    return total > retained
      ? `An older scan that saved ${retained} of ${total} findings`
      : `${countLabel(total, "finding")} · ${startedBy(result)}`;
  },
  connectionName: "Filesystem",
  connectionLabel: (health) => health.db_ok ? "Filesystem ready" : "Filesystem unavailable",
  connectionValue: (health) => health.remote_fs_enabled ? "From any computer" : "From this computer only",
  historyTitle: (entry) => entry.repo_name || entry.repo_path || "Saved repository scan",
  historySummary: (entry) => entry.summary,
  historyMeta: (entry) => `${startedBy(entry)} · ${countLabel(entry.opportunities, "finding")}`,
  historyIdentity: (entry) => `scan ${String(entry.id || "unknown").slice(0, 8)}`,
  historySearchText: (entry) => `${entry.repo_path || ""} ${entry.trigger_type || "operator"} ${entry.schedule_name || ""} ${entry.opportunities || 0} opportunities ${entry.high_safety || 0} high safety ${entry.medium_safety || 0} medium safety`,
  historyBadges: (entry) => [{ label: `${entry.high_safety || 0} high confidence`, tone: entry.high_safety ? "ok" : "neutral" }, { label: `${entry.medium_safety || 0} to review`, tone: entry.medium_safety ? "warn" : "neutral" }],
  historyDashboard: {
    defaultView: { safety: "all", trigger: "all", repo: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, summary, number…",
    filters: (items, view) => [
      { key: "safety", label: "Evidence", value: view.safety, options: [{ value: "all", label: "All" }, { value: "high", label: "Has high confidence" }, { value: "medium", label: "Only review candidates" }, { value: "empty", label: "No findings" }] },
      { key: "trigger", label: "Started", value: view.trigger, options: [{ value: "all", label: "All" }, { value: "operator", label: "By hand" }, { value: "schedule", label: "By a schedule" }] },
      { key: "repo", label: "Repository", value: view.repo, options: choices(items.map((entry) => entry.repo_name || entry.repo_path)) },
    ],
    filterEntry: (entry, view) => {
      const safetyMatches = view.safety === "all" || (view.safety === "high" && entry.high_safety > 0) || (view.safety === "medium" && entry.high_safety === 0 && entry.medium_safety > 0) || (view.safety === "empty" && entry.opportunities === 0);
      const triggerMatches = view.trigger === "all" || (entry.trigger_type || "operator") === view.trigger;
      return safetyMatches && triggerMatches && (view.repo === "all" || (entry.repo_name || entry.repo_path) === view.repo);
    },
    sortEntries: (left, right, sort) => {
      if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
      if (sort === "opportunities") return (right.opportunities || 0) - (left.opportunities || 0) || new Date(right.created_at) - new Date(left.created_at);
      if (sort === "safety") return (right.high_safety || 0) - (left.high_safety || 0) || (right.medium_safety || 0) - (left.medium_safety || 0);
      if (sort === "repo") return (left.repo_name || left.repo_path || "").localeCompare(right.repo_name || right.repo_path || "") || new Date(right.created_at) - new Date(left.created_at);
      return new Date(right.created_at) - new Date(left.created_at);
    },
    sortOptions: [{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "safety", label: "Strongest evidence" }, { value: "opportunities", label: "Most findings" }, { value: "repo", label: "Repository" }],
  },
  headline: (app) => headline(app.result),
  extraTabs: [{ id: "controls", label: "Controls", icon: SlidersHorizontal, Section: Controls }],
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
