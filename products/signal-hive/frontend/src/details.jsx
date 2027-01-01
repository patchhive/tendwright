import { Facts, GitHubPanel, NotesPanel, Panel, PanelHead, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";

export function ChecksDetails({ health }) {
  const { repo_lists: lists = {}, schedules = {} } = health;
  return (
    <>
      <GitHubPanel facts={[["Repositories", "Read"], ["Issues", "Read"], ["Code search", "When GitHub allows it"]]} github={health.github}>GitHub sometimes refuses a code search. Then the number of TODO and FIXME files is unknown, and the page says so.</GitHubPanel>
      <SavedDataPanel facts={[["Scans", health.scan_count], ["Active schedules", schedules.enabled]]} health={health} />
      <Panel><PanelHead title="Repository lists" /><Facts facts={[["Allowed", lists.allowlist], ["Denied", lists.denylist], ["Opted out", lists.opt_out]]} /></Panel>
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads", "A scan never comments, changes code, or opens an issue or a pull request."], ["Your lists win", "An allowlist narrows every scan. Denied and opted-out repositories are always left out."], ["Gaps stay visible", "A limit or a refused search is reported. It never counts as “nothing to do”."]]} title="What a scan does" />
      <TokenHelp health={health} missing="Add a GitHub token that can read repositories, issues and code." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
