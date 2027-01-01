import { useCallback, useEffect, useState } from "react";
import { Hexagon } from "lucide-react";
import { AppFrame, RepositoryPicker, age } from "@patchhivehq/ui";
import { useRepositoryChoice } from "@patchhivehq/ui/repository-choice";
import { useSuiteHome } from "@patchhivehq/ui/suite-home";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

import { RUNS } from "@/lib/hive-data";
import { useLiveSuite } from "@/lib/live-sync";
import { keepLinksInside, readPlace, useAddress, type Place } from "@/shell/address";
import { SECTIONS } from "@/shell/sections";
import { Shell, ShellBar } from "@/shell/shell";
import { Approvals } from "./approvals";
import { Audit } from "./audit";
import { Controls } from "./controls";
import { Engagements } from "./engagements";
import { Fleet } from "./fleet";
import { Incidents } from "./incidents";
import { Ledger } from "./ledger";
import { Mandates } from "./mandates";
import { readAgain } from "./parts";
import { Runs } from "./runs";
import { Setup } from "./setup";
import { SuiteRuns } from "./suite-runs";

// Only these follow every run. They share one reading, so going from one to the other is quick.
const LIVE = ["runs", "incidents", "registry"];
const EVERY = 10_000;

/** What these show is about repositories, so the choice in the bar counts. */
const BY_REPOSITORY = ["approvals", "runs", "ledger", "engagements"];

function LiveSection({ place, repository, turn }: { place: Place; repository: string; turn: number }) {
  const live = useLiveSuite(EVERY, turn, place.section === "registry");
  if (place.section === "runs") return <Runs live={live} repository={repository} run={place.run} tab={place.tab} />;
  if (place.section === "incidents") return <Incidents live={live} tab={place.tab} />;
  return <Fleet filter={place.filter} live={live} tab={place.tab} />;
}

function Section({ place, repository, turn }: { place: Place; repository: string; turn: number }) {
  if (LIVE.includes(place.section)) return <LiveSection place={place} repository={repository} turn={turn} />;
  switch (place.section) {
    case "suite-runs": return <SuiteRuns />;
    case "mandates": return <Mandates />;
    case "ledger": return <Ledger repository={repository} />;
    case "engagements": return <Engagements repository={repository} />;
    case "controls": return <Controls />;
    case "setup": return <Setup />;
    case "audit": return <Audit />;
    default: return <Approvals repository={repository} />;
  }
}

export function App({ onLeave }: { onLeave?: () => void }) {
  useAddress();
  const place = readPlace(window.location.search, window.location.hash);
  const suite = useSuiteHome(IN_TENDWRIGHT);
  const [repository, chooseRepository] = useRepositoryChoice();
  const [turn, setTurn] = useState(0);
  const refresh = useCallback(() => { setTurn((now) => now + 1); readAgain(); }, []);
  const section = SECTIONS.find((item) => item.id === place.section);
  const names = [...new Set([...(suite.home?.runs ?? []), ...(suite.home?.approvals ?? []), ...(suite.home?.working ?? []), ...RUNS].map((item) => item.repository))];

  useEffect(() => {
    document.addEventListener("click", keepLinksInside);
    return () => document.removeEventListener("click", keepLinksInside);
  }, []);
  // A new section starts at its top. Opening a run or another tab leaves the page where it is.
  useEffect(() => {
    document.title = `${section?.label ?? "HiveCore"} | HiveCore by PatchHive`;
    window.scrollTo(0, 0);
  }, [section?.label]);

  return (
    <Shell onRefresh={refresh} suite={suite}>
      <AppFrame
        activeSection={place.section}
        header={<>
          {BY_REPOSITORY.includes(place.section) ? <RepositoryPicker chosen={repository} names={names} onChoose={chooseRepository} /> : null}
          <div className="comb-target"><small>{suite.home?.observed_at ? `Specialists last asked ${age(suite.home.observed_at)}` : ""}</small></div>
          <ShellBar />
        </>}
        icon={Hexagon}
        name="HiveCore"
        onSignOut={onLeave}
        productKey="hive-core"
        sections={SECTIONS}
        suite={suite}
      >
        <main className="comb-main">
          {place.refused.length ? <p className="comb-notice" data-tone="warn" role="status"><b>A part of this link was left out.</b> {place.refused.join(". ")}.</p> : null}
          <Section key={place.section} place={place} repository={repository} turn={turn} />
          <footer className="comb-footer"><b>HiveCore by PatchHive</b><span>suite control plane</span><span>Autonomous maintenance suite</span></footer>
        </main>
      </AppFrame>
    </Shell>
  );
}
