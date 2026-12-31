#!/usr/bin/env node
// Check that RepoReaper, in a built image, works from current code and not from an old fork.
//
//   scripts/release-test/forks.mjs <image>
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { docker, fakeIsUp, startProduct } from "./container.mjs";

const [image] = process.argv.slice(2);
if (!image) {
  console.error("usage: scripts/release-test/forks.mjs <image>");
  process.exit(2);
}
const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];

// What the AI must get to see for each state of the fork. "no code" is the scoring request.
const CASES = {
  old: { sees: "only-in-current", what: "an old fork is brought up to date first" },
  changed: { sees: "no code", what: "a fork with commits of its own stops the attempt" },
  refused: { sees: "no code", what: "a fork that cannot be updated stops the attempt" },
};

const forks = mkdtempSync(join(tmpdir(), "forks-"));
for (const state of ["old", "current"]) {
  const folder = join(forks, `${state}-code`);
  const git = (...args) => execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.com", ...args], { cwd: folder });
  mkdirSync(folder);
  git("init", "--quiet", "--initial-branch=main");
  writeFileSync(join(folder, `only-in-${state}.rs`), "fn parse() {}\n");
  git("add", "--all");
  git("commit", "--quiet", "--message", state);
}
for (const fork of Object.keys(CASES)) {
  mkdirSync(join(forks, fork));
  symlinkSync("/forks/old-code", join(forks, fork, "calc"));
}
// Git refuses a repository that belongs to another user, as these folders do in the container.
writeFileSync(join(forks, "gitconfig"), "[safe]\n\tdirectory = *\n");
execFileSync("chmod", ["-R", "a+rX", forks]);

const id = `patchhive-forks-${process.pid}`;
const started = [];

async function check(fork) {
  const name = `${id}-${fork}`;
  const host = `${fork}.test`;
  started.push(`${name}-github`, name);
  docker("run", "--detach", "--name", `${name}-github`, "--network", id, "--network-alias", host, "--env", `FORK=${fork}`,
    "--volume", `${forks}:/forks`,
    "--volume", `${resolve("scripts/release-test/fake-github.mjs")}:/fake.mjs:ro`, NODE_IMAGE, "node", "/fake.mjs");
  fakeIsUp(`${name}-github`);
  const ask = await startProduct({
    image,
    name,
    product: "repo-reaper",
    options: [
      "--network", id,
      "--volume", `${forks}:/forks:ro`,
      "--volume", `${join(forks, "gitconfig")}:/etc/gitconfig:ro`,
      "--env", `PATCHHIVE_TEST_GITHUB_API_URL=http://${host}`,
      "--env", `PATCHHIVE_OPT_OUT_FEED_URL=http://${host}/opt-outs`,
      "--env", "REPO_REAPER_GITHUB_TOKEN_RW=release-test",
      "--env", "BOT_GITHUB_USER=bot",
      "--env", "BOT_GITHUB_EMAIL=bot@example.com",
      "--env", `OPENAI_BASE_URL=http://${host}/v1`,
      "--env", "PROVIDER_API_KEY=release-test",
    ],
  });
  const agents = ["scout", "judge", "reaper", "smith", "gatekeeper"].map(role => (
    { id: role, name: role, role, provider: "openai", model: "test" }));
  await ask("/agents", { agents });
  const run = await ask("/run", { language: "rust", min_stars: 1, max_issues: 1, retry_count: 0 });
  const requests = docker("logs", `${name}-github`);
  const seen = [...new Set(requests.match(/(?<=^AI saw ).+$/gm))];
  if (!requests.includes("/merge-upstream") || seen.at(-1) !== CASES[fork].sees || seen.includes("only-in-old")) {
    throw new Error(`the AI saw ${seen.join(", ")}\n${requests}\n${run.body}`);
  }
}

let failed = 0;
try {
  docker("network", "create", id);
  await Promise.all(Object.entries(CASES).map(async ([fork, { what }]) => {
    try {
      await check(fork);
      console.log(`forks: ${what} is good`);
    } catch (error) {
      failed += 1;
      console.error(`forks: ${what} FAILED: ${error.message}`);
    }
  }));
} finally {
  for (const name of started) docker("rm", "--force", "--volumes", name);
  docker("network", "rm", id);
  rmSync(forks, { recursive: true });
}
process.exitCode = failed ? 1 : 0;
