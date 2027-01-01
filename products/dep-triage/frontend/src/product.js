import { PackageSearch } from "lucide-react";
import { choices, countLabel } from "@patchhivehq/ui";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { headline, itemEvidence, itemLinks, laneOf, rankOf } from "./upgrades.js";
import { Workspace } from "./workspace.jsx";

const value = (input) => (input === null || input === undefined || input === "" ? "Unknown" : String(input));

export const config = {
  productKey: "dep-triage",
  name: "DepTriage",
  subtitle: "dependency queue",
  icon: PackageSearch,
  workspaceLabel: "Triage",
  queueLabel: "Every upgrade",
  description: "Sorts waiting dependency upgrades and security alerts into what to do today, what to watch, and what to leave.",
  runLabel: "Run scan",
  runningLabel: "Scanning…",
  actionPath: "/scan/github/dependencies",
  formTitle: "Choose a repository",
  sourceHelp: "DepTriage reads open pull requests and, if you want, Dependabot alerts. It never changes the repository.",
  searchPlaceholder: "Search package, manifest, reason, PR, alert…",
  emptyLabel: "No upgrades match this view.",
  defaultForm: { repo: "", pr_limit: "25", include_alerts: false },
  fields: (health) => {
    const alertsReady = Boolean(health.github_ready || health.github?.token_verified);
    return [
      { key: "repo", label: "Repository", placeholder: "owner/repository", primary: true },
      { key: "pr_limit", label: "Pull request limit", type: "number", min: 5, max: 60, help: "The newest 5 to 60 open pull requests are read." },
      { key: "include_alerts", label: "Try Dependabot alerts", type: "checkbox", disabled: !alertsReady, help: alertsReady ? "Adds known security problems, if the token may read them." : "This needs a GitHub token that was verified." },
    ];
  },
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before scanning dependencies.";
    const limit = Number(form.pr_limit);
    if (!Number.isInteger(limit) || limit < 5 || limit > 60) return "Pull request limit must be a whole number from 5 through 60.";
    return "";
  },
  serialize: (form, health) => ({ repo: form.repo.trim(), pr_limit: Number(form.pr_limit), include_alerts: Boolean(form.include_alerts) && Boolean(health.github_ready || health.github?.token_verified) }),
  formFromResult: (result) => ({ repo: result.repo || "" }),
  items: (result) => result?.items || [],
  mapItem: (item) => ({
    id: item.key || item.package_name,
    title: item.package_name || item.key || "Dependency",
    meta: [item.ecosystem, item.update_kind, item.runtime_impact].filter(Boolean).join(" · "),
    summary: item.summary || item.reasons?.[0],
    evidence: itemEvidence(item),
    links: itemLinks(item),
    tags: item.manifests || [],
    facts: [
      { label: "Recommendation", value: laneOf(item).label },
      { label: "Update kind", value: value(item.update_kind) },
      { label: "Runtime impact", value: value(item.runtime_impact) },
      { label: "Staleness", value: `${item.stale_days || 0} ${item.stale_days === 1 ? "day" : "days"}` },
      { label: "Pull requests", value: item.pull_requests?.length || 0 },
      { label: "Alerts", value: item.alerts?.length || 0 },
    ],
    source: item.source || item.ecosystem,
    score: item.score || 0,
    status: laneOf(item).label,
    recommendation: item.recommendation,
    ecosystem: item.ecosystem || "unknown",
    impact: item.runtime_impact || "unknown",
    staleDays: item.stale_days || 0,
    tone: { bad: "hot", warn: "warn", good: "ok" }[laneOf(item).tone],
  }),
  dashboard: {
    defaultView: { recommendation: "all", ecosystem: "all", impact: "all", sort: "risk" },
    initialCount: 6,
    itemLabel: "dependencies",
    filters: (items, view) => [
      { key: "recommendation", label: "Decision", value: view.recommendation, options: [{ value: "all", label: "All" }, { value: "update_now", label: "Update now" }, { value: "watch", label: "Watch" }, { value: "ignore_for_now", label: "Ignore for now" }] },
      { key: "ecosystem", label: "Ecosystem", value: view.ecosystem, options: choices(items.map((item) => item.ecosystem)) },
      { key: "impact", label: "Impact", value: view.impact, options: choices(items.map((item) => item.impact)) },
    ],
    filterItem: (item, view) => (view.recommendation === "all" || item.recommendation === view.recommendation) && (view.ecosystem === "all" || item.ecosystem === view.ecosystem) && (view.impact === "all" || item.impact === view.impact),
    sortItems: (left, right, sort) => {
      if (sort === "recommendation") return rankOf(right) - rankOf(left) || right.score - left.score || right.staleDays - left.staleDays;
      if (sort === "stale") return right.staleDays - left.staleDays || right.score - left.score;
      if (sort === "package") return left.title.localeCompare(right.title) || right.score - left.score;
      return right.score - left.score || rankOf(right) - rankOf(left) || right.staleDays - left.staleDays;
    },
    sortOptions: [
      { value: "risk", label: "Risk first" },
      { value: "recommendation", label: "Recommendation" },
      { value: "stale", label: "Stalest first" },
      { value: "package", label: "Package name" },
    ],
  },
  targetSubtitle: (result) => result ? countLabel(result.metrics?.tracked_items, "tracked dependency", "tracked dependencies") : "Dependency intake",
  historyTitle: (entry) => entry.repo,
  historySummary: (entry) => entry.summary,
  historyMeta: (entry) => `${entry.tracked_items || 0} tracked · ${entry.update_now || 0} now · ${entry.watch || 0} watch · ${entry.ignore_for_now || 0} ignore`,
  historyIdentity: (entry) => `scan ${String(entry.id || "unknown").slice(0, 8)}`,
  historyBadges: (entry) => [
    { label: `${entry.update_now || 0} now`, tone: entry.update_now ? "hot" : "neutral" },
    { label: `${entry.watch || 0} watch`, tone: entry.watch ? "warn" : "neutral" },
    { label: `${entry.ignore_for_now || 0} ignore`, tone: entry.ignore_for_now ? "ok" : "neutral" },
  ],
  historyDashboard: {
    defaultView: { pressure: "all", repo: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, summary, pressure…",
    filters: (entries, view) => [
      { key: "pressure", label: "Pressure", value: view.pressure, options: [{ value: "all", label: "All" }, { value: "now", label: "Update now" }, { value: "watch", label: "Watch" }, { value: "defer", label: "Defer" }] },
      { key: "repo", label: "Repository", value: view.repo, options: choices(entries.map((entry) => entry.repo)) },
    ],
    filterEntry: (entry, view) => {
      const pressureMatches = view.pressure === "all" || (view.pressure === "now" && entry.update_now > 0) || (view.pressure === "watch" && entry.update_now === 0 && entry.watch > 0) || (view.pressure === "defer" && entry.update_now === 0 && entry.watch === 0);
      return pressureMatches && (view.repo === "all" || entry.repo === view.repo);
    },
    sortEntries: (left, right, sort) => {
      if (sort === "oldest") return new Date(left.created_at) - new Date(right.created_at);
      if (sort === "repo") return left.repo.localeCompare(right.repo) || new Date(right.created_at) - new Date(left.created_at);
      if (sort === "pressure") return (right.update_now || 0) - (left.update_now || 0) || (right.watch || 0) - (left.watch || 0) || new Date(right.created_at) - new Date(left.created_at);
      if (sort === "tracked") return (right.tracked_items || 0) - (left.tracked_items || 0) || new Date(right.created_at) - new Date(left.created_at);
      return new Date(right.created_at) - new Date(left.created_at);
    },
    sortOptions: [
      { value: "newest", label: "Newest first" },
      { value: "oldest", label: "Oldest first" },
      { value: "pressure", label: "Highest pressure" },
      { value: "tracked", label: "Most tracked" },
      { value: "repo", label: "Repository" },
    ],
  },
  headline: (app) => headline(app.result),
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
