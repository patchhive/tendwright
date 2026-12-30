#!/usr/bin/env node
// Make each product do its main job alone, inside a built image, against a fake GitHub.
//
//   scripts/release-test/main-jobs.mjs <image> <product> [<product> ...]
//   scripts/release-test/main-jobs.mjs <image> all
//   scripts/release-test/main-jobs.mjs ghcr.io/patchhive/mergekeeper:local merge-keeper
//
// The image runs unchanged. PATCHHIVE_TEST_GITHUB_API_URL points it at the fake, and
// accepts only names under .test, which do not exist on the internet.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { docker, startProduct } from "./container.mjs";

const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];
const FAKE_HOST = "github.test";
const repo = "acme/calc";
const pr = { repo, pr_number: 7 };

// `found` looks for what the fake repository contains, not only for an answer.
const JOBS = {
  "dep-triage": {
    path: "/scan/github/dependencies",
    body: { repo, include_alerts: true },
    found: result => result.items.some(item => item.package_name === "serde" && item.recommendation === "update_now"
      && item.source === "pull request + alert"),
  },
  "flake-sting": {
    path: "/scan/github/actions",
    body: { repo },
    found: result => result.signals.some(signal => signal.step_name === "cargo test" && signal.failure_count === 3),
  },
  "merge-keeper": {
    path: "/assess/github/pr",
    body: pr,
    found: result => result.readiness === "hold" && result.warnings.some(warning => warning.key === "open-review-threads")
      && !result.warnings.some(warning => ["checks-pending", "merge-state-uncertain"].includes(warning.key)),
  },
  "refactor-scout": {
    path: "/scan/local",
    body: { repo_path: "/checkouts" },
    found: result => result.opportunities.length > 0,
  },
  "release-sentry": {
    path: "/check/github/release",
    body: { repo, target_version: "1.0.0" },
    found: result => result.checks.some(check => check.key === "ci-health" && check.status === "pass")
      && result.checks.some(check => check.key === "changelog" && check.status === "pass"),
  },
  "repo-memory": {
    path: "/ingest",
    body: { repo, merged_pr_limit: 10, issue_limit: 10, since_days: 180 },
    found: result => result.entries.length > 0,
  },
  "review-bee": {
    path: "/review/github/pr",
    body: pr,
    found: result => result.checklist.some(item => item.status === "open" && item.path_hints.includes("lib/a.rs")),
  },
  "signal-hive": {
    path: "/scan",
    body: { search_query: "", topics: [], languages: ["rust"], min_stars: 1, max_repos: 3, issues_per_repo: 20, stale_days: 30 },
    found: result => result.repos.some(item => item.full_name === repo && item.stale_bug_issues === 2),
  },
  "trust-gate": {
    path: "/review/github/pr",
    body: { ...pr, publish_status: false },
    found: result => result.recommendation === "safe" && result.metrics.files_changed === 2,
  },
  "vuln-triage": {
    path: "/scan/github/findings",
    body: { repo },
    found: result => result.findings.some(finding => finding.package_name === "serde" && finding.recommendation === "fix_now")
      && result.findings.some(finding => finding.source === "code_scanning"),
  },
};

const [image, ...names] = process.argv.slice(2);
const products = names[0] === "all" ? Object.keys(JOBS) : names;
if (!image || !products.length) {
  console.error("usage: scripts/release-test/main-jobs.mjs <image> <product> [<product> ...]");
  process.exit(2);
}
const unknown = products.filter(product => !JOBS[product]);
if (unknown.length) throw new Error(`No main job is defined for ${unknown.join(", ")}`);

const id = `patchhive-jobs-${process.pid}`;
const started = [];

async function run(product) {
  const name = `${id}-${product}`;
  const { path, body, found } = JOBS[product];
  started.push(name);
  const ask = await startProduct({
    image,
    product,
    name,
    options: [
      "--network", id,
      "--env", `PATCHHIVE_TEST_GITHUB_API_URL=http://${FAKE_HOST}`,
      "--env", `PATCHHIVE_OPT_OUT_FEED_URL=http://${FAKE_HOST}/opt-outs`,
      "--env", "PATCHHIVE_GITHUB_TOKEN_RO=release-test",
      "--volume", `${resolve("crates")}:/checkouts:ro`,
    ],
  });
  const answer = await ask(path, body);
  if (answer.status !== 200 || !found(answer.body)) {
    throw new Error(`wrong answer: ${answer.status} ${JSON.stringify(answer.body).slice(0, 2500)}`);
  }
  if (!(await ask("/runs")).body.runs?.length) throw new Error("the result was not saved");
}

let failed = 0;
try {
  docker("network", "create", id);
  started.push(`${id}-github`);
  docker("run", "--detach", "--name", `${id}-github`, "--network", id, "--network-alias", FAKE_HOST,
    "--volume", `${resolve("scripts/release-test/fake-github.mjs")}:/fake.mjs:ro`, NODE_IMAGE, "node", "/fake.mjs");
  await Promise.all(products.map(async product => {
    try {
      await run(product);
      console.log(`main job: ${product} is good`);
    } catch (error) {
      failed += 1;
      console.error(`main job: ${product} FAILED: ${error.message}`);
    }
  }));
  if (failed) console.error(docker("logs", `${id}-github`));
} finally {
  for (const name of started) docker("rm", "--force", "--volumes", name);
  docker("network", "rm", id);
}
process.exitCode = failed ? 1 : 0;
