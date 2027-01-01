// Every piece of work that was found, and how far it came.
import { useMemo, useState } from "react";
import { Dialog, EmptyNote, Facts, MoreList, OutsideLink, Panel, PanelHead, Row, SearchField, State } from "@patchhivehq/ui";
import { inRepository } from "@patchhivehq/ui/repository-choice";

import { fetchFindingReceipts, fetchWorkItems, type FindingReceipt, type WorkItem, type WorkLifecycle, type WorkOrigin } from "@/lib/work-ledger";
import { Evidence, Head, ProductMark, ReadNote, age, count, nameOf, useRead, when, words } from "./parts";

/** The way a piece of work goes. Work that left the way is counted apart. */
const STATIONS = [
  { id: "found", label: "Found", states: ["discovered"], note: "Nothing was sent yet" },
  { id: "sending", label: "Being sent", states: ["dispatching"], note: "HiveCore hands it over" },
  { id: "asking", label: "Needs your yes", states: ["awaiting_approval"], note: "Waits under Approvals" },
  { id: "reviewed", label: "In review", states: ["gated"], note: "TrustGate looks at it" },
  { id: "working", label: "Being worked on", states: ["dispatched"], note: "A specialist has it" },
  { id: "shipped", label: "Pull request open", states: ["shipped"], note: "Waits for its maintainers" },
  { id: "done", label: "Done", states: ["completed"], note: "Settled" },
] as const;
const OFF = [
  { id: "stopped", label: "Blocked", states: ["blocked"] }, { id: "failed", label: "Failed", states: ["failed"] },
  { id: "dropped", label: "Given up", states: ["abandoned"] }, { id: "unknown", label: "Unknown", states: ["unknown"] },
] as const;
const ALL = [...STATIONS, ...OFF];
const TONES: Record<string, string> = { found: "neutral", sending: "run", asking: "warn", reviewed: "run", working: "run", shipped: "run", done: "good", stopped: "warn", failed: "bad", dropped: "neutral", unknown: "bad" };

export const stationOf = (item: Pick<WorkItem, "lifecycle">) => ALL.find((station) => (station.states as readonly string[]).includes(item.lifecycle.state)) ?? OFF[3];

function originOf(origin: WorkOrigin): string {
  switch (origin.origin) {
    case "operator": return "Added by hand";
    case "product_run": return `${nameOf(origin.product_slug)}, run ${origin.run_id}`;
    case "suite_run": return `Suite run ${origin.run_id}`;
    case "conductor_tick": return `Conductor, tick ${origin.tick_id}`;
  }
}

/** One sentence on where the work stands. */
export function standing(life: WorkLifecycle): string {
  switch (life.state) {
    case "discovered": return `Found ${age(life.discovered_at)}`;
    case "dispatching": return `On its way since ${when(life.started_at)}`;
    case "awaiting_approval": return `Asked you ${age(life.requested_at)}`;
    case "gated": return `${nameOf(life.gate_product)} said ${life.recommendation || "nothing yet"}, ${age(life.gated_at)}`;
    case "dispatched": return `Handed over ${age(life.dispatched_at)}${life.receiving_run_id ? "" : ", and has no run yet"}`;
    case "shipped": return `Opened ${age(life.shipped_at)}`;
    case "completed": return `${words(life.outcome)}, ${age(life.completed_at)}`;
    case "blocked": case "failed": return `${life.reason}${life.retryable ? life.next_attempt_at ? ` Tries again ${when(life.next_attempt_at)}.` : " It may be tried again." : ""}`;
    case "abandoned": return life.reason;
    case "unknown": return `HiveCore does not know the state “${life.raw_state}”`;
  }
}

function Work({ item, onClose, receipts }: { item: WorkItem; onClose: () => void; receipts: FindingReceipt[] }) {
  const { identity, proposed_dispatch: next, rationale, origin, mandate_id: mandate } = item.proposal;
  const station = stationOf(item);
  const life = item.lifecycle;
  return (
    <Dialog onClose={onClose} title={`${identity.repository}, ${identity.subject_ref}`}>
      <div><State tone={TONES[station.id]}>{station.label}</State></div>
      <p>{rationale}</p>
      <p className="comb-fine">{standing(life)}</p>
      <div className="comb-actions">
        {life.state === "shipped" ? <OutsideLink href={life.pr_url}>Open the pull request</OutsideLink> : null}
        {life.state === "awaiting_approval" ? <a className="comb-button" data-small href="/control/#approvals" onClick={onClose}>Open approvals</a> : null}
        {life.state === "dispatched" && life.receiving_run_id ? <a className="comb-button" data-small href={`/apps/${next.product_slug}/?run=${encodeURIComponent(life.receiving_run_id)}`}>Open the run</a> : null}
        {origin.origin === "product_run" ? <a className="comb-button" data-small href={`/apps/${origin.product_slug}/?run=${encodeURIComponent(origin.run_id)}`}>Open the run that found it</a> : null}
      </div>
      <Facts facts={[["Kind", words(identity.kind)], ["Goes to", `${nameOf(next.product_slug)}, ${words(next.action_id)}`], ["Comes from", originOf(origin)], ["Mandate", mandate ?? "None"], ["Attempts", item.attempts], ["Findings behind it", receipts.length]]} />
      {receipts.length ? <ul className="comb-evidence">{receipts.slice(0, 12).map((receipt) => <li key={receipt.finding_fingerprint}><b>{nameOf(receipt.finding.source.product_slug)}</b>, {when(receipt.ingested_at)}<p>{receipt.finding.rationale}</p></li>)}</ul> : <p className="comb-fine">No specialist's finding is attached to it.</p>}
      <Evidence value={{ proposal: item.proposal, lifecycle: life, finding_receipts: receipts }} />
      <p className="comb-fine comb-path">Work {item.id}, fingerprint {item.fingerprint.slice(0, 20)}</p>
    </Dialog>
  );
}

const readLedger = async (signal: AbortSignal) => {
  const [items, receipts] = await Promise.all([fetchWorkItems(signal), fetchFindingReceipts(signal)]);
  return { items, receipts };
};

export function Ledger({ repository }: { repository: string }) {
  const read = useRead(readLedger);
  const [at, setAt] = useState("");
  const [query, setQuery] = useState("");
  const [shown, setShown] = useState("");
  const items = useMemo(() => (read.data?.items ?? []).filter((item) => inRepository(item.proposal.identity.repository, repository)), [read.data, repository]);
  const receipts = useMemo(() => {
    const grouped = new Map<string, FindingReceipt[]>();
    for (const receipt of read.data?.receipts ?? []) grouped.set(receipt.work_item_id, [...(grouped.get(receipt.work_item_id) ?? []), receipt]);
    return grouped;
  }, [read.data]);
  const number = (id: string) => items.filter((item) => stationOf(item).id === id).length;
  const needle = query.trim().toLowerCase();
  const visible = items.filter((item) => (!at || stationOf(item).id === at) && (!needle || JSON.stringify([item.proposal.identity, item.proposal.rationale, item.proposal.proposed_dispatch.product_slug]).toLowerCase().includes(needle)));
  const moving = ["sending", "asking", "reviewed", "working", "shipped"].reduce((sum, id) => sum + number(id), 0);
  const stuck = number("stopped") + number("failed") + number("unknown");
  const title = !read.data ? "Work ledger" : stuck ? `${count(stuck, "piece", "pieces")} of work ${stuck === 1 ? "is" : "are"} stuck` : moving ? `${count(moving, "piece", "pieces")} of work on the way` : items.length ? "Nothing is on the way right now" : "No work has been found yet";
  const selected = items.find((item) => item.id === shown);
  const choose = (id: string) => setAt(at === id ? "" : id);
  return (
    <>
      <Head label="Work ledger" title={title}>The same problem is one piece of work, however many specialists find it.</Head>
      <ReadNote of="The work ledger" read={read} />
      {read.data ? <>
        <Panel>
          <PanelHead note="Choose a stop to see only the work there" title="The way from a finding to a fix" />
          <ol className="track">{STATIONS.map((station) => { const here = number(station.id); return <li data-tone={here ? TONES[station.id] : "neutral"} key={station.id}><button aria-pressed={at === station.id} onClick={() => choose(station.id)} type="button"><b>{here}</b><span>{station.label}</span><small>{station.note}</small></button></li>; })}</ol>
          <div className="track-off"><span>Left the way:</span>{OFF.map((station) => { const here = number(station.id); return <button aria-pressed={at === station.id} className="comb-button" data-small data-tone={here ? TONES[station.id] : "neutral"} key={station.id} onClick={() => choose(station.id)} type="button"><span className="comb-tone" />{station.label} {here}</button>; })}</div>
        </Panel>
        <Panel>
          <PanelHead note={`${visible.length} of ${items.length} shown, from ${count(read.data.receipts.length, "finding")}`} title={at ? ALL.find(({ id }) => id === at)!.label : "All work"}><SearchField label="Search the work" onChange={setQuery} value={query} /></PanelHead>
          {items.length ? <MoreList empty="No work matches." first={8} items={visible} noun="pieces" renderItem={(item: WorkItem) => {
            const station = stationOf(item);
            return <Row data-product={item.proposal.proposed_dispatch.product_slug} detail={<>{item.proposal.rationale}<br />{standing(item.lifecycle)}</>} end={<State tone={TONES[station.id]}>{station.label}</State>} key={item.id} mark={<ProductMark slug={item.proposal.proposed_dispatch.product_slug} />} onClick={() => setShown(item.id)} title={`${item.proposal.identity.repository}, ${item.proposal.identity.subject_ref}`} />;
          }} resetKey={`${at}|${needle}|${repository}`} /> : <EmptyNote>{repository ? `No work about ${repository}.` : <><span>Work starts with a mandate, or with a specialist that finds a real problem in a real repository.</span><a className="comb-button" data-small href="/control/#mandates">Open mandates</a></>}</EmptyNote>}
        </Panel>
      </> : null}
      {selected ? <Work item={selected} onClose={() => setShown("")} receipts={receipts.get(selected.id) ?? []} /> : null}
    </>
  );
}
