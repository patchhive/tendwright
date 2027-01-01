// The pull requests that RepoReaper opened.
import { useState } from "react";
import { RefreshCw } from "lucide-react";
import { MoreList, OutsideLink, Panel, PanelHead, State, StatTiles, inRepository } from "@patchhivehq/ui";
import { statusLabel, statusTone, when } from "./words.js";

const REVIEWS = { APPROVED: "Approved", CHANGES_REQUESTED: "Changes requested", COMMENTED: "Commented" };
const stateOf = (pr) => (pr.merged ? "merged" : pr.state);

export default function PullRequests({ openRun, reaper, repository }) {
  const [busy, setBusy] = useState("");
  const [only, setOnly] = useState("");
  const known = reaper.prs;
  const prs = known?.filter((pr) => inRepository(pr.repo, repository)) || [];
  const count = (state) => (known ? prs.filter((pr) => stateOf(pr) === state).length : null);
  const shown = prs.filter((pr) => !only || stateOf(pr) === only);

  /** Ask GitHub about each one in turn, so that it does not see a burst of calls. */
  async function ask(wanted, name) {
    setBusy(name);
    reaper.setError("");
    const silent = [];
    try {
      for (const pr of wanted) {
        const { state } = await reaper.call("pr-tracking/refresh", { body: { repo: pr.repo, pr_number: pr.pr_number } });
        if (state === "unknown") silent.push(`${pr.repo} #${pr.pr_number}`);
      }
      if (silent.length) reaper.setError(`GitHub did not answer about ${silent.join(", ")}. What is shown is from before.`);
    } catch (failure) {
      reaper.setError(failure.message);
    }
    await reaper.refresh();
    setBusy("");
  }

  const tile = (label, state, tone) => ({ active: only === state, label, onClick: () => setOnly(only === state ? "" : state), tone, value: state ? count(state) : known ? prs.length : null });
  return (
    <>
      <StatTiles tiles={[tile("Open", "open", "run"), tile("Merged", "merged", "good"), tile("Closed", "closed", "bad"), { ...tile("Tracked", ""), active: !only, onClick: () => setOnly("") }]} />
      <Panel>
        <PanelHead note="This is what GitHub says about each one. It is no advice to merge." title="Pull requests"><button className="comb-button" data-small disabled={Boolean(busy) || !prs.length} onClick={() => ask(prs.filter((pr) => !pr.merged), "all")} type="button"><RefreshCw aria-hidden="true" size={14} />{busy === "all" ? "Asking GitHub…" : "Refresh all"}</button></PanelHead>
        <MoreList
          empty={!known ? "The pull requests could not be read." : prs.length ? "No pull request is in this state." : "RepoReaper has not opened a pull request here yet."}
          items={shown}
          noun="pull requests"
          renderItem={(pr) => {
            const name = `${pr.repo}#${pr.pr_number}`;
            return (
              <article className="reaper-attempt" key={name}>
                <div><h3>{pr.repo} #{pr.pr_number}</h3><State tone={statusTone(stateOf(pr))}>{statusLabel(stateOf(pr))}</State></div>
                <p className="comb-fine">Opened {when(pr.opened_at)}. Last asked {when(pr.last_checked)}. Review: {pr.review_state ? REVIEWS[pr.review_state] || statusLabel(pr.review_state) : "none seen"}.</p>
                <div className="comb-actions">
                  <OutsideLink href={`https://github.com/${pr.repo}/pull/${pr.pr_number}`}>Open on GitHub</OutsideLink>
                  <button className="comb-button" data-small disabled={Boolean(busy)} onClick={() => ask([pr], name)} type="button"><RefreshCw aria-hidden="true" size={14} />{busy === name ? "Asking GitHub…" : "Refresh"}</button>
                  {pr.run_id ? <button className="comb-button" data-small onClick={() => openRun(pr.run_id, "history")} type="button">Show the run</button> : null}
                </div>
              </article>
            );
          }}
          resetKey={only}
        />
      </Panel>
    </>
  );
}
