import { describe, expect, it } from "vitest";
import { inOrder, type ConductorTickRecord } from "./mandates";

const tick = (id: string, state: string, created_at: string) => ({ id, trigger: "background", created_at, updated_at: created_at, lifecycle: { state } }) as unknown as ConductorTickRecord;

describe("conductor runs", () => {
  it("puts the running ones first and then the newest", () => {
    const ticks = [tick("old", "completed", "2027-01-01T01:00:00Z"), tick("running", "running", "2027-01-01T02:00:00Z"), tick("failed", "failed", "2027-01-01T04:00:00+01:00"), tick("new", "completed", "2027-01-01T03:30:00Z")];
    expect(inOrder(ticks).map(({ id }) => id)).toEqual(["running", "new", "failed", "old"]);
  });
});
