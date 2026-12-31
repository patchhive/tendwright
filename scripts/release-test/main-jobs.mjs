#!/usr/bin/env node
// Make each product do its main job alone, inside a built image, against a fake GitHub.
//
//   scripts/release-test/main-jobs.mjs <image> <product> [<product> ...]
//   scripts/release-test/main-jobs.mjs <image> all
//   scripts/release-test/main-jobs.mjs ghcr.io/patchhive/mergekeeper:local merge-keeper
//
// The image runs unchanged. PATCHHIVE_TEST_GITHUB_API_URL points it at the fake, and
// accepts only names under .test, which do not exist on the internet.
import { docker, startProduct } from "./container.mjs";
import { fakeGithubOptions, JOBS, startFakeGithub } from "./jobs.mjs";

const [image, ...names] = process.argv.slice(2);
const products = names[0] === "all" ? Object.keys(JOBS) : names;
if (!image || !products.length) {
  console.error("usage: scripts/release-test/main-jobs.mjs <image> <product> [<product> ...]");
  process.exit(2);
}
const unknown = products.filter(product => !JOBS[product]);
if (unknown.length) throw new Error(`No main job is defined for ${unknown.join(", ")}`);

const id = `patchhive-jobs-${process.pid}`;
const started = [];

async function run(product) {
  const name = `${id}-${product}`;
  const { prepare, path, body, found } = JOBS[product];
  started.push(name);
  const ask = await startProduct({ image, product, name, options: fakeGithubOptions(id) });
  if (prepare) await ask(prepare.path, prepare.body);
  const answer = await ask(path, body);
  if (answer.status !== 200 || !found(answer.body)) {
    throw new Error(`wrong answer: ${answer.status} ${JSON.stringify(answer.body).slice(0, 2500)}`);
  }
  if (!(await ask("/runs")).body.runs?.length) throw new Error("the result was not saved");
}

let failed = 0;
try {
  started.push(`${id}-github`);
  startFakeGithub(id);
  await Promise.all(products.map(async product => {
    try {
      await run(product);
      console.log(`main job: ${product} is good`);
    } catch (error) {
      failed += 1;
      console.error(`main job: ${product} FAILED: ${error.message}`);
    }
  }));
  if (failed) console.error(docker("logs", `${id}-github`));
} finally {
  for (const name of started) docker("rm", "--force", "--volumes", name);
  docker("network", "rm", id);
}
process.exitCode = failed ? 1 : 0;
