import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";

export function ChecksDetails({ health }) {
  const { counts = {} } = health;
  return (
    <>
      <GitHubPanel facts={[["Repository", "Read"], ["Pull requests", "Read"], ["Issues", "Read"], ["Writing", "Never"]]} github={health.github} title="Reading history">Lessons come from merged pull requests, reviews, review comments, changed files and closed issues.</GitHubPanel>
      <SavedDataPanel facts={[["Runs", counts.runs], ["Repositories", counts.repos], ["Lessons", counts.memories]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It only reads GitHub", "Learning never comments, changes code or opens a pull request."], ["You decide what counts", "Pin a lesson to make it a rule, or mute it. Both stay when you learn again."], ["Failures wait for you", "A bad outcome stays a candidate in FailGuard until a person promotes it."]]} title="What learning does" />
      <TokenHelp health={health} missing="Add a GitHub token that can read the repository, its pull requests and issues." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
