#!/usr/bin/env node
// Make each product do its main job alone, inside a built image, against a fake GitHub.
//
//   scripts/release-test/main-jobs.mjs <image> <product> [<product> ...]
//   scripts/release-test/main-jobs.mjs ghcr.io/patchhive/mergekeeper:local merge-keeper
//
// The image's own program runs with one change: a copy of it has the GitHub address
// swapped for one of the same length. A setting for that would let a mistake send a real
// token to another server, so there is none.
import { execFile, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { promisify } from "node:util";

const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];
const REAL = "https://api.github.com";
const FAKE = "http://api.github.test";
const KEY = "release-test-key";
const KEY_HASH = { "signal-hive": "SIGNAL_API_KEY_HASH", "trust-gate": "TRUST_API_KEY_HASH" };
const repo = "acme/calc";
const pr = { repo, pr_number: 7 };

// `found` looks for what the fake repository contains, not only for an answer.
const JOBS = {
  "dep-triage": {
    path: "/scan/github/dependencies",
    body: { repo, include_alerts: true },
    found: result => result.items.some(item => item.package_name === "serde" && item.recommendation === "update_now"),
  },
  "flake-sting": {
    path: "/scan/github/actions",
    body: { repo },
    found: result => result.signals.some(signal => signal.step_name === "cargo test" && signal.failure_count === 3),
  },
  "merge-keeper": {
    path: "/assess/github/pr",
    body: pr,
    found: result => result.readiness === "hold" && result.warnings.some(warning => warning.key === "open-review-threads"),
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

const [image, ...products] = process.argv.slice(2);
if (!image || !products.length) {
  console.error("usage: scripts/release-test/main-jobs.mjs <image> <product> [<product> ...]");
  process.exit(2);
}
const unknown = products.filter(product => !JOBS[product]);
if (unknown.length) throw new Error(`No main job is defined for ${unknown.join(", ")}`);

const id = `patchhive-jobs-${process.pid}`;
const work = mkdtempSync(join(tmpdir(), "main-jobs-"));
const program = join(work, "patchhive-backend");
const docker = (...args) => execFileSync("docker", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] }).trim();
const dockerAsync = async (...args) => (await promisify(execFile)("docker", args)).stdout.trim();
const started = [];

function redirectedProgram() {
  const box = docker("create", image);
  docker("cp", "--quiet", `${box}:/usr/local/bin/patchhive-backend`, program);
  docker("rm", box);
  const bytes = readFileSync(program);
  let count = 0;
  for (let at = bytes.indexOf(REAL); at >= 0; at = bytes.indexOf(REAL, at)) {
    bytes.write(FAKE, at);
    count += 1;
  }
  if (!count) throw new Error("The GitHub address was not found in the program");
  writeFileSync(program, bytes);
  chmodSync(program, 0o755);
}

async function request(url, options) {
  const response = await fetch(url, { ...options, signal: AbortSignal.timeout(60_000) });
  const text = await response.text();
  if (!response.ok) throw new Error(`${url} answered ${response.status}: ${text.slice(0, 400)}`);
  return JSON.parse(text);
}

async function run(product) {
  const name = `${id}-${product}`;
  const prefix = product.replaceAll("-", "_").toUpperCase();
  const { path, body, found } = JOBS[product];
  started.push(name);
  await dockerAsync("run", "--detach", "--name", name, "--network", id, "--publish", "127.0.0.1::8100",
    "--cap-drop", "ALL", "--read-only", "--tmpfs", "/tmp", "--security-opt", "no-new-privileges",
    "--volume", `${program}:/usr/local/bin/patchhive-backend:ro`,
    "--volume", `${resolve("crates")}:/checkouts:ro`,
    "--env", `PATCHHIVE_PRODUCTS=${product}`,
    "--env", `${KEY_HASH[product] ?? `${prefix}_API_KEY_HASH`}=${createHash("sha256").update(KEY).digest("hex")}`,
    "--env", "PATCHHIVE_GITHUB_TOKEN_RO=release-test",
    image);
  const base = `http://${await dockerAsync("port", name, "8100/tcp")}/api/products/${product}`;
  for (let tries = 0; ; tries += 1) {
    if ((await fetch(`${base}/health`).catch(() => null))?.ok) break;
    if (tries === 60) throw new Error("never became healthy");
    await new Promise(done => setTimeout(done, 500));
  }
  const headers = { "content-type": "application/json", "x-api-key": KEY };
  const result = await request(base + path, { method: "POST", headers, body: JSON.stringify(body) });
  if (!found(result)) throw new Error(`wrong answer: ${JSON.stringify(result).slice(0, 2500)}`);
  const { runs } = await request(`${base}/runs`, { headers });
  if (!runs?.length) throw new Error("the result was not saved");
}

let failed = 0;
try {
  redirectedProgram();
  docker("network", "create", id);
  started.push(`${id}-github`);
  docker("run", "--detach", "--name", `${id}-github`, "--network", id, "--network-alias", new URL(FAKE).hostname,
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
  rmSync(work, { recursive: true, force: true });
}
process.exitCode = failed ? 1 : 0;
