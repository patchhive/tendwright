import { useState } from "react";
import { CopyButton, EmptyNote, Facts, FindingsPanel, OutsideLink, Panel, PanelHead, RelatedWork, State, TokenHelp, WarningsPanel, age, useSavedRuns } from "@patchhivehq/ui";
import { TRENDS, answersOf, byRisk, heatmap, keyOf, nameOf, placeOf, plural, sameScope, scanMarkdown, signed, statusOf } from "./heat.js";

const STEP = 10;
const MOST = 30;

const day = (value) => new Date(value).toLocaleDateString(undefined, { month: "short", day: "numeric" });

function Heatmap({ app, chosen, columns, onChoose, rows }) {
  const firstSame = columns.findIndex((scan) => scan.same_code);
  return (
    <div className="heat-scroll" tabIndex={0}>
      <table className="heat">
        <thead><tr><th scope="col">Test</th>{columns.map((scan, index) => (
          <th data-break={(index > 0 && index === firstSame) || undefined} key={scan.id} scope="col">
            <button aria-current={scan.id === app.result.id ? "true" : undefined} onClick={() => app.load(scan.id)} title={`${new Date(scan.created_at).toLocaleString()}\n${scan.warnings?.length ? "Could not read everything" : "Read everything"}${scan.same_code ? "" : "\nAn older scan, which did not check that the code was the same"}`} type="button">{day(scan.created_at)}{scan.warnings?.length ? " ?" : ""}</button>
          </th>
        ))}</tr></thead>
        <tbody>{rows.map((row) => (
          <tr key={row.key}>
            <th scope="row"><button aria-pressed={row.key === chosen} onClick={() => onChoose(row.key)} type="button"><b>{nameOf(row.signal)}</b><small>{placeOf(row.signal)}</small></button></th>
            {row.cells.map((cell, index) => {
              const scan = columns[index];
              const edge = (index > 0 && index === firstSame) || undefined;
              if (!cell || cell === "unknown") return <td data-break={edge} data-old={!scan.same_code || undefined} key={scan.id}><span data-empty={cell ? "unknown" : "none"}>{cell ? "?" : "·"}<i className="sr-only">{cell ? "may have been missed" : "no flip seen"}</i></span></td>;
              return <td data-break={edge} data-old={!scan.same_code || undefined} key={scan.id}><span style={{ "--heat": `${Math.round(6 + (Math.min(100, cell.score || 0) ** 2) / 200)}%` }} title={`${nameOf(cell)}, ${day(scan.created_at)}\n${plural(cell.failure_count, "failure")}, ${plural(cell.success_count, "pass", "passes")}\nScore ${cell.score}`}>{cell.failure_count}<i className="sr-only"> failures</i></span></td>;
            })}
          </tr>
        ))}</tbody>
      </table>
    </div>
  );
}

/** The same code, and two different answers. */
function TwoAnswers({ app, signal }) {
  const answers = answersOf(signal);
  const total = (signal.failure_count || 0) + (signal.success_count || 0);
  const entry = app.items.find((item) => item.signalKey === keyOf(signal));
  const status = statusOf(signal);
  const side = (passed) => answers.filter((answer) => answer.passed === passed);
  return (
    <Panel>
      <PanelHead note={placeOf(signal)} title={nameOf(signal)}><State tone={status.tone}>{status.label}</State></PanelHead>
      <p className="answers-lead">Same code, different results</p>
      <div className="answers">
        {[[false, "failed", signal.failure_count, "bad"], [true, "passed", signal.success_count, "good"]].map(([passed, word, count, tone]) => (
          <div data-tone={tone} key={word}>
            <p><b>{count}</b> {word}</p>
            <i style={{ width: `${total ? (count / total) * 100 : 0}%` }} />
            <ul>{side(passed).map((answer) => <li key={answer.text}>{answer.url ? <a href={answer.url} rel="noreferrer" target="_blank">{answer.run ? `#${answer.run}` : "run"}</a> : answer.text}<small>{[answer.attempt > 1 && `attempt ${answer.attempt}`, answer.runner].filter(Boolean).join(", ")}</small></li>)}</ul>
          </div>
        ))}
      </div>
      {signal.environment_hints?.length ? <ul className="comb-evidence">{signal.environment_hints.map((hint) => <li key={hint}>{hint}</li>)}</ul> : null}
      <p className="comb-fine comb-after">{answers.length < total ? `${answers.length} of ${total} answers are shown as examples. ` : ""}{signal.rerun_hits ? `${plural(signal.rerun_hits, "answer")} came from running it again.` : ""}</p>
      {entry ? <div className="comb-actions comb-after"><button className="comb-button" data-small onClick={() => app.open(entry)} type="button">Show all evidence</button></div> : null}
    </Panel>
  );
}

function Change({ app, trend }) {
  const list = (names, count) => (names?.length ? <ul className="comb-evidence">{names.map((name) => <li key={name}>{name}</li>)}{count > names.length ? <li>and {count - names.length} more</li> : null}</ul> : <p className="comb-fine">None.</p>);
  return (
    <Panel>
      <PanelHead note={trend.compared_to_created_at ? `Compared with ${new Date(trend.compared_to_created_at).toLocaleString()}` : "There is no earlier scan to compare with"} title="Since the last scan"><State tone={{ hot: "bad", warn: "warn", ok: "good" }[TRENDS[trend.status]?.tone]}>{TRENDS[trend.status]?.label || trend.status}</State></PanelHead>
      <Facts facts={[["Signals", signed(trend.flaky_signal_delta)], ["Quarantine candidates", signed(trend.quarantine_delta)], ["Runs that were repeated", signed(trend.rerun_delta)]]} />
      <div className="comb-pair comb-after"><div><h3>New: {trend.new_signal_count ?? "unknown"}</h3>{list(trend.new_signals, trend.new_signal_count)}</div><div><h3>Gone: {trend.cleared_signal_count ?? "unknown"}</h3>{list(trend.cleared_signals, trend.cleared_signal_count)}</div></div>
      {trend.compared_to_scan_id ? <div className="comb-actions comb-after"><button className="comb-button" data-small onClick={() => app.load(trend.compared_to_scan_id)} type="button">Open the earlier scan</button></div> : null}
    </Panel>
  );
}

export function Workspace({ apiBase, app, config, fetcher }) {
  const { health, loading, result } = app;
  const [chosen, setChosen] = useState("");
  const [count, setCount] = useState(STEP);
  const entries = result ? sameScope(app.allHistory, result).slice(0, MOST) : [];
  const { failed, loading: reading, runs: scans } = useSavedRuns({ apiBase, entries: entries.slice(0, count), fetcher, result });
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  if (!result) return <><Panel><PanelHead title="No scan yet" /><EmptyNote><span>{app.repository ? `The workflows of ${app.repository} have not been scanned yet.` : "Choose a repository, and FlakeSting looks for tests that fail and pass on the same code."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a repository</button></EmptyNote></Panel><Help health={health} /></>;

  const { columns, rows } = heatmap(scans.length ? scans : [result]);
  const worst = byRisk(result.signals)[0];
  const picked = rows.find((row) => row.key === chosen) || rows.find((row) => worst && row.key === keyOf(worst)) || rows[0];
  const { metrics = {} } = result;
  const old = columns.some((scan) => !scan.same_code) && columns.some((scan) => scan.same_code);
  return (
    <>
      <Panel>
        <PanelHead note={`${result.branch || "All branches"}, ${result.workflow_name || "all workflows"}. A more colorful cell is a stronger sign. The number is how often it failed on code that also passed.`} title={`Tests that changed their mind in ${result.repo}`}>
          <div className="heat-key"><span data-empty="none">·</span> nothing seen <span data-empty="unknown">?</span> not fully read</div>
        </PanelHead>
        {rows.length ? <Heatmap app={app} chosen={picked?.key} columns={columns} onChoose={setChosen} rows={rows} /> : <EmptyNote>No test failed and passed on the same code in {columns.length === 1 ? "this scan" : `these ${columns.length} scans`}.</EmptyNote>}
        {old ? <p className="comb-fine comb-after">Left of the line are older scans. They counted every mix of failures and passes, also when the code had changed, so do not compare them with the newer ones.</p> : null}
        {failed ? <p className="comb-fine comb-after">{plural(failed, "saved scan")} could not be read.</p> : null}
        {entries.length > count || reading ? <div className="comb-more"><button className="comb-button" data-small disabled={reading} onClick={() => setCount(count + STEP)} type="button">{reading ? "Reading saved scans…" : `Show ${Math.min(STEP, entries.length - count)} older scans`}</button></div> : null}
      </Panel>
      <WarningsPanel warnings={result.warnings} />
      <div className="comb-split">
        <div className="comb-stack">{picked ? <TwoAnswers app={app} signal={picked.signal} /> : null}{result.trend ? <Change app={app} trend={result.trend} /> : null}</div>
        <Panel>
          <PanelHead note={`Read ${age(result.created_at)}`} title="This scan"><CopyButton content={scanMarkdown(result)} label="Copy the report" onError={app.setError} /></PanelHead>
          <Facts facts={[["Runs", metrics.workflow_runs], ["Finished", metrics.completed_runs], ["Passed", metrics.successful_runs], ["Failed", metrics.failed_runs], ["Repeated", metrics.rerun_like_runs], ["Flaky signals", metrics.flaky_signals], ["Quarantine candidates", metrics.quarantine_candidates]]} />
          <div className="comb-actions comb-after"><OutsideLink href={`https://github.com/${result.repo}/actions`}>Actions on GitHub</OutsideLink></div>
        </Panel>
      </div>
      <RelatedWork about={{ repo: result.repo }} product="flake-sting" />
      <FindingsPanel app={app} config={config} />
      <Help health={health} />
    </>
  );
}

function Help({ health }) {
  return <TokenHelp health={health} missing="Add a GitHub token that can read repositories and Actions before you scan." refused="GitHub did not accept the token, so the history of Actions may be out of reach." />;
}
