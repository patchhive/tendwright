// What a scan found, in the words and places of the page.
import { scopeLabel, targetMode } from "./scope.js";

export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;
export const markerCount = (repo) => Number(repo.todo_count || 0) + Number(repo.fixme_count || 0);
export const duplicateCount = (repo) => repo.duplicate_candidates?.length || 0;
export const recurringCount = (repo) => repo.recurring_bug_clusters?.length || 0;
export const score = (repo) => Math.round(Number(repo?.priority_score || 0));
/** The server's own order for equal scores, each with the words for it. */
const TIES = [
  ["stale_bug_issues", (repo) => `more stale bug reports (${repo.stale_bug_issues || 0})`],
  ["stale_issues", (repo) => `more stale issues (${repo.stale_issues || 0})`],
  ["stars", (repo) => `more stars (${repo.stars || 0})`],
];
export const TIE_RULE = "Equal scores go by stale bug reports, then stale issues, then stars.";
export const byPriority = (repos = []) => [...repos].sort((left, right) => Number(right.priority_score || 0) - Number(left.priority_score || 0)
  || TIES.reduce((found, [key]) => found || Number(right[key] || 0) - Number(left[key] || 0), 0) || left.full_name.localeCompare(right.full_name));

/** Why a repository stands before the next one, when the score that people see is the same. */
export function tieReason(repo, repos) {
  const ranked = byPriority(repos);
  const next = ranked[ranked.findIndex((other) => other.full_name === repo.full_name) + 1];
  if (!next || score(next) !== score(repo)) return "";
  const exact = (one) => Number(one.priority_score || 0);
  if (exact(repo) !== exact(next)) return `It stands before ${next.full_name} by less than a point: ${exact(repo).toFixed(1)} and ${exact(next).toFixed(1)}.`;
  const why = TIES.find(([key]) => Number(repo[key] || 0) !== Number(next[key] || 0));
  return `${next.full_name} has the same score. This one comes first because ${why ? `it has ${why[1](repo)}` : "of its name"}.`;
}

export function triggerLabel(value) {
  return value === "schedule" || value === "scheduled" ? "scheduled" : !value || value === "manual" || value === "operator" ? "operator run" : value;
}

/** How a repository moved since the last scan that can be compared. Each has its own sign. */
export const TRENDS = {
  new: { label: "New", sign: "+", tone: "warn" },
  rising: { label: "Rising", sign: "▲", tone: "bad" },
  improving: { label: "Improving", sign: "▼", tone: "good" },
  steady: { label: "Steady", sign: "=", tone: "neutral" },
  baseline: { label: "First look", sign: "", tone: "neutral" },
};
export const trendOf = (repo) => TRENDS[repo.trend?.status] || TRENDS.baseline;

export function markers(repo) {
  const feeds = Number(Boolean(repo.todo_available)) + Number(Boolean(repo.fixme_available));
  if (!feeds) return "code search unavailable";
  return `${plural(markerCount(repo), "file")} with a TODO or FIXME${feeds < 2 ? ", partly searched" : ""}`;
}

export const signalCount = (repo) => Number(repo.stale_issues || 0) + Number(repo.unlabeled_issues || 0) + duplicateCount(repo) + recurringCount(repo) + markerCount(repo);

/**
 * Where each repository stands on the radar, in percent of its width. The distance from the
 * middle is the priority: 100 is the middle, 0 the edge. The direction means nothing, it only
 * keeps neighbors in the ranking apart.
 */
export function radar(repos) {
  const shares = (left, right) => (right ? shares(right, left % right) : left > 1);
  let step = Math.max(1, Math.round(repos.length * 0.38));
  while (shares(step, repos.length)) step += 1;
  const most = Math.max(1, ...repos.map(signalCount));
  return byPriority(repos).map((repo, index) => {
    const away = 13 + (1 - Math.min(100, Math.max(0, score(repo))) / 100) * 34;
    const angle = (index * step / repos.length) * 2 * Math.PI - 1.1;
    return { repo, rank: index + 1, x: 50 + away * Math.cos(angle), y: 50 + away * Math.sin(angle), size: Math.round(28 + 20 * Math.sqrt(signalCount(repo) / most)) };
  });
}

/** Two discovery scans can hold different repositories. Totals are compared only when most are the same. */
export function comparison(trend) {
  if (!trend) return null;
  const shared = Math.max(Number(trend.comparable_repos || 0), Number(trend.rising_repos || 0) + Number(trend.improving_repos || 0) + Number(trend.steady_repos || 0));
  const larger = shared + Math.max(Number(trend.new_repos || 0), Number(trend.dropped_repos || 0));
  return { shared, same: Boolean(trend.cohort_comparable) || (shared > 0 && shared * 2 >= larger) };
}

export const signed = (value) => (value === null || value === undefined ? null : Number(value) > 0 ? `+${value}` : String(value));

export function headline(result) {
  if (!result) return null;
  const top = byPriority(result.repos)[0];
  const scope = targetMode(result) === "direct" ? "" : ` out of ${plural(result.repos?.length, "repository", "repositories")}`;
  if (!top || score(top) === 0) return { title: "Nothing calls for attention", lead: `${result.warnings?.length ? "But the scan could not read everything. " : ""}SignalHive ranks what it finds. It never changes a repository.` };
  const why = [...(top.score_breakdown || [])].filter((factor) => factor.impact > 0).sort((left, right) => right.impact - left.impact).slice(0, 2).map((factor) => factor.label.toLowerCase());
  return {
    title: `${top.full_name.split("/").pop()} needs you first`,
    lead: `${top.full_name} ranks highest${scope}, with ${score(top)} of 100.${why.length ? ` Mostly because of ${why.join(" and ")}.` : ""}`,
  };
}

export function scanMarkdown(scan) {
  if (!scan) return "";
  const lines = [
    `# SignalHive scan · ${scopeLabel(scan.params)}`, "",
    `SignalHive found **${plural(scan.summary?.total_signals, "maintenance signal")}** across **${plural(scan.summary?.total_repos, "repository", "repositories")}**.`, "",
    `- Scan: ${scan.id}`, `- Trigger: ${triggerLabel(scan.trigger_type)}`, `- Top repository: ${scan.summary?.top_repo || "none"}`, `- Warnings: ${scan.warnings?.length || 0}`,
  ];
  if (scan.repos?.length) lines.push("", "## Ranked repositories", "", ...byPriority(scan.repos).map((repo) => `- **${repo.full_name}**: ${score(repo)}/100 · ${repo.stale_issues || 0} stale · ${plural(duplicateCount(repo), "duplicate candidate")} · ${markers(repo)}`));
  if (scan.warnings?.length) lines.push("", "## Scan warnings", "", ...scan.warnings.map((warning) => `- ${warning}`));
  lines.push("", "*SignalHive by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
