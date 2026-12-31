// What each product is for, as one request that a fake or real GitHub can answer.
import { resolve } from "node:path";
import { docker, fakeIsUp } from "./container.mjs";
import { NODE_IMAGE, TEAM } from "./forge.mjs";

const FAKE_HOST = "github.test";
const repo = "acme/calc";
const pr = { repo, pr_number: 7 };

// `found` looks for what the fake repository contains, not only for an answer.
export const JOBS = {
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
  // It opens a pull request in reaper-alone.mjs. This job only looks for work and scores it.
  "repo-reaper": {
    prepare: { path: "/agents", body: { agents: TEAM } },
    path: "/dry-run",
    body: { language: "rust", min_stars: 1, max_repos: 1 },
    found: stream => /Found 2 scored issues; 2 meet/.test(stream),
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

/** Starts the fake GitHub on a new network named `id`. */
export function startFakeGithub(id) {
  docker("network", "create", id);
  docker("run", "--detach", "--name", `${id}-github`, "--network", id, "--network-alias", FAKE_HOST,
    "--volume", `${resolve("scripts/release-test/fake-github.mjs")}:/fake.mjs:ro`, NODE_IMAGE, "node", "/fake.mjs");
  fakeIsUp(`${id}-github`);
}

/** Points a container at that fake, and gives RefactorScout something to scan. */
export const fakeGithubOptions = id => [
  "--network", id,
  "--env", `PATCHHIVE_TEST_GITHUB_API_URL=http://${FAKE_HOST}`,
  "--env", `PATCHHIVE_OPT_OUT_FEED_URL=http://${FAKE_HOST}/opt-outs`,
  "--env", "PATCHHIVE_GITHUB_TOKEN_RO=release-test",
  "--env", "REPO_REAPER_GITHUB_TOKEN_RW=release-test",
  "--env", `OPENAI_BASE_URL=http://${FAKE_HOST}/v1`,
  "--env", "PROVIDER_API_KEY=release-test",
  "--volume", `${resolve("crates")}:/checkouts:ro`,
];
