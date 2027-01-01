import assert from "node:assert/strict";
import { test } from "node:test";
import { conflicts, headline, jumpOf, odometer, rivals, scanMarkdown, warningLabel } from "./upgrades.js";

const item = (package_name, recommendation, manifests = [], more = {}) => ({ key: package_name, package_name, recommendation, score: 10, manifests, pull_requests: [{ number: 1, from_version: "1.0.0", to_version: "1.1.0" }], ...more });

test("the odometer marks the wheel that turned, and refuses versions it cannot read", () => {
  assert.deepEqual(odometer("1.35.1", "1.38.0").wheels.map((wheel) => wheel.state), ["still", "turned", "reset"]);
  assert.equal(odometer("3", "4").turned, 0);
  assert.equal(odometer("0.6.20", "0.7.5").beforeOne, true);
  assert.equal(odometer("1.0", "main"), null);
  assert.equal(odometer("", "2.0.0"), null);
});

test("an alert without a pull request still names the safe version", () => {
  assert.deepEqual(jumpOf({ alerts: [{ first_patched_version: "3.0.3" }] }), { from: "", to: "3.0.3", dial: null });
});

test("only files that two open upgrades change are conflicts", () => {
  const items = [item("a", "watch", ["Cargo.lock", "only-a"]), item("b", "update_now", ["Cargo.lock"]), item("c", "watch", ["Cargo.lock"], { pull_requests: [] })];
  const { columns, rows } = conflicts(items);
  assert.deepEqual(rows, [{ file: "Cargo.lock", keys: ["b", "a"] }]);
  assert.deepEqual(columns.map((entry) => entry.key), ["b", "a"]);
  assert.deepEqual(rivals(items[0], items).map((entry) => entry.key), ["b"]);
});

test("an unread source is never an empty plan", () => {
  const denied = "GET /repos/a/b/dependabot/alerts 403 Forbidden";
  assert.match(headline({ items: [], warnings: [denied] }).title, /Not everything/);
  assert.match(warningLabel(denied), /needs permission/);
  assert.equal(headline({ items: [item("a", "update_now")] }).title, "Upgrade a today");
  assert.match(scanMarkdown({ repo: "a/b", items: [], warnings: [denied] }), /Do not take this as a clean result/);
});
