import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, beforeEach, test } from "node:test";

const repo = mkdtempSync(join(tmpdir(), "release-plan-"));
after(() => rmSync(repo, { recursive: true, force: true }));
const run = (command, args, env = {}) => execFileSync(command, args, {
  cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, APPROVED_IMAGES: "", BUILD: "42", ...env },
});
const git = (...args) => run("git", ["-c", "user.name=test", "-c", "user.email=test@example.test", ...args]).trim();
const plan = (args, approved = "") => JSON.parse(run("node", ["scripts/release/plan.mjs", ...args], { APPROVED_IMAGES: approved }));

execFileSync("git", ["clone", "--quiet", "--no-tags", process.cwd(), repo]);
const start = git("rev-parse", "HEAD");

/** Sets the version, tags it, and puts it on main unless told otherwise. */
function release(product, version, { main = true } = {}) {
  const manifest = join(repo, product === "tendwright" ? "services/patchhive-backend" : `products/${product}/backend`, "Cargo.toml");
  writeFileSync(manifest, readFileSync(manifest, "utf8").replace(/^version = ".+"$/m, `version = "${version}"`));
  git("commit", "--quiet", "--allow-empty", "--all", "--message", version);
  git("tag", `${product}/v${version}`);
  if (main) git("update-ref", "refs/remotes/origin/main", "HEAD");
}

beforeEach(() => {
  git("reset", "--quiet", "--hard", start);
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  for (const tag of git("tag").split("\n").filter(Boolean)) git("tag", "--delete", tag);
});

test("nothing is published unless the owner approved that image", () => {
  release("merge-keeper", "1.0.0");
  const tag = ["tag", "merge-keeper/v1.0.0"];
  assert.equal(plan(tag)[0].publish, false);
  assert.equal(plan(tag, "signalhive")[0].publish, false);
  assert.equal(plan(tag, "signalhive, mergekeeper")[0].publish, true);
  assert.deepEqual(plan(["rehearse", "mergekeeper", "tendwright"], "mergekeeper").map(item => [item.image, item.publish]),
    [["mergekeeper", false], ["tendwright", false]]);
  assert.deepEqual(plan(["rebuild"]), []);
  assert.throws(() => plan(tag, "mergekeeperr"), /No image is built/);
});

test("a release moves its own tags, and one tag that never moves", () => {
  release("merge-keeper", "1.0.0");
  const [first] = plan(["tag", "merge-keeper/v1.0.0"]);
  assert.deepEqual([first.image, first.fixed, first.moving], ["mergekeeper", "1.0.0-b42", "1.0.0 1.0 latest"]);
  assert.match(first.previous, /^[0-9a-f]{40}$/);
  release("merge-keeper", "1.10.0");
  assert.equal(plan(["tag", "merge-keeper/v1.10.0"])[0].previous, "merge-keeper/v1.0.0");
});

test("a fix to an older version does not take latest back", () => {
  release("merge-keeper", "1.9.0");
  release("merge-keeper", "1.10.0");
  release("merge-keeper", "1.9.1");
  const [fix] = plan(["tag", "merge-keeper/v1.9.1"]);
  assert.deepEqual([fix.moving, fix.previous], ["1.9.1 1.9", "merge-keeper/v1.9.0"]);
});

test("a release candidate moves neither latest nor 1.0", () => {
  release("merge-keeper", "1.0.0-rc.1");
  assert.equal(plan(["tag", "merge-keeper/v1.0.0-rc.1"])[0].moving, "1.0.0-rc.1");
});

test("the suite has a version of its own", () => {
  release("tendwright", "2.0.0");
  release("merge-keeper", "3.0.0");
  const [suite] = plan(["tag", "tendwright/v2.0.0"]);
  assert.deepEqual([suite.image, suite.version, suite.moving], ["tendwright", "2.0.0", "2.0.0 2.0 latest"]);
});

test("a tag must match the version in the code, and be on main", () => {
  git("tag", "merge-keeper/v9.0.0");
  assert.throws(() => plan(["tag", "merge-keeper/v9.0.0"]), /says 0\.|says \d/);
  release("merge-keeper", "9.0.1", { main: false });
  assert.throws(() => plan(["tag", "merge-keeper/v9.0.1"]), /not on main/);
});

test("a rebuild takes the newest release of each approved image that has one", () => {
  release("merge-keeper", "1.0.0");
  release("merge-keeper", "1.1.0");
  const rebuilds = plan(["rebuild"], "mergekeeper signalhive");
  assert.equal(rebuilds.length, 1);
  assert.deepEqual(
    [rebuilds[0].ref, rebuilds[0].previous, rebuilds[0].rebuild, rebuilds[0].publish, rebuilds[0].moving],
    ["merge-keeper/v1.1.0", "merge-keeper/v1.1.0", true, true, "1.1.0 1.1 latest"],
  );
});

test("tags of packages, and of products without an image, release nothing", () => {
  for (const tag of ["ui/v1.0.0", "hive-core/v1.0.0", "repo-reaper/v1.0.0", "merge-keeper/v1"]) {
    assert.deepEqual(plan(["tag", tag]), []);
  }
});
