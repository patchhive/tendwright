import { GitHubPanel, NotesPanel, SavedDataPanel, TokenHelp } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

export function ChecksDetails({ health }) {
  return (
    <>
      <GitHubPanel facts={[["Pull requests", "Read"], ["Webhook", health.github ? (health.github.webhook_secret_configured ? "Ready" : "Not set up (optional)") : null], ["Writing", "Proved only by a write"]]} github={health.github} title="Reading and publishing">A published decision is a commit status, or a check when a GitHub App is used, and one comment that is kept up to date.</GitHubPanel>
      <SavedDataPanel facts={[["Reviews", health.review_count], ["Repositories", health.repo_count], ["Rule sets", health.rules_count], ["Report texts", health.template_count]]} health={health} />
    </>
  );
}

export function SourcesDetails({ health }) {
  return (
    <>
      <NotesPanel notes={[["Only the diff", "“Within the rules” means that this change fits the rules of the repository. Tests, approvals and releases are other questions."], ["Publishing is your choice", "A status and a comment go to GitHub only for a pull request. Here you turn that on for each run. A review that GitHub’s webhook starts publishes without asking."], ["Rules stay", "Saved rules and report texts are used for every later review of that repository."], ...(IN_TENDWRIGHT ? [["Lessons need a person", "A warning or a block can become a FailGuard candidate when RepoMemory is connected. It changes nothing until someone accepts it."]] : [])]} title="What a review does" />
      <TokenHelp health={health} missing="Add a GitHub token to review pull requests. A pasted diff works without one." refused="GitHub did not accept the token. A pasted diff still works." />
    </>
  );
}
