// A small GitHub stand-in: one repository, acme/calc, with just enough history for each
// product to have something to find. The other scripts here run it in a container.
import { rmSync, symlinkSync } from "node:fs";
import { createServer } from "node:http";

const daysAgo = days => new Date(Date.now() - days * 86_400_000).toISOString().replace(/\.\d+Z$/, "Z");
const user = login => ({ login, id: 1, type: "User", html_url: `https://github.com/${login}` });
const web = "https://github.com/acme/calc";
const headSha = "a".repeat(40);
const baseSha = "b".repeat(40);

const repository = {
  id: 1, full_name: "acme/calc", name: "calc", owner: user("acme"), html_url: web, description: "calc",
  language: "Rust", stargazers_count: 500, forks_count: 3, open_issues_count: 3, default_branch: "main",
  private: false, archived: false, fork: false, topics: [], license: null, has_issues: true,
  pushed_at: daysAgo(1), updated_at: daysAgo(1), created_at: daysAgo(900),
};

const issues = [1, 2].map(number => ({
  id: number, number, title: `Bug ${number}: crash in parser`, body: "it crashes", state: "open",
  html_url: `${web}/issues/${number}`, user: user("reporter"), labels: [{ id: 1, name: "bug", color: "f" }],
  comments: 1, created_at: daysAgo(200), updated_at: daysAgo(120), closed_at: null, assignees: [],
  author_association: "NONE",
}));

function pull(number, title, { author = "dev", merged = false, branch = "fix" } = {}) {
  const done = merged ? daysAgo(2) : null;
  return {
    id: number, number, title, body: "Fixes #1", state: merged ? "closed" : "open", draft: false,
    html_url: `${web}/pull/${number}`, user: user(author), created_at: daysAgo(20), updated_at: daysAgo(2),
    closed_at: done, merged_at: done, merged, mergeable: true,
    // What GitHub says while a status is pending, such as MergeKeeper's own below.
    mergeable_state: "unstable",
    labels: author === "dev" ? [] : [{ id: 1, name: "dependencies", color: "f" }],
    head: { ref: branch, sha: headSha, label: `dev:${branch}`, repo: repository },
    base: { ref: "main", sha: baseSha, label: "acme:main", repo: repository },
    additions: 4, deletions: 1, changed_files: 2, commits: 1, comments: 0, review_comments: 1,
    requested_reviewers: [], requested_teams: [], assignees: [], merge_commit_sha: "c".repeat(40),
    author_association: "MEMBER",
  };
}

const openPulls = [
  pull(7, "Fix parser"),
  pull(8, "Bump serde from 1.0.0 to 1.0.1", { author: "dependabot[bot]", branch: "dependabot/cargo/serde-1.0.1" }),
];
// Three, because RepoMemory learns only from feedback that repeats.
const mergedPulls = [6, 5, 4].map(number => pull(number, `Fix parser crash ${number}`, { merged: true }));

const changed = ["lib/a.rs", "tests/a.rs"];
const diff = changed.map(path =>
  `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1,1 +1,2 @@\n-a\n+b\n+c\n`).join("");
const changedFile = filename => ({
  sha: "d", filename, status: "modified", additions: 2, deletions: 1, changes: 3, patch: "@@ -1 +1,2 @@\n-a\n+b\n+c",
});

const comment = {
  id: 5, body: "Please add a test for the empty input case.", user: user("reviewer"), path: "lib/a.rs", line: 3,
  html_url: `${web}/pull/7#r5`, created_at: daysAgo(3), updated_at: daysAgo(3), author_association: "MEMBER",
  pull_request_review_id: 9, diff_hunk: "@@",
};
const review = {
  id: 9, user: user("reviewer"), state: "APPROVED", body: "Please keep functions small.", submitted_at: daysAgo(2),
  html_url: `${web}/pull/7#review`, commit_id: headSha, author_association: "MEMBER",
};
const page = nodes => ({ pageInfo: { hasNextPage: false, endCursor: null }, totalCount: nodes.length, nodes });
const threads = {
  data: { repository: { pullRequest: { reviewThreads: page([{
    id: "t", isResolved: false, isOutdated: false, path: "lib/a.rs", line: 3,
    comments: page([{
      id: "c", databaseId: 5, body: comment.body, createdAt: daysAgo(3), updatedAt: daysAgo(3),
      url: comment.html_url, author: { login: "reviewer" }, path: "lib/a.rs", line: 3,
    }]),
  }]) } } },
};

// Every third run of the same commit fails, which is what a flaky step looks like.
const outcome = number => (number % 3 === 0 ? "failure" : "success");
const runs = Array.from({ length: 10 }, (_, index) => index + 1).map(number => ({
  id: number, name: "ci", display_title: "ci", head_branch: "main", head_sha: headSha, run_number: number,
  run_attempt: 1, event: "push", status: "completed", conclusion: outcome(number), workflow_id: 1,
  html_url: `${web}/actions/runs/${number}`, created_at: daysAgo(number / 10), updated_at: daysAgo(number / 10),
  run_started_at: daysAgo(number / 10),
}));
const job = run => ({
  id: run * 10, run_id: run, name: "test", status: "completed", conclusion: outcome(run),
  html_url: `${web}/actions/runs/${run}/job/1`, started_at: daysAgo(1), completed_at: daysAgo(1),
  steps: [{ name: "cargo test", number: 1, status: "completed", conclusion: outcome(run) }],
  runner_name: "runner", labels: ["ubuntu"],
});

const serde = { ecosystem: "rust", name: "serde" };
const dependabotAlert = {
  number: 3, state: "open", html_url: `${web}/security/dependabot/3`, created_at: daysAgo(9), updated_at: daysAgo(5),
  dependency: { package: serde, manifest_path: "Cargo.toml", scope: "runtime" },
  security_advisory: {
    ghsa_id: "GHSA-1", cve_id: "CVE-1", summary: "bad", description: "d", severity: "high", identifiers: [],
    references: [], cvss: { score: 8.0, vector_string: null },
  },
  security_vulnerability: {
    package: serde, severity: "high", vulnerable_version_range: "<1", first_patched_version: { identifier: "1.0.1" },
  },
};
const codeAlert = {
  number: 4, state: "open", html_url: `${web}/security/code-scanning/4`, created_at: daysAgo(9), updated_at: daysAgo(5),
  rule: { id: "r", name: "r", severity: "error", security_severity_level: "high", description: "sql injection", full_description: "x", tags: [] },
  tool: { name: "CodeQL", version: "1" },
  most_recent_instance: {
    ref: "refs/heads/main", state: "open", message: { text: "m" }, location: { path: "lib/a.rs", start_line: 1, end_line: 1 }, classifications: [],
  },
};

const limit = { limit: 5000, remaining: 4999, reset: 9_999_999_999, used: 1 };
const found = items => ({ total_count: items.length, incomplete_results: false, items });

function answer(path, query) {
  if (path === "/user") return user("bot");
  if (path === "/rate_limit") return { resources: { core: limit }, rate: limit };
  if (path === "/search/repositories") return found([repository]);
  if (path === "/search/code") return found([]);
  if (path === "/search/issues") {
    if (!query.get("q")?.includes("is:pr")) return found(issues);
    if (!query.get("q").includes("is:merged")) return found([]);
    return found(mergedPulls.map(({ number, title }) => ({ ...issues[0], id: number, number, title, state: "closed",
      closed_at: daysAgo(2), pull_request: { url: "x", html_url: "x", merged_at: daysAgo(2) } })));
  }
  if (!path.startsWith("/repos/acme/calc")) return undefined;
  const inside = path.slice("/repos/acme/calc".length);
  const [, number, part] = inside.match(/^\/pulls\/(\d+)(\/.*)?$/) ?? [];
  if (number) {
    if (!part) return [...openPulls, ...mergedPulls].find(item => item.number === Number(number));
    return {
      "/files": (number === "8" ? ["Cargo.toml", "Cargo.lock"] : changed).map(changedFile),
      "/reviews": [review], "/comments": [comment],
      "/commits": [{ sha: headSha, commit: { message: "fix", author: { name: "dev", date: daysAgo(3) } } }],
    }[part];
  }
  const [, run] = inside.match(/^\/actions\/runs\/(\d+)\//) ?? [];
  if (run) return { total_count: 1, jobs: [job(Number(run))] };
  if (inside === "/actions/workflows") {
    return { total_count: 1, workflows: [{ id: 1, name: "ci", path: ".github/workflows/ci.yml", state: "active" }] };
  }
  if (inside.startsWith("/actions/")) return { total_count: runs.length, workflow_runs: runs };
  if (/^\/issues\/\d+\/(comments|timeline)$/.test(inside)) return [];
  if (inside.endsWith("/check-runs")) {
    return { total_count: 1, check_runs: [{ id: 1, name: "ci", status: "completed", conclusion: "success", html_url: "x", output: { title: null, summary: null } }] };
  }
  if (inside.endsWith("/status")) {
    // MergeKeeper's own verdict from an earlier look. It must not hold itself.
    const own = { context: "mergekeeper/readiness", state: "pending", description: "Hold", target_url: null };
    return { state: "pending", statuses: [own], total_count: 1, sha: headSha };
  }
  const [, file] = inside.match(/^\/contents\/(Cargo\.toml|README\.md|CHANGELOG\.md)$/) ?? [];
  if (file) {
    return { name: file, path: file, type: "file", encoding: "base64", size: 30, sha: "f", html_url: "x",
      content: Buffer.from('[package]\nversion="1.0.0"\n').toString("base64") };
  }
  return {
    "": repository, "/issues": issues, "/pulls": (query.get("state") === "closed" ? mergedPulls : openPulls)
      .filter(item => !query.has("head") || query.get("head") === item.head.label),
    "/dependabot/alerts": [dependabotAlert], "/code-scanning/alerts": [codeAlert],
    "/commits": [{ sha: headSha }],
    "/tags": [{ name: "v1.0.0", commit: { sha: "e".repeat(40) } }],
    "/releases": [{ id: 1, tag_name: "v1.0.0", name: "v1", draft: false, prerelease: false, html_url: "x",
      created_at: daysAgo(30), published_at: daysAgo(30), body: "notes" }],
  }[inside];
}

// The first entry is broken on purpose: it must not cost the second one its opt-out.
const optOuts = listed => ({
  schema_version: "patchhive.repository-opt-outs.v2", generated_at: new Date().toISOString(),
  entries: listed ? [{ repository: 7 }, { repository: "acme/calc", state: "active", updated_at: daysAgo(1) }] : [],
});
const list = process.env.OPT_OUT_LIST;
let listRequests = 0;
const scores = { choices: [{ finish_reason: "stop", message: {
  content: JSON.stringify(issues.map(issue => ({ id: issue.id, score: 90, reason: "small" }))),
} }] };

// With FORK set, RepoReaper may fork, comment and sync. The fork is a link to a real
// git repository. It leads to the old one until a sync has worked.
const fork = process.env.FORK;
function forkAnswer(method, path) {
  const bot = { ...repository, full_name: "bot/calc", owner: user("bot"), fork: true,
    clone_url: `file:///forks/${fork}/calc` };
  if (method === "GET") {
    if (path === "/repos/bot/calc") return bot;
    if (path === "/repos/bot/calc/compare/acme:main...main") return { ahead_by: fork === "changed" ? 2 : 0, behind_by: 0 };
    return undefined;
  }
  if (path === "/repos/acme/calc/forks") return bot;
  if (path.endsWith("/comments")) return { id: 1 };
  if (path !== "/repos/bot/calc/merge-upstream" || fork === "refused") return undefined;
  rmSync(`/forks/${fork}/calc`);
  symlinkSync("/forks/current-code", `/forks/${fork}/calc`);
  return { merge_type: "fast-forward", base_branch: "acme:main" };
}

createServer(async (request, response) => {
  const url = new URL(request.url, "http://github.test");
  console.log(request.method, request.url);
  const send = (status, body) => {
    response.writeHead(status, { "content-type": typeof body === "string" ? "text/plain" : "application/json" });
    response.end(typeof body === "string" ? body : JSON.stringify(body));
  };
  if (url.pathname === "/opt-outs") {
    listRequests += 1;
    if (list === "missing") return send(500, { message: "down" });
    return send(200, optOuts(list === "listed" || (list === "late" && listRequests > 1)));
  }
  if (request.headers.authorization !== "Bearer release-test") return send(401, { message: "Bad credentials" });
  if (url.pathname === "/v1/chat/completions") {
    // Answer only once the product has read the list in which the owner has opted out.
    while (list === "late" && listRequests < 2) await new Promise(done => setTimeout(done, 200));
    if (list === "late") await new Promise(done => setTimeout(done, 1000));
    if (fork) {
      let prompt = "";
      for await (const part of request) prompt += part;
      console.log(`AI saw ${prompt.match(/only-in-\w+/)?.[0] ?? "no code"}`);
    }
    return send(200, scores);
  }
  const forked = fork && forkAnswer(request.method, decodeURIComponent(url.pathname));
  if (forked) return send(200, forked);
  if (request.method !== "GET") {
    // Reading is allowed; a write from any of these jobs is a fault.
    return url.pathname === "/graphql" ? send(200, threads) : send(403, { message: "read only" });
  }
  if (request.headers.accept?.includes("diff")) return send(200, diff);
  const body = answer(decodeURIComponent(url.pathname), url.searchParams);
  if (body === undefined) return send(404, { message: "Not Found" });
  if (Number(url.searchParams.get("page") ?? 1) > 1) {
    return send(200, Array.isArray(body) ? [] : { total_count: 0, items: [], workflow_runs: [], workflows: [], jobs: [], check_runs: [] });
  }
  send(200, body);
}).listen(80);
