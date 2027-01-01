import { describe, expect, it } from "vitest";
import { attentionOf, type SuiteHome } from "@patchhivehq/ui/suite-home";
import { countRuns, countAttention, countStatuses, jobEntries, needsYou, onlyRepository, repositoriesOf, runEntry } from "./overview";

const counts = { running: 1, waiting: 0, started: 4, completed: 2, failed: 1, failed_in_a_row: 1, at_least: false };
const home = (change: Partial<SuiteHome> = {}): SuiteHome => ({
  observed_at: "2026-12-31T12:00:00Z",
  products: [
    { slug: "merge-keeper", enabled: true, status: "online", latency_ms: 4, counts },
    { slug: "trust-gate", enabled: true, status: "unconfigured", latency_ms: null, counts: null },
    { slug: "repo-reaper", enabled: true, status: "offline", latency_ms: null, counts: null },
    { slug: "dep-triage", enabled: false, status: "disabled", latency_ms: null, counts: null },
  ],
  working: [],
  runs: [],
  approvals: [],
  messages: [],
  pause: "",
  emergency_stop: "",
  ...change,
});

describe("the front page's numbers", () => {
  it("says which products a sum leaves out", () => {
    expect(countRuns(home(), "completed")).toEqual({ value: 2, note: "2 products not counted" });
  });

  it("is unknown, not zero, when nothing could be read", () => {
    const products = home().products.map((product) => ({ ...product, counts: null }));
    expect(countRuns(home({ products }), "completed").value).toBeNull();
    expect(countAttention(home({ approvals: null, messages: null, products: products.slice(0, 2) })).value).toBeNull();
    expect(countAttention(home({ approvals: null })).note).toBe("approvals not counted");
  });

  it("marks a sum that can be higher", () => {
    const products = [{ ...home().products[0], counts: { ...counts, at_least: true } }];
    expect(countRuns(home({ products }), "started").value).toBe("4+");
  });

  it("never calls an unknown status healthy, and leaves out products that are off", () => {
    expect(countStatuses(home())).toEqual({ healthy: 1, degraded: 0, failing: 0, down: 1, unknown: 1 });
  });

  it("names the repository of an approval where nothing is cut short", () => {
    const approval = { id: "a", product: "repo-reaper", action: "Start a hunt", repository: "acme/calc", created_at: "2026-12-31T11:00:00Z" };
    expect(needsYou(home({ approvals: [approval] }))[0]).toMatchObject({ title: "Start a hunt, acme/calc", detail: "RepoReaper" });
  });

  it("lists a product that is down and a run that failed today", () => {
    const now = Date.parse("2026-12-31T12:00:00Z");
    const run = { product: "merge-keeper", id: "7", lifecycle_status: "failed", status: "failed", title: "Check", summary: "", repository: "acme/calc", created_at: "2026-12-31T11:00:00Z" };
    const entries = needsYou(home({ runs: [run, { ...run, id: "6", created_at: "2026-12-29T11:00:00Z" }] }), now);
    expect(entries.map((entry) => entry.key)).toEqual(["down-repo-reaper", "run-merge-keeper-7"]);
    expect(entries[1].href).toBe("/apps/merge-keeper/?run=7");
  });

  it("keeps to one repository, and says when it cannot see every run", () => {
    const now = Date.parse("2026-12-31T12:00:00Z");
    const run = { product: "merge-keeper", id: "7", lifecycle_status: "completed", status: "done", title: "Check", summary: "", repository: "Acme/Calc", created_at: "2026-12-31T11:00:00Z" };
    const whole = home({
      products: [{ ...home().products[0], counts: { ...counts, waiting: 0, started: 2, completed: 2, failed: 0 } }],
      runs: [run, { ...run, id: "6", repository: null }],
      approvals: [{ id: "a", product: "repo-reaper", action: "Open", repository: "acme/api", created_at: "" }],
    });
    const one = onlyRepository(whole, "acme/calc", now);
    expect(countRuns(one, "completed").value).toBe(1);
    expect(one.runs).toEqual([run]);
    expect(countAttention(one).value).toBe(0);
    expect(repositoriesOf(whole)).toEqual(["Acme/Calc", null, "acme/api"]);
    const older = onlyRepository({ ...whole, runs: [run] }, "acme/calc", now);
    expect(countRuns(older, "completed").value).toBe("1+");
  });

  it("lists a job until its run is listed as running", () => {
    const job = { product: "merge-keeper", repository: "acme/calc", started_at: "2026-12-31T11:59:00Z" };
    const run = { product: "merge-keeper", id: "7", lifecycle_status: "running", status: "running", title: "", summary: "", repository: null, created_at: "2026-12-31T11:59:00Z" };
    expect(jobEntries(home({ working: [job] })).map((entry) => entry.title)).toEqual(["MergeKeeper is working"]);
    expect(jobEntries(home({ working: [job], runs: [run] }))).toEqual([]);
  });

  it("counts the same things in the tile, the badge and the list, and keeps repeated failures together", () => {
    const now = Date.parse("2026-12-31T12:00:00Z");
    const run = { product: "merge-keeper", id: "1", lifecycle_status: "failed", status: "failed", title: "Check", summary: "GitHub refused the token", repository: null, created_at: "2026-12-31T11:00:00Z" };
    const suite = home({
      products: [{ ...home().products[0], counts: { ...counts, failed: 4, failed_in_a_row: 4 } }, home().products[2]],
      runs: [run, { ...run, id: "2" }],
      approvals: [{ id: "a", product: "repo-reaper", action: "Open", repository: "acme/api", created_at: "" }],
    });
    const entries = needsYou(suite, now);
    expect(entries).toHaveLength(3);
    expect(attentionOf(suite)).toMatchObject({ total: 3, words: "1 approval, 1 product down, 1 product with failed runs" });
    expect(countAttention(suite).value).toBe(3);
    expect(entries[2]).toMatchObject({ title: "MergeKeeper: 4 failed runs in 24 hours", detail: "No success in between · GitHub refused the token", unlisted: 2 });
    expect(entries[2].runs).toHaveLength(2);
    expect(countStatuses(suite).failing).toBe(1);
  });

  it("shows a product's own word for a state that the suite does not know", () => {
    const run = { product: "hive-core", id: "1", lifecycle_status: "unknown", status: "outcome_unknown", title: "RepoReaper: Hunt", summary: "", repository: null, created_at: "2026-12-31T11:00:00Z" };
    expect(runEntry(run).state).toBe("outcome unknown");
  });
});
