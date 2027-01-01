import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";
import { TOKEN_HELP } from "./locks.js";

export function ChecksDetails({ health }) {
  return (
    <>
      <GitHubPanel facts={[["Code scanning", "Asked in each scan"], ["Dependabot", "Asked in each scan"], ["Writing", "Never"]]} github={health.github} title="Reading security alerts">A verified token can still be refused for one repository, because GitHub protects these alerts. Each scan says what it could read. {TOKEN_HELP}</GitHubPanel>
      <SavedDataPanel facts={[["Scans", health.scan_count], ["Repositories", health.repo_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads", "VulnTriage never closes or dismisses an alert, and it never changes code."], ["Where the code runs is a guess", "It comes from the path of the file and the scope of the dependency. It does not prove that someone can attack it."], ["Gaps stay visible", "Alerts that could not be read never count as “no problems”."]]} title="What a scan does" />
      <TokenHelp health={health} missing={`Add a GitHub token that can read security alerts. ${TOKEN_HELP}`} refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
