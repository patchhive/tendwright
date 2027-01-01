// A specialist's page in the Honeycomb look. The config says what it reads, and the product's
// own Workspace draws what only that product can show.
import { useCallback, useEffect, useState } from "react";
import { FileSliders, Gauge, History, Play, ShieldCheck } from "lucide-react";
import { AppFrame } from "./app-frame.jsx";
import { RunField } from "./form-fields.jsx";
import { ProductIcon } from "./honeycomb.jsx";
import { historyUnknown } from "./history-read.js";
import { ListControls, RepositoryPicker } from "./list-controls.jsx";
import { OutsideLink } from "./outside-link.jsx";
import { Dialog, EmptyNote, Hero, Panel, PanelHead, Row, State } from "./page-parts.jsx";
import { suiteProduct } from "./suite-products.js";
import { IN_TENDWRIGHT } from "./tendwright.js";
import { useProductApp } from "./use-product-app.js";
import { StartupCheckList } from "./workspace.jsx";

const SECTION_ICONS = { workspace: Gauge, history: History, checks: ShieldCheck, sources: FileSliders };
export { OutsideLink } from "./outside-link.jsx";

const TONES = { hot: "bad", warn: "warn", ok: "good" };
const DAY = 86_400_000;

export function toneOf(name) {
  return TONES[name] || "neutral";
}

export function age(value) {
  const minutes = Math.floor((Date.now() - new Date(value).getTime()) / 60_000);
  if (Number.isNaN(minutes)) return "at an unknown time";
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 48 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / 1440)} days ago`;
}

/** Text from a server without its Markdown code marks, which a page does not draw. */
export const plainText = (text) => (typeof text === "string" ? text.replaceAll("`", "") : text);

/** Shows a few, then more on request. */
export function MoreList({ empty, first = 6, items, more = 60, noun, renderItem, resetKey }) {
  const [shown, setShown] = useState(first);
  useEffect(() => setShown(first), [first, resetKey]);
  const left = items.length - shown;
  if (!items.length) return <EmptyNote>{empty}</EmptyNote>;
  return (
    <>
      {items.slice(0, shown).map(renderItem)}
      {left > 0 || shown > first ? (
        <div className="comb-more">
          {left > 0 ? <button className="comb-button" data-small onClick={() => setShown(shown + more)} type="button">Show {Math.min(left, more)} more {noun}</button> : null}
          {shown > first ? <button className="comb-button" data-small onClick={() => setShown(first)} type="button">Show fewer</button> : null}
        </div>
      ) : null}
    </>
  );
}

function Finding({ config, item, onClose }) {
  const facts = [
    [config.detailStatusLabel || "Decision", item.status],
    ["Source", item.source || config.name],
    item.runId && ["Run", String(item.runId).slice(0, 8)],
    item.runCreatedAt && ["Recorded", new Date(item.runCreatedAt).toLocaleString()],
    ...(item.facts || []).map((fact) => [fact.label, fact.value ?? "Unknown"]),
  ].filter(Boolean);
  const links = item.links?.length ? item.links : item.link ? [{ label: "Open the source", url: item.link }] : [];
  const evidence = [...new Set((item.evidence || []).map(String))];
  return (
    <Dialog onClose={onClose} title={item.title}>
      <State tone={toneOf(item.tone)}>{item.status}</State>
      <p>{item.summary || "No more detail was returned."}</p>
      {evidence.length ? <div><h3 className="comb-fine">Evidence</h3><ul className="comb-evidence">{evidence.map((line) => <li key={line}>{line}</li>)}</ul></div> : <p className="comb-fine">No evidence was attached to this finding.</p>}
      {item.tags?.length ? <p className="comb-fine">{item.tags.join(", ")}</p> : null}
      <dl className="comb-facts">{facts.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{String(value)}</dd></div>)}</dl>
      {links.length ? <div className="comb-actions">{links.map((link) => <OutsideLink href={link.url} key={link.url}>{link.label || "Open the source"}</OutsideLink>)}</div> : null}
    </Dialog>
  );
}

/** The current run's findings, worst first. `renderItem` draws one in the product's own way. */
export function FindingsPanel({ app, config, renderItem }) {
  return (
    <Panel>
      <PanelHead note={`${app.filtered.length} of ${app.queueTotal} shown`} title={config.queueLabel} />
      <ListControls filters={app.dashboardFilters} onQuery={app.setQuery} onReset={app.showAllQueueItems} query={app.query} searchLabel={config.searchPlaceholder} sortOptions={config.dashboard.sortOptions} views={app.dashboard} />
      <MoreList
        empty={app.hiddenQueueCount
          ? <><span>The search or filters hide {app.hiddenQueueCount === 1 ? "one finding" : `all ${app.hiddenQueueCount} findings`}.</span><button className="comb-button" data-small onClick={app.showAllQueueItems} type="button">Show all findings</button></>
          : app.result ? config.emptyLabel : `${config.name} has not run yet.`}
        first={config.dashboard.initialCount}
        items={app.filtered}
        noun={config.dashboard.itemLabel}
        renderItem={renderItem || ((item) => <Row detail={plainText(item.summary || item.meta)} end={<State tone={toneOf(item.tone)}>{item.status}</State>} key={`${item.id}-${item.title}`} onClick={() => app.open(item)} title={plainText(item.title)} />)}
        resetKey={`${app.result?.id}|${app.query}|${JSON.stringify(app.dashboard.view)}`}
      />
    </Panel>
  );
}

function HistorySection({ app, config }) {
  const { historyDashboard: views, historyQuery, historyRead } = app;
  const unknown = historyUnknown(historyRead);
  const reset = () => { views.resetView(); app.setHistoryQuery(""); };
  return (
    <Panel>
      <PanelHead note={unknown ? "The number of saved runs is unknown" : `${app.filteredHistory.length} of ${app.history.length} shown`} title="Saved runs">
        <button className="comb-button" data-small disabled={app.loading} onClick={() => app.refresh(false)} type="button">{app.loading ? "Refreshing…" : "Refresh"}</button>
      </PanelHead>
      <ListControls filters={app.historyFilters} onQuery={app.setHistoryQuery} onReset={reset} query={historyQuery} searchLabel={config.historyDashboard.searchPlaceholder} sortOptions={config.historyDashboard.sortOptions} views={views} />
      <MoreList
        empty={unknown ? "Saved runs could not be read." : app.history.length ? "No saved run matches this view." : app.repository ? `${config.name} has no saved run for ${app.repository}.` : `${config.name} has not run yet.`}
        first={config.historyDashboard.initialCount}
        items={app.filteredHistory}
        noun="runs"
        renderItem={(entry) => (
          <Row
            detail={<>{config.historySummary?.(entry)}<br />{[new Date(entry.created_at).toLocaleString(), config.historyIdentity?.(entry), config.historyMeta?.(entry)].filter(Boolean).join(" · ")}</>}
            end={(config.historyBadges?.(entry) || []).slice(0, 1).map((badge) => <State key={badge.label} tone={toneOf(badge.tone)}>{badge.label}</State>)}
            key={entry.id}
            onClick={() => app.load(entry.id)}
            title={config.historyTitle(entry)}
          />
        )}
        resetKey={`${historyQuery}|${JSON.stringify(views.view)}`}
      />
    </Panel>
  );
}

/** Alone, a product keeps the others out of sight until someone asks. */
export function StartupPanel({ checks, loading, onRefresh }) {
  const unconnected = IN_TENDWRIGHT ? [] : checks.filter((check) => check.code === "optional_connection");
  return (
    <Panel>
      <PanelHead note="What the server checked when it started, or when its settings last changed" title="Startup checks">
        <button className="comb-button" data-small disabled={loading} onClick={onRefresh} type="button">{loading ? "Refreshing…" : "Refresh"}</button>
      </PanelHead>
      <StartupCheckList checks={checks.filter((check) => !unconnected.includes(check))} />
      {unconnected.length ? <details className="comb-more-checks"><summary>Optional connections not in use ({unconnected.length})</summary><StartupCheckList checks={unconnected} /></details> : null}
    </Panel>
  );
}

function ChecksSection({ app, config }) {
  const { ChecksDetails } = config;
  const { health } = app;
  return (
    <div className="comb-split">
      <StartupPanel checks={app.checks} loading={app.loading} onRefresh={() => app.refresh(false)} />
      <div className="comb-stack">
        <Panel>
          <PanelHead title="Server"><State tone={health.status === "ok" ? "good" : health.status ? "warn" : "neutral"}>{health.status || "unknown"}</State></PanelHead>
          <dl className="comb-facts">
            <div><dt>Database</dt><dd>{health.db_ok === undefined ? "Unknown" : health.db_ok ? "Ready" : "Not available"}</dd></div>
            <div><dt>{app.connectionName}</dt><dd>{app.connectionValue}</dd></div>
            <div><dt>Saved runs</dt><dd>{historyUnknown(app.historyRead) ? "Unknown" : app.allHistory.length}</dd></div>
          </dl>
        </Panel>
        {ChecksDetails ? <ChecksDetails checks={app.checks} health={health} history={app.allHistory} /> : null}
      </div>
    </div>
  );
}

function SettingsSection({ app, config, onRun }) {
  const { SourcesDetails } = config;
  return (
    <div className="comb-split">
      <Panel>
        <PanelHead title={config.formTitle} />
        <form onSubmit={(event) => { event.preventDefault(); onRun(); }}>
          <div className="comb-form">{app.formFields.map((field) => <RunField field={field} form={app.form} inputRef={app.inputRef} key={field.key} setForm={app.setForm} />)}</div>
          <button className="comb-button" data-main disabled={app.running || !app.canRun} type="submit">{app.running ? config.runningLabel : config.runLabel}</button>
        </form>
      </Panel>
      <div className="comb-stack">
        <Panel><PanelHead title={app.connectionLabel} /><p className="comb-fine">{config.sourceHelp}</p></Panel>
        {SourcesDetails ? <SourcesDetails health={app.health} /> : null}
      </div>
    </div>
  );
}

/** How many of this product's own runs failed in the last day. */
export function useFailedRuns(apiBase, fetcher, result) {
  const [failed, setFailed] = useState(0);
  useEffect(() => {
    if (IN_TENDWRIGHT) return;
    fetcher(`${apiBase}/runs`)
      .then((response) => (response.ok ? response.json() : { runs: [] }))
      .then(({ runs = [] }) => setFailed(runs.filter((run) => run.lifecycle_status === "failed" && Date.now() - new Date(run.created_at) < DAY).length))
      .catch(() => {});
  }, [apiBase, fetcher, result]);
  return failed;
}

export function ProductPage({ apiBase, auth, config, fetcher }) {
  const picksRepository = config.requiresRepo !== false;
  const app = useProductApp({ apiBase, config, fetcher, picksRepository });
  const { activeTab, health, result, running } = app;
  const { Workspace } = config;
  const icon = useCallback((props) => <ProductIcon product={suiteProduct(config.productKey)} {...props} />, [config.productKey]);
  const failedRuns = useFailedRuns(apiBase, fetcher, result);
  const own = config.extraTabs || [];
  const rank = (id) => (config.sectionOrder?.includes(id) ? config.sectionOrder.indexOf(id) : 99);
  const sections = app.tabs
    .map((tab) => ({ icon: own.find((extra) => extra.id === tab.id)?.icon || SECTION_ICONS[tab.id], ...tab, label: tab.id === "sources" ? "Scan settings" : tab.label }))
    .sort((left, right) => rank(left.id) - rank(right.id));
  const section = sections.find((tab) => tab.id === activeTab);
  const Own = own.find((extra) => extra.id === activeTab)?.Section;
  const home = activeTab === "workspace";
  // A product can answer its question in the headline instead of saying its own name.
  const headline = home ? config.headline?.(app) : null;
  const verified = Boolean(health.github_ready || health.github?.token_verified);
  const place = IN_TENDWRIGHT ? "Tendwright" : "PatchHive";
  const runButton = <button className="comb-button" data-main disabled={running} onClick={app.run} type="button"><Play aria-hidden="true" size={15} />{running ? config.runningLabel : config.runLabel}</button>;

  useEffect(() => { document.documentElement.dataset.product = config.productKey; }, [config.productKey]);

  return (
    <AppFrame
      activeSection={activeTab}
      failedRuns={failedRuns}
      header={<>
        {picksRepository ? <RepositoryPicker chosen={app.repository} names={[...app.allHistory.map((entry) => entry.repo), result?.repo]} onChoose={app.chooseRepository} onOther={app.enterRepository} /> : null}
        <div className="comb-target">{picksRepository ? null : app.targetLabel}<small>{config.targetSubtitle(result)}</small></div>
        <span aria-live="polite" className="sr-only">{running ? config.runningLabel : ""}</span>
        <span className="comb-pill" data-tone={verified ? "good" : "warn"}>{app.connectionLabel}</span>
      </>}
      icon={icon}
      name={config.name}
      onSection={app.setActiveTab}
      onSignOut={auth.logout}
      productKey={config.productKey}
      sections={sections}
    >
      <main className="comb-main" data-answer={headline ? true : undefined}>
        {home ? (
          <Hero
            actions={<>{runButton}<button className="comb-button" onClick={() => app.setActiveTab("sources")} type="button">Scan settings</button></>}
            icon={icon}
            label={`${place} / ${headline ? config.name : config.subtitle}`}
            title={headline?.title || config.name}
          >{headline?.lead || config.description}</Hero>
        ) : <Hero actions={activeTab === "sources" ? null : runButton} compact icon={icon} label={`${config.name} / ${config.subtitle}`} title={section?.label} />}
        {app.error ? <div className="comb-notice" data-tone="bad" role="alert">{app.error}</div> : null}
        {app.notice ? <div className="comb-notice" data-tone="warn" role="status">{app.notice}</div> : null}
        {home ? <Workspace apiBase={apiBase} app={app} config={config} fetcher={fetcher} /> : null}
        {Own ? <Own apiBase={apiBase} app={app} config={config} fetcher={fetcher} /> : null}
        {activeTab === "history" ? <HistorySection app={app} config={config} /> : null}
        {activeTab === "checks" ? <ChecksSection app={app} config={config} /> : null}
        {activeTab === "sources" ? <SettingsSection app={app} config={config} onRun={app.run} /> : null}
        <footer className="comb-footer"><b>{config.name} by PatchHive</b><span>{config.subtitle}</span><span>Autonomous maintenance suite</span></footer>
      </main>
      {app.selected ? <Finding config={config} item={app.selected} onClose={() => app.setSelected(null)} /> : null}
    </AppFrame>
  );
}
