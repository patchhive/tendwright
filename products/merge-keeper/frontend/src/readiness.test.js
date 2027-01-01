import assert from "node:assert/strict";
import { test } from "node:test";
import { gatesOf, latestChecks } from "./readiness.js";

const states = (result) => Object.fromEntries(gatesOf(result).map((gate) => [gate.id, gate.state]));

test("the board keeps the latest check of each pull request, whatever the letter case", () => {
  const checks = latestChecks([
    { id: "old", repo: "Acme/Calc", pr_number: 7, created_at: "2026-12-30T10:00:00Z" },
    { id: "other", repo: "acme/calc", pr_number: 8, created_at: "2026-12-30T12:00:00Z" },
    { id: "new", repo: "acme/calc", pr_number: 7, created_at: "2026-12-31T10:00:00Z" },
  ]);
  assert.deepEqual(checks.map((check) => check.id), ["new", "other"]);
});

test("a blocker closes its gate, a warning holds it, and an unfamiliar finding counts as risk", () => {
  assert.deepEqual(
    states({
      blockers: [{ key: "checks-failing", label: "Checks are failing" }],
      warnings: [{ key: "no-approval", label: "No current approval" }, { key: "checks-pending" }, { key: "something-new" }],
    }),
    { approvals: "waiting", checks: "closed", threads: "open", merge: "open", risk: "waiting" },
  );
});

test("a number that was not saved is unknown, not zero", () => {
  const [approvals, checks, threads, merge] = gatesOf({ metrics: {}, mergeable: "unknown" });
  assert.deepEqual([approvals.reason, checks.reason, threads.reason, merge.reason], ["Unknown approvals", "Unknown passed", "Unknown open", "Not known yet"]);
});

test("an approval that nobody has to give is not shown as passed", () => {
  const approvals = (result) => gatesOf({ approval_required: false, ...result })[0].state;
  assert.equal(approvals({ metrics: { approvals: 0, unreviewed: true } }), "off");
  assert.equal(approvals({ metrics: { approvals: 1 } }), "open");
  assert.equal(approvals({ metrics: { approvals: 0 }, blockers: [{ key: "changes-requested" }] }), "closed");
});

test("a pull request that nobody reviewed says so, also where no approval is required", () => {
  const approvals = (metrics, warnings) => { const { reason, state } = gatesOf({ metrics, warnings })[0]; return [state, reason]; };
  assert.deepEqual(approvals({ approvals: 0, unreviewed: true }), ["open", "Nobody has reviewed this"]);
  assert.deepEqual(approvals({ approvals: 0, unreviewed: false }), ["open", "0 approvals"]);
  assert.deepEqual(approvals({ approvals: 0, unreviewed: true }, [{ key: "no-approval", label: "No current approval" }]), ["waiting", "No current approval"]);
});
