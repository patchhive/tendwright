// Runs as Markdown, to paste somewhere else.
import { liveIssue, withQueueScores } from "./stream.js";
import { attemptStatus, money, phaseLabel, reasonLabel, reasonLines, statusLabel } from "./words.js";

const BY = "*RepoReaper by [PatchHive](https://github.com/patchhive)*";

export function scoutReport(report) {
  if (!report) return [];
  const { candidates = [], top_candidate: top } = report;
  const lines = [
    "", "## Scout assessment", "",
    `- **Recommendation:** ${report.recommendation || "None"}`,
    `- **Success band:** ${report.success_band || "Unknown"}`,
    `- **Risk:** ${report.risk || "Not stated"}`,
    "", report.summary || "No summary was given.",
  ];
  if (top?.title) lines.push("", "### Top candidate", "", `**${top.title}**`, "", `${top.repo || "Unknown repository"} · ${top.score ?? "Not scored"}/100`, "", top.why || "No reason was given.");
  if (candidates.length) lines.push("", "### Shortlist", "");
  candidates.forEach((candidate, index) => lines.push(
    `${index + 1}. **${candidate.title || "Untitled"}** (${candidate.call || "review"}, ${candidate.score ?? "not scored"}/100)`,
    `   - ${candidate.repo || "Unknown repository"}`,
    `   - ${candidate.reason || "No reason was given."}`,
  ));
  return lines;
}

/** Everything the page shows about a run that is going on or just ended. */
export function evidenceMarkdown(run, dry) {
  const lines = [
    `# RepoReaper ${dry ? "Dry Stalk" : "mission"}`, "",
    `- Where: ${run.where}`,
    `- State: ${phaseLabel(run.phase)}`,
    `- Issues: ${run.issues.length}`,
    `- Cost: ${money(run.cost)}`,
  ];
  if (run.runId) lines.push(`- Run: ${run.runId}`);
  if (run.done?.reason) lines.push(`- Reason: ${reasonLines(run.done.reason).join(" ")}`);
  if (run.issues.length) lines.push("", "## Issues", "");
  run.issues.forEach((issue) => lines.push(`- ${issue.repo}#${issue.number} ${issue.title}: ${statusLabel(issue.status)}${issue.score != null ? `, ${issue.score}/100` : ""}${issue.prUrl ? `, ${issue.prUrl}` : ""}`));
  lines.push(...scoutReport(run.report));
  if (run.lines.length) lines.push("", `## Log (${run.lines.length} lines)`, "");
  if (run.dropped) lines.push(`> ${run.dropped} earlier lines are only in the saved run.`, "");
  run.lines.forEach((line) => lines.push(`- ${line.agent}: ${line.text}`));
  return [...lines, "", BY].join("\n");
}

export function runMarkdown(run) {
  const issues = run.dry_stalk?.issues || [];
  const lines = [
    `# RepoReaper run ${run.id}`, "",
    `- Status: ${statusLabel(run.status)}`,
    `- Kind: ${run.dry_run ? "Dry Stalk" : "Mission"}`,
    `- Where: ${run.target_repo || "Autonomous discovery"}`,
    run.dry_run
      ? `- Issues scored: ${run.total_attempted}, ready: ${issues.filter((issue) => issue.status === "eligible").length}`
      : `- Fixed: ${run.total_fixed} of ${run.total_attempted}`,
    `- Cost: ${money(run.total_cost_usd)}`,
  ];
  if (run.attempts?.length) lines.push("", "## Attempts", "");
  run.attempts?.forEach((attempt) => lines.push(`- ${attempt.repo}#${attempt.issue_number}: ${statusLabel(attemptStatus(attempt))}. ${attempt.pr_url || reasonLabel(attempt.skip_reason) || attempt.error_msg || ""}`.trimEnd()));
  lines.push(...scoutReport(withQueueScores(run.dry_stalk?.report, issues.map(liveIssue))));
  return [...lines, "", BY].join("\n");
}
