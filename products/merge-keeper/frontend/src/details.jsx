import { GitHubPermissionGuidance, Panel, PanelHead } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

function Facts({ facts }) {
  return <dl className="comb-facts">{facts.filter(Boolean).map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>;
}

export function ChecksDetails({ health }) {
  const { github = {}, integrations = {} } = health;
  const linked = [["ReviewBee", integrations.review_bee_configured], ["TrustGate", integrations.trust_gate_configured], ["RepoMemory", integrations.repo_memory_configured]]
    .filter(([, on]) => IN_TENDWRIGHT || on)
    .map(([name, on]) => [name, on ? "Linked" : "Off"]);
  const publishing = github.report_publish_scope_verified ? "Verified" : github.report_publish_configured || github.token_configured ? "Not verified" : "No token";
  return (
    <>
      <Panel>
        <PanelHead title="Publishing to GitHub" />
        <Facts facts={[
          ["Token", github.token_verified ? "Verified" : github.token_configured ? "Not verified" : "Missing"],
          ["Permission to publish", publishing],
          ["Webhook", github.webhook_secret_configured ? "Ready" : "Not set up (optional)"],
          ["Public address", github.public_url_configured ? "Ready" : "Local only"],
        ]} />
        <GitHubPermissionGuidance>Reading pull requests and Actions is enough for a decision. A published comment and check need write permission too.</GitHubPermissionGuidance>
      </Panel>
      <Panel>
        <PanelHead title="Saved data" />
        <Facts facts={[
          ["Checks", health.assessment_count ?? "Unknown"],
          ["Repositories", health.repo_count ?? "Unknown"],
          ["Sign-in", health.auth_enabled ? "Required" : "Off"],
          ...linked,
        ]} />
        <p className="comb-fine data-path">{health.db_path || "The path of the database is unknown."}</p>
      </Panel>
    </>
  );
}

export function SourcesDetails() {
  return (
    <Panel>
      <PanelHead title="What a check can change" />
      <ul className="comb-evidence">
        <li><b>Nothing, by default.</b> It reads GitHub and saves its decision here.</li>
        <li><b>Approval.</b> Require one unless passing checks are enough for this repository.</li>
        <li><b>Publishing.</b> It keeps one comment and one check on the pull request. Here you turn that on for each run. A check that GitHub’s webhook starts publishes without asking.</li>
      </ul>
    </Panel>
  );
}
