// A GitHub stand-in that accepts writes, and an AI that always proposes the same small fix.
// loop-world.mjs runs it in a container and reads what happened from /_test.
//
// Repositories are real bare git repositories on a volume that the suite also mounts:
//   /forge/<owner>/<name>.git  the project itself
//   /forge/bot/<name>.git      PatchHive's fork of it, where branches are pushed
// A fork reads its project's objects, as on GitHub, so updating it only moves a branch.
import { spawn } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";

const BOT = "bot";
const world = {
  repos: {}, // "acme/calc": [{ number, title, age }]
  best: null, // the issue number the AI scores highest
  fix: "TWO", // what the AI replaces the file's second line with. null: a patch for another file
  // "lose": create the pull request, then fail the reply. "hang": create it and never reply.
  // "fail" and "drop": the same without creating it.
  onPull: "answer",
  // No patch until the test sets this to false. A fixed delay can run out first: while one
  // scenario starts or stops its containers, all the others stand still.
  aiWaits: false,
  aiFails: false,
  closed: [], // the numbers of issues that someone has closed
  http: false, // the host name under which git works over the network
  ...JSON.parse(process.env.WORLD ?? "{}"),
};
const pulls = [];
const comments = [];
const requests = [];
const missing = [];

const daysAgo = days => new Date(Date.now() - days * 86_400_000).toISOString().replace(/\.\d+Z$/, "Z");
const user = login => ({ login, id: 1, type: "User", html_url: `https://github.com/${login}` });
const found = items => ({ total_count: items.length, incomplete_results: false, items });
const repository = full => ({
  id: Object.keys(world.repos).indexOf(full) + 1, full_name: full, name: full.split("/")[1], owner: user(full.split("/")[0]),
  html_url: `https://github.com/${full}`, clone_url: world.http ? `http://${world.http}/git/${full}.git` : `file:///forge/${full}.git`, description: "", language: "Rust",
  stargazers_count: 500, forks_count: 1, open_issues_count: world.repos[full]?.length ?? 0, default_branch: "main",
  private: false, archived: false, fork: full.startsWith(`${BOT}/`), topics: [], license: null, has_issues: true,
  pushed_at: daysAgo(1), updated_at: daysAgo(1), created_at: daysAgo(900),
});
const issue = (full, { number, title, age }) => ({
  id: repository(full).id * 1000 + number, number, title, body: "calc.txt has the wrong second line", state: "open",
  html_url: `https://github.com/${full}/issues/${number}`, user: user("reporter"), labels: [{ id: 1, name: "bug", color: "f" }],
  comments: 0, created_at: daysAgo(age + 1), updated_at: daysAgo(age), closed_at: null, assignees: [], author_association: "NONE",
});

/** The branches git really has, loose or packed. */
function branches(full) {
  const refs = `/forge/${full}.git/refs/heads`;
  const loose = existsSync(refs) ? readdirSync(refs, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile()).map(entry => `${entry.parentPath}/${entry.name}`.slice(refs.length + 1)) : [];
  const packed = `/forge/${full}.git/packed-refs`;
  const names = existsSync(packed) ? [...readFileSync(packed, "utf8").matchAll(/refs\/heads\/(.+)/g)].map(match => match[1]) : [];
  return [...new Set([...loose, ...names])];
}

/** The commit a branch is at. A loose file is newer than the packed one. */
function commit(full, branch) {
  const loose = `/forge/${full}.git/refs/heads/${branch}`;
  if (existsSync(loose)) return readFileSync(loose, "utf8").trim();
  return readFileSync(`/forge/${full}.git/packed-refs`, "utf8").match(new RegExp(`^(\\w+) refs/heads/${branch}$`, "m"))[1];
}

/** Bring a fork up to date. No fork here ever has commits of its own on main. */
function mergeUpstream(fork, { branch }) {
  const project = Object.keys(world.repos).find(full => full.split("/")[1] === fork.split("/")[1]);
  const behind = commit(fork, branch) !== commit(project, branch);
  if (behind) writeFileSync(`/forge/${fork}.git/refs/heads/${branch}`, `${commit(project, branch)}\n`);
  return [200, { merge_type: behind ? "fast-forward" : "none", base_branch: `${project.split("/")[0]}:${branch}`, message: "" }];
}

function createPull(full, body) {
  const [owner, branch] = body.head.split(":");
  // GitHub refuses a pull request for a branch that was never pushed, or that has one already.
  if (!branches(`${owner}/${full.split("/")[1]}`).includes(branch)) return [422, { message: "head is invalid" }];
  if (pulls.some(pull => pull.repo === full && pull.head.ref === branch && pull.state === "open")) {
    return [422, { message: "A pull request already exists" }];
  }
  if (world.onPull === "fail") return [502, { message: "Bad gateway" }];
  if (world.onPull === "drop") return [];
  const number = 100 + pulls.length;
  const url = `https://github.com/${full}/pull/${number}`;
  const pull = {
    id: number, number, repo: full, title: body.title, body: body.body, state: "open", draft: body.draft, merged: false,
    merged_at: null, closed_at: null, html_url: url, user: user(BOT), created_at: daysAgo(0), updated_at: daysAgo(0),
    head: { ref: branch, sha: "a".repeat(40) }, base: { ref: body.base, sha: "b".repeat(40) },
  };
  pulls.push(pull);
  return world.onPull === "lose" ? [502, { message: "Bad gateway" }] : [201, pull];
}

function github(method, path, query, body) {
  if (path === "/user") return [200, user(BOT)];
  if (path === "/rate_limit") {
    const core = { limit: 5000, remaining: 4999, reset: 9_999_999_999, used: 1 };
    return [200, { resources: { core }, rate: core }];
  }
  if (path === "/search/repositories") return [200, found(Object.keys(world.repos).map(repository))];
  if (path.startsWith("/search/")) return [200, found([])];
  const [, full, rest] = path.match(/^\/repos\/([^/]+\/[^/]+)(\/.*)?$/) ?? [];
  if (!full || !existsSync(`/forge/${full}.git`)) return [404, { message: "Not Found" }];
  const [, number] = rest?.match(/^\/pulls\/(\d+)$/) ?? [];
  if (number) {
    const pull = pulls.find(item => item.repo === full && item.number === Number(number));
    return pull ? [200, pull] : [404, { message: "Not Found" }];
  }
  const thread = rest?.match(/^\/issues\/(\d+)\/comments$/)?.[1];
  if (thread) {
    const mine = comments.filter(comment => comment.repo === full && comment.issue === Number(thread));
    if (method === "GET") return [200, mine];
    comments.push({ id: comments.length + 1, repo: full, issue: Number(thread), body: body.body, user: user(BOT) });
    return [201, comments.at(-1)];
  }
  const edited = rest?.match(/^\/issues\/comments\/(\d+)$/)?.[1];
  if (edited && method === "PATCH") return [200, Object.assign(comments[edited - 1], { body: body.body })];
  if (method === "POST" && rest === "/forks") return [202, repository(`${BOT}/${full.split("/")[1]}`)];
  if (method === "POST" && rest === "/pulls") return createPull(full, body);
  if (method === "POST" && rest === "/merge-upstream") return mergeUpstream(full, body);
  const branch = rest?.match(/^\/git\/refs\/heads\/(.+)$/)?.[1];
  if (branch && method === "DELETE") {
    rmSync(`/forge/${full}.git/refs/heads/${branch}`);
    return [200, {}];
  }
  if (method !== "GET") return [403, { message: "not a write this test expects" }];
  if (!rest) return [200, repository(full)];
  const open = (world.repos[full] ?? []).filter(item => !world.closed.includes(item.number));
  // Without the label that RepoReaper looks for by default, an issue is found only by its number.
  if (rest === "/issues") return [200, open.filter(item => !item.unlabeled).map(item => issue(full, item))];
  const one = world.repos[full]?.find(item => rest === `/issues/${item.number}`);
  if (one) return [200, { ...issue(full, one), state: open.includes(one) ? "open" : "closed" }];
  const ref = rest.match(/^\/git\/ref\/heads\/(.+)$/)?.[1];
  // GitHub says 404 for a branch that is not there, so that is an answer too.
  if (ref) return branches(full).includes(ref) ? [200, { ref: `refs/heads/${ref}` }] : [404, { message: "Not Found" }, "known"];
  if (rest === "/pulls") {
    const head = query.get("head")?.split(":")[1];
    const state = query.get("state") ?? "open";
    return [200, pulls.filter(pull => pull.repo === full && (state === "all" || pull.state === state) && (!head || pull.head.ref === head))];
  }
  if (rest.startsWith("/compare/")) return [200, { status: "identical", ahead_by: 0, behind_by: 0, total_commits: 0, commits: [], files: [] }];
  if (/^\/issues\/\d+\/timeline$/.test(rest)) return [200, []];
  return [404, { message: "Not Found" }];
}

/** Each role is recognized by what its instructions ask for. */
async function model({ messages }) {
  const [{ content: role }, { content: prompt }] = messages;
  if (role.includes("triaging")) {
    return JSON.parse(prompt.slice(prompt.indexOf("["))).map(({ id, number }) => ({ id, score: number === world.best ? 99 : 90, reason: "small" }));
  }
  if (role.includes("reviewing GitHub issues")) {
    const [, number, repo] = prompt.match(/^- #(\d+) \[[^\]]*\] (\S+): /m);
    const best = { repo, number: Number(number), why: "small" };
    return { summary: "one small fix", top_candidate: best, success_band: "high", risk: "low", recommendation: "safe to attempt", candidates: [] };
  }
  if (role.includes("Software architect")) return ["calc.txt"];
  if (role.includes("code reviewer")) return { approved: true, confidence: 95, feedback: "good", improved_patch: null };
  if (role.includes("Fix the bug")) {
    requests.push("AI writes the patch");
    while (world.aiWaits) await new Promise(done => setTimeout(done, 50));
    if (world.fix === null) {
      const patch = "diff --git a/gone.txt b/gone.txt\n--- a/gone.txt\n+++ b/gone.txt\n@@ -1 +1 @@\n-one\n+two\n";
      return { explanation: "Correct a file that is not there", files_changed: ["gone.txt"], patch, confidence: 95 };
    }
    const [, second] = prompt.match(/one\n(.+)\nthree/);
    const patch = `diff --git a/calc.txt b/calc.txt\n--- a/calc.txt\n+++ b/calc.txt\n@@ -1,3 +1,3 @@\n one\n-${second}\n+${world.fix}\n three\n`;
    return { explanation: "Correct the second line", files_changed: ["calc.txt"], patch, confidence: 95 };
  }
  return { summary: "nothing to add" };
}

/** Git over the network, for the bot and its token only. */
function git(request, response, url, input) {
  const [user, token] = Buffer.from(request.headers.authorization?.split(" ")[1] ?? "", "base64").toString().split(":");
  if (user !== BOT || token !== "release-test") {
    response.writeHead(401, { "www-authenticate": 'Basic realm="git"' });
    return response.end();
  }
  requests.push(`git ${request.method} ${url.pathname}`);
  const child = spawn("git", ["http-backend"], { env: {
    PATH: process.env.PATH, GIT_PROJECT_ROOT: "/forge", GIT_HTTP_EXPORT_ALL: "1", PATH_INFO: url.pathname.slice("/git".length),
    QUERY_STRING: url.search.slice(1), REQUEST_METHOD: request.method, REMOTE_USER: user, CONTENT_LENGTH: `${input.length}`,
    CONTENT_TYPE: request.headers["content-type"] ?? "", HTTP_CONTENT_ENCODING: request.headers["content-encoding"] ?? "",
    GIT_PROTOCOL: request.headers["git-protocol"] ?? "",
  }, stdio: ["pipe", "pipe", "inherit"] });
  child.stdin.end(input);
  const output = [];
  child.stdout.on("data", part => output.push(part));
  child.on("close", () => {
    const answer = Buffer.concat(output);
    const end = answer.indexOf("\r\n\r\n");
    const headers = Object.fromEntries(answer.subarray(0, end).toString().split("\r\n").map(line => line.split(": ")));
    response.writeHead(Number.parseInt(headers.Status ?? "200", 10), headers);
    response.end(answer.subarray(end + 4));
  });
}

createServer(async (request, response) => {
  const url = new URL(request.url, "http://github.test");
  const chunks = await Array.fromAsync(request);
  if (world.http && url.pathname.startsWith("/git/")) return git(request, response, url, Buffer.concat(chunks));
  const text = Buffer.concat(chunks).toString();
  const body = text ? JSON.parse(text) : undefined;
  const send = (status, answer) => {
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(answer));
  };
  if (url.pathname === "/_test") {
    if (body?.world) Object.assign(world, body.world);
    if (body?.close) {
      const closed = { state: "closed", closed_at: daysAgo(0), merged: body.merged, merged_at: body.merged ? daysAgo(0) : null };
      Object.assign(pulls.find(pull => pull.number === body.close), closed);
    }
    return send(200, { pulls, comments, requests, missing });
  }
  if (url.pathname === "/opt-outs") {
    return send(200, { schema_version: "patchhive.repository-opt-outs.v2", generated_at: new Date().toISOString(), entries: [] });
  }
  requests.push(`${request.method} ${url.pathname}`);
  if (request.headers.authorization !== "Bearer release-test") return send(401, { message: "Bad credentials" });
  if (url.pathname === "/v1/chat/completions" && world.aiFails) return send(503, { error: { message: "overloaded" } });
  if (url.pathname === "/v1/chat/completions") {
    const content = JSON.stringify(await model(body));
    return send(200, { choices: [{ finish_reason: "stop", message: { content } }], usage: { prompt_tokens: 100, completion_tokens: 100 } });
  }
  const [status, answer, known] = github(request.method, decodeURIComponent(url.pathname), url.searchParams, body);
  if (status === 404 && !known) missing.push(`${request.method} ${url.pathname}`);
  if (["hang", "drop"].includes(world.onPull) && request.method === "POST" && url.pathname.endsWith("/pulls")) return;
  const past = Number(url.searchParams.get("page") ?? 1) > 1;
  send(status, past && Array.isArray(answer) ? [] : answer);
}).listen(80);
