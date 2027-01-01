import assert from "node:assert/strict";
import { test } from "node:test";
import { answersOf, headline, heatmap, links, sameScope, scanMarkdown } from "./heat.js";

const signal = (step_name, more = {}) => ({ kind: "step", workflow_name: "ci", job_name: "unit", step_name, status: "suspect", score: 40, failure_count: 2, success_count: 3, ...more });
const scan = (day, signals, more = {}) => ({ id: `s${day}`, repo: "a/b", created_at: `2027-01-0${day}T00:00:00Z`, signals, warnings: [], ...more });

test("a scan that could not read everything leaves a question, not a clean cell", () => {
  const { columns, rows } = heatmap([scan(3, [signal("x")]), scan(1, []), scan(2, [signal("y")], { warnings: ["jobs unread"] })]);
  assert.deepEqual(columns.map((column) => column.id), ["s1", "s2", "s3"]);
  const x = rows.find((row) => row.signal.step_name === "x");
  assert.deepEqual([x.cells[0], x.cells[1], x.cells[2].step_name], [null, "unknown", "x"]);
  assert.equal(rows[0], x, "a signal in the newest scan comes first");
});

test("only scans of the same repository, branch and workflow share a heatmap", () => {
  const result = scan(3, [], { branch: "main", workflow_name: "" });
  const entries = [{ ...result, id: "one", repo: "A/B" }, { ...result, id: "two", branch: "dev" }, { ...result, id: "three", workflow_name: "ci" }];
  assert.deepEqual(sameScope(entries, result).map((entry) => entry.id), ["one"]);
});

test("the two answers are read from the evidence", () => {
  const flaky = signal("x", { evidence: ["run #12 attempt 2 → failure on ubuntu-24.04 · https://github.com/a/b/actions/runs/1", "run #13 attempt 1 → success on windows · https://github.com/a/b/actions/runs/2"] });
  const [failed, passed] = answersOf(flaky);
  assert.deepEqual([failed.run, failed.attempt, failed.passed, failed.runner], ["12", 2, false, "ubuntu-24.04"]);
  assert.equal(passed.passed, true);
  assert.equal(links(flaky)[0].label, "Run #12 · failure");
});

test("the headline names the worst test, and admits a partial scan", () => {
  assert.match(headline(scan(1, [signal("x"), signal("y", { status: "quarantine" })])).title, /“y”/);
  assert.match(headline(scan(1, [], { warnings: ["x"] })).lead, /could not read everything/);
  assert.match(scanMarkdown(scan(1, [signal("x")])), /\[suspect\] x/);
});
