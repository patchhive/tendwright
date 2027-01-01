// Every product: whether it answers, how fast, and what it offers.
import { useEffect, useRef, useState } from "react";
import { BookOpenCheck, EllipsisVertical, ExternalLink, Flame, KeyRound, Network, Waves } from "lucide-react";
import { Dialog, EmptyNote, Facts, PanelTabs, Panel, State, StatTiles } from "@patchhivehq/ui";
import { productAddress } from "@patchhivehq/ui/suite-products";

import { PRODUCTS, RUNS, type Product } from "@/lib/hive-data";
import { deriveIncidents } from "@/lib/hive-extra";
import type { LiveSuite } from "@/lib/live-sync";
import { useProbes } from "@/lib/probes";
import { slugForId } from "@/lib/product-slugs";
import { go, type Filter } from "@/shell/address";
import { Capabilities, Drift } from "./contracts";
import { RunbookDialog } from "./incidents";
import { Head, ProductMark, count } from "./parts";
import { Tokens } from "./tokens";
import { Reach, Wiring } from "./wiring";

const TONES: Record<string, [string, string]> = { ok: ["good", "healthy"], warn: ["warn", "degraded"], crit: ["bad", "down"], off: ["neutral", "switched off"], unknown: ["neutral", "unknown"] };
const passes = (product: Product, filter: Filter | "") => !filter || filter === "all" || product.status === filter;

/** One point for each check that got an answer, oldest first. */
function Latency({ samples }: { samples: number[] }) {
  const most = Math.max(...samples, 1);
  const points = samples.map((value, index) => `${(index / (samples.length - 1)) * 100},${28 - (value / most) * 24}`).join(" ");
  return <svg aria-hidden="true" className="latency" preserveAspectRatio="none" viewBox="0 0 100 30"><polyline fill="none" points={points} vectorEffect="non-scaling-stroke" /></svg>;
}

function Menu({ onPick, product }: { onPick: (what: "runbook" | "reach") => void; product: Product }) {
  const box = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const close = (event: Event) => {
      if (!box.current?.open || (event instanceof KeyboardEvent ? event.key !== "Escape" : box.current.contains(event.target as Node))) return;
      box.current.open = false;
      if (event instanceof KeyboardEvent) box.current.querySelector("summary")?.focus();
    };
    document.addEventListener("pointerdown", close);
    document.addEventListener("keydown", close);
    return () => { document.removeEventListener("pointerdown", close); document.removeEventListener("keydown", close); };
  }, []);
  const pick = (act: () => void) => () => { if (box.current) box.current.open = false; act(); };
  return (
    <details className="shell-menu" ref={box}>
      <summary aria-label={`More about ${product.name}`} className="comb-icon-button"><EllipsisVertical aria-hidden="true" size={17} /></summary>
      <div>
        <button onClick={pick(() => onPick("runbook"))} type="button"><BookOpenCheck aria-hidden="true" size={16} />Run its runbook</button>
        <button onClick={pick(() => onPick("reach"))} type="button"><Network aria-hidden="true" size={16} />Dependencies</button>
        <button onClick={pick(() => go("/control/#tokens"))} type="button"><KeyRound aria-hidden="true" size={16} />Service token</button>
        <button onClick={pick(() => go("/control/#incidents"))} type="button"><Flame aria-hidden="true" size={16} />Incidents</button>
        <button onClick={pick(() => go("/control/#heatmap"))} type="button"><Waves aria-hidden="true" size={16} />Activity by hour</button>
      </div>
    </details>
  );
}

function Card({ product, version }: { product: Product; version: number }) {
  const slug = slugForId(product.id);
  const probes = useProbes(slug, version);
  const [open, setOpen] = useState<"" | "runbook" | "reach">("");
  const [tone, word] = TONES[product.status] ?? TONES.unknown;
  const failing = deriveIncidents(RUNS, PRODUCTS).find((incident) => incident.productId === product.id && !incident.to);
  const measured = probes.observations ? `${(probes.uptime! * 100).toFixed(probes.uptime === 1 ? 0 : 1)}% of ${count(probes.observations, "check")}` : null;
  return (
    <article className="comb-panel fleet-card" data-product={slug}>
      <header><span className="comb-row-mark"><ProductMark slug={slug} /></span><div><h3>{product.name}</h3><p>{product.tagline}</p></div><Menu onPick={setOpen} product={product} /></header>
      <div className="fleet-state"><State tone={tone}>{word}</State>{failing && !failing.to ? <a className="comb-pill" data-tone="warn" href="/control/#incidents">{failing.failures === 1 ? "last run failed" : `${failing.failures} failed in a row`}</a> : null}{product.contractDrift ? <a className="comb-pill" data-tone="warn" href="/control/#drift">{count(product.contractDrift, "drift finding")}</a> : null}<a className="comb-button" data-small href={productAddress(slug)}><ExternalLink aria-hidden="true" size={14} />Open</a></div>
      {probes.state === "not_applicable" ? <p className="comb-fine">HiveCore serves this page, so there is no round trip to measure.</p> : <>
        {probes.samples.length > 1 ? <Latency samples={probes.samples} /> : <p className="comb-fine">{probes.loading ? "Reading health checks…" : probes.state === "failed" ? `Its health checks could not be read. ${probes.reason}` : "No health check has been recorded yet."}</p>}
        <Facts facts={[["Latency", probes.latest === null ? null : `${probes.latest} ms`], ["Median (p50)", probes.p50 === null ? null : `${probes.p50} ms`], ["p95", probes.p95 === null ? null : `${probes.p95} ms`], ["Uptime", measured], ["Runs in 24 hours", product.runs24h === null ? "Could not be read" : product.runs24h]]} />
      </>}
      <div className="fleet-actions">{product.capabilities.length ? <>{product.capabilities.slice(0, 4).map((capability) => <span className="comb-pill" key={capability}>{capability}</span>)}{product.capabilities.length > 4 ? <a className="comb-pill" href="/control/#capabilities">and {product.capabilities.length - 4} more</a> : null}</> : <span className="comb-fine">{product.capabilityState === "observed" ? "Offers no actions." : product.capabilityReason}</span>}</div>
      {open === "runbook" ? <RunbookDialog onClose={() => setOpen("")} slug={slug} /> : open ? <Dialog onClose={() => setOpen("")} title={`${product.name}: dependencies`}><Reach slug={slug} /></Dialog> : null}
    </article>
  );
}

const TABS = [["products", "Products", "registry"], ["wiring", "Dependency map", "wiring"], ["capabilities", "Capabilities", "capabilities"], ["drift", "Contract drift", "drift"], ["tokens", "Service tokens", "tokens"]] as const;

export function Fleet({ filter, live, tab }: { filter: Filter | ""; live: LiveSuite; tab: string }) {
  const used = PRODUCTS.filter((product) => product.status !== "off");
  const how = (status: Filter) => PRODUCTS.filter((product) => passes(product, status)).length;
  const well = PRODUCTS.filter((product) => product.status === "ok").length;
  const unknown = PRODUCTS.filter((product) => product.status === "unknown").length;
  const shown = PRODUCTS.filter((product) => passes(product, filter));
  const ill = PRODUCTS.filter((product) => passes(product, "crit") || passes(product, "warn"));
  const title = !live.version ? "Fleet" : ill.length ? `${ill.slice(0, 2).map((product) => product.name).join(" and ")}${ill.length > 2 ? ` and ${ill.length - 2} more` : ""} ${ill.length === 1 ? "needs" : "need"} attention` : unknown ? `${count(unknown, "product")} could not be checked` : `All ${count(used.length, "product")} ${used.length === 1 ? "is" : "are"} reachable`;
  const choose = (next: Filter) => () => go(filter === next || next === "all" ? "/control/#registry" : `/control/?filter=${next}#registry`);
  return (
    <>
      <Head label="Fleet" title={title}>Availability, latency and capabilities of each product. A reachable product can still have failing runs, so those are shown apart. Refreshes automatically.</Head>
      {live.error ? <p className="comb-notice" data-tone="bad" role="alert"><b>The fleet could not be read{live.version ? ". This is the last known state" : ""}.</b> {live.error}</p> : live.version ? null : <p className="comb-fine" role="status">Checking every product…</p>}
      <div className="section-tabs"><PanelTabs active={tab || "products"} label="Fleet" onChange={(id) => go(`/control/#${TABS.find((item) => item[0] === id)?.[2]}`)} tabs={TABS.map(([id, label]) => ({ id, label }))} /></div>
      {tab === "tokens" ? <Tokens /> : tab === "drift" ? <Drift /> : !live.version ? null : tab === "wiring" ? <Wiring slugs={PRODUCTS.map((product) => slugForId(product.id))} /> : tab === "capabilities" ? <Capabilities /> : <>
        <StatTiles tiles={[
          { label: "healthy", value: well, tone: well ? "good" : undefined, active: !filter || filter === "all", onClick: choose("all"), note: `of ${used.length}. Shows all` },
          { label: "degraded", value: how("warn"), tone: how("warn") ? "warn" : undefined, active: filter === "warn", onClick: choose("warn") },
          { label: "down", value: how("crit"), tone: how("crit") ? "bad" : undefined, active: filter === "crit", onClick: choose("crit") },
          { label: "unknown", value: unknown },
        ]} />
        {shown.length ? <div className="fleet">{shown.map((product) => <Card key={product.id} product={product} version={live.version} />)}</div> : <Panel><EmptyNote>No product is {filter === "warn" ? "degraded" : "down"}. <a href="/control/#registry">Show all of them</a></EmptyNote></Panel>}
      </>}
    </>
  );
}
