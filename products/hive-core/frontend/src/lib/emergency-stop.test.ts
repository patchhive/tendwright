import { describe, expect, it } from "vitest";

import { openPoints, operationWord, publicationWord, type EmergencyStop } from "./emergency-stop";

const operation = (state: string) => ({ run_id: "r", kind: "hunt", repository: "a/b", started_at: null, state }) as never;
const status = (change: Partial<EmergencyStop> = {}): EmergencyStop => ({
  on: true, stop: { id: "s", reason: "x", engaged_at: "2027-01-01T00:00:00Z", ended_at: null },
  products: [{ product: "repo-reaper", confirmed: true, problem: "", answered_at: null, operations: [] }],
  reading: [], reading_is_known: true, publications: [], ...change,
});

describe("what an emergency stop left open", () => {
  it("is nothing only when every product confirmed and nothing is left", () => {
    expect(openPoints(status())).toEqual([]);
  });

  it("counts a product that did not answer, and never calls it stopped", () => {
    const silent = { product: "trust-gate", confirmed: false, problem: "", answered_at: null, operations: null };
    expect(openPoints(status({ products: [silent] }))).toEqual(["1 product has not confirmed, so its state is unknown"]);
    expect(openPoints(status({ products: [silent, silent] }))[0]).toContain("2 products have not confirmed, so their state");
  });

  it("tells a publication that got through from one that did not", () => {
    const publication = (outcome: never) => ({ product: "repo-reaper", repository: "a/b", run_id: "r", started: true, outcome, pr_url: null });
    const publications = ["published", "unconfirmed", "new_word", "not_published"].map((outcome) => publication(outcome as never));
    expect(openPoints(status({ publications }))).toEqual(["2 publications may have reached GitHub", "1 pull request was published anyway"]);
    expect(publicationWord({ outcome: "new_word" as never })).toEqual(["bad", "unknown"]);
  });

  it("says what is being cancelled and what cannot be", () => {
    const products = [{ ...status().products[0], operations: ["stopping", "cannot_cancel", "cancelled", "ended"].map(operation) }];
    expect(openPoints(status({ products }))).toEqual(["1 operation is being cancelled", "1 operation cannot be cancelled"]);
    expect(operationWord("new_state")).toEqual(["bad", "unknown"]);
  });
});
