// What a scan says about each dependency, and which upgrades get in each other's way.
export const plural = (count, one, many = `${one}s`) => `${Number(count || 0)} ${Number(count || 0) === 1 ? one : many}`;

export const LANES = [
  { id: "update_now", title: "Today", note: "Worth your time now", tone: "bad", label: "Update now", empty: "Nothing is urgent." },
  { id: "watch", title: "Keep an eye on it", note: "Not urgent, but it will not go away", tone: "warn", label: "Watch", empty: "Nothing to watch." },
  { id: "ignore_for_now", title: "Leave it", note: "No harm in waiting", tone: "good", label: "Ignore for now", empty: "Nothing here." },
];
export const laneOf = (item) => LANES.find((lane) => lane.id === item?.recommendation) || LANES[1];
export const rankOf = (item) => LANES.length - LANES.indexOf(laneOf(item));
export const byUrgency = (items = []) => [...items].sort((left, right) => rankOf(right) - rankOf(left) || (right.score || 0) - (left.score || 0) || (right.stale_days || 0) - (left.stale_days || 0));
export const keyOf = (item) => item.key || item.package_name;
export const nameOf = (item) => item.package_name || item.key || "Dependency";

const parts = (version) => String(version || "").replace(/^[v=^~]+/, "").split(/[-+]/)[0].split(".");

/** The three wheels of a version, and the first one that turned. Null when a version is unknown. */
export function odometer(from, to) {
  if (!from || !to) return null;
  const [before, after] = [parts(from), parts(to)];
  if (![...before, ...after].every((part) => /^\d+$/.test(part))) return null;
  const size = Math.max(before.length, after.length);
  const wheels = Array.from({ length: size }, (_, index) => ({ from: before[index] ?? "0", to: after[index] ?? "0" }));
  const turned = wheels.findIndex((wheel) => Number(wheel.from) !== Number(wheel.to));
  return { wheels: wheels.map((wheel, index) => ({ ...wheel, state: turned < 0 || index < turned ? "still" : index === turned ? "turned" : "reset" })), turned, beforeOne: Number(before[0]) === 0 && Number(after[0]) === 0 && turned === 1 };
}

/** The newest pull request that says both versions, or the first safe version of an alert. */
export function jumpOf(item) {
  const pull = (item.pull_requests || []).find((entry) => entry.from_version && entry.to_version);
  if (pull) return { from: pull.from_version, to: pull.to_version, dial: odometer(pull.from_version, pull.to_version) };
  const safe = (item.alerts || []).find((alert) => alert.first_patched_version)?.first_patched_version;
  return { from: "", to: safe || "", dial: null };
}

/** Files that two or more open upgrades change, with the upgrades that change them. */
export function conflicts(items = []) {
  const moving = byUrgency(items).filter((item) => item.pull_requests?.length);
  const files = new Map();
  for (const item of moving) for (const file of new Set([...(item.manifests || []), ...(item.changed_paths || [])])) files.set(file, [...(files.get(file) || []), keyOf(item)]);
  const rows = [...files].filter(([, keys]) => keys.length > 1).map(([file, keys]) => ({ file, keys })).sort((left, right) => right.keys.length - left.keys.length || left.file.localeCompare(right.file));
  const used = new Set(rows.flatMap((row) => row.keys));
  return { rows, columns: moving.filter((item) => used.has(keyOf(item))) };
}

export function rivals(item, items) {
  const { rows } = conflicts(items);
  const keys = new Set(rows.filter((row) => row.keys.includes(keyOf(item))).flatMap((row) => row.keys));
  return items.filter((other) => keyOf(other) !== keyOf(item) && keys.has(keyOf(other)));
}

export function warningLabel(warning) {
  const text = String(warning || "");
  if (/(?:PATCHHIVE_GITHUB_TOKEN_RO|BOT_GITHUB_TOKEN|GITHUB_TOKEN) is not set/.test(text)) return "Dependabot alerts were skipped, because no GitHub token is set up.";
  if (text.includes("/dependabot/alerts") && text.includes("Dependabot alerts are disabled")) return "Dependabot alerts are turned off for this repository on GitHub, so known security problems are missing here.";
  if (text.includes("/dependabot/alerts") && (text.includes("403 Forbidden") || text.includes("Resource not accessible"))) return "Dependabot alerts could not be read. The token needs permission to read them for this repository.";
  return text;
}

export function headline(result) {
  if (!result) return null;
  const { metrics = {}, items = [], warnings = [] } = result;
  const gap = warnings.length ? " Some sources could not be read, so there may be more." : "";
  if (!items.length) return { title: warnings.length ? "Not everything could be read" : "No upgrades are waiting", lead: warnings.length ? warningLabel(warnings[0]) : `DepTriage read ${plural(metrics.scanned_pull_requests, "open pull request")} and found no dependency work.` };
  const today = items.filter((item) => laneOf(item).id === "update_now").length;
  const first = byUrgency(items)[0];
  const rest = items.length - today;
  if (!today) return { title: "Nothing needs an upgrade today", lead: `${plural(rest, "upgrade")} can wait.${gap}` };
  return { title: today === 1 ? `Upgrade ${nameOf(first)} today` : `${today} upgrades are worth it today`, lead: `${today === 1 ? "" : `Start with ${nameOf(first)}. `}${rest ? `The other ${rest} can wait.` : "Nothing else is waiting."}${gap}` };
}

export function itemEvidence(item) {
  const own = (item.evidence || []).filter((entry) => !/^PR #\d+/i.test(String(entry)) && !/^(?:Dependabot )?alert #\d+/i.test(String(entry)));
  return [
    ...(item.reasons || []), ...own,
    ...(item.changed_paths || []).map((path) => `Changes ${path}`),
    ...(item.pull_requests || []).map((pull) => `Pull request #${pull.number}: ${pull.title}${pull.from_version || pull.to_version ? ` (${pull.from_version || "?"} to ${pull.to_version || "?"})` : ""}${pull.author ? `, by ${pull.author}` : ""}`),
    ...(item.alerts || []).map((alert) => `Alert #${alert.number}, ${alert.severity || "unknown severity"}: ${alert.summary}${alert.first_patched_version ? `. First safe version: ${alert.first_patched_version}` : ""}`),
  ];
}

export function itemLinks(item) {
  return [
    ...(item.pull_requests || []).filter((pull) => pull.html_url).map((pull) => ({ label: `Pull request #${pull.number}`, url: pull.html_url })),
    ...(item.alerts || []).filter((alert) => alert.html_url).map((alert) => ({ label: `Alert #${alert.number}`, url: alert.html_url })),
  ];
}

export function scanMarkdown(scan) {
  const { metrics = {}, items = [], warnings = [] } = scan || {};
  const lines = [`# DepTriage scan for ${scan?.repo || "repository"}`, "", (items.length || !warnings.length) ? scan?.summary || "Saved dependency scan." : "Not every source could be read. Do not take this as a clean result.", "", `- Tracked items: ${metrics.tracked_items || 0}`, `- Update now: ${metrics.update_now || 0}`, `- Watch: ${metrics.watch || 0}`, `- Ignore for now: ${metrics.ignore_for_now || 0}`, `- Dependency PRs: ${metrics.dependency_pull_requests || 0}`, `- Open alerts: ${metrics.open_alerts || 0}`];
  if (items.length) lines.push("", "## Top of the plan", "", ...byUrgency(items).slice(0, 8).map((item) => `- [${laneOf(item).label}] ${nameOf(item)}: ${item.summary || item.reasons?.[0] || "No reason was saved."}`));
  const { rows } = conflicts(items);
  if (rows.length) lines.push("", "## Files that several upgrades change", "", ...rows.map((row) => `- \`${row.file}\`: ${row.keys.map((key) => nameOf(items.find((item) => keyOf(item) === key))).join(", ")}`));
  if (warnings.length) lines.push("", "## Warnings", "", ...warnings.map((warning) => `- ${warningLabel(warning)}`));
  lines.push("", "*DepTriage by [PatchHive](https://github.com/patchhive)*");
  return lines.join("\n");
}
