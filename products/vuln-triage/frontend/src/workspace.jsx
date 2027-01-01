import { useRef, useState } from "react";
import { KeyRound } from "lucide-react";
import { CopyButton, EmptyNote, Facts, ListControls, MoreList, OutsideLink, Panel, PanelHead, RelatedWork, Row, State, TokenHelp, WarningsPanel, age, inRepository, plainText, useSavedRuns } from "@patchhivehq/ui";
import { BANDS, FEEDS, FEED_STATES, TOKEN_HELP, bandOf, casesOf, changes, cureOf, daysOpen, feedOf, fullyRead, isDependency, keyOf, likelihoodOf, nameOf, ownerOf, plural, rangeOf, readyFixes, roomOf, scanMarkdown, scoreParts, severityOf, severityTone, trendOf, warningLabel } from "./locks.js";
import { Lock, Wall } from "./wall.jsx";

/** The score as a climb: every step, and the lines that it had to cross. */
function Climb({ finding }) {
  const made = scoreParts(finding);
  if (!made) return <p className="comb-fine">This older scan did not save how the score was made. A new scan does.</p>;
  let at = 0;
  const steps = made.parts.filter((part) => part.points > 0).map((part) => {
    const left = Math.min(100, at);
    at += part.points;
    return { ...part, left, width: Math.min(100, at) - left };
  });
  return (
    <div className="climb">
      <div aria-hidden="true" className="climb-bar">
        {steps.map((step) => <i data-part={step.factor} key={step.factor} style={{ left: `${step.left}%`, width: `${step.width}%` }} />)}
        {BANDS.slice(0, 2).map((band) => <u key={band.id} style={{ left: `${band.from}%` }}><small>{band.label}</small></u>)}
      </div>
      <ul>{made.parts.map((part) => <li key={part.factor}><i data-part={part.factor} />{part.label}<b>{part.points > 0 ? "+" : ""}{part.points}</b></li>)}</ul>
      {bandOf(finding) === BANDS[0] && finding.score < BANDS[0].from ? <p className="comb-fine">It has less than {BANDS[0].from} points. A critical alert is always “fix now”.</p> : null}
      {made.sum > 100 ? <p className="comb-fine">That is {made.sum} points, and a score stops at 100.</p> : null}
    </div>
  );
}

function Cure({ entry }) {
  const { findings, top } = entry;
  if (!isDependency(top)) return <p className="cure">{plainText(top.next_action) || "Look at the alert and choose the smallest safe fix."}</p>;
  const { clears, others, sure, version } = cureOf(entry);
  if (!version) return <p className="cure" data-tone="warn"><b>No safe version is known.</b> Replace {nameOf(top)}, stop using the weak part, or accept the risk for now.</p>;
  return (
    <p className="cure" data-tone="good">
      <b>Update {nameOf(top)} to {version}</b> in {top.location || "its manifest"}. That clears {clears === findings.length ? (clears === 1 ? "this alert" : clears === 2 ? "both alerts" : `all ${clears} alerts`) : `${clears} of ${plural(findings.length, "alert")}. The rest has no safe version yet`}.
      {others.length ? ` Some alerts are already safe from ${others.join(" or ")}, and this is the highest. Scan again after the update.` : ""}
      {sure ? "" : " These versions could not be put in order, so check which one fits."}
    </p>
  );
}

function CaseFile({ app, entry }) {
  const { findings, top } = entry;
  const open = (finding) => app.open(app.items.find((item) => item.finding === finding));
  const oldest = findings.map((finding) => daysOpen(finding)).filter((days) => days !== null);
  return (
    <Panel>
      <PanelHead note={top.location || "Location unknown"} title={nameOf(top)}><State tone={bandOf(top).tone}>{bandOf(top).label}</State></PanelHead>
      <p className="case-text">{plainText(top.summary) || "GitHub gave no summary."}</p>
      <Cure entry={entry} />
      <h3 className="case-score">Why it scores <b>{top.score}</b>{findings.length > 1 ? <small>the worst of its {findings.length} alerts</small> : null}</h3>
      <Climb finding={top} />
      <Facts facts={[[findings.length > 1 ? "The oldest is open for" : "Open for", oldest.length ? plural(Math.max(...oldest), "day") : null], ["Likely owner", ownerOf(top)], isDependency(top) && ["Affected versions", rangeOf(top) || null], isDependency(top) && ["Chance of an attack in 30 days", likelihoodOf(top)]]} />
      {findings.length > 1 ? <div className="comb-after">{findings.slice(0, 6).map((finding) => <Row detail={finding.identifiers?.slice(0, 2).join(", ")} end={<State tone={severityTone(severityOf(finding))}>{severityOf(finding)}</State>} key={keyOf(finding)} onClick={() => open(finding)} title={plainText(finding.summary) || nameOf(finding)} />)}{findings.length > 6 ? <p className="comb-fine comb-after">{findings.length - 6} more are in the list below.</p> : null}</div> : null}
      <div className="comb-actions comb-after"><OutsideLink href={top.html_url}>Open the alert</OutsideLink><button className="comb-button" data-small onClick={() => open(top)} type="button">Show all evidence</button></div>
    </Panel>
  );
}

function Fixes({ chosen, fixes, onChoose }) {
  const locks = (entry) => entry.findings.slice(0, 8);
  return (
    <Panel>
      <PanelHead note="One update can close several locks. The ones that help most come first" title="Fixes that are ready" />
      <MoreList
        empty="No open alert has a safe version to move to."
        first={5}
        items={fixes}
        noun="fixes"
        renderItem={(entry) => (
          <button aria-pressed={entry.key === chosen} className="fix" key={entry.key} onClick={() => onChoose(entry.key)} type="button">
            <KeyRound aria-hidden="true" size={22} />
            <span><b>{nameOf(entry.top)} to {entry.cure.version}</b><small>{entry.top.location}</small></span>
            <i aria-hidden="true">{locks(entry).map((finding) => <Lock key={keyOf(finding)} severity={severityOf(finding)} small />)}{entry.findings.length > 8 ? `+${entry.findings.length - 8}` : ""}</i>
            <em>{plural(entry.cure.clears, "alert")}{entry.urgent ? <small>{entry.urgent} fix now</small> : null}</em>
          </button>
        )}
      />
    </Panel>
  );
}

function Trend({ app, runs, shown }) {
  const most = Math.max(1, ...runs.map((run) => run.tracked_findings || 0));
  return (
    <div className="trend" role="group" aria-label="Alerts in each saved scan">
      {runs.map((run) => (
        <button aria-current={run.id === shown ? "true" : undefined} aria-label={`${new Date(run.created_at).toLocaleString()}: ${run.fix_now} fix now, ${run.plan_next} plan next, ${run.watch} watch${fullyRead(run) ? "" : ". Not everything was read"}`} key={run.id} onClick={() => app.load(run.id)} type="button">
          <b>{run.fix_now}</b>
          <span data-gap={fullyRead(run) ? undefined : true}>{[["neutral", run.watch], ["warn", run.plan_next], ["bad", run.fix_now]].map(([tone, count]) => (count ? <i data-tone={tone} key={tone} style={{ height: `${(count / most) * 100}%` }} /> : null))}</span>
          <small>{new Date(run.created_at).toLocaleDateString(undefined, { month: "short", day: "numeric" })}{fullyRead(run) ? "" : " *"}</small>
        </button>
      ))}
    </div>
  );
}

function Since({ app, before, change, failed, runs, result }) {
  const lists = change ? [["New", "bad", change.fresh], ["No longer open", "good", change.gone], ["Changed place", "warn", change.moved.map(({ finding, from }) => ({ ...finding, was: from.label }))]] : [];
  return (
    <Panel>
      <PanelHead note={before ? `Compared with the scan of ${new Date(before.created_at).toLocaleString()}` : failed ? "The scan before this one could not be read" : "This is the first saved scan of this repository"} title="Since the last scan">{before ? <button className="comb-button" data-small onClick={() => app.load(before.id)} type="button">Open that scan</button> : null}</PanelHead>
      {runs.length > 1 ? <><Trend app={app} runs={runs} shown={result.id} /><p className="comb-fine">The number is what had to be fixed now.{runs.every(fullyRead) ? "" : " * Not everything could be read in that scan, or it is not known."}</p></> : null}
      {change ? <div className="since">{lists.map(([title, tone, findings]) => (
        <div data-tone={tone} key={title}><h3>{title}<b>{findings.length}</b></h3>{findings.slice(0, 5).map((finding) => <p key={keyOf(finding)}><b>{nameOf(finding)}</b><small>{finding.was ? `${finding.was} to ${bandOf(finding).label}` : plainText(finding.summary)}</small></p>)}{findings.length > 5 ? <p className="comb-fine">and {findings.length - 5} more</p> : null}</div>
      ))}</div> : <EmptyNote>{failed ? "Refresh to try again." : "Scan again later to see what is new and what is gone."}</EmptyNote>}
      {change?.skipped.length ? <p className="comb-fine comb-after">{change.skipped.map((feed) => feed.name).join(" and ")} {change.skipped.length === 1 ? "is" : "are"} left out, because not both scans are known to have read {change.skipped.length === 1 ? "it" : "them"}.</p> : null}
      {change?.gone.length ? <p className="comb-fine comb-after">An alert that is no longer open was fixed, or someone dismissed it. GitHub does not say which here.</p> : null}
    </Panel>
  );
}

function FeedsPanel({ result }) {
  const { metrics = {} } = result;
  return (
    <Panel>
      <PanelHead title="What was read" />
      {FEEDS.map((feed) => {
        const state = feedOf(result, feed);
        return <Row detail={state === "read" ? plural(metrics[feed.count], "open alert") : state === "unknown" ? "This scan is from before this was saved" : "Its alerts are missing here"} end={<State tone={FEED_STATES[state].tone}>{FEED_STATES[state].word}</State>} key={feed.id} title={feed.name} />;
      })}
      <Facts facts={[["Probably runs in the product", metrics.runtime_scoped], ["With a likely owner", metrics.owner_scoped]]} />
      {result.findings?.length > 1 ? <p className="comb-fine comb-after">With the same score, the more severe alert comes first, and then the name decides.</p> : null}
    </Panel>
  );
}

function AlertRow({ app, item }) {
  const { finding } = item;
  return <Row detail={[plainText(finding.summary), finding.location, ownerOf(finding)].filter(Boolean).join(" · ")} end={<State tone={bandOf(finding).tone}>{bandOf(finding).label}</State>} mark={<b className="score" data-tone={severityTone(item.severity)}>{item.score}</b>} onClick={() => app.open(item)} title={`${item.title}, ${item.severity}`} />;
}

/** The whole list. One package in one file is one row that opens. */
function Queue({ app, change, config, loading }) {
  const { dashboard: views, filtered, items } = app;
  const fresh = change ? new Set(change.fresh.map(keyOf)) : null;
  const { grouping, status } = views.view;
  const byStatus = status === "new" || status === "seen";
  const shown = byStatus ? filtered.filter((item) => fresh && fresh.has(item.id) === (status === "new")) : filtered;
  const rows = [];
  const places = new Map();
  for (const item of shown) {
    const { finding } = item;
    const key = grouping === "individual" || !isDependency(finding) ? item.id : `${finding.ecosystem}::${finding.package_name}::${finding.location}`.toLowerCase();
    if (places.has(key)) places.get(key).push(item);
    else { const list = [item]; places.set(key, list); rows.push({ key, list }); }
  }
  const hidden = items.length && !shown.length;
  return (
    <Panel>
      <PanelHead note={`${shown.length} of ${plural(items.length, "alert")} shown`} title={config.queueLabel}><button className="comb-button" data-small disabled={loading} onClick={() => app.refresh(true)} type="button">{loading ? "Refreshing…" : "Refresh"}</button></PanelHead>
      <ListControls filters={app.dashboardFilters} onQuery={app.setQuery} onReset={app.showAllQueueItems} query={app.query} searchLabel={config.searchPlaceholder} sortOptions={config.dashboard.sortOptions} views={views} />
      <MoreList
        empty={hidden ? <><span>{byStatus && !fresh ? "There is no earlier scan to compare with." : "The search or filters hide every alert."}</span><button className="comb-button" data-small onClick={app.showAllQueueItems} type="button">Show all alerts</button></> : config.emptyLabel}
        first={config.dashboard.initialCount}
        items={rows}
        noun="rows"
        renderItem={({ key, list }) => (list.length === 1 ? <AlertRow app={app} item={list[0]} key={key} /> : (
          <details className="bunch" key={key}>
            <summary className="comb-row"><span className="comb-row-mark"><b className="score" data-tone={severityTone(severityOf(list[0].finding))}>{Math.max(...list.map((item) => item.score))}</b></span><span className="comb-row-text"><b>{list[0].title}, {plural(list.length, "alert")}</b><small>{list[0].finding.location} · {list[0].finding.ecosystem} · {ownerOf(list[0].finding)}</small></span><State tone={casesOf(list.map((item) => item.finding)).map((entry) => bandOf(entry.top).tone)[0]}>{bandOf(casesOf(list.map((item) => item.finding))[0].top).label}</State></summary>
            <div>{list.map((item) => <AlertRow app={app} item={item} key={item.id} />)}</div>
          </details>
        ))}
        resetKey={`${app.result?.id}|${app.query}|${JSON.stringify(views.view)}`}
      />
    </Panel>
  );
}

export function Workspace({ apiBase, app, config, fetcher }) {
  const { health, loading, result } = app;
  const [chosen, setChosen] = useState("");
  const file = useRef(null);
  const earlier = result ? app.allHistory.filter((entry) => entry.id !== result.id && inRepository(entry.repo, result.repo) && new Date(entry.created_at) < new Date(result.created_at))[0] : null;
  const { failed, runs } = useSavedRuns({ apiBase, entries: earlier ? [result, earlier] : [], fetcher, result });
  const help = <TokenHelp health={health} missing={`Add a GitHub token that can read security alerts. ${TOKEN_HELP}`} refused="GitHub did not accept the token, so alerts may be missing." />;
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  if (!result) return <><Panel><PanelHead title="Nothing checked yet" /><EmptyNote><span>{app.repository ? `${app.repository} has not been scanned yet.` : "Choose a repository, and VulnTriage shows which open lock to close first."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a repository</button></EmptyNote></Panel>{help}</>;

  const cases = casesOf(result.findings);
  const picked = cases.find((entry) => entry.key === chosen) || cases[0];
  const before = earlier ? runs.find((run) => run.id === earlier.id) : null;
  const change = changes(result, before);
  function show(key) {
    setChosen(key);
    // Below the map or far down the page, the case file would change out of sight.
    requestAnimationFrame(() => { const box = file.current?.getBoundingClientRect(); if (box && (box.top < 0 || box.top > window.innerHeight * .7)) file.current.scrollIntoView({ block: "start", behavior: "smooth" }); });
  }
  const since = <Since app={app} before={before} change={change} failed={Boolean(earlier && failed)} result={result} runs={trendOf(app.allHistory, result.repo)} />;
  return (
    <>
      <WarningsPanel format={warningLabel} title="What this scan could not read" warnings={result.warnings} />
      <div className={picked ? "triage" : undefined}>
        <Wall actions={<CopyButton content={scanMarkdown(result)} label="Copy the report" onError={app.setError} />} cases={cases} chosen={picked?.key} onChoose={show} result={result} />
        {picked ? <div className="case" ref={file}><CaseFile app={app} entry={picked} /></div> : null}
      </div>
      <div className="comb-split">
        {cases.some((entry) => isDependency(entry.top)) ? <Fixes chosen={picked?.key} fixes={readyFixes(cases)} onChoose={show} /> : since}
        <FeedsPanel result={result} />
      </div>
      {cases.some((entry) => isDependency(entry.top)) ? since : null}
      <RelatedWork about={{ repo: result.repo }} product="vuln-triage" />
      <Queue app={app} change={change} config={config} loading={loading} />
      {help}
    </>
  );
}
