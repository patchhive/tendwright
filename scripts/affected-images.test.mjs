import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

// Works on a throwaway clone of the current commit plus the working copies of the
// files under test, so the real checkout is never touched.
const repo = mkdtempSync(join(tmpdir(), "affected-images-"));
const run = (command, ...args) => execFileSync(command, args, { cwd: repo, encoding: "utf8" }).trim();
const git = (...args) => run("git", "-c", "user.name=test", "-c", "user.email=test@example.com", ...args);
after(() => rmSync(repo, { recursive: true, force: true }));
execFileSync("git", ["clone", "--quiet", "--no-hardlinks", process.cwd(), repo]);

function affected(path, change = file => appendFileSync(file, "\n")) {
  const base = git("rev-parse", "HEAD");
  change(join(repo, path));
  git("add", "--all");
  git("commit", "--quiet", "--message", path);
  return JSON.parse(run("node", "scripts/affected-images.mjs", base, "HEAD"));
}

const all = JSON.parse(run("node", "scripts/affected-images.mjs", "--all"));
const suite = "tendwright";
const both = [suite, "mergekeeper"];
for (const [path, expected] of [
  ["products/merge-keeper/backend/src/lib.rs", both],
  ["products/merge-keeper/frontend/src/App.jsx", both],
  ["products/signal-hive/backend/src/lib.rs", [suite, "signalhive"]],
  ["products/signal-hive/frontend/src/App.jsx", [suite, "signalhive"]],
  // HiveCore has no image of its own.
  ["products/hive-core/backend/src/lib.rs", [suite]],
  ["products/repo-reaper/backend/src/lib.rs", [suite, "reporeaper"]],
  ["crates/patchhive-product-core/src/auth.rs", all],
  ["crates/patchhive-github-pr/src/client.rs", [suite, "mergekeeper", "reporeaper", "reviewbee", "trustgate"]],
  ["crates/patchhive-github-security/src/lib.rs", [suite, "deptriage", "vulntriage"]],
  ["crates/patchhive-trust-gate-engine/src/review.rs", [suite, "mergekeeper", "reporeaper", "trustgate"]],
  ["packages/ui/src/index.js", all],
  ["packages/ai-models/src/index.js", [suite, "reporeaper"]],
  ["services/patchhive-backend/src/routes.rs", all],
  ["services/patchhive-launcher/src/main.rs", []],
  ["docker/tendwright.Dockerfile", all],
  ["scripts/release-test/main-jobs.mjs", all],
  ["scripts/smoke-image.sh", all],
  [".github/workflows/images.yml", all],
  ["scripts/tag-release.sh", []],
  ["docs/README.md", []],
  ["docs/first-run.md", [suite]],
  ["products/merge-keeper/README.md", []],
]) {
  test(`${path} -> ${expected === all ? "every image" : expected.join(", ") || "nothing"}`, () => {
    assert.deepEqual(affected(path), expected);
  });
}

test("a locked version matters only to the images that use it", () => {
  const lock = readLock => file => writeFileSync(file, readLock(readFileSync(file, "utf8")));
  const bump = name => lock(text => text.replace(new RegExp(`(name = "${name}"\\nversion = )"[^"]+"`), '$1"99.0.0"'));
  assert.deepEqual(affected("Cargo.lock", bump("glob")), [suite, "mergekeeper", "reporeaper", "trustgate"]);
  assert.deepEqual(affected("Cargo.lock", bump("rusqlite")), all);
});

test("a locked npm version matters only to the pages that use it", () => {
  const bump = path => file => {
    const lock = JSON.parse(readFileSync(file, "utf8"));
    assert.ok(lock.packages[path], path);
    lock.packages[path].version = "99.0.0";
    writeFileSync(file, `${JSON.stringify(lock, null, 2)}\n`);
  };
  // Only HiveCore's page uses it.
  assert.deepEqual(affected("package-lock.json", bump("node_modules/typescript")), [suite]);
  assert.deepEqual(affected("package-lock.json", bump("products/signal-hive/frontend/node_modules/react")), [suite, "signalhive"]);
  assert.deepEqual(affected("package-lock.json", bump("products/merge-keeper/frontend/node_modules/react")), both);
  // Vite's own dependency, so it takes two steps to find.
  assert.deepEqual(affected("package-lock.json", bump("node_modules/rolldown")), all);
});
