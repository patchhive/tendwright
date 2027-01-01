// Schedules, repository lists, watch mode, and what the server starts with.
import { useCallback, useEffect, useState } from "react";
import { Trash2 } from "lucide-react";
import { CopyButton, EmptyNote, Panel, PanelHead, Row, SchedulePanel, State } from "@patchhivehq/ui";
import { API } from "./config.js";
import { DEFAULTS, DRY_DEFAULTS, fromRequest, isRepository, scopeProblem, toRequest, whereLabel } from "./scope.js";
import { ScopeFields } from "./scope-dialogs.jsx";
import Settings from "./settings.jsx";
import { plural } from "./words.js";

const LISTS = { allowlist: "Allowed", denylist: "Denied", opt_out: "Opted out" };

/** What the schedule panel has to know about a run's scope. */
function scheduleScope(dry, start) {
  const defaults = dry ? DRY_DEFAULTS : DEFAULTS;
  return {
    start,
    read: (schedule) => fromRequest(schedule.payload, schedule.target_selection_mode, defaults),
    write: (scope) => ({ payload: toRequest(scope, dry), mode: scope.target_mode }),
    check: scopeProblem,
    describe: (scope) => `${whereLabel(scope)}, ${plural(toRequest(scope).max_issues, "issue")} at most`,
    Fields: dry ? DryFields : MissionFields,
  };
}
const MissionFields = ({ settings, setSettings }) => <ScopeFields scope={settings} setScope={setSettings} />;
const DryFields = ({ settings, setSettings }) => <ScopeFields dry scope={settings} setScope={setSettings} />;

export default function Controls({ onUse, reaper, scopes }) {
  const shared = { fetcher: reaper.fetcher, onChanged: reaper.refresh, onError: reaper.setError };
  return (
    <>
      <div className="reaper-pair">
        <SchedulePanel {...shared} apiBase={`${API}/automation/run`} note="Each one may write to GitHub, again and again, within its scope. Every check still applies." onUse={(scope) => onUse("mission", scope)} scope={scheduleScope(false, scopes.mission)} title="Mission schedules" useLabel="Use in Mission control" />
        <SchedulePanel {...shared} apiBase={`${API}/automation/dry_run`} note="These only find and score issues. They never change a repository." onUse={(scope) => onUse("dry", scope)} scope={scheduleScope(true, scopes.dry)} title="Dry Stalk schedules" useLabel="Use in Dry Stalk" />
      </div>
      <div className="reaper-pair">
        <RepositoryLists reaper={reaper} />
        <div className="comb-stack">
          <WatchMode reaper={reaper} />
          <ServiceToken reaper={reaper} />
        </div>
      </div>
      <Settings reaper={reaper} />
    </>
  );
}

function RepositoryLists({ reaper }) {
  const { call, setError } = reaper;
  const [lists, setLists] = useState(null);
  const [form, setForm] = useState({ repo: "", list_type: "allowlist" });
  const load = useCallback(() => call("repo-lists").then((answer) => setLists(answer.repos || [])).catch((failure) => setError(failure.message)), [call, setError]);
  useEffect(() => { load(); }, [load]);

  async function change(path, options) {
    setError("");
    try {
      await call(path, options);
      setForm((current) => ({ ...current, repo: "" }));
    } catch (failure) {
      setError(failure.message);
    }
    await load();
  }

  return (
    <Panel>
      <PanelHead note="Denied and opted out always win. As soon as one repository is allowed, a search keeps to the allowed ones." title="Repository lists" />
      <form className="reaper-inline" onSubmit={(event) => { event.preventDefault(); change("repo-lists", { body: { repo: form.repo.trim(), list_type: form.list_type } }); }}>
        <input aria-label="Repository" className="comb-input" onChange={(event) => setForm({ ...form, repo: event.target.value })} placeholder="owner/repository" value={form.repo} />
        <select aria-label="List" className="comb-input" onChange={(event) => setForm({ ...form, list_type: event.target.value })} value={form.list_type}>{Object.entries(LISTS).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select>
        <button className="comb-button" disabled={!isRepository(form.repo)} type="submit">Add</button>
      </form>
      {lists?.map((entry) => <Row end={<><State tone={entry.list_type === "allowlist" ? "good" : "bad"}>{LISTS[entry.list_type] || entry.list_type}</State><button aria-label={`Remove ${entry.repo}`} className="comb-button" data-danger data-small onClick={() => change(`repo-lists/${encodeURIComponent(entry.repo)}`, { method: "DELETE" })} type="button"><Trash2 aria-hidden="true" size={14} /></button></>} key={`${entry.repo}-${entry.list_type}`} title={entry.repo} />)}
      {lists?.length ? null : <EmptyNote>{lists ? "No repository is on a list." : "The lists have not been read yet."}</EmptyNote>}
    </Panel>
  );
}

function WatchMode({ reaper }) {
  const on = reaper.watchMode;
  const signed = reaper.config?.WEBHOOK_SECRET_SET;
  return (
    <Panel>
      <PanelHead title="Watch mode"><State tone={on ? "run" : "neutral"}>{on === null ? "Unknown" : on ? "On" : "Off"}</State></PanelHead>
      <p className="comb-fine">When it is on, a signed event from GitHub may start a mission that writes. It follows the same checks, and only one run goes on at a time.{reaper.config && !signed ? " There is no webhook secret yet, so every event is refused." : ""}</p>
      <div className="comb-actions reaper-after"><button className="comb-button" disabled={on === null} onClick={() => reaper.act("watch-mode", { body: { enabled: !on } })} type="button">{on ? "Turn off" : "Turn on"}</button></div>
    </Panel>
  );
}

function ServiceToken({ reaper }) {
  const { call, setError } = reaper;
  const [exists, setExists] = useState(null);
  const [token, setToken] = useState("");
  useEffect(() => { call("auth/status").then((status) => setExists(Boolean(status.service_auth_enabled))).catch((failure) => setError(failure.message)); }, [call, setError]);

  async function make() {
    setError("");
    try {
      const answer = await call(exists ? "auth/rotate-service-token" : "auth/generate-service-token", { method: "POST" });
      setToken(answer.service_token || "");
      setExists(true);
    } catch (failure) {
      setError(failure.message);
    }
  }

  return (
    <Panel>
      <PanelHead title="Service token"><State tone={exists ? "good" : "neutral"}>{exists === null ? "Unknown" : exists ? "Set" : "Not set"}</State></PanelHead>
      <p className="comb-fine">With this token another program can start runs here. It is neither your sign-in key nor the GitHub token.{exists ? " A new one makes the old one useless at once." : ""}</p>
      <div className="comb-actions reaper-after"><button className="comb-button" disabled={exists === null} onClick={make} type="button">{exists ? "Replace the token" : "Make a token"}</button>{token ? <CopyButton content={token} label="Copy the token" onError={setError} /> : null}</div>
      {token ? <><pre className="comb-pre">{token}</pre><p className="comb-fine">Copy it now. It is not shown again.</p></> : null}
    </Panel>
  );
}
