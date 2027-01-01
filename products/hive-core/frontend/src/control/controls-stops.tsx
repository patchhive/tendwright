import { useState } from "react";
import { OctagonPause, Play } from "lucide-react";
import { Facts, Panel, PanelHead, Row, State } from "@patchhivehq/ui";
import { SUITE_PRODUCTS } from "@patchhivehq/ui/suite-products";

import type { GovernanceStatus, KernelEvidence, PauseRecord, PauseTarget, ResourcePolicy } from "@/lib/control-plane";
import { fetchMandates } from "@/lib/mandates";
import { PauseDialog, resumeWork, targetName } from "@/shell/pause";
import { ReadNote, useRead, when, words, type Read } from "./parts";

/** A state that HiveCore does not know counts as a pause, because nothing starts then either. */
export const pausesOf = (governance: GovernanceStatus | null): PauseRecord[] => (governance?.pauses ?? []).filter((record) => record.lifecycle.state !== "running");

const TOPOLOGY = { unified_in_process: "One program, all inside Tendwright", gateway_compatibility: "Separate programs behind one address", unknown: null };
const SCOPES = [["suite", "Everything"], ["product", "One specialist"], ["repository", "One repository"], ["mandate", "One mandate"]] as const;

function Stop({ onDone, paused }: { onDone: () => void; paused: PauseRecord[] }) {
  const [scope, setScope] = useState<PauseTarget["scope"]>("suite");
  const [which, setWhich] = useState("");
  const [target, setTarget] = useState<PauseTarget | null>(null);
  const mandates = useRead(fetchMandates, 60_000);
  const choices = scope === "product" ? SUITE_PRODUCTS.filter((product) => product.slug !== "hive-core").map((product) => [product.slug, product.name]) : (mandates.data ?? []).filter((mandate) => mandate.lifecycle.state === "active").map((mandate) => [mandate.id, mandate.config.name]);
  const name = which.trim().toLowerCase();
  const ready = scope === "suite" ? !paused.some((record) => record.target.scope === "suite") : scope === "repository" ? /^[\w.-]+\/[\w.-]+$/.test(name) : Boolean(which);
  const chosen = (): PauseTarget => (scope === "suite" ? { scope } : scope === "product" ? { scope, product_slug: which } : scope === "mandate" ? { scope, mandate_id: which } : { scope, repository: name });
  return (
    <form className="comb-controls" onSubmit={(event) => { event.preventDefault(); if (ready) setTarget(chosen()); }}>
      <label className="comb-field"><span>Pause</span><select className="comb-input" onChange={(event) => { setScope(event.target.value as PauseTarget["scope"]); setWhich(""); }} value={scope}>{SCOPES.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>
      {scope === "suite" ? null : <label className="comb-field"><span>Which one?</span>{scope === "repository" ? <input className="comb-input" onChange={(event) => setWhich(event.target.value)} placeholder="owner/repository" value={which} /> : <select className="comb-input" onChange={(event) => setWhich(event.target.value)} value={which}><option value="">{choices.length ? "Choose one" : "There is none"}</option>{choices.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>}</label>}
      <button className="comb-button" data-danger disabled={!ready} type="submit"><OctagonPause aria-hidden="true" size={16} />Pause it</button>
      {target ? <PauseDialog onClose={() => setTarget(null)} onDone={() => { setTarget(null); setWhich(""); onDone(); }} target={target} /> : null}
    </form>
  );
}

/** Null when it was not observed, so a missing reading never looks like a good one. */
function Seen<T>({ failed = "Could not be read", of, text }: { failed?: string; of: KernelEvidence<T>; text: (value: T) => string }) {
  return of.state === "observed" ? <>{text(of.value)}</> : <span className="comb-fine">{of.state === "not_applicable" ? "Does not apply" : of.state === "failed" ? failed : "Not known yet"}. {of.reason.replace(/ smoke_[\w-]+/g, "")}</span>;
}

export function Authority({ governance, onDone }: { governance: Read<GovernanceStatus>; onDone: () => void }) {
  const data = governance.data;
  const stopped = pausesOf(data);
  return (
    <>
      <Panel>
        <PanelHead note="Nothing new starts for what is paused. Work that already runs ends by itself." title={!data ? "Pauses" : stopped.length ? "What is paused" : "Nothing is paused"} />
        <ReadNote of="Pauses" read={governance} />
        {stopped.length ? <div className="rows">{stopped.map((record) => <Row detail={record.lifecycle.state === "paused" ? `Since ${when(record.lifecycle.paused_at)}. ${record.lifecycle.reason}` : record.lifecycle.state === "unknown" ? `HiveCore does not know the state ${record.lifecycle.raw_state}, so it starts nothing.` : ""} end={<button className="comb-button" data-small onClick={() => void resumeWork(record.target, onDone)} type="button"><Play aria-hidden="true" size={14} />Resume</button>} key={JSON.stringify(record.target)} title={record.target.scope === "suite" ? "Everything" : targetName(record.target)} />)}</div> : null}
        <div className="comb-after"><Stop onDone={onDone} paused={stopped} /></div>
      </Panel>
      {data ? <Panel>
        <PanelHead note="What HiveCore goes by when a specialist wants to act on its own" title="How far it trusts the suite right now" />
        <div className="wide-facts"><Facts facts={[
          ["Runs as", TOPOLOGY[data.topology]],
          ...Object.entries(data.smoke_authority).map(([tier, evidence]) => [`Smoke test, ${words(tier)}`, <Seen failed="Not passed" key={tier} of={evidence} text={(value) => `Passed ${when(value.finished_at)}`} />] as [string, React.ReactNode]),
          ["GitHub calls left", <Seen key="rate" of={data.github_rate} text={(value) => `${value.remaining} of ${value.limit}, new ones ${when(value.reset_at)}`} />],
          ["AI cost today", <Seen key="ai" of={data.ai_spend} text={(value) => `$${(value.spent_cents / 100).toFixed(2)} spent and $${(value.reserved_cents / 100).toFixed(2)} set aside, of $${(value.daily_limit_cents / 100).toFixed(2)}`} />],
          ["Sandboxes", <Seen key="sandbox" of={data.sandbox} text={(value) => `${value.in_use} of ${value.slots} in use`} />],
          ["How pull requests were received", <Seen key="reputation" of={data.reputation} text={(value) => `${value.merged} merged, ${value.closed_unmerged} closed without a merge, ${value.shipped} sent`} />],
        ]} /></div>
        {data.reputation.state === "observed" && data.reputation.value.slowdown_active ? <p className="comb-notice" data-tone="warn"><b>The suite has slowed down.</b> {data.reputation.value.rolling_rejections} of the last {data.reputation.value.rolling_decisions} decisions on its pull requests were no.</p> : null}
      </Panel> : null}
    </>
  );
}

export function Limits({ draft, governance, onChange }: { draft?: ResourcePolicy; governance: GovernanceStatus | null; onChange: (policy: ResourcePolicy) => void }) {
  if (!governance) return null;
  const read = governance.resource_policy;
  const policy = draft ?? (read.state === "observed" ? read.value : null);
  if (!policy) return <Panel><PanelHead title="Limits on shared resources" /><p className="comb-notice" data-tone="warn">They could not be read, so they cannot be changed here. {read.state === "observed" ? "" : read.reason}</p></Panel>;
  const field = (label: string, note: string, key: "github_min_remaining" | "suite_ai_daily_limit_cents" | "sandbox_slots", scale = 1, min = 0) => <label className="comb-field"><span>{label}</span><input className="comb-input" min={min} onChange={(event) => onChange({ ...policy, [key]: Math.max(min * scale, Math.round((event.target.valueAsNumber || 0) * scale)) })} step={scale === 1 ? 1 : 0.01} type="number" value={policy[key] / scale} /><small className="comb-fine">{note}</small></label>;
  return (
    <Panel>
      <PanelHead note="Every specialist shares these" title="Limits on shared resources"><State tone="neutral">{read.state === "observed" ? `as of ${when(read.value.updated_at)}` : "last read failed"}</State></PanelHead>
      <div className="comb-form">{field("Keep this many GitHub calls", "Work stops before it uses them up.", "github_min_remaining")}{field("AI cost for each day (US$)", "For the whole suite.", "suite_ai_daily_limit_cents", 100)}{field("Sandboxes at once", "Where code is tested. At least one.", "sandbox_slots", 1, 1)}</div>
    </Panel>
  );
}

