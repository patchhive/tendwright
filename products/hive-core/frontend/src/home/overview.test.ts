import { describe, expect, it } from "vitest";
import type { SuiteHome } from "@patchhivehq/ui/suite-home";
import { countRuns, countStatuses, countWaitingForYou, needsYou } from "./overview";

const counts = { running: 1, waiting: 0, started: 4, completed: 2, failed: 1, at_least: false };
const home = (change: Partial<SuiteHome> = {}): SuiteHome => ({
  observed_at: "2026-12-31T12:00:00Z",
  products: [
    { slug: "merge-keeper", enabled: true, status: "online", latency_ms: 4, counts },
    { slug: "trust-gate", enabled: true, status: "unconfigured", latency_ms: null, counts: null },
    { slug: "repo-reaper", enabled: true, status: "offline", latency_ms: null, counts: null },
    { slug: "dep-triage", enabled: false, status: "disabled", latency_ms: null, counts: null },
  ],
  runs: [],
  approvals: [],
  messages: [],
  pause: "",
  ...change,
});

describe("the front page's numbers", () => {
  it("says which products a sum leaves out", () => {
    expect(countRuns(home(), "running")).toEqual({ value: 1, note: "2 products not counted" });
  });

  it("is unknown, not zero, when nothing could be read", () => {
    const products = home().products.map((product) => ({ ...product, counts: null }));
    expect(countRuns(home({ products }), "completed").value).toBeNull();
    expect(countWaitingForYou(home({ approvals: null, messages: null })).value).toBeNull();
    expect(countWaitingForYou(home({ approvals: null })).note).toBe("approvals not counted");
  });

  it("marks a sum that can be higher", () => {
    const products = [{ ...home().products[0], counts: { ...counts, at_least: true } }];
    expect(countRuns(home({ products }), "started").value).toBe("4+");
  });

  it("never calls an unknown status healthy, and leaves out products that are off", () => {
    expect(countStatuses(home())).toEqual({ healthy: 1, degraded: 0, down: 1, unknown: 1 });
  });

  it("lists a product that is down and a run that failed today", () => {
    const now = Date.parse("2026-12-31T12:00:00Z");
    const run = { product: "merge-keeper", id: "7", lifecycle_status: "failed", title: "Check", summary: "", created_at: "2026-12-31T11:00:00Z" };
    const entries = needsYou(home({ runs: [run, { ...run, id: "6", created_at: "2026-12-29T11:00:00Z" }] }), now);
    expect(entries.map((entry) => entry.key)).toEqual(["down-repo-reaper", "run-merge-keeper-7"]);
    expect(entries[1].href).toBe("/apps/merge-keeper/?run=7");
  });
});
