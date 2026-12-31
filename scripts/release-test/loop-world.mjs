// One suite and one fake GitHub of its own, for a single scenario of mandate-loop.mjs.
import { docker } from "./container.mjs";
import { NODE_IMAGE, startForge, TEAM } from "./forge.mjs";
import { check, client, createKey, ready, runArgs } from "./suite.mjs";

const HIVE = "/api/products/hive-core";
// HiveCore dispatches a write only after these three have passed.
const TIERS = ["first-stack", "read-only-fleet", "write-dry-run"];

export async function createWorld({ image, id, repos, ...settings }) {
  const suite = `${id}-suite`;
  const forge = await startForge({ image, id, repos, ...settings });

  async function start() {
    docker("volume", "create", `${id}-data`);
    docker(...runArgs({ image, name: suite, options: [
      "--network", id, "--volume", `${id}-data:/var/lib/patchhive`, "--volume", `${id}-forge:/forge`,
      ...Object.entries({
        ...forge.env,
        PATCHHIVE_ENCRYPTION_KEY: "release-test-release-test-release-test",
        HIVECORE_ENCRYPTION_KEY: "release-test-release-test-release-test",
        HIVE_CORE_PR_RECONCILE_INTERVAL_SECONDS: "30",
      }).flatMap(([name, value]) => ["--env", `${name}=${value}`]),
    ] }));
    await ready(suite);
  }

  let ask = client(suite);
  let key;
  const hive = async (path, body, method) => {
    const answer = await ask(HIVE + path, { key, body, method });
    check(answer.status === 200, `HiveCore ${path}`, answer);
    return answer.body.data;
  };

  const world = {
    hive,
    /** The same call, for a request that is expected to be refused. */
    tryHive: (path, body) => ask(HIVE + path, { key, body, method: "POST" }),
    git: forge.git,
    /** Ask RepoReaper itself. */
    reaper: (path, body) => ask(`/api/products/repo-reaper${path}`, { key: world.reaperKey, body }),
    github: forge.github,
    /** Run SQL on the suite's database, for a state that no request can bring about. */
    sql: statement => docker("run", "--rm", "--user", "10001:10001", "--volume", `${id}-data:/data`, NODE_IMAGE, "node", "-e",
      `new (require("node:sqlite").DatabaseSync)("/data/patchhive.db").exec(process.argv[1])`, statement),

    /** Pair RepoReaper with its key, then pass HiveCore's own checks as an owner would. */
    async earnAutonomy() {
      await hive("/products/repo-reaper/provision-service-token", { operator_api_key: world.reaperKey });
      for (const tier of TIERS) {
        const { latest_smoke: run } = await hive(`/setup/smoke/${tier}`, undefined, "POST");
        const bad = run.steps.filter(step => step.status !== "pass");
        check(run.status === "ready", `HiveCore's ${tier} check`, bad.map(step => `${step.slug} ${step.check}: ${step.message}`));
      }
    },

    async mandate(limits = {}) {
      return hive("/mandates", {
        name: "loop", objective: "Fix small bugs", requested_autonomy: "act_with_approval",
        scope: { search_query: "", topics: [], languages: ["rust"], min_stars: 1, max_repositories: 5, issues_per_repository: 20, stale_days: 30 },
        limits: { pr_budget: 5, cost_budget_cents_per_day: 1000, per_owner_open_prs: 5, cooldown_after_close_days: 0, ...limits },
      });
    },
    items: () => hive("/work-items"),
    async item(id) {
      return (await world.items()).find(item => item.id === id);
    },

    /** Wait until `good()` is true. The slowest thing here is HiveCore's 30-second reconciler. */
    async until(what, good) {
      for (let tries = 0; tries < 90; tries += 1) {
        if (await good()) return;
        await new Promise(done => setTimeout(done, 500));
      }
      throw new Error(`${what} never happened`);
    },

    /** One conductor tick: SignalHive looks, and HiveCore asks for approval of what it found. */
    async discover() {
      const answer = await world.tryHive("/conductor/ticks");
      return { answer, items: await world.items() };
    },
    grant: item => hive(`/approvals/${item.lifecycle.approval_id}/grant`, undefined, "POST"),
    dispatch: item => world.tryHive(`/approvals/${item.lifecycle.approval_id}/dispatch`),

    /** RepoReaper's own record of each issue it worked on. */
    async attempts() {
      const { reaper } = world;
      const { runs } = (await reaper("/runs")).body;
      const attempts = [];
      for (const { id } of runs) {
        // RepoReaper says 503 while its few database connections are all in use.
        let answer;
        await world.until(`reading run ${id}`, async () => (answer = await reaper(`/runs/${id}`)).status !== 503);
        check(answer.body.id === id, `run ${id}`, answer);
        attempts.push(...answer.body.attempts);
      }
      return attempts;
    },

    /** The machine loses power, and the container starts again. */
    async crash({ whileDown = () => {} } = {}) {
      docker("kill", suite);
      await whileDown();
      docker("start", suite);
      await ready(suite);
      ask.moved();
    },
    stop() {
      for (const args of [["rm", "--force", "--volumes", suite], ["volume", "rm", "--force", `${id}-data`]]) {
        try { docker(...args); } catch { /* it never started */ }
      }
      forge.stop();
    },
  };

  try {
    await start();
    key = await createKey(suite, "suite");
    world.reaperKey = await createKey(suite, "repo-reaper");
    const team = await ask("/api/products/repo-reaper/agents", { key: world.reaperKey, body: { agents: TEAM } });
    check(team.status === 200, "save the AI team", team);
    await world.earnAutonomy();
    return world;
  } catch (error) {
    world.stop();
    throw error;
  }
}
