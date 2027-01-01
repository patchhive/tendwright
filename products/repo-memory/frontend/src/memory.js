// Lessons, what they come from, and the files and guardrails they touch.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;
export const sameRepository = (left, right) => String(left || "").toLowerCase() === String(right || "").toLowerCase();

const KINDS = { review_rule: "Review habit", testing_expectation: "Testing habit", hotspot: "Busy place", failure_pattern: "Failure", reviewer_profile: "Reviewer", maintainer_profile: "Maintainer" };
export const kindLabel = (kind) => KINDS[kind] || String(kind || "Memory").replaceAll("_", " ").replace(/^./, (letter) => letter.toUpperCase());

/** What a person decided about a lesson. */
export const STANDINGS = {
  policy: { label: "Pinned rule", tone: "good", action: "Pin as a rule" },
  signal: { label: "Hint", tone: "neutral", action: "Keep as a hint" },
  suppressed: { label: "Muted", tone: "warn", action: "Mute" },
};
export const standingOf = (entry) => STANDINGS[entry.disposition] || STANDINGS.signal;

/** A busy place counts pull requests only when it has links to them. Older ones counted touches. */
export function frequency(entry) {
  const count = entry.frequency || 0;
  if (entry.kind !== "hotspot") return ["Seen", plural(count, "time")];
  return (entry.evidence || []).some((item) => item.url) ? ["Changed by", plural(count, "merged pull request")] : ["Changed", plural(count, "time")];
}

export function evidenceLines(entry) {
  const lines = (entry.evidence || []).map((item) => [item.source_type, item.title, item.path, item.excerpt].filter(Boolean).join(" · "));
  return entry.kind === "hotspot" && !lines.length ? ["This lesson is older than linked evidence. Learn from the repository again to see the pull requests behind it."] : lines;
}

export const byStrength = (entries = []) => [...entries].sort((left, right) => Number(right.pinned || 0) - Number(left.pinned || 0) || (right.confidence || 0) - (left.confidence || 0) || (right.frequency || 0) - (left.frequency || 0));

const touches = (rule, path) => path === rule || path.startsWith(`${rule.replace(/\/$/, "")}/`);

/** One lesson in the middle: its sources on one side, its files and guardrails on the other. */
export function lessonGraph(entry, guardrails = [], most = 6) {
  const sources = new Map();
  const files = new Map();
  for (const item of entry.evidence || []) {
    // FailGuard gives every piece the same title, so its words say more.
    const key = (/^failguard/.test(item.source_type) && (item.excerpt || item.path)) || item.title || item.url || item.path || "Evidence";
    const source = sources.get(key) || { key, type: item.source_type, url: "", excerpt: "", files: new Set(), count: 0 };
    source.count += 1;
    source.url ||= item.url || "";
    source.excerpt ||= item.excerpt || "";
    if (item.path) { source.files.add(item.path); files.set(item.path, (files.get(item.path) || 0) + 1); }
    sources.set(key, source);
  }
  const places = [...files].map(([path, count]) => ({ path, count })).sort((left, right) => right.count - left.count || left.path.localeCompare(right.path));
  const guards = guardrails.filter((rail) => sameRepository(rail.repo, entry.repo) && (rail.memory_ref === entry.memory_ref || (rail.affected_paths || []).some((rule) => places.some((place) => touches(rule, place.path)))))
    .map((rail) => ({ rail, own: rail.memory_ref === entry.memory_ref }));
  const list = [...sources.values()].map((source) => ({ ...source, files: [...source.files] }));
  return { sources: list.slice(0, most), moreSources: Math.max(0, list.length - most), files: places.slice(0, most), moreFiles: Math.max(0, places.length - most), guards: guards.slice(0, 3), moreGuards: Math.max(0, guards.length - 3) };
}

export function headline(result) {
  if (!result) return null;
  const { entries = [], summary = {} } = result;
  const gap = summary.partial_read_warnings ? " Some of its history could not be read." : "";
  if (!entries.length) return { title: `Nothing to remember about ${result.repo} yet`, lead: `RepoMemory read ${plural(summary.merged_prs_analyzed, "merged pull request")} and found no pattern strong enough.${gap}` };
  const count = entries.length;
  return { title: `${plural(count, "lesson")} from ${result.repo}`, lead: `The strongest one: ${byStrength(entries)[0].title}.${gap}` };
}

export function runMarkdown(result) {
  const { entries = [], summary = {} } = result;
  const lines = [
    `# RepoMemory, learned from ${result.repo}`, "", summary.top_memory || "No strong lesson was found.", "",
    `- Run: ${result.id}`, `- Merged PRs analyzed: ${summary.merged_prs_analyzed || 0}`, `- Review feedback items: ${summary.review_feedback_items || 0}`, `- Closed issues analyzed: ${summary.closed_issues_analyzed || 0}`, `- Partial reads: ${summary.partial_read_warnings || 0}`, `- Memories created: ${summary.memories_created || 0}`, `- Conventions: ${summary.conventions || 0}`, `- Failure patterns: ${summary.failures || 0}`, `- Hotspots: ${summary.hotspots || 0}`,
  ];
  if (entries.length) lines.push("", "## Lessons", "", ...entries.map((entry) => `- **${entry.title}**: ${entry.prompt_line}`));
  lines.push("", "*RepoMemory by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
