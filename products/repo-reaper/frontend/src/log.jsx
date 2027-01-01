// What the agents say. One issue can be picked, and then only its journey is shown.
import { useEffect, useRef, useState } from "react";
import { EmptyNote, MoreList, Panel, PanelHead, Row, State } from "@patchhivehq/ui";
import { IssueDialog } from "./queue.jsx";
import { LINE_LIMIT, journeyOf } from "./stream.js";
import { plural, reasonLabel, statusLabel, statusTone } from "./words.js";

const TONES = { error: ["bad", "Error"], warn: ["warn", "Warning"] };

function Line({ line, number }) {
  const [tone, word] = TONES[line.tone] || [];
  return <Row detail={[number ? `#${number}` : "", line.agent, line.at].filter(Boolean).join(" · ")} end={word ? <State tone={tone}>{word}</State> : null} title={line.text} />;
}

export function Log({ onShowAll, picked, run }) {
  const [open, setOpen] = useState(false);
  const top = useRef(null);
  const key = picked ? `${picked.repo}#${picked.number}` : "";
  // The log is below the queue, so what was asked for may be out of sight.
  useEffect(() => {
    if (!key) return;
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    top.current.scrollIntoView({ behavior: still ? "auto" : "smooth", block: "nearest" });
  }, [key]);
  // A journey is read from its start. The log of everything has its news at the top.
  const lines = picked ? journeyOf(run, picked) : [...run.lines].reverse();
  const numbers = new Map(run.issues.map((issue) => [String(issue.id), issue.number]));
  const reason = picked && reasonLabel(picked.reason);
  const empty = picked ? "No agent has worked on this issue in this run." : run.running ? "The first step has not been reported yet." : "What the agents do appears here during a run.";
  return (
    <div className="reaper-log" ref={top}>
      <Panel>
        <PanelHead
          note={picked ? `The journey of ${picked.repo} #${picked.number}, from its start` : `${run.saved ? "The saved steps of the run" : "What the agents say"}, newest first. Pick an issue in the queue to follow it.`}
          title={run.saved ? "Replay" : "Live log"}
        >
          {picked ? <button className="comb-button" data-small onClick={onShowAll} type="button">Show every issue</button> : null}
        </PanelHead>
        <div aria-live="polite">
          {picked ? (
            <div className="reaper-picked">
              <div><b>{picked.title}</b>{reason ? <p className="comb-fine">{reason}</p> : null}</div>
              <State tone={statusTone(picked.status)}>{statusLabel(picked.status)}</State>
              <button className="comb-button" data-small onClick={() => setOpen(true)} type="button">Details</button>
            </div>
          ) : null}
        </div>
        {run.dropped ? <p className="comb-fine">{plural(run.dropped, "earlier line")} went past the {LINE_LIMIT} that this page keeps. The saved run has every step.</p> : null}
        {lines.length ? <MoreList first={picked ? 40 : 8} items={lines} more={50} noun="lines" renderItem={(line, index) => <Line key={picked ? index : lines.length - index} line={line} number={picked ? "" : numbers.get(line.issue)} />} resetKey={`${run.runId}|${key}`} /> : <EmptyNote>{empty}</EmptyNote>}
      </Panel>
      {picked && open ? <IssueDialog issue={picked} onClose={() => setOpen(false)} run={run} /> : null}
    </div>
  );
}
