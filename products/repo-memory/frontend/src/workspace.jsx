import { useEffect, useState } from "react";
import { CopyButton, EmptyNote, Facts, FindingsPanel, MoreList, Panel, PanelHead, RelatedWork, TokenHelp, age, plainText, readJson } from "@patchhivehq/ui";
import { LessonGraph } from "./graph.jsx";
import { byStrength, kindLabel, plural, runMarkdown } from "./memory.js";

/** Opens one guardrail in FailGuard. */
export function openGuardrail(app, id) {
  const url = new URL(window.location.href);
  url.searchParams.set("guardrail", id);
  window.history.replaceState({}, "", url);
  app.setActiveTab("failguard");
}

export function Workspace({ apiBase, app, config, fetcher }) {
  const { health, loading, result } = app;
  const [chosen, setChosen] = useState("");
  const [query, setQuery] = useState("");
  const [guardrails, setGuardrails] = useState([]);
  const [unread, setUnread] = useState(false);
  useEffect(() => {
    let current = true;
    fetcher(`${apiBase}/failguard/guardrails?status=active`).then(readJson).then((data) => current && setGuardrails(data.guardrails || [])).catch(() => current && setUnread(true));
    return () => { current = false; };
  }, [apiBase, fetcher]);

  const help = <TokenHelp health={health} missing="Add a GitHub token that can read the repository, its pull requests and issues before you learn from it. Saved lessons and FailGuard work without one." refused="GitHub did not accept the token. Saved lessons and FailGuard still work." />;
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  if (!result) return <><Panel><PanelHead title="Nothing learned yet" /><EmptyNote><span>{app.repository ? `RepoMemory has not read the history of ${app.repository} yet.` : "Choose a repository, and RepoMemory learns from its merged work and reviews."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a repository</button></EmptyNote></Panel>{help}</>;

  const { summary = {} } = result;
  // A lesson from FailGuard is saved as a run that read nothing.
  const byHand = !result.params?.since_days;
  const needle = query.trim().toLowerCase();
  const lessons = byStrength(result.entries).filter((entry) => !needle || [entry.title, entry.detail, kindLabel(entry.kind), ...(entry.tags || []), ...(entry.evidence || []).map((item) => item.path)].join(" ").toLowerCase().includes(needle));
  const keyOf = (entry) => entry.memory_ref || entry.id;
  const picked = (result.entries || []).find((entry) => keyOf(entry) === chosen) || lessons[0];
  return (
    <>
      <Panel>
        <PanelHead note={`What ${result.repo} taught, where each lesson comes from, and what it touches. Read ${age(result.created_at)}.`} title="The lesson and its roots" />
        {result.entries?.length ? (
          <div className="roots">
            <div>
              <input aria-label="Find a lesson" className="comb-input" onChange={(event) => setQuery(event.target.value)} placeholder="Word, file or tag" type="search" value={query} />
              <div className="lesson-list"><MoreList empty="No lesson matches." first={6} items={lessons} noun="lessons" renderItem={(entry) => <button aria-pressed={entry === picked} key={keyOf(entry)} onClick={() => setChosen(keyOf(entry))} type="button"><b>{plainText(entry.title)}</b><small>{kindLabel(entry.kind)}</small></button>} resetKey={`${result.id}|${needle}`} /></div>
            </div>
            {picked ? <LessonGraph entry={picked} guardrails={guardrails} onGuardrail={(rail) => openGuardrail(app, rail.id)} /> : null}
          </div>
        ) : <EmptyNote>No pattern in this history was strong enough to keep.</EmptyNote>}
        {unread ? <p className="comb-fine comb-after">The guardrails could not be read, so they are missing here.</p> : null}
      </Panel>
      {summary.partial_read_warnings ? <p className="comb-notice" data-tone="warn">{plural(summary.partial_read_warnings, "read")} from GitHub did not work, so lessons may be missing. Give the token more access and learn again.</p> : null}
      <RelatedWork about={{ repo: result.repo }} product="repo-memory" />
      <div className="comb-split">
        <FindingsPanel app={app} config={config} />
        <div className="comb-stack">
          <Panel>
            <PanelHead note={byHand ? "FailGuard added to what was known. GitHub was not read for this" : `${result.params.since_days} days back`} title={byHand ? "Saved by FailGuard" : "What it read"}><CopyButton content={runMarkdown(result)} label="Copy it" onError={app.setError} /></PanelHead>
            <Facts facts={[...(byHand ? [] : [["Merged pull requests", summary.merged_prs_analyzed], ["Review notes", summary.review_feedback_items], ["Closed issues", summary.closed_issues_analyzed], ["Reads that failed", summary.partial_read_warnings]]), ["Lessons", summary.memories_created], ["Habits", summary.conventions], ["Failures", summary.failures], ["Busy places", summary.hotspots]]} />
          </Panel>
          <Panel>
            <PanelHead note="The lessons of this run as text for an agent" title="Prompt pack">{result.prompt_pack ? <CopyButton content={result.prompt_pack} label="Copy the pack" onError={app.setError} /> : null}</PanelHead>
            {result.prompt_pack ? <details className="comb-more-checks"><summary>Show the pack</summary><pre className="comb-pre">{result.prompt_pack}</pre></details> : <EmptyNote>This run made no prompt pack.</EmptyNote>}
          </Panel>
        </div>
      </div>
      {help}
    </>
  );
}

