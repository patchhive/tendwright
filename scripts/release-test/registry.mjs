#!/usr/bin/env node
// Check the registry as it will be hosted: its image behind Caddy, from compose.yml, with a
// stand-in for GitHub's sign-in.
//
//   scripts/release-test/registry.mjs [--keep]
//
// Build patchhive-registry:local first. With --keep it stays up, for a look in a browser.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { createServer } from "node:net";
import { resolve } from "node:path";

const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];
const project = `registry-test-${process.pid}`;
const github = `${project}-github`;
const freePort = () => new Promise(done => {
  const server = createServer().listen(0, "127.0.0.1", () => {
    const { port } = server.address();
    server.close(() => done(port));
  });
});
const [http, https, githubPort] = [await freePort(), await freePort(), await freePort()];
const site = `http://localhost:${http}`;
const list = `http://127.0.0.1:${http}`;
const secret = "test-client-secret";

const env = {
  ...process.env, REGISTRY_SITE: site, REGISTRY_LIST: list, REGISTRY_HTTP_PORT: http, REGISTRY_HTTPS_PORT: https,
  REGISTRY_GITHUB_CLIENT_ID: "test-client", REGISTRY_GITHUB_CLIENT_SECRET: secret,
};
// Caddy listens on port 80 inside, whatever port this machine offers.
const forTheTest = JSON.stringify({
  services: {
    registry: { environment: { PATCHHIVE_TEST_GITHUB_API_URL: "http://github.test" } },
    caddy: { environment: { REGISTRY_SITE: "http://localhost", REGISTRY_LIST: "http://127.0.0.1" } },
  },
});
const run = (command, args, input) =>
  execFileSync(command, args, { encoding: "utf8", env, input, stdio: ["pipe", "pipe", "pipe"] }).trim();
const docker = (...args) => run("docker", args);
const compose = (...args) => run("docker", ["compose", "--project-name", project,
  "--file", "services/patchhive-registry/compose.yml", "--file", "-", ...args], forTheTest);

const get = (address, options) => fetch(address, { redirect: "manual", ...options });
/** Compose waits for the registry. Caddy can need a moment more. */
async function up() {
  compose("up", "--detach", "--wait", "--no-build");
  for (let left = 40; !(await get(`${list}/health`).catch(() => null))?.ok; left -= 1) {
    assert.ok(left, "nothing answers behind Caddy");
    await new Promise(done => setTimeout(done, 250));
  }
}
const listed = async () => {
  const answer = await get(`${list}/v1/public/repository-opt-outs`);
  assert.equal(answer.status, 200);
  assert.match(answer.headers.get("cache-control"), /max-age=60/);
  return Object.fromEntries((await answer.json()).entries.map(entry => [entry.repository, entry.state]));
};
const send = (fields, headers = { origin: site }) =>
  get(`${site}/opt-out/start`, { method: "POST", headers, body: new URLSearchParams(fields) });

/** Signs in as `person`, who is an administrator of the repositories the stand-in names. */
async function signIn(person, repository, action, change = {}) {
  const begun = await send({ repository, action });
  assert.equal(begun.status, 303);
  const ask = new URL(begun.headers.get("location"));
  assert.equal(ask.origin + ask.pathname, "http://github.test/login/oauth/authorize");
  assert.equal(ask.searchParams.get("scope"), null, "the sign-in asks for access");
  assert.equal(ask.searchParams.get("redirect_uri"), `${site}/opt-out/callback`);
  const answer = new URLSearchParams({ code: person, state: ask.searchParams.get("state"), ...change });
  const cookie = begun.headers.get("set-cookie").split(";")[0];
  const ended = await get(`${site}/opt-out/callback?${answer}`, { headers: { cookie } });
  assert.match(ended.headers.get("set-cookie"), /Max-Age=0/);
  return { status: ended.status, text: await ended.text() };
}

async function check() {
  compose("create", "--no-build");
  docker("run", "--detach", "--name", github, "--network", `${project}_default`, "--network-alias", "github.test",
    "--publish", `127.0.0.1:${githubPort}:80`, "--env", `SECRET=${secret}`,
    "--volume", `${resolve("scripts/release-test/fake-sign-in.mjs")}:/fake.mjs:ro`, NODE_IMAGE, "node", "/fake.mjs");
  for (let left = 60; !(await get(`http://127.0.0.1:${githubPort}/`).catch(() => null)); left -= 1) {
    assert.ok(left, "the stand-in for GitHub did not start");
    await new Promise(done => setTimeout(done, 250));
  }

  await up();
  assert.equal((await get(`${list}/health`)).status, 200);
  assert.deepEqual(await listed(), {});
  const elsewhere = await get(`${list}/opt-out`);
  assert.equal(elsewhere.status, 302, "the list's address shows a page");
  assert.equal(new URL(elsewhere.headers.get("location")).hostname, "localhost");
  const install = { method: "POST", headers: { "content-type": "application/json" }, body: '{"install_mode":"public-demo"}' };
  assert.equal((await get(`${site}/v1/installs/register`, install)).status, 403);

  const page = await get(`${site}/opt-out`);
  assert.equal(page.status, 200);
  assert.match(page.headers.get("content-security-policy"), /default-src 'none'.*frame-ancestors 'none'/);
  assert.match(await page.text(), /Opt out with GitHub/);
  const wish = { repository: "acme/calc", action: "opt-out" };
  assert.equal((await send(wish, {})).status, 403);
  assert.equal((await send(wish, { origin: "https://evil.example" })).status, 403);
  assert.equal((await send({ ...wish, repository: "acme" })).status, 400);

  assert.equal((await signIn("owner", "acme/calc", "opt-out", { state: "guessed" })).status, 400);
  assert.equal((await signIn("nobody", "acme/calc", "opt-out")).status, 502);
  const { status, text } = await signIn("stranger", "acme/calc", "opt-out");
  assert.equal(status, 403);
  assert.match(text, /Only a repository owner or administrator/);
  assert.equal((await signIn("owner", "acme/secret", "opt-out")).status, 400);
  assert.deepEqual(await listed(), {}, "a refused sign-in changed the list");

  assert.equal((await signIn("owner", "https://github.com/Acme/Calc", "opt-out")).status, 200);
  assert.equal((await signIn("owner", "acme/tools", "opt-out")).status, 200);
  assert.equal((await signIn("owner", "acme/tools", "withdraw")).status, 200);
  let both = { "acme/calc": "active", "acme/tools": "revoked" };
  assert.deepEqual(await listed(), both);
  const { given, returned } = await (await get(`http://127.0.0.1:${githubPort}/tokens`)).json();
  assert.equal(given.length, 5);
  assert.deepEqual(returned, given, "a used sign-in was not given back");

  // The account's pull requests, read at the start.
  const numbers = async () => (await get(`${list}/v1/public/contributions`)).json();
  for (let left = 40; !(await numbers()).checked_at; left -= 1) {
    assert.ok(left, "the pull requests were never read completely");
    await new Promise(done => setTimeout(done, 250));
  }
  // The merged one is looked at right after that.
  for (let left = 40; !(await numbers()).pull_requests.at(-1).later; left -= 1) {
    assert.ok(left, "nobody looked whether the merged fix is still there");
    await new Promise(done => setTimeout(done, 250));
  }
  const { others: { later, ...others }, own, pull_requests: pulls } = await numbers();
  assert.deepEqual(pulls.at(-1).later, {
    checks: { 30: "still_there", 60: "changed", 90: "changed" },
    change: { url: "https://github.com/VIAME/VIAME/commit/replaced", at: "2026-09-01T04:54:48Z", days_after_merge: 54, reverts: false },
  });
  const none = { still_there: 0, changed: 0, reverted: 0, cannot_tell: 0, waiting: 0 };
  assert.deepEqual(later, [{ ...none, days: 30, still_there: 1 }, { ...none, days: 60, changed: 1 }, { ...none, days: 90, changed: 1 }]);
  assert.deepEqual(others, { opened: 3, open: 0, merged: 1, closed_without_merge: 2, repositories_helped: 1, merged_percent: null });
  assert.deepEqual([own.opened, own.open, own.merged], [2, 2, 0]);
  assert.deepEqual(pulls.map(pull => pull.number), [21, 5, 266, 265, 264], "someone else's work or a private repository counts");
  const read = async path => {
    const answer = await get(site + path);
    assert.equal(answer.status, 200, path);
    return answer.text();
  };
  const front = await read("/");
  assert.match(front, /RepoReaper's first merged fix/);
  const cells = [...front.matchAll(/class="hex (\w+)"/g)].map(match => match[1]).sort().join(" ");
  assert.equal(cells, "bee closed closed draft draft empty empty empty empty empty empty merged");
  for (const [file] of front.matchAll(/(?<=(?:src|href)=")\/[\w.-]+\.\w+(?=")/g)) await read(file);
  assert.match(await read("/milestones"), /changed the line again/);
  assert.match(await read("/statistics"), /once 20 pull requests[^]*After 30 days<\/th><td>1<\/td><td>0<\/td>/);
  assert.match(await read("/activity"), /merged 8 July 2026, changed again 1 September 2026/);
  assert.match(await read("/activity"), /an &lt;empty&gt; list/);

  const choice = new URLSearchParams({ to: "light", back: "/statistics" });
  const chosen = await get(`${site}/theme`, { method: "POST", body: choice });
  assert.equal(chosen.headers.get("location"), "/statistics");
  const theme = async headers => (await get(`${site}/theme.css`, { headers })).text();
  assert.match(await theme({ cookie: chosen.headers.get("set-cookie").split(";")[0] }), /color-scheme: light/);
  assert.equal(await theme({}), "", "dark is not what a new visitor sees");
  choice.set("back", "https://evil.example");
  assert.equal((await get(`${site}/theme`, { method: "POST", body: choice })).headers.get("location"), "/");

  assert.equal((await signIn("owner", "VIAME/VIAME", "opt-out")).status, 200);
  assert.doesNotMatch(await read("/activity") + await read("/") + await read("/milestones"), /VIAME/, "an owner who opted out is named");
  assert.equal((await numbers()).others.merged, 1);
  assert.equal((await signIn("owner", "VIAME/VIAME", "withdraw")).status, 200);
  both = { ...both, "viame/viame": "revoked" };

  // Today's copy was made at the first start, with nothing in it. Without it, a restart makes one.
  const inData = script => docker("run", "--rm", "--user", "10001", "--volume", `${project}_data:/data`,
    "--entrypoint", "sh", NODE_IMAGE, "-c", script);
  const lastNumbers = await numbers();
  assert.match(inData("ls /data/backups"), /^registry-\d{4}-\d\d-\d\d\.db$/);
  inData("rm /data/backups/*.db");
  const before = Date.now();
  compose("stop", "registry");
  assert.ok(Date.now() - before < 8000, "stopping took too long");
  const id = compose("ps", "--all", "--quiet", "registry");
  assert.equal(docker("inspect", "--format", "{{.State.ExitCode}}", id), "0");
  // GitHub is down at this start. What was read before stays, with its time.
  await get(`http://127.0.0.1:${githubPort}/set`, { method: "POST", body: '{"up":false}' });
  const { checked_at: earlier } = lastNumbers;
  await up();
  assert.deepEqual(await listed(), both, "a restart lost the list");
  assert.equal((await numbers()).checked_at, earlier);
  assert.equal((await numbers()).others.opened, 3);

  assert.equal((await signIn("owner", "acme/calc", "withdraw")).status, 200);
  assert.equal((await listed())["acme/calc"], "revoked");
  compose("stop", "registry");
  assert.match(compose("run", "--rm", "--no-deps", "registry", "restore"), /^Restored /);
  await up();
  assert.deepEqual(await listed(), both, "the copy did not bring the list back");

  // One that is gone from GitHub goes from here too.
  await get(`http://127.0.0.1:${githubPort}/set`, { method: "POST", body: '{"up":true,"remove":265}' });
  compose("restart", "registry");
  await up();
  for (let left = 40; (await numbers()).others.opened !== 2; left -= 1) {
    assert.ok(left, "a deleted pull request still counts");
    await new Promise(done => setTimeout(done, 250));
  }

  const words = `${secret}|token-of-`;
  assert.equal(inData(`grep -rlE '${words}' /data || true`), "", "a secret was stored");
  assert.doesNotMatch(compose("logs"), new RegExp(words), "a secret was logged");
}

const keep = process.argv.includes("--keep");
try {
  await check();
  console.log("The registry passed.");
  if (keep) console.log(`It is still up at ${site}. Remove it with: docker rm -f ${github}; docker compose -p ${project} down -v`);
} catch (error) {
  console.error(error.stderr || error);
  try { console.error(compose("logs", "--tail", "40")); } catch { /* it never started */ }
  process.exitCode = 1;
} finally {
  if (!keep || process.exitCode) {
    try { docker("rm", "--force", github); } catch { /* it never started */ }
    compose("down", "--volumes", "--timeout", "1");
  }
}
