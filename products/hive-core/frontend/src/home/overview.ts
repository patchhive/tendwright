// What the front page counts and lists, from the one answer that HiveCore gives it.
import { statusWord, type StatusWord } from "@patchhivehq/ui/sidebar";
import { productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";
import type { HomeProduct, HomeRun, SuiteHome } from "@patchhivehq/ui/suite-home";

export interface Count {
  /** Null when no product could be counted. */
  value: number | string | null;
  note: string | null;
}

const inUse = (home: SuiteHome) => home.products.filter((product) => product.enabled);
const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;
export const nameOf = (slug: string) => suiteProduct(slug)?.name ?? slug;

type Counted = "running" | "waiting" | "started" | "completed" | "failed";

/** The sum over every product that answered. Says so when some did not. */
export function countRuns(home: SuiteHome, key: Counted): Count {
  const products = inUse(home);
  const counts = products.flatMap((product) => (product.counts ? [product.counts] : []));
  const missing = products.length - counts.length;
  const note = missing ? `${plural(missing, "product")} not counted` : null;
  if (!counts.length) return { value: null, note: null };
  const total = counts.reduce((sum, count) => sum + count[key], 0);
  return { value: counts.some((count) => count.at_least) && total ? `${total}+` : total, note };
}

export function countWaitingForYou(home: SuiteHome): Count {
  if (!home.approvals && !home.messages) return { value: null, note: null };
  const note = !home.approvals ? "approvals not counted" : !home.messages ? "messages not counted" : null;
  return { value: (home.approvals?.length ?? 0) + (home.messages?.length ?? 0), note };
}

export function countStatuses(home: SuiteHome): Record<StatusWord, number> {
  const counts = { healthy: 0, degraded: 0, down: 0, unknown: 0 };
  for (const product of inUse(home)) counts[statusWord(product.status)] += 1;
  return counts;
}

export interface Entry {
  key: string;
  product: string;
  title: string;
  detail: string;
  at: string | null;
  href: string;
  state: string;
  tone: "bad" | "warn" | "good" | "run" | "neutral";
}

const RUN_TONES: Record<string, Entry["tone"]> = {
  completed: "good", failed: "bad", running: "run", queued: "neutral", standby: "neutral", held: "warn",
};

export function runEntry(run: HomeRun): Entry {
  return {
    key: `run-${run.product}-${run.id}`,
    product: run.product,
    title: run.title || run.summary || "A run without a title",
    detail: [nameOf(run.product), run.summary !== run.title && run.summary].filter(Boolean).join(" · "),
    at: run.created_at,
    href: `${productAddress(run.product)}?run=${encodeURIComponent(run.id)}`,
    state: run.lifecycle_status,
    tone: RUN_TONES[run.lifecycle_status] ?? "neutral",
  };
}

/** Approvals, messages, products that are down, and failed runs of the last day. */
export function needsYou(home: SuiteHome, now = Date.now()): Entry[] {
  const day = 86_400_000;
  return [
    ...(home.approvals ?? []).map((approval): Entry => ({
      key: approval.id, product: approval.product, title: approval.action,
      detail: [nameOf(approval.product), approval.repository].filter(Boolean).join(" · "),
      at: approval.created_at, href: "/control/#approvals", state: "needs approval", tone: "warn",
    })),
    ...(home.messages ?? []).map((message): Entry => ({
      key: message.id, product: message.product, title: `@${message.author} wrote on ${message.repository} #${message.number}`,
      detail: nameOf(message.product), at: message.received_at, href: "/control/#engagements", state: "needs an answer", tone: "warn",
    })),
    ...inUse(home).filter((product) => statusWord(product.status) === "down").map((product): Entry => ({
      key: `down-${product.slug}`, product: product.slug, title: `${nameOf(product.slug)} does not answer`,
      detail: "Its other pages may not work until it does", at: null, href: "/control/#registry", state: "down", tone: "bad",
    })),
    ...home.runs.filter((run) => run.lifecycle_status === "failed" && now - Date.parse(run.created_at) < day).map(runEntry),
  ];
}

/** Everything on the needs-you list, or null when part of it could not be read. */
export function unreadParts(home: SuiteHome): string[] {
  return [!home.approvals && "approvals", !home.messages && "maintainer messages"].filter((part): part is string => Boolean(part));
}

export function delay(product: HomeProduct): string {
  return product.latency_ms === null ? "no delay measured" : `answered in ${product.latency_ms} ms`;
}
