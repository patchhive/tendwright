#!/usr/bin/env node
// Check where RefactorScout may and may not scan inside a built image.
//
//   scripts/release-test/scan-locations.mjs <image>
//
// The same file, which always produces a finding, is put in permitted and prohibited
// places. So a prohibited scan that got through would show up as a finding.
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { docker, startProduct } from "./container.mjs";

const [image] = process.argv.slice(2);
if (!image) {
  console.error("usage: scripts/release-test/scan-locations.mjs <image>");
  process.exit(2);
}

const files = mkdtempSync(join(tmpdir(), "scan-locations-"));
chmodSync(files, 0o755);
const longFunction = `fn long() {\n${"    work();\n".repeat(400)}}\n`;
for (const folder of ["checkouts/project", "private", "checkouts-private"]) {
  mkdirSync(join(files, folder), { recursive: true });
  writeFileSync(join(files, folder, `${folder.split("/")[0]}.rs`), longFunction);
}
symlinkSync("/private", join(files, "checkouts/linked-folder"));
symlinkSync("/private/private.rs", join(files, "checkouts/project/linked-file.rs"));

const name = `patchhive-scan-${process.pid}`;
const mount = folder => ["--volume", `${join(files, folder)}:/${folder}:ro`];
let failed = 0;
function report(what, good, answer) {
  if (good) return console.log(`scan location: ${what} is good`);
  failed += 1;
  console.error(`scan location: ${what} FAILED: ${answer.status} ${JSON.stringify(answer.body).slice(0, 600)}`);
}
const refused = answer => answer.status === 400
  && /outside the configured allowed roots|no readable allowed roots/.test(answer.body.error);
const scan = path => ["/scan/local", { repo_path: path }];

try {
  let ask = await startProduct({
    image, name, product: "refactor-scout",
    options: ["checkouts", "private", "checkouts-private"].flatMap(mount),
  });

  // Permitted. Exactly one finding also proves that neither link was followed.
  for (const path of ["/checkouts", "/checkouts/project", "/checkouts/project/../project"]) {
    const answer = await ask(...scan(path));
    const found = answer.body.opportunities ?? [];
    report(`${path} allowed, links not followed`,
      answer.status === 200 && answer.body.metrics.files_scanned === 1
        && found.length > 0 && found.every(item => item.path.endsWith("checkouts.rs")), answer);
  }

  for (const path of [
    "/private",
    "/checkouts-private",
    "/checkouts/linked-folder",
    "/checkouts/../private",
    "/checkouts/project/../../private",
    "/var/lib/patchhive",
    "/",
    "/etc",
    "/tmp",
    "/web",
    "/proc/self/cwd",
    "/proc/1/root/private",
    ".",
  ]) {
    const answer = await ask(...scan(path));
    report(`${path} refused`, refused(answer), answer);
  }

  const noKey = await ask(...scan("/checkouts"), "wrong-key");
  report("a wrong key refused", noKey.status === 401, noKey);

  // A saved schedule must not be a way around the check.
  const saved = await ask("/schedules", {
    name: "outside", payload: { repo_path: "/private" }, target_selection_mode: "direct", cadence_hours: 24, enabled: false,
  });
  const ran = saved.status === 200 ? await ask("/schedules/outside/run", {}) : saved;
  report("a schedule for /private refused", refused(ran), ran);

  const { runs = [] } = (await ask("/runs")).body;
  report("no prohibited location in the saved scans",
    runs.length === 3 && !JSON.stringify(runs).includes("private"), { status: 200, body: runs });

  // With nothing mounted it must refuse, not fall back to the data folder with the keys.
  docker("rm", "--force", "--volumes", name);
  ask = await startProduct({ image, name, product: "refactor-scout" });
  for (const path of ["/var/lib/patchhive", ".", "/"]) {
    const answer = await ask(...scan(path));
    report(`${path} refused with nothing mounted`, refused(answer), answer);
  }
} finally {
  docker("rm", "--force", "--volumes", name);
  rmSync(files, { recursive: true, force: true });
}
process.exitCode = failed ? 1 : 0;
