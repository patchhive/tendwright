// What a scan says about each open alert: how urgent it is, how close to the outside world,
// and which single update clears several of them.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;

/** The same limits as `recommend` in the backend. */
export const BANDS = [
  { id: "fix_now", view: "fix now", label: "Fix now", tone: "bad", from: 70, to: 100, steps: 4, note: "70 points or more, or critical" },
  { id: "plan_next", view: "plan next", label: "Plan next", tone: "warn", from: 42, to: 70, steps: 4, note: "42 to 69" },
  { id: "watch", view: "watch", label: "Watch", tone: "neutral", from: 0, to: 42, steps: 6, note: "Less than 42" },
];
export const bandOf = (finding) => BANDS.find((band) => band.id === finding?.recommendation) || BANDS[2];

/** From the outside world inward. The backend guesses the place from the path and the scope. */
export const ROOMS = [
  { id: "outside", title: "Open to the outside", reach: ["public surface"] },
  { id: "running", title: "Runs in the product", reach: ["runtime path", "runtime dependency"] },
  { id: "unknown", title: "Location unknown", reach: ["unknown"] },
  { id: "tools", title: "Build and tools", reach: ["tooling", "ci-only"] },
  { id: "tests", title: "Tests only", reach: ["test-only"] },
];
export const roomOf = (finding) => ROOMS.find((room) => room.reach.includes(finding?.reachability)) || ROOMS[2];

const SEVERITIES = ["unknown", "low", "medium", "high", "critical"];
export function severityOf(finding) {
  const name = String(finding?.severity || "").toLowerCase();
  return SEVERITIES.includes(name) ? name : { moderate: "medium", warning: "low", note: "low" }[name] || "unknown";
}
export const severityRank = (finding) => SEVERITIES.indexOf(severityOf(finding));
export const severityTone = (severity) => ({ critical: "bad", high: "bad", medium: "warn" })[severity] || "neutral";

export const keyOf = (finding) => finding.key || finding.identifiers?.[0] || finding.title;
export const isDependency = (finding) => finding.source === "dependency_alert";
export const nameOf = (finding) => (isDependency(finding) ? finding.package_name : "") || finding.title || "Alert";
export const ownerOf = (finding) => finding.owner_hint || "repo maintainers";
const fileOf = (location) => String(location || "").replace(/:\d+$/, "").split("/").pop();

/** Most urgent first, in the same order as the backend. */
export const byUrgency = (left, right) => BANDS.indexOf(bandOf(left)) - BANDS.indexOf(bandOf(right)) || (right.score || 0) - (left.score || 0) || severityRank(right) - severityRank(left) || nameOf(left).localeCompare(nameOf(right));

/** Scans from before these values had fields of their own still have them as text. */
const fromEvidence = (finding, start) => (finding.evidence || []).find((line) => line.startsWith(start))?.slice(start.length).trim() || "";
export const safeFrom = (finding) => finding.first_patched_version || fromEvidence(finding, "first patched version ");
export const rangeOf = (finding) => finding.vulnerable_range || fromEvidence(finding, "vulnerable range ");
export function likelihoodOf(finding) {
  const saved = finding.attack_likelihood ?? (Number(fromEvidence(finding, "epss ")) || null);
  return saved === null ? null : saved > 0 && saved < 0.001 ? "Under 0.1%" : `${Number((saved * 100).toFixed(1))}%`;
}

export function daysOpen(finding, now = Date.now()) {
  const opened = new Date(finding.opened_at || "").getTime();
  return Number.isNaN(opened) ? null : Math.max(0, Math.floor((now - opened) / 86_400_000));
}

/** Alerts for one package in one file are one case, because one update can clear them all. */
export function casesOf(findings = []) {
  const cases = new Map();
  for (const finding of [...findings].sort(byUrgency)) {
    const key = isDependency(finding) && finding.package_name ? [finding.ecosystem, finding.package_name, finding.location].join("::").toLowerCase() : keyOf(finding);
    cases.get(key)?.findings.push(finding) ?? cases.set(key, { key, top: finding, findings: [finding] });
  }
  return [...cases.values()];
}

const numbers = (version) => (/^v?\d+(\.\d+)*$/.test(version) ? version.replace(/^v/, "").split(".").map(Number) : null);
function compareVersions(left, right) {
  const [before, after] = [numbers(left), numbers(right)];
  for (let index = 0; index < Math.max(before.length, after.length); index += 1) {
    const step = (before[index] || 0) - (after[index] || 0);
    if (step) return step;
  }
  return 0;
}

/** The version that clears the most alerts of a case. `others` are lower safe versions. */
export function cureOf({ findings }) {
  const safe = findings.map(safeFrom).filter(Boolean);
  const versions = [...new Set(safe)];
  if (!versions.length) return { version: "", clears: 0, others: [], sure: true };
  if (versions.length > 1 && !versions.every(numbers)) return { version: versions.join(" or "), clears: safe.length, others: [], sure: false };
  const [version, ...others] = versions.sort((left, right) => compareVersions(right, left));
  return { version, clears: safe.length, others, sure: true };
}

/** Updates that are ready, with the ones that clear the most urgent alerts first. */
export function readyFixes(cases) {
  const urgent = (entry) => entry.findings.filter((finding) => bandOf(finding) === BANDS[0] && safeFrom(finding)).length;
  return cases.filter((entry) => isDependency(entry.top) && cureOf(entry).clears)
    .map((entry) => ({ ...entry, cure: cureOf(entry), urgent: urgent(entry) }))
    .sort((left, right) => right.urgent - left.urgent || right.cure.clears - left.cure.clears || byUrgency(left.top, right.top));
}

/** The shelves of a band, from the highest score down. Each keeps its cases by room. */
export function shelvesOf(band, cases) {
  const inside = cases.filter((entry) => bandOf(entry.top) === band);
  const size = (band.to - band.from) / band.steps;
  const shelves = Array.from({ length: band.steps }, () => ROOMS.map(() => []));
  for (const entry of inside) {
    const step = Math.min(band.steps - 1, Math.max(0, Math.floor(((entry.top.score || 0) - band.from) / size)));
    shelves[band.steps - 1 - step][ROOMS.indexOf(roomOf(entry.top))].push(entry);
  }
  return shelves;
}

const PARTS = {
  severity: (finding) => `Severity is ${severityOf(finding)}`,
  reach: (finding) => roomOf(finding).id === "unknown" ? "Its place is not known" : roomOf(finding).title,
  test_code: () => "It is in test code",
  attack_likelihood: (finding) => `Chance of an attack within 30 days: ${likelihoodOf(finding) || "unknown"}`,
  fix_available: () => "A safe version exists",
};

/** How a score is made up. Null when the scan is too old to say. */
export function scoreParts(finding) {
  if (!finding.score_parts?.length) return null;
  const parts = finding.score_parts.map(({ factor, points }) => ({ factor, points, label: PARTS[factor]?.(finding) || factor }));
  return { parts, sum: parts.reduce((sum, part) => sum + part.points, 0) };
}

export const FEEDS = [
  { id: "code_scanning", source: "code_scanning", name: "Code scanning", count: "code_scanning_alerts" },
  { id: "dependency_alerts", source: "dependency_alert", name: "Dependabot", count: "dependency_alerts" },
];
export const FEED_STATES = {
  read: { word: "Read", tone: "good" },
  failed: { word: "Could not be read", tone: "bad" },
  not_asked: { word: "Switched off", tone: "warn" },
  unknown: { word: "Unknown", tone: "neutral" },
};
export const feedOf = (run, feed) => run?.feeds?.[feed.id] in FEED_STATES ? run.feeds[feed.id] : "unknown";
export const fullyRead = (run) => FEEDS.every((feed) => feedOf(run, feed) === "read");

/** What changed between two scans, for the feeds that both of them read. */
export function changes(result, before) {
  if (!before) return null;
  const shared = FEEDS.filter((feed) => feedOf(result, feed) === "read" && feedOf(before, feed) === "read");
  const inShared = (finding) => shared.some((feed) => feed.source === finding.source);
  const now = new Map((result.findings || []).filter(inShared).map((finding) => [keyOf(finding), finding]));
  const then = new Map((before.findings || []).filter(inShared).map((finding) => [keyOf(finding), finding]));
  return {
    skipped: FEEDS.filter((feed) => !shared.includes(feed)),
    fresh: [...now.values()].filter((finding) => !then.has(keyOf(finding))),
    gone: [...then.values()].filter((finding) => !now.has(keyOf(finding))),
    moved: [...now.values()].filter((finding) => then.has(keyOf(finding)) && bandOf(finding) !== bandOf(then.get(keyOf(finding)))).map((finding) => ({ finding, from: bandOf(then.get(keyOf(finding))) })),
  };
}

/** The saved scans of one repository, oldest first. */
export function trendOf(history, repo, most = 12) {
  return history.filter((entry) => entry.repo?.toLowerCase() === repo?.toLowerCase())
    .sort((left, right) => new Date(right.created_at) - new Date(left.created_at)).slice(0, most).reverse();
}

export const TOKEN_HELP = "Use a classic token with security_events and public_repo, or repo for private repositories. Its owner must be allowed to see the security alerts.";

export function warningLabel(warning) {
  const text = String(warning || "");
  const feed = /^Dependency alerts|\/dependabot\//i.test(text) ? "Dependabot alerts" : "Code scanning alerts";
  if (/(?:PATCHHIVE_GITHUB_TOKEN_RO|BOT_GITHUB_TOKEN|GITHUB_TOKEN) is not set/.test(text)) return `${feed} were skipped, because no GitHub token is set up.`;
  if (/dependabot alerts are disabled/i.test(text)) return "Dependabot alerts are turned off for this repository on GitHub.";
  if (/code scanning is not enabled|no analysis found|\[feature_disabled\]/i.test(text)) return `${feed.replace(" alerts", "")} is not set up for this repository on GitHub.`;
  if (/403 Forbidden|\[missing_token_scope\]|\[forbidden\]|resource not accessible/i.test(text)) return `${feed} could not be read. ${TOKEN_HELP}`;
  return text;
}

const gapText = (result) => FEEDS.filter((feed) => feedOf(result, feed) !== "read").map((feed) => ({
  failed: `${feed.name} could not be read, so there may be more.`,
  not_asked: `${feed.name} was switched off for this scan.`,
  unknown: `This older scan does not say if ${feed.name} was read.`,
})[feedOf(result, feed)]).join(" ");

export function headline(result) {
  if (!result) return null;
  const gap = gapText(result);
  const cases = casesOf(result.findings);
  if (!cases.length) return fullyRead(result)
    ? { title: "No open security alerts", lead: "GitHub’s code scanning and Dependabot have nothing open for this repository." }
    : { title: FEEDS.some((feed) => feedOf(result, feed) === "read") ? "Only half the picture" : "No alerts could be read", lead: FEEDS.some((feed) => feedOf(result, feed) === "read") ? `What was read has no open alerts. ${gap}` : gap };
  const [first] = cases;
  const urgent = result.findings.filter((finding) => bandOf(finding) === BANDS[0]).length;
  const cure = cureOf(first);
  const rest = result.findings.length - urgent;
  const waiting = rest ? ` ${plural(rest, "alert")} can wait.` : "";
  if (!urgent) return { title: "Nothing needs a fix today", lead: `${plural(result.findings.length, "alert")} can be planned or watched. ${gap}`.trim() };
  const what = isDependency(first.top)
    ? cure.version ? `Version ${cure.version} clears ${plural(cure.clears, "alert")}.` : "No safe version is known yet, so it needs another way out."
    : `${first.top.title}, in ${first.top.location}.`;
  return { title: `Fix ${isDependency(first.top) ? nameOf(first.top) : fileOf(first.top.location) || nameOf(first.top)} first`, lead: `${what} ${plural(urgent, "alert needs", "alerts need")} a fix now.${waiting} ${gap}`.trim() };
}

export function scanMarkdown(scan) {
  if (!scan) return "";
  const { findings = [], metrics = {}, warnings = [] } = scan;
  const count = (band) => findings.filter((finding) => bandOf(finding) === band).length;
  const lines = [`# VulnTriage scan for ${scan.repo}`, "", headline(scan).title + ".", "",
    ...BANDS.map((band) => `- ${band.label}: ${count(band)}`),
    ...FEEDS.map((feed) => `- ${feed.name}: ${feedOf(scan, feed) === "read" ? plural(metrics[feed.count], "alert") : FEED_STATES[feedOf(scan, feed)].word.toLowerCase()}`),
    `- Probably runs in the product (guessed from the path): ${metrics.runtime_scoped ?? metrics.runtime_exposed ?? "unknown"}`,
    `- With a likely owner: ${metrics.owner_scoped ?? "unknown"}`];
  const cases = casesOf(findings);
  if (cases.length) lines.push("", "## What to fix first", "", ...cases.slice(0, 8).map((entry) => {
    const { version, clears } = cureOf(entry);
    return `- [${bandOf(entry.top).label}] ${nameOf(entry.top)} in \`${entry.top.location || "the repository"}\`: ${entry.top.summary || entry.top.next_action}${version ? ` Update to ${version} to clear ${plural(clears, "alert")}.` : ""}`;
  }));
  if (warnings.length) lines.push("", "## Not read", "", ...warnings.map((warning) => `- ${warningLabel(warning)}`));
  lines.push("", "*VulnTriage by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}

/** Choices that the page before this one kept under other names. */
export function keepOldChoices(storage) {
  const prefix = "vuln-triage.v3";
  for (const [old, next] of [["dashboard-views", "dashboard"], ["history-views", "history-dashboard"]]) for (const part of ["current", "saved"]) {
    const value = storage.getItem(`${prefix}.${old}.${part}`);
    if (value === null) continue;
    // Its status filter had only "open", because VulnTriage reads nothing else.
    if (storage.getItem(`${prefix}.${next}.${part}`) === null) storage.setItem(`${prefix}.${next}.${part}`, value.replaceAll('"status":"open"', '"status":"all"'));
    storage.removeItem(`${prefix}.${old}.${part}`);
  }
  if (storage.getItem(`${prefix}.tab`) === "triage") storage.setItem(`${prefix}.tab`, "workspace");
}
