import assert from "node:assert/strict";
import { test } from "node:test";
import { evidenceMarkdown, runMarkdown } from "./reports.js";
import { DEFAULTS, DRY_DEFAULTS, budgetOf, fromRequest, scopeProblem, toRequest } from "./scope.js";
import { LINE_LIMIT, NO_RUN, applyEvent, fromSaved, journeyOf, progressLabel, readEvents, subjectsOf, withQueueScores, workOf } from "./stream.js";
import { inOrder, missingRoles, toSave, withDefaults, withProvider } from "./team.js";
import { reasonLabel, reasonLines, statusLabel } from "./words.js";

const play = (events, run = { ...NO_RUN, running: true }) => events.reduce((next, [name, data]) => applyEvent(next, name, data), run);
const ISSUES = [["issues", { issues: [
  { id: "one/a:7", repo: "one/a", number: 7, title: "First", fixability_score: 90, fixability_reason: "Small" },
  { id: "two/b:7", repo: "two/b", number: 7, title: "Second", fixability_score: 70 },
] }]];

test("an event changes only its own issue, also when two repositories share a number", () => {
  const run = play([...ISSUES, ["issue_assign", { id: "one/a:7", reaper: "R" }], ["issue_result", { id: "two/b:7", status: "fixed", pr: { number: 12, url: "https://github.test/two/b/pull/12", draft: true } }]]);
  assert.deepEqual(run.issues.map((issue) => issue.status), ["assigned", "fixed"]);
  assert.equal(run.issues[1].prNumber, 12);
  assert.equal(run.issues[1].number, 7);
  assert.equal(run.issues[0].reason, "Small");
});

test("the end of a run is its own status, and nothing works any more", () => {
  const run = play([["run_started", { run_id: "r1" }], ["agent_status", { agent_id: "s", status: "working", task: "Scoring" }], ["done", { run_id: "r1", status: "cancelled", cost: 0.02 }]]);
  assert.equal(run.running, false);
  assert.equal(statusLabel(run.phase), "Stopped");
  assert.equal(run.cost, 0.02);
  assert.deepEqual(workOf(run, [{ id: "s", role: "scout" }], "scout").working, []);
});

test("an issue that a stop cut short is stopped, not skipped", () => {
  const run = play([...ISSUES, ["issue_result", { id: "one/a:7", status: "skipped", reason: "cancelled" }]]);
  assert.equal(statusLabel(run.issues[0].status), "Stopped");
});

test("lines past the limit are counted", () => {
  const run = play(Array.from({ length: LINE_LIMIT + 5 }, (_, index) => ["log", { msg: String(index) }]));
  assert.equal(run.lines.length, LINE_LIMIT);
  assert.equal(run.dropped, 5);
  assert.match(evidenceMarkdown(run, false), /5 earlier lines/);
});

test("events that arrive in pieces are put together", () => {
  const first = readEvents('event: phase\ndata: {"phase":"scan"}\n\nevent: lo');
  assert.deepEqual(first.events, [["phase", { phase: "scan" }]]);
  assert.deepEqual(readEvents(`${first.rest}g\ndata: {"msg":"a"}\n\n`).events, [["log", { msg: "a" }]]);
});

test("a saved run keeps what it did, and nothing works in it", () => {
  const run = fromSaved({ id: "r1", dry_run: false, status: "cancelled", total_cost_usd: 0.1, target_repo: "one/a", attempts: [{ id: "x", repo: "one/a", issue_number: 7, issue_title: "First", status: "skipped", skip_reason: "cancelled" }], events: [{ phase: "smith", message: "Reviewing", created_at: "2027-01-01T00:00:00Z" }] });
  assert.deepEqual([run.running, run.phase, run.cost, run.where, run.lines.length], [false, "cancelled", 0.1, "one/a", 1]);
  assert.equal(run.issues[0].status, "cancelled");
  assert.deepEqual(workOf(run, [{ id: "s", role: "smith" }], "smith").working, []);
});

test("a scope never falls back to a search, and a dry run has nothing for writing", () => {
  assert.match(scopeProblem(DEFAULTS), /owner\/name/);
  assert.equal(scopeProblem({ ...DEFAULTS, target_repo: "a/b" }), "");
  const dry = toRequest({ ...DRY_DEFAULTS, target_repo: "left/over" }, true);
  assert.equal(dry.target_repo, "");
  assert.equal("concurrency" in dry || "retry_count" in dry, false);
});

test("zero is kept where it means something", () => {
  const request = toRequest({ ...DEFAULTS, min_stars: "0", retry_count: "0", min_fixability_score: "0", cost_budget_usd: "0", max_issues: "0" });
  assert.deepEqual([request.min_stars, request.retry_count, request.min_fixability_score, request.cost_budget_usd, request.max_issues], [0, 0, 0, 0, 1]);
});

test("a saved schedule comes back as the same request", () => {
  const request = toRequest({ ...DEFAULTS, target_repo: "a/b", labels: "bug, docs" });
  assert.deepEqual(toRequest(fromRequest(request, "direct")), request);
});

test("the lower budget counts, and none is none", () => {
  assert.equal(budgetOf({ cost_budget_usd: "2" }, "0.5"), 0.5);
  assert.equal(budgetOf({ cost_budget_usd: "0" }, "0.5"), 0.5);
  assert.equal(budgetOf({ cost_budget_usd: "0" }, ""), 0);
});

test("another provider brings its model and address, and Codex takes no key", () => {
  const router = withProvider({ provider: "openai", model: "x", base_url: "", api_key: "k" }, "openrouter");
  assert.match(router.base_url, /openrouter/);
  assert.equal(withProvider(router, "openai").base_url, "");
  assert.equal(withProvider({ provider: "openai", base_url: "http://own" }, "custom").base_url, "http://own");
  const codex = withDefaults({ id: "a", api_key: "k", api_key_set: true }, { provider: "codex", model: "m", bot_user: "bot" });
  assert.deepEqual([codex.api_key, codex.api_key_set, codex.bot_user], ["", false, "bot"]);
  assert.equal("api_key_set" in toSave([codex])[0], false);
});

test("the squad is in the order of the work", () => {
  const team = inOrder([{ role: "smith", name: "S" }, { role: "scout", name: "A" }]);
  assert.deepEqual(team.map((agent) => agent.role), ["scout", "smith"]);
  assert.deepEqual(missingRoles(team).map((role) => role.id), ["judge", "reaper", "gatekeeper"]);
});

test("reasons are in words", () => {
  assert.deepEqual(reasonLines("a/b #2: smith_rejected\na/b #3: pr_budget_denied. Limit is 1."), ["a/b #2: The Smith rejected the patch.", "a/b #3: No pull request was left in the budget. Limit is 1."]);
  assert.equal(reasonLabel("confidence_40"), "The Smith was 40% confident, which is below the minimum.");
  assert.equal(reasonLabel("Already a sentence"), "Already a sentence");
  assert.equal(reasonLabel("brand_new"), "Brand new.");
  assert.match(runMarkdown({ id: "r", dry_run: false, status: "cancelled", total_fixed: 1, total_attempted: 2, total_cost_usd: 0.1, attempts: [] }), /Status: Stopped/);
});

const named = (number) => ({ id: number === 7 ? "one/a:7" : "one/a:8", repo: "one/a", number });
const TWO = [["issues", { issues: [
  { ...named(7), title: "First", fixability_score: 96, fixability_reason: "Small", status: "eligible" },
  { ...named(8), title: "Second", fixability_score: 42, status: "held" },
] }]];

test("an issue's journey has its score and its own lines, and no others", () => {
  const run = play([...TWO,
    ["agent_log", { agent: "Scout", msg: "Searching" }],
    ["agent_log", { agent: "Reaper", msg: "[#7] Writing", issue: named(7) }],
    ["agent_log", { agent: "Reaper", msg: "Other work", issue: named(8) }],
    ["agent_log", { agent: "Smith", msg: "Approved", issue: named(7) }],
  ]);
  assert.deepEqual(journeyOf(run, run.issues[0]).map((line) => line.text), ["Scored 96 out of 100. Small", "Writing", "Approved"]);
});

test("a saved journey is found by the attempt", () => {
  const event = (message, attempt) => ({ message, created_at: "2027-01-01T00:00:00Z", raw: { attempt_id: attempt } });
  const run = fromSaved({ id: "r", dry_run: false, attempts: [{ id: "x", repo: "one/a", issue_number: 7, status: "fixed" }], events: [event("Started", null), event("Patched", "x"), event("Other", "y")] });
  assert.deepEqual(journeyOf(run, run.issues[0]).map((line) => line.text), ["Patched"]);
});

test("an agent that finishes one issue still works on the other", () => {
  const work = (number, status) => ["agent_status", { agent_id: "r", status, task: "Writing", issue: named(number) }];
  const team = [{ id: "r", name: "R", role: "reaper" }];
  const run = play([...TWO, work(7, "working"), work(8, "working")]);
  assert.deepEqual(workOf(run, team, "reaper").numbers, ["#7", "#8"]);
  assert.deepEqual(workOf(play([work(7, "idle")], run), team, "reaper").numbers, ["#8"]);
  assert.deepEqual(workOf(play([["issue_result", { id: "one/a:8", status: "fixed" }]], run), team, "reaper").numbers, ["#7"]);
});

test("the top of the page says how far a run is", () => {
  const run = play([["phase", { phase: "scan" }], ...TWO]);
  assert.equal(progressLabel(run, false), "finding issues");
  assert.equal(progressLabel(run, true), "2 issues scored");
  assert.equal(progressLabel(play([["issue_assign", { id: "one/a:7" }]], run), false), "1 working · 0 fixed");
  assert.equal(progressLabel(play([["issue_result", { id: "one/a:7", status: "fixed" }]], run), false), "0 working · 1 fixed");
  assert.equal(progressLabel({ ...run, stopping: true }, false), "stopping");
});

test("a report from an earlier version shows the scores of the queue", () => {
  const { issues } = play(TWO);
  const old = { recommendation: "safe", top_candidate: { repo: "One/a", title: "First", score: 90 }, candidates: [{ repo: "one/a", title: "Second", score: 62, call: "attempt" }, { repo: "one/a", title: "Unknown", score: 70, call: "skip" }] };
  const report = withQueueScores(old, issues);
  assert.equal(report.top_candidate.score, 96);
  assert.deepEqual(report.candidates.map(({ call, score }) => [score, call]), [[42, "held"], [null, "skip"]]);
});

test("a run keeps the settings it was started with and the lessons it gave", () => {
  const lesson = { candidate_id: "c1", title: "Keep Unicode", issue: named(7) };
  const settings = { target_repo: "one/a", cost_budget_usd: 0.25, concurrency: 2 };
  const live = play([["run_started", { run_id: "r1", settings }], ["failguard_lesson", lesson]]);
  assert.deepEqual([live.where, live.budget, live.settings.concurrency, live.lessons], ["one/a", 0.25, 2, [lesson]]);
  const saved = fromSaved({ id: "r1", settings, events: [{ source: "failguard.candidate", artifact: { metadata: lesson }, created_at: "2027-01-01T00:00:00Z" }] });
  assert.deepEqual([saved.budget, saved.lessons], [0.25, [lesson]]);
});

test("a run leads to other products by its pull requests, or by its only repository", () => {
  const issue = (repo, prNumber) => ({ repo, prNumber });
  assert.deepEqual(subjectsOf([issue("acme/calc", 3), issue("acme/web"), issue("acme/web", 4)]), [{ repo: "acme/calc", number: 3 }, { repo: "acme/web", number: 4 }]);
  assert.deepEqual(subjectsOf([issue("acme/calc"), issue("acme/calc", null)]), [{ repo: "acme/calc" }]);
  assert.deepEqual(subjectsOf([issue("acme/calc"), issue("acme/web")]), []);
  assert.deepEqual(subjectsOf([]), []);
});
