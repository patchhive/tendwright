// What the front page counts and lists, from the one answer that HiveCore gives it.
import { productWord, statusWord, type StatusWord } from "@patchhivehq/ui/sidebar";
import { inRepository } from "@patchhivehq/ui/repository-choice";
import { productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";
import { runTitle } from "@/lib/hive-data";
import { attentionOf, type HomeJob, type HomeProduct, type HomeRun, type RunCounts, type SuiteHome } from "@patchhivehq/ui/suite-home";

export interface Count {
  /** Null when no product could be counted. */
  value: number | string | null;
  note: string | null;
}

const inUse = (home: SuiteHome) => home.products.filter((product) => product.enabled);
const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;
export const nameOf = (slug: string) => suiteProduct(slug)?.name ?? slug;

type Counted = "waiting" | "started" | "completed" | "failed";
const DAY = 86_400_000;

function countListed(runs: HomeRun[], now: number): RunCounts {
  const today = runs.filter((run) => now - Date.parse(run.created_at) < DAY);
  const inState = (list: HomeRun[], ...states: string[]) => list.filter((run) => states.includes(run.lifecycle_status)).length;
  // A run that still goes on neither breaks a streak nor proves a recovery.
  const ended = today.filter((run) => ["completed", "failed"].includes(run.lifecycle_status)).sort((left, right) => Date.parse(right.created_at) - Date.parse(left.created_at));
  const success = ended.findIndex((run) => run.lifecycle_status === "completed");
  return {
    failed_in_a_row: success < 0 ? ended.length : success,
    running: inState(runs, "running"), waiting: inState(runs, "queued", "standby"), started: today.length,
    completed: inState(today, "completed"), failed: inState(today, "failed"), at_least: false,
  };
}

/** The same answer for one repository. HiveCore keeps only the newest runs of each product, so
    a number is marked as a minimum when a product has more runs than are listed here. */
export function onlyRepository(home: SuiteHome, repository: string, now = Date.now()): SuiteHome {
  if (!repository) return home;
  const mine = (thing: { repository: string | null }) => inRepository(thing.repository, repository);
  return {
    ...home,
    products: home.products.map((product) => {
      if (!product.counts) return product;
      const listed = home.runs.filter((run) => run.product === product.slug);
      const all = countListed(listed, now);
      const more = product.counts.at_least || product.counts.started > all.started || product.counts.waiting > all.waiting;
      return { ...product, counts: { ...countListed(listed.filter(mine), now), at_least: more } };
    }),
    runs: home.runs.filter(mine),
    working: home.working.filter(mine),
    approvals: home.approvals?.filter(mine) ?? null,
    messages: home.messages?.filter(mine) ?? null,
  };
}

/** Every repository that a run, a job, an approval or a message names. */
export const repositoriesOf = (home: SuiteHome) => [...home.runs, ...home.working, ...(home.approvals ?? []), ...(home.messages ?? [])].map(({ repository }) => repository);

/** The sum over every product that answered. Says so when some did not, and when a product
    lists only its newest runs, so that the real number can be higher. */
export function countRuns(home: SuiteHome, key: Counted): Count {
  const products = inUse(home);
  const counts = products.flatMap((product) => (product.counts ? [product.counts] : []));
  const missing = products.length - counts.length;
  if (!counts.length) return { value: null, note: null };
  const total = counts.reduce((sum, count) => sum + count[key], 0);
  const least = total > 0 && counts.some((count) => count.at_least);
  const note = [least && "at least", missing && `${plural(missing, "product")} not counted`].filter(Boolean).join(", ");
  return { value: least ? `${total}+` : total, note: note || null };
}

/** The same number as the badge in the sidebar and the length of the list. */
export function countAttention(home: SuiteHome): Count {
  const { total, words } = attentionOf(home);
  const unread = unreadParts(home);
  return { value: total, note: unread.length ? `${unread.join(" and ")} not counted` : words || null };
}

export function countStatuses(home: SuiteHome): Record<StatusWord, number> {
  const counts = { healthy: 0, degraded: 0, failing: 0, down: 0, unknown: 0 };
  for (const product of inUse(home)) counts[productWord(product)] += 1;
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
  /** The single runs behind one line, for a product that failed more than once. */
  runs?: Entry[];
  /** How many more there are than `runs` lists. */
  unlisted?: number;
}

const RUN_TONES: Record<string, Entry["tone"]> = {
  completed: "good", failed: "bad", running: "run", queued: "neutral", standby: "neutral", held: "warn",
};

/** A state that the suite has no word for keeps the product's own, such as "dispatched". */
const runWord = (run: HomeRun) => (run.lifecycle_status === "unknown" && run.status ? run.status.replaceAll("_", " ") : run.lifecycle_status);

export function runEntry(run: HomeRun): Entry {
  return {
    key: `run-${run.product}-${run.id}`,
    product: run.product,
    title: runTitle(run, nameOf(run.product)),
    detail: [nameOf(run.product), run.summary !== run.title && run.summary].filter(Boolean).join(" · "),
    at: run.created_at,
    href: `${productAddress(run.product)}?run=${encodeURIComponent(run.id)}`,
    state: runWord(run),
    tone: RUN_TONES[run.lifecycle_status] ?? "neutral",
  };
}

/** One line for a product with failed runs. Repeated failures stay together, each with its own record. */
function failedEntry(product: HomeProduct, runs: HomeRun[], now: number): Entry {
  const listed = runs.filter((run) => run.product === product.slug && run.lifecycle_status === "failed" && now - Date.parse(run.created_at) < DAY).map(runEntry);
  const failed = product.counts?.failed ?? listed.length;
  if (failed === 1 && listed.length === 1) return listed[0];
  const streak = product.counts?.failed_in_a_row ?? 0;
  const reasons = [...new Set(listed.map((run) => run.detail))];
  return {
    key: `failed-${product.slug}`, product: product.slug,
    title: `${nameOf(product.slug)}: ${plural(failed, "failed run")} in 24 hours`,
    detail: [streak > 1 && (streak === failed ? "No success in between" : `The last ${streak} in a row`), reasons.length === 1 && reasons[0].replace(`${nameOf(product.slug)} · `, "")].filter(Boolean).join(" · "),
    at: listed[0]?.at ?? null, href: "/control/#runs", state: "failed", tone: "bad", runs: listed, unlisted: failed - listed.length,
  };
}

/** Approvals, messages, products that are down, and products with failed runs in the last day. */
export function needsYou(home: SuiteHome, now = Date.now()): Entry[] {
  const { down = [], failed = [] } = attentionOf(home);
  return [
    ...(home.approvals ?? []).map((approval): Entry => ({
      key: approval.id, product: approval.product, // The title is never cut short, and what an approval may write to has to be readable.
      title: [approval.action, approval.repository].filter(Boolean).join(", "),
      detail: nameOf(approval.product),
      at: approval.created_at, href: "/control/#approvals", state: "awaiting approval", tone: "warn",
    })),
    ...(home.messages ?? []).map((message): Entry => ({
      key: message.id, product: message.product, title: `@${message.author} wrote on ${message.repository} #${message.number}`,
      detail: nameOf(message.product), at: message.received_at, href: "/control/#engagements", state: "awaiting reply", tone: "warn",
    })),
    ...down.map((product): Entry => ({
      key: `down-${product.slug}`, product: product.slug, title: `${nameOf(product.slug)} is not reachable`,
      detail: "See the dependency map for what this affects", at: null, href: "/control/#registry", state: "down", tone: "bad",
    })),
    ...failed.map((product) => failedEntry(product, home.runs, now)),
  ];
}

/** What runs at this moment, and has no saved run to show yet. */
export function jobEntries(home: SuiteHome): Entry[] {
  const listed = (job: HomeJob) => home.runs.some((run) => run.product === job.product && run.lifecycle_status === "running");
  return home.working.filter((job) => !listed(job)).map((job) => ({
    key: `job-${job.product}-${job.started_at}`, product: job.product, title: `${nameOf(job.product)} is working`,
    detail: job.repository ?? "", at: job.started_at, href: productAddress(job.product), state: "running", tone: "run",
  }));
}

/** Everything on the needs-you list, or null when part of it could not be read. */
export function unreadParts(home: SuiteHome): string[] {
  return [!home.approvals && "approvals", !home.messages && "maintainer messages"].filter((part): part is string => Boolean(part));
}

export function delay(product: HomeProduct): string {
  return product.latency_ms === null ? "no latency measured" : `answered in ${product.latency_ms} ms`;
}
