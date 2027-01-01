import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_FORM, scopeProblem, toForm, toParams } from "./scope.js";
import { comparison, headline, markers, radar, scanMarkdown, tieReason } from "./signals.js";

const repo = (name, priority_score, more = {}) => ({ full_name: `acme/${name}`, priority_score, todo_available: true, fixme_available: true, ...more });

test("the most urgent repository is nearest the middle of the radar", () => {
  const [first, second] = radar([repo("calm", 10), repo("loud", 90, { stale_issues: 40 })]);
  const away = ({ x, y }) => Math.hypot(x - 50, y - 50);
  assert.equal(first.repo.full_name, "acme/loud");
  assert.ok(away(first) < away(second));
  assert.ok(first.size > second.size);
});

test("twenty-five equal repositories keep apart and inside the radar", () => {
  const places = radar(Array.from({ length: 25 }, (_, index) => repo(`r${index}`, 30)));
  for (const { x, y } of places) assert.ok(x > 2 && x < 98 && y > 2 && y < 98);
  for (const one of places) for (const other of places) if (one !== other) assert.ok(Math.hypot(one.x - other.x, one.y - other.y) > 5);
});

test("a scope survives being saved and read", () => {
  const form = { ...DEFAULT_FORM, topics: "cli, tools" };
  assert.deepEqual(toForm(toParams(form)), form);
  assert.equal(toParams({ ...form, target_repo: " acme/loud " }).search_query, "repo:acme/loud");
  assert.match(scopeProblem({ ...form, max_repos: "26" }), /from 1 through 25/);
  assert.match(scopeProblem({ ...form, topics: "", languages: "" }), /Provide/);
});

test("totals of two scans with mostly other repositories are not compared", () => {
  assert.equal(comparison({ steady_repos: 1, new_repos: 7 }).same, false);
  assert.equal(comparison({ steady_repos: 5, rising_repos: 1, new_repos: 2 }).same, true);
});

test("a failed code search is never shown as zero", () => {
  assert.equal(markers(repo("a", 1, { todo_available: false, fixme_available: false })), "code search unavailable");
  assert.match(scanMarkdown({ id: "1", repos: [repo("a", 1, { fixme_available: false, todo_count: 2 })] }), /2 files with a TODO or FIXME, partly searched/);
});

test("the headline names the first repository and why", () => {
  const answer = headline({ repos: [repo("calm", 3), repo("loud", 71.4, { score_breakdown: [{ label: "Stale backlog", impact: 24 }] })] });
  assert.equal(answer.title, "loud needs you first");
  assert.match(answer.lead, /71 of 100. Mostly because of stale backlog/);
  assert.match(headline({ repos: [], warnings: ["x"] }).lead, /could not read everything/);
});

test("a tie is broken by stale bug reports, then stale issues, then stars, and says so", () => {
  const repos = [repo("a", 80, { stale_bug_issues: 2, stars: 900 }), repo("b", 80, { stale_bug_issues: 5 }), repo("c", 79.8), repo("d", 20)];
  assert.match(tieReason(repos[1], repos), /acme\/a has the same score.*more stale bug reports \(5\)/);
  assert.match(tieReason(repos[0], repos), /less than a point: 80.0 and 79.8/);
  assert.equal(tieReason(repos[2], repos), "");
});
