import { describe, expect, it } from "vitest";
import { aiCost, attemptCost, cameBack, collapse, entryLabel, type AiUse, type HistoryEntry } from "./work-history";

const entry = (kind: string, at = "2027-01-01T00:00:00Z"): HistoryEntry => ({ kind, at, detail: "", product: "signal-hive", run_id: null, url: null });
const use = (state: string, actual_cents: number | null): AiUse => ({ at: "", reserved_cents: 100, actual_cents, state });

describe("the history of a work item", () => {
  it("joins repeated reports, and keeps the newest date", () => {
    const list = collapse([entry("finding_ingested"), entry("finding_rediscovered", "a"), entry("finding_rediscovered", "b"), entry("claimed"), entry("finding_rediscovered", "c")]);
    expect(list.map(({ kind, times, at }) => [kind, times, at]).slice(1)).toEqual([["finding_rediscovered", 2, "b"], ["claimed", 1, "2027-01-01T00:00:00Z"], ["finding_rediscovered", 1, "c"]]);
  });

  it("says whether the problem came back after its outcome", () => {
    expect(cameBack([entry("finding_ingested"), entry("finding_rediscovered")])).toBeNull();
    expect(cameBack([entry("finding_rediscovered"), entry("outcome_observed")])).toBe(false);
    expect(cameBack([entry("outcome_observed"), entry("finding_rediscovered")])).toBe(true);
  });

  it("never counts an unknown cost as zero", () => {
    expect(aiCost([])).toBe("None reserved");
    expect(aiCost([use("committed", 30), use("expired", null)])).toBe("$0.30, 1 unknown");
    expect(aiCost([use("reserved", null)])).toBe("1 still running");
    expect(aiCost([use("released", 0)])).toBe("$0.00");
    expect([null, 0, 0.0001, 0.25].map(attemptCost)).toEqual(["unknown", "$0.00", "under $0.01", "$0.25"]);
  });

  it("shows an event that it has no words for", () => {
    expect(entryLabel("moon_landed")).toBe("Moon landed");
  });
});
