import { useState } from "react";
import { EmptyNote, Panel, PanelHead, State, age } from "@patchhivehq/ui";
import { BANDS, ROOMS, bandOf, nameOf, plural, roomOf, severityOf, severityTone, shelvesOf } from "./locks.js";

const ON_A_SHELF = 3;

/** An open padlock. The number inside is how many alerts it stands for. */
export function Lock({ count, severity, small }) {
  return (
    <svg aria-hidden="true" className="lock" data-full={severity === "critical" || undefined} data-small={small || undefined} data-tone={severityTone(severity)} viewBox="0 0 36 38">
      <path className="lock-bow" d="M10 17V11a7 7 0 0 1 13.4-2.9" />
      <rect height="19" rx="5" width="28" x="4" y="16.5" />
      {small ? null : <text textAnchor="middle" x="18" y="31">{count}</text>}
    </svg>
  );
}

function LockButton({ chosen, entry, onChoose }) {
  const { findings, top } = entry;
  const name = `${nameOf(top)}, ${severityOf(top)}, score ${top.score}, ${plural(findings.length, "alert")}`;
  return <button aria-label={name} aria-pressed={entry.key === chosen} onClick={() => onChoose(entry.key)} title={`${nameOf(top)}\n${top.location || ""}\nScore ${top.score}`} type="button"><Lock count={findings.length} severity={severityOf(top)} /></button>;
}

function Room({ cases, chosen, onChoose, room }) {
  const [all, setAll] = useState(false);
  const first = Math.max(0, cases.findIndex((entry) => entry.key === chosen) >= ON_A_SHELF ? cases.length : ON_A_SHELF);
  const shown = all ? cases : cases.slice(0, first);
  return (
    <div className="room" data-room={room.id}>
      {shown.map((entry) => <LockButton chosen={chosen} entry={entry} key={entry.key} onChoose={onChoose} />)}
      {cases.length > shown.length ? <button aria-label={`Show ${cases.length - shown.length} more here`} className="room-more" onClick={() => setAll(true)} type="button">+{cases.length - shown.length}</button> : null}
    </div>
  );
}

/** How urgent each problem is, and how many walls are between it and the outside world. */
export function Wall({ actions, cases, chosen, onChoose, result }) {
  return (
    <Panel>
      <PanelHead note={`${result.repo}, read ${age(result.created_at)}. Higher is more urgent, and further left is closer to an attacker.`} title="How close is the danger?">{actions}</PanelHead>
      {cases.length ? (
        <div className="wall">
          <div className="wall-names"><span>Outside world</span>{ROOMS.map((room) => <b key={room.id}>{room.title}<small>{cases.filter((entry) => roomOf(entry.top) === room).length || "none"}</small></b>)}</div>
          {BANDS.map((band) => {
            const alerts = cases.flatMap((entry) => entry.findings).filter((finding) => bandOf(finding) === band).length;
            return (
              <section aria-label={band.label} className="band" data-tone={band.tone} key={band.id}>
                <header><h3>{band.label}</h3><b>{alerts}</b><small>{band.note}</small></header>
                <div>{shelvesOf(band, cases).map((shelf, index) => (
                  <div className="shelf" data-empty={shelf.every((room) => !room.length) || undefined} key={index}>{shelf.map((room, place) => <Room cases={room} chosen={chosen} key={ROOMS[place].id} onChoose={onChoose} room={ROOMS[place]} />)}</div>
                ))}</div>
              </section>
            );
          })}
        </div>
      ) : <EmptyNote>No open alerts in what this scan read.</EmptyNote>}
      {cases.length ? <p className="wall-key"><State tone="bad">Critical (filled) or high</State><State tone="warn">Medium</State><State>Low or unknown</State><span>The number is how many alerts one lock stands for. Where something runs is a guess from its path. It does not prove that someone can attack it.</span></p> : null}
    </Panel>
  );
}
