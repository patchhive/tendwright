// The server's search over saved records, and where each record opens.
import { productAddress } from "@patchhivehq/ui/suite-products";

import { apiFetch } from "./http";
import { ALL } from "./work-states";

export interface Found {
  id: string;
  title: string;
  /** As it was saved. Empty when nothing was. */
  state: string;
  product: string | null;
  work_items: number | null;
  at: string;
}

interface FoundKind {
  items: Found[];
  total: number;
}

export const KINDS = [
  { id: "work_items", label: "Work items" },
  { id: "repositories", label: "Repositories" },
  { id: "runs", label: "Runs" },
  { id: "pull_requests", label: "Pull requests" },
  { id: "incidents", label: "Open incidents" },
] as const;
export type Kind = (typeof KINDS)[number]["id"];

export type Records = Record<Kind, FoundKind> & {
  /** Specialists whose runs could not be searched, and why. */
  silent: { product: string; problem: string }[];
};

/** The server takes no shorter search. */
export const SHORTEST = 2;

export async function searchRecords(query: string, signal: AbortSignal): Promise<Records> {
  const response = await apiFetch(`/api/products/hive-core/search?q=${encodeURIComponent(query)}`, { signal });
  const body = (await response.json().catch(() => null)) as { data?: Records; error?: { message?: string } } | null;
  if (!response.ok || !body?.data) throw new Error(body?.error?.message ?? `HiveCore returned HTTP ${response.status}.`);
  return body.data;
}

/** The page of one record. */
export function recordAddress(kind: Kind, found: Found): string {
  const id = encodeURIComponent(found.id);
  switch (kind) {
    case "work_items": return `/control/?work=${id}#ledger`;
    // A repository has no page of its own. Its work is in the ledger, its rule in Controls.
    case "repositories": return found.work_items ? `/control/?find=${id}#ledger` : "/control/#controls";
    case "runs": return `${productAddress(found.product ?? "")}?run=${id}`;
    case "pull_requests": return /^https:\/\//.test(found.id) ? found.id : "";
    case "incidents": return "/control/#incidents";
  }
}

const OUTCOMES: Record<string, string> = { merged: "merged", closed_unmerged: "closed without merging" };

/** A few words on where a record stands. An unknown state is never hidden. */
export function recordState(kind: Kind, found: Found): string {
  switch (kind) {
    case "work_items": return ALL.find((station) => (station.states as readonly string[]).includes(found.state))?.label.toLowerCase() ?? "unknown";
    case "repositories": return found.work_items ? `${found.work_items} work item${found.work_items === 1 ? "" : "s"}` : "no work items";
    case "pull_requests": return found.state ? OUTCOMES[found.state] ?? found.state.replaceAll("_", " ") : "no outcome yet";
    default: return found.state.replaceAll("_", " ");
  }
}

/** `acme/calc, pull request 12` says more than a whole address. */
export function recordTitle(kind: Kind, found: Found): string {
  const number = kind === "pull_requests" && /\/pull\/(\d+)/.exec(found.id)?.[1];
  return number ? `${found.title}, pull request ${number}` : found.title;
}
