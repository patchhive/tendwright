import type { RunEvent } from "./hive-data";

/** The run as the deck knows it. Detail beyond this comes from GET /runs/:id. */
export function buildPayload(run: RunEvent) {
  return {
    run_id: run.id,
    product: run.product,
    subject: run.capability,
    status: run.status,
    duration_ms: run.durationMs,
    observed: run.ts,
    detail_source: "HiveCore product run-detail proxy (GET /products/:slug/runs/:id)",
  };
}
