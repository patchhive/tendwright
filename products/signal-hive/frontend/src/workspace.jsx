import { useEffect, useState } from "react";
import { CopyButton, EmptyNote, Facts, FindingsPanel, OutsideLink, Panel, PanelHead, PanelTabs, RelatedWork, State, TokenHelp, WarningsPanel, age, readJson, saveFile } from "@patchhivehq/ui";
import { scopeLabel } from "./scope.js";
import { TRENDS, comparison, duplicateCount, markers, plural, radar, recurringCount, scanMarkdown, score, signed, tieReason, TIE_RULE, trendOf, triggerLabel } from "./signals.js";
import { downloadDashboardSnapshot } from "./snapshot.js";

/** What the server knows about a scan besides the scan itself. */
function useScanExtras(apiBase, fetcher, id) {
  const [extras, setExtras] = useState({});
  useEffect(() => {
    let current = true;
    setExtras({});
    if (!id) return undefined;
    const read = (end) => fetcher(`${apiBase}/history/${encodeURIComponent(id)}/${end}`).then(readJson).catch(() => null);
    Promise.all([read("timeline"), read("report")]).then(([timeline, report]) => { if (current) setExtras({ timeline, report: report?.markdown, read: true }); });
    return () => { current = false; };
  }, [apiBase, fetcher, id]);
  return extras;
}

function Radar({ chosen, onChoose, places, running }) {
  return (
    <div className="radar" data-running={running || undefined}>
      <svg aria-hidden="true" viewBox="0 0 100 100">
        {[21.5, 30, 38.5, 47].map((r) => <circle cx="50" cy="50" key={r} r={r} />)}
        <path d="M50 3V97M3 50H97" />
      </svg>
      {running ? <i aria-hidden="true" className="radar-sweep" /> : null}
      {[75, 50, 25, 0].map((mark, index) => <small aria-hidden="true" key={mark} style={{ top: `${28.5 - index * 8.5}%` }}>{mark}</small>)}
      {places.map(({ rank, repo, size, x, y }) => {
        const trend = trendOf(repo);
        return (
          <button aria-label={`${rank}. ${repo.full_name}, priority ${score(repo)}, ${trend.label.toLowerCase()}`} aria-pressed={chosen === repo.full_name} className="radar-blip" data-tone={trend.tone} key={repo.full_name} onClick={() => onChoose(repo.full_name)} style={{ left: `${x}%`, top: `${y}%`, width: size, height: size }} title={`${repo.full_name}: ${score(repo)}`} type="button">
            {rank}{trend.sign ? <sup aria-hidden="true">{trend.sign}</sup> : null}
          </button>
        );
      })}
    </div>
  );
}

function LockedOn({ app, repo }) {
  const tie = tieReason(repo, app.result.repos);
  const factors = repo.score_breakdown || [];
  const trend = repo.trend;
  const item = app.items.find((entry) => entry.id === repo.full_name);
  return (
    <article className="locked">
      <header><div><h3>{repo.full_name}</h3><p className="comb-fine">{[repo.language || "Unknown language", plural(repo.stars, "star"), `${plural(repo.sampled_issues, "issue")} read`].join(" · ")}</p></div><p className="locked-score"><b>{score(repo)}</b><small>of 100</small></p></header>
      <p>{repo.summary}</p>
      {tie ? <p className="comb-fine">{tie}</p> : null}
      <h4>Where the {score(repo)} comes from</h4>
      {factors.length ? (
        <ul className="factors">
          {factors.map((factor) => <li key={factor.key || factor.label}><span>{factor.label}</span><b>{factor.max ? <>{factor.impact}<small> of {factor.max}</small></> : signed(factor.impact)}</b><i><i style={{ width: `${Math.min(100, factor.max ? (factor.impact / factor.max) * 100 : Math.abs(factor.impact) * 4)}%` }} /></i><small>{factor.detail}</small></li>)}
        </ul>
      ) : <p className="comb-fine">No part of the score was saved.</p>}
      {factors.length ? <p className="comb-fine">100 is only for a repository where all eight signs are at their worst. A full bar is at its limit: more of the same adds nothing.</p> : null}
      <Facts facts={[["Stale", repo.stale_issues], ["Without a label", repo.unlabeled_issues], ["Possible duplicates", duplicateCount(repo)], ["Recurring bugs", recurringCount(repo)]]} />
      <p className="comb-fine">{markers(repo)}.{trend?.compared_to_created_at ? ` Since ${new Date(trend.compared_to_created_at).toLocaleDateString()}: priority ${signed(Math.round(trend.priority_delta))}, stale issues ${signed(trend.stale_delta)}.` : ""}</p>
      <div className="comb-actions"><button className="comb-button" data-small onClick={() => app.open(item)} type="button">Show all evidence</button><OutsideLink href={repo.repo_url}>Open on GitHub</OutsideLink></div>
    </article>
  );
}

/** Saved scans of the same scope. A column is one scan, and its height is what it found. */
function Timeline({ app, points }) {
  const [kind, setKind] = useState("all");
  const isPlanned = (point) => point.trigger_type === "schedule" || point.trigger_type === "scheduled";
  const shown = points.filter((point) => kind === "all" || (kind === "planned") === isPlanned(point));
  const most = Math.max(1, ...points.map((point) => point.total_signals));
  return (
    <Panel>
      <PanelHead note="Scans with the same scope, oldest first. Choose one to open it." title="Signals over time">
        <PanelTabs active={kind} label="Which scans" onChange={setKind} tabs={[{ id: "all", label: "All", count: points.length }, { id: "person", label: "Manual", count: points.filter((point) => !isPlanned(point)).length }, { id: "planned", label: "Scheduled", count: points.filter(isPlanned).length }]} />
      </PanelHead>
      {shown.length ? (
        <ol className="signal-columns">
          {shown.map((point) => (
            <li key={point.id}>
              <button aria-current={point.id === app.result.id ? "true" : undefined} onClick={() => app.load(point.id)} title={`${new Date(point.created_at).toLocaleString()}\n${plural(point.total_signals, "signal")} in ${plural(point.total_repos, "repository", "repositories")}\nFirst: ${point.top_repo || "none"}, ${Math.round(point.top_priority_score || 0)}${point.schedule_name ? `\nSchedule: ${point.schedule_name}` : ""}`} type="button">
                <b>{point.total_signals}</b><i data-planned={isPlanned(point) || undefined} style={{ height: `${Math.max(3, (point.total_signals / most) * 100)}%` }} /><small>{new Date(point.created_at).toLocaleDateString(undefined, { month: "short", day: "numeric" })}</small>
              </button>
            </li>
          ))}
        </ol>
      ) : <EmptyNote>No scan of this kind.</EmptyNote>}
    </Panel>
  );
}

function Change({ trend }) {
  const { same, shared } = comparison(trend);
  return (
    <Panel>
      <PanelHead note={same ? `Compared with ${new Date(trend.compared_to_created_at).toLocaleString()}` : `Only ${plural(shared, "repository", "repositories")} were in the last scan too, so the totals are not compared`} title="Since the last scan" />
      <Facts facts={[same && ["Signals", signed(trend.total_signals_delta)], same && ["Repositories", signed(trend.total_repos_delta)], !same && ["In both scans", shared], ["New", trend.new_repos], ["Gone", trend.dropped_repos], ["Rising", trend.rising_repos], ["Improving", trend.improving_repos], ["Steady", trend.steady_repos]]} />
    </Panel>
  );
}

function ScanPanel({ app, report, timeline }) {
  const { result } = app;
  const repos = result.repos || [];
  const total = (count) => repos.reduce((sum, repo) => sum + Number(count(repo) || 0), 0);
  const searched = repos.filter((repo) => repo.todo_available || repo.fixme_available);
  const text = report || scanMarkdown(result);
  return (
    <Panel>
      <PanelHead note={`${triggerLabel(result.trigger_type)}${result.schedule_name ? `, “${result.schedule_name}”` : ""}, ${age(result.created_at)}`} title="This scan">
        <div className="comb-actions">
          <CopyButton content={text} label="Copy the report" onError={app.setError} />
          <button className="comb-button" data-small onClick={() => saveFile(`signalhive-report-${result.id}.md`, "text/markdown", text)} type="button">Download report</button>
          <button className="comb-button" data-small onClick={() => downloadDashboardSnapshot(result, timeline, scopeLabel(result.params))} type="button">Save as a page</button>
        </div>
      </PanelHead>
      <Facts facts={[
        ["Repositories", repos.length], ["Signals", result.summary?.total_signals], ["Stale issues", total((repo) => repo.stale_issues)], ["Duplicate pairs", total(duplicateCount)], ["Recurring bugs", total(recurringCount)],
        [`TODO and FIXME, in ${searched.length} of ${repos.length}`, searched.length ? total((repo) => (repo.todo_count || 0) + (repo.fixme_count || 0)) : null], ["Example issues", total((repo) => repo.issue_examples?.length)], ["Minimum stars", result.params?.min_stars], ["Stale after", result.params ? plural(result.params.stale_days, "day") : null],
      ]} />
    </Panel>
  );
}

export function Workspace({ apiBase, app, config, fetcher }) {
  const { health, loading, result, running } = app;
  const [chosen, setChosen] = useState("");
  const { read, report, timeline } = useScanExtras(apiBase, fetcher, result?.id);
  const places = radar(result?.repos || []);
  const locked = places.find((place) => place.repo.full_name === chosen) || places[0];
  const ranks = new Map(places.map((place) => [place.repo.full_name, place.rank]));

  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  return (
    <>
      <Panel className="radar-panel">
        <PanelHead note={result ? `Nearer the middle is more urgent. A larger mark has more signals. ${TIE_RULE}` : "Each repository of a scan appears here"} title={result ? scopeLabel(result.params) : "Nothing on the radar yet"}>
          {places.length ? <ul aria-label="Marks" className="radar-key">{Object.values(TRENDS).filter((trend) => places.some((place) => trendOf(place.repo) === trend)).map((trend) => <li key={trend.label}><State tone={trend.tone}>{trend.label} {trend.sign}</State></li>)}</ul> : null}
        </PanelHead>
        <div className="radar-split">
          <Radar chosen={locked?.repo.full_name} onChoose={setChosen} places={places} running={running} />
          {locked ? <LockedOn app={app} repo={locked.repo} /> : (
            <EmptyNote><span>{running ? "Reading GitHub…" : result ? "No repository matched this scope." : "Scan one repository, or let SignalHive look for some."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose where to look</button></EmptyNote>
          )}
        </div>
      </Panel>
      {locked ? <RelatedWork about={{ repo: locked.repo.full_name }} product="signal-hive" title={`${locked.repo.full_name} in other products`} /> : null}
      <WarningsPanel warnings={result?.warnings} />
      {result ? <>
        <FindingsPanel
          app={app}
          config={config}
          renderItem={(item) => (
            <button aria-pressed={locked?.repo.full_name === item.id} className="comb-row ranked" key={item.id} onClick={() => setChosen(item.id)} type="button">
              <span className="comb-row-mark">{ranks.get(item.id)}</span>
              <span className="comb-row-text"><b>{item.title}</b><small>{item.summary || item.meta}</small></span>
              <span className="ranked-score"><i><i style={{ width: `${item.score}%` }} /></i><b>{item.score}</b></span>
              <State tone={TRENDS[item.trend]?.tone}>{TRENDS[item.trend]?.label || item.trend}</State>
            </button>
          )}
        />
        {timeline?.points?.length ? <Timeline app={app} points={[...timeline.points].sort((left, right) => new Date(left.created_at) - new Date(right.created_at))} /> : read && !timeline ? <p className="comb-notice" data-tone="warn">The earlier scans of this scope could not be read.</p> : null}
        {result.trend ? <Change trend={result.trend} /> : null}
        <ScanPanel app={app} report={report} timeline={timeline} />
      </> : null}
      <TokenHelp health={health} missing="Add a GitHub token that can read repositories, issues and code. Without it a scan sees only part of what is there." refused="GitHub did not accept the token, so a scan can miss repositories, issues and code." />
    </>
  );
}
