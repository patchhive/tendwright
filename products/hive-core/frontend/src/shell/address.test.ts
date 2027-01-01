import { describe, expect, it } from "vitest";

import { readPlace } from "./address";

describe("the address of a section", () => {
  it.each([
    ["", "#approvals", "approvals", ""],
    ["", "#bootstrap", "setup", ""],
    ["", "#tokens", "registry", "tokens"],
    ["", "#heatmap", "runs", "volume"],
    ["", "#runbook-history", "incidents", "runbooks"],
    ["?run=abc-1", "", "runs", ""],
    ["?filter=crit", "", "registry", ""],
    ["?filter=crit", "#runs", "runs", ""],
    ["", "#nonsense", "approvals", ""],
  ])("%s%s opens %s %s", (search, hash, section, tab) => {
    expect(readPlace(search, hash)).toMatchObject({ section, tab, refused: [] });
  });

  it("says what it could not use, and uses the rest", () => {
    const place = readPlace("?run=../etc&filter=purple", "");
    expect(place).toMatchObject({ run: "", filter: "all" });
    expect(place.refused).toHaveLength(2);
    expect(readPlace("?work=../etc", "#ledger")).toMatchObject({ work: "", refused: [expect.any(String)] });
    expect(readPlace("?work=work_01-a", "#ledger")).toMatchObject({ work: "work_01-a", section: "ledger", refused: [] });
    expect(readPlace("?run=abc&filter=purple", "")).toMatchObject({ run: "abc", section: "runs" });
  });
});
