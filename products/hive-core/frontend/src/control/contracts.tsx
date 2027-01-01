import { useState } from "react";
import { SearchField, EmptyNote, Panel, PanelHead, Row, State } from "@patchhivehq/ui";

import { fetchConformance } from "@/lib/conformance";
import { PRODUCTS } from "@/lib/hive-data";
import { slugForId } from "@/lib/product-slugs";
import { ProductMark, ReadNote, count, nameOf, useRead, words } from "./parts";

/** A grid of products and actions, so it shows who shares one. */
export function Capabilities() {
  const [query, setQuery] = useState("");
  const needle = query.trim().toLowerCase();
  const products = PRODUCTS.filter((product) => product.capabilities.length);
  const all = [...new Set(products.flatMap((product) => product.capabilities))].sort().map((name) => ({ name, by: products.filter((product) => product.capabilities.includes(name)) }));
  const shown = all.filter((item) => !needle || item.name.toLowerCase().includes(needle) || item.by.some((product) => product.name.toLowerCase().includes(needle)));
  const silent = PRODUCTS.filter((product) => product.capabilityState !== "observed");
  return (
    <Panel>
      <PanelHead note={`${shown.length} of ${all.length} shown`} title="What each product can be asked to do" />
      <SearchField label="Search an action or a product" onChange={setQuery} value={query} />
      {shown.length ? <div className="rows comb-after">{shown.map((item) => <div className="capability" key={item.name}><b>{item.name}</b><span>{item.by.map((product) => <span className="comb-pill" data-product={slugForId(product.id)} key={product.id}><ProductMark slug={slugForId(product.id)} />{product.name}</span>)}</span></div>)}</div> : <EmptyNote>{all.length ? "No action matches." : "No product offers an action right now."}</EmptyNote>}
      {silent.length ? <p className="comb-fine comb-after">Not read: {silent.map((product) => `${product.name} (${product.capabilityReason.replace(/\.$/, "")})`).join(", ")}.</p> : null}
    </Panel>
  );
}

export function Drift() {
  const read = useRead(fetchConformance, 30_000);
  const rows = read.data ?? [];
  const seen = rows.filter((row) => row.observed);
  const off = seen.filter((row) => row.findings.length);
  const serious = off.flatMap((row) => row.findings).filter((finding) => finding.severity === "critical").length;
  return (
    <Panel>
      <PanelHead note="What a product says it may do, next to what it offers" title={!read.data ? "Contract drift" : off.length ? `${count(off.length, "product")} ${off.length === 1 ? "offers" : "offer"} something else than promised` : "Every product keeps its promise"}>{serious ? <State tone="bad">{serious} critical</State> : null}</PanelHead>
      <ReadNote of="The contracts" read={read} />
      {read.data ? <>
        <p className="comb-fine">{seen.length} of {rows.length} products could be compared. A product that says it only reads, and then offers an action that writes, is a fault and not a detail.</p>
        {off.length ? <ul className="comb-evidence">{off.flatMap((row) => row.findings.map((finding, index) => <li data-product={row.productKey} key={`${row.productKey}-${index}`}><b>{row.productName}: {words(finding.kind)}</b> <State tone={finding.severity === "critical" ? "bad" : "warn"}>{finding.severity}</State><p>{finding.detail}</p><p className="comb-fine">Promised: {finding.declared}. Offers: {finding.advertised}.</p></li>))}</ul> : null}
        <div className="rows comb-after">{rows.filter((row) => !row.findings.length).map((row) => <Row data-product={row.productKey} detail={row.observed ? count(row.actionCount, "action") : "It did not answer, so nothing could be compared"} end={<State tone={row.observed ? "good" : "neutral"}>{row.observed ? "as promised" : "not compared"}</State>} key={row.productKey} mark={<ProductMark slug={row.productKey} />} title={nameOf(row.productKey)} />)}</div>
      </> : null}
    </Panel>
  );
}
