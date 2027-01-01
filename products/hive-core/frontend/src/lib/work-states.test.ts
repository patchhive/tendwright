import { expect, it } from "vitest";
import { workStates } from "./work-states";

it("keeps every handed over item in exactly one state", () => {
  const counts = { discovered: 2, dispatched: 1, completed: 5, failed: 1, unknown: 1 };
  const states = workStates(counts);
  expect(states).toEqual([["Discovered", 2], ["In progress", 1], ["Completed", 5], ["Failed", 1], ["Unknown", 1]]);
  expect(states.reduce((sum, [, number]) => sum + number, 0)).toBe(10);
});
