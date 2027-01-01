// Live suite status, applied onto the registry the deck already reads.
//
// Every panel imports PRODUCTS directly, so rather than threading props through
// fifteen components this patches the entries in place and bumps a version that
// DeckInner holds. DeckInner re-rendering re-renders the tree, and each panel reads
// the refreshed values on the way past.
//
// The tradeoff is deliberate: module mutation is impure, but the alternative is
// rewiring every component's data flow, and that churn is what broke the deck once
// already. Confined to this file, one direction, one writer.

import { useEffect, useState } from "react";

import { apiFetch } from "./http";
import { registerProductSlug, SLUG_BY_ID, TITLE_BY_SLUG } from "./product-slugs";
import {
  PRODUCTS,
  RUNS,
  runTitle,
  type RunEvent,
  type RunLifecycleStatus,
  type Status,
} from "./hive-data";
import { fetchConformance } from "./conformance";
import { fetchProbes, summarise } from "./probes";

interface ApiProduct {
  slug: string;
  title: string;
  role: string;
  enabled: boolean;
  status: string;
  frontend_url: string;
  api_url: string;
  actions: { id: string }[];
  health: {
    capabilities:
      | { state: "observed"; value: { action_count: number } }
      | { state: "failed" | "not_observed" | "not_applicable"; reason: string };
  };
}

interface ApiRegistryProduct {
  key: string;
  name: string;
  capabilities: string[];
}

/** Translate the typed runtime status without inventing health for unknown values. */
function toStatus(item: ApiProduct): Status {
  if (!item.enabled) return "off";
  switch (item.status) {
    case "online":
      return "ok";
    case "degraded":
      return "warn";
    case "offline":
      return "crit";
    case "unknown":
      return "unknown";
    default:
      return "unknown";
  }
}

interface ApiRunSummary {
  id: string;
  lifecycle_status: string;
  status: string;
  title: string;
  summary: string;
  created_at: string;
  updated_at: string;
  raw?: unknown;
}

/** The first of these fields that holds a text. */
function textIn(raw: unknown, ...names: string[]): string | null {
  const record = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  for (const name of names) {
    const value = record[name];
    if (typeof value === "string" && value.trim()) return value.trim();
  }
  return null;
}

/** The repository that a run is about, by the same rule as HiveCore's front page. */
export function repositoryIn(raw: unknown): string | null {
  const name = textIn(raw, "repo", "repository", "target_repo");
  return name && /^[^/\s]+\/[^/\s]+$/.test(name) ? name : null;
}

function madeRun(slug: string, raw: unknown): RunEvent["madeRun"] {
  const id = slug === "hive-core" ? textIn(raw, "made_run") : null;
  const target = textIn(raw, "product_slug");
  return id && target ? { slug: target, id } : null;
}

interface ApiProductRuns {
  key: string;
  runs:
    | { state: "observed"; value: ApiRunSummary[] }
    | { state: "failed" | "not_observed" | "not_applicable"; reason: string };
}

function toRunStatus(summary: ApiRunSummary): RunLifecycleStatus {
  switch (summary.lifecycle_status) {
    case "standby":
    case "queued":
    case "running":
    case "completed":
    case "failed":
    case "cancelled":
    case "held":
    case "skipped":
    case "unknown":
      return summary.lifecycle_status;
    default:
      return "unknown";
  }
}

/** Coarse relative age. The feed reads as a stream, so exact stamps are noise. */
function relativeAge(iso: string): string {
  const at = Date.parse(iso);
  if (Number.isNaN(at)) return "—";
  const seconds = Math.max(0, Math.round((Date.now() - at) / 1000));
  if (seconds < 60) return `${seconds}s ago`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours}h ago`;
  return `${Math.round(hours / 24)}d ago`;
}

/**
 * Duration is only real when a terminal run recorded both ends. Missing timestamps
 * stay null; a measured zero-length interval remains a real zero.
 */
function durationMs(summary: ApiRunSummary, status: RunLifecycleStatus): number | null {
  if (["standby", "queued", "running", "unknown"].includes(status)) return null;
  const start = Date.parse(summary.created_at);
  const end = Date.parse(summary.updated_at);
  if (Number.isNaN(start) || Number.isNaN(end) || end < start) return null;
  return end - start;
}

export interface LiveSuite {
  /** True once a poll has succeeded; false means the deck is showing seed values. */
  live: boolean;
  error: string;
  lastSyncedAt: Date | null;
  /** Bumped on every successful poll so consumers re-render. */
  version: number;
}

/**
 * Replace the run feed with the suite-wide index.
 *
 * One request to the backend's in-process aggregate rather than eleven calls from
 * the browser — the same shape as the auth-status aggregate, for the same reason.
 */
async function syncRuns(signal: AbortSignal): Promise<void> {
  const response = await apiFetch("/api/products/runs", { signal });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const rows = (await response.json()) as ApiProductRuns[];

  const collected: { summary: ApiRunSummary; product: string; slug: string }[] = [];
  const observedProducts = new Set<string>();
  for (const row of rows) {
    if (row.runs.state !== "observed") continue;
    const product = TITLE_BY_SLUG[row.key] ?? row.key;
    observedProducts.add(product);
    for (const summary of row.runs.value) collected.push({ summary, product, slug: row.key });
  }

  // Run ids are UUIDs, so they carry no ordering. Sort on the recorded start.
  collected.sort(
    (left, right) =>
      (Date.parse(right.summary.created_at) || 0) - (Date.parse(left.summary.created_at) || 0),
  );

  const events: RunEvent[] = collected.map(({ summary, product, slug }) => {
    const status = toRunStatus(summary);
    const failed = status === "failed";
    return {
      id: summary.id,
      product,
      // Products title runs with their subject (a repo, a PR); that is the most
      // useful label the contract actually carries.
      capability: runTitle(summary, product),
      status,
      durationMs: durationMs(summary, status),
      ts: relativeAge(summary.created_at),
      startedAt: summary.created_at,
      slug,
      word: status === "unknown" && summary.status ? summary.status.replaceAll("_", " ") : status,
      summary: summary.summary,
      repository: repositoryIn(summary.raw),
      errorCode: failed ? textIn(summary.raw, "error_code", "failure_code", "code") : null,
      stage: failed ? textIn(summary.raw, "failed_stage", "stage", "phase") : null,
      madeRun: madeRun(slug, summary.raw),
    };
  });
  RUNS.length = 0;
  RUNS.push(...events);

  // Per-product 24h counts come from the same index, so a product card can never
  // disagree with the suite total.
  const cutoff = Date.now() - 24 * 3_600_000;
  const recent = new Map<string, number>();
  for (const event of events) {
    if (event.madeRun) continue;
    const at = Date.parse(event.startedAt);
    if (Number.isNaN(at) || at < cutoff) continue;
    recent.set(event.product, (recent.get(event.product) ?? 0) + 1);
  }
  // A product whose observation failed this cycle must not retain a reassuring
  // count from the previous cycle. Stale evidence is unavailable evidence here.
  for (const product of PRODUCTS) product.runs24h = null;
  for (const product of PRODUCTS) {
    product.runs24h = observedProducts.has(product.name) ? (recent.get(product.name) ?? 0) : null;
  }
}

/** `fleet` also reads each product's probes and its contract, which only the Fleet page shows. */
export function useLiveSuite(pollMs: number, refreshKey: number, fleet: boolean): LiveSuite {
  const [state, setState] = useState<LiveSuite>({
    live: false,
    error: "",
    lastSyncedAt: null,
    version: 0,
  });

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();

    async function sync() {
      try {
        const [runtimeResponse, registryResponse] = await Promise.all([
          apiFetch("/api/products/runtime", { signal: controller.signal }),
          apiFetch("/api/products", { signal: controller.signal }),
        ]);
        if (!runtimeResponse.ok || !registryResponse.ok) {
          throw new Error(`HTTP ${runtimeResponse.status}/${registryResponse.status}`);
        }
        const rows = (await runtimeResponse.json()) as ApiProduct[];
        const registry = (await registryResponse.json()) as ApiRegistryProduct[];
        const registryByKey = new Map(registry.map((product) => [product.key, product]));
        if (cancelled) return;

        for (const row of rows) {
          const id = registerProductSlug(row.slug, row.title);
          let product = PRODUCTS.find((item) => item.id === id);
          if (!product) {
            product = {
              id,
              name: row.title,
              tagline: row.role,
              frontend: row.frontend_url,
              api: row.api_url,
              status: "unknown",
              latencyMs: null,
              uptime: null,
              probeState: row.slug === "hive-core" ? "not_applicable" : "not_observed",
              probeReason:
                row.slug === "hive-core"
                  ? "HiveCore has no network round trip to measure in-process."
                  : "Probe history has not been observed yet.",
              runs24h: null,
              declaredCapabilities: registryByKey.get(row.slug)?.capabilities ?? [],
              capabilities: [],
              capabilityState: "not_observed",
              capabilityReason: "Runtime capabilities have not been observed yet.",
              contractDrift: null,
            };
            PRODUCTS.push(product);
          }
          product.name = row.title;
          product.tagline = row.role;
          product.declaredCapabilities = registryByKey.get(row.slug)?.capabilities ?? [];
          product.status = toStatus(row);
          product.frontend = row.frontend_url;
          product.api = row.api_url;
          product.capabilityState = row.health.capabilities.state;
          product.capabilityReason =
            row.health.capabilities.state === "observed"
              ? row.actions.length === 0
                ? "The runtime capability response was observed and advertised no actions."
                : ""
              : row.health.capabilities.reason;
          product.capabilities =
            row.health.capabilities.state === "observed"
              ? row.actions.map((action) => action.id)
              : [];
        }

        if (fleet) await Promise.all(
          PRODUCTS.map(async (product) => {
            const slug = SLUG_BY_ID[product.id] ?? product.id;
            if (slug === "hive-core") {
              product.latencyMs = null;
              product.uptime = null;
              product.probeState = "not_applicable";
              product.probeReason = "HiveCore has no network round trip to measure in-process.";
              return;
            }
            try {
              const probes = summarise(await fetchProbes(slug, controller.signal));
              product.latencyMs = probes.latest;
              product.uptime = probes.uptime;
              product.probeState = "observed";
              product.probeReason =
                probes.observations === 0 ? "Probe history was observed and is empty." : "";
            } catch (cause) {
              if (cause instanceof DOMException && cause.name === "AbortError") throw cause;
              product.latencyMs = null;
              product.uptime = null;
              product.probeState = "failed";
              product.probeReason =
                cause instanceof Error ? cause.message : "Probe history could not be read.";
            }
          }),
        );

        await syncRuns(controller.signal);
        if (cancelled) return;

        // Drift badges on the product cards come from the same conformance check
        // the inspector runs, so a badge cannot claim drift the panel disagrees with.
        if (fleet) try {
          const conformance = await fetchConformance(controller.signal);
          if (cancelled) return;
          const byKey = new Map(conformance.map((row) => [row.productKey, row]));
          for (const product of PRODUCTS) {
            const slug = SLUG_BY_ID[product.id] ?? product.id;
            product.contractDrift = byKey.get(slug)?.findings.length ?? 0;
          }
        } catch (conformanceError) {
          if (conformanceError instanceof DOMException && conformanceError.name === "AbortError") {
            return;
          }
          // Conformance is supplementary; a failure here must not blank the deck.
          for (const product of PRODUCTS) product.contractDrift = null;
        }

        setState((current) => ({
          live: true,
          error: "",
          lastSyncedAt: new Date(),
          version: current.version + 1,
        }));
      } catch (cause) {
        if (cancelled || (cause instanceof DOMException && cause.name === "AbortError")) return;
        setState((current) => ({
          ...current,
          live: false,
          error:
            cause instanceof Error
              ? `Control plane unreachable (${cause.message}).`
              : "Control plane unreachable.",
        }));
      }
    }

    sync();
    const timer = setInterval(() => { if (!document.hidden) sync(); }, pollMs);
    return () => {
      cancelled = true;
      controller.abort();
      clearInterval(timer);
    };
  }, [fleet, pollMs, refreshKey]);

  return state;
}
