import { describe, expect, it } from "vitest";

import { approvalBadge, describeDispatch } from "./approvals";

describe("the result of an approved action", () => {
  it.each([
    ["dispatched", "dispatched", "ok"],
    ["dispatched", "refused", "warn"],
    ["dispatched", "failed", "crit"],
    ["dispatched", "uncertain", "warn"],
    ["persistence_uncertain", "persistence_uncertain", "warn"],
  ] as const)("%s with status %s is shown as %s", (outcome, status, tone) => {
    const shown = describeDispatch({ outcome, event: { status, error: "why" } });
    expect(shown.tone).toBe(tone);
    if (tone !== "ok") expect(shown.detail).toBe("why");
  });

  it.each([["accepted", "ok"], ["rejected", "crit"], ["uncertain", "warn"]])("a used approval that was %s is %s", (outcome, tone) => {
    const used = { state: "consumed" as const, claimed_at: "", consumed_at: "", event_id: "", outcome: { outcome } };
    expect(approvalBadge(used).tone).toBe(tone);
    expect(approvalBadge({ state: "pending", expires_at: "" })).toEqual({ label: "pending" });
  });
});
