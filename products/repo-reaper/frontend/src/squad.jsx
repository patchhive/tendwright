// The agents, their models and their keys. Changes stay here until they are saved.
import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { useProviderModelDiscovery } from "@patchhivehq/ai-models/model-discovery";
import { Dialog, EmptyNote, Panel, PanelHead, Row, RunField, State } from "@patchhivehq/ui";
import { DEFAULTS, PROVIDERS, agentFields, inOrder, missingRoles, newAgent, toSave, withDefaults, withProvider } from "./team.js";
import { ROLES, plural, roleName } from "./words.js";

/** A setter for a form with a provider, which changes more than one field. */
const providerAware = (set) => (change) => set((current) => {
  const next = change(current);
  return next.provider === current.provider ? next : withProvider(next, next.provider);
});

export default function Squad({ reaper }) {
  const { act, agents, cooldowns } = reaper;
  const [draft, setDraft] = useState(null);
  const [edited, setEdited] = useState(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const team = inOrder(draft || agents || []);
  const missing = missingRoles(team);

  async function perform(path, options, done, clear = true) {
    setBusy(true);
    setMessage("");
    const answer = await act(path, options);
    setBusy(false);
    if (!answer) return;
    setMessage(done);
    if (clear) setDraft(null);
  }

  function keep(event) {
    event.preventDefault();
    setDraft([...team.filter((agent) => agent.id !== edited.id), edited]);
    setEdited(null);
  }

  return (
    <>
      <div aria-live="polite">{message ? <p className="comb-notice" data-tone="good">{message}</p> : null}</div>
      <div className="comb-split">
        <div className="comb-stack">
          <Panel>
            <PanelHead note={draft ? "There are changes that are not saved" : agents ? plural(team.length, "agent") : "The squad has not been read yet"} title="Active squad">
              <div className="comb-actions">
                <button className="comb-button" data-small onClick={() => setEdited(newAgent(missing[0]?.id || "reaper"))} type="button"><Plus aria-hidden="true" size={14} />Add agent</button>
                <button className="comb-button" data-small onClick={() => setDraft(ROLES.map((role) => newAgent(role.id)))} type="button">Starter team</button>
              </div>
            </PanelHead>
            {draft ? <div className="comb-notice reaper-error" data-tone="warn"><span>The squad that works is still the saved one.</span><div className="comb-actions"><button className="comb-button" data-main data-small disabled={busy || !team.length} onClick={() => perform("agents", { body: { agents: toSave(team) } }, "The squad is saved.")} type="button">{busy ? "Saving…" : "Save squad"}</button><button className="comb-button" data-small onClick={() => setDraft(null)} type="button">Discard</button></div></div> : null}
            {missing.length && agents ? <p className="comb-fine reaper-problem">Nobody is {missing.map((role) => role.name).join(", ")} yet. A mission needs all five roles, and a dry run needs a Scout.</p> : null}
            {team.map((agent) => <Row detail={`${PROVIDERS[agent.provider] || agent.provider}, ${agent.model}`} end={<State tone={agent.status === "working" ? "run" : "neutral"}>{agent.status === "working" ? "Working" : roleName(agent.role)}</State>} key={agent.id} onClick={() => setEdited(agent)} title={agent.name} />)}
            {team.length || !agents ? null : <EmptyNote>The squad is empty. The starter team has one agent for each role.</EmptyNote>}
          </Panel>
          <Defaults busy={busy} onApply={(defaults) => { setDraft(team.map((agent) => withDefaults(agent, defaults))); setMessage("Put into every agent. Save the squad to use it."); }} reaper={reaper} usable={team.length > 0} />
        </div>
        <div className="comb-stack">
          <Presets busy={busy} perform={perform} presets={reaper.presets} team={team} />
          <Panel>
            <PanelHead note="A provider that refuses too many calls is paused for a while" title="Rate-limited providers" />
            {Object.entries(cooldowns || {}).map(([provider, seconds]) => <Row detail={`${plural(Math.ceil(seconds / 60), "minute")} left`} end={<button className="comb-button" data-small disabled={busy} onClick={() => perform(`cooldowns/${encodeURIComponent(provider)}`, { method: "DELETE" }, `${PROVIDERS[provider] || provider} can be used again.`, false)} type="button">Use again now</button>} key={provider} title={PROVIDERS[provider] || provider} />)}
            {cooldowns && Object.keys(cooldowns).length ? null : <EmptyNote>{cooldowns ? "No provider is resting." : "This could not be read."}</EmptyNote>}
          </Panel>
        </div>
      </div>
      {edited ? (
        <Dialog onClose={() => setEdited(null)} title={edited.name || "Agent"}>
          <form onSubmit={keep}>
            <div className="comb-form">{agentFields(edited).map((field) => <RunField field={field} form={edited} key={field.key} setForm={providerAware(setEdited)} />)}</div>
            <div className="comb-actions">
              <button className="comb-button" data-main disabled={!edited.name.trim() || !edited.model.trim()} type="submit">Keep these changes</button>
              {team.some((agent) => agent.id === edited.id) ? <button className="comb-button" data-danger onClick={() => { setDraft(team.filter((agent) => agent.id !== edited.id)); setEdited(null); }} type="button"><Trash2 aria-hidden="true" size={14} />Remove from the squad</button> : null}
            </div>
          </form>
        </Dialog>
      ) : null}
    </>
  );
}

function Defaults({ busy, onApply, reaper, usable }) {
  const { config } = reaper;
  const [defaults, setDefaults] = useState(DEFAULTS);
  const [filters, setFilters] = useState({ agentReadyOnly: true, freeOnly: false });
  const local = config?.AI_LOCAL_STATUS;
  const codex = local?.providers?.codex?.auth?.status;
  const found = useProviderModelDiscovery({
    apiBase: reaper.apiBase,
    fetcher: reaper.fetcher,
    provider: defaults.provider,
    model: defaults.model,
    onModelChange: (model) => setDefaults((current) => ({ ...current, model })),
    providerKey: defaults.api_key,
    baseUrl: defaults.base_url,
    fallbackModels: config?.providers,
    ...filters,
    localGatewayConfigured: Boolean(config?.PATCHHIVE_AI_URL || local?.ok || local?.status === "ok"),
    globalKeyConfigured: Boolean(config?.PROVIDER_API_KEY_SET),
    autoLoad: false,
  });
  const listed = found.models.includes(defaults.model);
  const picker = { key: "model", label: `Models (${found.models.length})`, type: "select", options: [...(listed ? [] : [{ value: defaults.model, label: "The one typed below" }]), ...found.models.map((model) => ({ value: model, label: model }))] };
  const [provider, model, ...rest] = agentFields(defaults, { named: false });
  const news = [
    defaults.provider === "codex" && (codex === "authenticated" ? "Codex is signed in with your ChatGPT subscription. RepoReaper never sees that sign-in." : `The Codex subscription is not ready (${codex || "no gateway seen"}). Sign in through the local AI gateway.`),
    found.statusText, found.filteredStatusText, found.agentFilteredStatusText, found.freeFilteredStatusText, found.testStatusText,
  ].filter(Boolean);
  return (
    <Panel>
      <PanelHead note="Find a model, try it, then put it into every agent at once" title="Provider for the whole squad" />
      <div className="comb-form">
        {[provider, picker, { ...model, label: "Model name" }, ...rest].map((field) => <RunField field={field} form={defaults} key={field.label} setForm={providerAware(setDefaults)} />)}
        <RunField field={{ key: "agentReadyOnly", label: "Only models that suit agents", type: "checkbox" }} form={filters} setForm={setFilters} />
        <RunField field={{ key: "freeOnly", label: "Only free models", type: "checkbox" }} form={filters} setForm={setFilters} />
      </div>
      <div className="comb-actions">
        <button className="comb-button" disabled={found.loading} onClick={() => found.loadModels({ includeProviderKey: true })} type="button">{found.loading ? "Looking…" : "Find models"}</button>
        <button className="comb-button" disabled={found.testing || !defaults.model} onClick={found.testModel} type="button">{found.testing ? "Trying…" : "Try this model"}</button>
        <button className="comb-button" data-main disabled={busy || !usable || !defaults.model} onClick={() => onApply(defaults)} type="button">Use for every agent</button>
      </div>
      <div aria-live="polite" className="comb-fine reaper-after">{news.map((line) => <p key={line}>{line}</p>)}</div>
    </Panel>
  );
}

function Presets({ busy, perform, presets, team }) {
  const [name, setName] = useState("");
  const at = (preset) => `presets/${encodeURIComponent(preset.name)}`;
  function save(event) {
    event.preventDefault();
    perform("presets", { body: { name: name.trim(), agents: toSave(team) } }, `“${name.trim()}” is saved.`, false);
    setName("");
  }
  return (
    <Panel>
      <PanelHead note="Keep a squad and come back to it later" title="Saved squads" />
      <form className="reaper-inline" onSubmit={save}>
        <input aria-label="Name for this squad" className="comb-input" onChange={(event) => setName(event.target.value)} placeholder="Name for this squad" value={name} />
        <button className="comb-button" disabled={busy || !name.trim() || !team.length} type="submit">Save</button>
      </form>
      {presets?.map((preset) => (
        <Row
          detail={plural(preset.agents.length, "agent")}
          end={<span className="comb-actions"><button className="comb-button" data-small disabled={busy} onClick={() => perform(`${at(preset)}/load`, { method: "POST" }, `“${preset.name}” is the active squad now.`)} type="button">Use</button><button aria-label={`Delete ${preset.name}`} className="comb-button" data-danger data-small disabled={busy} onClick={() => perform(at(preset), { method: "DELETE" }, `“${preset.name}” is deleted.`, false)} type="button"><Trash2 aria-hidden="true" size={14} /></button></span>}
          key={preset.name}
          title={preset.name}
        />
      ))}
      {presets?.length ? null : <EmptyNote>{presets ? "No squad is saved." : "The saved squads could not be read."}</EmptyNote>}
      <p className="comb-fine reaper-after">This page is only ever told whether a key is set. Keys and tokens are kept encrypted when the server has an encryption key, and are forgotten at a restart when it has none.</p>
    </Panel>
  );
}
