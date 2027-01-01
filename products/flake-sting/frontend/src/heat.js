// Flaky signals across saved scans, and the two answers of one of them.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;
export const nameOf = (signal) => signal.step_name || signal.job_name || signal.workflow_name || "Unnamed test";
export const keyOf = (signal) => signal.key || [signal.kind, signal.workflow_name, signal.job_name, signal.step_name].join(":");
export const placeOf = (signal) => [signal.workflow_name, signal.step_name ? signal.job_name : ""].filter(Boolean).join(" / ");
export const byRisk = (signals = []) => [...signals].sort((left, right) => rank(right.status) - rank(left.status) || (right.score || 0) - (left.score || 0) || (right.failure_count || 0) - (left.failure_count || 0));
const rank = (status) => ({ quarantine: 3, suspect: 2, watch: 2 })[status] || 1;

export const STATUSES = {
  quarantine: { label: "Quarantine candidate", tone: "bad" },
  suspect: { label: "Suspect", tone: "warn" },
  watch: { label: "Suspect", tone: "warn" },
};
export const statusOf = (signal) => STATUSES[signal.status] || { label: signal.status || "Signal", tone: "neutral" };
export const TRENDS = { rising: { label: "Rising", tone: "hot" }, improving: { label: "Improving", tone: "ok" }, shifted: { label: "Shifted", tone: "warn" }, steady: { label: "Steady", tone: "neutral" }, baseline: { label: "First scan", tone: "neutral" } };
export const signed = (value) => (value === null || value === undefined ? null : Number(value) > 0 ? `+${value}` : String(value));

const same = (left, right) => String(left || "").toLowerCase() === String(right || "").toLowerCase();

/** Saved scans that looked at the same repository, branch and workflow, newest first. */
export function sameScope(entries, result) {
  return entries.filter((entry) => same(entry.repo, result.repo) && same(entry.branch, result.branch) && same(entry.workflow_name, result.workflow_name))
    .sort((left, right) => new Date(right.created_at) - new Date(left.created_at));
}

/**
 * Rows of signals and columns of scans, oldest scan first. A cell is null when the scan saw no
 * flip, and "unknown" when the scan could not read everything, because then it may have missed one.
 */
export function heatmap(scans) {
  const columns = [...scans].sort((left, right) => new Date(left.created_at) - new Date(right.created_at));
  const rows = new Map();
  columns.forEach((scan, index) => {
    for (const signal of scan.signals || []) {
      const key = keyOf(signal);
      if (!rows.has(key)) rows.set(key, { key, cells: columns.map((column) => (column.warnings?.length ? "unknown" : null)) });
      const row = rows.get(key);
      row.signal = signal;
      row.last = index;
      row.cells[index] = signal;
    }
  });
  const seen = (row) => row.cells.filter((cell) => cell && cell !== "unknown").length;
  return { columns, rows: [...rows.values()].sort((left, right) => right.last - left.last || seen(right) - seen(left) || (right.signal.score || 0) - (left.signal.score || 0)) };
}

/** The workflow runs that a signal quotes, each with what it answered. */
export function answersOf(signal) {
  return (signal.evidence || []).map((entry) => {
    const text = String(entry);
    const outcome = text.match(/→\s*([^\s]+)/)?.[1] || "";
    return { run: text.match(/run #(\d+)/i)?.[1] || "", attempt: Number(text.match(/attempt (\d+)/i)?.[1] || 1), outcome, passed: outcome === "success", runner: text.match(/ on (.+?) · /)?.[1] || "", url: text.match(/https?:\/\/[^\s),]+/)?.[0] || "", text };
  });
}

export function links(signal) {
  const found = answersOf(signal).filter((answer) => answer.url).map(({ outcome, run, url }) => ({ label: run ? `Run #${run}${outcome ? ` · ${outcome}` : ""}` : "Workflow run", url }));
  return [...new Map(found.map((link) => [link.url, link])).values()];
}

export function headline(result) {
  if (!result) return null;
  const worst = byRisk(result.signals)[0];
  const partial = result.warnings?.length ? " But the scan could not read everything." : "";
  if (!worst) return { title: "No test contradicts itself", lead: `In ${plural(result.metrics?.completed_runs, "finished run")}, no test failed and passed on the same code.${partial}` };
  const more = (result.signals?.length || 0) - 1;
  return { title: `“${nameOf(worst)}” is not telling the truth`, lead: `On code that did not change it failed ${plural(worst.failure_count, "time")} and passed ${plural(worst.success_count, "time")}.${more ? ` ${plural(more, "other test does", "other tests do")} the same.` : ""}${partial}` };
}

export function scanMarkdown(scan) {
  const { metrics = {}, trend } = scan || {};
  const lines = [
    `# FlakeSting scan for ${scan?.repo || "repository"}`, "", scan?.summary || "FlakeSting workflow scan.", "",
    `- Branch: ${scan?.branch || "all branches"}`, `- Workflow filter: ${scan?.workflow_name || "all workflows"}`, `- Workflow runs: ${metrics.workflow_runs || 0}`, `- Completed runs: ${metrics.completed_runs || 0}`, `- Successful runs: ${metrics.successful_runs || 0}`, `- Failed runs: ${metrics.failed_runs || 0}`, `- Rerun-like runs: ${metrics.rerun_like_runs || 0}`, `- Flaky signals: ${metrics.flaky_signals || 0}`, `- Quarantine candidates: ${metrics.quarantine_candidates || 0}`,
  ];
  if (trend) lines.push("", "## Trend", "", `- Status: ${trend.status || "baseline"}`, `- Signal delta: ${signed(trend.flaky_signal_delta) ?? "unknown"}`, `- Quarantine delta: ${signed(trend.quarantine_delta) ?? "unknown"}`, `- Rerun delta: ${signed(trend.rerun_delta) ?? "unknown"}`, `- New signals: ${trend.new_signal_count || 0}`, `- Cleared signals: ${trend.cleared_signal_count || 0}`);
  if (scan?.signals?.length) lines.push("", "## Top signals", "", ...byRisk(scan.signals).slice(0, 8).map((signal) => `- [${signal.status || "signal"}] ${nameOf(signal)}: ${signal.summary || signal.evidence?.[0] || "No summary available."}`));
  if (scan?.warnings?.length) lines.push("", "## Warnings", "", ...scan.warnings.map((warning) => `- ${warning}`));
  lines.push("", "*FlakeSting by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
