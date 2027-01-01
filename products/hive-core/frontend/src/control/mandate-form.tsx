import { useState, type ReactNode } from "react";
import { Dialog } from "@patchhivehq/ui";

import { createMandate, updateMandate, type MandateAutonomy, type MandateConfig, type MandateRecord } from "@/lib/mandates";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";

/** What a mandate asks to be allowed to do. What it gets is worked out again each time it starts something. */
export const AUTONOMY: Record<MandateAutonomy, string> = {
  observe: "Observe only", propose: "Propose work", act_with_approval: "Act with approval", act: "Act autonomously",
};

const EMPTY: MandateConfig = {
  name: "", objective: "",
  scope: { search_query: "archived:false", topics: [], languages: ["rust"], min_stars: 25, max_repositories: 8, issues_per_repository: 30, stale_days: 45 },
  requested_autonomy: "propose",
  limits: { pr_budget: 3, cost_budget_cents_per_day: 500, run_cost_limit_cents: 100, per_owner_open_prs: 1, cooldown_after_close_days: 14 },
};
const list = (text: string) => [...new Set(text.split(",").map((item) => item.trim()).filter(Boolean))];

export function MandateForm({ mandate, onClose, onSaved }: { mandate?: MandateRecord; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState(mandate?.config ?? EMPTY);
  const [topics, setTopics] = useState(form.scope.topics.join(", "));
  const [languages, setLanguages] = useState(form.scope.languages.join(", "));
  const [cost, setCost] = useState(String(form.limits.cost_budget_cents_per_day / 100));
  const [runCost, setRunCost] = useState(String(form.limits.run_cost_limit_cents / 100));
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const scope = (patch: Partial<MandateConfig["scope"]>) => setForm((now) => ({ ...now, scope: { ...now.scope, ...patch } }));
  const limits = (patch: Partial<MandateConfig["limits"]>) => setForm((now) => ({ ...now, limits: { ...now.limits, ...patch } }));
  const number = (label: string, value: number, min: number, max: number, set: (value: number) => void, note?: ReactNode) => <label className="comb-field"><span>{label}</span><input className="comb-input" max={max} min={min} onChange={(event) => set(event.target.valueAsNumber)} required type="number" value={Number.isNaN(value) ? "" : value} />{note ? <small className="comb-fine">{note}</small> : null}</label>;

  async function save() {
    const config: MandateConfig = { ...form, name: form.name.trim(), objective: form.objective.trim(), scope: { ...form.scope, search_query: form.scope.search_query.trim(), topics: list(topics), languages: list(languages) }, limits: { ...form.limits, cost_budget_cents_per_day: Math.round(Number(cost) * 100), run_cost_limit_cents: Math.round(Number(runCost) * 100) } };
    if (!config.scope.search_query && !config.scope.topics.length && !config.scope.languages.length) return setProblem("Enter a search, a topic or a language.");
    if (config.scope.search_query.startsWith("repo:")) return setProblem("A mandate searches across repositories, so the search cannot start with repo:.");
    setBusy(true);
    setProblem("");
    try {
      const saved = await (mandate ? updateMandate(mandate.id, mandate.revision, config) : createMandate(config));
      tell("good", mandate ? "Mandate saved" : "Mandate created", mandate ? saved.config.name : `${saved.config.name} is ${saved.lifecycle.state}.`);
      remember({ kind: "action", title: mandate ? "Edited a mandate" : "Created a mandate", detail: saved.config.name });
      onSaved();
      onClose();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }

  return (
    <Dialog onClose={onClose} title={mandate ? `Edit ${mandate.config.name}` : "New mandate"}>
      <form className="comb-stack" onSubmit={(event) => { event.preventDefault(); void save(); }}>
        <label className="comb-field"><span>Name</span><input className="comb-input" maxLength={120} onChange={(event) => setForm({ ...form, name: event.target.value })} placeholder="Keep small Rust tools healthy" required value={form.name} /></label>
        <label className="comb-field"><span>Objective</span><textarea className="comb-input" onChange={(event) => setForm({ ...form, objective: event.target.value })} required rows={2} value={form.objective} /></label>
        <fieldset className="mandate-part"><legend>Scope</legend><div className="comb-form">
          <label className="comb-field"><span>Languages</span><input className="comb-input" onChange={(event) => setLanguages(event.target.value)} placeholder="rust, typescript" value={languages} /></label>
          <label className="comb-field"><span>Topics</span><input className="comb-input" onChange={(event) => setTopics(event.target.value)} placeholder="cli, developer-tools" value={topics} /></label>
          <label className="comb-field"><span>GitHub search</span><input className="comb-input" onChange={(event) => scope({ search_query: event.target.value })} value={form.scope.search_query} /></label>
          {number("Minimum stars", form.scope.min_stars, 0, 1_000_000, (min_stars) => scope({ min_stars }))}
          {number("Repositories per run", form.scope.max_repositories, 1, 25, (max_repositories) => scope({ max_repositories }))}
          {number("Issues per repository", form.scope.issues_per_repository, 5, 100, (issues_per_repository) => scope({ issues_per_repository }))}
          {number("An issue is stale after (days)", form.scope.stale_days, 1, 730, (stale_days) => scope({ stale_days }))}
        </div></fieldset>
        <fieldset className="mandate-part"><legend>Autonomy and limits</legend>
          <div className="ladder">{Object.entries(AUTONOMY).map(([id, label]) => <label key={id}><input checked={form.requested_autonomy === id} name="autonomy" onChange={() => setForm({ ...form, requested_autonomy: id as MandateAutonomy })} type="radio" /><span>{label}</span></label>)}</div>
          <p className="comb-fine">This is an upper limit. HiveCore may allow less each time, depending on the latest smoke tests and the outcomes of earlier pull requests.</p>
          <div className="comb-form">
            {number("Maximum open pull requests", form.limits.pr_budget, 0, 100, (pr_budget) => limits({ pr_budget }))}
            {number("Maximum open per owner", form.limits.per_owner_open_prs, 1, 20, (per_owner_open_prs) => limits({ per_owner_open_prs }))}
            {number("Cooldown after a rejection (days)", form.limits.cooldown_after_close_days, 0, 365, (cooldown_after_close_days) => limits({ cooldown_after_close_days }))}
            <label className="comb-field"><span>AI budget per day (US$)</span><input className="comb-input" max={10_000} min={0} onChange={(event) => setCost(event.target.value)} required step="0.01" type="number" value={cost} /></label>
            <label className="comb-field"><span>AI limit per run (US$)</span><input className="comb-input" max={10_000} min={0} onChange={(event) => setRunCost(event.target.value)} required step="0.01" type="number" value={runCost} /><small className="comb-fine">Reserved before the run starts. RepoReaper stops before a request that could exceed it. 0 sets no hard limit.</small></label>
          </div>
        </fieldset>
        {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
        <div className="comb-actions"><button className="comb-button" data-main disabled={busy} type="submit">{busy ? "Saving…" : mandate ? "Save" : "Create mandate"}</button><button className="comb-button" onClick={onClose} type="button">Cancel</button></div>
      </form>
    </Dialog>
  );
}
