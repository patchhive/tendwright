// Saved scopes, repository lists and the service token of a product that looks for
// repositories by itself. SchedulePanel stands beside them.
import { useCallback, useEffect, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { RunField } from "./form-fields.jsx";
import { CopyButton, Dialog, EmptyNote, Panel, PanelHead, Row, State } from "./page-parts.jsx";
import { readJson } from "./use-product-app.js";

const LISTS = { allowlist: "Allowed", denylist: "Denied", opt_out: "Opted out" };
const REPOSITORY = /^[^/\s]+\/[^/\s]+$/;
const asJson = (body) => ({ method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

/** One list on the server: reads it, and reads it again after each change. */
function useServerList({ apiBase, fetcher, key, onError, path }) {
  const [entries, setEntries] = useState(null);
  const load = useCallback(async () => {
    try {
      setEntries((await readJson(await fetcher(`${apiBase}/${path}`)))[key] || []);
    } catch (error) {
      onError(error.message);
    }
  }, [apiBase, fetcher, key, onError, path]);
  useEffect(() => { load(); }, [load]);

  async function change(end, options) {
    onError("");
    try {
      await readJson(await fetcher(`${apiBase}/${path}${end}`, options));
      await load();
      return true;
    } catch (error) {
      onError(error.message);
      return false;
    }
  }
  return [entries, change];
}

/** `scope` is what SchedulePanel takes, and `toBody(name, settings)` is what the server saves. */
export function PresetPanel({ apiBase, fetcher, onError, onUse, scope, toBody, useLabel }) {
  const [presets, change] = useServerList({ apiBase, fetcher, key: "presets", onError, path: "presets" });
  const [draft, setDraft] = useState(null);
  const { Fields } = scope;
  const problem = draft ? (draft.name.trim() ? scope.check(draft.settings) : "Give the preset a name.") : "";

  async function save(event) {
    event.preventDefault();
    if (!problem && await change("", asJson(toBody(draft.name.trim(), draft.settings)))) setDraft(null);
  }

  return (
    <Panel>
      <PanelHead note="Scopes you use often. Saving one runs nothing." title="Presets">
        <button className="comb-button" data-small onClick={() => setDraft({ saved: "", name: "", settings: scope.start })} type="button"><Plus aria-hidden="true" size={14} />New preset</button>
      </PanelHead>
      {presets?.map((preset) => <Row detail={scope.describe(scope.read(preset))} key={preset.name} onClick={() => setDraft({ saved: preset.name, name: preset.name, settings: scope.read(preset) })} title={preset.name} />)}
      {presets?.length ? null : <EmptyNote>{presets ? "No preset is saved." : "The presets have not been read yet."}</EmptyNote>}
      {draft ? (
        <Dialog onClose={() => setDraft(null)} title={draft.saved || "New preset"}>
          <form className="comb-stack" onSubmit={save}>
            <div className="comb-form">
              <RunField field={{ key: "name", label: "Name", placeholder: "small rust tools" }} form={draft} setForm={setDraft} />
              <Fields settings={draft.settings} setSettings={(next) => setDraft((current) => ({ ...current, settings: next(current.settings) }))} />
            </div>
            {problem ? <p className="comb-fine" role="status">{problem}</p> : null}
            <div className="comb-actions">
              <button className="comb-button" data-main disabled={Boolean(problem)} type="submit">{draft.saved && draft.name.trim() !== draft.saved ? "Save as a new preset" : "Save preset"}</button>
              {draft.saved ? <>
                <button className="comb-button" onClick={() => { onUse(draft.settings); setDraft(null); }} type="button">{useLabel}</button>
                <button className="comb-button" data-danger onClick={async () => { if (await change(`/${encodeURIComponent(draft.saved)}`, { method: "DELETE" })) setDraft(null); }} type="button"><Trash2 aria-hidden="true" size={14} />Delete</button>
              </> : null}
            </div>
          </form>
        </Dialog>
      ) : null}
    </Panel>
  );
}

export function RepositoryListPanel({ apiBase, fetcher, note, onError }) {
  const [repos, change] = useServerList({ apiBase, fetcher, key: "repos", onError, path: "repo-lists" });
  const [form, setForm] = useState({ repo: "", list_type: "allowlist" });

  async function add(event) {
    event.preventDefault();
    if (await change("", asJson({ ...form, repo: form.repo.trim() }))) setForm((current) => ({ ...current, repo: "" }));
  }

  return (
    <Panel>
      <PanelHead note={note} title="Repository lists" />
      <form className="comb-inline" onSubmit={add}>
        <input aria-label="Repository" className="comb-input" onChange={(event) => setForm({ ...form, repo: event.target.value })} placeholder="owner/repository" value={form.repo} />
        <select aria-label="List" className="comb-input" onChange={(event) => setForm({ ...form, list_type: event.target.value })} value={form.list_type}>{Object.entries(LISTS).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select>
        <button className="comb-button" disabled={!REPOSITORY.test(form.repo.trim())} type="submit">Add</button>
      </form>
      {repos?.map((entry) => (
        <Row
          detail={entry.added_at ? `Added ${new Date(entry.added_at).toLocaleString()}` : null}
          end={<><State tone={entry.list_type === "allowlist" ? "good" : "bad"}>{LISTS[entry.list_type] || entry.list_type}</State><button aria-label={`Remove ${entry.repo} from ${LISTS[entry.list_type] || entry.list_type}`} className="comb-button" data-danger data-small onClick={() => change(`/${encodeURIComponent(entry.repo)}?list_type=${encodeURIComponent(entry.list_type)}`, { method: "DELETE" })} type="button"><Trash2 aria-hidden="true" size={14} /></button></>}
          key={`${entry.repo}-${entry.list_type}`}
          title={entry.repo}
        />
      ))}
      {repos?.length ? null : <EmptyNote>{repos ? "No repository is on a list." : "The lists have not been read yet."}</EmptyNote>}
    </Panel>
  );
}

export function ServiceTokenPanel({ apiBase, fetcher, onError }) {
  const [exists, setExists] = useState(null);
  const [token, setToken] = useState("");
  useEffect(() => {
    fetcher(`${apiBase}/auth/status`).then(readJson).then((status) => setExists(Boolean(status.service_auth_enabled))).catch((error) => onError(error.message));
  }, [apiBase, fetcher, onError]);

  async function make() {
    onError("");
    try {
      const answer = await readJson(await fetcher(`${apiBase}/auth/${exists ? "rotate" : "generate"}-service-token`, { method: "POST" }));
      setToken(answer.service_token || "");
      setExists(true);
    } catch (error) {
      onError(error.message);
    }
  }

  return (
    <Panel>
      <PanelHead title="Service token"><State tone={exists ? "good" : "neutral"}>{exists === null ? "Unknown" : exists ? "Set" : "Not set"}</State></PanelHead>
      <p className="comb-fine">With this token another program can start runs here. It is neither your sign-in key nor the GitHub token.{exists ? " A new one makes the old one useless at once." : ""}</p>
      <div className="comb-actions comb-after"><button className="comb-button" disabled={exists === null} onClick={make} type="button">{exists ? "Replace the token" : "Make a token"}</button>{token ? <CopyButton content={token} label="Copy the token" onError={onError} /> : null}</div>
      {token ? <><pre className="comb-pre">{token}</pre><p className="comb-fine">Copy it now. It is not shown again.</p></> : null}
    </Panel>
  );
}
