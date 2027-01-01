import { describe, expect, it } from "vitest";

import { inputProblem, toSend, withoutStep, type DraftStep } from "./compose";

const step = (key: number, from?: number): DraftStep => ({
  key, product: "signal-hive", action: `step-${key}`, raw: "",
  ...(from ? { targets: { from_step: from, path: "repos", field: "full_name", assign_to: "repo", max_targets: 5 } } : {}),
});

describe("putting a suite run together", () => {
  it("accepts no input or a JSON object, and nothing else", () => {
    expect(["", "{}", '{"repo":"a/b"}'].map(inputProblem)).toEqual(["", "", ""]);
    expect(["[1]", "null", "{"].every((raw) => inputProblem(raw) !== "")).toBe(true);
  });

  it("drops a reference to a removed step and renumbers references to later ones", () => {
    const left = withoutStep([step(1), step(2), step(3, 1), step(4, 2), step(5, 3)], 1);
    expect(left.map((item) => item.key)).toEqual([1, 3, 4, 5]);
    expect(left.map((item) => item.targets?.from_step)).toEqual([undefined, 1, undefined, 2]);
  });

  it("sends what was typed, and no input when nothing was", () => {
    expect(toSend([{ ...step(1), raw: '{"limit":3}' }, step(2)]).map((item) => item.payload)).toEqual([{ limit: 3 }, undefined]);
    expect(toSend([step(1)])[0]).not.toHaveProperty("key");
  });
});
