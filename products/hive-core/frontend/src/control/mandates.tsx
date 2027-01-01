// Standing orders. The conductor evaluates them on a schedule and starts searches for them,
// as far as there is capacity for the work that follows.
import { useState } from "react";
import { Archive, Pause, Pencil, Play, Plus, RefreshCw } from "lucide-react";
import { Dialog, EmptyNote, Facts, MoreList, Panel, PanelHead, State } from "@patchhivehq/ui";

import { changeMandateState, fetchConductorTicks, fetchMandates, inOrder, runConductorTick, type ConductorDecision, type ConductorTickRecord, type DiscoveryCapacity, type MandateRecord } from "@/lib/mandates";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { AUTONOMY, MandateForm } from "./mandate-form";
import { Evidence, Head, ReadNote, age, count, nameOf, useRead, useRefresh, when, words } from "./parts";

const TONES: Record<string, string> = { active: "good", paused: "warn", archived: "neutral", unknown: "bad", running: "run", completed: "good", failed: "bad" };
const DECISIONS: Record<ConductorDecision["decision"], [string, string]> = {
  planned_discovery: ["good", "search planned"], capacity_deferred: ["warn", "no capacity"], deferred: ["neutral", "deferred"], observed_only: ["neutral", "observe only"],
};
const LAYERS = { suite: "the whole suite", repo_reaper: "RepoReaper", mandate_backlog: "this mandate" };

/** The layers that decide how many repositories a search may bring in. The narrowest one wins. */
function Room({ capacity, limiting }: { capacity: DiscoveryCapacity; limiting: string[] }) {
  const layers = [
    { id: "suite", label: "Whole suite", left: capacity.suite.remaining, of: capacity.suite.limit },
    { id: "repo_reaper", label: "RepoReaper", left: capacity.repo_reaper.remaining, of: capacity.repo_reaper.limit },
    { id: "mandate_backlog", label: "This mandate", left: capacity.mandate_remaining, of: capacity.mandate_limit },
  ];
  const most = Math.max(1, ...layers.map((layer) => layer.of));
  return (
    <div className="room">
      {layers.map((layer) => <div data-tight={limiting.includes(layer.id) || undefined} key={layer.id}><span>{layer.label}</span><i aria-hidden="true" style={{ "--of": `${(layer.of / most) * 100}%`, "--left": `${layer.of ? (layer.left / layer.of) * 100 : 0}%` } as React.CSSProperties} /><b>{layer.left} of {layer.of} free</b></div>)}
      <p className="comb-fine">{count(capacity.admitted_repositories, "repository", "repositories")} admitted. {count(capacity.concrete_backlog, "work item")} in its backlog{capacity.allocated_earlier_in_tick ? `, and ${capacity.allocated_earlier_in_tick} given to other mandates just before` : ""}.</p>
    </div>
  );
}

function Decision({ decision, name }: { decision: ConductorDecision; name: string }) {
  const [tone, label] = DECISIONS[decision.decision] ?? ["neutral", words(decision.decision)];
  return (
    <li>
      <b>{name}</b> <State tone={tone}>{label}</State>
      <p>{decision.decision === "planned_discovery" ? `${decision.rationale} ${nameOf(decision.proposed_dispatch.product_slug)} gets ${decision.proposed_dispatch.action_id}. It asked for “${AUTONOMY[decision.requested_autonomy]}” and got “${AUTONOMY[decision.effective_autonomy]}”.` : decision.reason}{decision.decision === "capacity_deferred" && decision.limiting_layers.length ? ` The limit is ${decision.limiting_layers.map((layer) => LAYERS[layer]).join(" and ")}.` : ""}</p>
      {"capacity" in decision ? <Room capacity={decision.capacity} limiting={decision.decision === "capacity_deferred" ? decision.limiting_layers : []} /> : null}
      {decision.decision === "planned_discovery" ? <Evidence label="Dispatch input" value={decision.proposed_dispatch} /> : null}
    </li>
  );
}

function Tick({ names, tick }: { names: Record<string, string>; tick: ConductorTickRecord }) {
  const life = tick.lifecycle;
  const decisions = life.state === "completed" ? life.decisions : [];
  const note = life.state === "completed" ? `${count(decisions.length, "decision")}${life.remaining_active_mandates ? `, ${count(life.remaining_active_mandates, "mandate")} left for the next run` : ""}` : life.state === "failed" ? life.reason : life.state === "running" ? `until ${when(life.lease_until)} at the latest` : `HiveCore does not know the state ${life.raw_state}`;
  return (
    <details className="suite-run">
      <summary><span><b>{tick.trigger === "operator" ? "Started by an operator" : "Scheduled"}, {age(tick.created_at)}</b><small>{note}</small></span><State tone={TONES[life.state]}>{life.state}</State></summary>
      {decisions.length ? <ol className="comb-evidence">{decisions.map((decision, index) => <Decision decision={decision} key={index} name={names[decision.mandate_id] ?? decision.mandate_id} />)}</ol> : life.state === "completed" ? <p className="comb-fine">No active mandate needed a decision.</p> : life.state === "unknown" ? <Evidence value={life.raw_evidence} /> : null}
    </details>
  );
}

function StopDialog({ action, mandate, onClose, onDone }: { action: "pause" | "archive"; mandate: MandateRecord; onClose: () => void; onDone: () => void }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  async function stop() {
    setBusy(true);
    try {
      await changeMandateState(mandate.id, action, reason.trim());
      tell("neutral", action === "pause" ? "Mandate paused" : "Mandate archived", mandate.config.name);
      remember({ kind: "destructive", title: action === "pause" ? "Paused a mandate" : "Archived a mandate", detail: `${mandate.config.name}. ${reason.trim()}` });
      onClose();
    } catch (cause) {
      tell("bad", "HiveCore did not do that", messageOf(cause));
      setBusy(false);
    }
    onDone();
  }
  return (
    <Dialog onClose={onClose} title={`${action === "pause" ? "Pause" : "Archive"} ${mandate.config.name}?`}>
      <p>{action === "pause" ? "The conductor starts nothing new for it until you activate it again. Work that is already running continues." : "It never runs again, and this cannot be undone. Its history stays."}</p>
      <form className="comb-stack" onSubmit={(event) => { event.preventDefault(); void stop(); }}>
        <label className="comb-field"><span>Reason</span><input data-autofocus className="comb-input" maxLength={1000} onChange={(event) => setReason(event.target.value)} required value={reason} /></label>
        <div className="comb-actions"><button className="comb-button" data-danger disabled={busy || !reason.trim()} type="submit">{action === "pause" ? "Pause mandate" : "Archive mandate"}</button><button className="comb-button" onClick={onClose} type="button">Cancel</button></div>
      </form>
    </Dialog>
  );
}

const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;

/** What it really spent, next to what it may. */
function Spend({ mandate: { ai_today: today, config } }: { mandate: MandateRecord }) {
  if (!today) return null;
  const limit = config.limits.cost_budget_cents_per_day;
  const used = today.spent_cents + today.reserved_cents;
  return (
    <div className="spend" data-tone={used > limit ? "bad" : used >= limit * 0.8 ? "warn" : "neutral"}>
      <span>AI spending today (UTC)</span>
      <meter aria-label="Spent and reserved, of the daily budget" max={Math.max(limit, used, 1)} min={0} value={used} />
      <b>{dollars(today.spent_cents)} of {dollars(limit)}{today.reserved_cents ? `, ${dollars(today.reserved_cents)} reserved` : ""}{used > limit ? ", over budget" : ""}</b>
      <small>{config.limits.run_cost_limit_cents
        ? "Each run's limit is reserved before it starts. RepoReaper then stops before any AI request that could exceed it. Costs are estimates."
        : "There is no limit per run, so a single run can exceed the budget. Costs are estimates."}</small>
    </div>
  );
}

function Card({ mandate, onDone }: { mandate: MandateRecord; onDone: () => void }) {
  const [open, setOpen] = useState<"" | "edit" | "pause" | "archive">("");
  const [busy, setBusy] = useState(false);
  const { config, lifecycle } = mandate;
  const { limits, scope } = config;
  const over = lifecycle.state === "archived";
  async function activate() {
    setBusy(true);
    try {
      await changeMandateState(mandate.id, "activate");
      tell("good", "Mandate activated", `${config.name}. The next conductor run evaluates it.`);
      remember({ kind: "action", title: "Activated a mandate", detail: config.name });
    } catch (cause) {
      tell("bad", "HiveCore did not do that", messageOf(cause));
    }
    setBusy(false);
    onDone();
  }
  return (
    <Panel className="mandate" data-off={over || undefined}>
      <header><div><h3>{config.name}</h3><p>{config.objective}</p></div><State tone={TONES[lifecycle.state]}>{lifecycle.state === "unknown" ? `unknown: ${lifecycle.raw_state}` : lifecycle.state}</State></header>
      {"reason" in lifecycle && lifecycle.reason ? <p className="comb-fine">{lifecycle.reason}</p> : null}
      <Facts facts={[
        ["Looks for", [...scope.languages, ...scope.topics].join(", ") || "Anything the search finds"], ["Search", scope.search_query || "None"], ["Stars", scope.min_stars ? `${scope.min_stars} or more` : "Any"],
        ["Per run", `${count(scope.max_repositories, "repository", "repositories")}, ${scope.issues_per_repository} issues in each, stale after ${count(scope.stale_days, "day")}`],
        ["Autonomy", AUTONOMY[config.requested_autonomy] ?? config.requested_autonomy], ["Pull requests", `${limits.pr_budget} open, ${limits.per_owner_open_prs} for each owner`], ["Cooldown after a rejection", count(limits.cooldown_after_close_days, "day")], ["AI budget per day", dollars(limits.cost_budget_cents_per_day)], ["AI limit per run", limits.run_cost_limit_cents ? dollars(limits.run_cost_limit_cents) : "None"],
      ]} />
      <Spend mandate={mandate} />
      {over ? null : <div className="comb-actions">
        {lifecycle.state === "paused" ? <button className="comb-button" data-main data-small disabled={busy} onClick={activate} type="button"><Play aria-hidden="true" size={14} />Activate</button> : null}
        {lifecycle.state === "active" ? <button className="comb-button" data-small onClick={() => setOpen("pause")} type="button"><Pause aria-hidden="true" size={14} />Pause</button> : null}
        {lifecycle.state === "unknown" ? null : <><button className="comb-button" data-small onClick={() => setOpen("edit")} type="button"><Pencil aria-hidden="true" size={14} />Edit</button><button className="comb-button" data-small onClick={() => setOpen("archive")} type="button"><Archive aria-hidden="true" size={14} />Archive</button></>}
      </div>}
      <Evidence value={mandate} />
      {open === "edit" ? <MandateForm mandate={mandate} onClose={() => setOpen("")} onSaved={onDone} /> : open ? <StopDialog action={open} mandate={mandate} onClose={() => setOpen("")} onDone={onDone} /> : null}
    </Panel>
  );
}

export function Mandates() {
  const read = useRead(fetchMandates);
  const ticks = useRead(fetchConductorTicks);
  const refresh = useRefresh();
  const [making, setMaking] = useState(false);
  const [busy, setBusy] = useState(false);
  const done = () => { void read.refresh(); void ticks.refresh(); refresh(); };
  const all = read.data ?? [];
  const active = all.filter((mandate) => mandate.lifecycle.state === "active").length;
  const order = ["active", "unknown", "paused", "archived"];
  const title = !read.data ? "Mandates" : active ? `${count(active, "active mandate")}` : all.some((mandate) => mandate.lifecycle.state === "paused") ? "Every mandate is paused" : "No active mandate";
  async function tick() {
    setBusy(true);
    try {
      const outcome = await runConductorTick();
      if (outcome.outcome === "busy") tell("warn", "The conductor is already running", `It ends by ${when(outcome.lease_until)}.`);
      else {
        const life = outcome.tick.lifecycle;
        tell(life.state === "failed" ? "bad" : "good", "Conductor run finished", life.state === "completed" ? `${count(life.decisions.length, "decision")}. Each one is listed below.` : life.state === "failed" ? life.reason : undefined);
        remember({ kind: "action", title: "Ran the conductor", detail: life.state });
      }
    } catch (cause) {
      tell("bad", "The conductor could not run", messageOf(cause));
    }
    setBusy(false);
    done();
  }
  return (
    <>
      <Head actions={<><button className="comb-button" data-main onClick={() => setMaking(true)} type="button"><Plus aria-hidden="true" size={16} />New mandate</button><button className="comb-button" disabled={busy} onClick={tick} type="button"><RefreshCw aria-hidden="true" size={15} />{busy ? "Running…" : "Run now"}</button></>} label="Mandates" title={title}>A mandate defines what to look for, how much autonomy it has and what it may cost. The conductor starts only what there is capacity for.</Head>
      <ReadNote of="Mandates" read={read} />
      {read.data ? all.length ? <div className="mandates">{[...all].sort((left, right) => order.indexOf(left.lifecycle.state) - order.indexOf(right.lifecycle.state)).map((mandate) => <Card key={mandate.id} mandate={mandate} onDone={done} />)}</div> : <Panel><EmptyNote>No mandate yet. Create one, and the suite keeps looking for that kind of work.</EmptyNote></Panel> : null}
      <Panel><PanelHead note="Each decision with its reason" title="Conductor runs" /><ReadNote of="Conductor runs" read={ticks} />{ticks.data ? <MoreList empty="The conductor has not run yet." first={6} items={inOrder(ticks.data)} noun="runs" renderItem={(item: ConductorTickRecord) => <Tick key={item.id} names={Object.fromEntries(all.map((mandate) => [mandate.id, mandate.config.name]))} tick={item} />} /> : null}</Panel>
      {making ? <MandateForm onClose={() => setMaking(false)} onSaved={done} /> : null}
    </>
  );
}
