#!/usr/bin/env node
// Follow a mandate from discovery to the pull request's outcome in the built suite image,
// against a fake GitHub with real git repositories and a fake AI. Nothing leaves the machine.
//
//   scripts/release-test/mandate-loop.mjs <image> [<part of a scenario's name>]
//
// This is a baseline: `today` is what the suite does now, right or wrong. Where that is a
// known fault, `should` says what a fix must change and `issue` tracks it. A fix therefore
// fails here until its `today` is updated, which shows exactly what the fix changed.
import { isDeepStrictEqual } from "node:util";
import { createWorld } from "./loop-world.mjs";
import { SCENARIOS } from "./loop-scenarios.mjs";

/** Exact pull requests, target issues and outcomes, from GitHub's side and from the suite's. */
async function facts(world) {
  const [{ pulls }, items, { reservations }, attempts, events] = await Promise.all([
    world.github(), world.items(), world.hive("/pr-budgets"), world.attempts(), world.hive("/events"),
  ]);
  const about = item => `${item.proposal.identity.repository} ${item.proposal.identity.subject_ref}`;
  return {
    pulls: pulls.map(pull => `${pull.repo} closes #${pull.title.match(/closes #(\d+)/)?.[1]}, ${pull.merged ? "merged" : pull.state}`).sort(),
    work: items.map(item => `${about(item)}: ${item.lifecycle.outcome ?? item.lifecycle.state}`).sort(),
    attempts: attempts.map(attempt => `${attempt.repo} #${attempt.issue_number}: ${attempt.skip_reason ?? attempt.status}`).sort(),
    slots: reservations.map(reservation => reservation.lifecycle.state).sort(),
    outcomes: events.filter(event => event.event_kind === "outcome_observed").map(event => event.evidence.outcome),
  };
}

const [image, wanted = ""] = process.argv.slice(2);
if (!image) {
  console.error("usage: scripts/release-test/mandate-loop.mjs <image> [<part of a scenario's name>]");
  process.exit(2);
}

let failed = 0;
async function run({ name, issue, should, setup, act, today }, number) {
  const fault = should && `${issue ? `#${issue}` : "no issue yet"}: ${should}`;
  let world;
  try {
    world = await createWorld({ image, id: `patchhive-loop-${process.pid}-${number}`, ...setup });
    const acted = await act(world);
    const expected = typeof today === "function" ? today(acted) : today; // Some details are chance.
    const seen = await facts(world);
    if (!isDeepStrictEqual(seen, expected)) {
      throw new Error(`changed\n  recorded ${JSON.stringify(expected)}\n  now      ${JSON.stringify(seen)}`
        + (fault ? `\n  If this fixes ${fault}, update the scenario.` : ""));
    }
    const { missing } = await world.github();
    if (missing.length) throw new Error(`the fake GitHub has no answer for ${missing.join(", ")}`);
    console.log(`mandate loop: ${name} is ${fault ? `unchanged, and still wrong (${fault})` : "good"}`);
  } catch (error) {
    failed += 1;
    console.error(`mandate loop: ${name} FAILED: ${error.message}`);
  } finally {
    world?.stop();
  }
}

const queue = SCENARIOS.map((scenario, number) => [scenario, number]).filter(([{ name }]) => name.includes(wanted));
await Promise.all(Array.from({ length: 4 }, async () => {
  for (let next = queue.shift(); next; next = queue.shift()) await run(...next);
}));
process.exitCode = failed ? 1 : 0;
