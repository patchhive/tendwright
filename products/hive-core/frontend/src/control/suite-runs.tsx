// Several actions, one after the other, kept as one run. A run reaches nothing that a person
// could not reach by sending each action by hand.
import { useEffect, useRef, useState } from "react";
import { Play, Plus, X } from "lucide-react";
import { EmptyNote, MoreList, Panel, PanelHead, State } from "@patchhivehq/ui";

import { inputProblem, toSend, withoutStep, type DraftStep } from "@/lib/compose";
import { fetchDispatchableActions, refusalReason, type ProductActions } from "@/lib/dispatch";
import { MAX_TARGETS_PER_STEP, TARGET_PRESETS, executePipelineToml, fetchSuiteRuns, startSuiteRun, type StartResult, type SuiteRun, type SuiteRunTargets } from "@/lib/suite-runs";
import { effectWords } from "@/shell/dispatch";
import { tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { Evidence, Head, ProductMark, ReadNote, age, count, nameOf, useRead, useRefresh, words } from "./parts";

const STEP_TONES: Record<string, string> = { dispatched: "good", failed: "bad", running: "run", pending_approval: "warn", skipped: "neutral", queued: "neutral" };
const RUN_TONES: Record<string, string> = { completed: "good", failed: "bad", halted: "warn", running: "run", awaiting_approval: "warn" };
const EXAMPLE = 'name = "Maintenance pipeline"\ncontinue_on_failure = false\n\n[[stage]]\nproduct = "signal-hive"\naction = "scan"\ngate = "exists($stages.1.repos)"';
const APPROVALS = "/control/#approvals";

function Targets({ index, onChange, targets }: { index: number; onChange: (targets: SuiteRunTargets) => void; targets: SuiteRunTargets }) {
  const change = (patch: Partial<SuiteRunTargets>) => onChange({ ...targets, ...patch });
  const shape = TARGET_PRESETS.findIndex((preset) => preset.path === targets.path && preset.field === targets.field);
  return (
    <div className="comb-form">
      <label className="comb-field"><span>Take them from</span><select className="comb-input" onChange={(event) => change({ from_step: Number(event.target.value) })} value={targets.from_step}>{Array.from({ length: index }, (_, at) => <option key={at} value={at + 1}>Step {at + 1}</option>)}</select></label>
      <label className="comb-field"><span>What its answer looks like</span><select className="comb-input" onChange={(event) => { const { path, field, assign_to } = TARGET_PRESETS[Number(event.target.value)]; change({ path, field, assign_to }); }} value={shape}>{shape < 0 ? <option disabled value={-1}>As written below</option> : null}{TARGET_PRESETS.map((preset, at) => <option key={preset.label} value={at}>{preset.label}</option>)}</select></label>
      <label className="comb-field"><span>Where the list is</span><input className="comb-input" onChange={(event) => change({ path: event.target.value })} value={targets.path} /></label>
      <label className="comb-field"><span>Field of each item</span><input className="comb-input" onChange={(event) => change({ field: event.target.value })} placeholder="The item itself" value={targets.field} /></label>
      <label className="comb-field"><span>Input field to fill</span><input className="comb-input" onChange={(event) => change({ assign_to: event.target.value })} value={targets.assign_to} /></label>
      <label className="comb-field"><span>At most, up to {MAX_TARGETS_PER_STEP}</span><input className="comb-input" max={MAX_TARGETS_PER_STEP} min={1} onChange={(event) => change({ max_targets: Math.max(1, Math.min(MAX_TARGETS_PER_STEP, Number(event.target.value) || 1)) })} type="number" value={targets.max_targets} /></label>
    </div>
  );
}

function Step({ catalog, index, onChange, onRemove, step }: { catalog: ProductActions[]; index: number; onChange: (patch: Partial<DraftStep>) => void; onRemove: () => void; step: DraftStep }) {
  const action = catalog.find((row) => row.productKey === step.product)?.actions.find((item) => item.id === step.action);
  const problem = inputProblem(step.raw);
  const { path, field, assign_to } = TARGET_PRESETS[0];
  return (
    <li className="step" data-product={step.product}>
      <header><b className="step-number">{index + 1}</b><span className="comb-row-mark"><ProductMark slug={step.product} /></span><div><h3>{action?.label ?? step.action}</h3><p>{nameOf(step.product)}{action ? `. ${effectWords(action)}${action.approval === "operator_required" ? ", and waits for your approval" : ""}` : ""}</p></div><button aria-label={`Remove step ${index + 1}`} className="comb-icon-button" onClick={onRemove} type="button"><X aria-hidden="true" size={16} /></button></header>
      {step.targets ? <p className="comb-fine">Runs once for each {step.targets.assign_to || "item"} that step {step.targets.from_step} finds, {step.targets.max_targets} at most.</p> : null}
      <details className="comb-more-checks" open={problem ? true : undefined}><summary>{step.raw.trim() ? "Its input" : "Give it an input"}</summary>
        <label className="comb-field"><span>Input (JSON)</span><textarea aria-invalid={Boolean(problem)} className="comb-input" onChange={(event) => onChange({ raw: event.target.value })} placeholder="{ }" rows={4} spellCheck={false} value={step.raw} /><small className="comb-fine" role="status">{problem || "Leave it empty for the specialist's own defaults."}</small></label>
        {index ? <label className="comb-check"><input checked={Boolean(step.targets)} onChange={(event) => onChange({ targets: event.target.checked ? { from_step: index, path, field, assign_to, max_targets: 5 } : undefined })} type="checkbox" /> Once for each thing an earlier step finds</label> : null}
        {step.targets ? <Targets index={index} onChange={(targets) => onChange({ targets })} targets={step.targets} /> : null}
      </details>
    </li>
  );
}

function announce(result: StartResult): void {
  const status = result.run?.status ?? "";
  tell(result.ok ? "good" : status === "awaiting_approval" || status === "running" ? "warn" : "bad", result.run ? `${result.run.name}: ${words(status)}` : "The suite run did not start", result.message, status === "awaiting_approval" ? { label: "Open approvals", run: () => { location.href = APPROVALS; } } : undefined);
  if (result.run) remember({ kind: "action", title: `Ran ${result.run.name}`, detail: result.message });
}

function Compose({ onRan }: { onRan: () => void }) {
  const [catalog, setCatalog] = useState<ProductActions[] | null>(null);
  const [problem, setProblem] = useState("");
  const [steps, setSteps] = useState<DraftStep[]>([]);
  const [name, setName] = useState("");
  const [further, setFurther] = useState(false);
  const [busy, setBusy] = useState(false);
  const [toml, setToml] = useState("");
  const next = useRef(1);
  useEffect(() => {
    const call = new AbortController();
    fetchDispatchableActions(call.signal).then(setCatalog, (cause) => { if (!call.signal.aborted) setProblem(`The actions could not be read. ${cause instanceof Error ? cause.message : ""}`); });
    return () => call.abort();
  }, []);
  const offered = (catalog ?? []).map((row) => ({ ...row, actions: row.actions.filter((action) => !refusalReason(action)) })).filter((row) => row.actions.length);
  const blocked = steps.some((step) => inputProblem(step.raw));

  async function run(start: () => Promise<StartResult>, clear: () => void) {
    setBusy(true);
    setProblem("");
    const result = await start();
    setBusy(false);
    announce(result);
    if (result.run) clear(); else setProblem(result.message);
    onRan();
  }

  return (
    <Panel>
      <PanelHead note="They run from the top, and stop at the first failure" title="Put one together" />
      <form className="comb-stack" onSubmit={(event) => { event.preventDefault(); if (steps.length && !blocked) void run(() => startSuiteRun(name.trim(), toSend(steps), further), () => { setSteps([]); setName(""); }); }}>
        {steps.length ? <ol className="steps">{steps.map((step, index) => <Step catalog={offered} index={index} key={step.key} onChange={(patch) => setSteps((now) => now.map((item) => (item.key === step.key ? { ...item, ...patch } : item)))} onRemove={() => setSteps((now) => withoutStep(now, index))} step={step} />)}</ol> : null}
        {offered.length ? <label className="comb-field"><span><Plus aria-hidden="true" size={14} /> {steps.length ? "Add another step" : "Add the first step"}</span>
          <select className="comb-input" onChange={(event) => { const [product, action] = event.target.value.split("/"); setSteps((now) => [...now, { key: next.current++, product, action, raw: "" }]); }} value=""><option value="">Choose an action</option>{offered.map((row) => <optgroup key={row.productKey} label={row.productName}>{row.actions.map((action) => <option key={action.id} value={`${row.productKey}/${action.id}`}>{action.label}</option>)}</optgroup>)}</select>
        </label> : catalog ? <EmptyNote>No specialist offers an action that HiveCore may send. A specialist without a service token cannot be asked for anything. <a href="/control/#tokens">See the tokens</a></EmptyNote> : problem ? null : <p className="comb-fine" role="status">Asking the specialists what they offer…</p>}
        {steps.length ? <>
          <label className="comb-field"><span>Name, if you like</span><input className="comb-input" onChange={(event) => setName(event.target.value)} value={name} /></label>
          <label className="comb-check"><input checked={further} onChange={(event) => setFurther(event.target.checked)} type="checkbox" /> Go on after a step fails</label>
          <div className="comb-actions"><button className="comb-button" data-main disabled={busy || blocked} type="submit"><Play aria-hidden="true" size={15} />{busy ? "Running…" : `Run ${count(steps.length, "step")}`}</button></div>
        </> : null}
      </form>
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      <details className="comb-more-checks"><summary>Write it as TOML instead</summary>
        <p className="comb-fine">Stages run in order. A gate is a condition on an earlier answer, and the run stops when it is not met. Approvals, pauses and limits apply as they do above.</p>
        <label className="comb-field"><span>Pipeline</span><textarea className="comb-input" onChange={(event) => setToml(event.target.value)} placeholder={EXAMPLE} rows={9} spellCheck={false} value={toml} /></label>
        <div className="comb-actions"><button className="comb-button" data-small disabled={busy || !toml.trim()} onClick={() => void run(() => executePipelineToml(toml), () => setToml(""))} type="button"><Play aria-hidden="true" size={14} />Run it</button><button className="comb-button" data-small disabled={Boolean(toml.trim())} onClick={() => setToml(EXAMPLE)} type="button">Start from an example</button></div>
      </details>
    </Panel>
  );
}

function Past({ run }: { run: SuiteRun }) {
  return (
    <details className="suite-run" open={run.status === "running" || undefined}>
      <summary><span><b>{run.name}</b><small>{[count(run.steps.length, "step"), age(run.started_at)].join(", ")}{run.summary ? <><br />{run.summary.replace(/, 0 [a-z ]+/g, "")}</> : null}</small></span><State tone={RUN_TONES[run.status]}>{words(run.status)}</State></summary>
      <ol className="comb-evidence">{run.steps.map((step, index) => <li data-product={step.product} key={index}><b>{index + 1}. {nameOf(step.product)}, {step.action}</b>{step.target ? <> for <span className="comb-path">{step.target}</span></> : null} <State tone={STEP_TONES[step.status]}>{words(step.status)}{step.remote_status === null ? "" : `, HTTP ${step.remote_status}`}</State>{step.message ? <p>{step.message}</p> : null}{step.approval_id ? <p><a href={APPROVALS}>Open approvals</a> <span className="comb-fine comb-path">{step.approval_id}</span></p> : null}{step.payload === undefined || step.payload === null ? null : <Evidence label="What was sent" value={step.payload} />}</li>)}</ol>
    </details>
  );
}

export function SuiteRuns() {
  const read = useRead(fetchSuiteRuns);
  const refresh = useRefresh();
  const runs = read.data ?? [];
  const waiting = runs.filter((run) => run.status === "awaiting_approval").length;
  const running = runs.filter((run) => run.status === "running").length;
  const title = !read.data ? "Suite runs" : running ? `${count(running, "suite run is", "suite runs are")} going on now` : waiting ? `${count(waiting, "suite run waits", "suite runs wait")} for your yes` : runs.length ? "Chain the specialists together" : "Chain your first specialists together";
  return (
    <>
      <Head label="Suite runs" title={title}>Scan with one specialist, then hand what it found to the next. Every step keeps its own limits and approvals.</Head>
      <div className="comb-split">
        <Compose onRan={() => { void read.refresh(); refresh(); }} />
        <Panel><PanelHead note={read.data ? `${runs.length} recorded` : ""} title="Past suite runs" /><ReadNote of="Suite runs" read={read} />{read.data ? <MoreList empty="None has run yet." first={8} items={runs} noun="suite runs" renderItem={(run: SuiteRun) => <Past key={run.id} run={run} />} /> : null}</Panel>
      </div>
    </>
  );
}
