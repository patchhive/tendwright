import { useState } from "react";
import { State, age, plainText } from "@patchhivehq/ui";
import { confidenceOf, frequency, kindLabel, lessonGraph, plural, standingOf } from "./memory.js";

const STEP = 62;

/** The lines between a side and the lesson in the middle. */
function Links({ count, height, lit, side }) {
  const top = (height - count * STEP) / 2;
  return (
    <svg aria-hidden="true" className="graph-links" preserveAspectRatio="none" style={{ height }} viewBox={`0 0 60 ${height}`}>
      {Array.from({ length: count }, (_, index) => {
        const y = top + index * STEP + STEP / 2;
        const middle = height / 2 + (index - (count - 1) / 2) * 7;
        return <path d={side === "left" ? `M0 ${y} C30 ${y} 30 ${middle} 60 ${middle}` : `M0 ${middle} C30 ${middle} 30 ${y} 60 ${y}`} data-lit={lit(index) || undefined} key={index} />;
      })}
    </svg>
  );
}

const SOURCE_TYPES = { merged_pr: "merged pull request", review_feedback: "review", review_comment: "review comment", closed_issue: "closed issue", issue: "issue", failguard_path: "a file it names", failguard_evidence: "a note in FailGuard" };

export function LessonGraph({ entry, guardrails, onGuardrail }) {
  const [over, setOver] = useState(null);
  const { files, guards, moreFiles, moreGuards, moreSources, sources } = lessonGraph(entry, guardrails);
  const right = [...files.map((file) => ({ file, key: file.path })), ...guards.map((guard) => ({ guard, key: `rail-${guard.rail.id}` }))];
  const height = Math.max(sources.length, right.length, 4) * STEP;
  const lights = {
    source: (source) => !over || over === source.key || source.files.includes(over),
    target: (item) => !over || over === item.key || sources.find((source) => source.key === over)?.files.includes(item.key),
  };
  const hover = (key) => ({ onBlur: () => setOver(null), onFocus: () => setOver(key), onMouseEnter: () => setOver(key), onMouseLeave: () => setOver(null) });
  const standing = standingOf(entry);
  return (
    <div className="graph">
      <ul aria-label="Where it comes from">{sources.map((source) => {
        const body = <><b>{source.key}</b><small>{[SOURCE_TYPES[source.type] || String(source.type || "").replaceAll("_", " "), source.count > 1 && `${source.count} notes`].filter(Boolean).join(", ")}</small></>;
        return <li data-dim={!lights.source(source) || undefined} key={source.key} title={source.excerpt} {...hover(source.key)}>{/^https:/.test(source.url) ? <a href={source.url} rel="noreferrer" target="_blank">{body}</a> : <div>{body}</div>}</li>;
      })}{sources.length ? null : <li className="graph-none">No linked evidence</li>}</ul>
      <Links count={sources.length} height={height} lit={(index) => over && lights.source(sources[index])} side="left" />
      <article>
        <small>{kindLabel(entry.kind)}</small>
        <h3>{plainText(entry.title)}</h3>
        <p>{plainText(entry.detail)}</p>
        <div className="graph-facts"><State tone={standing.tone}>{standing.label}</State><span>{frequency(entry).join(" ").toLowerCase()}</span></div>
        <details className="graph-why"><summary>{confidenceOf(entry).label}</summary><p>{confidenceOf(entry).why}</p></details>
      </article>
      <Links count={right.length} height={height} lit={(index) => over && lights.target(right[index])} side="right" />
      <ul aria-label="What it touches">{right.map((item) => (
        <li data-dim={!lights.target(item) || undefined} data-guard={item.guard ? "" : undefined} key={item.key} {...hover(item.key)}>
          {item.file ? <div tabIndex={0}><b>{item.file.path}</b><small>in {plural(item.file.count, "piece", "pieces")} of evidence</small></div> : <button onClick={() => onGuardrail(item.guard.rail)} type="button"><b>{item.guard.rail.title}</b><small>{item.guard.own ? "guardrail made from it" : "guardrail on the same files"}</small></button>}
        </li>
      ))}{right.length ? null : <li className="graph-none">No single file. It holds for the whole repository.</li>}</ul>
      {moreSources || moreFiles || moreGuards ? <p className="comb-fine graph-more">Not drawn: {[moreSources && plural(moreSources, "more source"), moreFiles && plural(moreFiles, "more file"), moreGuards && plural(moreGuards, "more guardrail")].filter(Boolean).join(", ")}. {entry.updated_at ? `Updated ${age(entry.updated_at)}.` : ""}</p> : null}
    </div>
  );
}
