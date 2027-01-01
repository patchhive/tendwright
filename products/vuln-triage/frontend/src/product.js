import { LockOpen } from "lucide-react";
import { choices, plainText } from "@patchhivehq/ui";
import { ChecksDetails, SourcesDetails } from "./details.jsx";
import { bandOf, daysOpen, fullyRead, headline, isDependency, keyOf, likelihoodOf, nameOf, ownerOf, plural, rangeOf, roomOf, safeFrom, scoreParts, severityOf, severityRank } from "./locks.js";
import { Workspace } from "./workspace.jsx";

const TONES = { bad: "hot", warn: "warn" };
const time = (value) => new Date(value).getTime() || 0;

function evidenceOf(finding) {
  const made = scoreParts(finding);
  return [
    finding.next_action,
    made && `Score ${finding.score}: ${made.parts.map((part) => `${part.label} (${part.points > 0 ? "+" : ""}${part.points})`).join(", ")}${made.sum > 100 ? ". The score stops at 100" : ""}`,
    ...(finding.evidence || []),
  ].filter(Boolean);
}

export const config = {
  productKey: "vuln-triage",
  name: "VulnTriage",
  subtitle: "security queue",
  icon: LockOpen,
  workspaceLabel: "Triage",
  queueLabel: "Every alert",
  description: "Reads GitHub’s code scanning and Dependabot alerts, and shows which one to fix first and why.",
  runLabel: "Run scan",
  runningLabel: "Scanning…",
  actionPath: "/scan/github/findings",
  formTitle: "Choose a repository",
  sourceHelp: "VulnTriage reads the open security alerts that GitHub has for a repository. It never changes the repository.",
  searchPlaceholder: "Search CVE, file, package…",
  emptyLabel: "No open alerts in what this scan read.",
  defaultForm: { repo: "", include_code_scanning: true, include_dependency_alerts: true },
  fields: [
    { key: "repo", label: "Repository", placeholder: "owner/repository", primary: true },
    { key: "include_code_scanning", label: "Code scanning alerts", type: "checkbox", help: "Weak spots in the code itself." },
    { key: "include_dependency_alerts", label: "Dependabot alerts", type: "checkbox", help: "Known problems in the packages it uses." },
  ],
  validate: (form) => {
    if (!/^[^/\s]+\/[^/\s]+$/.test(form.repo?.trim() || "")) return "Enter a repository in owner/name format before running a scan.";
    return form.include_code_scanning || form.include_dependency_alerts ? "" : "Turn on code scanning alerts, Dependabot alerts or both.";
  },
  serialize: (form) => ({ repo: form.repo.trim(), include_code_scanning: Boolean(form.include_code_scanning), include_dependency_alerts: Boolean(form.include_dependency_alerts) }),
  formFromResult: (result) => ({ repo: result.repo || "" }),
  items: (result) => result?.findings || [],
  mapItem: (finding) => ({
    id: keyOf(finding),
    finding,
    title: nameOf(finding),
    meta: [finding.title, finding.location, finding.package_name, finding.ecosystem, ...(finding.identifiers || [])].filter(Boolean).join(" "),
    summary: finding.summary,
    evidence: evidenceOf(finding),
    links: [finding.html_url && { label: "Open the alert", url: finding.html_url }, ...[...new Set(finding.references || [])].filter((url) => url !== finding.html_url).map((url, index) => ({ label: `Reference ${index + 1}`, url }))].filter(Boolean),
    tags: finding.identifiers || [],
    facts: [
      { label: "Severity", value: severityOf(finding) },
      { label: "Score", value: finding.score },
      { label: "Where it runs (a guess)", value: roomOf(finding).id === "unknown" ? "Unknown" : roomOf(finding).title },
      { label: "Likely owner", value: ownerOf(finding) },
      { label: "Location", value: finding.location || "Unknown" },
      ...(isDependency(finding) ? [
        { label: "Ecosystem", value: finding.ecosystem || "Unknown" },
        { label: "Affected versions", value: rangeOf(finding) || "Unknown" },
        { label: "Safe from", value: safeFrom(finding) || "No safe version is known" },
        { label: "Attack within 30 days", value: likelihoodOf(finding) },
      ] : []),
      { label: "Open for", value: daysOpen(finding) === null ? null : plural(daysOpen(finding), "day") },
      { label: "Last change", value: finding.created_at ? new Date(finding.created_at).toLocaleDateString() : null },
    ],
    source: finding.tool_name || (isDependency(finding) ? "Dependabot" : "Code scanning"),
    score: finding.score || 0,
    status: bandOf(finding).label,
    band: bandOf(finding).view,
    owner: ownerOf(finding),
    severity: severityOf(finding),
    tone: TONES[bandOf(finding).tone] || "neutral",
  }),
  dashboard: {
    defaultView: { status: "all", priority: "all", owner: "all", severity: "all", grouping: "dependencies", sort: "score-desc" },
    initialCount: 6,
    itemLabel: "alerts",
    // "New" needs the scan before this one, so the workspace filters on `status` itself.
    filters: (items, view) => [
      { key: "status", label: "Status", value: view.status, options: [{ value: "all", label: "All open" }, { value: "new", label: "New since the last scan" }, { value: "seen", label: "Seen before" }] },
      { key: "priority", label: "Priority", value: view.priority, options: [{ value: "all", label: "All" }, { value: "fix now", label: "Fix now" }, { value: "plan next", label: "Plan next" }, { value: "watch", label: "Watch" }] },
      { key: "severity", label: "Severity", value: view.severity, options: [{ value: "all", label: "All" }, ...["critical", "high", "medium", "low", "unknown"].map((value) => ({ value, label: value }))] },
      { key: "owner", label: "Owner", value: view.owner, options: choices(items.map((item) => item.owner)) },
      { key: "grouping", label: "Show", value: view.grouping, options: [{ value: "dependencies", label: "One row for each package" }, { value: "individual", label: "One row for each alert" }] },
    ],
    filterItem: (item, view) => (view.priority === "all" || item.band === view.priority) && (view.owner === "all" || item.owner === view.owner) && (view.severity === "all" || item.severity === view.severity || (view.severity === "moderate" && item.severity === "medium")),
    sortItems: (left, right, sort) => {
      const byScore = right.score - left.score || severityRank(right.finding) - severityRank(left.finding);
      if (sort === "score-asc") return left.score - right.score;
      if (sort === "severity-desc") return severityRank(right.finding) - severityRank(left.finding) || byScore;
      if (sort === "priority-desc") return ["fix now", "plan next", "watch"].indexOf(left.band) - ["fix now", "plan next", "watch"].indexOf(right.band) || byScore;
      if (sort === "newest") return time(right.finding.created_at) - time(left.finding.created_at) || byScore;
      if (sort === "longest") return (daysOpen(right.finding) ?? -1) - (daysOpen(left.finding) ?? -1) || byScore;
      if (sort === "owner") return left.owner.localeCompare(right.owner) || byScore;
      return byScore;
    },
    sortOptions: [
      { value: "score-desc", label: "Highest score" },
      { value: "score-asc", label: "Lowest score" },
      { value: "severity-desc", label: "Severity" },
      { value: "priority-desc", label: "Priority" },
      { value: "newest", label: "Last changed" },
      { value: "longest", label: "Open the longest" },
      { value: "owner", label: "Owner" },
    ],
  },
  targetSubtitle: (result) => (result ? plural(result.findings?.length, "open alert") : "Security alerts"),
  historyTitle: (entry) => entry.repo,
  historySummary: (entry) => plainText(entry.summary),
  historyMeta: (entry) => `${entry.fix_now || 0} fix now · ${entry.plan_next || 0} plan next · ${entry.watch || 0} watch · ${entry.code_scanning_alerts || 0} code · ${entry.dependency_alerts || 0} dependency`,
  historyIdentity: (entry) => `scan ${String(entry.id || "unknown").slice(0, 8)}`,
  historyBadges: (entry) => [
    entry.fix_now ? { label: `${entry.fix_now} fix now`, tone: "hot" }
      : !fullyRead(entry) ? { label: "Not everything read", tone: "warn" }
        : entry.plan_next ? { label: `${entry.plan_next} plan next`, tone: "warn" }
          : entry.tracked_findings ? { label: `${entry.watch} watch`, tone: "neutral" } : { label: "Nothing open", tone: "ok" },
  ],
  historyDashboard: {
    defaultView: { repo: "all", urgency: "all", feed: "all", sort: "newest" },
    initialCount: 6,
    searchPlaceholder: "Search repository, summary, scan ID…",
    filters: (entries, view) => [
      { key: "repo", label: "Repository", value: view.repo, options: choices(entries.map((entry) => entry.repo)) },
      { key: "urgency", label: "Urgency", value: view.urgency, options: [{ value: "all", label: "All" }, { value: "fix-now", label: "Has fix now" }, { value: "plan-next", label: "Has plan next" }, { value: "watch-only", label: "Watch only" }] },
      { key: "feed", label: "Alerts from", value: view.feed, options: [{ value: "all", label: "All" }, { value: "code", label: "Code scanning" }, { value: "dependencies", label: "Dependabot" }] },
    ],
    filterEntry: (entry, view) => (view.repo === "all" || entry.repo === view.repo)
      && (view.urgency === "all" || (view.urgency === "fix-now" && entry.fix_now > 0) || (view.urgency === "plan-next" && entry.plan_next > 0) || (view.urgency === "watch-only" && !entry.fix_now && !entry.plan_next))
      && (view.feed === "all" || (view.feed === "code" && entry.code_scanning_alerts > 0) || (view.feed === "dependencies" && entry.dependency_alerts > 0)),
    sortEntries: (left, right, sort) => {
      const newest = time(right.created_at) - time(left.created_at);
      if (sort === "oldest") return -newest;
      if (sort === "tracked-desc") return (right.tracked_findings || 0) - (left.tracked_findings || 0) || newest;
      if (sort === "fix-now-desc") return (right.fix_now || 0) - (left.fix_now || 0) || newest;
      if (sort === "repo") return left.repo.localeCompare(right.repo) || newest;
      return newest;
    },
    sortOptions: [
      { value: "newest", label: "Newest first" },
      { value: "oldest", label: "Oldest first" },
      { value: "fix-now-desc", label: "Most fix now" },
      { value: "tracked-desc", label: "Most alerts" },
      { value: "repo", label: "Repository" },
    ],
  },
  headline: (app) => headline(app.result),
  Workspace,
  ChecksDetails,
  SourcesDetails,
};
