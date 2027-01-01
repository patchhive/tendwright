// Findings as a map: folders are territories, files are tiles, and lines are places in a file.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;

export const STRENGTHS = [{ id: "high", label: "High confidence", short: "Strong evidence", tone: "good" }, { id: "medium", label: "Review candidate", short: "Look closer first", tone: "warn" }];
export const EFFORTS = [{ id: "low", label: "Small job" }, { id: "medium", label: "Medium job" }, { id: "high", label: "Big job" }];
export const strengthOf = (finding) => STRENGTHS.find((strength) => strength.id === finding.safety) || { id: "", label: "Unranked", short: "Unranked", tone: "neutral" };
const KINDS = { long_function: "Long function", large_file: "Large file", repeated_literal: "Repeated value", repeated_validation: "Repeated check" };
export const kindLabel = (kind) => KINDS[kind] || String(kind || "Unknown").replaceAll("_", " ").replace(/^./, (letter) => letter.toUpperCase());
const rank = (finding) => ({ high: 2, medium: 1 })[finding.safety] || 0;
export const byPriority = (findings = []) => [...findings].sort((left, right) => rank(right) - rank(left) || (right.score || 0) - (left.score || 0) || String(left.path).localeCompare(String(right.path)));

export const idOf = (finding) => finding.id || `${finding.kind}-${finding.path}-${finding.line_start}`;
export const nameOf = (path) => String(path || "").split("/").pop() || "Unknown file";
const folderOf = (path) => String(path || "").split("/").slice(0, -1).join("/");
export const isGitHub = (path) => /^[^/\s]+\/[^/\s]+$/.test(path || "");

export function lineRange(finding) {
  const [start, end] = [Number(finding.line_start || 0), Number(finding.line_end || 0)];
  if (!start) return "the whole file";
  return end && end !== start ? `lines ${start} to ${end}` : `line ${start}`;
}

/** One territory for each folder with findings, and one tile for each file in it. */
export function territories(findings = []) {
  const files = new Map();
  for (const finding of byPriority(findings)) files.set(finding.path, [...(files.get(finding.path) || []), finding]);
  const folders = new Map();
  for (const [path, list] of files) folders.set(folderOf(path), [...(folders.get(folderOf(path)) || []), { path, findings: list, best: list[0] }]);
  const count = (folder) => folder.files.reduce((sum, file) => sum + file.findings.length, 0);
  return [...folders].map(([folder, list]) => ({ folder: folder || "Top folder", files: list })).map((folder) => ({ ...folder, count: count(folder) })).sort((left, right) => right.count - left.count || left.folder.localeCompare(right.folder));
}

/** How many findings are in each corner of evidence against effort. */
export const corner = (findings, safety, effort) => findings.filter((finding) => finding.safety === safety && finding.effort === effort);
/** Everything that fits in neither row or column, so that the matrix never hides it. */
export const unranked = (findings) => findings.filter((finding) => !STRENGTHS.some(({ id }) => id === finding.safety) || !EFFORTS.some(({ id }) => id === finding.effort));

/** Bars on a ruler of lines. The length of a file is known only when a finding covers all of it. */
export function ruler(findings) {
  const placed = findings.filter((finding) => Number(finding.line_start) > 0).map((finding) => ({ finding, from: Number(finding.line_start), to: Math.max(Number(finding.line_end) || 0, Number(finding.line_start)) }));
  const whole = findings.find((finding) => finding.kind === "large_file" && Number(finding.line_end) > 1);
  const last = Math.max(1, ...placed.map((bar) => bar.to));
  const lanes = [];
  for (const bar of placed.sort((left, right) => left.from - right.from || right.to - left.to)) {
    // Short marks need room on the page, not only in the file.
    const needed = bar.from - last * 0.01;
    let lane = lanes.findIndex((end) => end < needed);
    if (lane < 0) lane = lanes.push(0) - 1;
    lanes[lane] = Math.max(bar.to, bar.from + last * 0.02);
    bar.lane = lane;
    bar.left = ((bar.from - 1) / last) * 100;
    bar.width = ((bar.to - bar.from + 1) / last) * 100;
  }
  return { bars: placed, lanes: lanes.length, last, complete: Boolean(whole) && Number(whole.line_end) === last };
}

export function headline(result) {
  if (!result) return null;
  const { metrics = {}, opportunities = [] } = result;
  const name = result.repo_name || result.repo_path || "this repository";
  if (!opportunities.length && !metrics.opportunities) return { title: `${name} looks tidy`, lead: `${plural(metrics.files_scanned, "file")} read, nothing worth a cleanup.${result.warnings?.length ? " Not everything could be read." : ""}` };
  const easy = corner(opportunities, "high", "low");
  const first = byPriority(opportunities)[0];
  const total = metrics.opportunities ?? opportunities.length;
  return {
    title: easy.length ? `${plural(easy.length, "easy win")} in ${name}` : `No easy wins in ${name}`,
    lead: `${first ? `Start with ${nameOf(first.path)}. ` : ""}${plural(total, "place")} could be cleaner, in ${plural(metrics.files_scanned, "file")} that RefactorScout read.`,
  };
}

export function scanMarkdown(scan) {
  const { metrics = {}, opportunities = [], warnings = [] } = scan || {};
  const lines = [
    `# RefactorScout scan for ${scan?.repo_name || scan?.repo_path || "repository"}`, "", scan?.summary || "RefactorScout cleanup scan.", "",
    `- Source: ${scan?.repo_path || "unknown"}`, `- Files scanned: ${metrics.files_scanned || 0}`, `- Files skipped: ${metrics.files_skipped || 0}`, `- Opportunities: ${metrics.opportunities || 0}`, `- Opportunities retained: ${metrics.returned_opportunities || opportunities.length}`, `- High-confidence candidates: ${metrics.high_safety || 0}`, `- Candidates needing closer review: ${metrics.medium_safety || 0}`,
  ];
  if (opportunities.length) lines.push("", "## Ranked opportunities", "", ...opportunities.slice(0, 10).flatMap((finding, index) => [`${index + 1}. **${finding.title}**: ${finding.summary}`, `   - ${finding.path}, ${lineRange(finding)}, ${kindLabel(finding.kind)}, ${strengthOf(finding).label}, score ${finding.score}`, `   - Review guidance: ${finding.suggestion}`]));
  if (warnings.length) lines.push("", "## Scan warnings", "", ...warnings.map((warning) => `- ${warning}`));
  lines.push("", "*RefactorScout by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
