import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";

export function ChecksDetails({ health }) {
  return (
    <>
      <GitHubPanel facts={[["Pull requests", "Read"], ["Dependabot alerts", "Read, if allowed"], ["Writing", "Never"]]} github={health.github} title="Reading dependencies">Pull requests are enough for a plan. Alerts need their own permission for the repository. When they cannot be read, the scan says so.</GitHubPanel>
      <SavedDataPanel facts={[["Scans", health.scan_count], ["Repositories", health.repo_count], ["Tracked", health.tracked_item_count], ["Update now", health.update_now_count], ["Watch", health.watch_count], ["Ignore for now", health.ignore_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads", "DepTriage ranks pull requests and alerts that exist. It never merges, closes or changes one."], ["Pull requests first", "The plan works when security alerts are turned off or out of reach."], ["Gaps stay visible", "Alerts that cannot be read are shown as missing. They never count as “no risk”."]]} title="What a scan does" />
      <TokenHelp health={health} missing="Add a GitHub token that can read pull requests, and Dependabot alerts if you want them." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
