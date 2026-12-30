// One suite and one fake GitHub of its own, for a single scenario of mandate-loop.mjs.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { docker } from "./container.mjs";
import { check, client, createKey, ready, runArgs } from "./suite.mjs";

const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];
const TEAM = ["scout", "judge", "reaper", "smith", "gatekeeper"].map(role => (
  { id: role, name: role, role, provider: "openai", model: "test" }));
const HIVE = "/api/products/hive-core";
// HiveCore dispatches a write only after these three have passed.
const TIERS = ["first-stack", "read-only-fleet", "write-dry-run"];

// Three lines. The fake AI changes the second one.
const SEED = `set -e
for full in $REPOS; do
  git init --quiet --initial-branch main /tmp/$full; cd /tmp/$full
  printf 'one\\ntwo\\nthree\\n' > calc.txt; git add calc.txt; git commit --quiet --message seed
  git clone --quiet --bare . /forge/$full.git
  git clone --quiet --bare --shared /forge/$full.git /forge/bot/\${full#*/}.git
done`;

export async function createWorld({ image, id, repos, env = {}, tiers = TIERS, ...settings }) {
  const suite = `${id}-suite`;
  const host = `${id}.test`;
  const made = [];
  /** Run git as the suite's own user, which owns every repository. */
  const git = (script, env = {}, user = "10001") => docker("run", "--rm", "--user", user, "--entrypoint", "sh",
    ...Object.entries({
      HOME: "/tmp", GIT_AUTHOR_NAME: "test", GIT_AUTHOR_EMAIL: "test@example.com",
      GIT_COMMITTER_NAME: "test", GIT_COMMITTER_EMAIL: "test@example.com", ...env,
    }).flatMap(([name, value]) => ["--env", `${name}=${value}`]),
    "--volume", `${id}-forge:/forge`, image, "-c", script);

  async function start() {
    docker("network", "create", id);
    made.push(["network", "rm", id]);
    docker("volume", "create", `${id}-forge`);
    docker("volume", "create", `${id}-data`);
    made.unshift(["volume", "rm", "--force", `${id}-forge`, `${id}-data`]);
    git("chown 10001 /forge", {}, "0");
    git(SEED, { REPOS: Object.keys(repos).join(" ") });
    made.unshift(["rm", "--force", "--volumes", suite, `${id}-forge`]);
    docker("run", "--detach", "--name", `${id}-forge`, "--network", id, "--network-alias", host, "--publish", "127.0.0.1::80",
      "--env", `WORLD=${JSON.stringify({ repos, ...settings })}`, "--volume", `${id}-forge:/forge`,
      "--volume", `${resolve("scripts/release-test/fake-forge.mjs")}:/fake.mjs:ro`, NODE_IMAGE, "node", "/fake.mjs");
    // Products check their GitHub token once, at startup, and keep the answer (#100).
    await world.until("the fake GitHub", () => world.github().catch(() => false));
    docker(...runArgs({ image, name: suite, options: [
      "--network", id, "--volume", `${id}-data:/var/lib/patchhive`, "--volume", `${id}-forge:/forge`,
      ...Object.entries({
        PATCHHIVE_TEST_GITHUB_API_URL: `http://${host}`,
        PATCHHIVE_OPT_OUT_FEED_URL: `http://${host}/opt-outs`,
        OPENAI_BASE_URL: `http://${host}/v1`,
        PATCHHIVE_GITHUB_TOKEN_RO: "release-test",
        REPO_REAPER_GITHUB_TOKEN_RW: "release-test",
        PROVIDER_API_KEY: "release-test",
        PATCHHIVE_ENCRYPTION_KEY: "release-test-release-test-release-test",
        HIVECORE_ENCRYPTION_KEY: "release-test-release-test-release-test",
        BOT_GITHUB_USER: "bot",
        BOT_GITHUB_EMAIL: "bot@example.com",
        HIVE_CORE_PR_RECONCILE_INTERVAL_SECONDS: "30",
        // The image turns this on, and its warning keeps HiveCore from ever dispatching.
        // The "image as shipped" scenario records that. The others need a working loop.
        REFACTOR_SCOUT_ALLOW_REMOTE_FS: "false",
        ...env,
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
    git,
    /** Run SQL on the suite's database, for a state that no request can bring about. */
    sql: statement => docker("run", "--rm", "--user", "10001:10001", "--volume", `${id}-data:/data`, NODE_IMAGE, "node", "-e",
      `new (require("node:sqlite").DatabaseSync)("/data/patchhive.db").exec(process.argv[1])`, statement),

    /** What GitHub saw. `change` closes a pull request or changes how the fake behaves. */
    async github(change) {
      const port = docker("port", `${id}-forge`, "80/tcp").split("\n")[0];
      const response = await fetch(`http://${port}/_test`, { method: "POST", body: JSON.stringify(change ?? {}) });
      return response.json();
    },

    /** Pair RepoReaper with its key, then pass HiveCore's own checks as an owner would. */
    async earnAutonomy(wanted) {
      await hive("/products/repo-reaper/provision-service-token", { operator_api_key: world.reaperKey });
      for (const tier of wanted) {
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
      const reaper = path => ask(`/api/products/repo-reaper${path}`, { key: world.reaperKey });
      const { runs } = (await reaper("/runs")).body;
      const details = await Promise.all(runs.map(run => reaper(`/runs/${run.id}`)));
      return details.flatMap(({ body }) => body.attempts ?? []);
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
      for (const args of made) {
        try { docker(...args); } catch { /* it never started */ }
      }
    },
  };

  try {
    await start();
    key = await createKey(suite, "suite");
    world.reaperKey = await createKey(suite, "repo-reaper");
    const team = await ask("/api/products/repo-reaper/agents", { key: world.reaperKey, body: { agents: TEAM } });
    check(team.status === 200, "save the AI team", team);
    await world.earnAutonomy(tiers);
    return world;
  } catch (error) {
    world.stop();
    throw error;
  }
}
