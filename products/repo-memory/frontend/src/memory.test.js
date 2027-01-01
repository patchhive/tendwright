import assert from "node:assert/strict";
import { test } from "node:test";
import { consumersOf, failures, lessonBody, matchedChanges, notReplayed, ofRepository, outcomeSummary, proposalText, reviewFrom, reviewWeeks, sourceChoices } from "./failguard/lessons.js";
import { confidenceOf, frequency, headline, lessonGraph, runMarkdown } from "./memory.js";

const entry = { repo: "a/b", memory_ref: "m1", kind: "hotspot", title: "T", confidence: 90, frequency: 2, evidence: [{ title: "#1", url: "https://github.com/a/b/pull/1", path: "src/x.rs" }, { title: "#1", path: "src/y.rs" }, { title: "#2", path: "src/x.rs" }] };

test("the graph joins evidence of one source and finds guardrails by lesson or by file", () => {
  const rails = [{ id: 1, repo: "A/B", memory_ref: "m1", affected_paths: [] }, { id: 2, repo: "a/b", memory_ref: "m2", affected_paths: ["src"] }, { id: 3, repo: "a/b", memory_ref: "m3", affected_paths: ["sr"] }, { id: 4, repo: "c/d", memory_ref: "m1" }];
  const graph = lessonGraph(entry, rails);
  assert.deepEqual(graph.sources.map((source) => [source.key, source.count, source.files]), [["#1", 2, ["src/x.rs", "src/y.rs"]], ["#2", 1, ["src/x.rs"]]]);
  assert.deepEqual(graph.files[0], { path: "src/x.rs", count: 2 });
  assert.deepEqual(graph.guards.map(({ own, rail }) => [rail.id, own]), [[1, true], [2, false]]);
});

test("a busy place counts pull requests only when it links to them", () => {
  assert.deepEqual(frequency(entry), ["Changed by", "2 merged pull requests"]);
  assert.deepEqual(frequency({ ...entry, evidence: [] }), ["Changed", "2 times"]);
});

test("the headline admits history that could not be read", () => {
  const result = { repo: "a/b", entries: [entry], summary: { partial_read_warnings: 1 } };
  assert.equal(headline(result).title, "1 lesson from a/b");
  assert.match(headline(result).lead, /could not be read/);
  assert.match(runMarkdown(result), /Partial reads: 1/);
});

test("a promotion sends lists and a guard, and no loose form fields", () => {
  const form = { ...reviewFrom({ title: "t", lesson: "mine", interpretation: { status: "observed", proposed_lesson: "AI" }, affected_paths: ["a", "b"] }), guard_path: "t.rs", guard_text: "x" };
  assert.equal(form.lesson, "AI");
  const body = lessonBody(form);
  assert.deepEqual([body.affected_paths, body.guard, "guard_path" in body], [["a", "b"], { path: "t.rs", text: "x", check: "" }, false]);
  assert.match(proposalText({ status: "not_observed", reason: "not_configured" }), /No AI is set up/);
});

test("a match without a result is never a success, and misses stand apart", () => {
  assert.equal(matchedChanges({ matched: 3, corrected: 1, missed: 5 }), 4);
  assert.equal(outcomeSummary({ matched: 3 }), "3 changes matched. None has a known result yet.");
  assert.equal(outcomeSummary({ missed: 2 }), "No matched changes recorded yet.");
});

test("on its own, only products that did something are named", () => {
  const rail = { suggestions: [{ consumer: "trust-gate" }, { consumer: "repo-reaper" }] };
  assert.deepEqual(consumersOf(rail, [], false), []);
  assert.deepEqual(consumersOf(rail, [{ consumer: "repo-reaper" }], false), ["repo-reaper"]);
  assert.equal(consumersOf(rail, [], true).length, 2);
  assert.deepEqual(sourceChoices(false, [{ source_type: "trust-gate-warn" }]).map((choice) => choice.value), ["operator", "trustgate-warn", "reverted-pr"]);
  assert.doesNotMatch(notReplayed({ status: "trust_gate_not_connected" }, false), /TrustGate /);
});

test("reports of one problem are one failure, and old counts are marked", () => {
  const report = (more) => ({ id: "1", repo: "a/b", correlation_key: "k", created_at: "2027-01-01T00:00:00Z", updated_at: "2027-01-02T00:00:00Z", occurrence_count: 2, status: "open", ...more });
  const [first, second] = failures([report(), report({ id: "2", repo: "A/B", last_seen_at: "2027-01-03T00:00:00Z" }), report({ id: "3", correlation_key: "", created_at: "2026-12-01T00:00:00Z" })]);
  assert.deepEqual([first.count, first.uncertain, new Date(first.last).getUTCDate()], [4, false, 3]);
  assert.equal(second.uncertain, true);
  assert.equal(ofRepository([report({ repo: "A/B" })], "a/b").length, 1);
});

test("review weeks count decisions only", () => {
  const [week] = reviewWeeks([{ status: "promoted", updated_at: "2027-01-01T12:00:00" }, { status: "dismissed", updated_at: "2026-12-29T12:00:00" }, { status: "open", updated_at: "2027-01-01T12:00:00" }]);
  assert.deepEqual([week.promoted, week.dismissed, new Date(week.week).getDay()], [1, 1, 1]);
});

test("confidence says where its number comes from, and never claims a sum that is wrong", () => {
  const counted = { confidence: 74.5, frequency: 3, evidence: [{ title: "a" }] };
  assert.match(confidenceOf(counted).why, /starts at 42. Each of the 3 times/);
  assert.doesNotMatch(confidenceOf({ ...counted, confidence: 60 }).why, /42/);
  const promoted = confidenceOf({ confidence: 94, frequency: 1, tags: ["failguard"], evidence: [] });
  assert.match(promoted.why, /not a measurement/);
  assert.equal(promoted.short, "promoted by a person");
});
