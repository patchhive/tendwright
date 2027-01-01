import { describe, expect, it } from "vitest";
import { recordAddress, recordState, recordTitle, type Found } from "./search";

const found = (fields: Partial<Found>): Found => ({ id: "a b", title: "acme/calc", state: "", product: "signal-hive", work_items: null, at: "", ...fields });

describe("a record that was found", () => {
  it("opens its own page", () => {
    expect(recordAddress("work_items", found({}))).toBe("/control/?work=a%20b#ledger");
    expect(recordAddress("runs", found({}))).toBe("/apps/signal-hive/?run=a%20b");
    expect(recordAddress("repositories", found({ id: "acme/calc", work_items: 2 }))).toBe("/control/?find=acme%2Fcalc#ledger");
    expect(recordAddress("repositories", found({ work_items: 0 }))).toBe("/control/#controls");
  });

  it("opens only a web address as a pull request", () => {
    expect(recordAddress("pull_requests", found({ id: "https://github.com/acme/calc/pull/12" }))).toContain("/pull/12");
    expect(recordAddress("pull_requests", found({ id: "javascript:alert(1)" }))).toBe("");
  });

  it("says where it stands, also when that is unknown", () => {
    expect(recordState("work_items", found({ state: "shipped" }))).toBe("pull request open");
    expect(recordState("work_items", found({ state: "moon" }))).toBe("unknown");
    expect(recordState("pull_requests", found({}))).toBe("no outcome yet");
    expect(recordTitle("pull_requests", found({ id: "https://github.com/acme/calc/pull/12" }))).toBe("acme/calc, pull request 12");
  });
});
