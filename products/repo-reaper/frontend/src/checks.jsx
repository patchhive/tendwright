// Whether everything that a mission needs is in place.
import { Facts, Panel, PanelHead, StartupPanel, State } from "@patchhivehq/ui";
import { money } from "./words.js";

const yes = (value, good, bad) => (value === undefined || value === null ? null : value ? good : bad);

export default function Checks({ reaper }) {
  const { checks, config } = reaper;
  const health = reaper.health || {};
  const workers = health.worker_capacity || {};
  const connected = health.hivecore_configured;
  const ai = config ? Boolean(config.PROVIDER_API_KEY_SET || config.PATCHHIVE_AI_URL || config.AI_LOCAL_STATUS?.ok) : null;
  return (
    <div className="comb-split">
      <div className="comb-stack">
        <StartupPanel checks={checks || []} loading={reaper.loading} onRefresh={reaper.refresh} />
        <Panel>
          <PanelHead title="Before a pull request opens" />
          <ul className="comb-evidence">
            <li>Only tests that ran and passed allow a pull request that is not a draft. Tests that are off or cannot run do not count as passed.</li>
            <li>The tests of a repository that is not trusted do not run on this server, unless the trust or sandbox setting allows it.</li>
            <li>The repository lists, existing pull requests, the release review and {connected ? "HiveCore's pull request budget" : "the pull request limit for each owner"} each can stop it on their own.</li>
          </ul>
        </Panel>
      </div>
      <div className="comb-stack">
        <Panel>
          <PanelHead title="Writing to GitHub"><State tone={health.github_ready ? "good" : "warn"}>{health.github_ready ? "Verified" : "Not verified"}</State></PanelHead>
          <Facts facts={[["Write token", health.github ? (health.github.token_verified ? "Verified" : health.github.token_configured ? "Not verified" : "Missing") : null], ["Works as", health.bot || "Not set"], ["Watch mode", yes(health.watch_mode, "On", "Off")], ["Webhook secret", yes(config?.WEBHOOK_SECRET_SET, "Set", "Missing")], health.open_pull_request_limit_per_owner ? ["Open pull requests for each owner", `${health.open_pull_request_limit_per_owner} at most`] : null]} />
          <p className="comb-fine reaper-after">A classic access token with write access to repositories lets RepoReaper fork, push and open pull requests. The check at the start proves who the token belongs to. Only a real write proves that a repository accepts it.</p>
        </Panel>
        <Panel>
          <PanelHead title="Engine"><State tone={health.active_run ? "run" : "neutral"}>{health.active_run ? (health.active_run.stopping ? "Stopping" : "Running") : "Idle"}</State></PanelHead>
          <Facts facts={[["Agents", health.agents], ["AI access", yes(ai, "Set up", "No shared key")], ["Workers busy", workers.active === undefined ? null : `${workers.active} of ${workers.limit}`], ["Workers free", workers.available], ["Spent in all runs", health.lifetime_cost == null ? null : money(health.lifetime_cost)]]} />
        </Panel>
        <Panel>
          <PanelHead title="Server"><State tone={health.status === "ok" ? "good" : health.status ? "warn" : "neutral"}>{health.status || "unknown"}</State></PanelHead>
          <Facts facts={[["Database", yes(health.db_ok, "Ready", "Not available")], ["Sign-in", yes(health.auth_enabled, "On", "Off")], ["Startup errors", health.config_errors]]} />
          <p className="comb-fine reaper-after">The data is in {health.db_path || "an unknown place"}.</p>
        </Panel>
      </div>
    </div>
  );
}
