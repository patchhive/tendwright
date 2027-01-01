// A streak of failed runs is an incident. The next success closes it.
import { useMemo, useState } from "react";
import { BookOpenCheck } from "lucide-react";
import { Dialog, EmptyNote, MoreList, Panel, PanelHead, PanelTabs, Row, State } from "@patchhivehq/ui";

import { PRODUCTS, RUNS } from "@/lib/hive-data";
import { deriveIncidents, recoveryWords, runEvidenceGap, type Incident } from "@/lib/hive-extra";
import type { LiveSuite } from "@/lib/live-sync";
import { slugForId } from "@/lib/product-slugs";
import { fetchRunbookRuns, runProductRunbook, type RunbookRun } from "@/lib/runbooks";
import { go } from "@/shell/address";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { Evidence, Head, ProductMark, ReadNote, age, count, nameOf, useRead, when } from "./parts";
import { Postmortem } from "./postmortem";

const STEP_TONES: Record<string, string> = { ok: "good", warn: "warn", degraded: "warn", fail: "bad", failed: "bad", skipped: "neutral" };

const minutes = (value: number) => (value < 60 ? `${Math.max(1, value)} min` : value < 2880 ? `${Math.floor(value / 60)} h ${value % 60} min` : `${Math.round(value / 1440)} days`);
const lasted = (incident: Incident) => minutes(Math.round(((incident.to ? Date.parse(incident.to) : Date.now()) - Date.parse(incident.from)) / 60_000));

function Steps({ run }: { run: RunbookRun }) {
  return <ol className="comb-evidence">{run.steps.map((step) => <li key={step.id}><State tone={STEP_TONES[step.status]}>{step.label}</State><p>{step.message}{step.remote_status === null ? "" : ` (HTTP ${step.remote_status})`}</p>{step.evidence ? <Evidence label="Evidence" value={step.evidence} /> : null}</li>)}</ol>;
}

/** Checks one specialist without changing anything. */
export function RunbookDialog({ onClose, onDone, slug }: { onClose: () => void; onDone?: () => void; slug: string }) {
  const [run, setRun] = useState<RunbookRun | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const name = nameOf(slug);
  async function check() {
    setBusy(true);
    setProblem("");
    const result = await runProductRunbook(slug);
    setBusy(false);
    if (!result.run) return setProblem(result.message);
    setRun(result.run);
    remember({ kind: "info", title: `Checked ${name}`, detail: result.run.summary });
    onDone?.();
  }
  return (
    <Dialog onClose={onClose} title={`Runbook: ${name}`}>
      <p>The runbook runs read-only health checks against {name} and saves the results. It restarts and changes nothing.</p>
      {run ? <><div><State tone={STEP_TONES[run.status]}>{run.status}</State></div><p>{run.summary}</p><Steps run={run} /></> : null}
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      <div className="comb-actions"><button className="comb-button" data-main disabled={busy} onClick={check} type="button"><BookOpenCheck aria-hidden="true" size={15} />{busy ? "Checking…" : run ? "Check again" : "Run the checks"}</button><button className="comb-button" onClick={onClose} type="button">Close</button></div>
    </Dialog>
  );
}

function Runbooks() {
  const read = useRead(fetchRunbookRuns, 15_000);
  const [slug, setSlug] = useState("");
  const [shown, setShown] = useState("");
  const selected = read.data?.find((run) => run.id === shown);
  const names = PRODUCTS.map((product) => ({ name: product.name, slug: slugForId(product.id) }));
  return (
    <Panel>
      <PanelHead note="Each runbook is a set of read-only checks" title="Runbook history">
        <select aria-label="Check a specialist" className="comb-repository" onChange={(event) => setSlug(event.target.value)} value=""><option value="">Check a specialist…</option>{names.map((product) => <option key={product.slug} value={product.slug}>{product.name}</option>)}</select>
      </PanelHead>
      <ReadNote of="Runbook history" read={read} />
      {read.data ? <MoreList empty="No specialist has been checked yet." first={10} items={read.data} noun="checks" renderItem={(run: RunbookRun) => <Row data-product={run.product_slug} detail={`${age(run.started_at)}. ${run.summary}`} end={<State tone={STEP_TONES[run.status]}>{run.status}</State>} key={run.id} mark={<ProductMark slug={run.product_slug} />} onClick={() => setShown(run.id)} title={run.product_title} />} /> : null}
      {selected ? <Dialog onClose={() => setShown("")} title={`${selected.product_title}, ${when(selected.started_at)}`}><div><State tone={STEP_TONES[selected.status]}>{selected.status}</State></div><p>{selected.summary}</p><Steps run={selected} /></Dialog> : null}
      {slug ? <RunbookDialog onClose={() => setSlug("")} onDone={() => void read.refresh()} slug={slug} /> : null}
    </Panel>
  );
}

function IncidentCard({ incident, name, slug }: { incident: Incident; name: string; slug: string }) {
  const [checking, setChecking] = useState(false);
  const failures = RUNS.filter((run) => run.slug === slug && run.status === "failed" && Date.parse(run.startedAt) >= Date.parse(incident.from) && (!incident.to || Date.parse(run.startedAt) < Date.parse(incident.to)));
  return (
    <li className="incident" data-product={slug} data-tone={incident.to ? "good" : incident.severity === "crit" ? "bad" : "warn"}>
      <header><span className="comb-row-mark"><ProductMark slug={slug} /></span><div><h3>{name}: {incident.summary}</h3><p>Began {age(incident.from)}. {incident.to ? `Took ${lasted(incident)} to recover.` : `Open for ${lasted(incident)}.`}</p></div><State tone={incident.to ? "good" : incident.severity === "crit" ? "bad" : "warn"}>{incident.to ? "recovered" : incident.severity === "crit" ? "repeated failures" : "open"}</State></header>
      {incident.resolution ? <p className="comb-fine">{incident.resolution}. The cause was not recorded.</p> : null}
      {failures.length > 1 ? <details className="comb-more-checks"><summary>{count(failures.length, "failed run")}{failures.length < incident.failures ? ` of ${incident.failures}` : ""}, each with its reason</summary><ul className="comb-evidence">{failures.map((run) => <li key={run.id}><a href={`/control/?run=${encodeURIComponent(run.id)}#runs`}>{run.capability}</a>, {when(run.startedAt)}<p>{run.summary || "It gave no reason."}</p></li>)}</ul></details> : failures[0]?.summary ? <p className="comb-fine">{failures[0].summary}</p> : null}
      <div className="comb-actions">
        {failures[0] ? <a className="comb-button" data-small href={`/control/?run=${encodeURIComponent(failures[0].id)}#runs`}>See the last failure</a> : null}
        <button className="comb-button" data-small onClick={() => setChecking(true)} type="button"><BookOpenCheck aria-hidden="true" size={14} />Check {name}</button>
      </div>
      <Postmortem incident={incident} name={name} />
      {checking ? <RunbookDialog onClose={() => setChecking(false)} slug={slug} /> : null}
    </li>
  );
}

export function Incidents({ live, tab }: { live: LiveSuite; tab: string }) {
  const incidents = useMemo(() => deriveIncidents(RUNS, PRODUCTS), [live.version]);
  const open = incidents.filter((incident) => !incident.to);
  const gap = live.version ? runEvidenceGap(PRODUCTS) : "";
  const product = (id: string) => PRODUCTS.find((item) => item.id === id);
  const title = !live.version ? "Incidents" : open.length ? `${[...new Set(open.map((incident) => product(incident.productId)?.name ?? incident.productId))].slice(0, 2).join(open.length > 2 ? ", " : " and ")}${open.length > 2 ? ` and ${open.length - 2} more` : ""} ${open.every((incident) => incident.failures === 1) ? "failed on the last run" : open.length === 1 ? "keeps failing" : "keep failing"}` : gap ? "No incident among the runs that could be read" : "No open incident";
  return (
    <>
      <Head label="Incidents" title={title}>A specialist whose newest run failed has an open incident. Its next successful run closes it.{" "}{recoveryWords(incidents, minutes)}</Head>
      {live.error ? <p className="comb-notice" data-tone="bad" role="alert"><b>Runs could not be read.</b> {live.error}</p> : null}
      {gap ? <p className="comb-notice" data-tone="warn" role="status">{gap}</p> : null}
      <div className="section-tabs"><PanelTabs active={tab || "incidents"} label="Incidents" onChange={(id) => go(id === "runbooks" ? "/control/#runbook-history" : "/control/#incidents")} tabs={[{ id: "incidents", label: "Incidents", count: live.version ? incidents.length : null }, { id: "runbooks", label: "Runbook history" }]} /></div>
      {tab === "runbooks" ? <Runbooks /> : live.version ? incidents.length ? <ol className="incidents">{incidents.map((incident) => <IncidentCard incident={incident} key={incident.id} name={product(incident.productId)?.name ?? incident.productId} slug={slugForId(incident.productId)} />)}</ol> : <Panel><EmptyNote>{gap ? "No failed run among those that could be read." : "None of the newest runs failed."}</EmptyNote></Panel> : live.error ? null : <p className="comb-fine" role="status">Reading…</p>}
    </>
  );
}
