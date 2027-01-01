// The checklist of one pull request, arranged for the review desk.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;
export const WHOLE = "The whole pull request";

/** "mixed" has both open and resolved threads, so its cell is half full. */
export const STATES = {
  open: { label: "Open", tone: "bad", fill: 0 },
  mixed: { label: "Partly done", tone: "warn", fill: 50 },
  resolved: { label: "Done", tone: "good", fill: 100 },
};
export const stateOf = (status) => STATES[status] || { label: status || "Unknown", tone: "neutral", fill: 0 };
const ORDER = { open: 0, mixed: 1 };
const order = (item) => ORDER[item.status] ?? 2;

export const placeOf = (item) => item.path_hints?.[0] || item.evidence?.find((entry) => entry.path)?.path || WHOLE;

/** Files with their items, those with the most open work first. Items keep their order. */
export function filesOf(items) {
  const files = new Map();
  for (const item of items) {
    const path = placeOf(item);
    files.set(path, [...(files.get(path) || []), item]);
  }
  return [...files].map(([path, list]) => ({ path, items: list, open: list.filter((item) => item.status !== "resolved").length }))
    .sort((left, right) => right.open - left.open || left.path.localeCompare(right.path));
}

export const byNeed = (items) => [...items].sort((left, right) => order(left) - order(right));

const names = (people) => (people.length > 1 ? `${people.slice(0, -1).join(", ")} and ${people.at(-1)}` : people[0]);

export function headline(result) {
  if (!result) return null;
  const left = (result.checklist || []).filter((item) => item.status !== "resolved");
  const pull = `${result.pr_title || result.repo} (#${result.pr_number})`;
  if (!left.length) {
    return result.status === "quiet"
      ? { title: "No changes requested", lead: `${pull} has no review feedback to act on. That says nothing about its tests or its risk.` }
      : { title: "Every requested change is resolved", lead: `${pull} has no open review feedback. That says nothing about its tests or its risk.` };
  }
  const people = [...new Set(left.flatMap((item) => item.commenter_logins || []))];
  return { title: `${plural(left.length, "thing")} left to fix`, lead: `${pull}${people.length ? `, asked by ${names(people)}` : ""}.` };
}

/** A later review of the same pull request, such as one that a GitHub event started. */
export function newerReview(entries, result) {
  const same = entries.filter((entry) => entry.pr_number === result.pr_number && entry.repo?.toLowerCase() === result.repo?.toLowerCase() && new Date(entry.created_at) > new Date(result.created_at));
  return same.sort((left, right) => new Date(right.created_at) - new Date(left.created_at))[0] || null;
}

export function reviewMarkdown(result) {
  if (result?.github_report?.report_markdown) return result.github_report.report_markdown;
  const { metrics = {} } = result || {};
  const lines = [
    `# ReviewBee checklist for ${result?.repo || "repository"} PR #${result?.pr_number || "?"}`, "", result?.summary || "ReviewBee pull request review summary.", "",
    `- Status: ${result?.status || "unknown"}`, `- Reviewers: ${metrics.reviewer_count || 0}`, `- Actionable threads: ${metrics.actionable_threads || 0}`, `- Open items: ${metrics.open_items || 0}`, `- Resolved items: ${metrics.resolved_items || 0}`,
  ];
  if (result?.checklist?.length) lines.push("", "## Checklist", "", ...result.checklist.map((item) => `- [${item.status === "resolved" ? "x" : " "}] **${item.title}**: ${item.summary || item.prompt_hint || "Review follow-up"}`));
  if (result?.prompt_suggestions?.length) lines.push("", "## Suggested prompts", "", ...result.prompt_suggestions.map((prompt) => `- ${prompt}`));
  lines.push("", "*ReviewBee by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
