#!/usr/bin/env node
// HiveCore's main job in a built Tendwright image: start a job in another product, and record
// what really became of it. RepoReaper is that product, because its jobs can end in every way.
//
//   scripts/release-test/hive-core.mjs <image>
//
// mandate-loop.mjs follows work that ends in a pull request, and takes longer.
import { createWorld } from "./loop-world.mjs";
import { check } from "./suite.mjs";

const [image] = process.argv.slice(2);
if (!image) {
  console.error("usage: scripts/release-test/hive-core.mjs <image>");
  process.exit(2);
}

const target = { target_selection_mode: "direct", max_issues: 1 };
const JOBS = [
  { what: "a finished job", input: { ...target, target_repo: "acme/calc" }, status: "dispatched", run: "done" },
  { what: "a refused job", input: { ...target, target_repo: "acme/calc", target_issue: 8 }, status: "refused", why: /#8 is closed/, run: "skipped" },
  { what: "a failed job", input: { ...target, target_repo: "acme/none" }, status: "failed", why: /acme\/none could not be read/, run: "failed" },
];

let world;
try {
  const issues = [7, 8].map(number => ({ number, title: `Wrong line ${number}`, age: 200 }));
  world = await createWorld({ image, id: `patchhive-hive-core-${process.pid}`, repos: { "acme/calc": issues }, closed: [8] });
  for (const { what, input, status, why, run } of JOBS) {
    const { event } = await world.hive("/products/repo-reaper/actions/dry_run", { payload: input });
    check(event.status === status && (!why || why.test(event.error)), `${what} in HiveCore's answer`, event);
    const saved = (await world.hive("/actions/recent")).find(({ id }) => id === event.id);
    check(saved?.status === status && saved.error === event.error, `${what} in HiveCore's record`, saved);
    // The same run, in the product's own words.
    const id = event.response_json.raw.match(/"run_id":"([^"]+)"/)?.[1];
    const theirs = await world.reaper(`/runs/${id}`);
    check(theirs.body.status === run, `${what} in RepoReaper's record`, theirs);
    console.log(`main job: hive-core shows ${what} as ${status}`);
  }
} catch (error) {
  console.error(`main job: hive-core FAILED: ${error.message}`);
  process.exitCode = 1;
} finally {
  world?.stop();
}
