// Saved schedules of one action in the Honeycomb look. ProductScheduleManager draws the same
// for the products that have not moved here yet.
import { useCallback, useEffect, useState } from "react";
import { Play, Plus, Trash2 } from "lucide-react";
import { RunField } from "./form-fields.jsx";
import { Dialog, EmptyNote, Panel, PanelHead, Row, State } from "./page-parts.jsx";
import { readJson } from "./use-product-app.js";
import { SCHEDULE_CADENCES, describeScheduleExecution } from "./workspace.jsx";

const FIELDS = [
  { key: "name", label: "Name", placeholder: "nightly" },
  { key: "cadence", label: "How often", type: "select", options: SCHEDULE_CADENCES },
];
const TONES = { failed: "bad", completed: "good", cancelled: "warn" };

function cadenceLabel(hours) {
  return SCHEDULE_CADENCES.find((cadence) => cadence.value === String(hours))?.label || `Every ${hours} hours`;
}

/**
 * `scope` has the settings of a run: `start` for a new schedule, `read(schedule)` for a saved
 * one, `write(settings)` for `{ payload, mode }`, `check(settings)` for what is wrong with them,
 * `describe(settings)` in a few words, and `Fields` to change them. `onRan` gets the server's
 * answer after "Run now".
 */
export function SchedulePanel({ apiBase, fetcher, note, onChanged, onError, onRan, onUse, scope, title, useLabel }) {
  const [schedules, setSchedules] = useState(null);
  const [draft, setDraft] = useState(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const { Fields } = scope;

  const load = useCallback(async () => {
    try {
      const { schedules: saved } = await readJson(await fetcher(`${apiBase}/schedules`));
      setSchedules(saved || []);
    } catch (error) {
      onError(error.message);
    }
  }, [apiBase, fetcher, onError]);
  useEffect(() => { load(); }, [load]);

  function open(schedule) {
    setMessage("");
    setDraft(schedule
      ? { saved: schedule.name, name: schedule.name, cadence: String(schedule.cadence_hours || 24), enabled: Boolean(schedule.enabled), settings: scope.read(schedule) }
      : { saved: "", name: "", cadence: "24", enabled: true, settings: scope.start });
  }

  async function perform(work, done, then) {
    setBusy(true);
    setDraft(null);
    try {
      const answer = await readJson(await work());
      setMessage(done);
      await then?.(answer);
    } catch (error) {
      onError(error.message);
    } finally {
      setBusy(false);
      await load();
      onChanged();
    }
  }

  const at = (name) => `${apiBase}/schedules/${encodeURIComponent(name)}`;
  const problem = draft ? (draft.name.trim() ? scope.check(draft.settings) : "Give the schedule a name.") : "";

  function save(event) {
    event.preventDefault();
    if (problem) return;
    const name = draft.name.trim();
    const { mode, payload } = scope.write(draft.settings);
    const body = JSON.stringify({ name, payload, target_selection_mode: mode, cadence_hours: Number(draft.cadence), enabled: draft.enabled });
    perform(() => fetcher(`${apiBase}/schedules`, { method: "POST", headers: { "Content-Type": "application/json" }, body }), `“${name}” is saved.`);
  }

  function run(name) {
    setMessage(`“${name}” is running.`);
    perform(() => fetcher(`${at(name)}/run`, { method: "POST" }), `“${name}” has run.`, onRan);
  }

  return (
    <Panel>
      <PanelHead note={note} title={title}>
        <button className="comb-button" data-small onClick={() => open(null)} type="button"><Plus aria-hidden="true" size={14} />New schedule</button>
      </PanelHead>
      <div aria-live="polite">{message ? <p className="comb-notice" data-tone="good">{message}</p> : null}</div>
      {schedules?.map((schedule) => {
        const state = schedule.last_execution?.state;
        return (
          <Row
            detail={<>{cadenceLabel(schedule.cadence_hours)}, {scope.describe(scope.read(schedule))}<br />Next: {schedule.enabled && schedule.next_run_at ? new Date(schedule.next_run_at).toLocaleString() : "not planned"}. Last: {describeScheduleExecution(schedule.last_execution)}</>}
            end={<State tone={schedule.enabled ? TONES[state] || "neutral" : "neutral"}>{schedule.enabled ? "On" : "Paused"}</State>}
            key={schedule.name}
            onClick={() => open(schedule)}
            title={schedule.name}
          />
        );
      })}
      {schedules?.length ? null : <EmptyNote>{schedules ? "Nothing is scheduled." : "The schedules have not been read yet."}</EmptyNote>}
      {draft ? (
        <Dialog onClose={() => setDraft(null)} title={draft.saved || `New: ${title.toLowerCase()}`}>
          <form className="comb-stack" onSubmit={save}>
            <div className="comb-form">
              {FIELDS.map((field) => <RunField field={field} form={draft} key={field.key} setForm={setDraft} />)}
              <RunField field={{ key: "enabled", label: "Turned on", type: "checkbox", help: "A paused schedule keeps its settings and runs only when you start it." }} form={draft} setForm={setDraft} />
              <Fields settings={draft.settings} setSettings={(change) => setDraft((current) => ({ ...current, settings: change(current.settings) }))} />
            </div>
            {problem ? <p className="comb-fine" role="status">{problem}</p> : null}
            <div className="comb-actions">
              <button className="comb-button" data-main disabled={busy || Boolean(problem)} type="submit">{draft.saved && draft.name.trim() !== draft.saved ? "Save as a new schedule" : "Save schedule"}</button>
              {draft.saved ? <>
                <button className="comb-button" disabled={busy} onClick={() => run(draft.saved)} type="button"><Play aria-hidden="true" size={14} />Run now</button>
                <button className="comb-button" onClick={() => { onUse(draft.settings); setDraft(null); }} type="button">{useLabel}</button>
                <button className="comb-button" data-danger disabled={busy} onClick={() => perform(() => fetcher(at(draft.saved), { method: "DELETE" }), `“${draft.saved}” is deleted.`)} type="button"><Trash2 aria-hidden="true" size={14} />Delete</button>
              </> : null}
            </div>
          </form>
        </Dialog>
      ) : null}
    </Panel>
  );
}
