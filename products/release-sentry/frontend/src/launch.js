// The launch decision: what each station says, and what changed between two checks.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;

const DECISIONS = {
  ready: { word: "Go", tone: "good", title: "is go for launch" },
  watch: { word: "Wait", tone: "warn", title: "needs a look before launch" },
  hold: { word: "No go", tone: "bad", title: "is not ready to launch" },
};
export const decisionOf = (decision) => DECISIONS[String(decision || "").toLowerCase()] || { word: decision || "Unknown", tone: "neutral", title: "has no decision" };

const STATIONS = { pass: { word: "Go", tone: "good", rank: 2 }, warn: { word: "Look", tone: "warn", rank: 1 }, block: { word: "No go", tone: "bad", rank: 0 } };
export const stationOf = (status) => STATIONS[String(status || "").toLowerCase()] || { word: status || "Unknown", tone: "neutral", rank: 3 };
/** The names of tones that a finding uses. */
export const findingTone = (tone) => ({ bad: "hot", warn: "warn", good: "ok" })[tone] || "neutral";

export const targetOf = (run) => run?.target_tag || run?.target_version || "The next release";
const same = (left, right) => String(left || "").toLowerCase() === String(right || "").toLowerCase();

/** Checks of the same repository, branch, version and tag, newest first. */
export function attempts(entries, result) {
  return entries.filter((entry) => same(entry.repo, result.repo) && same(entry.branch, result.branch) && same(entry.target_version, result.target_version) && same(entry.target_tag, result.target_tag))
    .sort((left, right) => new Date(right.created_at) - new Date(left.created_at));
}

export const keyOf = (check) => check.key || check.label;

/** What each station said this time and the time before. */
export function changes(now, before) {
  if (!before) return null;
  const old = new Map((before.checks || []).map((check) => [keyOf(check), check]));
  const list = [];
  for (const check of now.checks || []) {
    const last = old.get(keyOf(check));
    old.delete(keyOf(check));
    if (!last) list.push({ key: keyOf(check), label: check.label, to: check.status, kind: "new", detail: check.detail });
    else if (last.status !== check.status) list.push({ key: keyOf(check), label: check.label, from: last.status, to: check.status, kind: stationOf(check.status).rank > stationOf(last.status).rank ? "better" : "worse", detail: check.detail });
    else if (last.detail !== check.detail) list.push({ key: keyOf(check), label: check.label, from: last.status, to: check.status, kind: "detail", detail: check.detail, was: last.detail });
  }
  for (const check of old.values()) list.push({ key: keyOf(check), label: check.label, from: check.status, kind: "gone", detail: "This station was not asked this time." });
  const order = { worse: 0, better: 1, new: 2, gone: 3, detail: 4 };
  return list.sort((left, right) => order[left.kind] - order[right.kind]);
}

/** Runs that neither passed, failed nor still run. Older checks did not save this number. */
export function workflowNeutral(metrics = {}) {
  if (metrics.workflow_neutral) return Number(metrics.workflow_neutral);
  if (metrics.workflow_runs === undefined) return null;
  return Math.max(0, metrics.workflow_runs - (metrics.workflow_successes || 0) - (metrics.workflow_failures || 0) - (metrics.workflow_pending || 0));
}

export function headline(result) {
  if (!result) return null;
  const { checks = [], warnings = [] } = result;
  const names = (status) => checks.filter((check) => check.status === status).map((check) => check.label);
  const [blocked, warned] = [names("block"), names("warn")];
  const lead = blocked.length ? `${blocked.join(", ")} ${blocked.length === 1 ? "says" : "say"} no go.` : warned.length ? `Nothing blocks it. ${warned.join(", ")} ${warned.length === 1 ? "needs" : "need"} a look.` : `All ${plural(checks.length, "station")} ${checks.length === 1 ? "says" : "say"} go.`;
  return { title: `${targetOf(result)} ${decisionOf(result.decision).title}`, lead: warnings.length ? `${lead} Not everything could be read.` : lead };
}

export function checkMarkdown(result) {
  const { checks = [], metrics = {}, warnings = [] } = result;
  const lines = [
    `# Release check for ${result.repo} ${result.target_tag || result.target_version || ""}`.trim(), "", `**${decisionOf(result.decision).word}**, ${result.score ?? "unknown"} of 100. ${result.summary || ""}`.trim(), "",
    `- Branch: ${result.branch || "default branch"}`, `- Version: ${result.target_version || "not set"}`, `- Tag: ${result.target_tag || "not set"}`, `- Checked: ${result.created_at || "unknown"}`, `- Workflow runs: ${metrics.workflow_runs ?? "unknown"}, failed: ${metrics.workflow_failures ?? "unknown"}`, `- Open blockers: ${metrics.release_blockers ?? "unknown"}`, "", "## Stations", "",
    ...[...checks].sort((left, right) => stationOf(left.status).rank - stationOf(right.status).rank).flatMap((check) => [`- [${stationOf(check.status).word}] ${check.label}: ${check.detail}`, ...(check.links || []).filter((link) => /^https?:/.test(link.url)).map((link) => `  - [${link.label}](${link.url})`)]),
  ];
  if (warnings.length) lines.push("", "## Not read", "", ...warnings.map((warning) => `- ${warning}`));
  lines.push("", "*ReleaseSentry by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
