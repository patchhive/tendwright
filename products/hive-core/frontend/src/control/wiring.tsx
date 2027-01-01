// Who needs whom. The specialists do not call each other to work, so this is about what stops:
// a rule that cannot be checked, a review that is missing, a lesson that is not kept.
import { useState } from "react";
import { Honeycomb, HoneycombName, ProductIcon } from "@patchhivehq/ui/honeycomb";
import { EmptyNote, Panel, PanelHead, State } from "@patchhivehq/ui";
import { HONEYCOMB_ROWS, suiteProduct } from "@patchhivehq/ui/suite-products";

import { DEPENDENCIES, type EdgeKind, type SafetyEdge } from "@/lib/hive-extra";
import { fetchLiveBlastRadius } from "@/lib/work-ledger";
import { age, count, nameOf, useRead } from "./parts";

// The list of edges names products without their hyphens.
const SLUGS = Object.fromEntries(HONEYCOMB_ROWS.flat().map((slug) => [slug.replaceAll("-", ""), slug]));
const EDGES = DEPENDENCIES.map((edge) => ({ ...edge, from: SLUGS[edge.from] ?? edge.from, to: SLUGS[edge.to] ?? edge.to }));
const KINDS: Record<EdgeKind, string> = { authority: "asks for permission", gate: "asks for a review", context: "sends lessons", handoff: "hands work over" };

export const needs = (slug: string) => EDGES.filter((edge) => edge.from === slug);
export const neededBy = (slug: string) => EDGES.filter((edge) => edge.to === slug);

function Edges({ edges, side }: { edges: SafetyEdge[]; side: "from" | "to" }) {
  return <ul className="comb-evidence">{edges.map((edge) => <li key={`${edge.from}-${edge.to}`}><b>{nameOf(edge[side])}</b> <span className="comb-fine">{side === "from" ? `${KINDS[edge.kind]} here` : KINDS[edge.kind]}</span>{edge.live ? null : <> <State tone="neutral">planned</State></>}<p>{edge.live ? "Without it: " : "Not built yet. Then, without it: "}{edge.effect[0].toLowerCase()}{edge.effect.slice(1)}</p></li>)}</ul>;
}

/** What stops when this product is down, and the work it really passed on. */
export function Reach({ slug }: { slug: string }) {
  const read = useRead((signal) => fetchLiveBlastRadius(slug, signal), 60_000);
  const waiting = neededBy(slug);
  const own = needs(slug);
  return (
    <div className="reach">
      {waiting.length ? <div><h4>Would miss it</h4><Edges edges={waiting} side="from" /></div> : <p className="comb-fine">No other specialist depends on it.</p>}
      {own.length ? <div><h4>Needs</h4><Edges edges={own} side="to" /></div> : null}
      <div><h4>Work that really passed between them</h4>
        {read.problem ? <p className="comb-fine">It could not be read. {read.problem}</p> : !read.data ? <p className="comb-fine">Reading…</p> : read.data.length ? <ul className="comb-evidence">{read.data.map((edge) => <li key={`${edge.from_product}-${edge.to_product}`}><b>{nameOf(edge.from_product)} to {nameOf(edge.to_product)}</b><p>{count(edge.work_items, "piece", "pieces")} of work, {edge.active_work_items} still active. The last was {age(edge.last_observed_at)}.</p></li>)}</ul> : <p className="comb-fine">None yet.</p>}
      </div>
    </div>
  );
}

export function Wiring({ slugs }: { slugs: string[] }) {
  const [chosen, setChosen] = useState("repo-reaper");
  const rows = HONEYCOMB_ROWS.map((row) => row.filter((slug) => slugs.includes(slug))).filter((row) => row.length);
  const slug = slugs.includes(chosen) ? chosen : slugs[0];
  if (!slug) return <EmptyNote>No specialist is switched on.</EmptyNote>;
  const relation = (other: string) => (other === slug ? "self" : neededBy(slug).some((edge) => edge.from === other && edge.live) ? "waits" : needs(slug).some((edge) => edge.to === other && edge.live) ? "needed" : "");
  return (
    <div className="comb-split wiring">
      <Panel>
        <PanelHead note="Choose a cell. The ones that stay lit are tied to it." title="Who needs whom" />
        <Honeycomb aria-label="Choose a specialist" cell={(other) => {
          const product = suiteProduct(other);
          const tie = relation(other);
          return <button aria-label={`${product.name}${tie === "waits" ? `, needs ${nameOf(slug)}` : tie === "needed" ? `, ${nameOf(slug)} needs it` : ""}`} aria-pressed={other === slug} className="honeycomb-cell" data-product={other} data-tie={tie || "none"} key={other} onClick={() => setChosen(other)} type="button"><ProductIcon product={product} size={28} /><HoneycombName name={product.name} /></button>;
        }} role="group" rows={rows} />
      </Panel>
      <Panel data-product={slug}><PanelHead note={suiteProduct(slug).job} title={nameOf(slug)} /><Reach key={slug} slug={slug} /></Panel>
    </div>
  );
}
