import { Fragment, useState } from "react";
import { CopyButton, EmptyNote, Facts, FindingsPanel, OutsideLink, Panel, PanelHead, Row, State, WarningsPanel, age, plainText } from "@patchhivehq/ui";
import { EFFORTS, STRENGTHS, byPriority, corner, idOf, isGitHub, kindLabel, lineRange, nameOf, plural, ruler, scanMarkdown, strengthOf, territories, unranked } from "./terrain.js";

const TILES = 40;

function Territory({ chosen, folder, onChoose }) {
  const [all, setAll] = useState(false);
  const files = all ? folder.files : folder.files.slice(0, TILES);
  return (
    <section className="territory">
      <h3>{folder.folder}<span>{plural(folder.count, "finding")}</span></h3>
      <div className="tiles"><div>
        {files.map((file) => (
          <button aria-label={`${file.path}, ${plural(file.findings.length, "finding")}, ${strengthOf(file.best).label}`} aria-pressed={file.path === chosen} className="tile" data-tone={strengthOf(file.best).tone} key={file.path} onClick={() => onChoose(file.path)} title={file.path} type="button"><span><b>{file.findings.length}</b><small>{nameOf(file.path).split(/(?<=[_.-])|(?<=[a-z])(?=[A-Z])/).map((part, index) => <Fragment key={index}>{part}<wbr /></Fragment>)}</small></span></button>
        ))}
      </div></div>
      {folder.files.length > files.length ? <button className="comb-button" data-small onClick={() => setAll(true)} type="button">Show {folder.files.length - files.length} more files</button> : null}
    </section>
  );
}

function Matrix({ findings, onPick, pick }) {
  const rest = unranked(findings);
  return (
    <Panel>
      <PanelHead note="Choose a corner to see only that part of the map" title="Where is it safe and small?">{pick ? <button className="comb-button" data-small onClick={() => onPick(null)} type="button">Clear filter</button> : null}</PanelHead>
      <div className="corners">
        <span />{EFFORTS.map((effort) => <b key={effort.id}>{effort.label}</b>)}
        {STRENGTHS.map((strength) => [<b key={strength.id}>{strength.short}</b>, ...EFFORTS.map((effort) => {
          const count = corner(findings, strength.id, effort.id).length;
          const best = strength.id === "high" && effort.id === "low";
          const on = pick?.safety === strength.id && pick?.effort === effort.id;
          return <button aria-label={`${strength.label}, ${effort.label}: ${count}`} aria-pressed={on} data-best={best || undefined} data-tone={strength.tone} disabled={!count} key={`${strength.id}-${effort.id}`} onClick={() => onPick(on ? null : { safety: strength.id, effort: effort.id })} type="button"><strong>{count}</strong><i aria-hidden="true">{Array.from({ length: Math.min(count, 24) }, (_, index) => <u key={index} />)}</i>{best ? <small>Start here</small> : null}</button>;
        })])}
      </div>
      {rest.length ? <p className="comb-fine comb-after">{plural(rest.length, "finding")} without a known effort or evidence {rest.length === 1 ? "is" : "are"} only on the map and in the list.</p> : null}
    </Panel>
  );
}

/** One file: where each finding is, from the first line down. */
function FilePanel({ app, file, result }) {
  const { bars, complete, lanes, last } = ruler(file.findings);
  const open = (finding) => app.open(app.items.find((item) => item.id === idOf(finding)));
  const github = isGitHub(result.repo_path);
  return (
    <Panel>
      <PanelHead note={file.path} title={nameOf(file.path)}>{github ? <OutsideLink href={`https://github.com/${result.repo_path}/blob/HEAD/${file.path.split("/").map(encodeURIComponent).join("/")}`}>Open the file</OutsideLink> : null}</PanelHead>
      <div className="ruler" style={{ "--lanes": Math.max(1, lanes) }}>
        {bars.map((bar) => <button aria-label={`${kindLabel(bar.finding.kind)}, ${lineRange(bar.finding)}`} data-tone={strengthOf(bar.finding).tone} key={idOf(bar.finding)} onClick={() => open(bar.finding)} style={{ left: `${bar.left}%`, width: `${bar.width}%`, top: `${bar.lane * 24}px` }} title={`${kindLabel(bar.finding.kind)}\n${lineRange(bar.finding)}`} type="button" />)}
      </div>
      <p className="ruler-ends"><span>line 1</span><span>{complete ? `line ${last}, the end` : `line ${last}, the last finding`}</span></p>
      {file.findings.map((finding) => <Row detail={`${kindLabel(finding.kind)}, ${lineRange(finding)}`} end={<State tone={strengthOf(finding).tone}>{strengthOf(finding).label}</State>} key={idOf(finding)} onClick={() => open(finding)} title={plainText(finding.title || kindLabel(finding.kind))} />)}
    </Panel>
  );
}

export function Workspace({ app, config }) {
  const { health, loading, result } = app;
  const [chosen, setChosen] = useState("");
  const [pick, setPick] = useState(null);
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  if (!result) return <Panel><PanelHead title="Unknown land" /><EmptyNote><span>{app.repository ? `${app.repository} has not been scanned yet.` : "Choose a folder or a public repository, and RefactorScout draws a map of what could be cleaner."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a repository</button></EmptyNote></Panel>;

  const { metrics = {}, opportunities = [] } = result;
  const shown = pick ? corner(opportunities, pick.safety, pick.effort) : opportunities;
  const map = territories(shown);
  const files = map.flatMap((folder) => folder.files);
  const first = byPriority(shown)[0];
  const file = files.find((entry) => entry.path === chosen) || files.find((entry) => entry.path === first?.path);
  const kept = metrics.returned_opportunities ?? opportunities.length;
  return (
    <>
      {metrics.opportunities_truncated ? <p className="comb-notice" data-tone="warn">This older scan saved only {kept} of its {metrics.opportunities} findings. Scan again to see all of them.</p> : null}
      <div className="scout">
        <Panel>
          <PanelHead note={`${result.repo_name || result.repo_path}, read ${age(result.created_at)}. A tile is a file, and the number is how many findings it has. Files without findings are not on the map.`} title="Where the rough ground is" />
          <p className="tile-key">{STRENGTHS.map((strength) => <State key={strength.id} tone={strength.tone}>{strength.label}</State>)}</p>
          {map.length ? map.map((folder) => <Territory chosen={file?.path} folder={folder} key={folder.folder} onChoose={setChosen} />) : <EmptyNote>{pick ? "Nothing in this corner." : `Nothing to clean up in the ${plural(metrics.files_scanned, "file")} that were read.`}</EmptyNote>}
        </Panel>
        <div className="comb-stack">
          <Matrix findings={opportunities} onPick={setPick} pick={pick} />
          {file ? <FilePanel app={app} file={file} result={result} /> : null}
        </div>
      </div>
      <WarningsPanel warnings={result.warnings} />
      <div className="comb-split">
        <FindingsPanel app={app} config={config} />
        <Panel>
          <PanelHead note={result.trigger_type === "schedule" ? `Started by the schedule ${result.schedule_name || ""}` : "Started by hand"} title="This scan"><CopyButton content={scanMarkdown(result)} label="Copy the report" onError={app.setError} /></PanelHead>
          <Facts facts={[["Files read", metrics.files_scanned], ["Files skipped", metrics.files_skipped], ["Findings", metrics.opportunities], ["High confidence", metrics.high_safety], ["Review candidates", metrics.medium_safety], ["Large files", metrics.large_file_count], ["Long functions", metrics.long_function_count], ["Repeated values", metrics.repeated_literal_count]]} />
          <p className="comb-fine comb-after comb-path">{isGitHub(result.repo_path) ? "A temporary copy from GitHub, deleted after the scan." : result.repo_path}</p>
          <p className="comb-fine comb-after">A finding is a place to look at. It does not prove that a change is safe.</p>
          {health.remote_fs_enabled ? <p className="comb-notice" data-tone="warn">Other computers may ask for local scans on this server.</p> : null}
        </Panel>
      </div>
    </>
  );
}
