import { describe, expect, it } from "vitest";
import { runEvidenceGap } from "./hive-extra";

describe("runEvidenceGap", () => {
  it("is silent when every product reported, also when it reported no runs", () => {
    expect(runEvidenceGap([{ runs24h: 0 }, { runs24h: 4 }])).toBe("");
  });

  it("counts the products whose runs are not known", () => {
    expect(runEvidenceGap([{ runs24h: null }, { runs24h: 4 }])).toMatch(/^Runs of 1 of 2 products/);
  });
});
