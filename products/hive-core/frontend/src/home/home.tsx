import { useEffect, useState } from "react";
import {
  Activity, ClipboardCheck, Command, Coins, FileClock, Flame, ListTodo, MessagesSquare, OctagonPause, Play, Radar, Radio, Settings,
} from "lucide-react";
import { AppFrame, Dialog, EmptyNote, Hero, Panel, PanelTabs, RepositoryPicker, Row, SearchField, State, StatTiles, StatusDot, age } from "@patchhivehq/ui";
import { ProductIcon } from "@patchhivehq/ui/honeycomb";
import { statusWord } from "@patchhivehq/ui/sidebar";
import { useRepositoryChoice } from "@patchhivehq/ui/repository-choice";
import { SUITE_PRODUCTS, productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";
import { useSuiteHome, type SuiteHome } from "@patchhivehq/ui/suite-home";

import { pauseSuite, resumeSuite } from "@/lib/control-plane";
import { Comb } from "./comb";
import { Problem, messageOf } from "./frame";
import { countRuns, countStatuses, countWaitingForYou, delay, jobEntries, needsYou, onlyRepository, repositoriesOf, runEntry, unreadParts, type Entry } from "./overview";
import { readGitHub, type GitHubConnection } from "./setup-api";

const CORE = suiteProduct("hive-core");

const SECTIONS = [
  { id: "deck", label: "Command deck", icon: Command, href: "/#home" },
  { id: "approvals", label: "Approvals", icon: ClipboardCheck },
  { id: "runs", label: "Runs", icon: Activity },
  { id: "suite-runs", label: "Suite runs", icon: Play },
  { id: "mandates", label: "Mandates", icon: Radar },
  { id: "ledger", label: "Work ledger", icon: ListTodo },
  { id: "engagements", label: "Engagements", icon: MessagesSquare },
  { id: "incidents", label: "Incidents", icon: Flame },
  { id: "registry", label: "Fleet", icon: Radio },
  { id: "controls", label: "Controls", icon: Settings },
  { id: "tokens", label: "Setup", icon: Coins },
  { id: "audit", label: "Change log", icon: FileClock },
].map((section) => ({ href: `/control/#${section.id}`, ...section }));

type Tab = "needs-you" | "activity" | "specialists";
type Filter = "" | "running" | "queued" | "completed";

const matches = (query: string, ...texts: (string | null)[]) => texts.join(" ").toLowerCase().includes(query.trim().toLowerCase());

function EntryRow({ entry }: { entry: Entry }) {
  return (
    <Row
      data-product={entry.product}
      detail={<span className="entry-detail">{[entry.at && age(entry.at), entry.detail].filter(Boolean).join(" · ")}</span>}
      end={<State tone={entry.tone}>{entry.state}</State>}
      href={entry.href}
      mark={<ProductIcon product={suiteProduct(entry.product) ?? CORE} size={20} />}
      title={entry.title}
    />
  );
}

function Specialists({ home, query }: { home: SuiteHome; query: string }) {
  const rows = SUITE_PRODUCTS.flatMap((known) => {
    const product = home.products.find(({ slug, enabled }) => enabled && slug === known.slug && slug !== "hive-core");
    return product && matches(query, known.name, known.job, statusWord(product.status)) ? [{ known, product }] : [];
  });
  if (!rows.length) return <EmptyNote>{query ? "No specialist matches." : "No specialist is switched on. Switch some on under Controls."}</EmptyNote>;
  return rows.map(({ known, product }) => (
    <Row
      data-product={known.slug}
      detail={`${known.job} · ${delay(product)} · ${product.counts ? `${product.counts.started}${product.counts.at_least ? "+" : ""} runs in 24 hours` : "runs unknown"}`}
      end={<span className="status-words"><StatusDot status={product.status} /><span aria-hidden="true">{statusWord(product.status)}</span></span>}
      href={productAddress(known.slug)}
      key={known.slug}
      mark={<ProductIcon product={known} size={20} />}
      title={known.name}
    />
  ));
}

function Lists({ filter, home, onFilter, onTab, repository, tab }: { filter: Filter; home: SuiteHome; onFilter: (filter: Filter) => void; onTab: (tab: Tab) => void; repository: string; tab: Tab }) {
  const [query, setQuery] = useState("");
  const needs = needsYou(home);
  const unread = unreadParts(home);
  const enabled = home.products.filter((product) => product.enabled && product.slug !== "hive-core");
  const runs = home.runs.filter((run) => !filter || run.lifecycle_status === filter || (filter === "queued" && run.lifecycle_status === "standby")).map(runEntry);
  const activity = !filter || filter === "running" ? [...jobEntries(home), ...runs] : runs;
  const entries = (tab === "needs-you" ? needs : activity).filter((entry) => matches(query, entry.title, entry.detail, entry.state));
  const statuses = countStatuses(home);
  const started = countRuns(home, "started");
  const failed = countRuns(home, "failed");
  const facts: [string, string | number | null][] = [
    ["Healthy", statuses.healthy], ["Degraded", statuses.degraded], ["Down", statuses.down], ["Unknown", statuses.unknown],
    ["Runs in 24 hours", started.value], ["Failed in 24 hours", failed.value],
  ];

  return (
    <Panel>
      <div className="lists-head">
        <PanelTabs
          active={tab}
          label="Lists"
          onChange={(id) => { onTab(id as Tab); onFilter(""); setQuery(""); }}
          tabs={[
            { id: "needs-you", label: "Needs you", count: unread.length === 2 && !needs.length ? null : needs.length },
            { id: "activity", label: "Activity" },
            { id: "specialists", label: "Specialists", count: enabled.length },
          ]}
        />
        <SearchField label="Search this list" onChange={setQuery} value={query} />
      </div>
      {tab === "needs-you" && unread.length ? <p className="comb-notice" data-tone="warn" role="status">The {unread.join(" and ")} could not be read, so this list may be incomplete.</p> : null}
      {filter ? <p className="lists-filter"><span className="comb-fine">Only {filter === "queued" ? "waiting" : filter} runs are listed.</span><button className="comb-button" data-small onClick={() => onFilter("")} type="button">Show all</button></p> : null}
      {tab === "specialists" ? <>
        <dl className="comb-facts fleet-facts">{facts.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value ?? "Unknown"}</dd></div>)}</dl>
        <Specialists home={home} query={query} />
      </> : entries.length ? entries.map((entry) => <EntryRow entry={entry} key={entry.key} />) : (
        <EmptyNote>{query ? "Nothing matches." : tab === "needs-you" ? (unread.length ? "Nothing else needs you." : "Nothing needs you right now.") : filter ? "None of the newest runs match." : repository ? `None of the newest runs are about ${repository}.` : "No specialist has run yet. Open one to start."}</EmptyNote>
      )}
      {tab === "activity" && home.runs.length ? <p className="comb-fine lists-end">The newest runs of each specialist. <a href="/control/#runs">Open all runs</a></p> : null}
    </Panel>
  );
}

function PauseDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  async function pause() {
    setBusy(true);
    try {
      await pauseSuite(reason.trim() || "Paused from Tendwright's front page.");
      onDone();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }
  return (
    <Dialog onClose={onClose} title="Pause all work?">
      <p>HiveCore starts nothing new until you resume. Reading and looking around still work.</p>
      <label className="comb-field"><span>Reason (optional)</span><input className="comb-input" onChange={(event) => setReason(event.target.value)} value={reason} /></label>
      <Problem>{problem}</Problem>
      <div className="comb-actions">
        <button className="comb-button" data-danger disabled={busy} onClick={pause} type="button"><OctagonPause aria-hidden="true" size={16} />{busy ? "Pausing…" : "Pause all work"}</button>
        <button className="comb-button" onClick={onClose} type="button">Keep working</button>
      </div>
    </Dialog>
  );
}

/** Tendwright's front page: the honeycomb, four numbers, and what needs someone. */
export function Home() {
  // Often, so that a cell starts and stops with the work.
  const suite = useSuiteHome(true, 4_000);
  const { refresh } = suite;
  const [repository, chooseRepository] = useRepositoryChoice();
  const home = suite.home && onlyRepository(suite.home, repository);
  const [tab, setTab] = useState<Tab>("needs-you");
  const [filter, setFilter] = useState<Filter>("");
  const [pausing, setPausing] = useState(false);
  const [problem, setProblem] = useState("");
  const [github, setGitHub] = useState<GitHubConnection | null>(null);
  const specialists = suite.products.filter((product) => product.enabled && product.slug !== "hive-core");
  const paused = home?.pause;

  useEffect(() => {
    document.documentElement.dataset.product = "hive-core";
    readGitHub().then(setGitHub, () => {});
  }, []);

  function show(next: Tab, only: Filter = "") {
    setTab(next);
    setFilter(only);
  }
  async function resume() {
    setProblem("");
    try {
      await resumeSuite();
      await refresh();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  const needs = home && countWaitingForYou(home);
  const waiting = home && countRuns(home, "waiting");
  const complete = home && countRuns(home, "completed");
  const tiles = home ? [
    { label: "Needs review", tone: "warn", ...needs, active: tab === "needs-you", onClick: () => show("needs-you") },
    { label: "Running", tone: "run", value: home.working.length, active: filter === "running", onClick: () => show("activity", "running") },
    { label: "Waiting", tone: "neutral", ...waiting, active: filter === "queued", onClick: () => show("activity", "queued") },
    { label: "Complete", tone: "good", ...complete, note: complete?.note ?? "in 24 hours", active: filter === "completed", onClick: () => show("activity", "completed") },
  ] : [];
  const words = specialists.length === 1 ? "One specialist" : `${specialists.length} specialists`;

  return (
    <AppFrame
      activeSection="deck"
      header={<>
        <RepositoryPicker chosen={repository} names={suite.home ? repositoriesOf(suite.home) : []} onChoose={chooseRepository} />
        <div className="comb-target"><small>{home?.observed_at ? `Specialists last asked ${age(home.observed_at)}` : ""}</small></div>
        {home && paused === "" ? <button aria-label="Pause all work" className="comb-button" data-danger data-small onClick={() => setPausing(true)} type="button"><OctagonPause aria-hidden="true" size={16} /><span className="pause-words">Pause all work</span></button> : null}
      </>}
      name="HiveCore"
      productKey="hive-core"
      sections={SECTIONS}
      suite={suite}
    >
      <main className="comb-main">
        <Hero
          actions={<>
            <a className="comb-button" data-main href="/control/#suite-runs"><Play aria-hidden="true" size={15} />Run suite</a>
            <button className="comb-button" onClick={() => show("specialists")} type="button">All specialists</button>
          </>}
          aside={<Comb products={suite.products} working={suite.home?.working ?? []} />}
          icon={(props: { size: number }) => <ProductIcon product={CORE} {...props} />}
          label="Tendwright / Suite control plane"
          title="HiveCore"
        >{suite.products.length ? `${words}. One control plane. Pick a cell to open one, or run the whole suite.` : "One control plane for your specialists."}</Hero>
        {paused ? <div className="comb-notice notice-action" data-tone="bad" role="status"><span><b>All work is paused.</b> {paused}</span><button className="comb-button" data-small onClick={resume} type="button">Resume</button></div> : null}
        {home && paused === null ? <div className="comb-notice" data-tone="warn" role="status">HiveCore could not read whether work is paused.</div> : null}
        {github && !github.login ? <div className="comb-notice notice-action" data-tone="warn" role="status"><span>{github.configured ? "GitHub does not accept the token right now, so most specialists cannot work." : "GitHub is not connected yet, so most specialists have nothing to read."}</span><a className="comb-button" data-small href="/?setup=github">Connect GitHub</a></div> : null}
        <Problem>{problem}</Problem>
        {suite.failed ? <div className="comb-notice notice-action" data-tone="bad" role="alert"><span>HiveCore does not answer, so its numbers and lists are unknown. This page keeps trying.</span><button className="comb-button" data-small onClick={refresh} type="button">Try now</button></div> : null}
        {home ? <><StatTiles tiles={tiles} /><Lists filter={filter} home={home} onFilter={setFilter} onTab={setTab} repository={repository} tab={tab} /></> : suite.failed ? null : <p className="comb-fine" role="status">Asking the specialists…</p>}
        <footer className="comb-footer"><b>HiveCore by PatchHive</b><span>suite control plane</span><span>Autonomous maintenance suite</span></footer>
      </main>
      {pausing ? <PauseDialog onClose={() => setPausing(false)} onDone={() => { setPausing(false); refresh(); }} /> : null}
    </AppFrame>
  );
}
