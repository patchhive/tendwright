import { NotesPanel, PresetPanel, RepositoryListPanel, RunField, SchedulePanel, ServiceTokenPanel } from "@patchhivehq/ui";
import { DEFAULT_SETTINGS, describe, settingsProblem, toPayload, toSettings } from "./inspection.js";

const MODE = { key: "mode", label: "Where to look", type: "select", options: [{ value: "direct", label: "One repository or folder" }, { value: "discovery", label: "Search GitHub" }] };
const MOST = { key: "max_files", label: "Most files to read", type: "number", min: 25, max: 1500 };
const DIRECT = [{ key: "repo_path", label: "Repository or folder", placeholder: "owner/repository or /folder" }, MOST];
const DISCOVERY = [
  { key: "query", label: "Words to search for", placeholder: "developer tools" }, { key: "topics", label: "Topics", placeholder: "cli, maintenance" },
  { key: "languages", label: "Languages", placeholder: "rust, python" }, { key: "min_stars", label: "Fewest stars", type: "number", min: 1 },
  { key: "cooldown_days", label: "Days before the same repository again", type: "number", min: 1, max: 365 }, MOST,
];

function ScopeFields({ settings, setSettings }) {
  return [MODE, ...(settings.mode === "direct" ? DIRECT : DISCOVERY)].map((field) => <RunField field={field} form={settings} key={field.key} setForm={setSettings} />);
}

const scope = {
  start: DEFAULT_SETTINGS,
  read: toSettings,
  write: (settings) => ({ payload: toPayload(settings), mode: settings.mode }),
  check: settingsProblem,
  describe,
  Fields: ScopeFields,
};

export function Controls({ apiBase, app, fetcher }) {
  const shared = { apiBase, fetcher, onError: app.setError, scope, useLabel: "Use for the next scan" };
  /** A scan by hand reads one place. A search runs only from a schedule. */
  const use = (settings) => {
    if (settings.mode !== "direct") { app.setError("A search runs from a schedule. Save it as one and choose Run now."); return; }
    app.setError("");
    app.setForm((current) => ({ ...current, repo_path: settings.repo_path, max_files: settings.max_files }));
    app.setActiveTab("sources");
  };
  return (
    <>
      <div className="comb-pair">
        <PresetPanel {...shared} onUse={use} toBody={(name, settings) => ({ name, params: toPayload(settings), target_selection_mode: settings.mode })} />
        <SchedulePanel {...shared} note="A search picks another repository each time" onChanged={() => app.refresh(false)} onRan={(scan) => scan?.id && app.load(scan.id)} onUse={use} title="Scan schedules" />
      </div>
      <div className="comb-pair">
        <RepositoryListPanel apiBase={apiBase} fetcher={fetcher} note="Denied and opted out always win, before anything is copied. As soon as one repository is allowed, scans keep to the allowed ones." onError={app.setError} />
        <div className="comb-stack">
          <ServiceTokenPanel apiBase={apiBase} fetcher={fetcher} onError={app.setError} />
          <NotesPanel notes={[["It only reads", "A scan never edits files, runs tests, commits, or opens a pull request."], ["Limits hold", "Folders must be inside the allowed ones. A copy from GitHub is small, temporary and deleted after the scan."]]} title="What these settings can do" />
        </div>
      </div>
    </>
  );
}
