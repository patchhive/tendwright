import assert from "node:assert/strict";
import { test } from "node:test";
import { BANDS, ROOMS, casesOf, changes, cureOf, feedOf, FEEDS, headline, keepOldChoices, likelihoodOf, readyFixes, safeFrom, scanMarkdown, scoreParts, shelvesOf, warningLabel } from "./locks.js";

const both = { code_scanning: "read", dependency_alerts: "read" };
const dep = (number, name, score, more = {}) => ({ key: `dependency-alert:${number}`, source: "dependency_alert", recommendation: score >= 70 ? "fix_now" : score >= 42 ? "plan_next" : "watch", severity: "high", score, package_name: name, ecosystem: "npm", location: "package.json", reachability: "runtime dependency", ...more });

test("alerts for one package in one file are one case with one cure", () => {
  const cases = casesOf([dep(1, "lodash", 50, { first_patched_version: "4.17.9" }), dep(2, "lodash", 78, { first_patched_version: "4.17.21" }), dep(3, "lodash", 50, { location: "web/package.json" })]);
  assert.deepEqual(cases.map((entry) => entry.findings.length), [2, 1]);
  assert.deepEqual(cureOf(cases[0]), { version: "4.17.21", clears: 2, others: ["4.17.9"], sure: true });
  assert.equal(readyFixes(cases).length, 1);
});

test("versions that cannot be compared are never called the best one", () => {
  const cure = cureOf({ findings: [dep(1, "a", 1, { first_patched_version: "2.0.0-rc1" }), dep(2, "a", 1, { first_patched_version: "1.9" }), dep(3, "a", 1)] });
  assert.deepEqual(cure, { version: "2.0.0-rc1 or 1.9", clears: 2, others: [], sure: false });
});

test("every case is on the map once, in its band and room", () => {
  const cases = casesOf([dep(1, "a", 100), dep(2, "b", 70), dep(3, "c", 69), dep(4, "d", 9, { reachability: "something new" })]);
  const placed = BANDS.map((band) => shelvesOf(band, cases));
  assert.equal(placed[0][0][1].length, 1);
  assert.equal(placed[0][3][1].length, 1);
  assert.equal(placed[1][0][1].length, 1);
  assert.equal(placed[2][4][ROOMS.findIndex((room) => room.id === "unknown")].length, 1);
  assert.equal(placed.flat(3).length, 4);
});

test("an older scan keeps its versions and does not invent a score breakdown", () => {
  const old = { evidence: ["first patched version 3.0.3", "epss 0.123"] };
  assert.equal(safeFrom(old), "3.0.3");
  assert.equal(likelihoodOf(old), "12.3%");
  assert.equal(likelihoodOf({}), null);
  assert.equal(scoreParts(old), null);
  assert.equal(scoreParts({ severity: "high", score_parts: [{ factor: "severity", points: 56 }, { factor: "reach", points: 8 }] }).sum, 64);
});

test("an alert is only gone when both scans read its feed", () => {
  const before = { feeds: both, findings: [dep(1, "a", 80), dep(2, "b", 50), { key: "code-scanning:1", source: "code_scanning" }] };
  const now = { feeds: { ...both, code_scanning: "failed" }, findings: [dep(2, "b", 72), dep(3, "c", 40)] };
  const change = changes(now, before);
  assert.deepEqual(change.gone.map((finding) => finding.package_name), ["a"]);
  assert.deepEqual(change.fresh.map((finding) => finding.package_name), ["c"]);
  assert.deepEqual(change.moved.map(({ from }) => from.id), ["plan_next"]);
  assert.deepEqual(change.skipped.map((feed) => feed.id), ["code_scanning"]);
});

test("an unread feed is never a clean repository", () => {
  assert.equal(headline({ feeds: both, findings: [] }).title, "No open security alerts");
  assert.match(headline({ feeds: { ...both, code_scanning: "not_asked" }, findings: [] }).lead, /switched off/);
  assert.match(headline({ findings: [] }).title, /could be read/);
  assert.equal(feedOf({}, FEEDS[0]), "unknown");
  assert.match(headline({ feeds: both, findings: [dep(1, "lodash", 80, { first_patched_version: "4.17.21" })] }).lead, /^Version 4\.17\.21 clears 1 alert\. 1 alert needs/);
  assert.match(scanMarkdown({ repo: "a/b", feeds: { ...both, code_scanning: "failed" }, findings: [], warnings: ["Code scanning alerts could not be read for a/b: 403 Forbidden"] }), /Code scanning: could not be read/);
});

test("warnings say which feed is missing and why", () => {
  assert.match(warningLabel("Dependency alerts could not be read for a/b: 403 Forbidden [feature_disabled]: Dependabot alerts are disabled"), /turned off/);
  assert.match(warningLabel("Code scanning alerts could not be read for a/b: 403 Forbidden [missing_token_scope]"), /^Code scanning alerts could not/);
  assert.match(warningLabel("Code scanning alerts could not be read for a/b: PATCHHIVE_GITHUB_TOKEN_RO is not set"), /no GitHub token/);
});

test("saved views of the earlier page move over once", () => {
  const kept = new Map([["vuln-triage.v3.dashboard-views.saved", '[{"name":"x","view":{"status":"open"}}]'], ["vuln-triage.v3.tab", "triage"]]);
  const storage = { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, value), removeItem: (key) => kept.delete(key) };
  keepOldChoices(storage);
  assert.equal(kept.get("vuln-triage.v3.dashboard.saved"), '[{"name":"x","view":{"status":"all"}}]');
  assert.equal(kept.get("vuln-triage.v3.tab"), "workspace");
  assert.equal(kept.size, 2);
});
