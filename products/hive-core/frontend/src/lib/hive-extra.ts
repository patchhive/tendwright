// Extended ops data: incidents, dependencies, SLOs, drift schemas, tokens.
import { PRODUCTS, type Product, type RunEvent } from "./hive-data";

export type IncidentSeverity = "warn" | "crit";
export interface Incident {
  id: string;
  productId: string;
  from: string; // ISO
  to: string | null; // null = ongoing
  severity: IncidentSeverity;
  /** How many runs failed in a row. */
  failures: number;
  summary: string;
  resolution?: string;
}

/**
 * Incidents, derived from the real run feed.
 *
 * These were a hand-written list of plausible-sounding outages — "CVE ingest worker
 * pool exhausted", "Upstream NVD feed 504" — anchored to page load so they always
 * looked recent. Against a mock deck that was set dressing. Against a live suite it
 * was a control plane asserting failures that never happened, in the one panel an
 * operator would trust during an actual incident.
 *
 * PatchHive has no incident *record*, so nothing here invents one. What it has is
 * run outcomes, and a run that failed is the only failure evidence the suite
 * actually holds. So an incident is a streak of failed runs for one product: it
 * opens at the first failure and closes at the first success after it. Anything
 * richer — root cause, contributing factors, resolution text — is not derivable
 * from a run summary and is therefore absent rather than guessed.
 *
 * Same rule as run-failure.ts: report what the run carries, synthesise nothing.
 */
const CRITICAL_STREAK = 3;

export function deriveIncidents(runs: RunEvent[], products: Product[]): Incident[] {
  const idByName = new Map(products.map((product) => [product.name, product.id]));

  // Seed rows carry no ISO timestamp and cannot be ordered, so they cannot
  // establish that a failure preceded a recovery. Excluded rather than assumed.
  const dated = runs
    // A dispatch that became a run is the same job, and the run belongs to the other product.
    .filter((run) => run.startedAt && !run.madeRun)
    .sort((a, b) => Date.parse(a.startedAt) - Date.parse(b.startedAt));

  const byProduct = new Map<string, RunEvent[]>();
  for (const run of dated) {
    const id = idByName.get(run.product) ?? run.product;
    const bucket = byProduct.get(id);
    if (bucket) bucket.push(run);
    else byProduct.set(id, [run]);
  }

  const incidents: Incident[] = [];

  for (const [productId, history] of byProduct) {
    let open: { from: string; failures: RunEvent[] } | null = null;

    for (const run of history) {
      if (run.status === "failed") {
        if (open) open.failures.push(run);
        else open = { from: run.startedAt, failures: [run] };
        continue;
      }
      // A run still in flight neither breaks a streak nor proves recovery.
      if (run.status !== "completed") continue;
      if (open) {
        incidents.push(close(productId, open, run.startedAt));
        open = null;
      }
    }

    if (open) incidents.push(close(productId, open, null));
  }

  return incidents.sort((a, b) => Date.parse(b.from) - Date.parse(a.from));
}

function close(
  productId: string,
  open: { from: string; failures: RunEvent[] },
  to: string | null,
): Incident {
  const count = open.failures.length;
  const capabilities = [...new Set(open.failures.map((run) => run.capability))];
  const subject =
    capabilities.length === 1 ? capabilities[0] : `${capabilities.length} capabilities`;

  return {
    id: `inc_${productId}_${Date.parse(open.from)}`,
    productId,
    from: open.from,
    to,
    // Severity is streak length, and nothing else. It is a statement about how
    // many runs failed, not a judgement about impact the deck cannot make.
    severity: count >= CRITICAL_STREAK ? "crit" : "warn",
    failures: count,
    summary:
      count === 1
        ? `${/\brun$/i.test(subject) ? subject : `${subject} run`} failed`
        : `${count} failed runs in a row, ${subject}`,
    // Recovery is observed, not explained. There is no resolution text because the
    // suite records none; a later success is the whole of what is known.
    resolution: to ? "The next successful run closed it" : undefined,
  };
}

/** So few recoveries are single observations. An average of them would promise too much. */
const ENOUGH_RECOVERIES = 5;

/** How long the incidents that ended took, and what may be said about it. */
export function recoveryWords(incidents: Incident[], words: (minutes: number) => string): string {
  const took = incidents.filter((incident) => incident.to).map((incident) => Math.round((Date.parse(incident.to as string) - Date.parse(incident.from)) / 60_000)).sort((left, right) => left - right);
  if (!took.length) return "";
  if (took.length === 1) return `One incident has ended. It took ${words(took[0])}, which is one observation and no estimate.`;
  if (took.length < ENOUGH_RECOVERIES) return `${took.length} incidents have ended, after ${words(took[0])} to ${words(took[took.length - 1])}. That is too few for an estimate.`;
  return `Median recovery time: ${words(took[Math.floor(took.length / 2)])}, from ${took.length} incidents.`;
}

// What one product needs from another. Each line was read in the code of the product that asks,
// and describes three cases: the other one answers, it is connected but does not answer, and it
// is not connected at all because the product runs on its own. They are declared facts. What
// really passed between two products comes from the work ledger.
export type DependencyKind = "authority" | "gate" | "context" | "work";

export interface Dependency {
  /** The product that asks. */
  from: string;
  /** The product that answers. */
  to: string;
  kind: DependencyKind;
  /** Required: without an answer `from` refuses to go on. Optional: it goes on with less. */
  need: "required" | "optional" | "planned";
  /** What `from` asks for, with `from` as the subject. */
  asks: string;
  /** Connected, but no answer. */
  unavailable: string;
  /** Not connected. */
  standalone: string;
}

const OWN_SETTINGS = "It publishes by its own settings.";

export const DEPENDENCIES: Dependency[] = [
  {
    from: "repo-reaper", to: "hive-core", kind: "authority", need: "required",
    asks: "Checks the repository policy and reserves a pull request slot before it publishes.",
    unavailable: "It fails closed. No pull request is opened.",
    standalone: "It uses its own repository policy and its own limit on open pull requests for each owner.",
  },
  {
    from: "repo-reaper", to: "trust-gate", kind: "gate", need: "required",
    asks: "Requests a risk review of the generated patch, and publishes only after a safe verdict.",
    unavailable: "It fails closed. The hunt is refused before any AI is used. If it stops during a hunt, no further patch is paid for and none is published.",
    standalone: "It reviews the patch with the same engine, built in, and the same safe verdict is required.",
  },
  {
    from: "repo-reaper", to: "repo-memory", kind: "context", need: "required",
    asks: "Reads lessons before it writes and reviews a patch, and submits rejected patches as lesson candidates.",
    unavailable: "It fails closed. The hunt is refused before any AI is used. If it stops during a hunt, no further patch is paid for and none is published.",
    standalone: "It works without lessons and can still publish.",
  },
  {
    from: "trust-gate", to: "repo-memory", kind: "context", need: "optional",
    asks: "Reads lessons for its verdicts, and submits lesson candidates.",
    unavailable: "Reviews still run, but every verdict is at least a warning. RepoReaper then publishes nothing.",
    standalone: "It reviews with its own rules only.",
  },
  {
    from: "merge-keeper", to: "trust-gate", kind: "context", need: "optional",
    asks: "Reads the risk verdict of the pull request.",
    unavailable: "The pull request is held with a warning.",
    standalone: "It decides without a risk verdict.",
  },
  {
    from: "merge-keeper", to: "review-bee", kind: "context", need: "optional",
    asks: "Reads which review comments are still open.",
    unavailable: "The pull request is held with a warning.",
    standalone: "It counts the review threads on GitHub itself.",
  },
  {
    from: "merge-keeper", to: "repo-memory", kind: "context", need: "optional",
    asks: "Reads lessons about the files that changed.",
    unavailable: "The pull request is held with a warning.",
    standalone: "It decides without lessons.",
  },
  {
    from: "release-sentry", to: "repo-memory", kind: "context", need: "optional",
    asks: "Reads lessons about the repository for its release checks.",
    unavailable: "That check counts as a warning, and the others still run.",
    standalone: "It checks the release without lessons.",
  },
  {
    from: "refactor-scout", to: "hive-core", kind: "authority", need: "required",
    asks: "Checks the repository policy before it scans.",
    unavailable: "It fails closed. The repository is not scanned.",
    standalone: "It uses its own repository policy.",
  },
  {
    from: "repo-memory", to: "trust-gate", kind: "context", need: "optional",
    asks: "Reads reviewed changes, to simulate a lesson against them.",
    unavailable: "A lesson cannot be simulated. Everything else works.",
    standalone: "A lesson cannot be simulated. Everything else works.",
  },
  {
    from: "hive-core", to: "signal-hive", kind: "work", need: "optional",
    asks: "Starts a search for each active mandate, and turns the findings into work.",
    unavailable: "Mandates find no new work. Work that is already in the ledger goes on.",
    standalone: "SignalHive still searches from its own page.",
  },
  {
    from: "hive-core", to: "repo-reaper", kind: "work", need: "optional",
    asks: "Dispatches approved work from the ledger.",
    unavailable: "Work for RepoReaper cannot be dispatched and stays in the ledger.",
    standalone: "RepoReaper still hunts from its own page.",
  },
  ...["merge-keeper", "review-bee", "trust-gate"].map((from): Dependency => ({
    from, to: "hive-core", kind: "authority", need: "planned",
    asks: "Will check the repository policy before it writes to GitHub.",
    unavailable: OWN_SETTINGS, standalone: OWN_SETTINGS,
  })),
];

/** Says for how many products the run feed is missing or incomplete, or "" when it is whole. */
export function runEvidenceGap(products: Pick<Product, "runs24h">[]): string {
  const missing = products.filter((product) => product.runs24h === null).length;
  if (!missing) return "";
  return `Runs of ${missing} of ${products.length} products are missing or incomplete here, so a failure there would not show.`;
}
