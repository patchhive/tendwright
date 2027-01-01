import { useEffect, useState } from "react";
import { Play } from "lucide-react";
import { AppFrame, EmptyNote, Hero, PageFooter, Panel, PanelTabs, RepositoryPicker, Row, SearchField, State, StatTiles, StatusDot, age } from "@patchhivehq/ui";
import { ProductIcon } from "@patchhivehq/ui/honeycomb";
import { productWord } from "@patchhivehq/ui/sidebar";
import { useRepositoryChoice } from "@patchhivehq/ui/repository-choice";
import { SUITE_PRODUCTS, productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";
import { useSuiteHome, type SuiteHome } from "@patchhivehq/ui/suite-home";

import { StopNotice } from "@/shell/emergency";
import { resumeWork } from "@/shell/pause";
import { SECTIONS } from "@/shell/sections";
import { Shell, ShellBar } from "@/shell/shell";
import { Comb } from "./comb";
import { countRuns, countAttention, countStatuses, delay, jobEntries, needsYou, onlyRepository, repositoriesOf, runEntry, unreadParts, type Entry } from "./overview";
import { readGitHub, type GitHubConnection } from "./setup-api";
import { Ticker } from "./ticker";

const CORE = suiteProduct("hive-core");

type Tab = "needs-you" | "activity" | "specialists";
type Filter = "" | "running" | "queued" | "completed";

/** The suite reading is all that this page shows, and the shell reads that one itself. */
const nothing = () => {};

const matches = (query: string, ...texts: (string | null)[]) => texts.join(" ").toLowerCase().includes(query.trim().toLowerCase());

function EntryRow({ entry }: { entry: Entry }) {
  if (entry.runs) {
    return (
      <details className="entry-group" data-product={entry.product}>
        <summary><Row detail={<span className="entry-detail">{[entry.at && `last ${age(entry.at)}`, entry.detail].filter(Boolean).join(" · ")}</span>} end={<State tone={entry.tone}>{entry.state}</State>} mark={<ProductIcon product={suiteProduct(entry.product) ?? CORE} size={20} />} title={entry.title} /></summary>
        {entry.runs.map((run) => <EntryRow entry={run} key={run.key} />)}
        {entry.unlisted ? <p className="comb-fine">{entry.runs.length ? `${entry.unlisted} more, older than these.` : "None of them is among the newest runs."} <a href={productAddress(entry.product)}>Open {suiteProduct(entry.product)?.name}</a></p> : null}
      </details>
    );
  }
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
    return product && matches(query, known.name, known.job, productWord(product)) ? [{ known, product }] : [];
  });
  if (!rows.length) return <EmptyNote>{query ? "No specialist matches." : "No specialist is switched on. Switch some on under Controls."}</EmptyNote>;
  return rows.map(({ known, product }) => (
    <Row
      data-product={known.slug}
      detail={`${known.job} · ${delay(product)} · ${product.counts ? `${product.counts.started}${product.counts.at_least ? "+" : ""} runs in 24 hours` : "runs unknown"}${product.counts?.failed ? `, ${product.counts.failed} failed` : ""}`}
      end={<span className="status-words"><StatusDot word={productWord(product)} /><span aria-hidden="true">{productWord(product)}</span></span>}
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
    ["Healthy", statuses.healthy], ["Degraded", statuses.degraded], ["Failing", statuses.failing], ["Down", statuses.down], ["Unknown", statuses.unknown],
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
            { id: "needs-you", label: "Needs attention", count: unread.length === 2 && !needs.length ? null : needs.length },
            { id: "activity", label: "Activity" },
            { id: "specialists", label: "Specialists", count: enabled.length },
          ]}
        />
        <SearchField label="Search this list" onChange={setQuery} value={query} />
      </div>
      {tab === "needs-you" && unread.length ? <p className="comb-notice" data-tone="warn" role="status">The {unread.join(" and ")} could not be read, so this list may be incomplete.</p> : null}
      {filter ? <p className="lists-filter"><span className="comb-fine">Showing {filter} runs only.</span><button className="comb-button" data-small onClick={() => onFilter("")} type="button">Show all</button></p> : null}
      {tab === "specialists" ? <>
        <dl className="comb-facts fleet-facts">{facts.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value ?? "Unknown"}</dd></div>)}</dl>
        <Specialists home={home} query={query} />
      </> : entries.length ? entries.map((entry) => <EntryRow entry={entry} key={entry.key} />) : (
        <EmptyNote>{query ? "Nothing matches." : tab === "needs-you" ? (unread.length ? "Nothing else needs attention." : "Nothing needs attention right now.") : filter ? "None of the newest runs match." : repository ? `None of the newest runs are about ${repository}.` : "No specialist has run yet. Open one to start."}</EmptyNote>
      )}
      {tab === "activity" && home.runs.length ? <p className="comb-fine lists-end">The newest runs of each specialist. <a href="/control/#runs">Open all runs</a></p> : null}
    </Panel>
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
  const [github, setGitHub] = useState<GitHubConnection | null>(null);
  const specialists = suite.products.filter((product) => product.enabled && product.slug !== "hive-core");
  const paused = home?.pause;
  const stopped = home?.emergency_stop;

  useEffect(() => {
    document.documentElement.dataset.product = "hive-core";
    readGitHub().then(setGitHub, () => {});
  }, []);

  function show(next: Tab, only: Filter = "") {
    setTab(next);
    setFilter(only);
  }

  const needs = home && countAttention(home);
  const waiting = home && countRuns(home, "waiting");
  const complete = home && countRuns(home, "completed");
  const tiles = home ? [
    { label: "Needs attention", tone: "warn", ...needs, active: tab === "needs-you", onClick: () => show("needs-you") },
    { label: "Running", tone: "run", value: home.working.length, active: filter === "running", onClick: () => show("activity", "running") },
    { label: "Queued", tone: "neutral", ...waiting, active: filter === "queued", onClick: () => show("activity", "queued") },
    { label: "Completed", tone: "good", ...complete, note: [complete?.note, "in 24 hours"].filter(Boolean).join(", "), active: filter === "completed", onClick: () => show("activity", "completed") },
  ] : [];
  const words = specialists.length === 1 ? "One specialist" : `${specialists.length} specialists`;

  return (
    <Shell onRefresh={nothing} suite={suite}>
    <AppFrame
      activeSection="deck"
      header={<>
        <RepositoryPicker chosen={repository} names={suite.home ? repositoriesOf(suite.home) : []} onChoose={chooseRepository} />
        <div className="comb-target"><small>{home?.observed_at ? `Last checked ${age(home.observed_at)}` : ""}</small></div>
        <ShellBar />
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
        {stopped ? <StopNotice reason={stopped} /> : paused ? <div className="comb-notice notice-action" data-tone="bad" role="status"><span><b>New work is paused.</b> {paused}</span><button className="comb-button" data-small onClick={() => void resumeWork({ scope: "suite" }, () => void refresh())} type="button">Resume</button></div> : null}
        {home && stopped === null ? <div className="comb-notice" data-tone="warn" role="status">HiveCore could not read whether the emergency stop is on.</div> : null}
        {home && paused === null ? <div className="comb-notice" data-tone="warn" role="status">HiveCore could not read whether work is paused.</div> : null}
        {github && !github.login ? <div className="comb-notice notice-action" data-tone="warn" role="status"><span>{github.configured ? "GitHub rejected the token, so most specialists cannot work." : "GitHub is not connected yet, so most specialists have nothing to read."}</span><a className="comb-button" data-small href="/?setup=github">Connect GitHub</a></div> : null}
        {suite.failed ? <div className="comb-notice notice-action" data-tone="bad" role="alert"><span>HiveCore is not reachable, so its numbers and lists are unknown. This page retries automatically.</span><button className="comb-button" data-small onClick={refresh} type="button">Retry now</button></div> : null}
        {home ? <><Ticker entries={[...jobEntries(home), ...home.runs.map(runEntry)].slice(0, 12)} /><StatTiles tiles={tiles} /><Lists filter={filter} home={home} onFilter={setFilter} onTab={setTab} repository={repository} tab={tab} /></> : suite.failed ? null : <p className="comb-fine" role="status">Checking the specialists…</p>}
        <PageFooter job="suite control plane" name="HiveCore" />
      </main>
    </AppFrame>
    </Shell>
  );
}
