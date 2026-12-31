// A stand-in for GitHub, for registry.mjs: its sign-in, and the pull requests of one account. The
// code a visitor brings back is just the name of the person who signed in.
import { createServer } from "node:http";

const people = ["owner", "stranger"];
const repositories = ["acme/calc", "acme/tools", "acme/secret", "viame/viame"];
const given = [];
const returned = [];

// The real ones of December 2026, one by a coding agent, and one in a repository that went private.
const signed = "*RepoReaper by [PatchHive](https://github.com/patchhive)*";
const pull = (repository, number, branch, title, opened, finished, merged, more) => ({
  id: number, number, title, body: signed, html_url: `https://github.com/${repository}/pull/${number}`,
  state: finished ? "closed" : "open", draft: false, user: { login: "patchhive" }, head: { ref: branch },
  base: { repo: { id: repository.length, full_name: repository, private: false } }, created_at: opened,
  updated_at: finished ?? opened, closed_at: finished, merged_at: merged ? finished : null,
  merged_by: merged ? { login: merged } : null, additions: 1, deletions: 1, changed_files: 1, ...more,
});
const sandbox = "coe0718/patchhive-reaper-sandbox";
let pulls = [
  pull("VIAME/VIAME", 264, "reaper/issue-245", "fix: Arctic seal IR yolo pipeline crash (closes #245)",
    "2026-07-03T03:11:15Z", "2026-07-08T14:26:51Z", "mattdawkins",
    { merge_commit_sha: "merge", head: { ref: "reaper/issue-245", sha: "fix" }, base: { ref: "main",
      repo: { id: 11, full_name: "VIAME/VIAME", private: false } } }),
  pull("VIAME/VIAME", 265, "reaper/issue-253",
    "fix: FileNotFoundError measurement_track_fish_in_3d_from_rect_disp.pipe (closes #253)",
    "2026-07-03T03:12:03Z", "2026-09-10T17:17:03Z"),
  pull("VIAME/VIAME", 266, "reaper/issue-235", "fix: Tracks only adjust CSV pipeline crash (closes #235)",
    "2026-07-03T03:12:20Z", "2026-09-10T15:36:59Z"),
  pull(sandbox, 5, "reaper/issue-2", "fix: slugify should lowercase and collapse repeated spaces (closes #2)",
    "2026-07-03T12:33:27Z", null, null, { draft: true }),
  pull(sandbox, 21, "reaper/issue-1", "fix: safe_average should return zero for an <empty> list (closes #1)",
    "2026-07-25T14:00:42Z", null, null, { draft: true }),
  pull("patchhive/tendwright", 80, "claude/images", "Product images: build again, and include git",
    "2026-12-29T18:56:18Z", "2026-12-29T21:29:35Z", "coe0718", { body: "By a coding agent" }),
  pull("acme/hidden", 1, "reaper/issue-3", "secret plans", "2026-12-01T00:00:00Z", null, null,
    { base: { repo: { id: 1, full_name: "acme/hidden", private: true } } }),
];
let up = true;

// What became of the first one: a maintainer replaced its line 54 days later. Before that, a branch
// that never had the fix was changed too. "main" is the branch as it is now.
const pipe = "configs/add-ons/arctic-seal/common_arctic_seal_ir_yolo_detector.pipe";
const withFilter = name => `process filter\n  :: image_filter\n  :filter:type ${name}\n\nprocess detector\n`;
const contents = {
  merge: withFilter("percentile_norm_npy"), side: withFilter("npy_percentile_norm"), other: `# seals\n${withFilter("percentile_norm_npy")}`,
  replaced: withFilter("equalize_via_percentiles_npy"), main: withFilter("equalize_via_percentiles_npy"),
};
const commit = (sha, date, message) => ({ sha, html_url: `https://github.com/VIAME/VIAME/commit/${sha}`, commit: { message, committer: { date } } });
const commits = [
  commit("replaced", "2026-09-01T04:54:48Z", "Follow the new name of the filter"),
  commit("other", "2026-08-01T00:00:00Z", "Add a comment"),
  commit("side", "2026-07-20T00:00:00Z", "Work on a branch from before the fix"),
];

function afterTheMerge(path) {
  const url = new URL(path, "http://github.test");
  const rest = decodeURIComponent(url.pathname).replace("/repos/VIAME/VIAME/", "");
  const asked = url.searchParams;
  if (rest === "pulls/264/files") {
    const patch = "@@ -1,4 +1,4 @@\n process filter\n   :: image_filter\n-  :filter:type npy_percentile_norm\n+  :filter:type percentile_norm_npy\n ";
    return [200, [{ filename: pipe, status: "modified", changes: 2, patch }]];
  }
  if (rest === `contents/${pipe}`) return [200, contents[asked.get("ref")]];
  if (rest === "commits" && asked.get("sha") === "main" && asked.get("path") === pipe && asked.get("since") === "2026-07-08T14:26:51Z") return [200, commits];
  if (rest.startsWith("compare/merge...")) return [200, { behind_by: rest.endsWith("side") ? 1 : 0 }];
}

function publicPulls(path) {
  if (!up) return [503, { message: "Unavailable" }];
  if (path.startsWith("/search/issues?")) {
    const query = new URLSearchParams(path.split("?")[1]).get("q");
    if (query !== "type:pr author:patchhive is:public") return [422, { message: query }];
    const items = pulls.map(({ base, ...item }) => ({ ...item, repository_url: `https://api.github.com/repos/${base.repo.full_name}` }));
    return [200, { total_count: items.length, incomplete_results: false, items }];
  }
  const later = afterTheMerge(path);
  if (later) return later;
  const found = pulls.find(item => path.toLowerCase() === `/repos/${item.base.repo.full_name}/pulls/${item.number}`.toLowerCase());
  return found && [200, found];
}

function answer(method, path, headers, body) {
  if (path === "/set") {
    up = body.up;
    pulls = pulls.filter(item => item.number !== body.remove);
    return [200, {}];
  }
  const shown = method === "GET" && publicPulls(path);
  if (shown && (path.startsWith("/search") || /\/(pulls|contents|commits|compare)\b/.test(path))) return shown;
  if (path === "/tokens") return [200, { given, returned }];
  if (method === "POST" && path === "/login/oauth/access_token") {
    if (body.client_secret !== process.env.SECRET) return [200, { error: "incorrect_client_credentials" }];
    if (!people.includes(body.code)) return [200, { error: "bad_verification_code" }];
    given.push(`token-of-${body.code}-${given.length}`);
    return [200, { access_token: given.at(-1), scope: "", token_type: "bearer" }];
  }
  if (method === "DELETE" && path === "/applications/test-client/token") {
    const app = `Basic ${Buffer.from(`test-client:${process.env.SECRET}`).toString("base64")}`;
    if (headers.authorization !== app) return [401, {}];
    returned.push(body.access_token);
    return [204];
  }
  const token = headers.authorization?.replace("Bearer ", "");
  if (!given.includes(token) || returned.includes(token)) return [401, { message: "Bad credentials" }];
  const person = token.split("-")[2];
  if (path === "/user") return [200, { login: person, id: 1 }];
  const name = repositories.find(repository => path === `/repos/${repository}`);
  if (!name) return [404, { message: "Not Found" }];
  return [200, {
    id: repositories.indexOf(name) + 1, full_name: name, private: name === "acme/secret", owner: { login: "acme" },
    permissions: { admin: person === "owner", push: person === "owner", pull: true },
  }];
}

createServer(async (request, response) => {
  let text = "";
  for await (const part of request) text += part;
  const [status, body] = answer(request.method, request.url, request.headers, text ? JSON.parse(text) : {});
  response.writeHead(status, { "content-type": "application/json" }).end(typeof body === "string" ? body : body && JSON.stringify(body));
}).listen(80);
process.on("SIGTERM", () => process.exit(0));
