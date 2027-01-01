import { Radar, SlidersHorizontal } from "lucide-react";
import { choices, countLabel } from "@patchhivehq/ui";
import { Controls } from "./controls.jsx";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { FIELDS } from "./fields.js";
import { DEFAULT_FORM, hasScope, scopeLabel, scopeProblem, storedTarget, targetMode, toForm, toParams } from "./scope.js";
import { TRENDS, duplicateCount, headline, markerCount, recurringCount, trendOf, triggerLabel } from "./signals.js";
import { Workspace } from "./workspace.jsx";

function repoEvidence(repo) {
  return [
    ...(repo.warnings || []).map((warning) => `Could not be read: ${warning}`),
    ...(repo.score_breakdown || []).map((factor) => `${factor.label}: ${factor.detail} (${factor.impact >= 0 ? "+" : ""}${factor.impact})`),
    ...(repo.issue_examples || []).map((issue) => `Issue #${issue.number}: ${issue.title}, ${countLabel(issue.age_days, "day")} old, ${countLabel(issue.comments, "comment")}`),
    ...(repo.duplicate_candidates || []).map((pair) => `Possible duplicate: #${pair.left_number} ${pair.left_title} and #${pair.right_number} ${pair.right_title}, ${Math.round((pair.similarity || 0) * 100)}% alike`),
    ...(repo.recurring_bug_clusters || []).map((cluster) => `Recurring bug: ${cluster.label}, ${countLabel(cluster.issue_count, "issue")}, ${(cluster.shared_terms || []).join(", ")}`),
  ];
}

function repoLinks(repo) {
  return [
    ...(repo.repo_url ? [{ label: "Repository", url: repo.repo_url }] : []),
    ...(repo.issue_examples || []).filter((issue) => issue.url).map((issue) => ({ label: `Issue #${issue.number}`, url: issue.url })),
  ];
}

export const config = {
  productKey: "signal-hive",
  name: "SignalHive",
  subtitle: "maintenance reconnaissance",
  icon: Radar,
  workspaceLabel: "Recon",
  queueLabel: "Every repository, ranked",
  detailStatusLabel: "Trend",
  description: "Looks at one repository, or searches GitHub within your limits, and ranks where maintenance is needed most. It never changes anything.",
  runLabel: "Run scan",
  runningLabel: "Scanning…",
  actionPath: "/scan",
  requiresRepo: false,
  canRun: hasScope,
  formTitle: "Choose where to look",
  sourceHelp: "Name one repository, or leave it empty and let SignalHive search GitHub within the limits you set.",
  searchPlaceholder: "Search repository, signal, issue, language…",
  emptyLabel: "No repositories match this view.",
  defaultForm: DEFAULT_FORM,
  fields: FIELDS,
  validate: scopeProblem,
  serialize: toParams,
  formFromResult: (result) => toForm(result?.params),
  targetLabel: (result, form) => scopeLabel(result ? result.params : toParams(form)),
  items: (result) => result?.repos || [],
  mapItem: (repo) => {
    return {
      id: repo.full_name,
      title: repo.full_name,
      meta: [repo.language || "unknown language", countLabel(repo.stars, "star"), `${countLabel(repo.sampled_issues, "issue")} sampled`].join(" · "),
      summary: repo.summary,
      evidence: repoEvidence(repo),
      links: repoLinks(repo),
      tags: repo.warnings?.length ? [countLabel(repo.warnings.length, "coverage warning")] : [],
      facts: [
        { label: "Priority score", value: Math.round(repo.priority_score || 0) },
        { label: "Stale issues", value: repo.stale_issues || 0 },
        { label: "Unlabeled issues", value: repo.unlabeled_issues || 0 },
        { label: "Duplicate pairs", value: duplicateCount(repo) },
        { label: "Recurring clusters", value: recurringCount(repo) },
        { label: "TODO / FIXME matches", value: `${repo.todo_available ? repo.todo_count || 0 : "unavailable"} / ${repo.fixme_available ? repo.fixme_count || 0 : "unavailable"}` },
      ],
      status: trendOf(repo).label,
      tone: { bad: "hot", warn: "warn", good: "ok" }[trendOf(repo).tone],
      score: Math.round(repo.priority_score || 0),
      priority: Number(repo.priority_score || 0),
      source: "GitHub repository evidence",
      link: repo.repo_url,
      language: repo.language || "unknown",
      trend: repo.trend?.status || "baseline",
      stale: repo.stale_issues || 0,
      duplicates: duplicateCount(repo),
      markers: markerCount(repo),
    };
  },
  targetSubtitle: (result) => result ? `${triggerLabel(result.trigger_type)} · ${targetMode(result) === "direct" ? "direct target" : "discovery scope"}` : "Nothing scanned yet",
  historyItems: (payload) => payload.scans || [],
  historyTitle: (entry) => targetMode(entry) === "direct"
    ? storedTarget(entry.search_query) || entry.top_repo
    : scopeLabel({ search_query: entry.search_query, topics: entry.topics, languages: entry.languages }),
  historySummary: (entry) => `${countLabel(entry.total_signals, "maintenance signal")} across ${countLabel(entry.total_repos, "repository")}${entry.warning_count ? ` with ${countLabel(entry.warning_count, "coverage warning")}` : ""}.${targetMode(entry) === "discovery" && entry.top_repo ? ` Top-ranked repository: ${entry.top_repo}.` : ""}`,
  historyMeta: (entry) => `${triggerLabel(entry.trigger_type)}${entry.schedule_name ? ` · ${entry.schedule_name}` : ""} · ${targetMode(entry) === "direct" ? "direct target" : `${entry.max_repos || 0} repo cap`}`,
  historyIdentity: (entry) => `scan ${String(entry.id).slice(0, 8)}`,
  historySearchText: (entry) => `${entry.top_repo} ${entry.search_query || ""} ${(entry.topics || []).join(" ")} ${(entry.languages || []).join(" ")} ${entry.trigger_type} ${entry.schedule_name || ""}`,
  historyBadges: (entry) => [{ label: countLabel(entry.total_repos, "repo"), tone: "neutral" }, { label: countLabel(entry.total_signals, "signal"), tone: entry.total_signals ? "warn" : "ok" }, { label: countLabel(entry.warning_count, "warning"), tone: entry.warning_count ? "warn" : "neutral" }],
  dashboard: {
    defaultView: { language: "all", trend: "all", sort: "priority" },
    initialCount: 6,
    itemLabel: "repositories",
    filters: (items, view) => [
      { key: "language", label: "Language", value: view.language, options: choices(items.map((item) => item.language)) },
      { key: "trend", label: "Trend", value: view.trend, options: choices(items.map((item) => item.trend), (trend) => TRENDS[trend]?.label || trend) },
    ],
    filterItem: (item, view) => (view.language === "all" || item.language === view.language) && (view.trend === "all" || item.trend === view.trend),
    sortItems: (left, right, sort) => sort === "name" ? left.title.localeCompare(right.title) : sort === "stale" ? right.stale - left.stale : sort === "duplicates" ? right.duplicates - left.duplicates : sort === "markers" ? right.markers - left.markers : right.priority - left.priority || left.title.localeCompare(right.title),
    sortOptions: [{ value: "priority", label: "Priority score" }, { value: "stale", label: "Stale issues" }, { value: "duplicates", label: "Duplicate pressure" }, { value: "markers", label: "TODO / FIXME" }, { value: "name", label: "Repository name" }],
  },
  historyDashboard: {
    defaultView: { trigger: "all", coverage: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search scan, repository, topic, language…",
    filters: (_entries, view) => [{ key: "trigger", label: "Trigger", value: view.trigger, options: [{ value: "all", label: "All" }, { value: "operator", label: "Operator run" }, { value: "schedule", label: "Scheduled" }] }, { key: "coverage", label: "Coverage", value: view.coverage, options: [{ value: "all", label: "All" }, { value: "complete", label: "Complete" }, { value: "warnings", label: "Warnings" }] }],
    filterEntry: (entry, view) => (view.trigger === "all" || (triggerLabel(entry.trigger_type) === "scheduled" ? "schedule" : "operator") === view.trigger) && (view.coverage === "all" || (view.coverage === "warnings" ? entry.warning_count > 0 : !entry.warning_count)),
    sortEntries: (left, right, sort) => sort === "oldest" ? new Date(left.created_at) - new Date(right.created_at) : sort === "signals" ? right.total_signals - left.total_signals : sort === "repos" ? right.total_repos - left.total_repos : new Date(right.created_at) - new Date(left.created_at),
    sortOptions: [{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "signals", label: "Most signals" }, { value: "repos", label: "Most repositories" }],
  },
  headline: (app) => headline(app.result),
  extraTabs: [{ id: "controls", label: "Controls", icon: SlidersHorizontal, Section: Controls }],
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
