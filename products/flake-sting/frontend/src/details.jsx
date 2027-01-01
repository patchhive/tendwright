import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";

export function ChecksDetails({ health }) {
  return (
    <>
      <GitHubPanel facts={[["Repository", "Read"], ["Actions", "Read"], ["Writing", "Never"]]} github={health.github} title="Reading GitHub Actions">FlakeSting reads runs, jobs and steps. It never starts a workflow again or changes one.</GitHubPanel>
      <SavedDataPanel facts={[["Scans", health.scan_count], ["Repositories", health.repo_count], ["Signals", health.flaky_signal_count], ["Quarantine candidates", health.quarantine_candidate_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads", "A scan never runs a job again, edits a workflow, or puts a test in quarantine."], ["Same code, both answers", "A test counts only when it failed and passed on the same code. A test that fails every time is broken, not flaky."], ["Fair comparison", "A scan is compared only with an earlier one of the same repository, branch and workflow."]]} title="What a scan does" />
      <TokenHelp health={health} missing="Add a GitHub token that can read repositories and Actions." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
