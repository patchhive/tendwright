import assert from "node:assert/strict";
import { test } from "node:test";
import { attempts, changes, checkMarkdown, headline, workflowNeutral } from "./launch.js";

const check = (key, status, detail = key) => ({ key, label: key, status, detail });

test("attempts are checks of exactly the same candidate", () => {
  const result = { repo: "a/b", branch: "main", target_version: "2.0.0", target_tag: "v2.0.0" };
  const entries = [{ ...result, id: 1, repo: "A/B", created_at: "2027-01-01" }, { ...result, id: 2, created_at: "2027-01-02" }, { ...result, id: 3, target_version: "2.0.1" }, { ...result, id: 4, branch: "next" }];
  assert.deepEqual(attempts(entries, result).map((entry) => entry.id), [2, 1]);
});

test("changes put what got worse first and name stations that came or went", () => {
  const before = { checks: [check("ci", "pass"), check("tags", "warn"), check("old", "pass"), check("log", "pass", "36 bytes")] };
  const now = { checks: [check("tags", "pass"), check("ci", "block"), check("fresh", "warn"), check("log", "pass", "40 bytes")] };
  assert.deepEqual(changes(now, before).map((entry) => [entry.key, entry.kind]), [["ci", "worse"], ["tags", "better"], ["fresh", "new"], ["old", "gone"], ["log", "detail"]]);
  assert.equal(changes(now, null), null);
});

test("the headline says who says no, and never hides a gap", () => {
  const { lead, title } = headline({ target_tag: "v2", decision: "hold", checks: [check("CI", "block"), check("Tags", "warn")], warnings: ["x"] });
  assert.equal(title, "v2 is not ready to launch");
  assert.match(lead, /CI says no go.*Not everything could be read/);
});

test("runs without a result are counted, or unknown when nothing was saved", () => {
  assert.equal(workflowNeutral({ workflow_runs: 9, workflow_successes: 5, workflow_failures: 1, workflow_pending: 1 }), 2);
  assert.equal(workflowNeutral({}), null);
});

test("the report keeps only links that a browser can open", () => {
  const text = checkMarkdown({ repo: "a/b", decision: "ready", checks: [{ ...check("CI", "pass"), links: [{ label: "bad", url: "x" }, { label: "run", url: "https://github.com/a" }] }] });
  assert.match(text, /\*\*Go\*\*/);
  assert.match(text, /\[run\]/);
  assert.doesNotMatch(text, /\[bad\]/);
});
