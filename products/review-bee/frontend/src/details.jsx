import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";

export function ChecksDetails({ health }) {
  const { github = {} } = health;
  const write = github.comment_publish_scope_verified ? "Verified" : github.comment_publish_configured ? "Not verified" : "Missing";
  return (
    <>
      <GitHubPanel facts={[["Pull requests", "Read"], ["Webhook", github.webhook_secret_configured ? "Ready" : "Not set up (optional)"], ["Writing comments", health.github ? write : null]]} github={github} title="Reading and publishing">Reading pull requests is enough for a checklist. Publishing it as a comment needs permission to write issues, and only a comment that arrived proves it.</GitHubPanel>
      <SavedDataPanel facts={[["Reviews", health.review_count], ["Repositories", health.repo_count], ["Open items", health.open_item_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["It reads first", "ReviewBee reads the pull request, its reviews and its threads. It never edits code, approves, resolves a thread or merges."], ["Publishing is your choice", "It keeps one checklist comment on the pull request. Here you turn that on for each run. A review that GitHub’s webhook starts publishes without asking."], ["“Settled” is narrow", "It means that no reviewer is still waiting for something. Tests, risk and readiness to merge are other questions."]]} title="What a review does" />
      <TokenHelp health={health} missing="Add a GitHub token that can read pull requests." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
