import assert from "node:assert/strict";
import { test } from "node:test";
import { entriesIn, NEIGHBORS, pullOf, relatedWork } from "./related-work.js";

const list = (slug, entries, name) => ({ neighbor: NEIGHBORS.find((one) => one.slug === slug && one.name === name), entries });
const gate = (id, pr_number, day, recommendation = "block") => ({ id, repo: "acme/calc", pr_number, recommendation, created_at: `2027-01-0${day}T00:00:00Z` });

test("only the newest answer about the same pull request is linked", () => {
  const rows = relatedWork([{ repo: "Acme/Calc", number: 7 }], [list("trust-gate", [gate("old", 7, 1), gate("new", 7, 3, "warn"), gate("other", 8, 4)])], "review-bee");
  assert.deepEqual(rows.map((row) => [row.address, row.label]), [["/apps/trust-gate/?run=new", "Needs a look"]]);
});

test("a rejection leads to its FailGuard candidate, in any state", () => {
  const candidate = { id: "c1", status: "dismissed", source_ref: "https://github.com/acme/calc/pull/7", updated_at: "2027-01-01T00:00:00Z" };
  const rows = relatedWork([{ repo: "acme/calc", number: 7 }], [list("repo-memory", [candidate], "FailGuard")], "trust-gate");
  assert.equal(rows[0].address, "/apps/repo-memory/?tab=failguard&candidate=c1");
  assert.equal(rows[0].label, "Dismissed");
});

test("a repository without a pull request gets no answers about pull requests", () => {
  const release = { id: "r", repo: "acme/calc", decision: "ready", created_at: "2027-01-01T00:00:00Z" };
  const rows = relatedWork([{ repo: "acme/calc" }, { repo: "acme/calc" }], [list("trust-gate", [gate("g", 7, 1)]), list("release-sentry", [release])], "flake-sting");
  assert.deepEqual(rows.map((row) => row.id), ["r"]);
});

test("every pull request of one RepoReaper mission leads to that mission", () => {
  const pull = (pr_number, more) => ({ repo: "acme/calc", pr_number, run_id: "m1", opened_at: "2027-01-01T00:00:00Z", state: "open", merged: 0, ...more });
  const reaper = NEIGHBORS.find((one) => one.slug === "repo-reaper");
  const entries = entriesIn(reaper, { prs: [pull(3, { state: "closed", merged: 1 }), pull(4), pull(5, { state: "closed" })] });
  const rows = relatedWork([3, 4, 5].map((number) => ({ repo: "acme/calc", number })), [list("repo-reaper", entries)], "trust-gate");
  assert.deepEqual(rows.map((row) => [row.address, row.label]), ["Wrote it, merged", "Wrote it, open", "Wrote it, closed"].map((label) => ["/apps/repo-reaper/?run=m1", label]));
  assert.equal(entriesIn(reaper, { error: "no" }), null);
});

test("a page never links to itself", () => {
  assert.deepEqual(relatedWork([{ repo: "acme/calc", number: 7 }], [list("trust-gate", [gate("g", 7, 1)])], "trust-gate"), []);
});

test("only a link to a pull request names one", () => {
  assert.deepEqual(pullOf("https://github.com/acme/calc/pull/7/files"), { repo: "acme/calc", number: 7 });
  assert.equal(pullOf("https://github.com/acme/calc/issues/7"), null);
  assert.equal(pullOf("diff:abc"), null);
});

test("reads every product's own shape of history, and never takes a wrong one for an empty one", () => {
  const neighbor = (slug, name) => NEIGHBORS.find((one) => one.slug === slug && one.name === name);
  assert.deepEqual(entriesIn(neighbor("trust-gate"), { reviews: [1] }), [1]);
  assert.deepEqual(entriesIn(neighbor("repo-memory"), { history: [1] }), [1]);
  assert.deepEqual(entriesIn(neighbor("repo-memory", "FailGuard"), { candidates: [1] }), [1]);
  for (const slug of ["review-bee", "merge-keeper", "release-sentry", "flake-sting", "dep-triage", "vuln-triage"]) assert.deepEqual(entriesIn(neighbor(slug), [1]), [1]);
  assert.equal(entriesIn(neighbor("trust-gate"), []), null);
  assert.equal(entriesIn(neighbor("review-bee"), { reviews: [1] }), null);
});
