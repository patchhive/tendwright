import { CopyButton, EmptyNote, Facts, FindingsPanel, OutsideLink, Panel, PanelHead, RelatedWork, State, TokenHelp, WarningsPanel, age, useSavedRuns } from "@patchhivehq/ui";
import { attempts, changes, checkMarkdown, decisionOf, keyOf, plural, stationOf, targetOf, workflowNeutral } from "./launch.js";

const MOST = 8;
const day = (value) => new Date(value).toLocaleDateString(undefined, { month: "short", day: "numeric" });

/** The big board: one verdict, and every station that was asked. */
function LaunchBoard({ app, result }) {
  const verdict = decisionOf(result.decision);
  const stations = [...(result.checks || [])].sort((left, right) => stationOf(left.status).rank - stationOf(right.status).rank);
  return (
    <section className="launch" data-tone={verdict.tone}>
      <div className="verdict">
        <small>{targetOf(result)}</small>
        <b>{verdict.word}</b>
        <span><strong>{result.score ?? "Unknown"}</strong> of 100</span>
        <i aria-hidden="true">{stations.map((station) => <u data-tone={stationOf(station.status).tone} key={keyOf(station)} />)}</i>
      </div>
      <ol>
        {stations.map((station) => {
          const { tone, word } = stationOf(station.status);
          const entry = app.items.find((item) => item.id === keyOf(station));
          return (
            <li data-tone={tone} key={keyOf(station)}>
              <button disabled={!entry} onClick={() => app.open(entry)} type="button"><b>{station.label}</b><span>{String(station.detail || "").replaceAll("`", "")}</span><em>{word}</em></button>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

const KINDS = { worse: ["Worse", "bad"], better: ["Better", "good"], new: ["New", "run"], gone: ["Gone", "neutral"], detail: ["Same answer", "neutral"] };

function Changes({ app, before, failed, list }) {
  return (
    <Panel>
      <PanelHead note={before ? `Compared with the check of ${new Date(before.created_at).toLocaleString()}` : failed ? "The check before this one could not be read" : "This is the first check of this candidate"} title="Since the last check">{before ? <button className="comb-button" data-small onClick={() => app.load(before.id)} type="button">Open that check</button> : null}</PanelHead>
      {list?.length ? <ul className="switches">{list.map((change) => (
        <li data-tone={KINDS[change.kind][1]} key={change.key}>
          <State tone={KINDS[change.kind][1]}>{KINDS[change.kind][0]}</State>
          <div><b>{change.label}</b>{change.from && change.to && change.from !== change.to ? <em>{stationOf(change.from).word} to {stationOf(change.to).word}</em> : null}<span>{String(change.detail || "").replaceAll("`", "")}</span>{change.was ? <small>Before: {change.was.replaceAll("`", "")}</small> : null}</div>
        </li>
      ))}</ul> : <EmptyNote>{before ? "Every station said the same." : "Check again later to see what changed."}</EmptyNote>}
    </Panel>
  );
}

/** Every saved attempt at the same launch, station by station. */
function Countdown({ app, result, runs, total }) {
  const columns = [...runs].sort((left, right) => new Date(left.created_at) - new Date(right.created_at));
  const stations = new Map();
  for (const run of columns) for (const check of run.checks || []) stations.set(keyOf(check), check.label);
  return (
    <Panel>
      <PanelHead note={total > columns.length ? `The newest ${columns.length} of ${total} checks of this candidate` : `${plural(columns.length, "check")} of this candidate`} title={`The road to ${targetOf(result)}`} />
      <div className="road-scroll" tabIndex={0}>
        <table className="road">
          <thead><tr><td />{columns.map((run) => <th key={run.id} scope="col"><button aria-current={run.id === result.id ? "true" : undefined} onClick={() => app.load(run.id)} type="button">{day(run.created_at)}</button></th>)}</tr></thead>
          <tbody>
            {[...stations].map(([key, label]) => <tr key={key}><th scope="row">{label}</th>{columns.map((run) => {
              const station = stationOf(run.checks?.find((check) => keyOf(check) === key)?.status || "Not asked");
              return <td data-tone={station.tone} key={run.id}><i title={station.word}>{station.tone === "good" ? "✓" : station.tone === "bad" ? "✕" : station.tone === "warn" ? "!" : "–"}</i><span className="sr-only">{station.word}</span></td>;
            })}</tr>)}
            <tr className="road-verdict"><th scope="row">Decision</th>{columns.map((run) => <td data-tone={decisionOf(run.decision).tone} key={run.id}><b>{decisionOf(run.decision).word}</b><small>{run.score}</small></td>)}</tr>
          </tbody>
        </table>
      </div>
    </Panel>
  );
}

export function Workspace({ apiBase, app, config, fetcher }) {
  const { health, loading, result } = app;
  const all = result ? attempts(app.allHistory, result) : [];
  const { failed, runs } = useSavedRuns({ apiBase, entries: all.slice(0, MOST), fetcher, result });
  const help = <TokenHelp health={health} missing="Add a GitHub token that can read the repository, its releases, issues and Actions before you check a release." refused="GitHub did not accept the token, so this check may miss things." />;
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  if (!result) return <><Panel><PanelHead title="Nothing on the launch pad" /><EmptyNote><span>{app.repository ? `No release of ${app.repository} has been checked yet.` : "Choose a repository, and ReleaseSentry asks every station if the release can go."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a release</button></EmptyNote></Panel>{help}</>;

  const { metrics = {} } = result;
  const place = all.findIndex((entry) => entry.id === result.id);
  const earlier = place >= 0 ? all[place + 1] : null;
  const before = earlier ? runs.find((run) => run.id === earlier.id) : null;
  return (
    <>
      <Panel>
        <PanelHead note={`${result.repo}, ${result.branch || "default branch"}, checked ${age(result.created_at)}`} title="Launch board"><div className="comb-actions"><CopyButton content={checkMarkdown(result)} label="Copy the check" onError={app.setError} /><OutsideLink href={`https://github.com/${result.repo}/releases`}>Releases on GitHub</OutsideLink></div></PanelHead>
        <LaunchBoard app={app} result={result} />
      </Panel>
      <WarningsPanel title="What this check could not read" warnings={result.warnings} />
      <div className="comb-split">
        <div className="comb-stack">{runs.length > 1 ? <Countdown app={app} result={result} runs={runs} total={all.length} /> : null}<Changes app={app} before={before} failed={Boolean(earlier && failed)} list={changes(result, before)} /></div>
        <Panel>
          <PanelHead title="Everything counted" />
          <Facts facts={[["Stations", metrics.checks], ["Go", metrics.passed], ["Look", metrics.warned], ["No go", metrics.blocked], ["Workflow runs", metrics.workflow_runs], ["Passed", metrics.workflow_successes], ["Failed", metrics.workflow_failures], ["Still running", metrics.workflow_pending], ["Skipped or neutral", workflowNeutral(metrics)], ["Open blockers", metrics.release_blockers], ["Tags seen", metrics.tags_seen], ["Releases seen", metrics.releases_seen], ["Version", result.target_version || "Not set"], ["Tag", result.target_tag || "Not set"]]} />
          <p className="comb-fine comb-after">ReleaseSentry only checks. You publish the release yourself.</p>
        </Panel>
      </div>
      <RelatedWork about={{ repo: result.repo }} product="release-sentry" />
      <FindingsPanel app={app} config={config} />
      {help}
    </>
  );
}
