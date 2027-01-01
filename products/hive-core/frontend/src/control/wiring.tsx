// The dependency map: who asks whom, and what happens without an answer. What is declared here
// was read in the code. What really passed between two products is listed apart, as observed.
import { useState } from "react";
import { Honeycomb, HoneycombName, ProductIcon } from "@patchhivehq/ui/honeycomb";
import { EmptyNote, Panel, PanelHead, State, StatusDot } from "@patchhivehq/ui";
import { productWord } from "@patchhivehq/ui/sidebar";
import { HONEYCOMB_ROWS, suiteProduct } from "@patchhivehq/ui/suite-products";

import { DEPENDENCIES, type Dependency, type DependencyKind } from "@/lib/hive-extra";
import { fetchLiveBlastRadius, type WorkHandoffEdge } from "@/lib/work-ledger";
import { workStates } from "@/lib/work-states";
import { useShell } from "@/shell/shell";
import { age, count, nameOf, useRead } from "./parts";

const KINDS: Record<DependencyKind, string> = { authority: "Permission", gate: "Review gate", context: "Context", work: "Work" };
const NEEDS: Record<Dependency["need"], [string, string]> = { required: ["warn", "required when connected"], optional: ["neutral", "optional"], planned: ["neutral", "planned"] };

export const needs = (slug: string) => DEPENDENCIES.filter((edge) => edge.from === slug);
export const neededBy = (slug: string) => DEPENDENCIES.filter((edge) => edge.to === slug);

/** Availability right now, in words beside the dot. */
function Now({ slug }: { slug: string }) {
  const product = useShell().suite.products.find((item) => item.slug === slug && item.enabled);
  if (!product) return null;
  const word = productWord(product);
  return <span className="status-words"><StatusDot word={word} /><span aria-hidden="true">{word}</span></span>;
}

/** Every line names who asks and who answers, so the direction never has to be guessed. */
function Edges({ edges, other }: { edges: Dependency[]; other: "from" | "to" }) {
  return (
    <ul className="comb-evidence">{edges.map((edge) => {
      const [tone, label] = NEEDS[edge.need];
      const asks = `${edge.asks[0].toLowerCase()}${edge.asks.slice(1)}`;
      return (
        <li className="dependency" data-product={edge[other]} key={`${edge.from}-${edge.to}`}>
          <header><b>{nameOf(edge.from)} → {nameOf(edge.to)}</b><Now slug={edge[other]} /></header>
          <p className="dependency-marks"><span className="comb-pill" data-tone="neutral">{KINDS[edge.kind]}</span><State tone={tone}>{label}</State></p>
          <p>{nameOf(edge.from)} {asks}</p>
          {edge.need === "planned" ? <p className="comb-fine">Not built yet. {edge.standalone}</p> : <dl><div><dt>If {nameOf(edge.to)} does not answer</dt><dd>{edge.unavailable}</dd></div><div><dt>If it is not connected (standalone)</dt><dd>{edge.standalone}</dd></div></dl>}
        </li>
      );
    })}</ul>
  );
}

function Handoff({ edge }: { edge: WorkHandoffEdge }) {
  // The words of the work ledger. Every item is in one of them, so they add up.
  const facts = workStates(edge.by_state).map(([label, number]) => `${number} ${label.toLowerCase()}`).join(", ");
  return (
    <li>
      <b>{nameOf(edge.from_product)} → {nameOf(edge.to_product)}</b>
      <p>{count(edge.work_items, "work item")}: {facts}. Latest finding {age(edge.last_observed_at)}.</p>
      <p><a className="link" href={`/control/?find=${encodeURIComponent(edge.from_product)}#ledger`}>Open in the work ledger</a></p>
    </li>
  );
}

/** What depends on this product, what it depends on, and the work that was seen to pass. */
export function Reach({ slug }: { slug: string }) {
  const read = useRead((signal) => fetchLiveBlastRadius(slug, signal), 60_000);
  const dependents = neededBy(slug);
  const own = needs(slug);
  return (
    <div className="reach">
      <div><h4>Dependencies</h4>{own.length ? <Edges edges={own} other="to" /> : <p className="comb-fine">{nameOf(slug)} depends on no other product.</p>}</div>
      <div><h4>Dependents</h4>{dependents.length ? <Edges edges={dependents} other="from" /> : <p className="comb-fine">No other product depends on {nameOf(slug)}.</p>}</div>
      <div><h4>Observed handoffs</h4>
        {read.problem ? <p className="comb-fine">They could not be read. {read.problem}</p> : !read.data ? <p className="comb-fine">Reading…</p> : read.data.length ? <ul className="comb-evidence">{read.data.map((edge) => <Handoff edge={edge} key={`${edge.from_product}-${edge.to_product}`} />)}</ul> : <p className="comb-fine">None recorded. Only work in the ledger counts, so requests that two products make to each other directly are not listed here.</p>}
      </div>
    </div>
  );
}

export function Wiring({ slugs }: { slugs: string[] }) {
  const [chosen, setChosen] = useState("repo-reaper");
  const rows = HONEYCOMB_ROWS.map((row) => row.filter((slug) => slugs.includes(slug))).filter((row) => row.length);
  const slug = slugs.includes(chosen) ? chosen : slugs[0];
  if (!slug) return <EmptyNote>No specialist is switched on.</EmptyNote>;
  const built = (edges: Dependency[]) => edges.filter((edge) => edge.need !== "planned");
  const relation = (other: string) => {
    if (other === slug) return "self";
    const dependent = built(neededBy(slug)).some((edge) => edge.from === other);
    const dependency = built(needs(slug)).some((edge) => edge.to === other);
    return dependent && dependency ? "both" : dependent ? "waits" : dependency ? "needed" : "";
  };
  const TIES: Record<string, string> = { waits: `depends on ${nameOf(slug)}`, needed: `${nameOf(slug)} depends on it`, both: `it and ${nameOf(slug)} depend on each other` };
  return (
    <div className="comb-split wiring">
      <Panel>
        <PanelHead note="Select a product. Its dependencies and dependents stay lit." title="Dependency map" />
        <Honeycomb aria-label="Select a product" cell={(other) => {
          const product = suiteProduct(other);
          const tie = relation(other);
          return <button aria-label={`${product.name}${TIES[tie] ? `, ${TIES[tie]}` : ""}`} aria-pressed={other === slug} className="honeycomb-cell" data-product={other} data-tie={tie || "none"} key={other} onClick={() => setChosen(other)} type="button"><ProductIcon product={product} size={28} /><HoneycombName name={product.name} /></button>;
        }} role="group" rows={rows} />
        <p className="comb-fine comb-after">These are declared dependencies. In Tendwright all products are connected. “Standalone” is how one behaves when it runs on its own.</p>
      </Panel>
      <Panel data-product={slug}><div aria-live="polite"><PanelHead note={suiteProduct(slug).job} title={nameOf(slug)}><Now slug={slug} /></PanelHead></div><Reach key={slug} slug={slug} /></Panel>
    </div>
  );
}
