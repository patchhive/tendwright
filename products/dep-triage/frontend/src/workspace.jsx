import { useState } from "react";
import { CopyButton, EmptyNote, Facts, FindingsPanel, OutsideLink, Panel, PanelHead, RelatedWork, State, TokenHelp, WarningsPanel, age } from "@patchhivehq/ui";
import { LANES, byUrgency, conflicts, itemLinks, jumpOf, keyOf, laneOf, nameOf, plural, rivals, scanMarkdown, warningLabel } from "./upgrades.js";

/** The version as an odometer: the wheel that turned is the size of the upgrade. */
function Odometer({ big, item }) {
  const { dial, from, to } = jumpOf(item);
  if (!dial) return <p className="odometer-text">{to ? <>{from ? `${from} to ` : "Safe from "}<b>{to}</b></> : "Version unknown"}</p>;
  return (
    <p aria-label={`From ${from} to ${to}`} className="odometer" data-big={big || undefined} role="img">
      {dial.wheels.map((wheel, index) => <span data-state={wheel.state} key={index}>{wheel.state === "still" ? null : <s>{wheel.from}</s>}<b>{wheel.to}</b></span>)}
    </p>
  );
}

function Lane({ chosen, items, lane, onChoose }) {
  return (
    <section className="lane" data-lane={lane.id} data-tone={lane.tone}>
      <header><h3>{lane.title}</h3><b>{items.length}</b><p>{lane.note}</p></header>
      {items.map((item) => (
        <button aria-pressed={keyOf(item) === chosen} key={keyOf(item)} onClick={() => onChoose(keyOf(item))} type="button">
          <span><b>{nameOf(item)}</b><small>{[item.ecosystem, item.alerts?.length ? `${item.alerts[0].severity || "security"} alert` : item.stale_days ? `waits ${plural(item.stale_days, "day")}` : ""].filter(Boolean).join(", ")}</small></span>
          <Odometer item={item} />
        </button>
      ))}
      {items.length ? null : <p className="comb-fine">{lane.empty}</p>}
    </section>
  );
}

const STEP_NAMES = ["A major step", "A minor step", "A patch"];

function Impact({ app, item, items }) {
  const lane = laneOf(item);
  const { dial } = jumpOf(item);
  const others = rivals(item, items);
  const entry = app.items.find((mapped) => mapped.id === keyOf(item));
  return (
    <Panel>
      <PanelHead note={lane.note} title={nameOf(item)}><State tone={lane.tone}>{lane.label}</State></PanelHead>
      <div className="impact">
        <div>
          <Odometer big item={item} />
          <p className="comb-fine">{dial && dial.turned >= 0 ? `${STEP_NAMES[dial.turned] || "A small step"}.` : ""} {dial?.beforeOne ? "Before version 1.0 a minor step may break things too." : ""}</p>
        </div>
        <Facts facts={[["Used", { runtime: "When it runs", development: "For development", dev: "For development" }[item.runtime_impact] || item.runtime_impact || null], ["Kind", item.update_kind || null], ["Waiting", item.pull_requests?.length ? plural(item.stale_days, "day") : "No pull request"], ["Alerts", item.alerts?.length ?? null], ["Urgency", item.score ?? null]]} />
      </div>
      {item.alerts?.map((alert) => <p className="comb-notice" data-tone="bad" key={alert.number}><b>Severity: {alert.severity || "unknown"}.</b> {alert.summary}. {alert.first_patched_version ? `Safe from ${alert.first_patched_version}.` : "No safe version is known."}</p>)}
      <ul className="comb-evidence">{(item.reasons || []).map((reason) => <li key={reason}>{reason}</li>)}</ul>
      {others.length ? <p className="comb-fine comb-after">It changes the same files as {others.map(nameOf).join(", ")}. After one is merged, the others probably need to catch up.</p> : null}
      <div className="comb-actions comb-after">{itemLinks(item).map((link) => <OutsideLink href={link.url} key={link.url}>{link.label}</OutsideLink>)}{entry ? <button className="comb-button" data-small onClick={() => app.open(entry)} type="button">Show all evidence</button> : null}</div>
    </Panel>
  );
}

/** Which upgrades write to the same file. Merging one often puts the others in conflict. */
function Collisions({ chosen, items, onChoose }) {
  const { columns, rows } = conflicts(items);
  return (
    <Panel>
      <PanelHead note={rows.length ? "A dot means that the upgrade changes that file. Merge these one after another" : "No two open upgrades change the same file"} title="Upgrades that touch the same file" />
      {rows.length ? (
        <div className="collide-scroll" tabIndex={0}>
          <table className="collide">
            <thead><tr><th scope="col">File</th>{columns.map((item) => <th key={keyOf(item)} scope="col"><button aria-pressed={keyOf(item) === chosen} onClick={() => onChoose(keyOf(item))} title={nameOf(item)} type="button"><span>{nameOf(item)}</span></button></th>)}</tr></thead>
            <tbody>{rows.map((row) => {
              const on = columns.map((item) => row.keys.includes(keyOf(item)));
              const [first, last] = [on.indexOf(true), on.lastIndexOf(true)];
              return <tr key={row.file}><th scope="row">{row.file}</th>{columns.map((item, index) => <td data-chosen={keyOf(item) === chosen || undefined} data-wire={index === first ? "first" : index === last ? "last" : index > first && index < last ? "through" : undefined} key={keyOf(item)}>{on[index] ? <i data-tone={laneOf(item).tone}><span className="sr-only">changes it</span></i> : null}</td>)}</tr>;
            })}</tbody>
          </table>
        </div>
      ) : <EmptyNote>They can be merged in any order.</EmptyNote>}
    </Panel>
  );
}

export function Workspace({ app, config }) {
  const { health, loading, result } = app;
  const [chosen, setChosen] = useState("");
  const help = <TokenHelp health={health} missing="Add a GitHub token that can read pull requests. To see known security problems too, let it read Dependabot alerts." refused="GitHub did not accept the token, so pull requests and alerts may be missing." />;
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  if (!result) return <><Panel><PanelHead title="No plan yet" /><EmptyNote><span>{app.repository ? `The dependencies of ${app.repository} have not been scanned yet.` : "Choose a repository, and DepTriage sorts its waiting upgrades."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a repository</button></EmptyNote></Panel>{help}</>;

  const { metrics = {} } = result;
  const items = byUrgency(result.items);
  const picked = items.find((item) => keyOf(item) === chosen) || items[0];
  return (
    <>
      <Panel>
        <PanelHead note={`${result.repo}, read ${age(result.created_at)}. The colored wheel shows how big the step is.`} title="Upgrade plan"><CopyButton content={scanMarkdown(result)} label="Copy the plan" onError={app.setError} /></PanelHead>
        <div className="plan">{LANES.map((lane) => <Lane chosen={picked && keyOf(picked)} items={items.filter((item) => laneOf(item) === lane)} key={lane.id} lane={lane} onChoose={setChosen} />)}</div>
      </Panel>
      <WarningsPanel format={warningLabel} warnings={result.warnings} />
      {picked ? <div className="comb-split"><Impact app={app} item={picked} items={items} /><Panel><PanelHead title="This scan" /><Facts facts={[["Pull requests read", metrics.scanned_pull_requests], ["About dependencies", metrics.dependency_pull_requests], ["Alerts found", metrics.open_alerts], ["Tracked", metrics.tracked_items], ["Used when it runs", metrics.runtime_updates], ["Major steps", metrics.major_updates]]} /></Panel></div> : null}
      {items.length ? <Collisions chosen={picked && keyOf(picked)} items={items} onChoose={setChosen} /> : null}
      <RelatedWork about={{ repo: result.repo }} product="dep-triage" />
      <FindingsPanel app={app} config={config} />
      {help}
    </>
  );
}
