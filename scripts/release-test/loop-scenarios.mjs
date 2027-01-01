// What mandate-loop.mjs runs. See that file for what `today`, `issue` and `should` mean.
import assert from "node:assert/strict";

const seven = { number: 7, title: "Wrong second line", age: 200 };
const eight = { number: 8, title: "Second line is off", age: 100 };
const calc = { repos: { "acme/calc": [seven] } };
const two = { repos: { "acme/calc": [seven], "beta/tool": [eight] } };

/** Discover, approve and dispatch everything that was found, one after the other. */
async function loop(world, limits) {
  await world.mandate(limits);
  const { items } = await world.discover();
  assert.ok(items.length, "discovery found nothing");
  for (const item of items) {
    await world.grant(item);
    await world.dispatch(item);
  }
  return items;
}

/** Start a dispatch, and wait until it has got as far as `request`. Returns the one still running. */
async function dispatchUntil(world, item, request) {
  const running = world.dispatch(item).catch(() => "cut off");
  await world.until(request, async () => (await world.github()).requests.includes(request));
  return { running };
}
const asked = ({ requests }) => requests.filter(line => line.startsWith("POST /v1/")).length;
/** The one work item, once RepoReaper's end of it has reached HiveCore. */
const settled = (world, state) => world.until(`work that is ${state}`, async () => {
  const [{ lifecycle }] = await world.items();
  return lifecycle.state === state && (state !== "dispatched" || lifecycle.receiving_run_id);
});
const PATCH = "AI writes the patch";
const PULL = "POST /repos/acme/calc/pulls";

const nothing = { pulls: [], work: [], attempts: [], slots: [], outcomes: [] };
const shipped = {
  pulls: ["acme/calc closes #7, open"], work: ["acme/calc issue:7: dispatched"], attempts: ["acme/calc #7: fixed"],
  slots: ["committed"], outcomes: [],
};
const merged = {
  pulls: ["acme/calc closes #7, merged"], work: ["acme/calc issue:7: merged"], attempts: ["acme/calc #7: fixed"],
  slots: ["released"], outcomes: ["merged"],
};

export const SCENARIOS = [
  {
    name: "one issue, from discovery to merge",
    setup: calc,
    async act(world) {
      const [found] = await loop(world);
      const { reservations } = await world.hive("/pr-budgets");
      const { pulls } = await world.github();
      const { lifecycle } = await world.item(found.id);
      // One target and one run all the way: the work, RepoReaper's run, the slot and the pull request.
      assert.equal(found.proposal.identity.subject_ref, "issue:7");
      assert.equal(found.proposal.origin.product_slug, "signal-hive");
      assert.equal(reservations[0].run_id, lifecycle.receiving_run_id);
      assert.equal(reservations[0].lifecycle.pr_url, pulls[0].html_url);
      assert.equal(pulls[0].head.ref, "reaper/issue-7");
      assert.equal(pulls[0].draft, true, "tests are off, so the pull request must be a draft");
      await world.github({ close: 100, merged: true });
      await world.until("the outcome", async () => (await world.item(found.id)).lifecycle.state === "completed");
      const outcome = (await world.hive("/events")).find(event => event.event_kind === "outcome_observed");
      assert.equal(outcome.entity_id, found.id);
      assert.equal(outcome.evidence.run_id, lifecycle.receiving_run_id);
    },
    today: merged,
  },
  {
    name: "a mandate in the image as it ships",
    setup: calc,
    async act(world) {
      // The image lets RefactorScout scan for callers elsewhere. HiveCore accepts that, and still shows the warning.
      const { latest_smoke: fleet } = await world.hive("/setup/smoke/read-only-fleet", undefined, "POST");
      assert.equal(fleet.status, "ready");
      const { evidence } = fleet.steps.find(step => step.slug === "refactor-scout" && step.check === "startup");
      assert.ok(evidence.warnings.some(warning => warning.code === "remote_filesystem"), JSON.stringify(evidence));
      await loop(world);
    },
    today: shipped,
  },
  {
    name: "the same approval pressed twice at once",
    setup: calc,
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      const answers = await Promise.all([world.dispatch(item), world.dispatch(item)]);
      assert.deepEqual(answers.map(answer => answer.status).sort(), [200, 409]);
    },
    today: shipped,
  },
  {
    name: "a second approval while RepoReaper is busy",
    setup: { ...two, aiWaits: true },
    async act(world) {
      await world.mandate();
      const { items } = await world.discover();
      const [first, second] = ["acme/calc", "beta/tool"].map(repo => items.find(item => item.proposal.identity.repository === repo));
      await world.grant(first);
      await world.grant(second);
      const { running } = await dispatchUntil(world, first, PATCH);
      await world.dispatch(second);
      const { lifecycle } = await world.item(second.id);
      assert.equal(lifecycle.retryable, true, "work that never ran must get another turn");
      await world.github({ world: { aiWaits: false } });
      await running;
    },
    today: { ...shipped, work: [...shipped.work, "beta/tool issue:8: blocked"] },
  },
  {
    name: "no AI budget for the day",
    setup: calc,
    async act(world) {
      await world.mandate({ cost_budget_cents_per_day: 0 });
      const { items: [item] } = await world.discover();
      assert.match(`${item.lifecycle.reason}`, /^Resource admission denied/);
    },
    today: { ...nothing, work: ["acme/calc issue:7: blocked"] },
  },
  {
    name: "no pull request slot left when the patch is ready",
    setup: calc,
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      await world.hive("/pr-budgets", { suite_limit: 0, products: [{ product: "repo-reaper", limit: 0 }] }, "PUT");
      await world.dispatch(item);
    },
    today: { ...nothing, work: ["acme/calc issue:7: blocked"], attempts: ["acme/calc #7: pr_budget_denied"] },
  },
  {
    name: "a patch that TrustGate holds",
    setup: { ...calc, fix: 'password = "hunter2hunter2"' },
    act: world => loop(world),
    today: { ...nothing, work: ["acme/calc issue:7: blocked"], attempts: ["acme/calc #7: trust_gate_blocked"] },
  },
  {
    name: "a fork that is behind the project",
    setup: calc,
    async act(world) {
      world.git(`set -e; git clone --quiet /forge/acme/calc.git /tmp/calc; cd /tmp/calc
        sed -i s/two/zwei/ calc.txt; git commit --quiet --all --message newer; git push --quiet`);
      await loop(world);
      const merge = world.git(`set -e; cd /forge/bot/calc.git
        git fetch --quiet /forge/acme/calc.git main:upstream
        git merge-tree --write-tree upstream reaper/issue-7 > /dev/null && echo clean || echo conflict`);
      assert.equal(merge, "clean", "the pull request must apply to the project as it is now");
    },
    today: shipped,
  },
  {
    name: "an issue that RepoReaper ranks below another",
    setup: { repos: { "acme/calc": [seven, eight] }, best: 8 },
    act: world => loop(world),
    today: shipped,
  },
  {
    name: "an approved issue without the label that RepoReaper looks for",
    setup: calc,
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.github({ world: { repos: { "acme/calc": [{ ...seven, unlabeled: true }, eight] } } });
      await world.grant(item);
      await world.dispatch(item);
    },
    today: shipped,
  },
  {
    name: "an issue that is closed before its approval",
    setup: { repos: { "acme/calc": [seven, eight] } },
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.github({ world: { closed: [7] } });
      const before = asked(await world.github());
      await world.grant(item);
      await world.dispatch(item);
      assert.equal(asked(await world.github()), before, "there is nothing to spend AI on");
    },
    today: { ...nothing, work: ["acme/calc issue:7: abandoned"] },
  },
  {
    name: "an issue that is closed while the patch is written",
    setup: { ...calc, aiWaits: true },
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      const { running } = await dispatchUntil(world, item, PATCH);
      await world.github({ world: { closed: [7], aiWaits: false } });
      await running;
    },
    today: { ...nothing, work: ["acme/calc issue:7: blocked"], attempts: ["acme/calc #7: issue_closed"] },
  },
  {
    name: "an AI that stops answering",
    setup: calc,
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      await world.github({ world: { aiFails: true } });
      await world.dispatch(item);
    },
    today: { ...nothing, work: ["acme/calc issue:7: blocked"] },
  },
  {
    name: "a patch that does not apply",
    setup: { ...calc, fix: null },
    act: world => loop(world),
    today: { ...nothing, work: ["acme/calc issue:7: failed"], attempts: ["acme/calc #7: patch_error"] },
  },
  {
    name: "two repositories whose issues share a number",
    setup: { repos: { "acme/calc": [seven], "beta/tool": [seven] } },
    act: world => loop(world),
    today: {
      pulls: ["acme/calc closes #7, open", "beta/tool closes #7, open"],
      work: ["acme/calc issue:7: dispatched", "beta/tool issue:7: dispatched"],
      attempts: ["acme/calc #7: fixed", "beta/tool #7: fixed"],
      slots: ["committed", "committed"], outcomes: [],
    },
  },
  {
    name: "a pull request whose confirmation is lost",
    setup: { ...calc, onPull: "lose" },
    act: world => loop(world),
    today: shipped,
  },
  {
    name: "a pull request that GitHub fails to create",
    setup: { ...calc, onPull: "fail" },
    async act(world) {
      await loop(world);
      assert.equal(world.git("git -C /forge/bot/calc.git branch --list 'reaper/*'"), "", "no branch may be left behind");
    },
    today: { ...nothing, work: ["acme/calc issue:7: failed"], attempts: ["acme/calc #7: error"], slots: ["released"] },
  },
  {
    name: "one of two pull requests from a run is closed",
    setup: { repos: { "acme/calc": [seven, eight] } },
    async act(world) {
      const { id } = await world.mandate(); // It allows this owner more than one open pull request.
      const { approval } = await world.hive("/products/repo-reaper/actions/run", {
        payload: { target_repo: "acme/calc", target_selection_mode: "direct", max_issues: 2, hivecore_mandate_id: id },
      });
      await world.hive(`/approvals/${approval.id}/grant`, undefined, "POST");
      await world.hive(`/approvals/${approval.id}/dispatch`, undefined, "POST");
      // RepoReaper fixes both at the same time, so either can get the first pull request.
      const { pulls } = await world.github();
      const { number } = pulls.find(pull => pull.title.includes("closes #7"));
      await world.github({ close: number, merged: false });
      await world.reaper("/pr-tracking/refresh", {});
      await world.until("the outcome", async () => (await world.items()).length === 1);
      return number;
    },
    today: number => ({
      pulls: ["acme/calc closes #7, closed", "acme/calc closes #8, open"],
      work: [`acme/calc https://github.com/acme/calc/pull/${number}: closed_unmerged`],
      attempts: ["acme/calc #7: fixed", "acme/calc #8: fixed"], slots: ["committed", "released"], outcomes: ["closed_unmerged"],
    }),
  },
  {
    name: "a crash between approval and dispatch",
    setup: calc,
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      await world.crash();
      await world.dispatch(item);
    },
    today: shipped,
  },
  {
    name: "a crash while the patch is written",
    setup: { ...calc, aiWaits: true },
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      await dispatchUntil(world, item, PATCH);
      await world.crash();
      assert.equal((await world.dispatch(item)).status, 409, "the approval was already used");
      await settled(world, "failed");
      const { lifecycle } = await world.item(item.id);
      assert.equal(lifecycle.retryable, true, "nothing was published, so it may be tried again");
      assert.match(lifecycle.reason, /RepoReaper stopped while it worked on this issue/);
    },
    today: { ...nothing, work: ["acme/calc issue:7: failed"], attempts: ["acme/calc #7: error"] },
  },
  {
    name: "a crash while GitHub creates the pull request",
    setup: { ...calc, onPull: "hang" },
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      await dispatchUntil(world, item, PULL);
      await world.crash();
      await settled(world, "dispatched");
      await world.until("the slot", async () => (await world.hive("/pr-budgets")).reservations[0].lifecycle.state === "committed");
    },
    today: shipped,
  },
  {
    name: "a crash after the push, before the pull request",
    setup: { ...calc, onPull: "drop" },
    async act(world) {
      await world.mandate();
      const { items: [item] } = await world.discover();
      await world.grant(item);
      await dispatchUntil(world, item, PULL);
      await world.crash();
      await settled(world, "failed");
      assert.equal(world.git("git -C /forge/bot/calc.git branch --list 'reaper/*'"), "", "the branch would block the next attempt");
    },
    today: { ...nothing, work: ["acme/calc issue:7: failed"], attempts: ["acme/calc #7: error"], slots: ["released"] },
  },
  {
    name: "a merge while the suite is down",
    setup: calc,
    async act(world) {
      const [found] = await loop(world);
      await world.crash({ whileDown: () => world.github({ close: 100, merged: true }) });
      await world.until("the outcome", async () => (await world.item(found.id)).lifecycle.state === "completed");
      // A second start must not count the same merge again.
      await world.crash();
    },
    today: merged,
  },
  {
    name: "a crash while the outcome is saved",
    setup: calc,
    async act(world) {
      await loop(world);
      // Refusing the outcome leaves what a crash there leaves.
      const stop = () => world.sql("CREATE TRIGGER stop BEFORE INSERT ON hive_core_work_outcomes BEGIN SELECT RAISE(ABORT, 'crash'); END");
      await world.crash({ whileDown: async () => { stop(); await world.github({ close: 100, merged: true }); } });
      await world.until("the reconciler", async () => (await world.hive("/pr-budgets")).reconciliation.value?.state === "failed");
      assert.equal((await world.hive("/pr-budgets")).reservations[0].lifecycle.state, "committed", "no slot without its outcome");
      await world.crash({ whileDown: () => world.sql("DROP TRIGGER stop") });
      await world.until("the outcome", async () => (await world.items())[0].lifecycle.state === "completed");
    },
    today: merged,
  },
];
