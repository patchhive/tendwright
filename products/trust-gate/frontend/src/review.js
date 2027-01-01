// One review of a diff, arranged for the gate, the map of files and the diff itself.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;

export const VERDICTS = {
  block: { label: "Blocked", tone: "bad", gate: "closed", title: "The gate is closed" },
  warn: { label: "Needs a look", tone: "warn", gate: "half", title: "Look before you let it in" },
  safe: { label: "Within the rules", tone: "good", gate: "open", title: "The gate is open" },
};
export const verdictOf = (result) => VERDICTS[result?.recommendation] || { label: result?.recommendation || "Unknown", tone: "neutral", gate: "half", title: "No clear verdict" };
export const tidy = (text) => String(text || "").replace(/\b1 files changed\b/g, "1 file changed");

export function headline(result) {
  if (!result) return null;
  const { metrics = {} } = result;
  const what = result.github?.pr_number ? `${result.github.pr_title || "Pull request"} (#${result.github.pr_number})` : `The pasted diff for ${result.repo}`;
  const why = {
    block: `breaks the rules in ${plural(metrics.blocked_findings, "place")}.`,
    warn: `breaks no hard rule, but ${plural(metrics.warning_findings, "thing")} ${metrics.warning_findings === 1 ? "needs" : "need"} a person.`,
    safe: "stays within the rules of this repository. Tests and approvals are other questions.",
  }[result.recommendation] || tidy(result.summary);
  return { title: verdictOf(result).title, lead: `${what} ${why}` };
}

/** The findings that decided the verdict come first. */
export function causes(result) {
  const worst = { block: "block", warn: "warn" }[result.recommendation];
  return (result.findings || []).filter((finding) => finding.severity === worst);
}

/** How much of each limit the diff uses. Without a saved limit there is nothing to show. */
export function budgets({ metrics = {}, rules = {} }) {
  return [["Files", metrics.files_changed, rules?.max_files], ["Lines added", metrics.additions, rules?.max_additions], ["Lines removed", metrics.deletions, rules?.max_deletions]]
    .filter(([, used, most]) => Number.isFinite(used) && Number(most) > 0)
    .map(([label, used, most]) => ({ label, used, most, over: used > most, share: Math.min(1, used / Math.max(used, most)), limit: Math.min(1, most / Math.max(used, most)) }));
}

const lines = (file) => Number(file.additions || 0) + Number(file.deletions || 0);

/**
 * Places each file in a box of 100 by 100, as large as its share of the changed lines. Rows
 * are filled so that the boxes stay as square as they can. `ratio` is the width of the map
 * divided by its height.
 */
export function fileMap(files, ratio = 2) {
  const sized = files.map((file) => ({ file, size: Math.max(lines(file), 1) })).sort((left, right) => right.size - left.size);
  const total = sized.reduce((sum, one) => sum + one.size, 0);
  // A tiny file still has to be a target that a finger can hit.
  const floor = total * 0.012;
  for (const one of sized) one.size = Math.max(one.size, floor);
  const area = (100 * ratio * 100) / sized.reduce((sum, one) => sum + one.size, 0);
  const boxes = [];
  let box = { x: 0, y: 0, width: 100 * ratio, height: 100 };
  let rest = sized;
  const worst = (row, side) => {
    const sum = row.reduce((total_, one) => total_ + one.size * area, 0);
    return Math.max(...row.map((one) => { const other = sum / side; const length = (one.size * area) / other; return Math.max(length / other, other / length); }));
  };
  while (rest.length) {
    const side = Math.min(box.width, box.height);
    let count = 1;
    while (count < rest.length && worst(rest.slice(0, count + 1), side) <= worst(rest.slice(0, count), side)) count += 1;
    const row = rest.slice(0, count);
    const thick = row.reduce((sum, one) => sum + one.size * area, 0) / side;
    let along = 0;
    for (const { file, size } of row) {
      const length = (size * area) / thick;
      boxes.push(box.width >= box.height
        ? { file, x: box.x, y: box.y + along, width: thick, height: length }
        : { file, x: box.x + along, y: box.y, width: length, height: thick });
      along += length;
    }
    box = box.width >= box.height
      ? { ...box, x: box.x + thick, width: box.width - thick }
      : { ...box, y: box.y + thick, height: box.height - thick };
    rest = rest.slice(count);
  }
  return boxes.map(({ file, x, y, width, height }) => ({ file, left: x / ratio, top: y, width: width / ratio, height }));
}

function pathOf(block) {
  const named = block.match(/^\+\+\+ (?:b\/)?(.+)$/m)?.[1].trim();
  if (named && named !== "/dev/null") return named;
  return block.match(/^--- (?:a\/)?(.+)$/m)?.[1].trim() || block.match(/^diff --git a\/(.+?) b\//)?.[1] || "";
}

/** The lines of one file in a unified diff, with their numbers on both sides. */
export function diffLines(diff, path) {
  const block = String(diff || "").split(/^(?=diff --git )/m).find((part) => pathOf(part) === path);
  if (!block) return [];
  const result = [];
  let before = 0;
  let after = 0;
  let inside = false;
  for (const text of block.replace(/\n$/, "").split("\n")) {
    const hunk = text.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
    if (hunk) {
      [before, after] = [Number(hunk[1]), Number(hunk[2])];
      inside = true;
      result.push({ kind: "hunk", text });
    } else if (inside) {
      if (text.startsWith("+")) { result.push({ kind: "added", after, text: text.slice(1) }); after += 1; }
      else if (text.startsWith("-")) { result.push({ kind: "removed", before, text: text.slice(1) }); before += 1; }
      else if (!text.startsWith("\\")) { result.push({ kind: "same", after, before, text: text.slice(1) }); before += 1; after += 1; }
    }
  }
  return result;
}

/** Added lines that a finding quotes, so that the diff can mark them. */
export function quotedLines(result, path) {
  const start = `${path} ->`;
  return new Set((result.findings || []).flatMap((finding) => finding.evidence || []).filter((entry) => entry.startsWith(start)).map((entry) => entry.slice(start.length).trim()));
}

export function decisionMarkdown(result) {
  if (result?.github_report?.report_markdown) return result.github_report.report_markdown;
  const { metrics = {} } = result || {};
  const text = [
    `# TrustGate: ${(result?.recommendation || "review").toUpperCase()}`, "", tidy(result?.summary) || "TrustGate diff-policy review.", "",
    `- Repository: ${result?.repo || "unknown"}`, `- Risk score: ${result?.risk_score || 0}`, `- Files changed: ${metrics.files_changed || 0}`, `- Additions / deletions: +${metrics.additions || 0} / -${metrics.deletions || 0}`, `- Blocking findings: ${metrics.blocked_findings || 0}`, `- Warning findings: ${metrics.warning_findings || 0}`,
  ];
  if (result?.findings?.length) text.push("", "## Findings", "", ...result.findings.map((finding) => `- **${finding.label}** (${finding.severity}): ${finding.detail}`));
  text.push("", "*TrustGate by [PatchHive](https://github.com/patchhive)*");
  return text.join("\n");
}

const escape = (input) => String(input ?? "").replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

/** The decision as a page of its own, to keep or print. */
export function decisionPage(result) {
  const findings = (result.findings || []).map((finding) => `<li><strong>${escape(finding.label)}</strong> (${escape(finding.severity)}): ${escape(finding.detail)}</li>`).join("");
  const files = (result.files || []).map((file) => `<tr><td>${escape(file.path)}</td><td>${escape(file.status)}</td><td>+${escape(file.additions)} / -${escape(file.deletions)}</td><td>${escape(file.summary)}</td></tr>`).join("");
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>TrustGate ${escape(result.id)}</title><style>body{font:15px system-ui;max-width:1000px;margin:40px auto;padding:0 24px;color:#172033}h1{font-size:36px}td{font-size:13px}table{border-collapse:collapse;width:100%}td,th{border:1px solid #ccd3df;padding:9px;text-align:left}.status{font-weight:700}</style></head><body><p>TrustGate by PatchHive</p><h1>Diff policy decision</h1><p class="status">${escape(verdictOf(result).label)}, risk ${escape(result.risk_score)} of 100</p><h2>${escape(result.repo)}</h2><p>${escape(tidy(result.summary))}</p><h2>Findings</h2><ul>${findings || "<li>No active findings.</li>"}</ul><h2>Files</h2><table><thead><tr><th>Path</th><th>Status</th><th>Diff</th><th>Summary</th></tr></thead><tbody>${files}</tbody></table></body></html>`;
}

/** Old links were /history/<id> and /history/<id>/print. Both open that review. */
export function oldAddress(address) {
  const url = new URL(address);
  const id = url.pathname.match(/^(.*)\/history\/([^/]+)(?:\/print)?\/?$/);
  if (!id) return null;
  url.pathname = `${id[1]}/`;
  url.searchParams.set("run", decodeURIComponent(id[2]));
  return url.toString();
}
