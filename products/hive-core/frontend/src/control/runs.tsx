// Everything the specialists did, and when they do it.
import { useState } from "react";
import { Dialog, EmptyNote, Facts, ListControls, MoreList, Panel, PanelHead, PanelTabs, Row, State, useSavedDashboardViews } from "@patchhivehq/ui";
import { inRepository } from "@patchhivehq/ui/repository-choice";
import { productAddress } from "@patchhivehq/ui/suite-products";
import { Sparkles } from "lucide-react";

import { explainFailure } from "@/lib/ai.functions";
import { PRODUCTS, RUNS, type RunEvent } from "@/lib/hive-data";
import { runEvidenceGap } from "@/lib/hive-extra";
import { runAnomalyZ, runHeatmap } from "@/lib/hive-metrics";
import type { LiveSuite } from "@/lib/live-sync";
import { extractLogLines, fetchRunDetail } from "@/lib/run-detail";
import { buildPayload } from "@/lib/run-failure";
import { go } from "@/shell/address";
import { messageOf, tell } from "@/shell/notices";
import { CopyText } from "./copy";
import { Evidence, Head, ProductMark, age, count, nameOf, useRead, when } from "./parts";
import { Reach } from "./wiring";

export const RUN_TONES: Record<string, string> = { completed: "good", failed: "bad", running: "run", queued: "neutral", standby: "neutral", held: "warn", cancelled: "warn", skipped: "neutral", unknown: "neutral" };
const DAY = 86_400_000;
const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export function duration(ms: number | null): string {
  if (ms === null) return "no duration";
  if (ms < 1000) return `${ms} ms`;
  const seconds = Math.round(ms / 1000);
  return seconds < 90 ? `${seconds} s` : seconds < 5400 ? `${Math.round(seconds / 60)} min` : `${(seconds / 3600).toFixed(1)} h`;
}

/** Only said when enough runs of the same kind were measured to compare with. */
function unusual(run: RunEvent): string {
  const z = runAnomalyZ(run);
  return z !== null && Math.abs(z) > 2 ? (z > 0 ? "much slower than usual" : "much faster than usual") : "";
}

export function RunDialog({ onClose, run }: { onClose: () => void; run: RunEvent }) {
  const read = useRead((signal) => fetchRunDetail(run.slug, run.id, signal), 60_000);
  const [explained, setExplained] = useState("");
  const [busy, setBusy] = useState(false);
  const record = read.data?.detail;
  const known = Boolean(record?.detail_ok && record.detail);
  const logs = known ? extractLogLines(record?.detail) : [];
  const odd = unusual(run);

  async function explain() {
    setBusy(true);
    try {
      const { text } = await explainFailure({
        product: run.product, capability: run.capability, error_code: run.errorCode ?? "", stage: run.stage ?? "", message: run.summary || `${run.product} reported a failed run.`, logs,
        inputs: { run_id: run.id, ...(run.durationMs === null ? {} : { duration_ms: run.durationMs }) },
      });
      setExplained(text);
    } catch (cause) {
      tell("bad", "There is no explanation", messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog onClose={onClose} title={run.capability}>
      <div className="comb-actions"><State tone={RUN_TONES[run.status]}>{run.word}</State>{odd ? <span className="comb-pill" data-tone="warn">{odd}</span> : null}</div>
      {run.summary && run.summary !== run.capability ? <p>{run.summary}</p> : null}
      <Facts facts={[["Specialist", run.product], ["Repository", run.repository ?? "Not about one"], ["Started", run.startedAt ? when(run.startedAt) : null], ["Took", run.durationMs === null ? "Not reported" : duration(run.durationMs)], ...(run.errorCode ? [["Error", run.errorCode] as [string, string]] : []), ...(run.stage ? [["Failed at", run.stage] as [string, string]] : [])]} />
      <div className="comb-actions">
        <a className="comb-button" data-main data-small href={`${productAddress(run.slug)}?run=${encodeURIComponent(run.id)}`}>Open in {run.product}</a>
        <CopyText label="Copy the record" value={known ? record?.detail : buildPayload(run)} />
        {run.status === "failed" ? <button className="comb-button" data-small disabled={!known || busy} onClick={explain} title={known ? undefined : "The specialist kept no record to explain"} type="button"><Sparkles aria-hidden="true" size={14} />{busy ? "Thinking…" : "Explain the failure"}</button> : null}
      </div>
      {explained ? <div className="ask-answer"><b>A draft, written by an AI from the record below</b><p>{explained}</p></div> : null}
      {read.data || read.problem ? known ? <>
        {logs.length ? <div><h3 className="comb-fine">What it wrote down</h3><pre className="comb-pre" tabIndex={0}>{logs.join("\n")}</pre></div> : null}
        <Evidence value={record?.detail} />
      </> : <p className="comb-notice" data-tone="warn">{read.problem || read.data?.message || record?.error || `${run.product} kept no record of this run${record?.detail_path ? ` at ${record.detail_path}` : ""}. What you see above is all there is.`}</p> : <p role="status">Reading its record…</p>}
      <div><h3 className="comb-fine">Who feels it when {run.product} fails</h3><Reach slug={run.slug} /></div>
      <p className="comb-fine comb-path">Run {run.id}</p>
    </Dialog>
  );
}

/** Seven days by twenty-four hours, and how many runs started in each. */
function Volume({ slug, onSlug }: { slug: string; onSlug: (slug: string) => void }) {
  const product = PRODUCTS.find((item) => RUNS.some((run) => run.slug === slug && run.product === item.name));
  const map = runHeatmap(product?.name);
  const most = Math.max(1, ...map.grid.flat());
  const names = [...new Map(RUNS.map((run) => [run.slug, run.product])).entries()].sort(([, left], [, right]) => left.localeCompare(right));
  const note = map.counted ? `${count(map.counted, "run")} since ${when(map.earliest)}, in your time zone${map.undated ? `. ${map.undated} more have no usable time` : ""}` : map.undated ? `${count(map.undated, "run")}, none with a usable time` : "No run to place yet";
  return (
    <Panel>
      <PanelHead note={note} title="When runs start">
        <select aria-label="Specialist" className="comb-repository" onChange={(event) => onSlug(event.target.value)} value={slug}><option value="">Every specialist</option>{names.map(([id, name]) => <option key={id} value={id}>{name}</option>)}</select>
      </PanelHead>
      <div className="week" role="img" aria-label={`Runs by day and hour. ${DAYS.map((day, index) => `${day} ${map.grid[index].reduce((sum, value) => sum + value, 0)}`).join(", ")}.`}>
        <span />{Array.from({ length: 24 }, (_, hour) => <i key={hour}>{hour % 6 ? "" : hour}</i>)}
        {map.grid.flatMap((hours, day) => [<b key={day}>{DAYS[day].slice(0, 3)}</b>, ...hours.map((value, hour) => <span data-runs={value || undefined} key={`${day}-${hour}`} style={value ? { "--heat": `${20 + (value / most) * 80}%` } as React.CSSProperties : undefined} title={`${DAYS[day]}, ${hour}:00: ${count(value, "run")}`} />)])}
      </div>
      <p className="comb-fine comb-after">HiveCore keeps the newest runs of each specialist, so a busy one reaches back less far. The busiest hour here has {count(map.counted ? most : 0, "run")}.</p>
    </Panel>
  );
}

const FIRST = { status: "all", product: "all", code: "all", stage: "all", sort: "newest" };
const options = (all: string, values: (string | null)[], label = (value: string) => value) => [{ value: "all", label: all }, ...[...new Set(values.filter((value): value is string => Boolean(value)))].sort().map((value) => ({ value, label: label(value) }))];

export function Runs({ live, repository, run: wanted, tab }: { live: LiveSuite; repository: string; run: string; tab: string }) {
  const views = useSavedDashboardViews({ storageKey: "hivecore.runs", defaultView: FIRST });
  const [query, setQuery] = useState("");
  const [slug, setSlug] = useState("");
  const view = views.view as typeof FIRST;
  const mine = RUNS.filter((run) => inRepository(run.repository, repository));
  const needle = query.trim().toLowerCase();
  const visible = mine
    .filter((run) => (view.status === "all" || run.status === view.status) && (view.product === "all" || run.slug === view.product) && (view.code === "all" || run.errorCode === view.code) && (view.stage === "all" || run.stage === view.stage))
    .filter((run) => !needle || [run.id, run.capability, run.summary, run.product, run.repository, run.errorCode].join(" ").toLowerCase().includes(needle))
    .sort((left, right) => (view.sort === "longest" ? (right.durationMs ?? -1) - (left.durationMs ?? -1) : view.sort === "oldest" ? Date.parse(left.startedAt) - Date.parse(right.startedAt) : 0));
  const recent = mine.filter((run) => Date.now() - Date.parse(run.startedAt) < DAY);
  const failed = recent.filter((run) => run.status === "failed").length;
  const running = mine.filter((run) => run.status === "running").length;
  const codes = options("Any error", mine.map((run) => run.errorCode));
  const stages = options("Any step", mine.map((run) => run.stage));
  const filters = [
    { key: "status", label: "State", value: view.status, options: options("Any", mine.map((run) => run.status)) },
    { key: "product", label: "Specialist", value: view.product, options: options("All", mine.map((run) => run.slug), nameOf) },
    // Few specialists name an error or the step it happened in, so these wait until one does.
    ...(codes.length > 1 ? [{ key: "code", label: "Error", value: view.code, options: codes }] : []),
    ...(stages.length > 1 ? [{ key: "stage", label: "Failed at", value: view.stage, options: stages }] : []),
  ];
  const gap = live.version ? runEvidenceGap(PRODUCTS) : "";
  const open = RUNS.find((run) => run.id === wanted);
  const title = !live.version ? "Runs" : failed ? `${count(failed, "run")} failed in the last day` : running ? `${count(running, "run is", "runs are")} going on now` : recent.length ? `${count(recent.length, "run")} in the last day, and none failed` : "No runs in the last day";
  return (
    <>
      <Head label="Runs" title={title}>{repository ? `Only runs about ${repository}.` : "Every specialist's newest runs. The list reads itself again every ten seconds."}</Head>
      {live.error ? <p className="comb-notice" data-tone="bad" role="alert"><b>Runs could not be read just now.</b> {live.error}</p> : live.version ? null : <p className="comb-fine" role="status">Reading…</p>}
      {gap ? <p className="comb-notice" data-tone="warn" role="status">{gap}</p> : null}
      {live.version && wanted && !open ? <p className="comb-notice" data-tone="warn" role="status">Run {wanted} is not among the newest runs, so it cannot be opened here. Its specialist may still have it.</p> : null}
      {live.version ? <>
        <div className="section-tabs"><PanelTabs active={tab || "list"} label="Runs" onChange={(id) => go(id === "volume" ? "/control/#heatmap" : "/control/#runs")} tabs={[{ id: "list", label: "Newest runs", count: mine.length }, { id: "volume", label: "When runs start" }]} /></div>
        {tab === "volume" ? <Volume onSlug={setSlug} slug={slug} /> : (
          <Panel>
            <PanelHead note={`${visible.length} of ${mine.length} shown`} title="Newest runs" />
            <ListControls filters={filters} onQuery={setQuery} onReset={() => { views.resetView(); setQuery(""); }} query={query} searchLabel="Search title, repository or run id" sortOptions={[{ value: "newest", label: "Newest first" }, { value: "oldest", label: "Oldest first" }, { value: "longest", label: "Longest first" }]} views={views} />
            {mine.length ? <MoreList empty="No run matches." first={12} items={visible} noun="runs" renderItem={(run: RunEvent) => {
              const odd = unusual(run);
              return <Row data-product={run.slug} detail={<>{[run.product, run.repository !== run.capability && run.repository, age(run.startedAt), duration(run.durationMs), odd].filter(Boolean).join(", ")}{run.summary && run.summary !== run.capability ? <span className="one-line">{run.summary}</span> : null}</>} end={<State tone={RUN_TONES[run.status]}>{run.word}</State>} key={`${run.slug}-${run.id}`} mark={<ProductMark slug={run.slug} />} onClick={() => go(`/control/?run=${encodeURIComponent(run.id)}#runs`)} title={run.capability} />;
            }} resetKey={`${needle}|${JSON.stringify(view)}|${repository}`} /> : <EmptyNote>{repository ? `No specialist has a run about ${repository}.` : "No specialist has run yet. Open one to start."}</EmptyNote>}
          </Panel>
        )}
      </> : null}
      {open ? <RunDialog key={open.id} onClose={() => go("/control/#runs")} run={open} /> : null}
    </>
  );
}
