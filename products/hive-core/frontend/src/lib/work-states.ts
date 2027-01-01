// The states of a work item, in the words and the order of the work ledger.
import type { WorkHandoffEdge, WorkItem } from "./work-ledger";

/** The lifecycle of a work item. Exceptions are counted apart. */
export const STATIONS = [
  { id: "found", label: "Discovered", states: ["discovered"], note: "Not dispatched yet" },
  { id: "sending", label: "Dispatching", states: ["dispatching"], note: "Being sent to a product" },
  { id: "asking", label: "Awaiting approval", states: ["awaiting_approval"], note: "See Approvals" },
  { id: "reviewed", label: "In review", states: ["gated"], note: "Under review by TrustGate" },
  { id: "working", label: "In progress", states: ["dispatched"], note: "A specialist is working on it" },
  { id: "shipped", label: "Pull request open", states: ["shipped"], note: "Awaiting its maintainers" },
  { id: "done", label: "Completed", states: ["completed"], note: "Finished" },
] as const;
export const OFF = [
  { id: "stopped", label: "Blocked", states: ["blocked"] }, { id: "failed", label: "Failed", states: ["failed"] },
  { id: "dropped", label: "Abandoned", states: ["abandoned"] }, { id: "unknown", label: "Unknown", states: ["unknown"] },
] as const;
export const ALL = [...STATIONS, ...OFF];
export const TONES: Record<string, string> = { found: "neutral", sending: "run", asking: "warn", reviewed: "run", working: "run", shipped: "run", done: "good", stopped: "warn", failed: "bad", dropped: "neutral", unknown: "bad" };

export const stationOf = (item: Pick<WorkItem, "lifecycle">) => ALL.find((station) => (station.states as readonly string[]).includes(item.lifecycle.state)) ?? OFF[3];

/** The states that hold work, in these words. */
export const workStates = (counts: WorkHandoffEdge["by_state"]) => ALL.flatMap((station): [string, number][] => {
  const number = station.states.reduce((sum, state) => sum + (counts[state] ?? 0), 0);
  return number ? [[station.label, number]] : [];
});
