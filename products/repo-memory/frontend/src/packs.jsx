// The lessons of one run as text for an agent, and how they moved since the run before.
import { useEffect, useState } from "react";
import { CopyButton, EmptyNote, Panel, PanelHead, plainText, readJson } from "@patchhivehq/ui";
import { kindLabel, plural } from "./memory.js";

const MOVES = [
  { id: "new_entries", label: "New", tone: "run", sign: "+" }, { id: "strengthened_entries", label: "Stronger", tone: "good", sign: "↑" },
  { id: "faded_entries", label: "Weaker", tone: "warn", sign: "↓" }, { id: "retired_entries", label: "Gone", tone: "neutral", sign: "–" },
];

function Move({ item, move }) {
  const { current_confidence: now, previous_confidence: before } = item;
  return <li title={item.prompt_line}><b>{plainText(item.title)}</b><small>{kindLabel(item.kind)}{now != null && before != null && Math.round(now) !== Math.round(before) ? `, ${Math.round(before)}% to ${Math.round(now)}% sure` : ""}{item.delta_frequency && move.id !== "new_entries" && move.id !== "retired_entries" ? `, seen ${item.previous_frequency} then ${item.current_frequency} times` : ""}</small></li>;
}

export function Packs({ apiBase, app, fetcher }) {
  const { history, result, setError } = app;
  const [runId, setRunId] = useState(result?.id || "");
  const [read, setRead] = useState(null);
  const wanted = runId || result?.id || history[0]?.id || "";
  useEffect(() => {
    if (!wanted) return undefined;
    let current = true;
    setRead(null);
    Promise.all(["prompt-pack", "diff"].map((part) => fetcher(`${apiBase}/history/${encodeURIComponent(wanted)}/${part}`).then(readJson)))
      .then(([pack, diff]) => current && setRead({ pack, diff }))
      .catch((error) => { if (current) { setRead({ failed: true }); setError(error.message); } });
    return () => { current = false; };
  }, [apiBase, fetcher, setError, wanted]);

  if (!wanted) return <Panel><PanelHead title="No run yet" /><EmptyNote>Learn from a repository first. Every run makes a prompt pack.</EmptyNote></Panel>;
  const { diff, failed, pack } = read || {};
  const text = pack?.prompt_pack || "";
  return (
    <>
      <Panel>
        <PanelHead note={diff ? plainText(diff.summary) : failed ? "This run could not be read" : "Loading…"} title={diff && !diff.previous_run_id ? "The first run of this repository" : "How the lessons moved"}>
          <select aria-label="Run" className="comb-input library-repo" onChange={(event) => setRunId(event.target.value)} value={wanted}>{history.some((entry) => entry.id === wanted) ? null : <option value={wanted}>The run on the page</option>}{history.map((entry) => <option key={entry.id} value={entry.id}>{entry.repo}, {new Date(entry.created_at).toLocaleString()}</option>)}</select>
        </PanelHead>
        {diff ? <div className="moves">{MOVES.map((move) => (
          <section data-tone={move.tone} key={move.id}>
            <h3><i aria-hidden="true">{move.sign}</i>{move.label}<b>{diff.counts?.[move.id] ?? "Unknown"}</b></h3>
            <ul>{(diff[move.id] || []).slice(0, 8).map((item) => <Move item={item} key={item.memory_ref} move={move} />)}</ul>
            {(diff[move.id] || []).length > 8 ? <p className="comb-fine">and {diff[move.id].length - 8} more</p> : null}
          </section>
        ))}</div> : null}
      </Panel>
      <Panel>
        <PanelHead note={text ? `${plural(text.split("\n").filter((line) => line.startsWith("- ")).length, "lesson")} as plain text. Give it to an agent before it starts.` : "Nothing to hand over"} title="Prompt pack">{text ? <CopyButton content={text} label="Copy the pack" onError={setError} /> : null}</PanelHead>
        {text ? <pre className="comb-pre" tabIndex={0}>{text}</pre> : <EmptyNote>{read ? "This run made no prompt pack." : "Loading…"}</EmptyNote>}
      </Panel>
    </>
  );
}
