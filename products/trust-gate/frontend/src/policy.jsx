// What TrustGate blocks in each repository, and the words of its reports.
import { useCallback, useEffect, useState } from "react";
import { Dialog, EmptyNote, Panel, PanelHead, PanelTabs, Row, RunField, State, readJson } from "@patchhivehq/ui";
import { DEFAULT_RULES, formToRules, isRepository, rulesToForm, sameRepository } from "./policy.js";

const REPO = { key: "repo", label: "Repository", placeholder: "owner/repository" };
const area = (key, label, rows, help) => ({ key, label, rows, help, type: "textarea" });
const RULE_FIELDS = [
  REPO,
  { key: "max_files", label: "Most files", type: "number", min: 1 }, { key: "max_additions", label: "Most added lines", type: "number", min: 1 }, { key: "max_deletions", label: "Most removed lines", type: "number", min: 1 },
  area("blocked_paths", "Blocked paths", 2, "A change here closes the gate. Separate entries with commas."),
  area("warn_paths", "Sensitive paths", 2, "A change here asks for a person."),
  area("require_test_for_paths", "Paths that need tests", 2), area("test_paths", "How to recognize a test", 2),
  area("suspicious_terms", "Suspicious words", 3, "TODO and FIXME count only in capitals. Token, secret and password count only when a fixed value is assigned to them."),
  area("blocked_terms", "Forbidden words", 2, "The start of a known key counts only with a real-looking value after it, so “task-panel” does not match “sk-”."),
  area("notes", "Notes", 2),
];
const TEMPLATE_FIELDS = [REPO, area("check_title_template", "Title of the check", 1), area("check_summary_template", "Summary of the check", 4), area("check_text_template", "Text of the check", 4), area("comment_template", "Comment on the pull request", 14), area("notes", "Notes", 2)];
const asJson = (body) => ({ method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

export function Policy({ apiBase, app, fetcher }) {
  const { refresh, setError } = app;
  const wanted = app.repository || app.form.repo || "";
  const [tab, setTab] = useState("rules");
  const [server, setServer] = useState(null);
  const [rules, setRules] = useState({ ...DEFAULT_RULES, repo: wanted });
  const [texts, setTexts] = useState(null);
  const [saved, setSaved] = useState("");
  const [leaving, setLeaving] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [ruleSets, packs, templates] = await Promise.all(["rules", "rule-packs", "templates"].map(async (path) => readJson(await fetcher(`${apiBase}/${path}`))));
      const next = { rules: ruleSets.rules || [], packs: packs.packs || [], templates: templates.templates || [], variables: templates.variables || [], defaults: templates.defaults || {} };
      setServer(next);
      return next;
    } catch (error) {
      setError(error.message);
      return null;
    }
  }, [apiBase, fetcher, setError]);

  /** Shows what is saved for a repository, or the defaults under its name. */
  const show = useCallback((repo, from) => {
    const ownRules = from.rules.find((item) => sameRepository(item.repo, repo));
    const ownTexts = from.templates.find((item) => sameRepository(item.repo, repo));
    setRules(ownRules ? rulesToForm(ownRules.rules) : { ...DEFAULT_RULES, repo });
    setTexts({ notes: "", ...from.defaults, ...ownTexts?.templates, repo: ownTexts?.repo || repo });
    setSaved("");
  }, []);
  useEffect(() => { load().then((next) => next && show(wanted, next)); }, [load, show, wanted]);

  async function change(done, path, options) {
    setBusy(true);
    setError("");
    try {
      await readJson(await fetcher(`${apiBase}/${path}`, options));
      await load();
      refresh(false);
      setSaved(done);
    } catch (error) {
      setError(error.message);
    } finally {
      setBusy(false);
      setLeaving("");
    }
  }

  if (!server || !texts) return <Panel><p className="comb-empty" role="status">{app.error ? "The policy could not be read." : "Loading…"}</p></Panel>;
  const isRules = tab === "rules";
  const form = isRules ? rules : texts;
  const setForm = isRules ? setRules : setTexts;
  const sets = isRules ? server.rules : server.templates;
  const known = sets.some((item) => sameRepository(item.repo, form.repo));
  const noun = isRules ? "rules" : "report texts";

  function save(event) {
    event.preventDefault();
    const body = isRules ? formToRules(rules) : { ...texts, repo: texts.repo.trim(), notes: texts.notes.trim() };
    change(`The ${noun} for ${body.repo} are saved.`, tab, asJson(body));
  }

  return (
    <div className="comb-split">
      <Panel>
        <PanelHead note={known ? "Saved for this repository" : isRepository(form.repo) ? "Nothing saved for this repository, so the defaults apply" : "Name a repository to save its own policy"} title={isRules ? "Rules" : "Report texts"}>
          <PanelTabs active={tab} label="Policy" onChange={(next) => { setTab(next); setSaved(""); }} tabs={[{ id: "rules", label: "Rules" }, { id: "templates", label: "Report texts" }]} />
        </PanelHead>
        <div aria-live="polite">{saved ? <p className="comb-notice" data-tone="good">{saved}</p> : null}</div>
        {isRules && server.packs.length ? <div className="packs"><p className="comb-fine">Start from a ready-made set. It fills the form, and nothing is saved until you save it.</p>{server.packs.map((pack) => <button className="comb-button" data-small key={pack.id} onClick={() => setRules({ ...rulesToForm(pack.rules), repo: rules.repo })} title={pack.description} type="button">{pack.label}</button>)}</div> : null}
        <form className="policy-form" onSubmit={save}>
          <div className="comb-form">{(isRules ? RULE_FIELDS : TEMPLATE_FIELDS).map((field) => <RunField field={field} form={form} key={field.key} setForm={setForm} />)}</div>
          <button className="comb-button" data-main disabled={busy || !isRepository(form.repo)} type="submit">Save the {noun}</button>
        </form>
      </Panel>
      <div className="comb-stack">
        <Panel>
          <PanelHead note={`Repositories with their own ${noun}`} title="Saved" />
          {sets.map((item) => <div className="saved-policy" key={item.repo}><Row detail={isRules ? item.rules.notes || `${item.rules.blocked_paths.length} blocked and ${item.rules.warn_paths.length} sensitive paths` : item.templates.notes} end={sameRepository(item.repo, form.repo) ? <State tone="good">Shown</State> : null} onClick={() => show(item.repo, server)} title={item.repo} /><button className="comb-button" data-danger data-small disabled={busy} onClick={() => setLeaving(item.repo)} type="button">Delete</button></div>)}
          {sets.length ? null : <EmptyNote>None yet. Every repository uses the defaults.</EmptyNote>}
        </Panel>
        {isRules ? null : <Panel><PanelHead note="TrustGate fills these in" title="Available placeholders" /><dl className="variables">{server.variables.map((variable) => <div key={variable.key}><dt>{`{{${variable.key}}}`}</dt><dd>{variable.description}</dd></div>)}</dl></Panel>}
      </div>
      {leaving ? <Dialog onClose={() => setLeaving("")} title={`Delete the ${noun} for ${leaving}?`}><p>The defaults apply to this repository again. Reviews that are already saved do not change.</p><div className="comb-actions"><button className="comb-button" data-danger disabled={busy} onClick={() => change(`The ${noun} for ${leaving} are deleted.`, `${tab}/${encodeURIComponent(leaving)}`, { method: "DELETE" })} type="button">Delete them</button><button className="comb-button" onClick={() => setLeaving("")} type="button">Keep them</button></div></Dialog> : null}
    </div>
  );
}
