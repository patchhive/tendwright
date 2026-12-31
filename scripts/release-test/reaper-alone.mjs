#!/usr/bin/env node
// Have RepoReaper, alone in its built image, open a reviewed draft pull request on a fake
// GitHub with real git repositories. Git goes over the network with a password.
//
//   scripts/release-test/reaper-alone.mjs <image>
//
// It must also spend nothing on AI when it could not publish the patch.
import { docker, startProduct } from "./container.mjs";
import { startForge, TEAM } from "./forge.mjs";
import { check } from "./suite.mjs";

const [image] = process.argv.slice(2);
if (!image) {
  console.error("usage: scripts/release-test/reaper-alone.mjs <image>");
  process.exit(2);
}

const id = `patchhive-reaper-${process.pid}`;
const started = [];
const issue = { number: 1, title: "Wrong second line", age: 40 };
const RUN = { language: "rust", min_stars: 1, max_repos: 5, max_issues: 1, retry_count: 0 };
let forge;

/** RepoReaper with a team. `env` can take away what it needs. */
async function reaper(name, env = {}) {
  started.push(`${id}-${name}`);
  const ask = await startProduct({ image, product: "repo-reaper", name: `${id}-${name}`, options: ["--network", id,
    ...Object.entries({ ...forge.env, ...env }).flatMap(([key, value]) => ["--env", `${key}=${value}`])] });
  const team = await ask("/agents", { agents: TEAM });
  check(team.status === 200, "save the AI team", team);
  return ask;
}
/** What the run said, without the data of each event. */
const said = ({ body }) => [...body.matchAll(/"msg":("(?:[^"\\]|\\.)*")/g)].map(match => JSON.parse(match[1]));
const spent = ({ requests }) => requests.filter(line => line.startsWith("POST /v1/")).length;
const writes = ({ requests }) => requests.filter(line => /^(POST|PATCH|PUT|DELETE) \/repos\//.test(line)).length;

/** A run that must be refused before it costs anything. */
async function refuses(ask, why, reason) {
  const before = await forge.github();
  const run = await ask("/run", RUN);
  const after = await forge.github();
  check(spent(after) === spent(before) && writes(after) === writes(before), `${why}: nothing spent or written`, after.requests);
  check(reason.test(run.body), `${why}: says so`, run);
  console.log(`RepoReaper alone: ${why} costs nothing`);
}

try {
  forge = await startForge({ image, id, http: true, repos: { "acme/calc": [issue, { ...issue, number: 2 }] } });
  await refuses(await reaper("no-gate", { PATCHHIVE_TRUST_GATE_URL: `http://gone.${id}.test` }), "an unreachable TrustGate", /TrustGate/);
  await refuses(await reaper("no-email", { BOT_GITHUB_EMAIL: "" }), "a missing commit address", /BOT_GITHUB_EMAIL/);

  const ask = await reaper("ready", { REAPER_MAX_OPEN_PRS_PER_OWNER: "1" });
  const run = await ask("/run", RUN);
  const { pulls, requests, missing } = await forge.github();
  check(pulls.length === 1 && pulls[0].draft && pulls[0].repo === "acme/calc", "one draft pull request", { pulls, said: said(run) });
  check(requests.some(line => line === "git POST /git/bot/calc.git/git-receive-pack"), "a push over the network", requests);
  check(!missing.length, "the fake GitHub has an answer for everything", missing);
  const pushed = forge.git(`git -C /forge/bot/calc.git show "$BRANCH:calc.txt"`, { BRANCH: pulls[0].head.ref });
  check(pushed === "one\nTWO\nthree", "the pushed patch", pushed);

  const { runs } = (await ask("/runs")).body;
  const { events } = (await ask(`/runs/${runs[0].id}`)).body;
  const verdict = events.find(event => event.source === "trust_gate.safe");
  const saved = await ask(`/release-reviews/${verdict?.artifact.metadata.review_id}`);
  check(saved.status === 200 && saved.body.recommendation === "safe", "the saved review", saved);
  console.log("RepoReaper alone: a reviewed draft pull request is good");

  await refuses(ask, "a full pull request limit", /the limit is 1/);
} catch (error) {
  console.error(`RepoReaper alone: FAILED: ${error.message}`);
  process.exitCode = 1;
} finally {
  if (started.length) docker("rm", "--force", "--volumes", ...started);
  forge?.stop();
}
