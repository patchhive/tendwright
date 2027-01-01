import { NotesPanel, PresetPanel, RepositoryListPanel, RunField, SchedulePanel, ServiceTokenPanel } from "@patchhivehq/ui";
import { DEFAULT_FORM, scopeLabel, scopeProblem, targetMode, toForm, toParams } from "./scope.js";
import { FIELDS } from "./fields.js";

function ScopeFields({ settings, setSettings }) {
  const direct = settings.mode === "direct";
  const shown = FIELDS.filter((field) => (direct ? !field.discovery : field.key !== "target_repo"));
  return <>
    <RunField field={{ key: "mode", label: "Where to look", type: "select", options: [{ value: "direct", label: "One repository" }, { value: "discovery", label: "Search GitHub" }] }} form={settings} setForm={setSettings} />
    {shown.map((field) => <RunField field={field} form={settings} key={field.key} setForm={setSettings} />)}
  </>;
}

// A search must not keep the repository that was typed before the choice changed.
const clean = ({ mode, ...form }) => (mode === "direct" ? form : { ...form, target_repo: "" });

const scope = {
  start: { ...DEFAULT_FORM, mode: "discovery" },
  read: (saved) => ({ ...toForm(saved.params), mode: targetMode(saved) }),
  write: (settings) => ({ payload: toParams(clean(settings)), mode: settings.mode }),
  check: (settings) => (settings.mode === "direct" && !settings.target_repo.trim() ? "Name the repository." : scopeProblem(clean(settings))),
  describe: (settings) => scopeLabel(toParams(clean(settings))),
  Fields: ScopeFields,
};

export function Controls({ apiBase, app, fetcher }) {
  const shared = { apiBase, fetcher, onError: app.setError, scope, useLabel: "Use for the next scan" };
  const use = (settings) => { app.setForm((current) => ({ ...current, ...clean(settings) })); app.setActiveTab("sources"); };
  return (
    <>
      <div className="comb-pair">
        <PresetPanel {...shared} onUse={use} toBody={(name, settings) => ({ name, params: toParams(clean(settings)) })} />
        <SchedulePanel {...shared} note="A search finds its repositories anew each time it runs" onChanged={() => app.refresh(false)} onRan={(scan) => scan?.id && app.load(scan.id)} onUse={use} title="Scan schedules" />
      </div>
      <div className="comb-pair">
        <RepositoryListPanel apiBase={apiBase} fetcher={fetcher} note="Denied and opted out always win. As soon as one repository is allowed, scans keep to the allowed ones." onError={app.setError} />
        <div className="comb-stack">
          <ServiceTokenPanel apiBase={apiBase} fetcher={fetcher} onError={app.setError} />
          <NotesPanel notes={[["Nothing is written to GitHub", "These settings are saved here, and a scan only reads."], ["Limits hold", "Every scan keeps to its number of repositories and issues."]]} title="What these settings can do" />
        </div>
      </div>
    </>
  );
}
