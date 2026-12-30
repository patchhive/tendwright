#!/usr/bin/env node
// Start the suite image with every product, each product alone, and two mixed selections.
// Each must serve what was selected, accept its key, and keep its data when it is stopped,
// killed and replaced.
//
//   scripts/release-test/startup.mjs <image>
//
// Every start has its own new volume, and no token or network service.
import { readdirSync } from "node:fs";
import { docker } from "./container.mjs";
import { check, client, createKey, logs, ready, runArgs } from "./suite.mjs";

const PRODUCTS = readdirSync("services/patchhive-backend/registry/products").map(file => file.replace(".toml", ""));
const SELECTIONS = [
  { name: "all", products: PRODUCTS, mode: "suite", value: "all" },
  ...PRODUCTS.map(product => ({ name: product, products: [product], mode: "product" })),
  { name: "with HiveCore", products: ["hive-core", "repo-memory", "trust-gate"], mode: "partial-suite" },
  { name: "without HiveCore", products: ["signal-hive", "trust-gate"], mode: "partial-suite" },
];

const [image] = process.argv.slice(2);
if (!image) {
  console.error("usage: scripts/release-test/startup.mjs <image>");
  process.exit(2);
}

const prefix = `patchhive-startup-${process.pid}`;
const started = [];

/** What a visitor sees: which products answer, which are off, and that data needs the key. */
async function serves({ products, mode }, ask, keys) {
  const health = await ask("/api/health");
  check(health.status === 200 && health.body.db_ok, "health", health);
  check(health.body.mode === mode && health.body.enabled_products === products.length, "selection in health", health);

  for (const product of PRODUCTS) {
    const at = `/api/products/${product}`;
    // The suite answers for a product that is off, and only to someone with the suite's key.
    const answer = await ask(`${at}/health`, { key: products.includes(product) ? undefined : keys.suite });
    if (!products.includes(product)) {
      check(answer.status === 403 && answer.body.error === "product-disabled", `${product} is off`, answer);
      continue;
    }
    check(answer.status === 200, `${product} health`, answer);
    const locked = await ask(`${at}/runs`, { key: "wrong" });
    check(locked.status === 401, `${product} refuses a wrong key`, locked);
    const runs = await ask(`${at}/runs`, { key: keys[product] });
    check(runs.status === 200 && Array.isArray(runs.body.runs ?? runs.body.data), `${product} opens with its key`, runs);
  }
}

const diff = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-one\n+two\n";
const mandate = {
  name: "kept", objective: "Survive a restart", requested_autonomy: "observe",
  scope: { search_query: "", topics: [], languages: ["rust"], min_stars: 1, max_repositories: 1, issues_per_repository: 5, stale_days: 30 },
  limits: { pr_budget: 0, cost_budget_cents_per_day: 0, per_owner_open_prs: 1, cooldown_after_close_days: 1 },
};

/** Save something in the products that need no GitHub for it. Returns how to find it again. */
async function save({ products }, ask, keys) {
  const saved = [];
  if (products.includes("trust-gate")) {
    const review = await ask("/api/products/trust-gate/review", {
      key: keys["trust-gate"], body: { repo: "acme/calc", ai_source: "test", diff },
    });
    check(review.status === 200 && review.body.id, "TrustGate review", review);
    saved.push(["trust-gate", `/runs/${review.body.id}`]);
  }
  if (products.includes("hive-core")) {
    const created = await ask("/api/products/hive-core/mandates", { key: keys["hive-core"], body: mandate });
    check(created.status === 200 && created.body.data?.id, "HiveCore mandate", created);
    saved.push(["hive-core", `/mandates/${created.body.data.id}`]);
  }
  return async () => {
    for (const [product, path] of saved) {
      const answer = await ask(`/api/products/${product}${path}`, { key: keys[product] });
      check(answer.status === 200, `${product} kept ${path.split("/")[1]}`, answer);
    }
  };
}

const containerOf = selection => `${prefix}-${selection.name.toLowerCase().replaceAll(" ", "-")}`;

async function run(selection) {
  const name = containerOf(selection);
  started.push(name);
  const value = selection.value ?? selection.products.join(",");
  const args = runArgs({ image, name, options: ["--volume", `${name}:/var/lib/patchhive`, "--env", `PATCHHIVE_PRODUCTS=${value}`] });
  let ask = client(name);
  docker(...args);
  await ready(name);

  const keys = { suite: await createKey(name, "suite") };
  // The suite's key is also HiveCore's. Every other product has its own.
  for (const product of selection.products) {
    keys[product] = product === "hive-core" ? keys.suite : await createKey(name, product);
  }
  await serves(selection, ask, keys);
  const kept = await save(selection, ask, keys);

  let starts = 1;
  const again = async how => {
    await ready(name);
    ask.moved();
    starts += 1;
    // Every product shares this database, so a missing start means the others lost data too.
    const events = await ask("/api/events", { key: keys.suite });
    check(events.body.filter?.(event => event.kind === "backend.started").length === starts, `history after ${how}`, events);
    await serves(selection, ask, keys).catch(error => { throw new Error(`after ${how}: ${error.message}`); });
    await kept().catch(error => { throw new Error(`after ${how}: ${error.message}`); });
  };
  docker("restart", name);
  await again("a restart");
  docker("kill", name);
  docker("start", name);
  await again("a kill");
  docker("rm", "--force", name);
  docker(...args);
  await again("an update");
}

let failed = 0;
try {
  // A few at a time: a small machine that starts fifteen at once fails on time, not on behavior.
  const queue = [...SELECTIONS];
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let selection = queue.shift(); selection; selection = queue.shift()) {
      try {
        await run(selection);
        console.log(`startup: ${selection.name} is good`);
      } catch (error) {
        failed += 1;
        console.error(`startup: ${selection.name} FAILED: ${error.message}`);
        console.error(logs(containerOf(selection)).split("\n").filter(line => /WARN|ERROR/.test(line)).slice(-20).join("\n"));
      }
    }
  }));
} finally {
  for (const name of started) {
    docker("rm", "--force", "--volumes", name);
    docker("volume", "rm", "--force", name);
  }
}
process.exitCode = failed ? 1 : 0;
