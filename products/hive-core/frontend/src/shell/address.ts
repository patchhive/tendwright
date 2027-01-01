// Where someone is in HiveCore. The sections share one page, and each has its own address:
// /control/#approvals. The older addresses, ?run= and ?filter=, open what they always did.
import { useSyncExternalStore } from "react";

export const CONTROL = "/control/";
const MOVED = "hivecore:moved";

export type Filter = "all" | "warn" | "crit";
const FILTERS: string[] = ["all", "warn", "crit"];

/** Every part of the earlier single page, and where it lives now: section, then tab. */
const PLACES: Record<string, [string, string?]> = {
  "suite-runs": ["suite-runs"], approvals: ["approvals"], mandates: ["mandates"], ledger: ["ledger"],
  engagements: ["engagements"], controls: ["controls"], setup: ["setup"], bootstrap: ["setup"], audit: ["audit"],
  runs: ["runs"], heatmap: ["runs", "volume"],
  incidents: ["incidents"], "runbook-history": ["incidents", "runbooks"],
  registry: ["registry"], wiring: ["registry", "wiring"], "cap-search": ["registry", "capabilities"],
  capabilities: ["registry", "capabilities"], drift: ["registry", "drift"], tokens: ["registry", "tokens"],
};

export interface Place {
  section: string;
  /** The part of the section to open, or nothing for its first one. */
  tab: string;
  run: string;
  filter: Filter;
  /** What the work ledger should look for. */
  find: string;
  /** The work item to open. */
  work: string;
  /** What could not be used from the address, in words. */
  refused: string[];
}

export function readPlace(search: string, hash: string): Place {
  const params = new URLSearchParams(search);
  const refused: string[] = [];
  const run = params.get("run") ?? "";
  const filter = params.get("filter") ?? "all";
  const work = params.get("work") ?? "";
  const anId = /^[a-zA-Z0-9_-]{1,64}$/;
  const goodRun = anId.test(run);
  const goodWork = anId.test(work);
  const find = params.get("find") ?? "";
  const goodFind = /^[\w./#: -]{1,80}$/.test(find);
  const goodFilter = FILTERS.includes(filter);
  if (run && !goodRun) refused.push(`run=${run.slice(0, 40)} is not a run id`);
  if (work && !goodWork) refused.push(`work=${work.slice(0, 40)} is not the id of a work item`);
  if (find && !goodFind) refused.push("find has characters that no name has");
  if (!goodFilter) refused.push(`filter=${filter.slice(0, 40)} is not one of all, warn or crit`);
  const known = PLACES[hash.replace(/^#/, "")];
  const [section, tab = ""] = known ?? [params.has("filter") && !run ? "registry" : run ? "runs" : "approvals"];
  return { section, tab, run: goodRun ? run : "", filter: goodFilter ? (filter as Filter) : "all", find: goodFind ? find : "", work: goodWork ? work : "", refused };
}

/** Open an address. Another section of this page needs no reload. */
export function go(address: string): void {
  const url = new URL(address, window.location.href);
  const inside = window.location.pathname === CONTROL && url.pathname === CONTROL && url.origin === window.location.origin;
  if (!inside) return window.location.assign(address);
  if (url.href !== window.location.href) window.history.pushState(null, "", url);
  window.dispatchEvent(new Event(MOVED));
}

function subscribe(changed: () => void) {
  const names = [MOVED, "hashchange", "popstate"];
  names.forEach((name) => window.addEventListener(name, changed));
  return () => names.forEach((name) => window.removeEventListener(name, changed));
}

/** The query and hash of the page, kept up to date. */
export function useAddress(): string {
  return useSyncExternalStore(subscribe, () => `${window.location.search}${window.location.hash}`);
}

/** Links between the sections, also those in the sidebar, stay in this page. */
export function keepLinksInside(event: MouseEvent): void {
  if (event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  const link = (event.target as Element | null)?.closest?.("a");
  if (!link || link.target || !link.getAttribute("href")?.startsWith(CONTROL)) return;
  event.preventDefault();
  go(link.href);
}
