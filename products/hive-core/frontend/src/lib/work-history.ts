// What happened to one work item, from HiveCore's own records and from the products' runs.
import { apiFetch } from "./http";

export interface HistoryEntry {
  at: string;
  kind: string;
  detail: string;
  product: string | null;
  run_id: string | null;
  url: string | null;
}

export interface AiUse {
  at: string;
  reserved_cents: number;
  /** Null while it runs, and when nobody could find out. */
  actual_cents: number | null;
  state: string;
}

export interface Decision {
  kind: string;
  status: string;
  message: string;
  created_at: string;
  metadata?: { review_id?: string; recommendation?: string; risk_score?: number; lessons?: string[]; candidate_id?: string } | null;
}

export interface Attempt {
  id: string;
  issue_number: number | null;
  issue_title: string | null;
  status: string;
  skip_reason: string | null;
  error_msg: string | null;
  pr_url: string | null;
  confidence: number | null;
  cost_usd: number | null;
  started_at: string | null;
  finished_at: string | null;
  decisions: Decision[];
}

export interface WorkHistory {
  entries: HistoryEntry[];
  older_left_out: boolean;
  ai: AiUse[];
  runs: { product: string; run_id: string; problem: string; attempts: Attempt[] }[];
  runs_left_out: number;
}

export async function fetchWorkHistory(id: string, signal?: AbortSignal): Promise<WorkHistory> {
  const response = await apiFetch(`/api/products/hive-core/work-items/${encodeURIComponent(id)}/history`, { signal });
  const body = (await response.json().catch(() => null)) as { data?: WorkHistory; error?: { message?: string } } | null;
  if (!response.ok) throw new Error(body?.error?.message ?? `HiveCore returned HTTP ${response.status}.`);
  if (!body?.data) throw new Error("HiveCore returned no history.");
  return body.data;
}

const LABELS: Record<string, string> = {
  proposed: "Added to the ledger", rediscovered: "Added again",
  finding_ingested: "Finding received", finding_rediscovered: "Same finding received again",
  outcome_work_backfilled: "Added when its pull request was seen", outcome_work_rediscovered: "Pull request seen again",
  claimed: "Dispatch started", approval_requested: "Approval requested", dispatched: "Dispatched", blocked: "Blocked", failed: "Failed",
  approved_dispatch_settled: "Dispatch ended", approved_dispatch_persistence_uncertain: "Dispatch ended, but it could not be saved in full",
  dispatch_interrupted: "Dispatch interrupted", dispatch_never_known: "Nobody could find out how the dispatch ended",
  approval_granted: "Approved by an operator", approval_denied: "Denied by an operator",
  approval_revoked: "Approval withdrawn by an operator", approval_expired: "Approval expired",
  pull_request_opened: "Pull request opened", review: "Review on the pull request", comment: "Comment on the pull request", outcome_observed: "Outcome seen on GitHub",
  failguard_feedback_pending: "Lesson waits to be sent to FailGuard", failguard_feedback_submitted: "Lesson sent to FailGuard",
  failguard_feedback_failed: "Lesson could not be sent to FailGuard", failguard_feedback_not_configured: "No lesson sent, because RepoMemory is not connected",
};

/** An event without a name here still shows, in its own words. */
export const entryLabel = (kind: string) => LABELS[kind] ?? kind.replaceAll("_", " ").replace(/^./, (first) => first.toUpperCase());

/** Steps that only repeat the one before, such as a scan every night, become one with a count. */
export function collapse(entries: HistoryEntry[]): (HistoryEntry & { times: number })[] {
  const kept: (HistoryEntry & { times: number })[] = [];
  for (const entry of entries) {
    const last = kept.at(-1);
    if (last && entry.kind.endsWith("rediscovered") && last.kind === entry.kind && last.product === entry.product) kept[kept.length - 1] = { ...entry, times: last.times + 1 };
    else kept.push({ ...entry, times: 1 });
  }
  return kept;
}

/** Whether the problem was reported once more after its work had ended. Null when it has not ended. */
export function cameBack(entries: HistoryEntry[]): boolean | null {
  const end = entries.map((entry) => entry.kind).lastIndexOf("outcome_observed");
  return end < 0 ? null : entries.slice(end).some((entry) => entry.kind.endsWith("finding_rediscovered"));
}

const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;

/** A try that cost less than a cent was not free. */
export const attemptCost = (usd: number | null) => (usd === null ? "unknown" : usd > 0 && usd < 0.01 ? "under $0.01" : `$${usd.toFixed(2)}`);

/** The AI cost of every try together. What is not known is never counted as nothing. */
export function aiCost(uses: AiUse[]): string {
  if (!uses.length) return "None reserved";
  const known = uses.filter((use) => use.actual_cents !== null);
  const sum = known.reduce((total, use) => total + use.actual_cents!, 0);
  const running = uses.filter((use) => use.state === "reserved").length;
  const unknown = uses.length - known.length - running;
  return [known.length || !unknown && !running ? dollars(sum) : "", running && `${running} still running`, unknown && `${unknown} unknown`].filter(Boolean).join(", ");
}
