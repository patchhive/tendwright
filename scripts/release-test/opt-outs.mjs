#!/usr/bin/env node
// Check that each product, alone in a built image, leaves a repository on the public
// opt-out list alone.
//
//   scripts/release-test/opt-outs.mjs <image> <product> [<product> ...]
//   scripts/release-test/opt-outs.mjs <image> all
//
// Every check also runs with an empty list, where the product must do its job. So a
// product that is broken cannot pass as one that respects the list.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { docker, fakeIsUp, startProduct } from "./container.mjs";

const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];
const repo = "acme/calc";
const agents = ["scout", "judge", "reaper", "smith", "gatekeeper"].map(role => (
  { id: role, name: role, role, provider: "openai", model: "test" }));

// Each check has a fake GitHub of its own, which also serves the list in the named state.
const CHECKS = {
  "signal-hive": {
    listed: async ask => {
      const { status, body } = await ask("/scan", signalScan);
      return status === 200 && body.repos.length === 0;
    },
    empty: async ask => (await ask("/scan", signalScan)).body.repos.some(item => item.full_name === repo),
    missing: async ask => (await ask("/scan", signalScan)).body.repos.some(item => item.full_name === repo),
  },
  "refactor-scout": {
    listed: async ask => refusedByPolicy(await ask("/scan/local", { repo_path: repo })),
    // It clones from github.com, which the test cannot reach. Getting that far is enough.
    empty: async ask => !refusedByPolicy(await ask("/scan/local", { repo_path: repo })),
    missing: async ask => !refusedByPolicy(await ask("/scan/local", { repo_path: repo })),
  },
  "repo-reaper": {
    listed: async (ask, github) => (await reaperRun(ask)) && github.writes() === 0 && github.aiCalls() === 0,
    // The first write is a comment on the issue. The fake refuses it, which ends the attempt.
    empty: async (ask, github) => (await reaperRun(ask)) && github.writes() > 0 && github.aiCalls() > 0,
    // The owner opts out while the AI scores the issues, so after the run chose its targets.
    late: async (ask, github) => (await reaperRun(ask)) && github.writes() === 0 && github.aiCalls() === 1,
    missing: async (ask, github) =>
      (await reaperRun(ask)).includes("opt-out list has not been read") && github.writes() === 0 && github.aiCalls() === 0,
  },
};
const signalScan = {
  search_query: "", topics: [], languages: ["rust"], min_stars: 1, max_repos: 3, issues_per_repo: 20, stale_days: 30,
};
const refusedByPolicy = ({ status, body }) => status === 403 && /policy blocks/.test(body.error);

async function reaperRun(ask) {
  const team = await ask("/agents", { agents });
  if (team.status !== 200) throw new Error(`the team was not saved: ${JSON.stringify(team.body)}`);
  const run = await ask("/run", { language: "rust", min_stars: 1, retry_count: 0 });
  if (run.status !== 200) throw new Error(`the run did not start: ${run.status}`);
  return run.body;
}

const [image, ...names] = process.argv.slice(2);
const products = names[0] === "all" ? Object.keys(CHECKS) : names;
if (!image || !products.length || products.some(product => !CHECKS[product])) {
  console.error(`usage: scripts/release-test/opt-outs.mjs <image> <${Object.keys(CHECKS).join(" | ")}> ...`);
  process.exit(2);
}

const id = `patchhive-opt-outs-${process.pid}`;
const started = [];

async function run(product, list) {
  const name = `${id}-${product}-${list}`;
  const host = `${product}-${list}.test`;
  started.push(`${name}-github`, name);
  docker("run", "--detach", "--name", `${name}-github`, "--network", id, "--network-alias", host,
    "--env", `OPT_OUT_LIST=${list}`,
    "--volume", `${resolve("scripts/release-test/fake-github.mjs")}:/fake.mjs:ro`, NODE_IMAGE, "node", "/fake.mjs");
  fakeIsUp(`${name}-github`);
  const ask = await startProduct({
    image,
    product,
    name,
    options: [
      "--network", id,
      "--env", `PATCHHIVE_TEST_GITHUB_API_URL=http://${host}`,
      "--env", `PATCHHIVE_OPT_OUT_FEED_URL=http://${host}/opt-outs`,
      "--env", "HIVE_CORE_OPT_OUT_SYNC_INTERVAL_SECONDS=30",
      "--env", "PATCHHIVE_GITHUB_TOKEN_RO=release-test",
      "--env", "REPO_REAPER_GITHUB_TOKEN_RW=release-test",
      "--env", "BOT_GITHUB_USER=bot",
      "--env", "BOT_GITHUB_EMAIL=bot@example.com",
      "--env", `OPENAI_BASE_URL=http://${host}/v1`,
      "--env", "PROVIDER_API_KEY=release-test",
    ],
  });
  const requests = pattern => docker("logs", `${name}-github`).split("\n").filter(line => pattern.test(line)).length;
  const github = {
    writes: () => requests(/^(POST|PATCH|PUT|DELETE) \/repos\//),
    aiCalls: () => requests(/^POST \/v1\//),
  };
  if (!requests(/^GET \/opt-outs/)) throw new Error("the list was never asked for");
  const wanted = list === "missing" ? "missing" : "current";
  const { checks } = (await ask("/startup/checks")).body;
  const shown = checks.find(check => check.code === "public_opt_out_list")?.status;
  if (shown !== wanted) throw new Error(`the list's state is shown as ${shown}, not ${wanted}`);
  if (!(await CHECKS[product][list](ask, github))) {
    throw new Error(`wrong result\n${docker("logs", `${name}-github`)}\n${docker("logs", name)}`);
  }
}

let failed = 0;
try {
  docker("network", "create", id);
  await Promise.all(products.flatMap(product => Object.keys(CHECKS[product]).map(async list => {
    try {
      await run(product, list);
      console.log(`opt-outs: ${product} with the list ${list} is good`);
    } catch (error) {
      failed += 1;
      console.error(`opt-outs: ${product} with the list ${list} FAILED: ${error.message}`);
    }
  })));
} finally {
  for (const name of started) docker("rm", "--force", "--volumes", name);
  docker("network", "rm", id);
}
process.exitCode = failed ? 1 : 0;
