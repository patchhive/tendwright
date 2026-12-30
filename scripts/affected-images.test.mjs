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

const both = ["tendwright", "mergekeeper"];
for (const [path, expected] of [
  ["products/merge-keeper/backend/src/lib.rs", both],
  ["products/merge-keeper/frontend/src/App.jsx", both],
  ["products/signal-hive/backend/src/lib.rs", ["tendwright"]],
  ["products/signal-hive/frontend/src/App.jsx", ["tendwright"]],
  ["crates/patchhive-product-core/src/auth.rs", both],
  ["crates/patchhive-github-pr/src/client.rs", both],
  ["crates/patchhive-github-security/src/lib.rs", ["tendwright"]],
  ["packages/ui/src/index.js", both],
  ["packages/ai-models/src/index.js", ["tendwright"]],
  ["services/patchhive-backend/src/routes.rs", both],
  ["services/patchhive-launcher/src/main.rs", []],
  ["docker/tendwright.Dockerfile", both],
  ["scripts/release-test/main-jobs.mjs", both],
  ["scripts/smoke-image.sh", both],
  [".github/workflows/images.yml", both],
  ["scripts/tag-release.sh", []],
  ["docs/README.md", []],
  ["products/merge-keeper/README.md", []],
]) {
  test(`${path} -> ${expected.join(", ") || "nothing"}`, () => {
    assert.deepEqual(affected(path), expected);
  });
}

test("a locked version matters only to the images that use it", () => {
  const lock = readLock => file => writeFileSync(file, readLock(readFileSync(file, "utf8")));
  const bump = name => lock(text => text.replace(new RegExp(`(name = "${name}"\\nversion = )"[^"]+"`), '$1"99.0.0"'));
  assert.deepEqual(affected("Cargo.lock", bump("glob")), ["tendwright"]);
  assert.deepEqual(affected("Cargo.lock", bump("rusqlite")), both);
});

test("a locked npm version matters only to the pages that use it", () => {
  const bump = path => file => {
    const lock = JSON.parse(readFileSync(file, "utf8"));
    assert.ok(lock.packages[path], path);
    lock.packages[path].version = "99.0.0";
    writeFileSync(file, `${JSON.stringify(lock, null, 2)}\n`);
  };
  // Only HiveCore's page uses it.
  assert.deepEqual(affected("package-lock.json", bump("node_modules/@radix-ui/react-alert-dialog")), ["tendwright"]);
  assert.deepEqual(affected("package-lock.json", bump("products/signal-hive/frontend/node_modules/react")), ["tendwright"]);
  assert.deepEqual(affected("package-lock.json", bump("products/merge-keeper/frontend/node_modules/react")), both);
  // Vite's own dependency, so it takes two steps to find.
  assert.deepEqual(affected("package-lock.json", bump("node_modules/rolldown")), both);
});
