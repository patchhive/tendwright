#!/usr/bin/env node
// Have each read-only product do its main job once against the real GitHub, and compare
// its answer with what GitHub's own API says.
//
//   GITHUB_TOKEN=... scripts/release-test/real-github.mjs <image>
//
// It reads this public repository and writes nothing. The token needs only read access:
// contents, pull requests, issues, actions, checks, statuses, code scanning and Dependabot alerts.
import { docker, startProduct } from "./container.mjs";

const repo = "patchhive/tendwright";
// Merged, so its facts no longer change.
const pr = { repo, pr_number: 183 };

const token = process.env.GITHUB_TOKEN;
const [image] = process.argv.slice(2);
if (!image || !token) {
  console.error("usage: GITHUB_TOKEN=... scripts/release-test/real-github.mjs <image>");
  process.exit(2);
}

async function github(path) {
  const response = await fetch(`https://api.github.com/repos/${repo}${path}`, {
    headers: { authorization: `Bearer ${token}`, accept: "application/vnd.github+json" },
  });
  if (!response.ok) throw new Error(`GitHub answered ${response.status} for ${path}`);
  return response.json();
}

const JOBS = {
  "dep-triage": {
    path: "/scan/github/dependencies",
    body: { repo, include_alerts: true },
    good: async result => result.metrics.scanned_pull_requests > 0
      && result.metrics.open_alerts >= (await github("/dependabot/alerts?state=open&per_page=100")).length,
  },
  "flake-sting": {
    path: "/scan/github/actions",
    body: { repo },
    good: async result => result.metrics.completed_runs > 0,
  },
  "merge-keeper": {
    path: "/assess/github/pr",
    body: pr,
    good: async (result, facts) => result.pr_title === facts.title && result.metrics.changed_files === facts.changed_files,
  },
  "refactor-scout": {
    path: "/scan/local",
    body: { repo_path: repo },
    good: async result => result.metrics.files_scanned > 100 && result.opportunities.length > 0,
  },
  "release-sentry": {
    path: "/check/github/release",
    body: { repo, target_version: "0.1.0" },
    good: async result => result.metrics.workflow_runs > 0,
  },
  "repo-memory": {
    path: "/ingest",
    body: { repo, merged_pr_limit: 10, issue_limit: 10, since_days: 365 },
    good: async result => result.repo === repo && JSON.stringify(result.summary).match(/:[1-9]/),
  },
  "review-bee": {
    path: "/review/github/pr",
    body: pr,
    good: async (result, facts) => result.pr_title === facts.title,
  },
  "signal-hive": {
    path: "/scan",
    body: { search_query: `repo:${repo}`, topics: [], languages: [], min_stars: 0, max_repos: 1, issues_per_repo: 20, stale_days: 30 },
    good: async result => result.repos.some(item => item.full_name === repo),
  },
  "trust-gate": {
    path: "/review/github/pr",
    body: { ...pr, publish_status: false },
    good: async (result, facts) => result.metrics.files_changed === facts.changed_files,
  },
  "vuln-triage": {
    path: "/scan/github/findings",
    body: { repo },
    good: async result => result.metrics.dependency_alerts >= (await github("/dependabot/alerts?state=open&per_page=100")).length,
  },
};

/** The names and types in a value, without the values. */
function shape(value) {
  if (Array.isArray(value)) return [...new Set(value.map(item => JSON.stringify(shape(item))))].map(item => JSON.parse(item));
  if (value === null || typeof value !== "object") return value === null ? "null" : typeof value;
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, shape(item)]));
}

/** What went wrong. The log is public, so this must not repeat an alert that GitHub shows only to maintainers. */
function explain({ status, body }) {
  const warnings = (body.warnings ?? []).map(warning => (warning.key ?? `${warning}`).replace(/ ?Response preview:.*/s, "").slice(0, 300));
  return JSON.stringify({ status, error: `${body.error ?? ""}`.replace(/ ?Response preview:.*/s, "").slice(0, 300), metrics: body.metrics, warnings });
}

const holds = docker("inspect", "--format", "{{range .Config.Env}}{{println .}}{{end}}", image).match(/^PATCHHIVE_PRODUCTS=(.+)$/m)[1];
if (holds === "repo-reaper") {
  console.log("real GitHub: RepoReaper writes and needs an AI, so it is tested only against the fake one");
  process.exit();
}
const facts = await github(`/pulls/${pr.pr_number}`);
let failed = 0;
// One at a time, to be gentle with the shared request limit.
for (const product of holds === "all" ? Object.keys(JOBS) : [holds]) {
  const name = `patchhive-real-${process.pid}-${product}`;
  try {
    const { path, body, good } = JOBS[product];
    // Docker takes the value from this process, so the token is never on a command line.
    process.env.PATCHHIVE_GITHUB_TOKEN_RO = token;
    const ask = await startProduct({ image, product, name, options: ["--env", "PATCHHIVE_GITHUB_TOKEN_RO"] });
    const answer = await ask(path, body);
    if (answer.status !== 200 || !(await good(answer.body, facts))) {
      throw new Error(`wrong answer: ${explain(answer)}`);
    }
    console.log(`real GitHub: ${product} is good${answer.body.warnings?.length ? `: ${explain(answer)}` : ""}`);
  } catch (error) {
    failed += 1;
    console.error(`real GitHub: ${product} FAILED: ${error.message}`);
  } finally {
    docker("rm", "--force", "--volumes", name);
  }
}
if (failed) {
  const alerts = await github("/dependabot/alerts?state=open&per_page=100");
  console.error(`real GitHub: the shape of its Dependabot alerts is ${JSON.stringify(shape(alerts))}`);
}
process.exitCode = failed ? 1 : 0;
