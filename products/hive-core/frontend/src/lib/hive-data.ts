export type Status = "ok" | "warn" | "crit" | "off" | "unknown";

export interface Product {
  id: string;
  name: string;
  tagline: string;
  frontend: string;
  api: string;
  status: Status;
  latencyMs: number | null;
  uptime: number | null; // 0-1 when observed
  probeState: "observed" | "failed" | "not_observed" | "not_applicable";
  probeReason: string;
  runs24h: number | null;
  /** Descriptive manifest tags; never dispatchable action ids. */
  declaredCapabilities: string[];
  /** Dispatchable action ids from an observed runtime capability response. */
  capabilities: string[];
  capabilityState: "observed" | "failed" | "not_observed" | "not_applicable";
  capabilityReason: string;
  /** Null when conformance evidence could not be observed. */
  contractDrift: number | null;
}

// Populated from the canonical registry and HiveCore's durable runtime snapshot.
// Keeping this mutable array preserves the deck's existing data flow without
// maintaining a second product inventory in browser code.
export const PRODUCTS: Product[] = [];


export interface RunEvent {
  id: string;
  product: string;
  capability: string;
  status: RunLifecycleStatus;
  /** Null when the product did not report a complete time interval. */
  durationMs: number | null;
  /** Human-relative age, rendered directly. */
  ts: string;
  /** ISO start, for windowing and sorting. Empty when the product gave none. */
  startedAt: string;
  slug: string;
  /** The state in words. A product's own word stands in for one that the suite does not know. */
  word: string;
  /** The product's own sentence about the run. */
  summary: string;
  /** Null when the run is not about one repository. */
  repository: string | null;
  /** What a failed run says about itself. Null when the product did not say. */
  errorCode: string | null;
  stage: string | null;
  /** For a request that HiveCore sent: the run that came of it, which its product lists itself. */
  madeRun: { slug: string; id: string } | null;
}

/** Some products give a run its own id as a title. That says nothing, so it gets a plain name. */
export function runTitle(run: { id: string; title: string; summary: string }, product: string): string {
  const title = run.title.trim();
  return title && !run.id.startsWith(title) ? title : title ? `${product} run` : run.summary || `${product} run`;
}

export type RunLifecycleStatus =
  | "standby"
  | "queued"
  | "running"
  | "completed"
  | "failed"
  | "cancelled"
  | "held"
  | "skipped"
  | "unknown";

export const RUNS: RunEvent[] = [];
