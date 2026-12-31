#!/usr/bin/env node
// Install one version of an image, update it, roll it back and update it again, all on one
// data volume. The key and every earlier result must survive each move.
//
//   scripts/release-test/lifecycle.mjs <image> <older image>
//
// Each product also does its main job after every move, against the fake GitHub.
import { docker } from "./container.mjs";
import { fakeGithubOptions, JOBS, startFakeGithub } from "./jobs.mjs";
import { check, client, createKey, ready, runArgs } from "./suite.mjs";

const [image, older] = process.argv.slice(2);
if (!image || !older) {
  console.error("usage: scripts/release-test/lifecycle.mjs <image> <older image>");
  process.exit(2);
}

const holds = docker("inspect", "--format", "{{range .Config.Env}}{{println .}}{{end}}", image).match(/^PATCHHIVE_PRODUCTS=(.+)$/m)[1];
const products = holds === "all" ? Object.keys(JOBS) : [holds];
const name = `patchhive-lifecycle-${process.pid}`;
const ask = client(name);
const keys = {};
const saved = Object.fromEntries(products.map(product => [product, []]));

async function move(what, to) {
  docker("rm", "--force", name);
  docker(...runArgs({ image: to, name, options: ["--volume", `${name}:/var/lib/patchhive`, ...fakeGithubOptions(name)] }));
  await ready(name);
  ask.moved();
  for (const product of products) {
    const at = `/api/products/${product}`;
    keys[product] ??= await createKey(name, product);
    const key = keys[product];
    for (const id of saved[product]) {
      const run = await ask(`${at}/runs/${id}`, { key });
      check(run.status === 200, `${product} kept run ${id}`, run);
    }
    const { prepare, path, body, found } = JOBS[product];
    if (prepare) await ask(at + prepare.path, { key, body: prepare.body });
    const answer = await ask(at + path, { key, body });
    // The older image may answer differently on purpose. In the suite, products also learn from
    // each other: RepoMemory's history can change TrustGate's verdict. There, success is enough.
    check(answer.status === 200 && (to === older || holds === "all" || found(answer.body)), `${product} main job`, answer);
    // RepoReaper answers with a stream of events. Its newest run comes first in its list.
    const id = answer.body.id ?? (await ask(`${at}/runs`, { key })).body.runs[0]?.id;
    check(id && !saved[product].includes(id), `${product} new run`, answer);
    saved[product].push(id);
  }
  console.log(`lifecycle: ${what} is good`);
}

try {
  startFakeGithub(name);
  await move("install the older version", older);
  await move("update", image);
  await move("roll back", older);
  await move("update again", image);
} catch (error) {
  console.error(`lifecycle: FAILED: ${error.message}`);
  process.exitCode = 1;
} finally {
  docker("rm", "--force", "--volumes", name, `${name}-github`);
  docker("volume", "rm", "--force", name);
  docker("network", "rm", name);
}
