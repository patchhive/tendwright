// The live state of the emergency stop, product by product and operation by operation.
import { useState } from "react";
import { OctagonX } from "lucide-react";
import { Panel, PanelHead, Row, State } from "@patchhivehq/ui";

import { openPoints, operationWord, publicationWord, type EmergencyStop, type ProductStop, type StopPublication, type StoppedOperation } from "@/lib/emergency-stop";
import { EndDialog } from "@/shell/emergency";
import { useShell } from "@/shell/shell";
import { ProductMark, ReadNote, age, nameOf, when, type Read } from "./parts";

const KINDS: Record<string, string> = { hunt: "Hunt", dry_run: "Dry run", follow_up: "Follow-up", job: "Job" };

function Operation({ of, slug }: { of: StoppedOperation; slug: string }) {
  const [tone, label] = operationWord(of.state);
  const title = [KINDS[of.kind] ?? nameOf(of.kind), of.repository].filter(Boolean).join(" in ");
  return <Row detail={of.started_at ? `Started ${when(of.started_at)}` : "Start time unknown"} end={<State tone={tone}>{label}</State>} mark={<ProductMark slug={slug} />} title={`${nameOf(slug)}: ${title}`} />;
}

function Product({ of, on }: { of: ProductStop; on: boolean }) {
  const detail = of.confirmed
    ? on ? `Publishes nothing. ${of.operations?.length ? "Its operations are listed below." : "No operation was running."} Confirmed ${of.answered_at ? age(of.answered_at) : "at an unknown time"}` : "Confirmed that the stop is over"
    : `${of.problem || "It has not answered yet."} ${on ? "It may still be running and publishing. HiveCore asks again every 5 seconds." : "It may still be stopped. HiveCore asks again every minute."}`;
  return <Row detail={detail} end={<State tone={of.confirmed ? "good" : "bad"}>{of.confirmed ? "confirmed" : "unknown"}</State>} mark={<ProductMark slug={of.product} />} title={nameOf(of.product)} />;
}

function Publication({ of }: { of: StopPublication }) {
  const [tone, label] = publicationWord(of);
  const detail = of.outcome === "published" ? "This pull request is on GitHub. The stop came too late for it."
    : of.outcome === "not_published" ? of.started ? "It had started, but no pull request came of it." : "It was waiting, and the stop came first."
      : "It had started before the stop. Whether it reached GitHub is not known yet.";
  return <Row detail={detail} end={<State tone={tone}>{label}</State>} href={of.pr_url?.startsWith("https://") ? of.pr_url : undefined} mark={<ProductMark slug={of.product} />} title={`${nameOf(of.product)}: pull request in ${of.repository}`} />;
}

function Details({ status }: { status: EmergencyStop }) {
  const operations = status.products.flatMap((product) => (product.operations ?? []).map((operation) => ({ operation, slug: product.product })));
  const key = (slug: string, operation: StoppedOperation, index: number) => operation.run_id ?? `${slug}-${index}`;
  return (
    <div className="stop-lists">
      <section><h3>Products that can write to GitHub</h3><div className="rows">{status.products.map((product) => <Product key={product.product} of={product} on={status.on} />)}</div></section>
      {operations.length ? <section><h3>Operations</h3><div className="rows">{operations.map(({ operation, slug }, index) => <Operation key={key(slug, operation, index)} of={operation} slug={slug} />)}</div></section> : null}
      {status.publications.length ? <section><h3>Publications that were under way</h3><div className="rows">{status.publications.map((publication) => <Publication key={`${publication.run_id}-${publication.repository}-${publication.pr_url}`} of={publication} />)}</div></section> : null}
      {status.on ? <section><h3>Products that only read</h3>{status.reading.length ? <div className="rows">{status.reading.map((operation, index) => <Operation key={index} of={{ ...operation, kind: "job" }} slug={operation.kind} />)}</div> : <p className="comb-fine">{status.reading_is_known ? "None of them is running." : "They run as separate programs, so HiveCore cannot see whether they are running."} They never write to GitHub, and the stop leaves them alone.</p>}</section> : null}
    </div>
  );
}

export function EmergencyPanel({ onDone, read }: { onDone: () => void; read: Read<EmergencyStop> }) {
  const shell = useShell();
  const [ending, setEnding] = useState(false);
  const status = read.data;
  const stop = status?.stop;
  const open = status ? openPoints(status) : [];
  if (status?.on && stop) {
    return (
      <Panel data-alarm="">
        <PanelHead note={`Since ${when(stop.engaged_at)}. ${stop.reason}`} title="Emergency stop"><State tone="bad">on</State></PanelHead>
        <ReadNote of="The emergency stop" read={read} />
        <div className="comb-notice" data-tone={open.length ? "warn" : "good"} role="status">{open.length ? <><b>Not everything has stopped.</b><ul>{open.map((point) => <li key={point}>{point}</li>)}</ul></> : <><b>Every product confirmed the stop.</b> No operation that it can cancel is left.</>}</div>
        <Details status={status} />
        <div className="comb-after"><button className="comb-button" data-danger onClick={() => setEnding(true)} type="button">End the emergency stop</button></div>
        {ending ? <EndDialog id={stop.id} onClose={() => setEnding(false)} onDone={() => { setEnding(false); void read.refresh(); onDone(); }} open={open} /> : null}
      </Panel>
    );
  }
  const silent = status?.products.filter((product) => !product.confirmed) ?? [];
  return (
    <Panel>
      <PanelHead note="Cancels running operations where it can, and blocks publication to GitHub for the whole suite." title="Emergency stop">{status ? <State>off</State> : null}</PanelHead>
      <ReadNote of="The emergency stop" read={read} />
      {stop && silent.length ? <p className="comb-notice" data-tone="warn"><b>The stop is over, but {silent.map((product) => nameOf(product.product)).join(", ")} did not confirm that yet.</b> {silent.length === 1 ? "It" : "They"} may still refuse to publish.</p> : null}
      {status && stop ? <details className="comb-more-checks"><summary>The last one, {when(stop.engaged_at)} to {stop.ended_at ? when(stop.ended_at) : "an unknown time"}</summary><p className="comb-fine">{stop.reason}</p><Details status={status} /></details> : null}
      <div className="comb-after"><button className="comb-button" data-alarm onClick={shell.emergency} type="button"><OctagonX aria-hidden="true" size={16} />Emergency stop</button></div>
    </Panel>
  );
}
