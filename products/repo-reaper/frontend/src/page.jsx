// RepoReaper's page: which section is open, which repository and which run it is about.
import { useCallback, useEffect, useMemo, useState } from "react";
import { Crosshair, FileSliders, GitPullRequest, History as HistoryIcon, Radio, ShieldCheck, Users } from "lucide-react";
import { AppFrame, Hero, ProductIcon, RepositoryPicker, historyNotice, inRepository, suiteProduct, useFailedRuns, useRepositoryChoice } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { API } from "./config.js";
import Checks from "./checks.jsx";
import Controls from "./controls.jsx";
import History from "./history.jsx";
import Mission from "./mission.jsx";
import PullRequests from "./prs.jsx";
import Squad from "./squad.jsx";
import { DEFAULTS, DRY_DEFAULTS } from "./scope.js";
import { progressLabel } from "./stream.js";
import { useMissions } from "./use-missions.js";
import { useReaper } from "./use-reaper.js";

const SECTIONS = [
  { id: "mission", label: "Mission control", icon: Radio },
  { id: "dry", label: "Dry Stalk", icon: Crosshair },
  { id: "history", label: "History", icon: HistoryIcon, about: "Every run, what it tried, what was rejected, and how each agent did." },
  { id: "prs", label: "Pull requests", icon: GitPullRequest, about: "The pull requests that RepoReaper opened, and what became of them." },
  { id: "squad", label: "Squad", icon: Users, about: "The agents, their models and their keys." },
  { id: "controls", label: "Controls", icon: FileSliders, about: "Schedules, repository lists, watch mode and the server's settings." },
  { id: "checks", label: "Checks", icon: ShieldCheck, about: "Whether everything that a mission needs is in place." },
];
const TAB_KEY = "repo-reaper.v3.tab";
const known = (id) => SECTIONS.some((section) => section.id === id);

function firstPlace() {
  const asked = new URLSearchParams(window.location.search);
  const [tab, run] = [asked.get("tab"), asked.get("run") || ""];
  const last = window.localStorage.getItem(TAB_KEY);
  // A link to a run without a section opens the section that the run belongs to.
  return { run, tab: known(tab) ? tab : run ? "" : known(last) ? last : "mission" };
}

/** Whether a saved run has to do with a repository. */
export function runIsAbout(run, repository) {
  return !repository || inRepository(run.target_repo, repository) || (run.attempts || []).some((attempt) => inRepository(attempt.repo, repository));
}

export default function Page({ fetcher, onSignOut }) {
  const reaper = useReaper({ fetcher, onSignedOut: onSignOut });
  const missions = useMissions(reaper);
  const { call, health, history, prs, setError } = reaper;
  const [place, setPlace] = useState(firstPlace);
  const [opened, setOpened] = useState(null);
  const [repository, setRepository] = useRepositoryChoice(IN_TENDWRIGHT ? undefined : "repo-reaper.v3.repository");
  const [scopes, setScopes] = useState(() => ({ mission: { ...DEFAULTS, target_repo: repository }, dry: DRY_DEFAULTS }));
  const [editing, setEditing] = useState("");
  const failedRuns = useFailedRuns(API, fetcher, missions.busy);
  const icon = useCallback((props) => <ProductIcon product={suiteProduct("repo-reaper")} {...props} />, []);
  const tab = place.tab || "mission";
  const section = SECTIONS.find((each) => each.id === tab);

  const go = useCallback((next) => setPlace((current) => ({ ...current, tab: next })), []);
  const openRun = useCallback((id, next) => setPlace((current) => ({ run: id, tab: next ?? current.tab })), []);

  useEffect(() => { document.documentElement.dataset.product = "repo-reaper"; }, []);
  useEffect(() => {
    if (!place.tab) return;
    window.localStorage.setItem(TAB_KEY, place.tab);
    const url = new URL(window.location.href);
    for (const [name, value] of [["tab", place.tab === "mission" ? "" : place.tab], ["run", place.run]]) {
      if (value) url.searchParams.set(name, value);
      else url.searchParams.delete(name);
    }
    window.history.replaceState({}, "", url.toString());
  }, [place]);

  useEffect(() => {
    setOpened(null);
    if (!place.run) return undefined;
    let over = false;
    call(`history/${encodeURIComponent(place.run)}`).then((run) => {
      if (over) return;
      setOpened(run);
      setPlace((current) => (current.tab ? current : { ...current, tab: run.dry_run ? "dry" : "mission" }));
    }).catch((failure) => {
      if (over) return;
      setError(failure.status === 404 ? "That run is not saved here." : failure.message);
      setPlace((current) => ({ run: "", tab: current.tab || "mission" }));
    });
    return () => { over = true; };
  }, [call, place.run, setError]);

  function setScope(mode, scope) {
    setScopes((current) => ({ ...current, [mode]: scope }));
    if (mode === "mission" && scope.target_mode === "direct" && repository && !inRepository(scope.target_repo, repository)) setRepository(scope.target_repo.trim());
  }

  function choose(name) {
    setRepository(name);
    openRun("");
    if (name) setScopes((current) => ({ ...current, mission: { ...current.mission, target_mode: "direct", target_repo: name } }));
  }

  const runs = useMemo(() => history?.filter((run) => runIsAbout(run, repository)) || [], [history, repository]);
  const names = [...(history || []).flatMap((run) => [run.target_repo, ...(run.attempts || []).map((attempt) => attempt.repo)]), ...(prs || []).map((pr) => pr.repo)];
  const shared = { go, openRun, opened, reaper, repository, runs };
  const notice = historyNotice(reaper.historyRead);
  const dryRuns = missions.current(true).running;

  return (
    <AppFrame
      activeSection={tab}
      failedRuns={failedRuns}
      header={<>
        <RepositoryPicker chosen={repository} names={names} onChoose={choose} onOther={() => { go("mission"); setEditing("mission"); }} />
        <div className="comb-target">{missions.busy ? <button aria-label={`${dryRuns ? "Dry Stalk" : "Mission"} active, ${progressLabel(missions.current(dryRuns), dryRuns)}`} className="reaper-active" onClick={() => go(dryRuns ? "dry" : "mission")} type="button"><i aria-hidden="true" /><span>{dryRuns ? "Dry Stalk" : "Mission"} active</span><b>{progressLabel(missions.current(dryRuns), dryRuns)}</b></button> : null}</div>
        <span className="comb-pill" data-tone={health?.github_ready ? "good" : "warn"}>{!health ? "GitHub unknown" : health.github_ready ? "GitHub verified" : health.github?.token_configured ? "GitHub unverified" : "Write token missing"}</span>
      </>}
      icon={icon}
      name="RepoReaper"
      onSection={go}
      onSignOut={onSignOut}
      productKey="repo-reaper"
      sections={SECTIONS}
    >
      <main className="comb-main" data-dry={tab === "dry" || undefined}>
        {section.about ? <Hero compact icon={icon} label="RepoReaper / autonomous patch execution" title={section.label}>{section.about}</Hero> : null}
        {reaper.error ? <div className="comb-notice reaper-error" data-tone="bad" role="alert"><span>{reaper.error}</span><button className="comb-button" data-small onClick={() => setError("")} type="button">Dismiss</button></div> : null}
        {notice ? <div className="comb-notice" data-tone="warn" role="status">{notice}</div> : null}
        {tab === "mission" || tab === "dry" ? (
          <Mission
            {...shared}
            dry={tab === "dry"}
            editing={editing === tab}
            icon={icon}
            key={tab}
            missions={missions}
            onDryCopy={() => { setScope("dry", { ...scopes.mission }); openRun("", "dry"); }}
            onEdit={(open) => setEditing(open ? tab : "")}
            onScope={(scope) => setScope(tab, scope)}
            scope={scopes[tab]}
          />
        ) : null}
        {tab === "history" ? <History {...shared} /> : null}
        {tab === "prs" ? <PullRequests {...shared} /> : null}
        {tab === "squad" ? <Squad reaper={reaper} /> : null}
        {tab === "controls" ? <Controls onUse={(mode, scope) => { setScope(mode, scope); go(mode); }} reaper={reaper} scopes={scopes} /> : null}
        {tab === "checks" ? <Checks reaper={reaper} /> : null}
        <footer className="comb-footer"><b>RepoReaper by PatchHive</b><span>autonomous patch execution</span><span>Autonomous maintenance suite</span></footer>
      </main>
    </AppFrame>
  );
}
