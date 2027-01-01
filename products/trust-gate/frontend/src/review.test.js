import assert from "node:assert/strict";
import { test } from "node:test";
import { budgets, causes, decisionPage, diffLines, fileMap, headline, oldAddress, quotedLines } from "./review.js";
import { formToRules, rulesToForm } from "./policy.js";

const files = [["a.rs", 100, 20], ["b.rs", 30, 0], ["c.rs", 1, 0], ["empty.rs", 0, 0]].map(([path, additions, deletions]) => ({ path, additions, deletions }));
const diff = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,3 @@\n one\n-two\n+// TODO two\n+three\ndiff --git a/gone.rs b/gone.rs\n--- a/gone.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-old\n";

test("the map covers its whole box, and every file has a part of it", () => {
  const boxes = fileMap(files, 2);
  assert.equal(boxes.length, 4);
  const area = boxes.reduce((sum, box) => sum + box.width * box.height, 0);
  assert.ok(Math.abs(area - 10_000) < 1, `${area}`);
  assert.equal(boxes[0].file.path, "a.rs");
  for (const box of boxes) assert.ok(box.left >= 0 && box.top >= 0 && box.left + box.width < 100.01 && box.top + box.height < 100.01);
  assert.deepEqual(fileMap([]), []);
});

test("diff lines keep their numbers on both sides, also for a deleted file", () => {
  const lines = diffLines(diff, "a.rs");
  assert.deepEqual(lines.map((line) => line.kind), ["hunk", "same", "removed", "added", "added"]);
  assert.deepEqual([lines[2].before, lines[3].after, lines[4].after], [2, 2, 3]);
  assert.equal(diffLines(diff, "gone.rs").length, 2);
  assert.deepEqual(diffLines(diff, "other.rs"), []);
});

test("a quoted line is found in the diff", () => {
  const quoted = quotedLines({ findings: [{ evidence: ["a.rs -> // TODO two", "b.rs -> x", "a.rs (auth/)"] }] }, "a.rs");
  assert.deepEqual([...quoted], ["// TODO two"]);
});

test("the gate names what decided, and limits show when they are broken", () => {
  const result = { repo: "a/b", recommendation: "block", metrics: { blocked_findings: 1, additions: 500, files_changed: 3 }, rules: { max_additions: 400, max_files: 12 }, findings: [{ severity: "warn" }, { severity: "block", label: "Secret" }] };
  assert.deepEqual(causes(result).map((finding) => finding.label), ["Secret"]);
  assert.match(headline(result).lead, /breaks the rules in 1 place/);
  assert.deepEqual(budgets(result).map((one) => [one.label, one.over]), [["Files", false], ["Lines added", true]]);
});

test("old links open the review at the same place, and names in the saved page are escaped", () => {
  assert.equal(oldAddress("http://x.test/history/r%201/print"), "http://x.test/?run=r+1");
  assert.equal(oldAddress("http://x.test/apps/trust-gate/history/r1"), "http://x.test/apps/trust-gate/?run=r1");
  assert.equal(oldAddress("http://x.test/?tab=history"), null);
  assert.match(decisionPage({ repo: "<b>", id: 1 }), /&lt;b&gt;/);
});

test("rules survive the form, and an emptied list stays empty", () => {
  const form = rulesToForm({ repo: "a/b", blocked_paths: ["infra/"], warn_paths: [], max_files: 3 });
  assert.equal(form.warn_paths, "");
  const rules = formToRules(form);
  assert.deepEqual([rules.repo, rules.blocked_paths, rules.warn_paths, rules.max_files, rules.max_additions], ["a/b", ["infra/"], [], 3, 400]);
});
