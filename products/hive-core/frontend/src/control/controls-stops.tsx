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
/** Said in full, because a smoke test that did not pass blocks work that no pause blocks. */
const MAY: Record<GovernanceStatus["earned_autonomy"], [string, string, string]> = {
  observe: ["bad", "blocked", "Work from mandates and the ledger is not dispatched until the first two smoke tests pass. You can still start runs yourself."],
  propose: ["warn", "propose only", "Work is proposed and dispatched as a dry run, so no repository is changed."],
  act_with_approval: ["warn", "needs approval", "Work is dispatched, and every action that needs approval waits for yours. The release gate smoke test has to pass for more."],
  act: ["good", "allowed", "Work runs as far as its mandate and your limits allow. An action that needs approval still waits for yours."],
};
const SCOPES = [["suite", "The whole suite"], ["product", "One specialist"], ["repository", "One repository"], ["mandate", "One mandate"]] as const;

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
      <label className="comb-field"><span>Pause new work for</span><select className="comb-input" onChange={(event) => { setScope(event.target.value as PauseTarget["scope"]); setWhich(""); }} value={scope}>{SCOPES.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>
      {scope === "suite" ? null : <label className="comb-field"><span>Which one?</span>{scope === "repository" ? <input className="comb-input" onChange={(event) => setWhich(event.target.value)} placeholder="owner/repository" value={which} /> : <select className="comb-input" onChange={(event) => setWhich(event.target.value)} value={which}><option value="">{choices.length ? "Choose one" : "There is none"}</option>{choices.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select>}</label>}
      <button className="comb-button" data-danger disabled={!ready} type="submit"><OctagonPause aria-hidden="true" size={16} />Pause new work</button>
      {target ? <PauseDialog onClose={() => setTarget(null)} onDone={() => { setTarget(null); setWhich(""); onDone(); }} target={target} /> : null}
    </form>
  );
}

/** GitHub renews its limit every hour. A time further away is not a renewal, so it is not shown. */
function resetWords(value: string): string {
  const away = Date.parse(value) - Date.now();
  return away > -60_000 && away < 2 * 3_600_000 ? `resets ${when(value)}` : "reset time unknown";
}

/** Null when it was not observed, so a missing reading never looks like a good one. */
function Seen<T>({ failed = "Could not be read", of, text }: { failed?: string; of: KernelEvidence<T>; text: (value: T) => string }) {
  return of.state === "observed" ? <>{text(of.value)}</> : <span className="comb-fine">{of.state === "not_applicable" ? "Does not apply" : of.state === "failed" ? failed : "Not known yet"}. {of.reason.replace(/ smoke_[\w-]+/g, "")}</span>;
}

export function Authority({ governance, held, onDone }: { governance: Read<GovernanceStatus>; /** The emergency stop is on, so the suite cannot be resumed. */ held: boolean; onDone: () => void }) {
  const data = governance.data;
  const stopped = pausesOf(data);
  return (
    <>
      <Panel>
        <PanelHead note="A pause stops new dispatches and new pull request slots. It does not cancel work that is already running." title={!data ? "Pauses" : stopped.length ? "Active pauses" : "No active pauses"} />
        <ReadNote of="Pauses" read={governance} />
        {stopped.length ? <div className="rows">{stopped.map((record) => <Row detail={record.lifecycle.state === "paused" ? `Since ${when(record.lifecycle.paused_at)}. ${record.lifecycle.reason}` : record.lifecycle.state === "unknown" ? `HiveCore does not know the state ${record.lifecycle.raw_state}, so it treats it as paused.` : ""} end={held && record.target.scope === "suite" ? <State tone="bad">until the stop ends</State> : <button className="comb-button" data-small onClick={() => void resumeWork(record.target, onDone)} type="button"><Play aria-hidden="true" size={14} />Resume</button>} key={JSON.stringify(record.target)} title={record.target.scope === "suite" ? "The whole suite" : targetName(record.target)} />)}</div> : null}
        <div className="comb-after"><Stop onDone={onDone} paused={stopped} /></div>
      </Panel>
      {data ? <Panel>
        <PanelHead note="What may start without a person, based on the evidence below. This is separate from pauses." title="Automatic work"><State tone={MAY[data.earned_autonomy]?.[0]}>{MAY[data.earned_autonomy]?.[1] ?? "unknown"}</State></PanelHead>
        <p className="stops-may">{held ? "Nothing starts while the emergency stop is on. Once it has ended and new work is resumed, this applies: " : ""}{MAY[data.earned_autonomy]?.[2]} {data.earned_autonomy === "act" ? null : <a className="link" href="/control/#setup">Open the smoke tests</a>}</p>
        <div className="wide-facts"><Facts facts={[
          ["Deployment", TOPOLOGY[data.topology]],
          ...Object.entries(data.smoke_authority).map(([tier, evidence]) => [`Smoke test, ${words(tier)}`, <Seen failed="Not passed" key={tier} of={evidence} text={(value) => `Passed ${when(value.finished_at)}`} />] as [string, React.ReactNode]),
          ["GitHub API calls left", <Seen key="rate" of={data.github_rate} text={(value) => `${value.remaining} of ${value.limit}, ${resetWords(value.reset_at)}`} />],
          ["AI cost today (UTC)", <Seen key="ai" of={data.ai_spend} text={(value) => `$${(value.spent_cents / 100).toFixed(2)} spent and $${(value.reserved_cents / 100).toFixed(2)} reserved, of $${(value.daily_limit_cents / 100).toFixed(2)}`} />],
          ["Sandboxes", <Seen key="sandbox" of={data.sandbox} text={(value) => `${value.in_use} of ${value.slots} in use`} />],
          ["Pull request outcomes", <Seen key="reputation" of={data.reputation} text={(value) => `${value.merged} merged, ${value.closed_unmerged} closed unmerged, ${value.shipped} opened`} />],
        ]} /></div>
        {data.reputation.state === "observed" && data.reputation.value.slowdown_active ? <p className="comb-notice" data-tone="warn"><b>The suite has slowed down.</b> {data.reputation.value.rolling_rejections} of the last {data.reputation.value.rolling_decisions} decisions on its pull requests were rejections.</p> : null}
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
      <PanelHead note="Shared by every specialist" title="Shared resource limits"><State tone="neutral">{read.state === "observed" ? `as of ${when(read.value.updated_at)}` : "last read failed"}</State></PanelHead>
      <div className="comb-form">{field("GitHub API calls to keep in reserve", "Work stops before it uses them.", "github_min_remaining")}{field("AI budget per day (US$)", "For the whole suite, per UTC day.", "suite_ai_daily_limit_cents", 100)}{field("Concurrent sandboxes", "Isolated places where code is tested. At least one.", "sandbox_slots", 1, 1)}</div>
    </Panel>
  );
}

