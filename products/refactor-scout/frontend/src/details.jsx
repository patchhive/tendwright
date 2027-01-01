import { Facts, NotesPanel, Panel, PanelHead, SavedDataPanel } from "@patchhivehq/ui";

const known = (flag, yes, no) => (flag === undefined ? null : flag ? yes : no);

function Folders({ health }) {
  const folders = health.allowed_roots;
  return (
    <Panel>
      <PanelHead note="A local scan stays inside these" title="Folders it may read" />
      {folders?.length ? <ul className="comb-evidence">{folders.map((folder) => <li className="comb-path" key={folder}>{folder}</li>)}</ul> : <p className="comb-empty">{folders ? "None. Local scans stay blocked until REFACTOR_SCOUT_ALLOWED_ROOTS is set. Public GitHub repositories still work." : "Unknown"}</p>}
      {health.remote_fs_enabled ? <p className="comb-notice" data-tone="warn">Other computers may ask for local scans too. Be sure that you want this before the server can be reached from outside.</p> : null}
    </Panel>
  );
}

export function ChecksDetails({ health }) {
  return (
    <>
      <Folders health={health} />
      <Panel><PanelHead title="Reading code" /><Facts facts={[["Local scans", known(health.remote_fs_enabled, "From any computer", "From this computer only")], ["GitHub repositories", "Temporary copy"], ["Changing code", "Never"]]} /></Panel>
      <SavedDataPanel facts={[["Scans", health.scan_count], ["Repositories", health.repo_count], ["Active schedules", health.schedules?.enabled], ["High confidence", health.high_safety_count], ["Review candidates", health.medium_safety_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads", "RefactorScout reads source files and saves what it found. It never edits, tests, commits or opens a pull request."], ["Temporary copies", "A public repository is copied without any sign-in and deleted after the scan."], ["A finding is a question", "High confidence means that several signs point to the same problem. It does not prove that a change is safe."]]} title="What a scan does" />
      <Folders health={health} />
    </>
  );
}
