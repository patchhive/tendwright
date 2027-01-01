import { useState } from "react";
import { Power, RotateCw, ScrollText, Square } from "lucide-react";
import { Dialog, Facts, State } from "@patchhivehq/ui";

import { fetchProductLogs, runProductLifecycle, startAllFleet, startFirstStack, startReadyFleet, stopFirstStack, type BootstrapState, type FleetLaunchJob, type ProductLogs, type SetupProduct } from "@/lib/bootstrap";
import { messageOf, tell } from "@/shell/notices";
import { ProductMark, when, words } from "./parts";

const TONES: Record<string, string> = { ready: "good", running: "run", queued: "neutral", attention: "warn", failed: "bad", blocked: "bad", skipped: "neutral", unknown: "neutral" };

export function jobTone({ lifecycle }: FleetLaunchJob): ["ok" | "warn" | "fail" | "unknown", string] {
  switch (lifecycle.state) {
    case "succeeded": case "no_op": return ["ok", "good"];
    case "failed": return ["fail", "bad"];
    case "queued": case "running": return ["warn", "run"];
    case "needs_attention": case "blocked": return ["warn", "warn"];
    case "unknown": return ["unknown", "neutral"];
  }
}

type Act = (name: string, title: string, work: () => Promise<{ data: BootstrapState | null; message: string }>) => Promise<void>;

function Product({ act, busy, onLogs, product }: { act: Act; busy: string; onLogs: () => void; product: SetupProduct }) {
  const { launcher, runtime: { slug, title } } = product;
  const own = slug === "hive-core";
  const button = (label: string, verb: "start" | "restart" | "stop", Icon: typeof Power, can: boolean) => <button className="comb-button" data-small disabled={Boolean(busy) || !can} onClick={() => void act(`${slug}-${verb}`, `${title}: ${label.toLowerCase()}`, () => runProductLifecycle(slug, verb))} type="button"><Icon aria-hidden="true" size={14} />{busy === `${slug}-${verb}` ? "Working…" : label}</button>;
  return (
    <details className="suite-run" data-product={slug}>
      <summary><span className="comb-row-mark"><ProductMark slug={slug} /></span><span><b>{title}</b><small>{launcher ? launcher.start_blockers.join(", ") || launcher.preflight_status || "Not checked before the start" : own ? "It runs inside the backend" : "The launcher said nothing about it"}</small></span><State tone={launcher?.compose_running ? "good" : "neutral"}>{launcher ? words(launcher.status) : own ? "in process" : "not known"}</State></summary>
      {launcher ? <div className="comb-stack">
        {own ? null : <div className="comb-actions">{button("Start", "start", Power, launcher.start_ready && !launcher.compose_running)}{button("Restart", "restart", RotateCw, launcher.compose_running)}{button("Stop", "stop", Square, launcher.compose_running)}<button className="comb-button" data-small disabled={Boolean(busy)} onClick={onLogs} type="button"><ScrollText aria-hidden="true" size={14} />Its log</button></div>}
        <Facts facts={[["API port", `${launcher.api_port}, ${launcher.api_port_open ? "open" : "closed"}`], ["Page port", `${launcher.frontend_port}, ${launcher.frontend_port_open ? "open" : "closed"}`], ["Image", [launcher.image_status || "not looked at", launcher.image_tag].filter(Boolean).join(", ")], ["Compose file", launcher.compose_exists ? launcher.compose_file : "missing"], ["Settings file", launcher.env_exists ? launcher.env_file : "missing"]]} />
      </div> : null}
    </details>
  );
}

export function Launch({ act, busy, job, starting, state }: { act: Act; busy: string; job: FleetLaunchJob | null; starting: boolean; state: BootstrapState }) {
  const [logs, setLogs] = useState<ProductLogs | null>(null);
  const earlier = state.fleet_launch_history.state === "observed" ? state.fleet_launch_history.value.filter((item) => item.id !== job?.id).slice(0, 4) : [];
  const held = Boolean(busy) || starting || !state.launcher.available;
  const start = (name: string, label: string, work: typeof startFirstStack, main = false) => <button className="comb-button" data-main={main || undefined} data-small disabled={held} onClick={() => void act(name, label, work)} type="button">{busy === name ? "Working…" : label}</button>;
  async function showLogs(slug: string) {
    try {
      setLogs(await fetchProductLogs(slug));
    } catch (cause) {
      tell("bad", "The log could not be read", messageOf(cause));
    }
  }
  return (
    <>
      <div className="comb-actions">{start("ready", "Start what is ready", startReadyFleet, true)}{start("all", "Start everything", startAllFleet)}{start("first", "Start the first stack", startFirstStack)}{start("stop", "Stop the first stack", stopFirstStack)}</div>
      {state.launcher.available ? null : <p className="comb-fine">These need the launcher.</p>}
      {job?.steps.length ? <ul className="comb-evidence">{job.steps.map((step) => <li data-product={step.slug} key={step.slug}><State tone={TONES[step.lifecycle.state]}>{step.title}: {words(step.lifecycle.state)}</State><p>{step.message || ("reason" in step.lifecycle ? step.lifecycle.reason : "")}</p></li>)}</ul> : null}
      <details className="comb-more-checks"><summary>Each product on its own</summary>{state.products.map((product) => <Product act={act} busy={busy} key={product.runtime.slug} onLogs={() => void showLogs(product.runtime.slug)} product={product} />)}</details>
      {earlier.length ? <details className="comb-more-checks"><summary>Earlier starts</summary><ul className="comb-evidence">{earlier.map((item) => <li key={item.id}><State tone={jobTone(item)[1]}>{words(item.lifecycle.state)}</State> {when(item.created_at)}<p>{item.summary}</p><p className="comb-fine comb-path">{item.id}</p></li>)}</ul></details> : null}
      {logs ? <Dialog onClose={() => setLogs(null)} title={`The log of ${logs.title}`}><p className="comb-fine">The last 160 lines at most.</p><pre className="comb-pre" tabIndex={0}>{logs.logs || "It wrote nothing."}</pre></Dialog> : null}
    </>
  );
}
