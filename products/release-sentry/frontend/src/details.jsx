import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";

export function ChecksDetails({ health }) {
  return (
    <>
      <GitHubPanel facts={[["Repository", "Read"], ["Actions", "Read"], ["Writing", "Never"]]} github={health.github} title="Reading releases">The decision uses the repository, its files, releases, tags, issues, pull requests and Actions. ReleaseSentry never publishes, tags or deploys.</GitHubPanel>
      <SavedDataPanel facts={[["Checks", health.run_count], ["Repositories", health.repo_count], ["Go", health.ready_count], ["Wait", health.watch_count], ["No go", health.hold_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads", "The decision is saved here. Nothing is published, tagged or deployed."], ["Any target", "Leave version and tag empty to see how the repository stands now, or fill them in to check one candidate."], ["Your blockers", "An open issue with one of the blocker labels stops the launch."]]} title="What a check does" />
      <TokenHelp health={health} missing="Add a GitHub token that can read the repository, its releases, issues and Actions." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
