// Every saved lesson: read it, pin it, mute it, and see what an agent would be told.
import { useCallback, useEffect, useMemo, useState } from "react";
import { CopyButton, Dialog, Facts, ListControls, MoreList, OutsideLink, Panel, PanelHead, Row, RunField, State, choices, plainText, readJson, useSavedDashboardViews } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { STANDINGS, confidenceOf, frequency, kindLabel, plural, sameRepository, standingOf } from "./memory.js";

const json = (body) => ({ method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
const ORDERS = [{ value: "confidence", label: "Highest confidence" }, { value: "frequency", label: "Most repeated" }, { value: "title", label: "Title, A to Z" }];

function Lesson({ busy, entry, onClose, onStanding }) {
  const standing = standingOf(entry);
  return (
    <Dialog onClose={onClose} title={plainText(entry.title)}>
      <div className="comb-actions"><State tone={standing.tone}>{standing.label}</State></div>
      <p>{plainText(entry.detail)}</p>
      <div><h3 className="comb-fine">What an agent is told</h3><p className="prompt-line">{entry.prompt_line}</p></div>
      <Facts facts={[["Kind", kindLabel(entry.kind)], ["Repository", entry.repo], ["Confidence", `${Math.round(entry.confidence || 0)} of 100`], frequency(entry)]} />
      <p className="comb-fine">{confidenceOf(entry).why}</p>
      {entry.tags?.length ? <p className="comb-fine">{entry.tags.join(", ")}</p> : null}
      <div className="comb-actions">{Object.entries(STANDINGS).map(([id, item]) => <button className="comb-button" data-small disabled={busy || standing === item} key={id} onClick={() => onStanding(entry, id)} type="button">{item.action}</button>)}</div>
      <p className="comb-fine">A pinned rule comes first when a product asks. A muted lesson is kept but never told.</p>
      <h3 className="comb-fine">{plural(entry.evidence?.length, "piece", "pieces")} of evidence</h3>
      <ul className="comb-evidence">{(entry.evidence || []).map((item, index) => <li key={`${item.title}-${index}`}><b>{item.title || "Evidence"}</b>{item.path ? <span className="comb-path"> {item.path}</span> : null}{item.excerpt ? <p>{item.excerpt}</p> : null}{item.url ? <OutsideLink href={item.url}>Open it</OutsideLink> : null}</li>)}</ul>
    </Dialog>
  );
}

/** Asks for the same context that a product gets before it works on a change. */
function Preview({ apiBase, fetcher, onError, repo }) {
  const [form, setForm] = useState({ consumer: IN_TENDWRIGHT ? "trust-gate" : "agent", task_summary: "", changed_paths: "", diff_summary: "" });
  const [answer, setAnswer] = useState(null);
  const [busy, setBusy] = useState(false);
  async function ask(event) {
    event.preventDefault();
    setBusy(true);
    onError("");
    try {
      setAnswer(await readJson(await fetcher(`${apiBase}/context`, json({ ...form, repo, changed_paths: form.changed_paths.split("\n").map((path) => path.trim()).filter(Boolean), limit: 6 }))));
    } catch (error) { onError(error.message); } finally { setBusy(false); }
  }
  const fields = [
    { key: "consumer", label: "Who asks", placeholder: IN_TENDWRIGHT ? "trust-gate, repo-reaper, merge-keeper" : "The name of your agent" }, { key: "task_summary", label: "The task", placeholder: "Fix the flaky worker timeout" },
    { key: "changed_paths", label: "Changed files, one on each line", type: "textarea", rows: 3 }, { key: "diff_summary", label: "What the change does", type: "textarea", rows: 2 },
  ];
  return (
    <Panel>
      <PanelHead note={repo ? `Lessons of ${repo} that fit a task and its files` : "Choose one repository in the list first"} title="What would an agent be told?" />
      <form onSubmit={ask}><div className="comb-form">{fields.map((field) => <RunField field={field} form={form} key={field.key} setForm={setForm} />)}</div><button className="comb-button" data-main disabled={busy || !repo} type="submit">{busy ? "Asking…" : "Ask"}</button></form>
      <p className="comb-fine comb-after">Asking counts as one check of the guardrails that fit.</p>
      {answer ? (
        <div aria-live="polite" className="told">
          <PanelHead note={answer.summary} title={plural(answer.entries?.length, "lesson")}><CopyButton content={(answer.prompt_lines || []).join("\n")} label="Copy the lines" onError={onError} /></PanelHead>
          {(answer.entries || []).map((entry) => <Row detail={entry.prompt_line} key={entry.id || entry.memory_ref} title={plainText(entry.title)} />)}
          {(answer.guardrails || []).map((rail) => <Row detail={rail.instruction} end={<State tone={rail.severity === "block" ? "bad" : "warn"}>Guardrail</State>} key={`${rail.guardrail_id}-${rail.consumer}`} title={rail.title} />)}
        </div>
      ) : null}
    </Panel>
  );
}

export function Library({ apiBase, app, fetcher }) {
  const { refresh, setError } = app;
  const [repos, setRepos] = useState([]);
  const [memories, setMemories] = useState(null);
  const [repo, setRepo] = useState(app.repository || app.form.repo || "");
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState("");
  const [busy, setBusy] = useState(false);
  const views = useSavedDashboardViews({ storageKey: "repo-memory.v3.memory-library", defaultView: { kind: "all", disposition: "all", sort: "confidence" } });
  const { view } = views;
  const load = useCallback(async () => {
    try {
      const [known, saved] = await Promise.all(["repos", "memories"].map(async (path) => readJson(await fetcher(`${apiBase}/${path}`))));
      setRepos(known.repos || []);
      setMemories(saved.memories || []);
    } catch (error) { setError(error.message); }
  }, [apiBase, fetcher, setError]);
  useEffect(() => { load(); }, [load]);
  useEffect(() => { if (app.repository) setRepo(app.repository); }, [app.repository]);

  const inRepo = useMemo(() => (memories || []).filter((entry) => !repo || sameRepository(entry.repo, repo)), [memories, repo]);
  const needle = query.trim().toLowerCase();
  const visible = inRepo
    .filter((entry) => (view.kind === "all" || entry.kind === view.kind) && (view.disposition === "all" || (entry.disposition || "signal") === view.disposition) && (!needle || [entry.title, entry.detail, entry.prompt_line, ...(entry.tags || []), ...(entry.evidence || []).map((item) => item.path)].join(" ").toLowerCase().includes(needle)))
    .sort((left, right) => (view.sort === "frequency" ? (right.frequency || 0) - (left.frequency || 0) : view.sort === "title" ? left.title.localeCompare(right.title) : (right.confidence || 0) - (left.confidence || 0)));
  const filters = [
    { key: "kind", label: "Kind", value: view.kind, options: choices(inRepo.map((entry) => entry.kind), kindLabel) },
    { key: "disposition", label: "Standing", value: view.disposition, options: [{ value: "all", label: "All" }, ...Object.entries(STANDINGS).map(([value, item]) => ({ value, label: item.label }))] },
  ];

  async function decide(entry, disposition) {
    setBusy(true);
    setError("");
    try {
      await readJson(await fetcher(`${apiBase}/memories/curation`, json({ repo: entry.repo, memory_ref: entry.memory_ref, disposition, pinned: disposition === "policy" })));
      await load();
      refresh(false);
    } catch (error) { setError(error.message); } finally { setBusy(false); }
  }

  const keyOf = (entry) => `${entry.repo}|${entry.memory_ref || entry.id}`;
  const shown = (memories || []).find((entry) => keyOf(entry) === open);
  const known = repos.some((item) => sameRepository(item.repo, repo));
  return (
    <div className="comb-split">
      <Panel>
        <PanelHead note={memories ? `${visible.length} shown, ${inRepo.length} ${repo ? `from ${repo}` : "from every repository"}, ${memories.length} in all` : "Loading…"} title="Lessons">
          <select aria-label="Repository" className="comb-input library-repo" onChange={(event) => setRepo(event.target.value)} value={repos.find((item) => sameRepository(item.repo, repo))?.repo || repo}><option value="">All repositories</option>{repo && !known ? <option value={repo}>{repo}</option> : null}{repos.map((item) => <option key={item.repo} value={item.repo}>{item.repo}</option>)}</select>
        </PanelHead>
        <ListControls filters={filters} onQuery={setQuery} onReset={() => { views.resetView(); setQuery(""); }} query={query} searchLabel="Search title, lesson, file, tag…" sortOptions={ORDERS} views={views} />
        {memories ? <MoreList empty="No lesson matches this view." first={8} items={visible} noun="lessons" renderItem={(entry) => { const standing = standingOf(entry); return <Row detail={`${kindLabel(entry.kind)}, ${confidenceOf(entry).short}${repo ? "" : `, ${entry.repo}`}. ${plainText(entry.prompt_line || entry.detail)}`} end={<State tone={standing.tone}>{standing.label}</State>} key={keyOf(entry)} onClick={() => setOpen(keyOf(entry))} title={plainText(entry.title)} />; }} resetKey={`${repo}|${query}|${JSON.stringify(view)}`} /> : null}
      </Panel>
      <Preview apiBase={apiBase} fetcher={fetcher} key={repo} onError={setError} repo={repo} />
      {shown ? <Lesson busy={busy} entry={shown} onClose={() => setOpen("")} onStanding={decide} /> : null}
    </div>
  );
}
